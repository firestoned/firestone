// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::{BOOKS, PROJECT, books_with_authors, properties, yaml};

fn client(resource: Map, as_modules: bool) -> String {
    let template = Template::load(None, if as_modules { MODULE } else { SINGLE }).unwrap();
    let files = generate(
        &[resource],
        PROJECT,
        "pkg",
        "pkg.client",
        &template,
        as_modules,
    )
    .unwrap();
    assert_eq!(files[0].0, if as_modules { "books" } else { "" });
    files[0].1.clone()
}

#[test]
fn types() {
    for (schema, expected) in [
        ("{type: string}", "str"),
        ("{}", "str"),
        ("{type: integer}", "int"),
        ("{type: boolean}", "bool"),
        ("{type: number}", "None"),
        ("{type: object}", "cli.FromJsonOrYaml()"),
        ("{type: array}", "cli.StrList"),
        (
            "{type: array, items: {type: object}}",
            "cli.FromJsonOrYaml()",
        ),
        (
            "{type: string, enum: [a, 1]}",
            "click.Choice([\"a\",\"1\"])",
        ),
    ] {
        assert_eq!(display(&click_type(&yaml(schema))), expected, "{schema}");
    }
}

#[test]
fn a_boolean_can_be_turned_off() {
    let books = yaml(BOOKS);
    properties(&books).set("is_valid", yaml("{type: boolean}"));
    for as_modules in [false, true] {
        assert!(client(books.clone(), as_modules).contains("\"--is-valid/--no-is-valid\""));
    }
}

#[test]
fn nested_commands_for_values() {
    let object =
        "{items: {type: object, properties: {author: {type: string}, role: {type: string}}}}";
    for as_modules in [false, true] {
        let content = client(books_with_authors(object), as_modules);
        for part in [
            "@books.group(\"guest-authors\")",
            "@books_guest_authors_commands.command(\"add\")",
            "\"--dry-run/--no-dry-run\"",
            "guest_authors_author_delete(ctx_obj, book_id, author, dry_run)",
            "from pkg.client.models import book_guest_authors_item as book_guest_authors_item_model",
            "\"author\": author",
            "\"--guest-authors\", help=\"Guests\", type=cli.StrList",
        ] {
            assert!(content.contains(part), "{part}");
        }
    }
}
