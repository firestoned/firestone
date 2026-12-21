// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Reading JSON.

use crate::error::{Error, Result};
use crate::node::{List, Map, Node};

/// How deep lists and maps may be nested, well within what the stack holds.
const MAX_DEPTH: usize = 128;
const HEX: u32 = 16;
const HEX_DIGITS: usize = 4;
const HIGH_SURROGATES: std::ops::Range<u32> = 0xd800..0xdc00;
const LOW_SURROGATES: std::ops::Range<u32> = 0xdc00..0xe000;
const BEYOND_BMP: u32 = 0x1_0000;
const SURROGATE_BITS: u32 = 10;

/// Read one JSON value.
///
/// # Errors
/// When the text is not JSON, with the line and column where it stops being so.
pub fn parse(text: &str) -> Result<Node> {
    let mut reader = Reader {
        text,
        at: 0,
        depth: 0,
    };
    let value = reader.value()?;
    reader.space();
    if reader.at < text.len() {
        return Err(reader.error("unexpected text after the value"));
    }
    Ok(value)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\r' | '\n')) {
            self.at += 1;
        }
    }

    fn take(&mut self, word: &str) -> bool {
        let found = self.rest().starts_with(word);
        if found {
            self.at += word.len();
        }
        found
    }

    fn error(&self, what: &str) -> Error {
        let before = self.text.get(..self.at).unwrap_or_default();
        let line = before.matches('\n').count() + 1;
        let column = before
            .rsplit('\n')
            .next()
            .unwrap_or_default()
            .chars()
            .count()
            + 1;
        Error::new(format!("{what} at line {line}, column {column}"))
    }

    fn value(&mut self) -> Result<Node> {
        self.space();
        match self.peek() {
            Some('{') => self.nested(Self::map),
            Some('[') => self.nested(Self::list),
            Some('"') => self.string().map(Node::from),
            Some('-' | '0'..='9') => self.number(),
            _ if self.take("true") => Ok(Node::Bool(true)),
            _ if self.take("false") => Ok(Node::Bool(false)),
            _ if self.take("null") => Ok(Node::Null),
            _ => Err(self.error("expected a value")),
        }
    }

    fn nested(&mut self, read: fn(&mut Self) -> Result<Node>) -> Result<Node> {
        if self.depth == MAX_DEPTH {
            return Err(self.error("nested too deep"));
        }
        self.depth += 1;
        self.at += 1;
        let value = read(self)?;
        self.depth -= 1;
        Ok(value)
    }

    fn map(&mut self) -> Result<Node> {
        let map = Map::default();
        self.space();
        if self.take("}") {
            return Ok(map.into());
        }
        loop {
            self.space();
            if self.peek() != Some('"') {
                return Err(self.error("expected a quoted key"));
            }
            let key = self.string()?;
            self.space();
            if !self.take(":") {
                return Err(self.error("expected ':'"));
            }
            let value = self.value()?;
            map.set(key, value);
            self.space();
            if self.take("}") {
                return Ok(map.into());
            }
            if !self.take(",") {
                return Err(self.error("expected ',' or '}'"));
            }
        }
    }

    fn list(&mut self) -> Result<Node> {
        let list = List::default();
        self.space();
        if self.take("]") {
            return Ok(list.into());
        }
        loop {
            list.push(self.value()?);
            self.space();
            if self.take("]") {
                return Ok(list.into());
            }
            if !self.take(",") {
                return Err(self.error("expected ',' or ']'"));
            }
        }
    }

    fn string(&mut self) -> Result<String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            match self.next() {
                Some('"') => return Ok(out),
                Some('\\') => out.push(self.escape()?),
                Some(c) if c >= ' ' => out.push(c),
                _ => return Err(self.error("unterminated string")),
            }
        }
    }

    fn escape(&mut self) -> Result<char> {
        Ok(match self.next() {
            Some(c @ ('"' | '\\' | '/')) => c,
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('u') => return self.unicode(),
            _ => return Err(self.error("unknown escape")),
        })
    }

    fn unicode(&mut self) -> Result<char> {
        let high = self.hex()?;
        if !HIGH_SURROGATES.contains(&high) {
            return char::from_u32(high).ok_or_else(|| self.error("unpaired surrogate"));
        }
        let low = if self.take("\\u") { self.hex()? } else { 0 };
        if !LOW_SURROGATES.contains(&low) {
            return Err(self.error("unpaired surrogate"));
        }
        let code = BEYOND_BMP
            + ((high - HIGH_SURROGATES.start) << SURROGATE_BITS)
            + (low - LOW_SURROGATES.start);
        char::from_u32(code).ok_or_else(|| self.error("unpaired surrogate"))
    }

    fn hex(&mut self) -> Result<u32> {
        let digits = self.rest().get(..HEX_DIGITS).unwrap_or_default();
        let code = digits
            .chars()
            .all(|c| c.is_ascii_hexdigit())
            .then(|| u32::from_str_radix(digits, HEX).ok())
            .flatten()
            .ok_or_else(|| self.error("expected four hexadecimal digits"))?;
        self.at += HEX_DIGITS;
        Ok(code)
    }

    fn number(&mut self) -> Result<Node> {
        let end = self
            .rest()
            .find(|c: char| !matches!(c, '-' | '+' | '.' | 'e' | 'E' | '0'..='9'))
            .unwrap_or(self.rest().len());
        let digits = self.rest().get(..end).unwrap_or_default().to_owned();
        let is_digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        let whole = digits.strip_prefix('-').unwrap_or(&digits);
        let padded = whole.starts_with('0') && is_digit(whole.chars().nth(1));
        let fraction = digits
            .split_once('.')
            .map(|(_, fraction)| fraction.chars().next());
        if padded || !is_digit(whole.chars().next()) || fraction.is_some_and(|c| !is_digit(c)) {
            return Err(self.error("not a number"));
        }
        let parsed = if digits.contains(['.', 'e', 'E']) {
            digits.parse().ok().map(Node::Float)
        } else {
            digits.parse().ok().map(Node::Int)
        };
        let node = parsed.ok_or_else(|| self.error("not a number"))?;
        self.at += end;
        Ok(node)
    }
}

#[cfg(test)]
#[path = "json_tests.rs"]
mod json_tests;
