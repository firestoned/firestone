// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! What the generators that turn operations into commands or pages have in common.

use super::openapi::{INSTANCE_METHODS, RESOURCE_METHODS, query_and_path_params};
use super::{Resource, add_key, child, key_names, maps, wants};
use super::{cli_python, cli_rust, streamlit};
use crate::error::Result;
use crate::map;
use crate::names::{capitalize, operation_id};
use crate::node::{List, Map};

/// What the options are written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// A Click command.
    Python,
    /// A Clap command.
    Rust,
    /// A Streamlit page.
    Streamlit,
}

/// What is known about the parameters being turned into options.
#[derive(Clone, Copy, Debug, Default)]
pub struct Attrs<'a> {
    /// The names that are required when the parameter itself does not say.
    pub required: Option<&'a List>,
    /// The names that are keys, and so arguments rather than options.
    pub keys: &'a [String],
}

impl Attrs<'_> {
    /// Whether a parameter is required, as it says itself or else by its name.
    pub fn is_required(&self, param: &Map, name: &str) -> crate::node::Node {
        let by_name = self.required.is_some_and(|required| required.has(name));
        param.get("required").unwrap_or_else(|| by_name.into())
    }

    /// Whether a name is that of a key.
    pub fn is_key(&self, name: &str) -> bool {
        self.keys.iter().any(|key| key == name)
    }
}

impl Dialect {
    /// Turn parameters into options.
    ///
    /// # Errors
    /// When one has no name.
    pub fn attrs(self, params: &[Map], known: &Attrs<'_>) -> Result<Vec<Map>> {
        let attr = match self {
            Self::Python => cli_python::attr,
            Self::Rust => cli_rust::attr,
            Self::Streamlit => streamlit::attr,
        };
        params.iter().map(|param| attr(param, known)).collect()
    }

    /// Turn the properties of a schema into options, followed by some parameters.
    fn body_attrs(
        self,
        schema: &Map,
        params: Vec<Map>,
        required: bool,
        keys: &[String],
    ) -> Result<Vec<Map>> {
        let items = child(schema, "items", "schema")?;
        let mut fields: Vec<Map> = items
            .map("properties")
            .unwrap_or_default()
            .entries()
            .into_iter()
            // In Python a key is an option of its own already, and cannot be there twice
            .filter(|(name, _)| self != Self::Python || !keys.contains(&name.to_string()))
            .map(|(name, prop)| {
                let field = map! {"name" => name.to_string()};
                field.update(&prop.to_map());
                field
            })
            .collect();
        fields.extend(params);
        let required = items.list("required").filter(|_| required);
        self.attrs(
            &fields,
            &Attrs {
                required: required.as_ref(),
                keys,
            },
        )
    }
}

/// What an operation is called on the command line.
fn op_name(method: &str, on_collection: bool) -> Option<&'static str> {
    match method {
        "get" if on_collection => Some("list"),
        "get" => Some("get"),
        "post" => Some("create"),
        "put" | "patch" => Some("update"),
        "delete" => Some("delete"),
        _ => None,
    }
}

/// Describe the operations of a resource: those of the collection under `resource`, and
/// those of an instance under `instance`. The key is added to `keys`.
///
/// # Errors
/// When the schema has no key, or a parameter no name.
pub fn operations(resource: &Resource, keys: &mut Vec<Map>, dialect: Dialect) -> Result<Map> {
    let instance_url = resource.instance_url()?;
    add_key(&resource.schema, keys);
    Ok(map! {
        "resource" => level(resource, "resource", &resource.baseurl, keys, dialect)?,
        "instance" => level(resource, "instance", &instance_url, keys, dialect)?,
    })
}

fn level(
    resource: &Resource,
    level: &str,
    url: &str,
    keys: &[Map],
    dialect: Dialect,
) -> Result<Vec<Map>> {
    let on_collection = level == "resource";
    let methods = resource.section("methods").list(level);
    let descriptions = resource
        .section("descriptions")
        .map(level)
        .unwrap_or_default();
    let all = if on_collection {
        RESOURCE_METHODS
    } else {
        INSTANCE_METHODS
    };

    let mut operations = Vec::new();
    for method in all
        .into_iter()
        .filter(|method| wants(methods.as_ref(), method))
    {
        let Some(name) = op_name(method, on_collection) else {
            continue;
        };
        let params = params(resource, on_collection, url, method, keys, dialect)?;
        let keys = if on_collection {
            Vec::new()
        } else {
            key_names(keys)
        };
        let attrs = match name {
            "create" => dialect.body_attrs(&resource.schema, params, true, &keys)?,
            "update" if !on_collection => {
                dialect.body_attrs(&resource.schema, params, false, &keys)?
            }
            _ => dialect.attrs(
                &params,
                &Attrs {
                    required: None,
                    keys: &keys,
                },
            )?,
        };
        let operation = map! {
            "name" => name,
            "id" => operation_id(url, method),
            "description" => descriptions
                .get(method)
                .unwrap_or_else(|| format!("{} operation for {}", capitalize(name), resource.kind).into()),
            "attrs" => if dialect == Dialect::Rust { without_duplicates(attrs) } else { attrs },
        };
        if dialect == Dialect::Rust {
            operation.set("is_delete", method == "delete");
        }
        operations.push(operation);
    }
    Ok(operations)
}

/// The parameters of an operation, as far as the dialect has a use for them.
fn params(
    resource: &Resource,
    on_collection: bool,
    url: &str,
    method: &str,
    keys: &[Map],
    dialect: Dialect,
) -> Result<Vec<Map>> {
    if on_collection
        && (dialect == Dialect::Streamlit || (dialect == Dialect::Python && method == "post"))
    {
        return Ok(Vec::new());
    }
    let mut params = query_and_path_params(url, method, &resource.schema, keys)?;
    if on_collection {
        params.extend(maps(resource.data.list("default_query_params")));
    }
    if on_collection && method == "post" {
        params.retain(|param| param.str("in").as_deref() == Some("query"));
    }
    Ok(params)
}

/// Keep one option of each name. Of two, the one that is not an argument is kept.
fn without_duplicates(attrs: Vec<Map>) -> Vec<Map> {
    let mut kept: Vec<Map> = Vec::new();
    for attr in attrs {
        match kept
            .iter()
            .position(|known| known.get("name") == attr.get("name"))
        {
            None => kept.push(attr),
            Some(at) if !attr.truthy("argument") => kept[at] = attr,
            Some(_) => {}
        }
    }
    kept
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod cli_tests;
