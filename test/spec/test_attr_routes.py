"""
Test the firestone.spec.attr_routes module, and what each generator makes of it.
"""

import ast
import copy
import unittest

import jsonschema
import yaml

from firestone_lib import resource as firestone_rsrc

from firestone.spec import asyncapi
from firestone.spec import attr_routes
from firestone.spec import cli
from firestone.spec import cli_rust
from firestone.spec import openapi
from firestone.spec import server_rust
from firestone.spec import streamlit

ATTR_PATH = "/v1/books/{book_id}/guest_authors"
VALUE_PATH = f"{ATTR_PATH}/{{author}}"


def _block(**overrides) -> dict:
    """Get a block adding routes for the individual values of an attribute."""
    return {
        "extends_attribute": True,
        "type": "array",
        "key": {"name": "author", "description": "An author", "schema": {"type": "string"}},
        "methods": {"resource": [], "instance": ["get", "put", "delete"]},
        "query_params": [
            {
                "name": "dry_run",
                "description": "Only say what would happen",
                "schema": {"type": "boolean"},
                "methods": ["delete"],
            }
        ],
        "items": {"type": "string"},
        **overrides,
    }


def _object_items() -> dict:
    """Get an item with more to it than its key."""
    return {
        "type": "object",
        "properties": {"author": {"type": "string"}, "role": {"type": "string"}},
        "required": ["role"],
    }


def _resource(block: dict = None) -> dict:
    """Get a resource with an array attribute, and the block on it if there is one."""
    authors = {"type": "array", "description": "Guests", "items": {"type": "string"}}
    if block:
        authors["schema"] = block

    return {
        "kind": "books",
        "apiVersion": "1",
        "versionInPath": True,
        "asyncapi": {"channels": {"resources": True, "instances": True, "instance_attrs": True}},
        "default_query_params": [
            {"name": "limit", "in": "query", "description": "Max", "schema": {"type": "integer"}}
        ],
        "methods": {
            "resource": ["get", "post"],
            "instance": ["get", "put", "delete"],
            "instance_attrs": ["get", "head", "put"],
        },
        "security": {
            "scheme": {"bearer_auth": {"type": "http", "scheme": "bearer"}},
            "instance": ["delete"],
            "instance_attrs": ["put"],
        },
        "schema": {
            "type": "array",
            "key": {"name": "book_id", "description": "Id", "schema": {"type": "string"}},
            "query_params": [
                {
                    "name": "genre",
                    "description": "Genre",
                    "schema": {"type": "string"},
                    "methods": ["get"],
                }
            ],
            "items": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Name"},
                    "guest_authors": authors,
                    "formats": {
                        "type": "array",
                        "description": "Formats",
                        "items": {"type": "string"},
                    },
                },
            },
        },
    }


def _openapi(*rsrcs) -> dict:
    """Generate the OpenAPI document, parsed."""
    return yaml.safe_load(openapi.generate(list(rsrcs), "Title", "Desc", "Summary", "1.0"))


def _cli(module, rsrc: dict, as_modules: bool = False):
    """Generate a CLI, with either of the CLI generators."""
    return module.generate(
        "pkg", "pkg.client", [rsrc], "Title", "Desc", "Summary", "1.0", as_modules
    )


class TestOpenAPI(unittest.TestCase):
    """Test the routes in the OpenAPI document."""

    def test_only_adds_the_value_path(self):
        """With plain values, the document differs by nothing but the new path."""
        spec = _openapi(_resource(_block()))

        self.assertEqual({"delete", "get", "put"}, set(spec["paths"].pop(VALUE_PATH)))
        self.assertEqual(_openapi(_resource()), spec)

    def test_only_adds_the_path_and_the_item(self):
        """With objects, the item is a component of its own and the attribute keeps its type."""
        spec = _openapi(_resource(_block(items=_object_items())))

        get = spec["paths"].pop(VALUE_PATH)["get"]
        item = spec["components"]["schemas"].pop("book_guest_authors_item")
        self.assertEqual(
            {"$ref": "#/components/schemas/book_guest_authors_item"},
            get["responses"][200]["content"]["application/json"]["schema"],
        )
        self.assertEqual(_object_items(), item)
        self.assertEqual(_openapi(_resource()), spec)

    def test_operations(self):
        """The parameters, operation ids and tags are those of an instance."""
        path = _openapi(_resource(_block()))["paths"][VALUE_PATH]

        self.assertEqual("v1_books_book_id_guest_authors_author_put", path["put"]["operationId"])
        self.assertEqual(["books"], path["put"]["tags"])
        self.assertEqual(
            ["book_id", "author"], [param["name"] for param in path["get"]["parameters"]]
        )
        self.assertEqual(
            ["dry_run", "book_id", "author"],
            [param["name"] for param in path["delete"]["parameters"]],
        )

    def test_put_body(self):
        """A PUT has a body only if an item has more to it than its key."""
        only_key = {"type": "object", "properties": {"author": {"type": "string"}}}
        for items, expected in (
            ({"type": "string"}, False),
            (only_key, False),
            (_object_items(), True),
        ):
            with self.subTest(items=items):
                path = _openapi(_resource(_block(items=items)))["paths"][VALUE_PATH]
                self.assertEqual(expected, "requestBody" in path["put"])

    def test_security_covers_both_levels(self):
        """Securing the attribute or the instance secures a change to one value."""
        path = _openapi(_resource(_block()))["paths"][VALUE_PATH]

        self.assertIn("security", path["put"])  # from instance_attrs
        self.assertIn("security", path["delete"])  # from instance
        self.assertNotIn("security", path["get"])

    def test_does_not_need_the_attribute_routes(self):
        """The routes are asked for by the block, whatever else is exposed."""
        rsrc = _resource(_block())
        del rsrc["methods"]["instance_attrs"]
        paths = _openapi(rsrc)["paths"]

        self.assertIn(VALUE_PATH, paths)
        self.assertNotIn(ATTR_PATH, paths)

    def test_validation_responses(self):
        """Changing one value can break a rule, so the route advertises it."""
        rsrc = _resource(_block())
        rsrc["validations"] = {"rules": [{"name": "named", "expr": "has(self.name)"}]}
        path = _openapi(rsrc)["paths"][VALUE_PATH]

        self.assertIn(422, path["put"]["responses"])
        self.assertNotIn(422, path["get"]["responses"])

    def test_same_attribute_in_two_resources(self):
        """The items of two resources do not overwrite one another."""
        other = _resource(_block(items={"type": "object", "properties": {"x": {}}}))
        other["kind"] = "films"
        spec = _openapi(_resource(_block(items=_object_items())), other)

        self.assertEqual(_object_items(), spec["components"]["schemas"]["book_guest_authors_item"])
        self.assertIn("film_guest_authors_item", spec["components"]["schemas"])

    def test_embedded_resource_does_not_leak(self):
        """A resource embedded without its instances does not expose values of them."""
        parent = _resource()
        parent["kind"] = "libraries"
        parent["schema"]["key"]["name"] = "library_id"
        embedded = _resource(_block(items=_object_items()))["schema"]
        parent["schema"]["items"]["properties"]["book"] = {"schema": embedded}
        spec = _openapi(parent)

        self.assertFalse([path for path in spec["paths"] if path.endswith("{author}")])
        self.assertNotIn("extends_attribute", yaml.dump(spec))

    def test_input_is_left_alone(self):
        """Generating does not modify the resource data it is given."""
        rsrc = _resource(_block())
        before = copy.deepcopy(rsrc)
        _openapi(rsrc)

        self.assertEqual(before, rsrc)


class TestMethodsAndParams(unittest.TestCase):
    """Test the fixes that do not depend on the flag."""

    def test_empty_resource_methods_is_none(self):
        """An empty list generates nothing, where leaving it out generates everything."""
        rsrc = _resource()
        rsrc["methods"]["resource"] = []
        spec = _openapi(rsrc)
        self.assertNotIn("/v1/books", spec["paths"])
        self.assertIn("/v1/books/{book_id}", spec["paths"])
        self.assertNotIn("CreateBook", spec["components"]["schemas"])

        del rsrc["methods"]["resource"]
        self.assertEqual(set(openapi.RSRC_HTTP_METHODS), set(_openapi(rsrc)["paths"]["/v1/books"]))

    def test_empty_methods_in_the_other_generators(self):
        """The CLI and streamlit generators read an empty list the same way."""
        rsrc = _resource()
        rsrc["methods"].update({"resource": [], "instance": []})
        for module in (cli, cli_rust, streamlit):
            with self.subTest(module=module.__name__):
                ops = module.get_ops(rsrc, "/v1/books", keys=[])
                self.assertEqual({"resource": [], "instance": []}, ops)

    def test_key_has_to_be_in_the_path(self):
        """A key whose name is merely part of another segment is not a parameter."""
        keys = [{"name": "book_id"}, {"name": "author"}]
        names = [param["name"] for param in openapi.get_params(ATTR_PATH, "get", {}, keys=keys)]

        self.assertEqual(["book_id"], names)


class TestOtherGenerators(unittest.TestCase):
    """Test that the generators without per-value support ignore the block."""

    def test_asyncapi_and_streamlit_ignore_it(self):
        """The output is what it would be without the block."""
        for module in (asyncapi, streamlit):
            for items in ({"type": "string"}, _object_items()):
                with self.subTest(module=module.__name__, items=items):
                    outputs = [
                        module.generate([rsrc], "Title", "Desc", "Summary", "1.0")
                        for rsrc in (_resource(), _resource(_block(items=items)))
                    ]
                    self.assertEqual(*outputs)

    def test_asyncapi_names_top_level_resources(self):
        """A top level resource is named by its kind, with or without query params."""
        rsrc = _resource()
        del rsrc["default_query_params"]
        spec = yaml.safe_load(asyncapi.generate([rsrc], "Title", "Desc", "Summary", "1.0"))

        message = spec["channels"]["/v1/books"]["subscribe"]["message"]
        self.assertEqual("books", message["name"])
        self.assertEqual("#/components/schemas/books", message["payload"]["items"]["$ref"])

    def test_server_does_not_act_on_the_parent(self):
        """Removing a value must not be taken for removing the resource."""
        rsrc = _resource(_block(methods={"instance": ["get", "head", "put", "delete"]}))
        ops = server_rust.operations(_openapi(rsrc), {})["books"]["operations"]

        values = [op for op in ops if op["path"] == VALUE_PATH]
        self.assertEqual(4, len(values))
        self.assertEqual({None}, {op["action"] for op in values})
        remove = next(op for op in ops if op["name"] == "v1_books_book_id_delete")
        self.assertEqual("remove", remove["action"])


class TestPythonCli(unittest.TestCase):
    """Test the nested commands of the python CLI."""

    def test_nested_commands(self):
        """Both outputs parse, and have the group and its commands."""
        for items in ({"type": "string"}, _object_items()):
            rsrc = _resource(_block(items=items))
            for content in (_cli(cli, rsrc), _cli(cli, rsrc, True)["books"]):
                ast.parse(content)
                self.assertIn('@books.group("guest-authors")', content)
                for name in ("add", "get", "remove"):
                    self.assertIn(f'@books_guest_authors_commands.command("{name}")', content)
                self.assertIn('"--dry-run/--no-dry-run"', content)

    def test_arguments_are_in_path_order(self):
        """The parent comes first, though 'author' sorts before 'book_id'."""
        content = _cli(cli, _resource(_block()))

        self.assertIn("guest_authors_author_delete(ctx_obj, book_id, author, dry_run)", content)

    def test_body(self):
        """An item with more to it than its key is sent as a body, key included."""
        content = _cli(cli, _resource(_block(items=_object_items())))

        self.assertIn(
            "from pkg.client.models import book_guest_authors_item as "
            "book_guest_authors_item_model",
            content,
        )
        self.assertIn("book_guest_authors_item_model.BookGuestAuthorsItem(", content)
        self.assertIn('"author": author', content)

    def test_attribute_keeps_its_option(self):
        """The option for the whole attribute is still a list of strings."""
        content = _cli(cli, _resource(_block(items=_object_items())))

        self.assertIn('"--guest-authors", help="Guests", type=cli.StrList', content)


class TestRustCli(unittest.TestCase):
    """Test the nested commands of the rust CLI."""

    def test_nested_commands(self):
        """Both outputs have the group, its commands and their handlers."""
        rsrc = _resource(_block())
        for content in (_cli(cli_rust, rsrc), _cli(cli_rust, rsrc, True)["books"]):
            self.assertIn('#[command(subcommand, name = "guest-authors")]', content)
            self.assertIn("GuestAuthors(BooksGuestAuthorsCommands)", content)
            for name in ("add", "get", "remove"):
                self.assertIn(f"pub async fn handle_books_guest_authors_{name}(", content)

    def test_client_argument_order(self):
        """The client takes the body, then what is required, then what is not."""
        rsrc = _resource(_block(items=_object_items()))
        groups = cli_rust.get_attr_groups(
            attr_routes.lift([rsrc], keep=True)[0],
            "book",
            "/v1/books/{book_id}",
            [rsrc["schema"]["key"]],
        )
        args = {op["name"]: op["client_args"] for op in groups[0]["operations"]}

        self.assertEqual(["req_body", "&args.book_id", "&args.author"], args["add"])
        self.assertEqual(["&args.book_id", "&args.author", "args.dry_run"], args["remove"])

    def test_single_file_resource_is_a_subcommand(self):
        """clap needs to be told that a resource holds subcommands of its own."""
        content = _cli(cli_rust, _resource())

        self.assertIn("#[command(subcommand)]\n    BOOKS(BooksCommands)", content)


class TestInvalid(unittest.TestCase):
    """Test that a block that makes no sense is rejected with a reason."""

    def _assert_rejected(self, rsrc: dict, message: str):
        with self.assertRaisesRegex(attr_routes.InvalidAttributeRoutes, message):
            _openapi(rsrc)

    def test_block(self):
        """Anything the block is missing, or cannot have, is named."""
        for overrides, message in (
            ({"key": None}, "needs a 'key'"),
            ({"items": {}}, "needs 'items' with a 'type'"),
            ({"methods": {}}, "at least one method"),
            ({"methods": {"instance": []}}, "at least one method"),
            ({"methods": {"instance": ["patch"]}}, "does not support patch"),
            ({"methods": {"resource": ["get"], "instance": ["get"]}}, "methods.resource must"),
            ({"key": {"name": "book_id"}}, "already used"),
        ):
            with self.subTest(overrides=overrides):
                self._assert_rejected(_resource(_block(**overrides)), message)

    def test_attribute_without_a_type(self):
        """There has to be an attribute to extend."""
        rsrc = _resource()
        rsrc["schema"]["items"]["properties"]["guest_authors"] = {"schema": _block()}

        self._assert_rejected(rsrc, "no 'type' of its own")

    def test_flag_is_a_boolean(self):
        """The meta-schema takes the flag, as long as it is a boolean."""
        firestone_rsrc.validate(_resource(_block()))
        with self.assertRaises(jsonschema.ValidationError):
            firestone_rsrc.validate(_resource(_block(extends_attribute="yes")))


if __name__ == "__main__":
    unittest.main()
