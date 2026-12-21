// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! The methods that Python's strings, lists and dicts have, for templates.
//!
//! Custom templates were written for Jinja2, where any of them can be called. What is here
//! does what Python does, and what is not is an error: output that is silently different
//! would be worse than none.

use minijinja::formatting::{FormatStyle, format};
use minijinja::value::{Kwargs, ValueKind};
use minijinja::{Error, ErrorKind, Value};

use crate::names;
use crate::node::Node;
use crate::templates::{as_list, as_map, from_value, to_value};

type Result<T> = std::result::Result<T, Error>;

const TAB_STOP: i64 = 8;

/// The arguments of a call, in the order of the parameters of the method.
struct Args<'a> {
    method: &'a str,
    /// Undefined where none is given.
    values: Vec<Value>,
}

impl<'a> Args<'a> {
    /// Match what is given with the names of the parameters.
    fn new(method: &'a str, params: &[&str], given: &[Value]) -> Result<Self> {
        let invalid =
            |what: String| Error::new(ErrorKind::InvalidOperation, format!("{method}(): {what}"));
        let (positional, named) = match given.split_last() {
            Some((last, rest)) if last.is_kwargs() => (rest, Some(last)),
            _ => (given, None),
        };
        if positional.len() > params.len() {
            return Err(invalid(format!(
                "{} arguments, but it takes {} at most",
                positional.len(),
                params.len()
            )));
        }
        let mut values = positional.to_vec();
        values.resize(params.len(), Value::UNDEFINED);
        if let Some(named) = named {
            for name in named.try_iter()? {
                let at = params
                    .iter()
                    .position(|param| Some(*param) == name.as_str())
                    .filter(|at| *at >= positional.len())
                    .ok_or_else(|| invalid(format!("unexpected argument '{name}'")))?;
                values[at] = named.get_item(&name)?;
            }
        }
        Ok(Self { method, values })
    }

    fn wrong(&self, at: usize, wanted: &str) -> Error {
        let what = match &self.values[at] {
            value if value.is_undefined() => "missing".to_owned(),
            value => format!("a {}", value.kind()),
        };
        Error::new(
            ErrorKind::InvalidOperation,
            format!(
                "{}(): argument {} is {what}, not {wanted}",
                self.method,
                at + 1
            ),
        )
    }

    fn given(&self, at: usize) -> Option<&Value> {
        self.values.get(at).filter(|value| !value.is_undefined())
    }

    fn any(&self, at: usize) -> Result<&Value> {
        self.given(at).ok_or_else(|| self.wrong(at, "a value"))
    }

    fn str(&self, at: usize) -> Result<&str> {
        self.values[at]
            .as_str()
            .ok_or_else(|| self.wrong(at, "a string"))
    }

    /// A string, or nothing when it is left out or `none`.
    fn opt_str(&self, at: usize) -> Result<Option<&str>> {
        match self.given(at) {
            Some(value) if !value.is_none() => self.str(at).map(Some),
            _ => Ok(None),
        }
    }

    fn int(&self, at: usize, default: Option<i64>) -> Result<i64> {
        match (self.given(at), default) {
            (None, Some(default)) => Ok(default),
            (Some(value), _) if value.is_integer() => {
                i64::try_from(value.clone()).map_err(|_| self.wrong(at, "a small integer"))
            }
            _ => Err(self.wrong(at, "an integer")),
        }
    }

    /// The most times to do something, where a negative number is no limit.
    fn limit(&self, at: usize) -> Result<usize> {
        Ok(usize::try_from(self.int(at, Some(-1))?).unwrap_or(usize::MAX))
    }

    /// One string, or a list of them.
    fn strings(&self, at: usize) -> Result<Vec<String>> {
        let wrong = || self.wrong(at, "a string or a list of strings");
        if let Some(text) = self.values[at].as_str() {
            return Ok(vec![text.to_owned()]);
        }
        if !matches!(self.values[at].kind(), ValueKind::Seq | ValueKind::Iterable) {
            return Err(wrong());
        }
        let items = self.values[at].try_iter()?;
        items
            .map(|item| item.as_str().map(str::to_owned).ok_or_else(wrong))
            .collect()
    }
}

/// Call a method of a value.
///
/// # Errors
/// When there is no such method, or it does not take these arguments.
pub fn call(value: &Value, method: &str, given: &[Value]) -> Result<Value> {
    if let Some(text) = value.as_str() {
        return of_string(text, method, given);
    }
    match value.kind() {
        ValueKind::Map => of_map(value, method, given),
        ValueKind::Seq | ValueKind::Iterable => of_list(value, method, given),
        _ => Err(ErrorKind::UnknownMethod.into()),
    }
}

/// What Python takes for a space.
fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn of_string(text: &str, method: &str, given: &[Value]) -> Result<Value> {
    let args = |params: &[&str]| Args::new(method, params, given);
    Ok(match method {
        "strip" | "lstrip" | "rstrip" => {
            let args = args(&["chars"])?;
            let chars = args.opt_str(0)?;
            let goes = |c: char| chars.map_or_else(|| is_space(c), |chars| chars.contains(c));
            let start = if method == "rstrip" {
                text
            } else {
                text.trim_start_matches(goes)
            };
            if method == "lstrip" {
                start
            } else {
                start.trim_end_matches(goes)
            }
            .into()
        }
        "split" | "rsplit" => {
            let args = args(&["sep", "maxsplit"])?;
            let (limit, from_end) = (args.limit(1)?, method == "rsplit");
            match args.opt_str(0)? {
                Some("") => return Err(args.wrong(0, "a separator: it is empty")),
                Some(separator) => split(text, separator, limit, from_end),
                None => split_spaces(text, limit, from_end),
            }
            .into_iter()
            .map(Value::from)
            .collect()
        }
        "splitlines" => {
            let args = args(&["keepends"])?;
            split_lines(text, args.values[0].is_true())
                .into_iter()
                .map(Value::from)
                .collect()
        }
        "replace" => {
            let args = args(&["old", "new", "count"])?;
            text.replacen(args.str(0)?, args.str(1)?, args.limit(2)?)
                .into()
        }
        "removeprefix" => {
            let args = args(&["prefix"])?;
            text.strip_prefix(args.str(0)?).unwrap_or(text).into()
        }
        "removesuffix" => {
            let args = args(&["suffix"])?;
            text.strip_suffix(args.str(0)?).unwrap_or(text).into()
        }
        "join" => {
            let args = args(&["iterable"])?;
            match args.strings(0)?.as_slice() {
                // A string is joined by its characters
                [only] if args.values[0].as_str().is_some() => only
                    .chars()
                    .map(String::from)
                    .collect::<Vec<_>>()
                    .join(text),
                parts => parts.join(text),
            }
            .into()
        }
        "center" | "ljust" | "rjust" => {
            let args = args(&["width", "fillchar"])?;
            let fill = args.opt_str(1)?.unwrap_or(" ");
            if fill.chars().count() != 1 {
                return Err(args.wrong(1, "one character"));
            }
            pad(text, method, args.int(0, None)?, fill).into()
        }
        "zfill" => {
            let args = args(&["width"])?;
            let (sign, digits) = text.split_at(usize::from(text.starts_with(['+', '-'])));
            let width = args
                .int(0, None)?
                .saturating_sub_unsigned(sign.len() as u64);
            format!("{sign}{}", pad(digits, "rjust", width, "0")).into()
        }
        "expandtabs" => expand_tabs(text, args(&["tabsize"])?.int(0, Some(TAB_STOP))?).into(),
        "format" => format(FormatStyle::StrFormat, text, given)?.into(),
        _ => {
            if let Some(result) = without_arguments(text, method) {
                args(&[])?;
                return Ok(result);
            }
            return search(text, method, given);
        }
    })
}

/// The methods that look for something in a string, or cut it there.
fn search(text: &str, method: &str, given: &[Value]) -> Result<Value> {
    let args = |params: &[&str]| Args::new(method, params, given);
    Ok(match method {
        "partition" | "rpartition" => {
            let args = args(&["sep"])?;
            let separator = args.str(0)?;
            if separator.is_empty() {
                return Err(args.wrong(0, "a separator: it is empty"));
            }
            let parts = if method == "partition" {
                text.split_once(separator)
                    .map_or([text, "", ""], |(before, after)| [before, separator, after])
            } else {
                text.rsplit_once(separator)
                    .map_or(["", "", text], |(before, after)| [before, separator, after])
            };
            parts.into_iter().map(Value::from).collect()
        }
        "startswith" => args(&["prefix"])?
            .strings(0)?
            .iter()
            .any(|prefix| text.starts_with(prefix.as_str()))
            .into(),
        "endswith" => args(&["suffix"])?
            .strings(0)?
            .iter()
            .any(|suffix| text.ends_with(suffix.as_str()))
            .into(),
        "count" => text.matches(args(&["sub"])?.str(0)?).count().into(),
        "find" | "rfind" | "index" | "rindex" => {
            let args = args(&["sub"])?;
            let wanted = args.str(0)?;
            let found = if method.starts_with('r') {
                text.rfind(wanted)
            } else {
                text.find(wanted)
            };
            match found {
                Some(at) => text[..at].chars().count().into(),
                None if method.ends_with("find") => Value::from(-1),
                None => return Err(args.wrong(0, "in the string")),
            }
        }
        _ => return Err(ErrorKind::UnknownMethod.into()),
    })
}

/// The methods of strings that take no arguments.
fn without_arguments(text: &str, method: &str) -> Option<Value> {
    let all = |is: fn(char) -> bool| Value::from(!text.is_empty() && text.chars().all(is));
    // Whether there are letters, and all have this case
    let cased = |wanted: fn(char) -> bool, other: fn(char) -> bool| {
        Value::from(text.chars().any(wanted) && !text.chars().any(other))
    };
    Some(match method {
        "upper" => text.to_uppercase().into(),
        "lower" => text.to_lowercase().into(),
        "capitalize" => names::capitalize(text).into(),
        "title" => title(text).into(),
        "swapcase" => text.chars().flat_map(swap_case).collect::<String>().into(),
        "isalpha" => all(char::is_alphabetic),
        "isalnum" => all(char::is_alphanumeric),
        "isnumeric" => all(char::is_numeric),
        "isdigit" | "isdecimal" => all(|c| c.is_ascii_digit()),
        "isspace" => all(is_space),
        "isascii" => text.is_ascii().into(),
        "isupper" => cased(char::is_uppercase, char::is_lowercase),
        "islower" => cased(char::is_lowercase, char::is_uppercase),
        _ => return None,
    })
}

fn split(text: &str, separator: &str, limit: usize, from_end: bool) -> Vec<String> {
    let parts = limit.saturating_add(1);
    if !from_end {
        return text.splitn(parts, separator).map(str::to_owned).collect();
    }
    let mut found: Vec<_> = text.rsplitn(parts, separator).map(str::to_owned).collect();
    found.reverse();
    found
}

/// Split at any number of spaces. What is left at the limit keeps those inside of it.
fn split_spaces(text: &str, limit: usize, from_end: bool) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    loop {
        rest = if from_end {
            rest.trim_end_matches(is_space)
        } else {
            rest.trim_start_matches(is_space)
        };
        if rest.is_empty() {
            break;
        }
        let cut = if found.len() == limit {
            None
        } else if from_end {
            rest.char_indices()
                .rfind(|(_, c)| is_space(*c))
                .map(|(at, c)| at + c.len_utf8())
        } else {
            rest.find(is_space)
        };
        let (part, after) = match cut {
            None => (rest, ""),
            Some(at) if from_end => (&rest[at..], &rest[..at]),
            Some(at) => rest.split_at(at),
        };
        found.push(part.to_owned());
        rest = after;
    }
    if from_end {
        found.reverse();
    }
    found
}

/// Split into lines at all that Python takes for the end of one.
pub fn split_lines(text: &str, keep_ends: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if !matches!(
            c,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'
                ..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        ) {
            line.push(c);
            continue;
        }
        if keep_ends {
            line.push(c);
        }
        if c == '\r' && chars.next_if_eq(&'\n').is_some() && keep_ends {
            line.push('\n');
        }
        lines.push(std::mem::take(&mut line));
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Fill up to a width, as the method of this name does.
pub fn pad(text: &str, method: &str, width: i64, fill: &str) -> String {
    let length = text.chars().count();
    let width = usize::try_from(width).unwrap_or_default();
    let missing = width.saturating_sub(length);
    let left = match method {
        "ljust" => 0,
        "rjust" => missing,
        // Python puts an odd one on the left if the width is odd too
        _ => missing.div_euclid(1 + 1) + (missing & width & 1),
    };
    format!("{}{text}{}", fill.repeat(left), fill.repeat(missing - left))
}

fn expand_tabs(text: &str, size: i64) -> String {
    let mut out = String::new();
    let mut column = 0;
    for c in text.chars() {
        match c {
            '\t' if size > 0 => {
                let spaces = size - column % size;
                out.extend((0..spaces).map(|_| ' '));
                column += spaces;
            }
            '\t' => {}
            _ => {
                out.push(c);
                column = if matches!(c, '\n' | '\r') {
                    0
                } else {
                    column + 1
                };
            }
        }
    }
    out
}

/// Start every run of letters with a capital.
fn title(text: &str) -> String {
    let mut out = String::new();
    let mut in_word = false;
    for c in text.chars() {
        match (in_word, c) {
            (true, _) => out.extend(c.to_lowercase()),
            // The one letter where the form at the start of a word is not the capital
            (false, 'ß') => out.push_str("Ss"),
            (false, _) => out.extend(c.to_uppercase()),
        }
        in_word = c.is_lowercase() || c.is_uppercase();
    }
    out
}

fn swap_case(c: char) -> Vec<char> {
    if c.is_uppercase() {
        c.to_lowercase().collect()
    } else {
        c.to_uppercase().collect()
    }
}

fn of_list(value: &Value, method: &str, given: &[Value]) -> Result<Value> {
    let args = |params: &[&str]| Args::new(method, params, given);
    let places = |wanted: &Value| -> Result<Vec<usize>> {
        let items = value.try_iter()?.enumerate();
        Ok(items
            .filter(|(_, item)| item == wanted)
            .map(|(at, _)| at)
            .collect())
    };
    match method {
        "count" => return Ok(places(args(&["value"])?.any(0)?)?.len().into()),
        "index" => {
            let args = args(&["value"])?;
            let found = places(args.any(0)?)?;
            return found
                .first()
                .map(|at| (*at).into())
                .ok_or_else(|| args.wrong(0, "in the list"));
        }
        _ => {}
    }
    let Some(list) = as_list(value) else {
        return Err(ErrorKind::UnknownMethod.into());
    };
    match method {
        "append" => list.push(from_value(args(&["object"])?.any(0)?)),
        "extend" => {
            let items: Vec<Node> = args(&["iterable"])?
                .any(0)?
                .try_iter()?
                .map(|item| from_value(&item))
                .collect();
            list.extend(items);
        }
        _ => return Err(ErrorKind::UnknownMethod.into()),
    }
    Ok(Value::from(()))
}

fn of_map(value: &Value, method: &str, given: &[Value]) -> Result<Value> {
    let entry = |key: &Value| value.get_item(key).unwrap_or_default();
    let keys = || value.try_iter().into_iter().flatten();
    let args = |params: &[&str]| Args::new(method, params, given);
    Ok(match method {
        "get" => {
            let args = args(&["key", "default"])?;
            let found = entry(args.any(0)?);
            if found.is_undefined() {
                args.given(1).cloned().unwrap_or_else(|| Value::from(()))
            } else {
                found
            }
        }
        "keys" | "values" | "items" => {
            args(&[])?;
            match method {
                "keys" => keys().collect(),
                "values" => keys().map(|key| entry(&key)).collect(),
                _ => keys()
                    .map(|key| Value::from(vec![key.clone(), entry(&key)]))
                    .collect(),
            }
        }
        "update" => {
            let map = as_map(value).ok_or(ErrorKind::UnknownMethod)?;
            for other in given {
                if other.kind() != ValueKind::Map && Kwargs::try_from(other.clone()).is_err() {
                    return Err(Error::new(
                        ErrorKind::InvalidOperation,
                        "update(): needs a dict",
                    ));
                }
                map.update(&from_value(other).to_map());
            }
            Value::from(())
        }
        "setdefault" => {
            let map = as_map(value).ok_or(ErrorKind::UnknownMethod)?;
            let args = args(&["key", "default"])?;
            let key = args.str(0)?;
            if !map.has(key) {
                map.set(key, from_value(&args.values[1]));
            }
            map.get(key).as_ref().map(to_value).unwrap_or_default()
        }
        _ => return Err(ErrorKind::UnknownMethod.into()),
    })
}

#[cfg(test)]
#[path = "methods_tests.rs"]
mod methods_tests;
