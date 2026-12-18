// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! What an unquoted YAML scalar means, by the rules of YAML 1.1.
//!
//! Resource files have always been read by these rules, under which `yes` is a boolean and
//! `010` is eight. The writer asks the same question to know which strings need quotes.

use crate::node::Node;

const BINARY: u32 = 2;
const OCTAL: u32 = 8;
const HEX: u32 = 16;
const SIXTY: i128 = 60;
const SIXTY_FLOAT: f64 = 60.0;
const DATE_LENGTH: usize = 10;
/// The shape of `2026-12-18`, where `0` is any digit.
const DATE_SHAPE: &str = "0000-00-00";

/// What an unquoted scalar resolves to.
#[derive(Clone, Debug, PartialEq)]
pub enum Plain {
    /// A value other than a string.
    Value(Node),
    /// A plain string.
    Text,
    /// Something YAML gives a meaning to, but JSON does not: a timestamp, `=` or `<<`.
    /// It is read as a string, and has to be quoted to be written as one.
    Special,
}

/// Work out what an unquoted scalar means.
pub fn resolve(text: &str) -> Plain {
    if matches!(text, "" | "~" | "null" | "Null" | "NULL") {
        return Plain::Value(Node::Null);
    }
    if let Some(value) = boolean(text) {
        return Plain::Value(Node::Bool(value));
    }
    if let Some(value) = integer(text) {
        return Plain::Value(Node::Int(value));
    }
    if let Some(value) = float(text) {
        return Plain::Value(Node::Float(value));
    }
    // What is left with a prefix has no digits to it, as in `0x_`
    if matches!(text, "=" | "<<") || prefixed(signed(text).1).is_some() || is_timestamp(text) {
        return Plain::Special;
    }
    Plain::Text
}

fn boolean(text: &str) -> Option<bool> {
    match text {
        "yes" | "Yes" | "YES" | "true" | "True" | "TRUE" | "on" | "On" | "ON" => Some(true),
        "no" | "No" | "NO" | "false" | "False" | "FALSE" | "off" | "Off" | "OFF" => Some(false),
        _ => None,
    }
}

/// Split a sign off a number.
fn signed(text: &str) -> (bool, &str) {
    text.strip_prefix('-').map_or_else(
        || (false, text.strip_prefix('+').unwrap_or(text)),
        |rest| (true, rest),
    )
}

fn digits_or_underscores(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_digit() || c == '_')
}

/// Whether the text is the minutes or seconds of a base 60 number.
fn is_sixtieth(part: &str) -> bool {
    match part.as_bytes() {
        [unit] => unit.is_ascii_digit(),
        [ten, unit] => (b'0'..=b'5').contains(ten) && unit.is_ascii_digit(),
        _ => false,
    }
}

fn integer(text: &str) -> Option<i128> {
    let (negative, body) = signed(text);
    let plain = body.replace('_', "");
    let value = if let Some((digits, radix)) = prefixed(body) {
        i128::from_str_radix(&digits.replace('_', ""), radix).ok()
    } else if body.contains(':') {
        base_sixty(body)
    } else if body == "0" {
        Some(0)
    } else if !body.starts_with(|c: char| c.is_ascii_digit()) || !digits_or_underscores(body) {
        None
    } else if body.starts_with('0') {
        i128::from_str_radix(&plain, OCTAL).ok()
    } else {
        plain.parse().ok()
    }?;
    Some(if negative { -value } else { value })
}

/// The digits of a hexadecimal or binary number, and which of the two it is.
fn prefixed(body: &str) -> Option<(&str, u32)> {
    let (digits, radix) = match (body.strip_prefix("0x"), body.strip_prefix("0b")) {
        (Some(digits), _) => (digits, HEX),
        (_, Some(digits)) => (digits, BINARY),
        _ => return None,
    };
    let fits = !digits.is_empty() && digits.chars().all(|c| c == '_' || c.is_digit(radix));
    fits.then_some((digits, radix))
}

fn base_sixty(body: &str) -> Option<i128> {
    let mut parts = body.split(':');
    let first = parts.next()?;
    if !first.starts_with(|c: char| ('1'..='9').contains(&c)) || !digits_or_underscores(first) {
        return None;
    }
    let start = first.replace('_', "").parse().ok()?;
    parts.try_fold(start, |total: i128, part| {
        let part_value: i128 = is_sixtieth(part).then(|| part.parse().ok())??;
        total.checked_mul(SIXTY)?.checked_add(part_value)
    })
}

fn float(text: &str) -> Option<f64> {
    if matches!(text, ".nan" | ".NaN" | ".NAN") {
        return Some(f64::NAN);
    }
    let (negative, body) = signed(text);
    let sign = if negative { -1.0 } else { 1.0 };
    if matches!(body, ".inf" | ".Inf" | ".INF") {
        return Some(sign * f64::INFINITY);
    }

    let (whole, rest) = body.split_once('.')?;
    let (fraction, exponent) = rest
        .find(['e', 'E'])
        .map_or((rest, ""), |at| rest.split_at(at));
    if !digits_or_underscores(fraction) || !is_exponent(exponent) {
        return None;
    }
    if whole.contains(':') {
        return exponent
            .is_empty()
            .then(|| base_sixty_float(whole, fraction))
            .flatten()
            .map(|v| sign * v);
    }
    let starts_with_digit = |part: &str| part.starts_with(|c: char| c.is_ascii_digit());
    let leading = starts_with_digit(whole) && digits_or_underscores(whole);
    // Without a digit before the dot there has to be one after it, and there is no sign
    let bare = whole.is_empty() && starts_with_digit(fraction) && body.len() == text.len();
    if !leading && !bare {
        return None;
    }
    text.replace('_', "").parse().ok()
}

fn is_exponent(text: &str) -> bool {
    let Some(rest) = text.strip_prefix(['e', 'E']) else {
        return text.is_empty();
    };
    rest.strip_prefix(['+', '-'])
        .is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
}

fn base_sixty_float(whole: &str, fraction: &str) -> Option<f64> {
    let mut parts = whole.split(':');
    let first = parts.next()?;
    if !first.starts_with(|c: char| c.is_ascii_digit()) || !digits_or_underscores(first) {
        return None;
    }
    let start: f64 = first.replace('_', "").parse().ok()?;
    let total = parts.try_fold(start, |total, part| {
        let part_value: f64 = is_sixtieth(part).then(|| part.parse().ok())??;
        Some(total * SIXTY_FLOAT + part_value)
    })?;
    let fraction: f64 = format!("0.{}", fraction.replace('_', ""))
        .parse()
        .unwrap_or_default();
    Some(total + fraction)
}

/// Whether the text is a date, or a date and a time.
fn is_timestamp(text: &str) -> bool {
    let matches_shape = |text: &str, shape: &str| {
        text.len() == shape.len()
            && text.bytes().zip(shape.bytes()).all(|(c, s)| {
                if s == b'0' {
                    c.is_ascii_digit()
                } else {
                    c == s
                }
            })
    };
    if text
        .get(..DATE_LENGTH)
        .is_some_and(|date| matches_shape(date, DATE_SHAPE))
        && text.len() == DATE_LENGTH
    {
        return true;
    }
    let Some(at) = text.find(['T', 't', ' ', '\t']) else {
        return false;
    };
    let (date, time) = text.split_at(at);
    let date_shapes = [DATE_SHAPE, "0000-0-00", "0000-00-0", "0000-0-0"];
    let time = time
        .strip_prefix(['T', 't'])
        .unwrap_or_else(|| time.trim_start_matches([' ', '\t']));
    date_shapes.iter().any(|shape| matches_shape(date, shape)) && is_time(time, matches_shape)
}

fn is_time(text: &str, matches_shape: impl Fn(&str, &str) -> bool) -> bool {
    let end = text
        .find(|c: char| !c.is_ascii_digit() && c != ':')
        .unwrap_or(text.len());
    let (clock, rest) = text.split_at(end);
    if !["00:00:00", "0:00:00"]
        .iter()
        .any(|shape| matches_shape(clock, shape))
    {
        return false;
    }
    let rest = rest.strip_prefix('.').map_or(rest, |rest| {
        rest.trim_start_matches(|c: char| c.is_ascii_digit())
    });
    let zone = rest.trim_start_matches([' ', '\t']);
    if zone.is_empty() {
        return rest.is_empty();
    }
    let offset = zone.strip_prefix(['+', '-']).unwrap_or_default();
    zone == "Z"
        || ["0", "00", "0:00", "00:00"]
            .iter()
            .any(|shape| matches_shape(offset, shape))
}

#[cfg(test)]
#[path = "yaml_scalar_tests.rs"]
mod yaml_scalar_tests;
