// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::{BOOKS, PROJECT, yaml};

#[test]
fn columns() {
    for (schema, expected) in [
        ("{type: string}", "TextColumn"),
        ("{type: integer}", "NumberColumn"),
        ("{type: boolean}", "CheckboxColumn"),
        ("{type: object}", "JsonColumn"),
        ("{type: array}", "ListColumn"),
        (
            "{type: array, key: {name: x}, items: {type: object}}",
            "JsonColumn",
        ),
        ("{type: string, enum: [a]}", "SelectboxColumn"),
    ] {
        let param = map! {"name" => "my_name", "schema" => yaml(schema)};
        let attr = attr(&param, &Attrs::default()).unwrap();
        assert_eq!(attr.str("type").as_deref(), Some(expected), "{schema}");
        assert_eq!(attr.str("pretty_name").as_deref(), Some("My Name"));
    }
}

#[test]
fn the_order_of_columns_is_yours() {
    let template = Template {
        custom: Some("{{ rsrc.col_mapping }}".to_owned()),
        fallback: MODULE,
    };
    let mapped = |columns: &str| {
        generate(&[yaml(BOOKS)], PROJECT, "", &yaml(columns), &template, true).unwrap()
    };
    assert_eq!(
        mapped("{books: [name]}"),
        [("books".to_owned(), "['name']".to_owned())]
    );
    assert_eq!(mapped("{}")[0].1, "None");
}
