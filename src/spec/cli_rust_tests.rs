// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::{BOOKS, PROJECT, at, books_with_authors, map_at, properties, yaml};

fn client(resources: &[Map], as_modules: bool) -> Result<Files> {
    let template = Template::load(None, if as_modules { MODULE } else { SINGLE }).unwrap();
    generate(
        resources,
        PROJECT,
        "pkg",
        "pkg.client",
        &template,
        as_modules,
    )
}

fn with_property(name: &str, schema: &str) -> Map {
    let books = yaml(BOOKS);
    properties(&books).set(name, yaml(schema));
    books
}

/// What an option of the update command becomes in the request body.
fn conversion(resource: &Map, op: &str, name: &str) -> String {
    let described = describe(&lifted(resource), "pkg.client").unwrap();
    let operations =
        ["resource", "instance"].map(|level| maps(map_at(&described, "operations").list(level)));
    let operation = operations
        .iter()
        .flatten()
        .find(|operation| operation.str("name").as_deref() == Some(op));
    let attrs = maps(operation.unwrap().list("attrs"));
    let attr = attrs
        .iter()
        .find(|attr| attr.str("name").as_deref() == Some(name))
        .unwrap();
    text(attr, "body_conversion").unwrap()
}

fn lifted(resource: &Map) -> Map {
    attr_routes::lift(std::slice::from_ref(resource), true)
        .unwrap()
        .remove(0)
}

#[test]
fn names() {
    assert_eq!(snake_case("zip code-x"), "zip_code_x");
    assert_eq!(snake_case("type"), "r#type");
    assert_eq!(pascal_case("in-progress now_x"), "InProgressNowX");
}

#[test]
fn types() {
    for (schema, expected) in [
        ("{type: string}", "String"),
        ("{type: integer}", "i64"),
        ("{type: number}", "f64"),
        ("{type: boolean}", "bool"),
        ("{type: object}", "String"),
        ("{type: array, items: {type: object}}", "String"),
        ("{type: array, items: {type: string}}", "Vec<String>"),
        (
            "{type: array, items: {type: string, enum: [a]}}",
            "Vec<String>",
        ),
        ("{type: string, enum: [a-b, c]}", "MyStateEnum"),
    ] {
        let param = map! {"name" => "my_state", "schema" => yaml(schema)};
        let attr = attr(&param, &Attrs::default()).unwrap();
        assert_eq!(attr.str("type").as_deref(), Some(expected), "{schema}");
    }
    let param = yaml("{name: s, default: a, schema: {type: string, enum: [in-progress]}}");
    let described = attr(
        &param,
        &Attrs {
            keys: &["s".to_owned()],
            required: None,
        },
    )
    .unwrap();
    assert_eq!(
        at(&described, "enum_variants/0/name"),
        Some("InProgress".into())
    );
    assert_eq!(at(&described, "default"), Some("a".into()));
    assert!(described.truthy("argument"));
}

#[test]
fn request_bodies() {
    let item = yaml(BOOKS);
    map_at(&item, "schema/items").set("required", vec!["count", "owner"]);
    for (schema, op, expected) in [
        ("{type: integer}", "create", "args.count as i32"),
        ("{type: integer}", "update", "args.count.map(|v| v as i32)"),
        ("{type: boolean}", "create", "args.count"),
        ("{type: number}", "create", "args.count.clone()"),
        ("{type: string}", "create", "args.count.clone()"),
        (
            "{type: string, expose: false}",
            "create",
            "Some(serde_json::Value::String(args.count.clone()))",
        ),
        (
            "{type: string, expose: false}",
            "update",
            "args.count.as_ref().map(|s| Some(serde_json::Value::String(s.clone())))",
        ),
        ("{type: string, default: x}", "update", "args.count.clone()"),
        ("{type: string, enum: [a]}", "create", "ENUM_MATCH"),
        (
            "{type: array, items: {type: string, enum: [a]}}",
            "create",
            "ENUM_ARRAY_MATCH",
        ),
    ] {
        properties(&item).set("count", yaml(schema));
        assert_eq!(conversion(&item, op, "count"), expected, "{schema} {op}");
    }
    let optional = with_property("count", "{type: string, default: x}");
    assert_eq!(
        conversion(&optional, "create", "count"),
        "Some(args.count.clone())"
    );
}

#[test]
fn json_options_are_parsed_into_the_type_of_their_field() {
    let item = yaml(BOOKS);
    map_at(&item, "schema/items").set("required", vec!["tags"]);
    let parse = |text: &str| {
        format!("serde_json::from_str({text}).map_err(|e| format!(\"--tags: {{e}}\"))")
    };
    for schema in [
        // A map, a list of objects, a list of maps, and another resource
        "{type: object, additionalProperties: {type: string}}",
        "{type: array, items: {type: object, properties: {name: {type: string}}}}",
        "{type: array, items: {type: object}}",
        "{type: array, key: {name: x}, items: {type: object}}",
    ] {
        properties(&item).set("tags", yaml(schema));
        assert_eq!(
            conversion(&item, "create", "tags"),
            format!("{}?", parse("&args.tags")),
            "{schema}"
        );
        assert_eq!(
            conversion(&item, "update", "tags"),
            format!("args.tags.as_deref().map(|s| {}).transpose()?", parse("s")),
            "{schema}"
        );
        let optional = with_property("tags", schema);
        assert_eq!(
            conversion(&optional, "create", "tags"),
            format!("args.tags.as_deref().map(|s| {}).transpose()?", parse("s")),
            "{schema}"
        );
    }
    // A default makes the option no Option when creating
    let defaulted = with_property("tags", "{type: object, default: x}");
    assert_eq!(
        conversion(&defaulted, "create", "tags"),
        format!("Some({}?)", parse("&args.tags"))
    );
    // The option of a keyword is named without the r#
    let keyword = with_property("type", "{type: object}");
    assert!(conversion(&keyword, "create", "type").contains("\"--type: {e}\""));
}

#[test]
fn crate_versions_have_three_numbers() {
    for (version, expected) in [
        ("1", "1.0.0"),
        ("1.0", "1.0.0"),
        ("v2.1", "2.1.0"),
        ("1.2.3", "1.2.3"),
        ("1.0.0-beta.1", "1.0.0-beta.1"),
        ("1.0-beta", "1.0-beta"),
        ("latest", "latest"),
        ("1..2", "1..2"),
    ] {
        assert_eq!(crate_version(version), expected, "{version}");
    }
}

#[test]
fn modules_have_names_of_their_own() {
    let other = yaml(BOOKS);
    let err = client(&[yaml(BOOKS), other.clone()], true)
        .unwrap_err()
        .to_string();
    assert!(err.contains("Duplicate module name 'books'"), "{err}");
    other.set("namespace", "old-city");
    other.set("client_pkg", "city.client");
    let files = client(&[yaml(BOOKS), other], true).unwrap();
    assert_eq!(
        [files[0].0.as_str(), files[1].0.as_str()],
        ["books", "old-city_books"]
    );
    assert!(files[1].1.contains("OldCityBooksCommands") && files[1].1.contains("city_client::"));
}

#[test]
fn every_client_crate_is_a_dependency_once() {
    let other = yaml(BOOKS);
    other.set("client_pkg", "crate::local");
    other.set(
        "model_pkg_overrides",
        yaml("{a: shared.client, b: pkg.client, c: crate}"),
    );
    let content = cargo_toml(&[yaml(BOOKS), other], PROJECT, "my_cli", "pkg.client").unwrap();
    assert_eq!(
        content.matches("pkg_client").count(),
        content.matches("shared_client").count()
    );
    assert!(content.contains("shared_client") && !content.contains("crate::local"));
    assert!(!content.contains("\ncrate "));
}

#[test]
fn nested_commands_for_values() {
    for as_modules in [false, true] {
        let files = client(&[books_with_authors("{}")], as_modules).unwrap();
        for part in [
            "#[command(subcommand, name = \"guest-authors\")]",
            "GuestAuthors(BooksGuestAuthorsCommands)",
            "pub async fn handle_books_guest_authors_add(",
            "pub async fn handle_books_guest_authors_remove(",
        ] {
            assert!(files[0].1.contains(part), "{part}");
        }
    }
}

#[test]
fn arguments_are_in_the_order_of_the_client() {
    let object =
        "{items: {type: object, properties: {author: {type: string}, role: {type: string}}}}";
    let books = lifted(&books_with_authors(object));
    let groups = attr_groups(
        &Resource::new(&books).unwrap(),
        &[map_at(&books, "schema/key")],
    )
    .unwrap();
    let args = |at_: &str| at(&groups[0], at_).map(|args| display(&args)).unwrap();
    assert_eq!(
        args("operations/0/client_args"),
        "['req_body', '&args.book_id', '&args.author']"
    );
    assert_eq!(
        args("operations/2/client_args"),
        "['&args.book_id', '&args.author', 'args.dry_run']"
    );
}

#[test]
fn arguments_as_the_client_takes_them() {
    for (attr, expected) in [
        ("{in: path, type: String}", "&args.x"),
        ("{type: String, required: true}", "&args.x"),
        ("{type: String}", "args.x.as_deref()"),
        ("{type: XEnum, is_enum: true}", "args.x.as_deref()"),
        ("{type: Vec<String>, required: true}", "args.x.clone()"),
        ("{type: Vec<String>}", "Some(args.x.clone())"),
        ("{type: i64, schema: {format: int64}}", "args.x"),
        ("{type: i64, required: true}", "args.x as i32"),
        ("{type: i64}", "args.x.map(|value| value as i32)"),
        ("{type: bool}", "args.x"),
    ] {
        let described = yaml(&attr.replace("Vec<String>", "'Vec<String>'"));
        described.set("rust_name", "x");
        assert_eq!(client_arg(&described).unwrap(), expected, "{attr}");
    }
}
