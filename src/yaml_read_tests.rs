// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::text::Json;

fn read(text: &str) -> String {
    Json::default().write(&parse(text).unwrap())
}

#[test]
fn documents() {
    assert_eq!(
        read("a: 1\nb: [x, 'y', \"1\"]\nc:\n- d: |\n    one\n    two\n"),
        r#"{"a": 1, "b": ["x", "y", "1"], "c": [{"d": "one\ntwo\n"}]}"#
    );
    assert_eq!(read(""), "null");
    assert_eq!(
        read("200: ok\ntrue: x\n1.5: y\n~: z\n2026-12-18: d"),
        r#"{"200": "ok", "true": "x", "1.5": "y", "null": "z", "2026-12-18": "d"}"#
    );
}

#[test]
fn anchors_are_copied_and_merged() {
    let map = parse("a: &a {x: 1, y: 2}\nb: *a\nc: {<<: *a, y: 3}\nd: {<<: [{y: 4}, *a]}")
        .unwrap()
        .to_map();
    assert_eq!(map.map("a"), map.map("b"));
    assert_ne!(
        map.map("a").unwrap().identity(),
        map.map("b").unwrap().identity()
    );
    assert_eq!(
        Json {
            sort_keys: true,
            ..Json::default()
        }
        .write(&map.get("c").unwrap()),
        r#"{"x": 1, "y": 3}"#
    );
    assert_eq!(
        Json {
            sort_keys: true,
            ..Json::default()
        }
        .write(&map.get("d").unwrap()),
        r#"{"x": 1, "y": 4}"#
    );
}

#[test]
fn tags() {
    assert_eq!(
        read("[!!str 1, !!int '3', !!float 1, !!bool yes, !!null '', !!seq [1], !!map {a: 1}]"),
        r#"["1", 3, 1.0, true, null, [1], {"a": 1}]"#
    );
}

#[test]
fn errors() {
    for text in [
        "a: [1",
        "a: *missing",
        "--- 1\n--- 2",
        "[a]: 1",
        "{{a: 1}: 2}",
        "a: !!python/object x",
        "a: !!int x",
        "<<: 1",
        "a: &a [*a]",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
    let deep = "[".repeat(1000) + &"]".repeat(1000);
    assert!(parse(&deep).is_err());
}
