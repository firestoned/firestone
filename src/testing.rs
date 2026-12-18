// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! What the tests have in common.

use crate::node::{Map, Node};
use crate::spec::{Project, openapi, rules};
use crate::yaml_read;

pub const PROJECT: Project<'_> = Project {
    title: "Title",
    description: "Desc",
    summary: Some("Summary"),
    version: "1.0",
};

/// A resource with a lot to it, which the tests take from or add to.
pub const BOOKS: &str = "
kind: books
apiVersion: '1'
versionInPath: true
asyncapi: {channels: {resources: true, instances: true, instance_attrs: true}}
default_query_params:
- {name: limit, in: query, description: Max, schema: {type: integer}}
methods:
  resource: [get, post]
  instance: [get, put, delete]
  instance_attrs: [get, head, put]
security:
  scheme: {bearer_auth: {type: http, scheme: bearer}}
  instance: [delete]
  instance_attrs: [put]
schema:
  type: array
  key: {name: book_id, description: Id, schema: {type: string}}
  query_params:
  - {name: genre, description: Genre, schema: {type: string}, methods: [get]}
  items:
    type: object
    properties:
      name: {type: string, description: Name}
      guest_authors: {type: array, description: Guests, items: {type: string}}
";

/// Routes for the values of `guest_authors`.
pub const AUTHORS: &str = "
extends_attribute: true
type: array
key: {name: author, description: An author, schema: {type: string}}
methods: {resource: [], instance: [get, put, delete]}
query_params:
- {name: dry_run, description: Only say it, schema: {type: boolean}, methods: [delete]}
items: {type: string}
";

pub fn yaml(text: &str) -> Map {
    yaml_read::parse(text).unwrap().to_map()
}

/// The value at a path, such as `schema/items`. Slashes in a key are written as `~1`.
pub fn at(map: &Map, path: &str) -> Option<Node> {
    path.split('/')
        .try_fold(Node::from(map.clone()), |node, part| {
            let part = part.replace("~1", "/");
            match &node {
                Node::List(list) => list.get(part.parse().ok()?),
                Node::Map(map) => map
                    .get(&part)
                    .or_else(|| map.get_key(&crate::node::Key::Int(part.parse().ok()?))),
                _ => None,
            }
        })
}

pub fn map_at(map: &Map, path: &str) -> Map {
    at(map, path)
        .unwrap_or_else(|| panic!("nothing at {path}"))
        .to_map()
}

pub fn properties(resource: &Map) -> Map {
    map_at(resource, "schema/items/properties")
}

/// The books, with per-value routes on an attribute that differ from [`AUTHORS`] by this.
pub fn books_with_authors(overrides: &str) -> Map {
    let block = yaml(AUTHORS);
    block.update(&yaml(overrides));
    let books = yaml(BOOKS);
    map_at(&properties(&books), "guest_authors").set("schema", block);
    books
}

/// The `OpenAPI` document, with the validations, read back.
pub fn document(resources: &[Map]) -> Result<Map, String> {
    let generate = || {
        let ruleset = rules::extract(resources)?;
        openapi::generate(resources, PROJECT, None, Some("3.0.0"), &ruleset)
    };
    generate()
        .map_err(|err| err.to_string())
        .map(|text| yaml(&text))
}
