// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Generate a package that enforces the validation rules, in Python or Rust.
//!
//! The package does not depend on firestone. It only needs a CEL runtime when a rule has an
//! expression, so a project with nothing but `references` needs no dependency at all.

use std::fmt::Write as _;

use super::{Files, finish, maps};
use crate::error::Result;
use crate::map;
use crate::node::{Map, Node};
use crate::templates::render;
use crate::text::{Json, display, literal, quote};

const INDENT: &str = "    ";

/// A language to generate for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// Python.
    Python,
    /// Rust.
    Rust,
}

/// An example of a rule, as the generated tests run it.
struct Example {
    resource: String,
    rule: String,
    method: Node,
    /// Its position among the examples of the rule.
    index: i128,
    case: Node,
}

fn all_rules(ruleset: &Map) -> Vec<(String, Map)> {
    let rules = ruleset.entries().into_iter().flat_map(|(resource, rules)| {
        maps(rules.as_list().cloned())
            .into_iter()
            .map(move |rule| (resource.to_string(), rule))
    });
    rules.collect()
}

fn examples(ruleset: &Map) -> Vec<Example> {
    let mut rows = Vec::new();
    for (resource, rule) in all_rules(ruleset) {
        let name = rule.get("name").as_ref().map(display).unwrap_or_default();
        let method = rule
            .list("methods")
            .and_then(|methods| methods.get(0))
            .unwrap_or_default();
        for (index, case) in (0..).zip(rule.list("examples").unwrap_or_default().items()) {
            rows.push(Example {
                resource: resource.clone(),
                rule: name.clone(),
                method: method.clone(),
                index,
                case,
            });
        }
    }
    rows
}

/// Quote a string as a Python literal, the way black would.
fn python_string(value: &str) -> String {
    if value.contains('"') && !value.contains('\'') {
        return quote(value);
    }
    Json {
        unicode: true,
        ..Json::default()
    }
    .string(value)
}

/// Write a value as a Python literal that black leaves alone: one entry on each line, with
/// a comma after every one.
fn python_literal(node: &Node, depth: usize) -> String {
    let pad = INDENT.repeat(depth + 1);
    let closing = INDENT.repeat(depth);
    let mut entries = String::new();
    match node {
        Node::Str(value) => python_string(value),
        Node::List(list) if !list.is_empty() => {
            for item in list.items() {
                _ = writeln!(entries, "{pad}{},", python_literal(&item, depth + 1));
            }
            format!("[\n{entries}{closing}]")
        }
        Node::Map(map) if !map.is_empty() => {
            for (key, value) in map.entries() {
                let key = python_string(&key.to_string());
                _ = writeln!(
                    entries,
                    "{pad}{key}: {},",
                    python_literal(&value, depth + 1)
                );
            }
            format!("{{\n{entries}{closing}}}")
        }
        other => literal(other),
    }
}

/// Quote a string as a Rust literal.
fn rust_string(value: &str) -> String {
    let mut out = String::from('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => _ = write!(out, "\\u{{{:x}}}", u32::from(c)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Generate the package: its files, by name.
///
/// `with_tests` adds a test suite that runs the examples of the rules, if there are any.
///
/// # Errors
/// When a template fails.
pub fn generate(ruleset: &Map, language: Language, with_tests: bool) -> Result<Files> {
    let mut examples = examples(ruleset);
    if !with_tests {
        examples.clear();
    }
    let has_expr = all_rules(ruleset)
        .iter()
        .any(|(_, rule)| rule.str("kind").as_deref() == Some("expr"));
    let files = match language {
        Language::Python => python(ruleset, examples, has_expr),
        Language::Rust => rust(ruleset, examples, has_expr),
    };
    files.map(finish)
}

fn python(ruleset: &Map, examples: Vec<Example>, has_expr: bool) -> Result<Files> {
    let mut files = Files::new();
    for name in ["__init__.py", "ports.py", "runtime.py"] {
        let content = render(
            &format!("validations/python/{name}.jinja2"),
            &Map::default(),
        )?;
        files.push((name.to_owned(), content));
    }
    let rules = python_literal(&ruleset.clone().into(), 0);
    let context = map! {"rules_literal" => rules, "has_expr" => has_expr};
    files.push((
        "rules.py".to_owned(),
        render("validations/python/rules.py.jinja2", &context)?,
    ));
    if examples.is_empty() {
        return Ok(files);
    }
    let row = |row: Example| -> Node {
        vec![row.resource.into(), row.rule.into(), row.method, row.case].into()
    };
    let rows: Node = examples.into_iter().map(row).collect();
    let context = map! {"examples_literal" => python_literal(&rows, 0)};
    files.push((
        "test_rules.py".to_owned(),
        render("validations/python/test_rules.py.jinja2", &context)?,
    ));
    Ok(files)
}

/// The rules are embedded as JSON rather than written out as a Rust literal: it keeps what
/// is generated small, stable under rustfmt, and the same as in the Python package.
fn rust(ruleset: &Map, examples: Vec<Example>, has_expr: bool) -> Result<Files> {
    let json = |node: &Node| rust_string(&Json::default().write(node));
    let context = map! {
        "rules_literal" => json(&ruleset.clone().into()),
        "has_expr" => has_expr,
        "has_examples" => !examples.is_empty(),
    };
    let mut names = vec!["ports.rs", "runtime.rs", "rules.rs", "mod.rs"];
    if !examples.is_empty() {
        // The tests find an example by its position, so the rules stay the only copy
        let row = |row: Example| -> Node {
            vec![
                row.resource.into(),
                row.rule.into(),
                row.method,
                row.index.into(),
            ]
            .into()
        };
        context.set(
            "examples_literal",
            json(&examples.into_iter().map(row).collect()),
        );
        names.push("tests.rs");
    }
    let file = |name: &str| {
        Ok((
            name.to_owned(),
            render(&format!("validations/rust/{name}.jinja2"), &context)?,
        ))
    };
    names.into_iter().map(file).collect()
}

#[cfg(test)]
#[path = "validations_tests.rs"]
mod validations_tests;
