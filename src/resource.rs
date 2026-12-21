// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Reading resource files, with every `$ref` in them replaced by what it refers to.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::error::{Context, Error, Result};
use crate::node::{Map, Node};
use crate::{json, schema, yaml_read};

const REF: &str = "$ref";
const FILE_SCHEME: &str = "file:";
const HEX: u32 = 16;

/// Read a resource file and check it against firestone's schema for one.
///
/// # Errors
/// When the file cannot be read, does not parse, has a `$ref` that leads nowhere or back
/// to itself, or is not a valid resource.
pub fn load(path: &Path) -> Result<Map> {
    let document = read(path, &mut Vec::new())?;
    schema::validate(&document).context(path.display())?;
    document
        .as_map()
        .cloned()
        .ok_or_else(|| Error::new(format!("{}: a resource has to be a map", path.display())))
}

/// Parse a file, as JSON or YAML depending on its extension.
fn parse(path: &Path) -> Result<Node> {
    let text = std::fs::read_to_string(path).context(path.display())?;
    let is_json = path
        .extension()
        .is_some_and(|extension| extension == "json");
    let node = if is_json {
        json::parse(&text)
    } else {
        yaml_read::parse(&text)
    };
    Ok(node.context(path.display())?.plain_copy())
}

/// Read a file and resolve its references. `reading` is the chain of files leading to it.
fn read(path: &Path, reading: &mut Vec<PathBuf>) -> Result<Node> {
    if reading.iter().any(|earlier| earlier == path) {
        return Err(Error::new(format!(
            "{}: files refer to each other in a circle",
            path.display()
        )));
    }
    reading.push(path.to_owned());
    let mut resolver = Resolver {
        path,
        document: parse(path)?,
        files: HashMap::new(),
        done: HashSet::new(),
        active: HashSet::new(),
        reading,
    };
    let document = resolver.document.clone();
    let root = resolver.resolve(&document)?;
    resolver.reading.pop();
    Ok(root)
}

struct Resolver<'a> {
    path: &'a Path,
    document: Node,
    /// The files this one refers to, each read once.
    files: HashMap<PathBuf, Node>,
    done: HashSet<usize>,
    active: HashSet<usize>,
    reading: &'a mut Vec<PathBuf>,
}

impl Resolver<'_> {
    /// Resolve every reference inside a value, in place, and the value itself if it is one.
    fn resolve(&mut self, node: &Node) -> Result<Node> {
        let identity = match node {
            Node::List(list) => list.identity(),
            Node::Map(map) => map.identity(),
            scalar => return Ok(scalar.clone()),
        };
        if self.active.contains(&identity) {
            return Err(Error::new(format!(
                "{}: a {REF} refers to what it is in",
                self.path.display()
            )));
        }
        if let Some(reference) = node.as_map().and_then(|map| map.str(REF)) {
            self.active.insert(identity);
            let target = self.follow(&reference);
            self.active.remove(&identity);
            return target.context(format!("{REF} '{reference}'"));
        }
        if !self.done.contains(&identity) {
            self.active.insert(identity);
            self.resolve_children(node)?;
            self.active.remove(&identity);
            self.done.insert(identity);
        }
        Ok(node.clone())
    }

    fn resolve_children(&mut self, node: &Node) -> Result<()> {
        if let Node::List(list) = node {
            for (at, item) in list.items().iter().enumerate() {
                list.set(at, self.resolve(item)?);
            }
        }
        if let Node::Map(map) = node {
            for (key, value) in map.entries() {
                map.set(key, self.resolve(&value)?);
            }
        }
        Ok(())
    }

    /// Find what a reference refers to. Each one gets a map or list of its own, while what
    /// is inside is shared by all that refer to the same thing.
    fn follow(&mut self, reference: &str) -> Result<Node> {
        let (file, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        let target = if file.is_empty() {
            let document = self.document.clone();
            self.find(&document, pointer)?
        } else {
            let document = self.file(file)?;
            self.find(&document, pointer)?
        };
        Ok(match target {
            Node::Map(map) => map.shallow_copy().into(),
            Node::List(list) => list.items().into(),
            scalar => scalar,
        })
    }

    fn file(&mut self, reference: &str) -> Result<Node> {
        if reference.contains("://") && !reference.starts_with(FILE_SCHEME) {
            return Err(Error::new("only files can be referred to"));
        }
        let reference = reference.strip_prefix(FILE_SCHEME).unwrap_or(reference);
        let reference = reference.strip_prefix("//").unwrap_or(reference);
        let path = self
            .path
            .parent()
            .unwrap_or(Path::new(""))
            .join(unquote(reference));
        if let Some(document) = self.files.get(&path) {
            return Ok(document.clone());
        }
        // Nothing in another file is shared, other than by what refers to it from here
        let document = read(&path, self.reading)?.plain_copy();
        self.files.insert(path, document.clone());
        Ok(document)
    }

    /// Find what a JSON pointer points to, resolving references along the way.
    fn find(&mut self, document: &Node, pointer: &str) -> Result<Node> {
        let mut node = document.clone();
        for part in pointer.split('/').skip(1) {
            if node.as_map().is_some_and(|map| map.str(REF).is_some()) {
                node = self.resolve(&node)?;
            }
            let part = unquote(part).replace("~1", "/").replace("~0", "~");
            let next = match &node {
                Node::Map(map) => map.get(&part),
                Node::List(list) => part.parse().ok().and_then(|at| list.get(at)),
                _ => None,
            };
            node = next.ok_or_else(|| Error::new(format!("there is no '{part}'")))?;
        }
        self.resolve(&node)
    }
}

/// Decode the `%XX` escapes of a URI.
fn unquote(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        bytes.extend_from_slice(before.as_bytes());
        let code = after
            .get(..2)
            .and_then(|digits| u8::from_str_radix(digits, HEX).ok());
        bytes.push(code.unwrap_or(b'%'));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    bytes.extend_from_slice(rest.as_bytes());
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
#[path = "resource_tests.rs"]
mod resource_tests;
