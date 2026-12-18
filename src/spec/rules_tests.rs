// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::{BOOKS, at, document, map_at, properties, yaml};

fn people() -> Map {
    let people = yaml(BOOKS);
    people.set("kind", "people");
    map_at(&people, "schema/key").set("name", "person_id");
    people
}

fn with_reference(references: &str) -> Map {
    let books = yaml(BOOKS);
    map_at(&properties(&books), "name").set(
        "references",
        yaml(&format!("references: {references}"))
            .get("references")
            .unwrap(),
    );
    books
}

fn with_rules(rules: &str) -> Map {
    let books = yaml(BOOKS);
    books.set("validations", yaml(&format!("rules: {rules}")));
    books
}

fn rules_of(resources: &[Map]) -> Vec<Map> {
    maps(extract(resources).unwrap().list("books"))
}

#[test]
fn no_rules_is_nothing() {
    assert!(extract(&[yaml(BOOKS)]).unwrap().is_empty());
    let ignored = with_reference("{kind: people, on_missing: ignore}");
    assert_eq!(rules_of(&[ignored, people()]), Vec::<Map>::new());
}

#[test]
fn a_reference_is_up_to_two_rules() {
    let rules = rules_of(&[
        with_reference("{kind: people, immutable: true, value: name.id}"),
        people(),
    ]);
    assert_eq!(
        spec::key_names(&rules),
        ["name_must_exist", "name_is_immutable"]
    );
    assert_eq!(at(&rules[0], "refs/0/key"), Some("person_id".into()));
    assert_eq!(at(&rules[0], "refs/0/value"), Some("name.id".into()));
    assert_eq!(
        at(&rules[0], "error/message"),
        Some("No people found with person_id '{self.name.id}'.".into())
    );
    assert_eq!(
        (at(&rules[0], "error/status"), at(&rules[1], "error/status")),
        (Some(Node::Int(422)), Some(Node::Int(409)))
    );
    assert_eq!(
        rules[1].list("methods").unwrap(),
        ON_UPDATE.map(Node::from).into_iter().collect()
    );
}

#[test]
fn an_expression_has_defaults() {
    let rules = rules_of(&[with_rules(
        "[{name: r, expr: 'true', examples: [{expect: pass}]}]",
    )]);
    let expected = "{status: 422, message: Validation rule 'r' failed.}";
    assert_eq!(rules[0].map("error"), Some(yaml(expected)));
    assert_eq!(rules[0].list("methods").unwrap().len(), ON_WRITE.len());
    assert_eq!(
        at(&rules[0], "examples/0"),
        Some(yaml("{self: {}, old: , refs: {}, ctx: {}, expect: pass}").into())
    );
}

#[test]
fn lookups_find_their_key() {
    let rules =
        "[{name: r, expr: 'true', refs: {who: {kind: people, value: a.b, optional: true}}}]";
    let found = rules_of(&[with_rules(rules), people()]);
    let expected = "{name: who, kind: people, key: person_id, value: a.b, optional: true}";
    assert_eq!(at(&found[0], "refs/0"), Some(yaml(expected).into()));
}

#[test]
fn references_that_make_no_sense() {
    for (references, message) in [
        ("x", "must be a mapping"),
        ("{}", "a 'kind' is required"),
        ("{kind: people, on_missing: maybe}", "not 'maybe'"),
        (
            "{kind: people, immutible: true}",
            "unknown key(s) immutible",
        ),
        ("{kind: elsewhere}", "not one of the resources given"),
    ] {
        let err = extract(&[with_reference(references), people()])
            .expect_err(references)
            .to_string();
        assert!(
            err.contains(message) && err.contains("books.name.references"),
            "{references}: {err}"
        );
    }
    let keyless = people();
    map_at(&keyless, "schema").remove("key");
    let err = extract(&[with_reference("{kind: people}"), keyless])
        .unwrap_err()
        .to_string();
    assert!(err.contains("has no schema key"), "{err}");
    extract(&[with_reference("{kind: elsewhere, key: id}")]).unwrap();
}

#[test]
fn rules_that_make_no_sense() {
    for (rules, message) in [
        ("[x]", "each rule must be a mapping"),
        ("[{}]", "needs a 'name'"),
        ("[{name: r}]", "an 'expr' is required"),
        ("[{name: r, expr: a, when: b}]", "unknown key(s) when"),
        ("[{name: r, expr: a, methods: []}]", "non-empty list"),
        (
            "[{name: r, expr: a, methods: [get]}]",
            "cannot validate on get",
        ),
        (
            "[{name: r, expr: a, refs: [b]}]",
            "'refs' must be a mapping",
        ),
        (
            "[{name: r, expr: a, refs: {b: c}}]",
            "ref 'b' must be a mapping",
        ),
        (
            "[{name: r, expr: a, refs: {b c: {kind: people, value: x}}}]",
            "must be a valid identifier",
        ),
        (
            "[{name: r, expr: a, refs: {b: {value: x}}}]",
            "a 'kind' is required",
        ),
        (
            "[{name: r, expr: a, refs: {b: {kind: people}}}]",
            "a 'value' is required",
        ),
        (
            "[{name: r, expr: a, refs: {b: {kind: people, value: x, optional: 1}}}]",
            "must be true or false",
        ),
        (
            "[{name: r, expr: a, error: x}]",
            "'error' must be a mapping",
        ),
        (
            "[{name: r, expr: a, error: {status: 200}}]",
            "200 is not a 4xx or 5xx",
        ),
        (
            "[{name: r, expr: a, error: {status: '422'}}]",
            "is not a 4xx or 5xx",
        ),
        (
            "[{name: r, expr: a, examples: x}]",
            "'examples' must be a list",
        ),
        (
            "[{name: r, expr: a, examples: [x]}]",
            "example 0: must be a mapping",
        ),
        (
            "[{name: r, expr: a, examples: [{expect: maybe}]}]",
            "not 'maybe'",
        ),
        (
            "[{name: r, expr: a}, {name: r, expr: b}]",
            "duplicate rule name(s) r;",
        ),
    ] {
        let err = extract(&[with_rules(rules), people()])
            .expect_err(rules)
            .to_string();
        assert!(err.contains(message), "{rules}: {err}");
    }
    let books = yaml(BOOKS);
    books.set("validations", "x");
    assert!(extract(&[books]).is_err());
}

#[test]
fn a_reference_in_an_embedded_resource_is_not_enforced_but_taken_out() {
    let libraries = yaml(BOOKS);
    let embedded = with_reference("{kind: people}").map("schema");
    properties(&libraries).set("novels", map! {"schema" => embedded});
    assert!(
        extract(std::slice::from_ref(&libraries))
            .unwrap()
            .is_empty()
    );
    let stripped = strip(std::slice::from_ref(&libraries)).remove(0);
    assert!(!crate::yaml_write::write(&stripped.into()).contains("references"));
    assert!(crate::yaml_write::write(&libraries.into()).contains("references"));
}

#[test]
fn the_document_advertises_the_failures() {
    let rules = "[{name: r, expr: 'true', methods: [put], error: {status: 403}, examples: [{expect: pass}]}]";
    let books = with_rules(rules);
    map_at(&properties(&books), "name").set("expose", false);
    let document = document(&[books]).unwrap();
    let response = |path: &str| at(&document, &format!("paths/~1v1~1books{path}/responses/403"));
    assert!(response("~1{book_id}/put").is_some());
    assert!(response("~1{book_id}~1guest_authors/put").is_some());
    assert!(response("~1{book_id}/get").is_none() && response("/post").is_none());
    assert!(at(&document, "components/schemas/ValidationProblem").is_some());
    let published = map_at(&document, "x-firestone-validations/books/0");
    assert!(!published.has("examples") && !published.has("field") && published.has("expr"));
}
