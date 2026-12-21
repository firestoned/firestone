// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Generate a Python command line client, with Click.

use super::cli::{Attrs, Dialect, operations};
use super::{Files, Project, Resource, attr_routes, text};
use crate::error::Result;
use crate::map;
use crate::node::{Map, Node};
use crate::templates::Template;
use crate::text::display;

/// The template for one file with every resource.
pub const SINGLE: &str = "main.py.jinja2";
/// The template for a file per resource.
pub const MODULE: &str = "cli_module.py.jinja2";

/// A function generating a client, in either language.
pub type Generate = fn(&[Map], Project<'_>, &str, &str, &Template, bool) -> Result<Files>;

/// Turn a parameter into a Click option.
///
/// # Errors
/// When it has no name.
pub fn attr(param: &Map, known: &Attrs<'_>) -> Result<Map> {
    let name = text(param, "name")?;
    let schema = param.map("schema").unwrap_or_else(|| param.clone());
    let attr = map! {
        "argument" => known.is_key(&name),
        "description" => param.get("description"),
        "type" => click_type(&schema),
        "required" => known.is_required(param, &name),
        "name" => name,
    };
    if let Some(default) = param.get("default").filter(|default| !default.is_null()) {
        attr.set("default", default);
    }
    Ok(attr)
}

/// The Click type for a schema, or null for one Click has no type for.
fn click_type(schema: &Map) -> Node {
    let kind = schema.get("type").unwrap_or_else(|| "string".into());
    let item = schema.map("items").and_then(|items| items.str("type"));
    match kind.as_str() {
        Some("array") if item.as_deref() != Some("object") => "cli.StrList".into(),
        Some("object" | "array") => "cli.FromJsonOrYaml()".into(),
        _ if schema.has("enum") => {
            let values: Vec<String> = schema
                .list("enum")
                .unwrap_or_default()
                .items()
                .iter()
                .map(display)
                .collect();
            format!("click.Choice([\"{}\"])", values.join("\",\"")).into()
        }
        Some("string") => "str".into(),
        Some("integer") => "int".into(),
        Some("boolean") => "bool".into(),
        _ => Node::Null,
    }
}

/// Generate the client: one file, or one for each resource with a [`MODULE`] template.
///
/// # Errors
/// When a resource lacks something a command needs, or the template fails.
pub fn generate(
    resources: &[Map],
    project: Project<'_>,
    pkg: &str,
    client_pkg: &str,
    template: &Template,
    as_modules: bool,
) -> Result<Files> {
    let mut described = Vec::new();
    for data in attr_routes::lift(resources, true)? {
        let resource = Resource::new(&data)?;
        let mut keys = Vec::new();
        let operations = operations(&resource, &mut keys, Dialect::Python)?;
        let groups = attr_routes::cli_groups(
            &resource.singular,
            &resource.schema,
            &resource.instance_url()?,
            &keys,
            Dialect::Python,
        )?;
        described.push(map! {
            "name" => resource.kind,
            "url_name" => resource.plural,
            "comp_name" => resource.singular,
            "operations" => operations,
            "attr_groups" => groups,
        });
    }

    let context = project.context();
    context.set("pkg", pkg);
    context.set("client_pkg", client_pkg);
    if !as_modules {
        context.set("rsrcs", described);
        return Ok(vec![(String::new(), template.render(&context)?)]);
    }
    let module = |described: Map| {
        let name = text(&described, "name")?;
        context.set("rsrc", described);
        Ok((name, template.render(&context)?))
    };
    described.into_iter().map(module).collect()
}

#[cfg(test)]
#[path = "cli_python_tests.rs"]
mod cli_python_tests;
