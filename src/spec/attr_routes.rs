// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Per-value routes on an attribute, such as `/books/{book_id}/tags/{tag}`.
//!
//! A `schema` block on an attribute normally replaces the attribute's own routes with those
//! of an embedded resource. A block flagged `extends_attribute: true` adds routes for the
//! individual values instead, and leaves the attribute exactly as it was.
//!
//! The block is lifted out of the attribute before anything is generated, so no generator
//! has to know to look past it. Those that support it find it next to `items`.

use super::{child, text};
use crate::error::{Error, Result};
use crate::map;
use crate::names::{capitalize, one_line, operation_id};
use crate::node::{Map, Node};
use crate::spec::cli::{Attrs, Dialect};
use crate::spec::openapi::query_and_path_params;

/// The flag, on an attribute's `schema` block.
pub const FLAG: &str = "extends_attribute";
/// Where lifted blocks are kept on the schema that declared them, by attribute name.
pub const LIFTED: &str = "attr_routes";
/// The methods a single value of an attribute supports.
const METHODS: [&str; 4] = ["delete", "get", "head", "put"];
/// What says that an attribute has a type of its own.
const TYPED: [&str; 5] = ["type", "$ref", "allOf", "anyOf", "oneOf"];

/// The routes for the values of one attribute.
#[derive(Debug)]
pub struct Route {
    /// The attribute.
    pub attr: String,
    /// The key a value is addressed by.
    pub key: Map,
    /// The path of a value.
    pub path: String,
    /// The methods wanted, in a fixed order.
    pub methods: Vec<&'static str>,
    /// The descriptions, by method.
    pub descriptions: Map,
    /// The block that declared the routes.
    pub block: Map,
    /// The schema of a value.
    pub item: Map,
    /// What the component of a value is called, unless it is simple enough to inline.
    pub component: Option<String>,
    /// Whether there is more to a value than its key, which the path already says.
    pub has_body: bool,
}

/// Reject a block that would generate nothing, or something misleading.
fn check(at: &str, prop: &Map, block: &Map) -> Result<()> {
    let refuse = |what: String| Err(Error::new(format!("{at}: {what}")));
    if !TYPED.iter().any(|key| prop.has(key)) {
        return refuse(format!(
            "{FLAG} adds to an attribute, but this one has no 'type' of its own"
        ));
    }
    if !block.map("key").is_some_and(|key| key.truthy("name")) {
        return refuse(format!("{FLAG} needs a 'key' with a 'name'"));
    }
    if !block.map("items").is_some_and(|items| items.has("type")) {
        return refuse(format!("{FLAG} needs 'items' with a 'type'"));
    }
    let methods = block.map("methods").unwrap_or_default();
    for level in ["resource", "instance_attrs"] {
        if methods.truthy(level) {
            return refuse(format!(
                "{FLAG} only adds instance routes, so methods.{level} must be empty"
            ));
        }
    }
    let wanted = methods.list("instance").unwrap_or_default();
    if wanted.is_empty() {
        return refuse(format!(
            "{FLAG} needs at least one method in methods.instance"
        ));
    }
    let mut unknown: Vec<String> = wanted
        .items()
        .iter()
        .filter(|method| {
            !method
                .as_str()
                .is_some_and(|method| METHODS.contains(&method))
        })
        .map(crate::text::display)
        .collect();
    unknown.sort();
    unknown.dedup();
    if unknown.is_empty() {
        return Ok(());
    }
    refuse(format!(
        "methods.instance does not support {} with {FLAG}; use {}",
        unknown.join(", "),
        METHODS.join(", ")
    ))
}

/// Lift the blocks of one schema, and of any resource embedded in it.
fn lift_schema(schema: &Map, at: &str, keep: bool) -> Result<()> {
    let properties = schema
        .map("items")
        .and_then(|items| items.map("properties"))
        .unwrap_or_default();
    for (name, prop) in properties.entries() {
        let Some(prop) = prop.as_map() else { continue };
        let Some(block) = prop.map("schema") else {
            continue;
        };
        let at = format!("{at}.{name}");
        if !block.truthy(FLAG) {
            lift_schema(&block, &at, keep)?;
            continue;
        }
        check(&at, prop, &block)?;
        prop.remove("schema");
        if keep {
            let lifted = schema.map(LIFTED).unwrap_or_else(|| {
                let lifted = Map::default();
                schema.set(LIFTED, lifted.clone());
                lifted
            });
            lifted.set(name, block);
        }
    }
    Ok(())
}

/// Copy the resources, with the flagged blocks out of the attributes.
///
/// `keep` is for a generator that supports the blocks: it leaves them under [`LIFTED`].
/// Otherwise every attribute reads as if it never had one.
///
/// # Errors
/// When a block cannot be turned into routes.
pub fn lift(resources: &[Map], keep: bool) -> Result<Vec<Map>> {
    let copies = deep_copies(resources);
    for resource in &copies {
        lift_schema(
            &child(resource, "schema", "resource")?,
            &text(resource, "kind")?,
            keep,
        )?;
    }
    Ok(copies)
}

/// Independent copies of the resources, still sharing among them what they share.
pub fn deep_copies(resources: &[Map]) -> Vec<Map> {
    let together: Node = resources.iter().cloned().map(Node::Map).collect();
    super::maps(together.deep_copy().as_list().cloned())
}

/// Describe the per-value routes of a lifted schema.
///
/// `name` is the singular name of the resource, and `instance_url` the path of one.
///
/// # Errors
/// When a route would use the name of a key twice.
pub fn routes(name: &str, schema: &Map, instance_url: &str) -> Result<Vec<Route>> {
    schema
        .map(LIFTED)
        .unwrap_or_default()
        .entries()
        .into_iter()
        .map(|(attr, block)| route(name, &attr.to_string(), block.to_map(), instance_url))
        .collect()
}

fn route(name: &str, attr: &str, block: Map, instance_url: &str) -> Result<Route> {
    let key = child(&block, "key", attr)?;
    let key_name = text(&key, "name")?;
    if instance_url.contains(&format!("{{{key_name}}}")) {
        return Err(Error::new(format!(
            "{name}.{attr}: the key '{key_name}' is already used in {instance_url}, give it another name"
        )));
    }
    let item = child(&block, "items", attr)?.shallow_copy();
    item.remove("descriptions");
    let wanted = child(&block, "methods", attr)?.list("instance");
    let fields = item.map("properties").unwrap_or_default().keys();
    Ok(Route {
        path: format!("{instance_url}/{attr}/{{{key_name}}}"),
        methods: METHODS
            .into_iter()
            .filter(|method| super::wants(wanted.as_ref(), method))
            .collect(),
        descriptions: block
            .map("descriptions")
            .and_then(|descs| descs.map("instance"))
            .unwrap_or_default(),
        // The parent's name is part of it, as two resources may have an attribute of the
        // same name
        component: (item.str("type").as_deref() == Some("object"))
            .then(|| format!("{name}_{attr}_item")),
        has_body: fields.iter().any(|field| *field != key_name),
        attr: attr.to_owned(),
        key,
        block,
        item,
    })
}

/// What a method is called on the command line. The key is the value being put, so a PUT
/// reads as adding it. HEAD has no output, so it gets no command.
fn op_name(method: &str) -> Option<&'static str> {
    match method {
        "put" => Some("add"),
        "delete" => Some("remove"),
        "get" => Some("get"),
        _ => None,
    }
}

/// Describe the nested command groups for the per-value routes: one for each attribute
/// with operations that have a command.
///
/// # Errors
/// When the routes or their options make no sense.
pub fn cli_groups(
    name: &str,
    schema: &Map,
    instance_url: &str,
    keys: &[Map],
    dialect: Dialect,
) -> Result<Vec<Map>> {
    let mut groups = Vec::new();
    for route in routes(name, schema, instance_url)? {
        let mut keys = keys.to_vec();
        keys.push(route.key.clone());
        let mut operations = Vec::new();
        for method in &route.methods {
            if let Some(op) = op_name(method) {
                operations.push((op, cli_operation(name, &route, op, method, &keys, dialect)?));
            }
        }
        operations.sort_by_key(|(op, _)| *op);
        if operations.is_empty() {
            continue;
        }
        let operations: Vec<Map> = operations
            .into_iter()
            .map(|(_, operation)| operation)
            .collect();
        groups.push(map! {
            "name" => route.attr.as_str(),
            "command" => route.attr.replace('_', "-"),
            "operations" => operations,
        });
    }
    Ok(groups)
}

fn cli_operation(
    name: &str,
    route: &Route,
    op: &str,
    method: &str,
    keys: &[Map],
    dialect: Dialect,
) -> Result<Map> {
    let key_name = text(&route.key, "name")?;
    let properties = route.item.map("properties").unwrap_or_default();
    let params = query_and_path_params(&route.path, method, &route.block, keys)?;
    let (path, query): (Vec<Map>, Vec<Map>) = params
        .into_iter()
        .partition(|param| param.str("in").as_deref() == Some("path"));

    let key_names = super::key_names(keys);
    // In the order of the path, rather than by name like the other commands
    let path_attrs = dialect.attrs(
        &path,
        &Attrs {
            keys: &key_names,
            ..Attrs::default()
        },
    )?;
    let query_attrs = dialect.attrs(&query, &Attrs::default())?;
    let mut body_attrs = Vec::new();
    if method == "put" && route.has_body {
        let fields: Vec<Map> = properties
            .entries()
            .into_iter()
            .filter(|(field, _)| field.to_string() != key_name)
            .map(|(field, schema)| {
                let param = map! {"name" => field.to_string(), "schema" => schema.clone()};
                param.update(&schema.to_map());
                param
            })
            .collect();
        let required = route.item.list("required").unwrap_or_default();
        body_attrs = dialect.attrs(
            &fields,
            &Attrs {
                required: Some(&required),
                ..Attrs::default()
            },
        )?;
    }
    for attr in query_attrs.iter().chain(&body_attrs) {
        attr.set(
            "description",
            one_line(&attr.str("description").unwrap_or_default()),
        );
    }

    let description = route.descriptions.text(method).map_or_else(
        || format!("{} operation for {name} {}", capitalize(op), route.attr),
        |desc| desc.to_string(),
    );
    let has_body = !body_attrs.is_empty();
    Ok(map! {
        "name" => op,
        "id" => operation_id(&route.path, method),
        "description" => one_line(&description),
        "is_delete" => method == "delete",
        "path_attrs" => path_attrs,
        "query_attrs" => query_attrs,
        "body_attrs" => body_attrs,
        // A key the item declares has to be filled in from the path
        "body_key" => (has_body && properties.has(&key_name)).then_some(key_name),
        "body_model" => route.component.clone().filter(|_| has_body),
    })
}

/// The paths of the lifted routes, relative to an instance of the resource.
pub fn relative_paths(schema: &Map) -> Vec<String> {
    let lifted = schema.map(LIFTED).unwrap_or_default().entries();
    let paths = lifted.into_iter().filter_map(|(attr, block)| {
        let key = block.as_map()?.map("key")?.str("name")?;
        Some(format!("{attr}/{{{key}}}"))
    });
    paths.collect()
}

#[cfg(test)]
#[path = "attr_routes_tests.rs"]
mod attr_routes_tests;
