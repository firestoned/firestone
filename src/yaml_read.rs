// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Reading YAML.

use std::collections::HashMap;

use saphyr_parser::{Event, Parser, ScalarStyle, Tag};

use crate::error::{Error, Result};
use crate::node::{Key, List, Node};
use crate::yaml_scalar::{Plain, resolve};

/// The key that merges other maps into the one it is in.
const MERGE: &str = "<<";
/// The namespace of the tags YAML itself defines, such as `!!str`.
const CORE_TAG: &str = "tag:yaml.org,2002:";
/// How deep lists and maps may be nested, well within what the stack holds.
const MAX_DEPTH: usize = 128;

type Events<'a> = Parser<'a, saphyr_parser::StrInput<'a>>;

/// Read one YAML document.
///
/// # Errors
/// When the text is not YAML, or holds more than one document.
pub fn parse(text: &str) -> Result<Node> {
    let mut reader = Reader {
        events: Parser::new_from_str(text),
        anchors: HashMap::new(),
        depth: 0,
    };
    let mut document = None;
    while let Some(event) = reader.next()? {
        match event {
            Event::DocumentStart(_) if document.is_some() => {
                return Err(Error::new("expected one document, but there is another"));
            }
            Event::DocumentStart(_) => {
                let event = reader.expect()?;
                document = Some(reader.node(event)?);
            }
            _ => {}
        }
    }
    Ok(document.unwrap_or_default())
}

struct Reader<'a> {
    events: Events<'a>,
    anchors: HashMap<usize, Node>,
    depth: usize,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Result<Option<Event<'a>>> {
        match self.events.next_event() {
            None => Ok(None),
            Some(Ok((event, _))) => Ok(Some(event)),
            Some(Err(err)) => Err(Error::new(err.to_string())),
        }
    }

    fn expect(&mut self) -> Result<Event<'a>> {
        self.next()?
            .ok_or_else(|| Error::new("the document ends early"))
    }

    fn node(&mut self, event: Event<'a>) -> Result<Node> {
        match event {
            Event::Alias(anchor) => self
                .anchors
                .get(&anchor)
                .map(Node::plain_copy)
                .ok_or_else(|| Error::new("an alias is used inside what it refers to")),
            Event::Scalar(text, style, anchor, tag) => {
                let node = scalar(&text, style, tag.as_deref())?;
                self.keep(anchor, &node);
                Ok(node)
            }
            Event::SequenceStart(anchor, _) => self.nested(anchor, Self::list),
            Event::MappingStart(anchor, _) => self.nested(anchor, Self::map),
            _ => Ok(Node::Null),
        }
    }

    fn keep(&mut self, anchor: usize, node: &Node) {
        // Zero is what the parser gives a node that has no anchor
        if anchor > 0 {
            self.anchors.insert(anchor, node.clone());
        }
    }

    fn nested(&mut self, anchor: usize, read: fn(&mut Self) -> Result<Node>) -> Result<Node> {
        if self.depth == MAX_DEPTH {
            return Err(Error::new("lists and maps are nested too deep"));
        }
        self.depth += 1;
        let node = read(self)?;
        self.depth -= 1;
        self.keep(anchor, &node);
        Ok(node)
    }

    fn list(&mut self) -> Result<Node> {
        let list = List::default();
        loop {
            match self.expect()? {
                Event::SequenceEnd => return Ok(list.into()),
                event => list.push(self.node(event)?),
            }
        }
    }

    fn map(&mut self) -> Result<Node> {
        let mut merged: Vec<(Key, Node)> = Vec::new();
        let mut own = Vec::new();
        loop {
            let event = self.expect()?;
            let is_merge =
                matches!(&event, Event::Scalar(text, ScalarStyle::Plain, ..) if text == MERGE);
            if event == Event::MappingEnd {
                return Ok(Node::Map(merged.into_iter().chain(own).collect()));
            }
            let key = self.node(event)?;
            let event = self.expect()?;
            let value = self.node(event)?;
            if is_merge {
                merged.extend(merge_from(&value)?);
            } else {
                own.push((as_key(&key)?, value));
            }
        }
    }
}

/// The entries `<<` brings in. Of several maps, the first to have a key wins.
fn merge_from(value: &Node) -> Result<Vec<(Key, Node)>> {
    let not_maps = || Error::new(format!("{MERGE} needs a map, or a list of maps"));
    match value {
        Node::Map(map) => Ok(map.entries()),
        Node::List(list) => {
            let mut entries = Vec::new();
            for item in list.items().iter().rev() {
                entries.extend(item.as_map().ok_or_else(not_maps)?.entries());
            }
            Ok(entries)
        }
        _ => Err(not_maps()),
    }
}

/// Keys other than integers become strings, as they would in JSON.
fn as_key(node: &Node) -> Result<Key> {
    match node {
        Node::Int(value) => Ok(Key::Int(*value)),
        Node::Str(value) => Ok(Key::Str(value.clone())),
        Node::List(_) | Node::Map(_) => Err(Error::new("a list or a map cannot be a key")),
        other => Ok(Key::from(crate::text::Json::default().write(other))),
    }
}

fn scalar(text: &str, style: ScalarStyle, tag: Option<&Tag>) -> Result<Node> {
    let tag = tag.map(|tag| format!("{}{}", tag.handle, tag.suffix));
    let Some(tag) = tag else {
        if style != ScalarStyle::Plain {
            return Ok(text.into());
        }
        return Ok(plain(text));
    };
    match (tag.strip_prefix(CORE_TAG), plain(text)) {
        (Some("str"), _) => Ok(text.into()),
        (Some("int"), node @ Node::Int(_))
        | (Some("float"), node @ Node::Float(_))
        | (Some("bool"), node @ Node::Bool(_))
        | (Some("null"), node @ Node::Null) => Ok(node),
        #[expect(
            clippy::cast_precision_loss,
            reason = "it is what asking for a float means"
        )]
        (Some("float"), Node::Int(value)) => Ok(Node::Float(value as f64)),
        _ => Err(Error::new(format!("cannot read '{text}' as {tag}"))),
    }
}

fn plain(text: &str) -> Node {
    match resolve(text) {
        Plain::Value(node) => node,
        Plain::Text | Plain::Special => text.into(),
    }
}

#[cfg(test)]
#[path = "yaml_read_tests.rs"]
mod yaml_read_tests;
