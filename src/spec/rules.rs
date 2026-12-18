// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! The optional, declarative validation rules of a resource.
//!
//! A resource can declare two kinds. `references` on a property is a relationship to
//! another resource, and comes down to `exists` and `immutable` rules. A `validations.rules`
//! list has rules of its own, each with the lookups it needs and a CEL expression over
//! `self`, `old`, `refs` and `ctx`.
//!
//! Both end up in the same form, which goes into the `OpenAPI` document as
//! `x-firestone-validations` and into the generated validation package. Firestone never
//! does a lookup itself: it only knows what each rule needs.

use super::{maps, text};
use crate::error::{Error, Result};
use crate::map;
use crate::node::{Key, List, Map, Node};
use crate::schema::is_identifier;
use crate::spec::attr_routes::deep_copies;
use crate::text::{display, literal};
use crate::{log, spec};

/// The component of the RFC 9457 problem document returned on failure.
pub const PROBLEM_COMPONENT: &str = "ValidationProblem";

/// The methods a rule can run on.
const RULE_METHODS: [&str; 4] = ["post", "put", "patch", "delete"];
const ON_WRITE: [&str; 3] = ["post", "put", "patch"];
const ON_UPDATE: [&str; 2] = ["put", "patch"];

const REFERENCE_KEYS: [&str; 6] = [
    "description",
    "immutable",
    "key",
    "kind",
    "on_missing",
    "value",
];
const RULE_KEYS: [&str; 7] = [
    "description",
    "error",
    "examples",
    "expr",
    "methods",
    "name",
    "refs",
];
const REF_KEYS: [&str; 4] = ["key", "kind", "optional", "value"];
const ERROR_KEYS: [&str; 2] = ["message", "status"];

const CONFLICT: i128 = 409;
const UNPROCESSABLE: i128 = 422;
const ERROR_STATUSES: std::ops::RangeInclusive<i128> = 400..=599;

fn invalid<T>(at: &str, what: &str) -> Result<T> {
    Err(Error::new(format!("{at}: {what}")))
}

/// Refuse a key firestone does not know.
fn check_keys(at: &str, data: &Map, allowed: &[&str]) -> Result<()> {
    let mut unknown = data.keys();
    unknown.retain(|key| !allowed.contains(&key.as_str()));
    unknown.sort();
    if unknown.is_empty() {
        return Ok(());
    }
    invalid(
        at,
        &format!(
            "unknown key(s) {}; expected one of {}",
            unknown.join(", "),
            allowed.join(", ")
        ),
    )
}

fn check_methods(at: &str, methods: &Node) -> Result<()> {
    let Some(methods) = methods.as_list().filter(|methods| !methods.is_empty()) else {
        return invalid(at, "'methods' must be a non-empty list of HTTP methods");
    };
    let mut bad: Vec<String> = methods.items().iter().map(display).collect();
    bad.retain(|method| !RULE_METHODS.contains(&method.as_str()));
    bad.sort();
    bad.dedup();
    if bad.is_empty() {
        return Ok(());
    }
    invalid(
        at,
        &format!(
            "cannot validate on {}; rules only run on {}",
            bad.join(", "),
            RULE_METHODS.join(", ")
        ),
    )
}

/// The key to look a resource up by when a reference does not say: that of its schema.
///
/// Firestone can only work this out for a resource it was given. Rather than hand the
/// resolver a lookup with no key and let it fail at request time, a reference to a resource
/// generated elsewhere has to say.
fn default_key(resources: &[Map], kind: &str, at: &str) -> Result<String> {
    let target = resources
        .iter()
        .rfind(|resource| resource.str("kind").as_deref() == Some(kind));
    let Some(target) = target else {
        return invalid(
            at,
            &format!(
                "references '{kind}', which is not one of the resources given to firestone, so its key cannot be \
                 worked out. Pass that resource file too, or give this reference an explicit 'key'."
            ),
        );
    };
    let key = target
        .map("schema")
        .and_then(|schema| schema.map("key"))
        .and_then(|key| key.text("name"));
    key.map(|key| key.to_string()).ok_or_else(|| {
        Error::new(format!(
            "{at}: references '{kind}', which has no schema key, so give this reference an explicit 'key'."
        ))
    })
}

fn lookup_key(given: &Map, resources: &[Map], kind: &str, at: &str) -> Result<Node> {
    match given.get("key").filter(Node::truthy) {
        Some(key) => Ok(key),
        None => default_key(resources, kind, at).map(Node::from),
    }
}

/// Bring one of a rule's lookups into its generated form.
fn lookup(at: &str, name: &str, given: &Node, resources: &[Map]) -> Result<Map> {
    let Some(given) = given.as_map() else {
        return invalid(at, &format!("ref '{name}' must be a mapping"));
    };
    let within = format!("{at}, ref '{name}'");
    check_keys(&within, given, &REF_KEYS)?;
    if !is_identifier(name) {
        return invalid(
            at,
            &format!(
                "ref name '{name}' must be a valid identifier, so that it can be referred to as refs.{name} in an \
                 expression"
            ),
        );
    }
    let Some(kind) = given.get("kind") else {
        return invalid(&within, "a 'kind' is required");
    };
    let Some(value) = given.get("value") else {
        return invalid(
            &within,
            "a 'value' is required, the dotted path in the request body holding the value to look up, e.g. \
             person.first_name",
        );
    };
    let optional = given.get("optional").unwrap_or(Node::Bool(false));
    if !matches!(optional, Node::Bool(_)) {
        return invalid(&within, "'optional' must be true or false");
    }
    Ok(map! {
        "name" => name,
        "kind" => kind.clone(),
        "key" => lookup_key(given, resources, &display(&kind), &within)?,
        "value" => value,
        "optional" => optional,
    })
}

/// Fill in the defaults of a rule's `error`.
fn failure(at: &str, given: Option<Node>, default_message: String) -> Result<Map> {
    let given = match given {
        None | Some(Node::Null) => Map::default(),
        Some(Node::Map(given)) => given,
        Some(_) => return invalid(at, "'error' must be a mapping"),
    };
    check_keys(&format!("{at}, error"), &given, &ERROR_KEYS)?;
    let status = given.get("status").unwrap_or(Node::Int(UNPROCESSABLE));
    if !matches!(status, Node::Int(status) if ERROR_STATUSES.contains(&status)) {
        return invalid(
            at,
            &format!(
                "error status {} is not a 4xx or 5xx status code",
                display(&status)
            ),
        );
    }
    Ok(map! {
        "status" => status,
        "message" => given.get("message").unwrap_or_else(|| default_message.into()),
    })
}

/// Turn the `references` of a property into rules.
fn reference_rules(kind: &str, prop: &str, given: &Node, resources: &[Map]) -> Result<Vec<Map>> {
    let at = format!("{kind}.{prop}.references");
    let Some(given) = given.as_map() else {
        return invalid(&at, "must be a mapping");
    };
    check_keys(&at, given, &REFERENCE_KEYS)?;
    let Some(target) = given.get("kind") else {
        return invalid(&at, "a 'kind' is required, the resource being referenced");
    };
    let on_missing = given.get("on_missing").unwrap_or_else(|| "reject".into());
    if !matches!(on_missing.as_str(), Some("reject" | "ignore")) {
        return invalid(
            &at,
            &format!(
                "on_missing must be 'reject' or 'ignore', not '{}'",
                display(&on_missing)
            ),
        );
    }

    let target_name = display(&target);
    let value = given.get("value").unwrap_or_else(|| prop.into());
    let value_name = display(&value);
    let key = lookup_key(given, resources, &target_name, &at)?;
    let mut rules = Vec::new();
    if on_missing.as_str() == Some("reject") {
        let description = given
            .get("description")
            .unwrap_or_else(|| format!("The referenced {target_name} must already exist.").into());
        let message = format!(
            "No {target_name} found with {} '{{self.{value_name}}}'.",
            display(&key)
        );
        rules.push(map! {
            "name" => format!("{prop}_must_exist"),
            "description" => description,
            "resource" => kind,
            "kind" => "exists",
            "field" => value.clone(),
            "methods" => ON_WRITE.to_vec(),
            "refs" => vec![map! {
                "name" => prop,
                "kind" => target,
                "key" => key,
                "value" => value.clone(),
                "optional" => false,
            }],
            "expr" => Node::Null,
            "error" => map! {"status" => UNPROCESSABLE, "message" => message},
            "examples" => List::default(),
        });
    }
    if given.truthy("immutable") {
        let message = format!("{value_name} is immutable and cannot be changed.");
        rules.push(map! {
            "name" => format!("{prop}_is_immutable"),
            "description" => format!("The reference to {target_name} cannot be changed after creation."),
            "resource" => kind,
            "kind" => "immutable",
            "field" => value,
            "methods" => ON_UPDATE.to_vec(),
            "refs" => List::default(),
            "expr" => Node::Null,
            "error" => map! {"status" => CONFLICT, "message" => message},
            "examples" => List::default(),
        });
    }
    Ok(rules)
}

/// Bring a rule's examples into the form the generated tests run.
fn examples(at: &str, given: Option<Node>) -> Result<Vec<Map>> {
    let Some(given) = given.filter(Node::truthy) else {
        return Ok(Vec::new());
    };
    let Some(given) = given.as_list() else {
        return invalid(at, "'examples' must be a list");
    };
    let mut examples = Vec::new();
    for (index, example) in given.items().iter().enumerate() {
        let at = format!("{at}, example {index}");
        let Some(example) = example.as_map() else {
            return invalid(&at, "must be a mapping");
        };
        let expect = example.get("expect").unwrap_or_default();
        if !matches!(expect.as_str(), Some("pass" | "fail")) {
            return invalid(
                &at,
                &format!(
                    "'expect' must be 'pass' or 'fail', not {}",
                    literal(&expect)
                ),
            );
        }
        let given = |key: &str| example.get(key).unwrap_or_else(|| Map::default().into());
        examples.push(map! {
            "self" => given("self"),
            "old" => example.get("old"),
            "refs" => given("refs"),
            "ctx" => given("ctx"),
            "expect" => expect,
        });
    }
    Ok(examples)
}

/// Bring an entry of `validations.rules` into its generated form.
fn expression_rule(kind: &str, given: &Node, resources: &[Map]) -> Result<Map> {
    let at = format!("{kind}.validations.rules");
    let Some(given) = given.as_map() else {
        return invalid(&at, "each rule must be a mapping");
    };
    let Some(name) = given.get("name").filter(Node::truthy) else {
        return invalid(&at, "every rule needs a 'name'");
    };
    let at = format!("{at}['{}']", display(&name));
    check_keys(&at, given, &RULE_KEYS)?;
    let Some(expr) = given.get("expr").filter(Node::truthy) else {
        return invalid(&at, "an 'expr' is required, a CEL expression to evaluate");
    };
    let methods = given
        .get("methods")
        .unwrap_or_else(|| ON_WRITE.to_vec().into());
    check_methods(&at, &methods)?;
    let lookups = match given.get("refs").filter(Node::truthy) {
        None => Map::default(),
        Some(Node::Map(lookups)) => lookups,
        Some(_) => return invalid(&at, "'refs' must be a mapping of name to lookup"),
    };
    let lookups = lookups
        .entries()
        .iter()
        .map(|(name, given)| lookup(&at, &name.to_string(), given, resources))
        .collect::<Result<Vec<Map>>>()?;
    let default_message = format!("Validation rule '{}' failed.", display(&name));
    Ok(map! {
        "name" => name,
        "description" => given.get("description"),
        "resource" => kind,
        "kind" => "expr",
        "field" => Node::Null,
        "methods" => methods.as_list().map(List::items),
        "refs" => lookups,
        "expr" => expr,
        "error" => failure(&at, given.get("error"), default_message)?,
        "examples" => examples(&at, given.get("examples"))?,
    })
}

/// Every property of a resource with its dotted path, those of embedded resources included.
fn all_properties(properties: &Map, prefix: &str) -> Vec<(String, Map)> {
    let mut found = Vec::new();
    for (name, prop) in properties.entries() {
        let Some(prop) = prop.as_map() else { continue };
        let path = format!("{prefix}{name}");
        found.push((path.clone(), prop.clone()));
        if let Some(nested) = prop.map("schema").as_ref().and_then(properties_of) {
            found.extend(all_properties(&nested, &format!("{path}.")));
        }
    }
    found
}

fn properties_of(schema: &Map) -> Option<Map> {
    schema.map("items")?.map("properties")
}

/// Extract the rules of every resource that declares any, by kind.
///
/// A resource without `references` or `validations` contributes nothing, so a project that
/// has neither gets an empty map.
///
/// # Errors
/// When a declaration makes no sense.
pub fn extract(resources: &[Map]) -> Result<Map> {
    let ruleset = Map::default();
    for resource in resources {
        let kind = text(resource, "kind")?;
        let mut rules = Vec::new();
        let properties = resource
            .map("schema")
            .as_ref()
            .and_then(properties_of)
            .unwrap_or_default();
        for (path, prop) in all_properties(&properties, "") {
            let Some(references) = prop.get("references") else {
                continue;
            };
            if !path.contains('.') {
                rules.extend(reference_rules(&kind, &path, &references, resources)?);
                continue;
            }
            // A reference is enforced on the resource that declares it. One inside an
            // embedded resource belongs to that resource, so say so rather than drop it
            // without a word.
            log::warn(&format!(
                "{kind}: the 'references' on {path} is inside an embedded resource, so it is not enforced when \
                 validating {kind}. A reference is only enforced on the resource that declares it."
            ));
        }

        let validations = match resource.get("validations").filter(Node::truthy) {
            None => Map::default(),
            Some(Node::Map(validations)) => validations,
            Some(_) => return invalid(&format!("{kind}.validations"), "must be a mapping"),
        };
        check_keys(&format!("{kind}.validations"), &validations, &["rules"])?;
        for rule in validations.list("rules").unwrap_or_default().items() {
            rules.push(expression_rule(&kind, &rule, resources)?);
        }
        check_names(&kind, &rules)?;
        if !rules.is_empty() {
            ruleset.set(kind, rules);
        }
    }
    Ok(ruleset)
}

fn check_names(kind: &str, rules: &[Map]) -> Result<()> {
    let mut names: Vec<String> = rules
        .iter()
        .filter_map(|rule| rule.get("name"))
        .map(|n| display(&n))
        .collect();
    names.sort();
    let mut twice: Vec<String> = names
        .windows(2)
        .filter(|pair| pair[0] == pair[1])
        .map(|pair| pair[0].clone())
        .collect();
    twice.dedup();
    if twice.is_empty() {
        return Ok(());
    }
    let what = format!(
        "duplicate rule name(s) {}; rule names must be unique within a resource",
        twice.join(", ")
    );
    invalid(kind, &what)
}

/// Copy the resources without anything about validation.
///
/// `references` and `validations` are firestone's, not JSON Schema, so they are taken out
/// before the resources reach any generator.
pub fn strip(resources: &[Map]) -> Vec<Map> {
    let copies = deep_copies(resources);
    for resource in &copies {
        resource.remove("validations");
        let properties = resource
            .map("schema")
            .as_ref()
            .and_then(properties_of)
            .unwrap_or_default();
        // Embedded resources included, or a reference left behind in one would be copied
        // into the components of the document
        for (_, prop) in all_properties(&properties, "") {
            prop.remove("references");
        }
    }
    copies
}

/// The methods at least one of the rules runs on, sorted.
pub fn methods_with_rules(rules: &List) -> Vec<String> {
    let mut methods: Vec<String> = maps(Some(rules.clone()))
        .iter()
        .flat_map(|rule| rule.list("methods").unwrap_or_default().items())
        .map(|method| display(&method))
        .collect();
    methods.sort();
    methods.dedup();
    methods
}

/// The responses for a method the rules run on, by status.
pub fn problem_responses(rules: &List, method: &str) -> Map {
    let mut statuses: Vec<i128> = maps(Some(rules.clone()))
        .iter()
        .filter(|rule| {
            rule.list("methods")
                .is_some_and(|methods| methods.has(method))
        })
        .filter_map(|rule| match rule.map("error")?.get("status") {
            Some(Node::Int(status)) => Some(status),
            _ => None,
        })
        .collect();
    statuses.sort_unstable();
    let response = |status| {
        let schema = map! {"$ref" => format!("#/components/schemas/{PROBLEM_COMPONENT}")};
        let response = map! {
            "description" => "One or more validation rules failed",
            "content" => map! {"application/problem+json" => map! {"schema" => schema}},
        };
        (Key::Int(status), Node::Map(response))
    };
    statuses.into_iter().map(response).collect()
}

fn described(kind: &str, description: &str) -> Map {
    map! {"type" => kind, "description" => description}
}

/// The RFC 9457 problem document returned when a rule fails.
pub fn problem_component() -> Map {
    let violation = map! {
        "type" => "object",
        "properties" => map! {
            "rule" => described("string", "The name of the rule."),
            "resource" => described("string", "The resource validated."),
            "field" => described("string", "The field the rule applies to, if any."),
            "message" => described("string", "Why the rule failed."),
        },
        "required" => vec!["rule", "resource", "message"],
    };
    let violations = described("array", "Every rule that failed for this request.");
    violations.set("items", violation);
    let component = described(
        "object",
        "An RFC 9457 problem detail, returned when one or more validation rules fail.",
    );
    component.set(
        "properties",
        map! {
            "type" => map! {"type" => "string", "default" => "about:blank"},
            "title" => described("string", "A short summary of the problem."),
            "status" => described("integer", "The HTTP status code."),
            "detail" => described("string", "The first violation's message."),
            "violations" => violations,
        },
    );
    component.set("required", vec!["title", "status", "violations"]);
    component
}

/// The rules as the `OpenAPI` document publishes them: without what a rule does not use,
/// and without its examples, which are test data rather than part of the API.
pub fn published(ruleset: &Map) -> Map {
    let trim = |rule: Map| -> Node {
        let is_empty = |value: &Node| match value {
            Node::Null => true,
            Node::List(list) => list.is_empty(),
            Node::Map(map) => map.is_empty(),
            _ => false,
        };
        let mut entries = rule.entries();
        entries.retain(|(key, value)| key.to_string() != "examples" && !is_empty(value));
        Node::Map(entries.into_iter().collect())
    };
    ruleset
        .entries()
        .into_iter()
        .map(|(kind, rules)| {
            (
                kind,
                spec::maps(rules.as_list().cloned())
                    .into_iter()
                    .map(trim)
                    .collect::<Node>(),
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod rules_tests;
