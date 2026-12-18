// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Writing YAML, laid out byte for byte the way `PyYAML` does.
//!
//! Specifications firestone generates are committed and compared, so the layout is part of
//! what it promises: sorted keys, lists level with the key they belong to, text wrapped at
//! 80 columns, and an anchor on a value that is used more than once.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::node::{Key, Node};
use crate::text;
use crate::yaml_scalar::{Plain, resolve};

const INDENT: usize = 2;
const WIDTH: usize = 80;
/// A key longer than this is written after a `?`, with its value on the next line.
const MAX_KEY_LENGTH: usize = 128;
/// What the tag of a key adds to that: `!!str` or `!!int`, counted though it is not written.
const TAG_LENGTH: usize = 5;
const BREAKS: [char; 4] = ['\n', '\u{85}', '\u{2028}', '\u{2029}'];
const LAST_LATIN1: char = '\u{ff}';
const LAST_BMP: char = '\u{ffff}';

/// Write a value, ending with a newline.
pub fn write(node: &Node) -> String {
    let mut uses = HashMap::new();
    count(node, &mut uses);
    let mut writer = Writer {
        uses,
        whitespace: true,
        indention: true,
        ..Writer::default()
    };
    writer.node(node, None, Place::Root);
    if writer.column > 0 {
        writer.line_break();
    }
    if !matches!(node, Node::List(_) | Node::Map(_)) && !writer.out.starts_with(['"', '\'']) {
        // A document that is only a plain scalar has to be ended explicitly
        writer.out.push_str("...\n");
    }
    writer.out
}

/// What is known about a list or map while writing it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Use {
    /// It occurs once.
    #[default]
    Once,
    /// It occurs again, and is known by this number.
    Shared(usize),
    /// The same, and it has been written out already.
    Written(usize),
}

/// Find what occurs more than once, numbered in the order the second one is come across.
fn count(node: &Node, uses: &mut HashMap<usize, Use>) {
    let identity = match node {
        Node::List(list) => list.identity(),
        Node::Map(map) => map.identity(),
        _ => return,
    };
    if let Some(known) = uses.get(&identity) {
        if *known == Use::Once {
            let shared = uses.values().filter(|known| **known != Use::Once).count();
            uses.insert(identity, Use::Shared(shared + 1));
        }
        return;
    }
    uses.insert(identity, Use::Once);
    match node {
        Node::List(list) => list.items().iter().for_each(|item| count(item, uses)),
        Node::Map(map) => sorted(map.entries())
            .iter()
            .for_each(|(_, value)| count(value, uses)),
        _ => {}
    }
}

fn sorted(mut entries: Vec<(Key, Node)>) -> Vec<(Key, Node)> {
    let strings = entries
        .iter()
        .filter(|(key, _)| matches!(key, Key::Str(_)))
        .count();
    // Integers and strings have no order between them, so a mix is left as it is
    if strings == 0 || strings == entries.len() {
        entries.sort_by(|a, b| a.0.cmp(&b.0));
    }
    entries
}

/// Where a value is written.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Root,
    Item,
    Key,
    Value,
}

#[derive(Debug, Default)]
struct Writer {
    out: String,
    column: usize,
    /// What was written last is whitespace.
    whitespace: bool,
    /// Only indentation, and the indicators that count as such, are on this line so far.
    indention: bool,
    uses: HashMap<usize, Use>,
}

impl Writer {
    fn push(&mut self, text: &str) {
        self.column += text.chars().count();
        self.out.push_str(text);
    }

    fn line_break(&mut self) {
        self.out.push('\n');
        self.column = 0;
        self.whitespace = true;
        self.indention = true;
    }

    fn indent(&mut self, indent: usize) {
        if !self.indention || self.column > indent || (self.column == indent && !self.whitespace) {
            self.line_break();
        }
        if self.column < indent {
            self.whitespace = true;
            self.push(&" ".repeat(indent - self.column));
        }
    }

    /// Write an indicator, such as the `-` of an item, set off from what is before it.
    fn indicator(&mut self, text: &str, indention: bool) {
        if !self.whitespace {
            self.push(" ");
        }
        self.push(text);
        self.whitespace = false;
        self.indention = self.indention && indention;
    }

    /// Write a value. `indent` is that of the list or map it is in, if it is in one.
    fn node(&mut self, node: &Node, indent: Option<usize>, place: Place) {
        let identity = match node {
            Node::List(list) => list.identity(),
            Node::Map(map) => map.identity(),
            scalar => return self.scalar(scalar, indent, place),
        };
        match self.uses.get(&identity).copied().unwrap_or_default() {
            Use::Once => {}
            Use::Written(number) => return self.indicator(&format!("*id{number:03}"), false),
            Use::Shared(number) => {
                self.uses.insert(identity, Use::Written(number));
                self.indicator(&format!("&id{number:03}"), false);
            }
        }
        match node {
            Node::List(list) if list.is_empty() => self.indicator("[]", false),
            Node::Map(map) if map.is_empty() => self.indicator("{}", false),
            Node::List(list) => {
                // A list that is the value of a key lines up with the key
                let level = place == Place::Value && !self.indention;
                let indent = match indent {
                    Some(indent) if level => indent,
                    other => deeper(other),
                };
                for item in list.items() {
                    self.indent(indent);
                    self.indicator("-", true);
                    self.node(&item, Some(indent), Place::Item);
                }
            }
            Node::Map(map) => {
                let indent = deeper(indent);
                for (key, value) in sorted(map.entries()) {
                    self.indent(indent);
                    self.entry(&key, &value, indent);
                }
            }
            _ => {}
        }
    }

    fn entry(&mut self, key: &Key, value: &Node, indent: usize) {
        let (key, length) = match key {
            Key::Int(key) => (Node::Int(*key), key.to_string().len()),
            Key::Str(key) => {
                let simple = !key.is_empty() && !key.contains(BREAKS);
                (
                    Node::Str(key.clone()),
                    if simple {
                        key.chars().count()
                    } else {
                        MAX_KEY_LENGTH
                    },
                )
            }
        };
        if length + TAG_LENGTH < MAX_KEY_LENGTH {
            self.node(&key, Some(indent), Place::Key);
            self.push(":");
            self.whitespace = false;
            self.indention = false;
        } else {
            self.indicator("?", true);
            self.node(&key, Some(indent), Place::Value);
            self.indent(indent);
            self.indicator(":", true);
        }
        self.node(value, Some(indent), Place::Value);
    }

    fn scalar(&mut self, node: &Node, indent: Option<usize>, place: Place) {
        let indent = indent.map_or(INDENT, |indent| indent + INDENT);
        let value = match node {
            Node::Null => "null".to_owned(),
            Node::Bool(value) => value.to_string(),
            Node::Float(value) => float(*value),
            Node::Str(value) => {
                let wrap = place != Place::Key;
                return self.string(value, indent, wrap);
            }
            other => text::display(other),
        };
        self.indicator(&value, false);
    }

    fn string(&mut self, value: &str, indent: usize, wrap: bool) {
        let shape = Shape::of(value);
        if shape.plain && matches!(resolve(value), Plain::Text) {
            if !self.whitespace {
                self.push(" ");
            }
            self.whitespace = false;
            self.indention = false;
            self.words(value, indent, wrap, false);
        } else if shape.single && (wrap || !value.contains(BREAKS)) {
            self.indicator("'", false);
            self.words(value, indent, wrap, true);
            self.push("'");
            self.whitespace = false;
            self.indention = false;
        } else {
            self.indicator("\"", false);
            self.escaped(&value.chars().collect::<Vec<_>>(), indent, wrap);
            self.push("\"");
            self.whitespace = false;
            self.indention = false;
        }
    }

    /// Write words, breaking the line at single spaces once it is past the width.
    fn words(&mut self, value: &str, indent: usize, wrap: bool, quoted: bool) {
        let chars: Vec<char> = value.chars().collect();
        let mut at = 0;
        while at < chars.len() {
            let kind = |c: char| (c == ' ', BREAKS.contains(&c));
            let end = (at..chars.len())
                .find(|&i| kind(chars[i]) != kind(chars[at]))
                .unwrap_or(chars.len());
            let run: String = chars[at..end].iter().collect();
            match kind(chars[at]) {
                (true, _) => {
                    let inner = !quoted || (at > 0 && end < chars.len());
                    if end == at + 1 && self.column > WIDTH && wrap && inner {
                        self.indent(indent);
                        self.whitespace = false;
                        self.indention = false;
                    } else {
                        self.push(&run);
                    }
                }
                (_, true) => {
                    // One newline reads back as a space, so the first is written twice
                    if chars[at] == '\n' {
                        self.line_break();
                    }
                    for c in run.chars() {
                        if c == '\n' {
                            self.line_break();
                        } else {
                            self.out.push(c);
                            self.column = 0;
                            self.whitespace = true;
                            self.indention = true;
                        }
                    }
                    self.indent(indent);
                }
                _ => self.push(&if quoted { run.replace('\'', "''") } else { run }),
            }
            at = end;
        }
    }

    /// Write the inside of a double quoted string.
    fn escaped(&mut self, chars: &[char], indent: usize, wrap: bool) {
        let mut start = 0;
        for end in 0..=chars.len() {
            let current = chars.get(end).copied();
            let verbatim =
                current.is_some_and(|c| (' '..='~').contains(&c) && c != '"' && c != '\\');
            if !verbatim {
                let run: String = chars[start..end].iter().collect();
                self.push(&run);
                start = end;
                if let Some(c) = current {
                    self.push(&escape(c));
                    start = end + 1;
                }
            }
            let inside = end > 0 && end + 1 < chars.len();
            let full = self.column + end > WIDTH + start;
            if inside && wrap && full && (current == Some(' ') || start >= end) {
                let run: String = chars.get(start..end).unwrap_or_default().iter().collect();
                self.push(&run);
                self.push("\\");
                start = start.max(end);
                self.indent(indent);
                self.whitespace = false;
                self.indention = false;
                if chars[start] == ' ' {
                    self.push("\\");
                }
            }
        }
    }
}

fn deeper(indent: Option<usize>) -> usize {
    indent.map_or(0, |indent| indent + INDENT)
}

/// `PyYAML` adds the `.0` that YAML 1.1 wants in front of an exponent.
fn float(value: f64) -> String {
    if value.is_nan() {
        return ".nan".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { ".inf" } else { "-.inf" }.to_owned();
    }
    let written = text::float(value);
    if written.contains('.') {
        written
    } else {
        written.replacen('e', ".0e", 1)
    }
}

fn escape(c: char) -> String {
    let short = match c {
        '\0' => '0',
        '\u{7}' => 'a',
        '\u{8}' => 'b',
        '\t' => 't',
        '\n' => 'n',
        '\u{b}' => 'v',
        '\u{c}' => 'f',
        '\r' => 'r',
        '\u{1b}' => 'e',
        '"' | '\\' => c,
        '\u{85}' => 'N',
        '\u{a0}' => '_',
        '\u{2028}' => 'L',
        '\u{2029}' => 'P',
        _ => {
            let mut out = String::new();
            let code = u32::from(c);
            _ = match c {
                _ if c <= LAST_LATIN1 => write!(out, "\\x{code:02X}"),
                _ if c <= LAST_BMP => write!(out, "\\u{code:04X}"),
                _ => write!(out, "\\U{code:08X}"),
            };
            return out;
        }
    };
    format!("\\{short}")
}

/// Which styles a string can be written in.
#[derive(Clone, Copy, Debug)]
struct Shape {
    plain: bool,
    single: bool,
}

impl Shape {
    fn of(value: &str) -> Self {
        let chars: Vec<char> = value.chars().collect();
        let is_break = |c: &char| BREAKS.contains(c);
        let is_space = |c: Option<&char>| {
            c.is_none_or(|c| matches!(c, '\0' | ' ' | '\t' | '\r') || is_break(c))
        };

        let edges = [chars.first(), chars.last()]
            .into_iter()
            .flatten()
            .any(|c| *c == ' ' || is_break(c));
        let after_break = chars
            .windows(2)
            .any(|pair| is_break(&pair[0]) && pair[1] == ' ');
        let before_break = chars
            .windows(2)
            .any(|pair| pair[0] == ' ' && is_break(&pair[1]));
        let special = chars.iter().any(|c| *c != '\n' && !(' '..='~').contains(c));
        let indicators = value.starts_with("---")
            || value.starts_with("...")
            || value.starts_with(|c| "#,[]{}&*!|>'\"%@`".contains(c))
            || (value.starts_with(['?', '-']) && is_space(chars.get(1)))
            || chars.iter().enumerate().any(|(at, c)| match c {
                ':' => is_space(chars.get(at + 1)),
                '#' => at > 0 && is_space(chars.get(at - 1)),
                _ => false,
            });

        let single = !after_break && !before_break && !special;
        Self {
            plain: single && !edges && !indicators && !chars.iter().any(is_break),
            single,
        }
    }
}

#[cfg(test)]
#[path = "yaml_write_tests.rs"]
mod yaml_write_tests;
