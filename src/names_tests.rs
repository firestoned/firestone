// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;

#[test]
fn singular_names() {
    for (plural, singular) in [
        ("books", "book"),
        ("addresses", "address"),
        ("boxes", "box"),
        ("churches", "church"),
        ("categories", "category"),
        ("ies", "ie"),
        ("class", "class"),
        ("person", "person"),
    ] {
        assert_eq!(to_singular(plural), singular);
    }
}

#[test]
fn cases() {
    assert_eq!(pascal("create_postalCode__x"), "CreatePostalCodeX");
    assert_eq!(upper_first("oK"), "OK");
    assert_eq!(upper_first(""), "");
    assert_eq!(capitalize("pOSTAL_code"), "Postal_code");
    assert_eq!(capitalize(""), "");
    assert_eq!(title("postal_code"), "Postal Code");
}

#[test]
fn operation_ids() {
    assert_eq!(
        operation_id("/v1/books/{book_id}/tags", "get"),
        "v1_books_book_id_tags_get"
    );
    assert_eq!(operation_id("", "get"), "_get");
}

#[test]
fn text_on_one_line() {
    assert_eq!(one_line(" a\n  b\tc "), "a b c");
}
