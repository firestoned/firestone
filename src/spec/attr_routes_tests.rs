// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::spec::{asyncapi, streamlit};
use crate::templates::Template;
use crate::testing::{BOOKS, PROJECT, at, books_with_authors, document, map_at, properties, yaml};

const ATTR: &str = "paths/~1v1~1books~1{book_id}~1guest_authors";
const VALUE: &str = "/v1/books/{book_id}/guest_authors/{author}";
const OBJECT: &str =
    "{type: object, properties: {author: {type: string}, role: {type: string}}, required: [role]}";

fn value_path(document: &Map) -> Map {
    map_at(document, "paths")
        .map(VALUE)
        .expect("there are routes for a value")
}

fn with_objects() -> Map {
    books_with_authors(&format!("{{items: {OBJECT}}}"))
}

fn names(operations: &Map, method: &str) -> Vec<String> {
    super::super::key_names(&super::super::maps(
        map_at(operations, method).list("parameters"),
    ))
}

#[test]
fn a_plain_value_only_adds_its_path() {
    let with = document(&[books_with_authors("{}")]).unwrap();
    let added = map_at(&with, "paths").remove(VALUE).unwrap().to_map();
    assert_eq!(added.keys(), ["delete", "get", "put"]);
    assert_eq!(with, document(&[yaml(BOOKS)]).unwrap());
}

#[test]
fn an_object_adds_a_component_too() {
    let with = document(&[with_objects()]).unwrap();
    let get = map_at(
        &map_at(&with, "paths").remove(VALUE).unwrap().to_map(),
        "get",
    );
    assert_eq!(
        at(&get, "responses/200/content/application~1json/schema/$ref"),
        Some("#/components/schemas/book_guest_authors_item".into())
    );
    let item = map_at(&with, "components/schemas").remove("book_guest_authors_item");
    assert_eq!(item, Some(yaml(OBJECT).into()));
    assert_eq!(with, document(&[yaml(BOOKS)]).unwrap());
}

#[test]
fn operations() {
    let path = value_path(&document(&[books_with_authors("{}")]).unwrap());
    assert_eq!(
        at(&path, "put/operationId"),
        Some("v1_books_book_id_guest_authors_author_put".into())
    );
    assert_eq!(at(&path, "put/tags/0"), Some("books".into()));
    assert_eq!(names(&path, "get"), ["book_id", "author"]);
    assert_eq!(names(&path, "delete"), ["dry_run", "book_id", "author"]);
}

#[test]
fn a_put_has_a_body_if_there_is_more_than_the_key() {
    let only_key = "{type: object, properties: {author: {type: string}}}";
    for (items, expected) in [("{type: string}", false), (only_key, false), (OBJECT, true)] {
        let books = books_with_authors(&format!("{{items: {items}}}"));
        let path = value_path(&document(&[books]).unwrap());
        assert_eq!(map_at(&path, "put").has("requestBody"), expected, "{items}");
    }
}

#[test]
fn securing_the_attribute_or_the_instance_secures_a_value() {
    let path = value_path(&document(&[books_with_authors("{}")]).unwrap());
    let secured = |method| map_at(&path, method).has("security");
    assert!(secured("put"), "instance_attrs");
    assert!(secured("delete"), "instance");
    assert!(!secured("get"));
}

#[test]
fn the_routes_do_not_need_those_of_the_attribute() {
    let books = books_with_authors("{}");
    map_at(&books, "methods").remove("instance_attrs");
    let document = document(&[books]).unwrap();
    value_path(&document);
    assert_eq!(at(&document, ATTR), None);
}

#[test]
fn a_rule_covers_the_values() {
    let books = books_with_authors("{}");
    books.set(
        "validations",
        yaml("{rules: [{name: named, expr: has(self.name)}]}"),
    );
    let path = value_path(&document(&[books]).unwrap());
    assert!(at(&path, "put/responses/422").is_some());
    assert!(at(&path, "get/responses/422").is_none());
}

#[test]
fn two_resources_may_have_the_same_attribute() {
    let films = books_with_authors("{items: {type: object, properties: {x: {}}}}");
    films.set("kind", "films");
    let schemas = map_at(
        &document(&[with_objects(), films]).unwrap(),
        "components/schemas",
    );
    assert_eq!(schemas.map("book_guest_authors_item"), Some(yaml(OBJECT)));
    assert!(schemas.has("film_guest_authors_item"));
}

#[test]
fn an_embedded_resource_without_instances_has_no_values() {
    let libraries = yaml(BOOKS);
    libraries.set("kind", "libraries");
    map_at(&libraries, "schema/key").set("name", "library_id");
    properties(&libraries).set("book", map! {"schema" => with_objects().map("schema")});
    let document = document(&[libraries]).unwrap();
    assert!(
        map_at(&document, "paths")
            .keys()
            .iter()
            .all(|path| !path.ends_with("{author}"))
    );
    assert!(!crate::yaml_write::write(&document.into()).contains(FLAG));
}

#[test]
fn generating_leaves_the_resources_alone() {
    let books = books_with_authors("{}");
    document(std::slice::from_ref(&books)).unwrap();
    assert_eq!(books, books_with_authors("{}"));
}

#[test]
fn asyncapi_and_streamlit_ignore_the_block() {
    let web_ui = |books: Map| {
        let template = Template::load(None, streamlit::SINGLE).unwrap();
        streamlit::generate(&[books], PROJECT, "", &Map::default(), &template, false).unwrap()
    };
    let events = |books: Map| asyncapi::generate(&[books], PROJECT).unwrap();
    for books in [books_with_authors("{}"), with_objects()] {
        assert_eq!(events(books.clone()), events(yaml(BOOKS)));
        assert_eq!(web_ui(books), web_ui(yaml(BOOKS)));
    }
}

#[test]
fn blocks_that_make_no_sense() {
    for (overrides, message) in [
        ("{key: }", "needs a 'key'"),
        ("{items: {}}", "needs 'items' with a 'type'"),
        ("{methods: {}}", "at least one method"),
        ("{methods: {instance: []}}", "at least one method"),
        (
            "{methods: {instance: [patch, post]}}",
            "does not support patch, post",
        ),
        (
            "{methods: {resource: [get], instance: [get]}}",
            "methods.resource must",
        ),
        ("{key: {name: book_id}}", "already used"),
    ] {
        let err = document(&[books_with_authors(overrides)]).expect_err(overrides);
        assert!(
            err.contains(message) && err.contains("guest_authors"),
            "{overrides}: {err}"
        );
    }
    let books = books_with_authors("{}");
    map_at(&properties(&books), "guest_authors").remove("type");
    assert!(
        document(&[books])
            .unwrap_err()
            .contains("no 'type' of its own")
    );
}

#[test]
fn a_command_for_every_method_with_output() {
    let books = with_objects();
    let lifted = lift(&[books], true).unwrap();
    let keys = [map_at(&lifted[0], "schema/key")];
    let schema = map_at(&lifted[0], "schema");
    let groups = cli_groups(
        "book",
        &schema,
        "/v1/books/{book_id}",
        &keys,
        Dialect::Python,
    )
    .unwrap();
    assert_eq!(groups[0].str("command").as_deref(), Some("guest-authors"));
    let operations = super::super::maps(groups[0].list("operations"));
    assert_eq!(
        super::super::key_names(&operations),
        ["add", "get", "remove"]
    );
    // In the order of the path, though `author` sorts before `book_id`
    assert_eq!(
        super::super::key_names(&super::super::maps(operations[0].list("path_attrs"))),
        ["book_id", "author"]
    );
    assert_eq!(operations[0].str("body_key").as_deref(), Some("author"));
}

#[test]
fn head_alone_is_no_command() {
    let lifted = lift(&[books_with_authors("{methods: {instance: [head]}}")], true).unwrap();
    let schema = map_at(&lifted[0], "schema");
    let groups = cli_groups("book", &schema, "/books/{book_id}", &[], Dialect::Rust).unwrap();
    assert_eq!(groups, Vec::<Map>::new());
}
