// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Turning one name into another: singular, capitalized, `PascalCase`, an operation id.

/// The plural endings that only lose their last two letters, as in `addresses`.
const ES_ENDINGS: [&str; 5] = ["ses", "xes", "ches", "shes", "zes"];
const ES: &str = "es";
const IES: &str = "ies";

/// Convert a name to `PascalCase`, keeping inner capitals.
pub fn pascal(name: &str) -> String {
    name.split('_').map(upper_first).collect()
}

/// Capitalize the first letter, and leave the rest alone.
pub fn upper_first(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Capitalize the first letter, and lower the rest.
pub fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()
    })
}

/// Split a name on underscores and capitalize the words.
pub fn title(name: &str) -> String {
    name.split('_')
        .map(capitalize)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Convert a plural resource name to its singular form.
///
/// Handles common English patterns. An irregular one needs an explicit `singular` in the
/// resource, which callers prefer over this.
pub fn to_singular(name: &str) -> String {
    if ES_ENDINGS.iter().any(|ending| name.ends_with(ending)) {
        return name.strip_suffix(ES).unwrap_or(name).to_owned();
    }
    if let Some(stem) = name.strip_suffix(IES).filter(|stem| !stem.is_empty()) {
        return format!("{stem}y");
    }
    if name.ends_with("ss") {
        return name.to_owned();
    }
    name.strip_suffix('s').unwrap_or(name).to_owned()
}

/// Get a unique operation id for a path and method.
pub fn operation_id(path: &str, method: &str) -> String {
    let path = path.get(1..).unwrap_or_default();
    let id: String = path
        .chars()
        .filter(|c| !matches!(c, '{' | '}'))
        .map(|c| if c == '/' { '_' } else { c })
        .collect();
    format!("{id}_{method}")
}

/// Flatten text to one line, for a comment or a help string that a newline would end.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod names_tests;
