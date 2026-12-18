// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::spec::rules::extract;
use crate::testing::{BOOKS, yaml};

fn ruleset(rule: &str) -> Map {
    let books = yaml(BOOKS);
    books.set("validations", yaml(&format!("rules: [{rule}]")));
    extract(&[books]).unwrap()
}

fn names(files: &Files) -> Vec<&str> {
    files.iter().map(|(name, _)| name.as_str()).collect()
}

const RULE: &str = "{name: r, expr: 'has(ctx.roles) && \"admin\" in ctx.roles', examples: [{expect: pass}, {expect: fail}]}";

#[test]
fn files() {
    let python = ["__init__.py", "ports.py", "runtime.py", "rules.py"];
    let rust = ["ports.rs", "runtime.rs", "rules.rs", "mod.rs"];
    for (language, expected, tests) in [
        (Language::Python, python, "test_rules.py"),
        (Language::Rust, rust, "tests.rs"),
    ] {
        let with = generate(&ruleset(RULE), language, true).unwrap();
        assert_eq!(names(&with), [&expected[..], &[tests]].concat());
        let without = generate(&ruleset(RULE), language, false).unwrap();
        assert_eq!(names(&without), expected);
        let no_examples = generate(&ruleset("{name: r, expr: 'true'}"), language, true).unwrap();
        assert_eq!(names(&no_examples), expected);
        assert!(
            with.iter()
                .all(|(_, content)| content.ends_with('\n') && !content.ends_with("\n\n"))
        );
    }
}

#[test]
fn rust_tests_find_examples_by_position() {
    let files = generate(&ruleset(RULE), Language::Rust, true).unwrap();
    assert!(
        files[4]
            .1
            .contains(r#"[\"books\", \"r\", \"post\", 0], [\"books\", \"r\", \"post\", 1]"#)
    );
}

#[test]
fn python_literals() {
    let node: Node = map! {
        "a" => vec![Node::Null, Node::from(true), "say \"hi\"".into(), "it's \"é\"".into()],
        "b" => Map::default(),
    }
    .into();
    let expected = r#"{
    "a": [
        None,
        True,
        'say "hi"',
        "it's \"é\"",
    ],
    "b": {},
}"#;
    assert_eq!(python_literal(&node, 0), expected);
}

#[test]
fn rust_literals() {
    assert_eq!(rust_string("a\"\\\n\r\t\u{1}é"), r#""a\"\\\n\r\t\u{1}é""#);
}
