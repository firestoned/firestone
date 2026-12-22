// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Generate a Rust command line client, with Clap.

use super::cli::{Attrs, Dialect, operations};
use super::{Files, Project, Resource, attr_routes, key_names, maps, text};
use crate::error::{Error, Result};
use crate::map;
use crate::names::capitalize;
use crate::node::{Map, Node};
use crate::templates::{self, Template};
use crate::text::display;

/// The template for one file with every resource.
pub const SINGLE: &str = "main.rs.jinja2";
/// The template for a file per resource.
pub const MODULE: &str = "cli_module.rs.jinja2";

/// The keyword for the crate itself, which is no crate to depend on.
const THIS_CRATE: &str = "crate";

/// What has to be escaped to be a name. Not every keyword there is: changing the set
/// changes the fields of what was generated before.
const KEYWORDS: [&str; 24] = [
    "type", "match", "self", "Self", "super", "trait", "impl", "fn", "const", "static", "let",
    "mut", "ref", "move", "as", "use", "pub", "mod", "crate", "extern", "where", "unsafe", "async",
    "await",
];

/// How many numbers a version of a crate has.
const SEMVER_PARTS: usize = 3;

fn snake_case(name: &str) -> String {
    let snake = name.replace(['-', ' '], "_");
    if KEYWORDS.contains(&snake.as_str()) {
        format!("r#{snake}")
    } else {
        snake
    }
}

fn pascal_case(name: &str) -> String {
    name.split(['-', ' ', '_']).map(capitalize).collect()
}

fn crate_name(package: &str) -> String {
    package.replace('.', "_")
}

/// Turn a parameter into a Clap option.
///
/// # Errors
/// When it has no name.
pub fn attr(param: &Map, known: &Attrs<'_>) -> Result<Map> {
    let name = text(param, "name")?;
    let schema = param.map("schema").unwrap_or_else(|| param.clone());
    let items = schema.map("items").unwrap_or_default();
    let kind = schema.str("type");
    let is_array = kind.as_deref() == Some("array");
    let is_enum = schema.has("enum");
    let is_enum_array = is_array && items.has("enum");

    let is_list = is_array && (is_enum_array || items.str("type").as_deref() != Some("object"));
    // An object, or a list of them, is given as JSON: there is no option for its inside
    let is_json = matches!(kind.as_deref(), Some("object" | "array")) && !is_list;
    let rust_type = match kind.as_deref() {
        _ if is_list => "Vec<String>".to_owned(),
        _ if is_json => "String".to_owned(),
        _ if is_enum => format!("{}Enum", pascal_case(&name)),
        Some("integer") => "i64".to_owned(),
        Some("number") => "f64".to_owned(),
        Some("boolean") => "bool".to_owned(),
        _ => "String".to_owned(),
    };
    let attr = map! {
        "argument" => known.is_key(&name),
        "rust_name" => snake_case(&name),
        "description" => param.get("description").unwrap_or_else(|| "".into()),
        "type" => rust_type,
        "required" => known.is_required(param, &name),
        "is_enum" => is_enum,
        "is_enum_array" => is_enum_array,
        "is_json" => is_json,
        "in" => param.get("in").unwrap_or_else(|| "body".into()),
        "name" => name,
    };
    let values = if is_enum_array {
        items.list("enum")
    } else {
        schema.list("enum")
    };
    if let Some(values) = values {
        let variants =
            |value: &Node| map! {"name" => pascal_case(&display(value)), "value" => value.clone()};
        attr.set(
            "enum_variants",
            values.items().iter().map(variants).collect::<Vec<Map>>(),
        );
        attr.set("enum_values", values);
    }
    if let Some(default) = param.get("default").filter(|default| !default.is_null()) {
        attr.set("default", default);
    }
    attr.set("schema", schema);
    Ok(attr)
}

/// What an option goes into the request body of.
struct Body<'a> {
    comp_name: &'a str,
    op_name: &'a str,
    keys: &'a [String],
    client_pkg: &'a str,
}

impl Body<'_> {
    /// Add to an option how its value becomes that of a field of the request body.
    fn describe(&self, attr: &Map) -> Result<()> {
        let name = text(attr, "name")?;
        let is_path_key = attr.truthy("argument") && self.keys.contains(&name);
        let conversion = if is_path_key {
            // The path has the key already, so an update leaves it out of the body
            "None".to_owned()
        } else if attr.truthy("is_enum_array") || attr.truthy("is_enum") {
            self.describe_enum(attr, &name)
        } else {
            self.conversion(attr, &name)?
        };
        attr.set("body_conversion", conversion);
        attr.set("is_path_param_in_body", is_path_key);
        attr.set("needs_none_in_update", is_path_key);
        Ok(())
    }

    /// The template writes a `match` for an enum, from the variants of both sides.
    fn describe_enum(&self, attr: &Map, name: &str) -> String {
        let model = format!(
            "{}::models::{}_{}::{}",
            self.client_pkg,
            self.op_name,
            self.comp_name,
            pascal_case(name)
        );
        let mapping = |variant: &Map| {
            map! {"cli_variant" => variant.get("name"), "model_variant" => variant.get("name")}
        };
        attr.set(
            "enum_variant_mappings",
            maps(attr.list("enum_variants"))
                .iter()
                .map(mapping)
                .collect::<Vec<Map>>(),
        );
        if attr.truthy("is_enum_array") {
            attr.set("enum_item_type", model);
            return "ENUM_ARRAY_MATCH".to_owned();
        }
        attr.set("enum_model_type", model);
        if attr.has("default") {
            attr.set("enum_has_default", true);
        }
        "ENUM_MATCH".to_owned()
    }

    /// The expression for any other option.
    fn conversion(&self, attr: &Map, name: &str) -> Result<String> {
        let field = format!("args.{}", text(attr, "rust_name")?);
        let required = attr.truthy("required");
        let schema = attr.map("schema").unwrap_or_default();
        if attr.truthy("is_json") {
            // As the template has it: a default makes the option no Option, except when
            // updating, where it can be left out
            let is_option = !required && (!attr.has("default") || self.op_name == "update");
            return json_conversion(&field, attr, is_option, required);
        }
        Ok(match text(attr, "type")?.as_str() {
            // The model has these as a nullable value of any type
            "String"
                if schema.get("expose") == Some(Node::Bool(false))
                    || self.keys.iter().any(|key| key == name) =>
            {
                if required {
                    format!("Some(serde_json::Value::String({field}.clone()))")
                } else {
                    format!("{field}.as_ref().map(|s| Some(serde_json::Value::String(s.clone())))")
                }
            }
            // With a default, the option is no Option when creating. When updating it is, so
            // that it can be left out.
            "String" if attr.has("default") && !required && self.op_name != "update" => {
                format!("Some({field}.clone())")
            }
            "i64" if required => format!("{field} as i32"),
            "i64" => format!("{field}.map(|v| v as i32)"),
            "bool" => field,
            _ => format!("{field}.clone()"),
        })
    }
}

/// The expression parsing an option given as JSON into its field of the request body.
///
/// The type is left to the compiler, as only the client crate knows it: a model of its own
/// in a `Box`, a map, or a list of either. JSON that is not valid is an error that names
/// the option, not a value left out.
fn json_conversion(field: &str, attr: &Map, is_option: bool, required: bool) -> Result<String> {
    let option = text(attr, "rust_name")?
        .trim_start_matches("r#")
        .replace('_', "-");
    let parse = |text: &str| {
        format!("serde_json::from_str({text}).map_err(|e| format!(\"--{option}: {{e}}\"))")
    };
    Ok(match (is_option, required) {
        (true, _) => format!("{field}.as_deref().map(|s| {}).transpose()?", parse("s")),
        (false, true) => format!("{}?", parse(&format!("&{field}"))),
        // An option with a default, for a field that may be left out
        (false, false) => format!("Some({}?)", parse(&format!("&{field}"))),
    })
}

/// The expression passing a path or query argument to the client crate.
fn client_arg(attr: &Map) -> Result<String> {
    let name = format!("args.{}", text(attr, "rust_name")?);
    let optional = !attr.truthy("required");
    let is_int64 = attr
        .map("schema")
        .and_then(|schema| schema.str("format"))
        .as_deref()
        == Some("int64");
    let kind = if attr.truthy("is_enum") {
        "String".to_owned()
    } else {
        text(attr, "type")?
    };
    Ok(match kind.as_str() {
        _ if attr.str("in").as_deref() == Some("path") => format!("&{name}"),
        "String" if optional => format!("{name}.as_deref()"),
        "String" => format!("&{name}"),
        "Vec<String>" if optional => format!("Some({name}.clone())"),
        "Vec<String>" => format!("{name}.clone()"),
        "i64" if is_int64 => name,
        "i64" if optional => format!("{name}.map(|value| value as i32)"),
        "i64" => format!("{name} as i32"),
        _ => name,
    })
}

/// The nested command groups for the individual values of an attribute.
fn attr_groups(resource: &Resource, keys: &[Map]) -> Result<Vec<Map>> {
    let groups = attr_routes::cli_groups(
        &resource.singular,
        &resource.schema,
        &resource.instance_url()?,
        keys,
        Dialect::Rust,
    )?;
    for operation in groups
        .iter()
        .flat_map(|group| maps(group.list("operations")))
    {
        // The client crate takes the body first, then what is required, then the rest, each
        // in the order of the document: the same options the other commands need
        // openapi-generator to be given
        let (required, optional): (Vec<Map>, Vec<Map>) = ["query_attrs", "path_attrs"]
            .into_iter()
            .flat_map(|attrs| maps(operation.list(attrs)))
            .partition(|attr| attr.truthy("required"));
        let mut args: Vec<String> = operation
            .str("body_model")
            .iter()
            .map(|_| "req_body".to_owned())
            .collect();
        for attr in required.iter().chain(&optional) {
            args.push(client_arg(attr)?);
        }
        operation.set("client_args", args);
        operation.set(
            "body_rust_key",
            operation.str("body_key").map(|key| snake_case(&key)),
        );
    }
    Ok(groups)
}

/// What the module of a resource is called. A `namespace` keeps resources of the same kind
/// from different projects apart.
fn module_name(data: &Map) -> Result<String> {
    let kind = text(data, "kind")?;
    Ok(data
        .text("namespace")
        .map_or_else(|| kind.clone(), |namespace| format!("{namespace}_{kind}")))
}

fn check_module_names(resources: &[Map]) -> Result<()> {
    let mut seen: Vec<(String, String)> = Vec::new();
    for data in resources {
        let (name, kind) = (module_name(data)?, text(data, "kind")?);
        if let Some((_, earlier)) = seen.iter().find(|(known, _)| *known == name) {
            return Err(Error::new(format!(
                "Duplicate module name '{name}': resource kind='{kind}' collides with a previously seen resource \
                 kind='{earlier}'. Set a unique 'namespace' key on one of them to disambiguate."
            )));
        }
        seen.push((name, kind));
    }
    Ok(())
}

fn client_crate(data: &Map, default: &str) -> String {
    crate_name(data.str("client_pkg").as_deref().unwrap_or(default))
}

fn describe(data: &Map, client_pkg: &str) -> Result<Map> {
    let resource = Resource::new(data)?;
    let client_pkg = client_crate(data, client_pkg);
    let module_name = module_name(data)?;
    let mut keys = Vec::new();
    let operations = operations(&resource, &mut keys, Dialect::Rust)?;
    let names = key_names(&keys);

    for operation in ["resource", "instance"]
        .into_iter()
        .flat_map(|level| maps(operations.list(level)))
    {
        let op_name = text(&operation, "name")?;
        let body = Body {
            comp_name: &resource.singular,
            op_name: &op_name,
            keys: &names,
            client_pkg: &client_pkg,
        };
        let attrs = maps(operation.list("attrs"));
        for attr in &attrs {
            body.describe(attr)?;
        }
        let query = attrs
            .into_iter()
            .filter(|attr| attr.str("in").as_deref() == Some("query"));
        operation.set("query_params", query.collect::<Vec<Map>>());
        operation.set("pascal_name", pascal_case(&op_name));
    }

    Ok(map! {
        "attr_groups" => attr_groups(&resource, &keys)?,
        "operations" => operations,
        "pascal_name" => pascal_case(&module_name),
        "upper_name" => module_name.to_uppercase().replace(['-', ' '], "_"),
        "module_name" => module_name,
        "comp_name_pascal" => pascal_case(&resource.singular),
        "comp_name" => resource.singular,
        "client_pkg" => client_pkg,
        "name" => resource.plural,
    })
}

/// Generate the client: one file, or one for each resource with a [`MODULE`] template.
///
/// # Errors
/// When two resources would share a module, a resource lacks something a command needs, or
/// the template fails.
pub fn generate(
    resources: &[Map],
    project: Project<'_>,
    pkg: &str,
    client_pkg: &str,
    template: &Template,
    as_modules: bool,
) -> Result<Files> {
    check_module_names(resources)?;
    let described: Vec<Map> = attr_routes::lift(resources, true)?
        .iter()
        .map(|data| describe(data, client_pkg))
        .collect::<Result<_>>()?;

    let context = project.context();
    context.set("pkg", pkg);
    if !as_modules {
        context.set("client_pkg", crate_name(client_pkg));
        context.set("rsrcs", described);
        return Ok(vec![(String::new(), template.render(&context)?)]);
    }
    let module = |described: Map| {
        let name = text(&described, "module_name")?;
        context.set("client_pkg", described.get("client_pkg"));
        context.set("rsrc", described);
        Ok((name, template.render(&context)?))
    };
    described.into_iter().map(module).collect()
}

/// Generate a `Cargo.toml` for the client, listing every client crate it uses.
///
/// Their versions are left to fill in, as they depend on the layout of the workspace.
///
/// # Errors
/// When the template fails.
pub fn cargo_toml(
    resources: &[Map],
    project: Project<'_>,
    pkg: &str,
    client_pkg: &str,
) -> Result<String> {
    let mut crates: Vec<String> = Vec::new();
    for data in resources {
        // A model can come from a crate that is no resource's own
        let overrides = data
            .map("model_pkg_overrides")
            .unwrap_or_default()
            .entries();
        let overrides = overrides
            .iter()
            .map(|(_, package)| crate_name(&display(package)));
        for name in std::iter::once(client_crate(data, client_pkg)).chain(overrides) {
            // A path within a crate is not the name of one
            if name != THIS_CRATE && !name.contains("::") && !crates.contains(&name) {
                crates.push(name);
            }
        }
    }
    templates::render(
        "Cargo.toml.jinja2",
        &map! {"pkg" => pkg, "version" => crate_version(project.version), "client_pkgs" => crates},
    )
}

/// The version of an API as Cargo takes it, which is three numbers: `1.0` is `1.0.0`.
///
/// Anything else is left as it is, for Cargo to say what is wrong with it.
fn crate_version(version: &str) -> String {
    let version = version.strip_prefix('v').unwrap_or(version);
    let numbers: Vec<&str> = version.split('.').collect();
    let plain = numbers
        .iter()
        .all(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
    if !plain || numbers.len() >= SEMVER_PARTS {
        return version.to_owned();
    }
    let zeros = vec!["0"; SEMVER_PARTS - numbers.len()];
    [numbers, zeros].concat().join(".")
}

#[cfg(test)]
#[path = "cli_rust_tests.rs"]
mod cli_rust_tests;
