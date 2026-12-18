// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! The Jinja templates, and rendering them.
//!
//! The templates were written for Jinja2, and custom ones given with `--template` still
//! are, so values print the way Python prints them and have the methods templates call.

use std::fmt;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use minijinja::value::{Enumerator, Object, ObjectRepr, ValueKind};
use minijinja::{AutoEscape, Environment, UndefinedBehavior, Value};

use crate::error::{Context, Result};
use crate::node::{List, Map, Node};
use crate::text::{self, Json};
use crate::{methods, names, yaml_write};

const YAML_INDENT: &str = "  ";
/// What Jinja2 indents with, and how wide it centers, unless told otherwise.
const INDENT: usize = 4;
const CENTER_WIDTH: i64 = 80;
const NEW_LIST: &str = "new_list";
/// What ends a `set` block.
const EMPTY_LISTS: [&str; 4] = [" -%}", " %}", "-%}", "%}"];

/// Declare the templates, each embedded under its path below `templates/`.
macro_rules! embed {
    ($($name:literal),* $(,)?) => {
        /// Every template, by name.
        pub const TEMPLATES: &[(&str, &str)] =
            &[$(($name, include_str!(concat!("../templates/", $name)))),*];
    };
}

embed![
    "Cargo.toml.jinja2",
    "_attr_groups.py.jinja2",
    "_attr_groups.rs.jinja2",
    "_handlers.rs.jinja2",
    "asyncapi.jinja2",
    "cli_module.py.jinja2",
    "cli_module.rs.jinja2",
    "main.py.jinja2",
    "main.rs.jinja2",
    "openapi.jinja2",
    "server/rust/Cargo.toml.jinja2",
    "server/rust/src/auth.rs.jinja2",
    "server/rust/src/backend.rs.jinja2",
    "server/rust/src/error.rs.jinja2",
    "server/rust/src/handlers.rs.jinja2",
    "server/rust/src/lib.rs.jinja2",
    "server/rust/src/main.rs.jinja2",
    "server/rust/src/resolver.rs.jinja2",
    "server/rust/tests/api.rs.jinja2",
    "streamlit.py.jinja2",
    "streamlit_page.py.jinja2",
    "validations/python/__init__.py.jinja2",
    "validations/python/ports.py.jinja2",
    "validations/python/rules.py.jinja2",
    "validations/python/runtime.py.jinja2",
    "validations/python/test_rules.py.jinja2",
    "validations/rust/mod.rs.jinja2",
    "validations/rust/ports.rs.jinja2",
    "validations/rust/rules.rs.jinja2",
    "validations/rust/runtime.rs.jinja2",
    "validations/rust/tests.rs.jinja2",
];

/// Make the lists of a template ones that `append` works on, as in Python: a `[]` that a
/// `set` ends with becomes a call that makes a list.
fn with_lists(source: &str) -> String {
    EMPTY_LISTS.iter().fold(source.to_owned(), |source, end| {
        source.replace(&format!("= []{end}"), &format!("= {NEW_LIST}(){end}"))
    })
}

/// Render one of firestone's own templates.
///
/// # Errors
/// When there is no such template, or it fails on this context.
pub fn render(name: &str, context: &Map) -> Result<String> {
    /// The environment with every template, parsed once.
    static PARSED: LazyLock<Result<Environment<'static>>> = LazyLock::new(|| {
        let mut env = environment();
        for (name, source) in TEMPLATES {
            env.add_template_owned(*name, with_lists(source))
                .context(*name)?;
        }
        Ok(env)
    });
    let env = PARSED.as_ref().map_err(Clone::clone)?;
    let template = env.get_template(name).context(name)?;
    template
        .render(to_value(&context.clone().into()))
        .map_err(|err| describe(&err))
        .context(name)
}

/// Render a template given as text.
///
/// # Errors
/// When the text is not a template, or it fails on this context.
pub fn render_text(source: &str, context: &Map) -> Result<String> {
    environment()
        .render_str(&with_lists(source), to_value(&context.clone().into()))
        .map_err(|err| describe(&err))
}

/// A template to render several times: one given by the user, or else one of firestone's.
#[derive(Debug)]
pub struct Template {
    pub(crate) custom: Option<String>,
    pub(crate) fallback: &'static str,
}

impl Template {
    /// Read the custom template, if one is given.
    ///
    /// # Errors
    /// When the file is there but cannot be read.
    pub fn load(custom: Option<&Path>, fallback: &'static str) -> Result<Self> {
        let custom = match custom {
            Some(path) => Some(std::fs::read_to_string(path).context(path.display())?),
            None => None,
        };
        Ok(Self { custom, fallback })
    }

    /// Render it.
    ///
    /// # Errors
    /// When it fails on this context.
    pub fn render(&self, context: &Map) -> Result<String> {
        self.custom.as_deref().map_or_else(
            || render(self.fallback, context),
            |source| render_text(source, context),
        )
    }
}

/// An error and what caused it, as the cause says where in the template it is.
fn describe(err: &minijinja::Error) -> crate::error::Error {
    let mut message = err.to_string();
    let mut source = std::error::Error::source(err);
    while let Some(cause) = source {
        message = format!("{message}: {cause}");
        source = cause.source();
    }
    crate::error::Error::new(message)
}

fn environment() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Lenient);
    env.set_auto_escape_callback(|_| AutoEscape::None);
    env.set_unknown_method_callback(|_, value, method, args| methods::call(value, method, args));
    env.set_formatter(|out, _, value| {
        if !value.is_undefined() {
            out.write_str(&text::display(&from_value(value)))?;
        }
        Ok(())
    });
    env.add_function(NEW_LIST, || to_value(&List::default().into()));
    env.add_filter("pascal", |name: &str| names::pascal(name));
    env.add_filter("string", |value: &Value| text::display(&from_value(value)));
    env.add_filter("tojson", |value: &Value| {
        Json {
            sort_keys: true,
            html_safe: true,
            unicode: false,
        }
        .write(&from_value(value))
    });
    env.add_filter("indent", indent);
    env.add_filter("center", |text: &Value, width: Option<i64>| {
        let text = text::display(&from_value(text));
        methods::pad(&text, "center", width.unwrap_or(CENTER_WIDTH), " ")
    });
    env.add_filter("yaml_pretty", |value: &Value| {
        yaml_pretty(&from_value(value))
    });
    env
}

/// Write a value as YAML, indented to go under a key.
fn yaml_pretty(node: &Node) -> String {
    let written = yaml_write::write(node);
    let lines: Vec<String> = written
        .lines()
        .map(|line| format!("{YAML_INDENT}{line}"))
        .collect();
    lines.join("\n").trim_end().to_owned()
}

/// A node as a template sees it. It stays the same node, so what is shared stays shared.
pub fn to_value(node: &Node) -> Value {
    match node {
        Node::Null => Value::from(()),
        Node::Bool(value) => Value::from(*value),
        Node::Int(value) => Value::from(*value),
        Node::Float(value) => Value::from(*value),
        Node::Str(value) => Value::from(value.clone()),
        Node::List(list) => Value::from_object(ListObject(list.clone())),
        Node::Map(map) => Value::from_object(MapObject(map.clone())),
    }
}

/// The node behind a value, or the closest to it for a value made in a template.
pub fn from_value(value: &Value) -> Node {
    if let Some(list) = value.downcast_object_ref::<ListObject>() {
        return list.0.clone().into();
    }
    if let Some(map) = value.downcast_object_ref::<MapObject>() {
        return map.0.clone().into();
    }
    let items = || value.try_iter().into_iter().flatten();
    match value.kind() {
        ValueKind::Undefined | ValueKind::None => Node::Null,
        ValueKind::Bool => Node::Bool(value.is_true()),
        ValueKind::Number => i128::try_from(value.clone())
            .ok()
            .filter(|_| value.is_integer())
            .map(Node::Int)
            .or_else(|| f64::try_from(value.clone()).ok().map(Node::Float))
            .unwrap_or_default(),
        ValueKind::Seq | ValueKind::Iterable => items().map(|item| from_value(&item)).collect(),
        ValueKind::Map => Node::Map(
            items()
                .map(|key| {
                    (
                        key.to_string(),
                        from_value(&value.get_item(&key).unwrap_or_default()),
                    )
                })
                .collect(),
        ),
        _ => value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned)
            .into(),
    }
}

#[derive(Debug)]
struct ListObject(List);

impl Object for ListObject {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Seq
    }

    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.0.get(key.as_usize()?).as_ref().map(to_value)
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Seq(self.0.len())
    }
}

#[derive(Debug)]
struct MapObject(Map);

impl Object for MapObject {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.0.get(key.as_str()?).as_ref().map(to_value)
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Values(self.0.keys().into_iter().map(Value::from).collect())
    }

    fn render(self: &Arc<Self>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&text::literal(&self.0.clone().into()))
    }
}

/// The list of firestone behind a value, if it is one. One written in a template is not.
pub fn as_list(value: &Value) -> Option<List> {
    Some(value.downcast_object_ref::<ListObject>()?.0.clone())
}

/// The map of firestone behind a value, if it is one. One written in a template is not.
pub fn as_map(value: &Value) -> Option<Map> {
    Some(value.downcast_object_ref::<MapObject>()?.0.clone())
}

/// Indent lines as Jinja2 does, which also makes every line end the same.
fn indent(text: &str, width: Option<usize>, first: Option<bool>, blank: Option<bool>) -> String {
    let space = " ".repeat(width.unwrap_or(INDENT));
    // So that a line end at the end is one more, empty line
    let lines = methods::split_lines(&format!("{text}\n"), false);
    let lines = lines.iter().enumerate().map(|(at, line)| {
        let plain = if at == 0 {
            !first.unwrap_or(false)
        } else {
            line.is_empty() && !blank.unwrap_or(false)
        };
        if plain {
            line.clone()
        } else {
            format!("{space}{line}")
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
#[path = "templates_tests.rs"]
mod templates_tests;
