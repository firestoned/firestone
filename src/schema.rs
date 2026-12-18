// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Checking a resource against `schema/resource.yaml`.
//!
//! That file uses a handful of JSON Schema keywords, and this implements exactly those. A
//! test fails if the file starts using one that is not here.

use crate::error::{Error, Result};
use crate::node::{Map, Node};
use crate::text::literal;
use crate::yaml_read;

const RESOURCE_SCHEMA: &str = include_str!("../schema/resource.yaml");

/// The patterns `patternProperties` may use: any name, and an identifier.
const ANY_NAME: &str = "^.*$";
const IDENTIFIER: &str = "^[a-zA-Z_][a-zA-Z0-9_]*$";

/// Check a resource.
///
/// # Errors
/// When it is not valid, with every problem and where it is.
pub fn validate(resource: &Node) -> Result<()> {
    let schema = yaml_read::parse(RESOURCE_SCHEMA)?.to_map();
    let mut problems = Vec::new();
    check(resource, &schema, "", &mut problems);
    if problems.is_empty() {
        return Ok(());
    }
    Err(Error::new(format!(
        "not a valid resource:\n  {}",
        problems.join("\n  ")
    )))
}

fn check(node: &Node, schema: &Map, at: &str, problems: &mut Vec<String>) {
    let mut report = |what: String| {
        problems.push(if at.is_empty() {
            what
        } else {
            format!("{at}: {what}")
        });
    };
    if let Some(kind) = schema.str("type").filter(|kind| !is_type(node, kind)) {
        report(format!("{} is not of type '{kind}'", literal(node)));
        return;
    }
    if let Some(allowed) = schema
        .list("enum")
        .filter(|allowed| !allowed.items().contains(node))
    {
        report(format!(
            "{} is not one of {}",
            literal(node),
            literal(&allowed.into())
        ));
    }
    match node {
        Node::List(list) => {
            let Some(items) = schema.map("items") else {
                return;
            };
            for (index, item) in list.items().iter().enumerate() {
                check(item, &items, &format!("{at}[{index}]"), problems);
            }
        }
        Node::Map(map) => {
            for name in schema.list("required").unwrap_or_default().items() {
                if name.as_str().is_some_and(|name| !map.has(name)) {
                    report(format!("{} is a required property", literal(&name)));
                }
            }
            check_properties(map, schema, at, problems);
        }
        _ => {}
    }
}

fn check_properties(map: &Map, schema: &Map, at: &str, problems: &mut Vec<String>) {
    let properties = schema.map("properties").unwrap_or_default();
    let patterns = schema
        .map("patternProperties")
        .unwrap_or_default()
        .entries();
    for (key, value) in map.entries() {
        let name = key.to_string();
        let path = if at.is_empty() {
            name.clone()
        } else {
            format!("{at}.{name}")
        };
        let matching = patterns
            .iter()
            .filter(|(pattern, _)| matches(&pattern.to_string(), &name));
        let schemas: Vec<Map> = properties
            .map(&name)
            .into_iter()
            .chain(matching.filter_map(|(_, schema)| schema.as_map().cloned()))
            .collect();
        for schema in &schemas {
            check(&value, schema, &path, problems);
        }
        // `properties` names the property even where it does not describe it
        if !schemas.is_empty() || properties.has(&name) {
            continue;
        }
        match schema.get("additionalProperties") {
            Some(Node::Bool(false)) => problems.push(format!("{path}: there is no such property")),
            Some(Node::Map(schema)) => check(&value, &schema, &path, problems),
            _ => {}
        }
    }
}

fn is_type(node: &Node, kind: &str) -> bool {
    match kind {
        "object" => matches!(node, Node::Map(_)),
        "array" => matches!(node, Node::List(_)),
        "string" => matches!(node, Node::Str(_)),
        "boolean" => matches!(node, Node::Bool(_)),
        "integer" => {
            matches!(node, Node::Int(_)) || matches!(node, Node::Float(f) if f.fract() == 0.0)
        }
        _ => false,
    }
}

fn matches(pattern: &str, name: &str) -> bool {
    match pattern {
        ANY_NAME => true,
        IDENTIFIER => is_identifier(name),
        _ => false,
    }
}

/// Whether a name is an ASCII identifier.
pub fn is_identifier(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_digit())
        && !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
#[path = "schema_tests.rs"]
mod schema_tests;
