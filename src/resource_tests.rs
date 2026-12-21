// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::{BOOKS, at, map_at, properties, yaml};
use crate::yaml_write;

/// A directory of its own for a test, with these files in it.
fn files(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("firestone-{}-{test}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// Load the books with this as the attributes.
fn load_with(test: &str, attributes: &str, others: &[(&str, &str)]) -> Result<Map> {
    let books = yaml(BOOKS);
    map_at(&books, "schema/items").set("properties", yaml(attributes));
    let content = yaml_write::write(&books.into());
    let dir = files(test, &[others, &[("books.yaml", &content)]].concat());
    let loaded = load(&dir.join("books.yaml"));
    _ = std::fs::remove_dir_all(dir);
    loaded
}

#[test]
fn references_are_replaced() {
    let attributes = "
a: {$ref: 'sub/types.yaml#/names/full%20name', description: ignored}
b: {$ref: 'file:sub/types.json#/list/1'}
c: {$ref: '#/schema/items/properties/a'}
d: {$ref: '#/schema/key/schema'}
e: {$ref: '#/schema/items/properties/c/properties'}
";
    let types = "names: {full name: {type: object, properties: {'a/b~c': {$ref: '#/word'}}}}\nword: {type: string}";
    let others = [
        ("sub/types.yaml", types),
        ("sub/types.json", r#"{"list": [1, {"type": "integer"}]}"#),
    ];
    let loaded = load_with("replaced", attributes, &others).unwrap();
    let properties = properties(&loaded);

    let name = yaml("{type: object, properties: {'a/b~c': {type: string}}}");
    assert_eq!(properties.map("a").unwrap(), name);
    assert_eq!(properties.map("c").unwrap(), name);
    assert_eq!(at(&properties, "b/type"), Some("integer".into()));
    assert_eq!(at(&properties, "d/type"), Some("string".into()));
    assert_eq!(properties.get("e"), name.get("properties"));
    // Each reference is a map of its own, which shares what is inside
    let inside = |name: &str| map_at(&properties, &format!("{name}/properties")).identity();
    assert_ne!(
        properties.map("a").unwrap().identity(),
        properties.map("c").unwrap().identity()
    );
    assert_eq!(inside("a"), inside("c"));
}

#[test]
fn references_that_lead_nowhere() {
    for (test, attributes, message) in [
        ("missing", "{a: {$ref: '#/nope/x'}}", "there is no 'nope'"),
        ("file", "{a: {$ref: 'gone.yaml#/x'}}", "gone.yaml"),
        (
            "url",
            "{a: {$ref: 'https://localhost/x.yaml'}}",
            "only files can be referred to",
        ),
        (
            "self",
            "{a: {$ref: '#/schema/items/properties/a'}}",
            "refers to what it is in",
        ),
        (
            "parent",
            "{a: {b: {$ref: '#/schema/items'}}}",
            "refers to what it is in",
        ),
        ("circle", "{a: {$ref: 'other.yaml#/x'}}", "in a circle"),
        ("scalar", "{a: {$ref: '#/kind/x'}}", "there is no 'x'"),
    ] {
        let others = [
            ("other.yaml", "x: {$ref: 'third.yaml'}"),
            ("third.yaml", "y: {$ref: 'other.yaml#/x'}"),
        ];
        let err = load_with(test, attributes, &others)
            .expect_err(test)
            .to_string();
        assert!(err.contains(message), "{test}: {err}");
    }
}

#[test]
fn files_that_are_no_resource() {
    let dir = files(
        "no-resource",
        &[
            ("a.yaml", "a: ["),
            ("b.json", "{"),
            ("c.yaml", "[]"),
            ("d.yaml", "x: 1"),
        ],
    );
    for name in ["a.yaml", "b.json", "c.yaml", "d.yaml", "e.yaml"] {
        let err = load(&dir.join(name)).expect_err(name).to_string();
        assert!(err.contains(name), "{err}");
    }
    _ = std::fs::remove_dir_all(dir);
}

#[test]
fn percent_escapes() {
    assert_eq!(unquote("a%20b%C3%A9%zz%"), "a bé%zz%");
}
