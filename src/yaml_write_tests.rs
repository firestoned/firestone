// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::map;
use crate::node::{List, Map};
use crate::yaml_read;

fn written(node: impl Into<Node>) -> String {
    write(&node.into())
}

#[test]
fn layout() {
    let node = map! {
        "b" => vec![Node::Int(1), map! {"y" => Node::Null, "x" => true}.into(), vec![Node::Float(1.5)].into()],
        "a" => Map::default(),
        "c" => List::default(),
        Key::Int(200) => "ok",
    };
    assert_eq!(
        written(node),
        // Keys of both kinds have no order, so they stay as they are
        "b:\n- 1\n- x: true\n  y: null\n- - 1.5\na: {}\nc: []\n200: ok\n"
    );
    assert_eq!(written("plain"), "plain\n...\n");
    assert_eq!(written("1"), "'1'\n");
}

#[test]
fn what_is_shared_is_written_once() {
    let shared = map! {"x" => 1_i128};
    let node =
        map! {"a" => shared.clone(), "b" => vec![shared.clone(), shared], "c" => Map::default()};
    assert_eq!(
        written(node),
        "a: &id001\n  x: 1\nb:\n- *id001\n- *id001\nc: {}\n"
    );
}

#[test]
fn strings_are_quoted_when_they_have_to_be() {
    for (value, expected) in [
        ("plain text", "plain text"),
        ("", "''"),
        ("yes", "'yes'"),
        ("2026-12-18", "'2026-12-18'"),
        ("0x_", "'0x_'"),
        ("a: b", "'a: b'"),
        ("a:b", "a:b"),
        ("it's", "it's"),
        ("'it'", "'''it'''"),
        ("# no", "'# no'"),
        (" lead", "' lead'"),
        ("é", "\"\\xE9\""),
        ("中😀", "\"\\u4E2D\\U0001F600\""),
        ("tab\tx", "\"tab\\tx\""),
        ("a\nb", "'a\n\n  b'"),
    ] {
        assert_eq!(
            written(map! {"k" => value}),
            format!("k: {expected}\n"),
            "{value}"
        );
    }
}

#[test]
fn long_text_is_wrapped() {
    let text = "word ".repeat(30);
    let plain = written(map! {"k" => text.trim_end()});
    assert!(
        plain.lines().count() == 2 && plain.lines().all(|line| line.len() <= 90),
        "{plain}"
    );
    let quoted = written(map! {"k" => format!("{text}\u{7}")});
    assert!(quoted.contains("\\\n"), "{quoted}");
}

#[test]
fn long_keys_are_marked() {
    let key = "k".repeat(200);
    assert_eq!(
        written(map! {key.as_str() => 1_i128}),
        format!("? {key}\n: 1\n")
    );
    assert_eq!(written(map! {"" => 1_i128}), "? ''\n: 1\n");
}

#[test]
fn what_is_written_reads_back() {
    let node: Node = map! {
        "text" => "one two  three\n\nfour ".repeat(12),
        "odd" => "\u{7} \\ \" é ".repeat(20),
        "n" => vec![Node::Float(1e100), Node::Float(-0.5), Node::Int(-3)],
    }
    .into();
    assert_eq!(yaml_read::parse(&write(&node)).unwrap(), node);
}

/// Expected values are those of `PyYAML`.
#[test]
fn what_cannot_be_plain() {
    for (value, expected) in [
        (
            "\0\u{7}\u{8}\t\n\u{b}\u{c}\r\u{1b}\u{85}",
            r#""\0\a\b\t\n\v\f\r\e\N""#,
        ),
        ("\u{2028}\u{2029}\u{1}", r#""\L\P\x01""#),
        ("a\n\nb", "'a\n\n\n  b'"),
        ("a: b\n\n\nc", "'a: b\n\n\n\n  c'"),
    ] {
        assert_eq!(written(map! {"k" => value}), format!("k: {expected}\n"));
    }
    for (value, expected) in [
        (1e300, "1.0e+300"),
        (f64::NAN, ".nan"),
        (f64::INFINITY, ".inf"),
        (f64::NEG_INFINITY, "-.inf"),
    ] {
        assert_eq!(
            written(map! {"k" => Node::Float(value)}),
            format!("k: {expected}\n")
        );
    }
}
