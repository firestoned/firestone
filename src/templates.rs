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
use minijinja::{AutoEscape, Environment, ErrorKind, State, UndefinedBehavior, Value};

use crate::error::{Context, Result};
use crate::node::{List, Map, Node};
use crate::text::{self, Json};
use crate::{names, yaml_write};

const YAML_INDENT: &str = "  ";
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
    env.set_unknown_method_callback(call_method);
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
    lines
        .join(
            "
",
        )
        .trim_end()
        .to_owned()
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

/// The methods of Python's strings and dicts that templates use.
fn call_method(
    _: &mut State<'_, '_>,
    value: &Value,
    method: &str,
    args: &[Value],
) -> std::result::Result<Value, minijinja::Error> {
    let arg = |at: usize| args.get(at).and_then(Value::as_str).unwrap_or_default();
    if let Some(text) = value.as_str() {
        return Ok(match method {
            "capitalize" => names::capitalize(text).into(),
            "lower" => text.to_lowercase().into(),
            "upper" => text.to_uppercase().into(),
            "strip" => text.trim().into(),
            "replace" => text.replace(arg(0), arg(1)).into(),
            "startswith" => text.starts_with(arg(0)).into(),
            "endswith" => text.ends_with(arg(0)).into(),
            "split" if args.is_empty() => text.split_whitespace().map(Value::from).collect(),
            "split" => text.split(arg(0)).map(Value::from).collect(),
            "join" => {
                let mut parts = Vec::new();
                for part in args.first().unwrap_or(&Value::default()).try_iter()? {
                    parts.push(part.to_string());
                }
                parts.join(text).into()
            }
            _ => return Err(ErrorKind::UnknownMethod.into()),
        });
    }
    if let (Some(list), "append", Some(item)) = (
        value.downcast_object_ref::<ListObject>(),
        method,
        args.first(),
    ) {
        list.0.push(from_value(item));
        return Ok(Value::from(()));
    }
    if value.kind() == ValueKind::Map {
        let entry = |key: &Value| value.get_item(key).unwrap_or_default();
        let keys = || value.try_iter().into_iter().flatten();
        return Ok(match method {
            "get" => {
                let found = args.first().map(entry).unwrap_or_default();
                let default = || args.get(1).cloned().unwrap_or_else(|| Value::from(()));
                if found.is_undefined() {
                    default()
                } else {
                    found
                }
            }
            "keys" => keys().collect(),
            "values" => keys().map(|key| entry(&key)).collect(),
            "items" => keys()
                .map(|key| Value::from(vec![key.clone(), entry(&key)]))
                .collect(),
            _ => return Err(ErrorKind::UnknownMethod.into()),
        });
    }
    Err(ErrorKind::UnknownMethod.into())
}

#[cfg(test)]
#[path = "templates_tests.rs"]
mod templates_tests;
