// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::spec::{key_names, rules};
use crate::testing::{BOOKS, PROJECT, books_with_authors, document, map_at, properties, yaml};

fn described(resource: Map) -> Map {
    let document = document(&[resource]).unwrap();
    map_at(&traits(&document, &Map::default()).unwrap(), "books")
}

fn operation(described: &Map, name: &str) -> Map {
    let operations = maps(described.list("operations"));
    operations
        .into_iter()
        .find(|operation| operation.str("name").as_deref() == Some(name))
        .expect("it is there")
}

fn with_methods(methods: &str) -> Map {
    let books = yaml(BOOKS);
    books.remove("security");
    books.set("methods", yaml(methods));
    books
}

fn needs(resource: Map) -> Vec<String> {
    let document = document(&[resource]).unwrap();
    let context = Map::default();
    set_needs(&context, &traits(&document, &Map::default()).unwrap());
    context
        .keys()
        .into_iter()
        .filter(|key| context.truthy(key))
        .collect()
}

fn files(resource: &Map, title: &str) -> Vec<(String, String)> {
    let ruleset = rules::extract(std::slice::from_ref(resource)).unwrap();
    generate(
        std::slice::from_ref(resource),
        Project {
            title,
            description: title,
            ..PROJECT
        },
        "app",
        "api",
        &ruleset,
    )
    .unwrap()
}

#[test]
fn names_are_those_of_openapi_generator() {
    assert_eq!(variant("200", "Response for OK"), "Status200_ResponseForOK");
    assert_eq!(
        variant("default", "Default HEAD response"),
        "Status0_DefaultHEADResponse"
    );
    let described = described(yaml(BOOKS));
    assert_eq!(described.str("trait").as_deref(), Some("Books"));
    assert_eq!(
        operation(&described, "v1_books_get")
            .str("response")
            .as_deref(),
        Some("V1BooksGetResponse")
    );
}

#[test]
fn types() {
    for (schema, expected) in [
        ("{type: string}", "String"),
        ("{type: integer}", "i32"),
        ("{type: integer, format: int64}", "i64"),
        ("{type: number}", "f64"),
        ("{type: number, format: float}", "f32"),
        ("{type: boolean}", "bool"),
        ("{type: object}", "serde_json::Value"),
        ("{$ref: '#/components/schemas/book_tag'}", "models::BookTag"),
        (
            "{type: array, items: {$ref: '#/x/book_tag'}}",
            "Vec<models::BookTag>",
        ),
        ("{type: array, items: {type: integer}}", "Vec<i32>"),
    ] {
        let operation = yaml(&format!(
            "requestBody: {{content: {{application/json: {{schema: {schema}}}}}}}"
        ));
        assert_eq!(body_type(&operation).as_deref(), Some(expected), "{schema}");
    }
    assert_eq!(body_type(&Map::default()), None);
}

#[test]
fn what_handlers_do() {
    let described = described(yaml(BOOKS));
    for (name, action) in [
        ("v1_books_get", Some("list")),
        ("v1_books_post", Some("create")),
        ("v1_books_book_id_get", Some("fetch")),
        ("v1_books_book_id_put", Some("update")),
        ("v1_books_book_id_delete", Some("remove")),
        ("v1_books_book_id_name_get", Some("attr_get")),
        ("v1_books_book_id_name_put", Some("attr_set")),
        ("v1_books_book_id_name_head", Some("head")),
    ] {
        assert_eq!(
            operation(&described, name).str("action").as_deref(),
            action,
            "{name}"
        );
    }
}

#[test]
fn nothing_is_guessed_at() {
    assert_eq!(action("attribute", "post", true), None);
    assert_eq!(action("attribute", "patch", true), None);
    assert_eq!(action("collection", "delete", true), None);
    assert_eq!(action("instance", "put", false), None);
    assert_eq!(action("instance", "patch", true), Some("update"));
    assert_eq!(action("attribute", "delete", false), Some("attr_remove"));
}

#[test]
fn removing_a_value_does_not_remove_the_resource() {
    let described = described(books_with_authors(
        "{methods: {instance: [get, head, put, delete]}}",
    ));
    let operations = maps(described.list("operations"));
    let values: Vec<_> = operations
        .iter()
        .filter(|operation| operation.str("shape").as_deref() == Some("embedded"))
        .collect();
    assert_eq!(values.len(), 4);
    assert!(values.iter().all(|operation| !operation.truthy("action")));
}

#[test]
fn only_what_is_used_is_imported() {
    assert_eq!(
        needs(with_methods("{resource: [post]}")),
        ["needs_models", "needs_to_json", "needs_from_json"]
    );
    assert_eq!(
        needs(with_methods("{resource: [get]}")),
        ["needs_value", "needs_models", "needs_from_json"]
    );
    assert_eq!(needs(with_methods("{resource: [head]}")), ["needs_models"]);
    assert!(needs(yaml(BOOKS)).contains(&"secured".to_owned()));
}

#[test]
fn a_create_returns_its_key_if_the_model_has_it() {
    assert!(!described(yaml(BOOKS)).truthy("key_field"));
    let books = yaml(BOOKS);
    properties(&books).set("book_id", yaml("{type: string}"));
    let described = described(books);
    assert_eq!(described.str("key_field").as_deref(), Some("book_id"));
    assert_eq!(
        operation(&described, "v1_books_book_id_get")
            .str("test_path")
            .as_deref(),
        Some("/v1/books/test-key")
    );
}

#[test]
fn the_sample_body_satisfies_the_model() {
    let books = yaml(BOOKS);
    let attributes = "{s: {type: string}, i: {type: integer}, n: {type: number}, b: {type: boolean}, a: {type: array}, e: {type: string, enum: [x1, x2]}}";
    map_at(&books, "schema/items").set("properties", yaml(attributes));
    map_at(&books, "schema/items").set("required", vec!["s", "i", "n", "b", "a", "e"]);
    let expected = r#"{"s": "x", "i": 1, "n": 1.5, "b": true, "a": [], "e": "x1"}"#;
    assert_eq!(
        described(books).str("sample_body").as_deref(),
        Some(expected)
    );
}

#[test]
fn versions() {
    for (version, expected) in [
        ("1.0", "1.0.0"),
        ("v2", "2.0.0"),
        ("1.2.3.4", "1.2.3"),
        ("beta", "0.1.0"),
        ("", "0.1.0"),
    ] {
        assert_eq!(crate_version(version), expected);
    }
}

#[test]
fn files_depend_on_the_resource() {
    let names = |resource: &Map| {
        files(resource, "T")
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>()
    };
    let open = names(&with_methods("{resource: [head]}"));
    assert_eq!(
        open,
        [
            "src/handlers.rs",
            "src/lib.rs",
            "Cargo.toml",
            "src/main.rs",
            "src/error.rs",
            "src/backend.rs"
        ]
    );
    let books = yaml(BOOKS);
    books.set("validations", yaml("{rules: [{name: r, expr: 'true'}]}"));
    let all = names(&books);
    for name in GENERATED
        .iter()
        .chain(&SCAFFOLD)
        .chain(&["src/resolver.rs", "src/validation/rules.rs"])
    {
        assert!(all.iter().any(|found| found == name), "{name}");
    }
    let parameters = key_names(&maps(
        map_at(&document(&[books]).unwrap(), "paths/~1v1~1books/get").list("parameters"),
    ));
    assert_eq!(parameters, ["genre", "limit"]);
}

#[test]
fn a_title_cannot_break_out() {
    let files = files(&yaml(BOOKS), "A \"title\" {x}\nnext");
    let content = |wanted: &str| &files.iter().find(|(name, _)| name == wanted).unwrap().1;
    assert!(content("Cargo.toml").contains(r#"A \"title\" {x}\nnext"#));
    assert!(content("src/main.rs").contains(r#"A \"title\" {{x}}\nnext"#));
}
