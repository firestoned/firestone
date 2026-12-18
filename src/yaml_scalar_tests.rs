// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;

fn value(node: impl Into<Node>) -> Plain {
    Plain::Value(node.into())
}

#[test]
fn values() {
    for (text, expected) in [
        ("", value(Node::Null)),
        ("~", value(Node::Null)),
        ("NULL", value(Node::Null)),
        ("yes", value(true)),
        ("Off", value(false)),
        ("0", value(0)),
        ("-12_000", value(-12_000)),
        ("+7", value(7)),
        ("010", value(8)),
        ("0x1F", value(31)),
        ("-0b101", value(-5)),
        ("1:30", value(90)),
        ("1:01:01", value(3661)),
        ("1.5", value(Node::Float(1.5))),
        ("-.INF", value(Node::Float(f64::NEG_INFINITY))),
        (".5", value(Node::Float(0.5))),
        ("1.5e+3", value(Node::Float(1500.0))),
        ("1:30.5", value(Node::Float(90.5))),
    ] {
        assert_eq!(resolve(text), expected, "{text}");
    }
    assert!(matches!(resolve(".nan"), Plain::Value(Node::Float(nan)) if nan.is_nan()));
}

#[test]
fn text() {
    for text in [
        "y",
        "tRUE",
        "08",
        "1e3",
        "1.5e3",
        "1:60",
        "1:2:x",
        "0:30",
        "0x",
        "0xg",
        "0x+a",
        "+.5",
        "_1",
        "a:b",
        "1.2.3",
        "1.5:3",
        "x:30.5",
        "1:99.5",
        "2026-13",
        "2026-12-18x",
        "9:30.5e+1",
        ".",
    ] {
        assert_eq!(resolve(text), Plain::Text, "{text}");
    }
}

#[test]
fn what_only_yaml_has() {
    for text in [
        "=",
        "<<",
        "0x_",
        "2026-12-18",
        "2026-12-18T10:20:30Z",
        "2026-1-8 1:20:30.5 +01:00",
        "2026-12-18t10:20:30-5",
    ] {
        assert_eq!(resolve(text), Plain::Special, "{text}");
    }
}
