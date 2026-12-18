// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::{BOOKS, at, books_with_authors, map_at, yaml};

fn problem(change: impl Fn(&Map)) -> String {
    let resource = yaml(BOOKS);
    change(&resource);
    validate(&resource.into())
        .expect_err("this is not valid")
        .to_string()
}

#[test]
fn valid_resources() {
    validate(&yaml(BOOKS).into()).unwrap();
    validate(&books_with_authors("{}").into()).unwrap();
}

#[test]
fn problems_say_what_and_where() {
    let required = problem(|resource| _ = resource.remove("kind"));
    assert!(
        required.contains("'kind' is a required property"),
        "{required}"
    );
    let unknown = problem(|resource| resource.set("kinds", "x"));
    assert!(
        unknown.contains("kinds: there is no such property"),
        "{unknown}"
    );
    let kind = problem(|resource| resource.set("kind", 1_i128));
    assert!(kind.contains("kind: 1 is not of type 'string'"), "{kind}");
    let method = problem(|resource| map_at(resource, "methods").set("resource", vec!["fetch"]));
    assert!(
        method.contains("methods.resource[0]: 'fetch' is not one of"),
        "{method}"
    );
}

#[test]
fn the_flag_is_a_boolean() {
    let err = validate(&books_with_authors("{extends_attribute: 'yes'}").into())
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("extends_attribute: 'yes' is not of type 'boolean'"),
        "{err}"
    );
}

#[test]
fn identifiers() {
    assert!(is_identifier("_a1"));
    assert!(!is_identifier("1a") && !is_identifier("") && !is_identifier("a-b"));
}

/// Walk the meta-schema: every keyword, type and pattern in it has to be one this knows.
fn check_known(schema: &Map, at: &str) {
    const KEYWORDS: [&str; 8] = [
        "type",
        "enum",
        "items",
        "required",
        "properties",
        "patternProperties",
        "additionalProperties",
        "key",
    ];
    const NOTES: [&str; 6] = [
        "$schema",
        "$id",
        "title",
        "description",
        "default",
        "examples",
    ];
    const TYPES: [&str; 5] = ["object", "array", "string", "boolean", "integer"];
    for (key, value) in schema.entries() {
        let key = key.to_string();
        let path = format!("{at}/{key}");
        assert!(
            KEYWORDS.contains(&key.as_str()) || NOTES.contains(&key.as_str()),
            "{path} is not implemented"
        );
        match (key.as_str(), &value) {
            ("type", Node::Str(kind)) => assert!(TYPES.contains(&&**kind), "{path}: {kind}"),
            ("items" | "additionalProperties", Node::Map(schema)) => check_known(schema, &path),
            ("additionalProperties", value) => assert!(matches!(value, Node::Bool(_)), "{path}"),
            ("properties" | "patternProperties", Node::Map(schemas)) => {
                for (name, schema) in schemas.entries() {
                    let name = name.to_string();
                    assert!(
                        key == "properties" || [ANY_NAME, IDENTIFIER].contains(&name.as_str()),
                        "{path}: {name}"
                    );
                    check_known(&schema.to_map(), &format!("{path}/{name}"));
                }
            }
            (_, value) => assert!(!value.is_null(), "{path}"),
        }
    }
}

#[test]
fn the_schema_uses_nothing_that_is_not_implemented() {
    let schema = yaml(RESOURCE_SCHEMA);
    assert!(at(&schema, "properties/kind").is_some());
    check_known(&schema, "");
}
