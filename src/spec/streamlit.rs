// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Generate a web UI, with Streamlit.

use super::cli::{Attrs, Dialect, operations};
use super::{Files, Project, Resource, attr_routes, child, text};
use crate::error::Result;
use crate::map;
use crate::names::title;
use crate::node::{Map, Node};
use crate::templates::Template;
use crate::text::Json;

/// The template for one file with every resource.
pub const SINGLE: &str = "streamlit.py.jinja2";
/// The template for a file per resource.
pub const MODULE: &str = "streamlit_page.py.jinja2";

/// Turn a parameter into a column.
///
/// # Errors
/// When it has no name.
pub fn attr(param: &Map, known: &Attrs<'_>) -> Result<Map> {
    let name = text(param, "name")?;
    let mut schema = param.map("schema").unwrap_or_else(|| param.clone());
    // An embedded resource is shown as what it is a list of
    if schema.has("key") && schema.str("type").as_deref() == Some("array") {
        schema = child(&schema, "items", &name)?;
    }
    let choices = schema
        .get("enum")
        .map(|values| Json::default().write(&values));
    let column = match schema.str("type").as_deref() {
        _ if choices.is_some() => "SelectboxColumn",
        Some("integer") => "NumberColumn",
        Some("boolean") => "CheckboxColumn",
        Some("object") => "JsonColumn",
        Some("array") => "ListColumn",
        _ => "TextColumn",
    };
    Ok(map! {
        "pretty_name" => title(&name),
        "description" => param.get("description"),
        "type" => column,
        "data" => choices,
        "required" => known.is_required(param, &name),
        "name" => name,
    })
}

/// Generate the UI: one file, or one for each resource with a [`MODULE`] template.
///
/// `columns` has the order of the columns, by resource.
///
/// # Errors
/// When a resource lacks something a page needs, or the template fails.
pub fn generate(
    resources: &[Map],
    project: Project<'_>,
    backend_url: &str,
    columns: &Map,
    template: &Template,
    as_modules: bool,
) -> Result<Files> {
    let mut described = Vec::new();
    // There is no page for a single value of an attribute, only for the attribute
    for data in attr_routes::lift(resources, false)? {
        let resource = Resource::new(&data)?;
        described.push(map! {
            "key" => child(&resource.schema, "key", &resource.kind)?,
            "pretty_name" => title(&resource.kind),
            "operations" => operations(&resource, &mut Vec::new(), Dialect::Streamlit)?,
            "col_mapping" => columns.get(&resource.kind).unwrap_or(Node::Null),
            "baseurl" => resource.baseurl,
            "name" => resource.kind,
        });
    }

    let context = project.context();
    context.set("backend_url", backend_url);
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
#[path = "streamlit_tests.rs"]
mod streamlit_tests;
