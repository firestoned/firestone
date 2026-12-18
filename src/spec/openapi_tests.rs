// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::{BOOKS, PROJECT, at, document, map_at, properties, yaml};

fn paths(resource: Map) -> Map {
    map_at(&document(&[resource]).unwrap(), "paths")
}

#[test]
fn head_has_a_real_status_and_no_content() {
    let books = yaml(BOOKS);
    map_at(&books, "methods").set("instance", vec!["head"]);
    let responses = map_at(&paths(books), "~1v1~1books~1{book_id}/head/responses");
    assert_eq!(responses.keys(), ["200"]);
    assert_eq!(map_at(&responses, "200").keys(), ["description"]);
}

#[test]
fn an_empty_list_of_methods_is_none_and_no_list_is_all() {
    let books = yaml(BOOKS);
    let methods = map_at(&books, "methods");
    methods.set("resource", List::default());
    let without = document(std::slice::from_ref(&books)).unwrap();
    assert!(!map_at(&without, "paths").has("/v1/books"));
    assert!(map_at(&without, "paths").has("/v1/books/{book_id}"));
    assert!(!map_at(&without, "components/schemas").has("CreateBook"));

    methods.remove("resource");
    assert_eq!(
        map_at(&paths(books), "~1v1~1books").keys(),
        RESOURCE_METHODS
    );
}

#[test]
fn every_component_referred_to_is_there() {
    for methods in [
        "{}",
        "{resource: [get]}",
        "{resource: [], instance: [put, patch]}",
    ] {
        let books = yaml(BOOKS);
        books.set("methods", yaml(methods));
        let document = document(&[books]).unwrap();
        let schemas = map_at(&document, "components/schemas");
        let text = crate::yaml_write::write(&document.into());
        for (_, rest) in text.split("schemas/").zip(text.split("schemas/").skip(1)) {
            let name: String = rest
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            assert!(schemas.has(&name), "{methods}: {name}");
        }
    }
}

#[test]
fn parameters() {
    let schema = yaml(
        "query_params: [{name: a, methods: [get], required: true}, {name: b, default: 3, schema: {type: integer}}]",
    );
    let keys = [yaml("name: book_id"), yaml("name: book")];
    let params = query_and_path_params("/books/{book_id}/authors", "get", &schema, &keys).unwrap();
    assert_eq!(super::super::key_names(&params), ["a", "b", "book_id"]);
    assert_eq!(
        (params[0].get("required"), params[0].get("in")),
        (Some(true.into()), Some("query".into()))
    );
    assert_eq!(
        (params[1].get("default"), at(&params[1], "schema/type")),
        (Some(Node::Int(3)), Some("integer".into()))
    );
    assert_eq!(params[2].get("in"), Some("path".into()));
    let params = query_and_path_params("/books", "post", &schema, &keys).unwrap();
    assert_eq!(super::super::key_names(&params), ["b"]);
    assert!(query_and_path_params("/", "get", &yaml("query_params: [{}]"), &[]).is_err());
}

#[test]
fn default_parameters_are_only_added_once_and_to_collections() {
    let books = yaml(BOOKS);
    let extra = yaml("{l: [{name: limit, in: query}, {name: genre, in: query}]}");
    books.set("default_query_params", extra.list("l"));
    let paths = paths(books);
    let names =
        |path: &str| super::super::key_names(&maps(map_at(&paths, path).list("parameters")));
    assert_eq!(names("~1v1~1books/get"), ["genre", "limit"]);
    assert_eq!(names("~1v1~1books~1{book_id}/get"), ["genre", "book_id"]);
}

#[test]
fn names_of_a_resource() {
    for (names, path, component) in [
        ("{kind: addresses}", "/v1/addresses", "address"),
        ("{plural: tomes}", "/v1/tomes", "book"),
        ("{plural: tomes, singular: tome}", "/v1/tomes", "tome"),
        ("{kind: glass, plural: glasses}", "/v1/glasses", "glass"),
        ("{versionInPath: false}", "/books", "book"),
    ] {
        let books = yaml(BOOKS);
        books.update(&yaml(names));
        let document = document(&[books]).unwrap();
        assert!(map_at(&document, "paths").has(path), "{names}");
        assert!(
            map_at(&document, "components/schemas").has(component),
            "{names}"
        );
    }
}

#[test]
fn an_attribute_that_is_not_exposed_has_no_path() {
    let books = yaml(BOOKS);
    map_at(&properties(&books), "name").set("expose", false);
    let paths = paths(books);
    assert!(!paths.has("/v1/books/{book_id}/name"));
    assert!(paths.has("/v1/books/{book_id}/guest_authors"));
}

#[test]
fn an_embedded_resource_is_a_component_with_paths() {
    let libraries = yaml(BOOKS);
    libraries.set("kind", "libraries");
    map_at(&libraries, "schema/key").set("name", "library_id");
    let embedded = map_at(&yaml(BOOKS), "schema");
    embedded.set("methods", yaml("{resource: [get, post], instance: [get]}"));
    properties(&libraries).set("novels", map! {"type" => "array", "schema" => embedded});
    let document = document(&[libraries]).unwrap();
    let paths = map_at(&document, "paths");
    assert!(paths.has("/v1/libraries/{library_id}/novels/{book_id}"));
    assert_eq!(
        at(
            &document,
            "components/schemas/library/properties/novels/$ref"
        ),
        Some("#/components/schemas/novels".into())
    );
}

#[test]
fn what_is_missing_is_named() {
    let missing = |path: &str, key: &str| {
        let books = yaml(BOOKS);
        map_at(&books, path).remove(key);
        document(&[books]).expect_err(key)
    };
    assert!(missing("schema", "key").contains("a 'key' is missing"));
    assert!(missing("schema", "items").contains("'items' is missing"));
    assert!(missing("schema/items", "properties").contains("'properties' is missing"));
    assert!(missing("security", "scheme").contains("'scheme' is missing"));
    let books = yaml(BOOKS);
    map_at(&books, "security").set("scheme", Map::default());
    assert!(
        document(&[books])
            .unwrap_err()
            .contains("'scheme' is empty")
    );
}

#[test]
fn a_prefix_is_a_server() {
    let generated = |prefix| {
        yaml(
            &generate(
                &[yaml(BOOKS)],
                PROJECT,
                prefix,
                Some("3.1.0"),
                &Map::default(),
            )
            .unwrap(),
        )
    };
    assert_eq!(
        at(&generated(Some("/api")), "servers/0/url"),
        Some("/api".into())
    );
    assert!(!generated(None).has("servers") && !generated(Some("")).has("servers"));
    assert_eq!(generated(None).get("openapi"), Some("3.1.0".into()));
}
