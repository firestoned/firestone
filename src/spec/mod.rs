// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! The generators, one for each thing firestone generates.

pub mod asyncapi;
pub mod attr_routes;
pub mod cli;
pub mod cli_python;
pub mod cli_rust;
pub mod openapi;
pub mod rules;
pub mod server_rust;
pub mod streamlit;
pub mod validations;

use crate::error::{Error, Result};
use crate::map;
use crate::names;
use crate::node::{List, Map, Node};

/// The type of every body firestone describes.
pub const JSON: &str = "application/json";

/// The files a generator produced, by name.
pub type Files = Vec<(String, String)>;

/// What the project being generated is called.
#[derive(Clone, Copy, Debug)]
pub struct Project<'a> {
    /// Its title.
    pub title: &'a str,
    /// Its description.
    pub description: &'a str,
    /// Its summary, if there is one.
    pub summary: Option<&'a str>,
    /// Its version.
    pub version: &'a str,
}

impl Project<'_> {
    /// The project as the templates know it.
    pub fn context(&self) -> Map {
        map! {
            "title" => self.title,
            "summary" => self.summary,
            "description" => self.description,
            "version" => self.version,
        }
    }
}

/// A resource, with the names that are derived from it.
#[derive(Clone, Debug)]
pub struct Resource {
    /// The resource file.
    pub data: Map,
    /// What it calls itself.
    pub kind: String,
    /// What it is called in a path.
    pub plural: String,
    /// What its component is called.
    pub singular: String,
    /// The path of the collection.
    pub baseurl: String,
    /// The `schema` block.
    pub schema: Map,
}

impl Resource {
    /// Work out the names of a resource.
    ///
    /// # Errors
    /// When it lacks a `kind` or a `schema`.
    pub fn new(data: &Map) -> Result<Self> {
        let kind = text(data, "kind")?;
        let plural = data
            .text("plural")
            .map_or_else(|| kind.clone(), |plural| plural.to_string());
        let singular = data
            .text("singular")
            .map_or_else(|| names::to_singular(&kind), |name| name.to_string());
        let version = if data.truthy("versionInPath") {
            format!("v{}/", text(data, "apiVersion")?)
        } else {
            String::new()
        };
        Ok(Self {
            schema: child(data, "schema", &kind)?,
            baseurl: format!("/{version}{plural}"),
            data: data.clone(),
            kind,
            plural,
            singular,
        })
    }

    /// The path of one instance of the resource.
    ///
    /// # Errors
    /// When the schema has no key.
    pub fn instance_url(&self) -> Result<String> {
        Ok(format!(
            "{}/{{{}}}",
            self.baseurl,
            key_name(&self.schema, &self.kind)?
        ))
    }

    /// A block under `methods` or the like, or an empty one.
    pub fn section(&self, name: &str) -> Map {
        self.data.map(name).unwrap_or_default()
    }
}

/// The map at a key that has to be there.
///
/// # Errors
/// When it is not.
pub fn child(map: &Map, key: &str, what: &str) -> Result<Map> {
    map.map(key)
        .ok_or_else(|| Error::new(format!("{what}: '{key}' is missing, or is not a map")))
}

/// The string at a key that has to be there.
///
/// # Errors
/// When it is not.
pub fn text(map: &Map, key: &str) -> Result<String> {
    map.str(key)
        .map(|value| value.to_string())
        .ok_or_else(|| Error::new(format!("'{key}' is missing, or is not a string")))
}

/// The name of the key of a schema.
///
/// # Errors
/// When it has none.
pub fn key_name(schema: &Map, what: &str) -> Result<String> {
    text(&child(schema, "key", what)?, "name")
        .map_err(|err| Error::new(format!("{what}: key: {err}")))
}

/// Whether a method is wanted: no list is all of them, an empty one none.
pub fn wants(methods: Option<&List>, method: &str) -> bool {
    methods.is_none_or(|methods| methods.has(method))
}

/// The names of some keys.
pub fn key_names(keys: &[Map]) -> Vec<String> {
    keys.iter()
        .filter_map(|key| key.str("name"))
        .map(|name| name.to_string())
        .collect()
}

/// Add the key of a schema to the keys in a path, unless one of that name is there.
pub fn add_key(schema: &Map, keys: &mut Vec<Map>) {
    let Some(key) = schema.map("key") else { return };
    if !keys
        .iter()
        .any(|known| known.get("name") == key.get("name"))
    {
        keys.push(key);
    }
}

/// The maps in a list.
pub fn maps(list: Option<List>) -> Vec<Map> {
    list.unwrap_or_default()
        .items()
        .iter()
        .filter_map(Node::as_map)
        .cloned()
        .collect()
}

/// End generated files with exactly one newline.
pub fn finish(files: Files) -> Files {
    files
        .into_iter()
        .map(|(name, content)| (name, format!("{}\n", content.trim_end_matches('\n'))))
        .collect()
}
