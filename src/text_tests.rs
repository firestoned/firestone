// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::map;
use crate::node::{List, Map};

#[test]
fn floats_as_python_has_them() {
    for (value, text) in [
        (1.0, "1.0"),
        (-0.0, "-0.0"),
        (0.1, "0.1"),
        (1e15, "1000000000000000.0"),
        (1e16, "1e+16"),
        (1.5e-5, "1.5e-05"),
        (0.0001, "0.0001"),
        (1e100, "1e+100"),
        (f64::INFINITY, "inf"),
        (f64::NEG_INFINITY, "-inf"),
        (f64::NAN, "nan"),
    ] {
        assert_eq!(float(value), text);
    }
}

#[test]
fn quotes_as_python_has_them() {
    for (value, text) in [
        ("plain", "'plain'"),
        ("it's", "\"it's\""),
        ("it's \"so\"", r#"'it\'s "so"'"#),
        ("a\\b\n\r\t\u{7}", r"'a\\b\n\r\t\x07'"),
        ("\u{a0}\u{2028}\u{e000}é中😀", r"'\xa0\u2028\ue000é中😀'"),
        ("\u{f0000}", r"'\U000f0000'"),
    ] {
        assert_eq!(quote(value), text);
    }
}

#[test]
fn values_as_python_has_them() {
    let node: Node = map! {
        "a" => vec![Node::Null, true.into(), false.into(), Node::Int(1), Node::Float(2.0)],
        Key::Int(3) => Map::default(),
    }
    .into();
    assert_eq!(literal(&node), "{'a': [None, True, False, 1, 2.0], 3: {}}");
    assert_eq!(display(&"x".into()), "x");
    assert_eq!(display(&Node::Null), "None");
}

#[test]
fn json() {
    let node: Node = map! {
        "b" => vec![Node::Null, true.into(), false.into(), Node::Int(1), Node::Float(2.0)],
        "a" => "<é😀\"\\\n\r\t\u{8}\u{c}\u{1}'>",
        "n" => vec![Node::Float(f64::NAN), Node::Float(f64::INFINITY), Node::Float(-f64::INFINITY)],
        "e" => List::default(),
    }
    .into();
    assert_eq!(
        Json::default().write(&node),
        r#"{"b": [null, true, false, 1, 2.0], "a": "<\u00e9\ud83d\ude00\"\\\n\r\t\b\f\u0001'>", "n": [NaN, Infinity, -Infinity], "e": []}"#
    );
    let html = Json {
        sort_keys: true,
        html_safe: true,
        unicode: true,
    };
    assert_eq!(
        html.write(&map! {"b" => "<&'é", "a" => 1_i128}.into()),
        r#"{"a": 1, "b": "\u003c\u0026\u0027é"}"#
    );
}
