# Copyright (c) 2026 Erick Bourgeois, firestoned
# SPDX-License-Identifier: Apache-2.0
"""
Test the Python that firestone generates, by running it.

Set FIRESTONE to the binary to test, or `make verify-python` does it for you.
"""

import ast
import asyncio
import importlib
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

import black

FIRESTONE = os.environ.get("FIRESTONE", "firestone")
COMMON = ["generate", "--title", "Title", "--description", "Desc", "--version", "1.0"]


def resource(**extra) -> dict:
    """Get a minimal resource, with anything extra merged over it."""
    return {
        "kind": "addressbook",
        "apiVersion": "v1",
        "methods": {"resource": ["get", "post"], "instance": ["get", "put", "patch", "delete"]},
        "schema": {
            "type": "array",
            "key": {"name": "addressbook_key", "schema": {"type": "string"}},
            "items": {
                "type": "object",
                "properties": {
                    "person": {"type": "object"},
                    "city": {"type": "string"},
                    "is_valid": {"type": "boolean", "description": "Valid or not"},
                },
            },
        },
        **extra,
    }


def generate(rsrc: dict, *args) -> str:
    """Run firestone on a resource, and get what it prints."""
    with tempfile.NamedTemporaryFile("w", suffix=".json", encoding="utf-8") as fh:
        json.dump(rsrc, fh)
        fh.flush()
        command = [FIRESTONE, *COMMON, "--resources", fh.name, *args]
        return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout


def generate_files(rsrc: dict, *args) -> dict:
    """Run firestone on a resource, and get the files it writes."""
    with tempfile.TemporaryDirectory() as tmp:
        generate(rsrc, *args, "--output-dir", tmp)
        return {path.name: path.read_text("utf-8") for path in pathlib.Path(tmp).iterdir()}


class TestGeneratedSource(unittest.TestCase):
    """Test that what is generated is Python, before running any of it."""

    def test_clients_parse(self):
        """The CLI and the web UI are importable, as one file and as modules."""
        for command in (["cli", "--pkg", "pkg", "--client-pkg", "pkg.client"], ["streamlit"]):
            ast.parse(generate(resource(), *command))
            for name, content in generate_files(resource(), *command, "--as-modules").items():
                ast.parse(content, filename=name)

    def test_validations_are_black_formatted(self):
        """A formatting pass changes nothing, whatever the quoting of a rule."""
        rule = {
            "name": "quoting",
            "expr": 'has(ctx.roles) && "admin" in ctx.roles',
            "examples": [{"self": {"a": 1}, "expect": "fail"}],
        }
        files = generate_files(resource(validations={"rules": [rule]}), "validations")

        self.assertIn("test_rules.py", files)
        for name, content in files.items():
            formatted = black.format_str(content, mode=black.Mode(line_length=100))
            self.assertEqual(formatted, content, f"{name} is unformatted")

    def test_rules_survive_being_written_out(self):
        """A rule containing quotes, backslashes or newlines comes back unchanged.

        CEL string literals use double quotes, so an expression such as
        ``matches("^\\d+$")`` is ordinary content, and a literal that re-parses to
        something else would silently change what the rule means.
        """
        expr = 'self.code.matches("^\\d+$")'
        message = 'Bad code "x"\nsecond line, 100% \\ backslash'
        rule = {"name": "tricky", "expr": expr, "error": {"message": message}}
        files = generate_files(resource(validations={"rules": [rule]}), "validations")

        namespace = {}
        exec(files["rules.py"], namespace)  # pylint: disable=exec-used
        written = namespace["RULES"]["addressbook"][0]

        self.assertEqual(written["expr"], expr)
        self.assertEqual(written["error"]["message"], message)


class TestGeneratedRuntime(unittest.TestCase):
    """Test the behaviour of the package firestone generates."""

    @classmethod
    def setUpClass(cls):
        """Generate a validation package and import it."""
        cls.tmpdir = tempfile.mkdtemp()
        rsrc = resource()
        person = rsrc["schema"]["items"]["properties"]["person"]
        person["references"] = {"kind": "persons", "key": "name", "value": "person.name"}
        rsrc["validations"] = {
            "rules": [
                {
                    "name": "only_admins_may_invalidate",
                    "methods": ["patch"],
                    "expr": 'self.is_valid == old.is_valid || "admin" in ctx.roles',
                    "error": {"status": 403, "message": "not allowed"},
                },
                {
                    "name": "city_matches",
                    "methods": ["post"],
                    "refs": {"postal": {"kind": "postal_codes", "key": "name", "value": "postal"}},
                    "expr": "refs.postal.city == self.city",
                    "error": {"message": "{self.postal} is not in {self.city}"},
                },
                {
                    "name": "not_in_use",
                    "methods": ["delete"],
                    "refs": {
                        "postal": {
                            "kind": "postal_codes",
                            "key": "name",
                            "value": "postal",
                            "optional": True,
                        }
                    },
                    "expr": "!has(refs.postal)",
                    "error": {"status": 409, "message": "still in use"},
                },
            ]
        }
        person["references"]["immutable"] = True

        generate(rsrc, "validations", "--output-dir", os.path.join(cls.tmpdir, "genval"))

        sys.path.insert(0, cls.tmpdir)
        cls.genval = importlib.import_module("genval")

    @classmethod
    def tearDownClass(cls):
        sys.path.remove(cls.tmpdir)
        for name in [mod for mod in sys.modules if mod.startswith("genval")]:
            del sys.modules[name]
        shutil.rmtree(cls.tmpdir)

    def setUp(self):
        self.people = {"Ann": {"name": "Ann"}}
        self.codes = {"K1A": {"name": "K1A", "city": "Ottawa"}}
        self.requests = []
        self.contexts = []
        test = self

        # pylint: disable=too-few-public-methods
        class Resolver:
            """An in-memory stand-in for a database."""

            async def resolve(self, requests, ctx):
                """Look the requested resources up in the in-memory tables."""
                test.requests.extend(requests)
                test.contexts.append(ctx)
                found = {}
                for request in requests:
                    table = test.people if request.kind == "persons" else test.codes
                    if request.value in table:
                        found[request.id] = table[request.value]

                return found

        self.resolver = Resolver()

    def _validate(self, op, body=None, old=None, ctx=None):
        return asyncio.run(
            self.genval.validate(
                op, "addressbook", body=body, old=old, resolver=self.resolver, ctx=ctx
            )
        )

    def test_reference_found(self):
        """A body pointing at a resource that exists is accepted."""
        self._validate("post", {"person": {"name": "Ann"}, "postal": "K1A", "city": "Ottawa"})

    def test_reference_missing(self):
        """A body pointing at a resource that does not exist is rejected."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate("post", {"person": {"name": "Bob"}})

        error = ctx.exception
        self.assertEqual(error.status, 422)
        self.assertEqual(error.violations[0].rule, "person_must_exist")
        self.assertIn("Bob", error.violations[0].message)

    def test_problem_document(self):
        """A failure renders as an RFC 9457 problem document."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate("post", {"person": {"name": "Bob"}})

        problem = ctx.exception.to_problem()
        self.assertEqual(problem["status"], 422)
        self.assertEqual(problem["title"], "Validation failed")
        self.assertEqual(len(problem["violations"]), 1)
        self.assertEqual(problem["violations"][0]["field"], "person.name")

    def test_every_violation_is_reported(self):
        """A request that breaks two rules is told about both."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate("post", {"person": {"name": "Bob"}, "postal": "K1A", "city": "Toronto"})

        self.assertEqual(
            sorted(violation.rule for violation in ctx.exception.violations),
            ["city_matches", "person_must_exist"],
        )

    def test_status_is_the_highest(self):
        """The response status covers the most serious violation."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate("post", {"person": {"name": "Bob"}, "postal": "K1A", "city": "Toronto"})

        self.assertEqual(ctx.exception.status, 422)

    def test_message_interpolation(self):
        """An error message can quote the values that made it fail."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate("post", {"person": {"name": "Ann"}, "postal": "K1A", "city": "Toronto"})

        self.assertEqual(ctx.exception.violations[0].message, "K1A is not in Toronto")

    def test_lookups_are_batched(self):
        """Every lookup a request needs is asked for in one call."""
        self.people["Bob"] = {"name": "Bob"}
        self._validate("post", {"person": {"name": "Bob"}, "postal": "K1A", "city": "Ottawa"})

        self.assertEqual(len(self.requests), 2)

    def test_lookups_are_deduplicated(self):
        """Two rules wanting the same resource cost one lookup."""
        self._validate("post", {"person": {"name": "Ann"}, "postal": "K1A", "city": "Ottawa"})
        ids = [request.id for request in self.requests]

        self.assertEqual(len(ids), len(set(ids)))

    def test_unaffected_method(self):
        """A method no rule runs on needs no resolver at all."""
        asyncio.run(self.genval.validate("get", "addressbook", {"person": {"name": "Bob"}}))

    def test_unknown_resource(self):
        """A resource with no rules is a no-op."""
        asyncio.run(self.genval.validate("post", "not_a_resource", {"anything": True}))

    def test_patch_leaving_the_reference_alone(self):
        """An update that does not touch a reference does not look it up."""
        self._validate(
            "patch",
            {"city": "Toronto"},
            old={"person": {"name": "Ann"}, "is_valid": True},
            ctx={"roles": []},
        )

        self.assertEqual(self.requests, [])

    def test_patch_is_validated_against_the_merged_state(self):
        """A partial body is validated as the resource will end up."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate(
                "patch",
                {"person": {"name": "Bob"}},
                old={"person": {"name": "Ann"}, "is_valid": True},
                ctx={"roles": []},
            )

        self.assertEqual(
            sorted(violation.rule for violation in ctx.exception.violations),
            ["person_is_immutable", "person_must_exist"],
        )

    def test_immutable_allows_an_unchanged_value(self):
        """Resending the same reference is not a change."""
        self._validate(
            "patch",
            {"person": {"name": "Ann"}, "city": "Ottawa"},
            old={"person": {"name": "Ann"}, "is_valid": True},
            ctx={"roles": []},
        )

    def test_expression_reading_old_and_ctx(self):
        """A rule can compare against the current state and the caller."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate(
                "patch",
                {"is_valid": False},
                old={"person": {"name": "Ann"}, "is_valid": True},
                ctx={"roles": ["user"]},
            )

        self.assertEqual(ctx.exception.violations[0].rule, "only_admins_may_invalidate")
        self.assertEqual(ctx.exception.status, 403)

    def test_expression_passing_on_ctx(self):
        """The same rule accepts the change for a caller who is allowed to make it."""
        self._validate(
            "patch",
            {"is_valid": False},
            old={"person": {"name": "Ann"}, "is_valid": True},
            ctx={"roles": ["admin"]},
        )

    def test_pydantic_style_body(self):
        """A model with model_dump, as FastAPI hands over, is accepted."""

        # pylint: disable=too-few-public-methods
        class Body:
            """Stands in for a pydantic model."""

            def model_dump(self, mode=None, exclude_unset=None):
                """Get the model as a dict, the way pydantic does."""
                del mode, exclude_unset
                return {"person": {"name": "Ann"}}

        self._validate("post", Body())

    def test_missing_resolver(self):
        """Needing a lookup with no resolver is a bug, not a validation failure."""
        with self.assertRaises(self.genval.RuleEvaluationError):
            asyncio.run(self.genval.validate("post", "addressbook", {"person": {"name": "Ann"}}))

    def test_patch_merges_nested_objects(self):
        """A body touching one field of an embedded object keeps the rest of it."""
        runtime = importlib.import_module("genval.runtime")
        subject = runtime._subject(  # pylint: disable=protected-access
            "patch",
            {"person": {"name": "Ann"}},
            {"person": {"name": "Ann", "uuid": "u1"}, "city": "Ottawa"},
        )

        self.assertEqual(subject["person"], {"name": "Ann", "uuid": "u1"})
        self.assertEqual(subject["city"], "Ottawa")

    def test_patch_replaces_lists_outright(self):
        """A list is replaced rather than merged, as JSON Merge Patch has it."""
        runtime = importlib.import_module("genval.runtime")
        subject = runtime._subject(  # pylint: disable=protected-access
            "patch", {"hobbies": ["chess"]}, {"hobbies": ["golf", "sailing"]}
        )

        self.assertEqual(subject["hobbies"], ["chess"])

    def test_immutable_survives_a_nested_partial_update(self):
        """Updating a sibling field does not read as changing the reference.

        The reference is 'person.name'; a PATCH that only sets person.age must not
        look like the reference disappearing.
        """
        self._validate(
            "patch",
            {"person": {"age": 41}},
            old={"person": {"name": "Ann", "age": 40}, "is_valid": True},
            ctx={"roles": []},
        )

    def test_resolver_is_given_the_context(self):
        """A lookup can be scoped by the tenant, or whatever else the caller passes."""
        self._validate("post", {"person": {"name": "Ann"}}, ctx={"tenant": "acme", "roles": []})

        self.assertEqual(dict(self.contexts[0]), {"tenant": "acme", "roles": []})

    def test_the_context_the_resolver_gets_is_read_only(self):
        """A resolver cannot change what the rules go on to evaluate."""
        self._validate("post", {"person": {"name": "Ann"}}, ctx={"tenant": "acme"})

        with self.assertRaises(TypeError):
            self.contexts[0]["tenant"] = "other"

    def test_missing_required_lookup_is_a_failure_not_an_error(self):
        """A rule reading through a lookup that found nothing fails cleanly.

        Evaluating the expression would raise inside CEL and surface as a 500, so
        the rule is failed before it gets that far.
        """
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate("post", {"person": {"name": "Ann"}, "postal": "NOPE", "city": "Ottawa"})

        violation = ctx.exception.violations[0]
        self.assertEqual(violation.rule, "city_matches")
        self.assertEqual(violation.message, "No postal_codes found with name 'NOPE'.")
        self.assertEqual(violation.field, "postal")

    def test_optional_lookup_may_find_nothing(self):
        """A rule about absence passes when its lookup finds nothing."""
        self._validate("delete", old={"person": {"name": "Ann"}, "postal": "NOPE"})

    def test_optional_lookup_that_resolves(self):
        """The same rule fails when the thing it is checking for does exist."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            self._validate("delete", old={"person": {"name": "Ann"}, "postal": "K1A"})

        self.assertEqual(ctx.exception.violations[0].rule, "not_in_use")
        self.assertEqual(ctx.exception.status, 409)

    def test_subject_overrides_the_merge(self):
        """A caller can state the resulting resource instead of having it merged."""
        with self.assertRaises(self.genval.ValidationError) as ctx:
            asyncio.run(
                self.genval.validate(
                    "patch",
                    "addressbook",
                    body={"anything": "ignored"},
                    old={"person": {"name": "Ann"}, "is_valid": True},
                    subject={"person": {"name": "Bob"}, "is_valid": True},
                    resolver=self.resolver,
                    ctx={"roles": []},
                )
            )

        self.assertEqual(
            sorted(violation.rule for violation in ctx.exception.violations),
            ["person_is_immutable", "person_must_exist"],
        )

    def test_subject_is_used_verbatim(self):
        """Nothing from old leaks into a subject the caller worked out."""
        asyncio.run(
            self.genval.validate(
                "patch",
                "addressbook",
                body={},
                old={"person": {"name": "Ann"}, "is_valid": True},
                subject={"person": {"name": "Ann"}, "is_valid": True},
                resolver=self.resolver,
                ctx={"roles": []},
            )
        )

    def _rules(self, rule: dict) -> dict:
        """Run one hand built rule through the generated engine."""
        return {"thing": [{"resource": "thing", "field": None, "examples": [], **rule}]}

    def test_a_skipped_rule_queues_no_lookups(self):
        """A rule skipped on its second lookup does not leave the first one queued.

        Nothing is going to run, so there is nothing to fetch, and asking for a
        resolver here would be a 500 where the answer is 'nothing to validate'.
        """
        rules = self._rules(
            {
                "name": "two_lookups",
                "kind": "expr",
                "methods": ["post"],
                "refs": [
                    {
                        "name": "a",
                        "kind": "persons",
                        "key": "name",
                        "value": "present",
                        "optional": False,
                    },
                    {
                        "name": "b",
                        "kind": "persons",
                        "key": "name",
                        "value": "absent",
                        "optional": False,
                    },
                ],
                "expr": "true",
                "error": {"status": 422, "message": "no"},
            }
        )

        asyncio.run(
            self.genval.validate_with_rules(
                rules, "post", "thing", body={"present": "x"}, resolver=None
            )
        )

    def test_message_renders_values_as_json(self):
        """A placeholder reads the same whichever language rendered it.

        The rust package asserts this exact string too, so a boolean has to come out
        as ``true`` rather than ``True``.
        """
        rules = self._rules(
            {
                "name": "renders",
                "kind": "expr",
                "methods": ["post"],
                "refs": [],
                "expr": "false",
                "error": {
                    "status": 422,
                    "message": "{self.flag} and {self.nothing} and {self.items} and {self.text}",
                },
            }
        )
        body = {"flag": False, "nothing": None, "items": ["a", "b"], "text": "plain"}

        with self.assertRaises(self.genval.ValidationError) as ctx:
            asyncio.run(self.genval.validate_with_rules(rules, "post", "thing", body=body))

        self.assertEqual(
            ctx.exception.violations[0].message, 'false and null and ["a","b"] and plain'
        )

    def test_a_non_boolean_expression_is_a_broken_rule(self):
        """A rule has to decide, so a truthy string is a bug rather than a pass."""
        rules = self._rules(
            {
                "name": "not_a_bool",
                "kind": "expr",
                "methods": ["post"],
                "refs": [],
                "expr": '"nonempty"',
                "error": {"status": 422, "message": "no"},
            }
        )

        with self.assertRaises(self.genval.RuleEvaluationError) as ctx:
            asyncio.run(self.genval.validate_with_rules(rules, "post", "thing", body={}))

        self.assertIn("rather than a boolean", str(ctx.exception))

    def test_resolve_path(self):
        """Dotted paths report a missing field as missing, not as null."""
        runtime = importlib.import_module("genval.runtime")

        self.assertEqual(runtime.resolve_path({"a": {"b": 1}}, "a.b"), 1)
        self.assertIs(runtime.resolve_path({"a": {}}, "a.b"), self.genval.MISSING)
        self.assertIsNone(runtime.resolve_path({"a": {"b": None}}, "a.b"))


if __name__ == "__main__":
    unittest.main()
