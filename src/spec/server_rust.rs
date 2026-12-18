// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Generate the glue between a rust-axum server and your storage.
//!
//! The server itself is not firestone's to write: `openapi-generator -g rust-axum` already
//! turns the `OpenAPI` document into a router, typed models, authentication and request
//! validation. What it leaves behind is a set of traits with a method per operation, and
//! for a real API that is dozens of methods that have to exist before anything compiles.
//!
//! This generates those: every method, wired to a `Backend` trait that is the one thing
//! firestone cannot know, plus the adapter that lets the validation rules reach the same
//! backend. All of it is derived from the document the server was generated from, so the
//! two cannot disagree about a name.

use std::collections::BTreeMap;

use super::validations::{self, Language};
use super::{Files, JSON, Project, finish, maps, openapi};
use crate::error::Result;
use crate::log;
use crate::map;
use crate::names::{one_line, pascal, upper_first};
use crate::node::{Key, List, Map, Node};
use crate::templates::render;
use crate::text::{Json, display};
use crate::yaml_read;

/// Generated every time, because they follow the `OpenAPI` document exactly. `lib.rs` is one
/// of them as the modules it declares depend on the document.
const GENERATED: [&str; 3] = ["src/handlers.rs", "src/lib.rs", "tests/api.rs"];

/// Written once, then yours: the `Backend` you implement and the tokens you accept survive
/// generating again.
pub const SCAFFOLD: [&str; 5] = [
    "Cargo.toml",
    "src/main.rs",
    "src/error.rs",
    "src/backend.rs",
    "src/auth.rs",
];

/// The methods that can be validated.
const MUTATING: [&str; 4] = ["post", "put", "patch", "delete"];
/// The actions whose handler reads what the backend returned.
const READS: [&str; 5] = ["list", "create", "fetch", "update", "attr_get"];
/// The actions whose handler writes the request body, and cannot do without one.
const WRITES: [&str; 3] = ["create", "update", "attr_set"];
/// The actions whose handler does not need the key.
const KEYLESS: [&str; 3] = ["head", "list", "create"];
/// The actions that return something only if the document says so.
const MAY_READ: [&str; 3] = ["remove", "attr_set", "attr_remove"];

const DEFAULT: &str = "default";
const ANY_VALUE: &str = "serde_json::Value";
const SAMPLE_TEXT: &str = "x";
const SAMPLE_NUMBER: f64 = 1.5;
const SAMPLE_KEY: &str = "test-key";
const VERSION_PARTS: usize = 3;
const DEFAULT_VERSION: &str = "0.1.0";

/// The Rust type openapi-generator chooses for a scalar.
fn rust_type(schema: &Map) -> &'static str {
    let (kind, format) = (schema.str("type"), schema.str("format"));
    match (kind.as_deref(), format.as_deref()) {
        // An int64 that came through as i32 would not satisfy the generated trait
        (Some("integer"), Some("int64")) => "i64",
        (Some("integer"), _) => "i32",
        (Some("number"), Some("float")) => "f32",
        (Some("number"), _) => "f64",
        (Some("string"), _) => "String",
        (Some("boolean"), _) => "bool",
        // This will not match what openapi-generator chose, and so fails to compile rather
        // than misbehaves. That is the right way round: firestone controls the schema.
        _ => ANY_VALUE,
    }
}

/// The response variant openapi-generator generates.
fn variant(code: &str, description: &str) -> String {
    let status = if code == DEFAULT { "0" } else { code };
    let words: String = description.split_whitespace().map(upper_first).collect();
    format!("Status{status}_{words}")
}

/// The name of the component a schema refers to.
fn referred(schema: &Map) -> Option<String> {
    schema
        .str("$ref")
        .and_then(|reference| reference.rsplit('/').next().map(str::to_owned))
}

/// The Rust type of an operation's request body, if it has one.
fn body_type(operation: &Map) -> Option<String> {
    let body = operation.map("requestBody")?;
    let schema = body
        .map("content")
        .and_then(|content| content.map(JSON)?.map("schema"))
        .unwrap_or_default();
    let named = |schema: &Map| {
        referred(schema).map_or_else(
            || rust_type(schema).to_owned(),
            |name| format!("models::{}", pascal(&name)),
        )
    };
    if schema.str("type").as_deref() == Some("array") && !schema.has("$ref") {
        return Some(format!(
            "Vec<{}>",
            named(&schema.map("items").unwrap_or_default())
        ));
    }
    Some(named(&schema))
}

/// The response a handler returns when nothing went wrong.
fn success(operation: &Map) -> Option<Map> {
    let mut responses = operation.map("responses")?.entries();
    responses.sort_by_key(|(code, _)| code.to_string());
    let (code, response) = responses
        .into_iter()
        .find(|(code, _)| matches!(code.to_string().as_str(), "200" | "201" | DEFAULT))?;
    let response = response.to_map();
    let description = response
        .get("description")
        .as_ref()
        .map(display)
        .unwrap_or_default();
    Some(map! {
        "variant" => variant(&code.to_string(), &description),
        "payload" => response.truthy("content"),
    })
}

/// What a path is, and the attribute it is for.
fn shape(path: &str) -> (&'static str, Option<&str>) {
    let mut keys = path.split('/').filter(|part| part.starts_with('{'));
    let last = path
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or_default();
    match (keys.next(), keys.next()) {
        (None, _) => ("collection", None),
        // The resource is named by the first key, not the last, so none of the backend calls
        // apply: a remove would delete a resource that happens to have the inner key
        (_, Some(_)) => ("embedded", None),
        _ if last.starts_with('{') => ("instance", None),
        _ => ("attribute", Some(last)),
    }
}

/// What the handler of an operation does, or nothing if firestone cannot say.
///
/// The template goes by this rather than work it out again. What is not here is not guessed
/// at: a POST to an embedded collection appends and a PATCH merges, and neither replaces.
fn action(shape: &str, method: &str, has_body: bool) -> Option<&'static str> {
    let action = match (shape, method) {
        ("embedded", _) => None,
        (_, "head") => Some("head"),
        ("collection", "get") => Some("list"),
        ("collection", "post") => Some("create"),
        ("instance", "get") => Some("fetch"),
        ("instance", "put" | "patch") => Some("update"),
        ("instance", "delete") => Some("remove"),
        ("attribute", "get") => Some("attr_get"),
        ("attribute", "put") => Some("attr_set"),
        ("attribute", "delete") => Some("attr_remove"),
        _ => None,
    };
    action.filter(|action| has_body || !WRITES.contains(action))
}

/// The same path with its parameters filled in.
fn test_path(path: &str) -> String {
    let fill = |part: &'_ str| {
        if part.starts_with('{') {
            SAMPLE_KEY.to_owned()
        } else {
            part.to_owned()
        }
    };
    path.split('/').map(fill).collect::<Vec<_>>().join("/")
}

/// The properties of a request model, and the names of those it requires.
///
/// A model for creating is `allOf` the base and what is required, so both halves matter.
fn model(spec: &Map, body_type: Option<&str>) -> (Map, Vec<Node>) {
    let properties = Map::default();
    let schemas = spec
        .map("components")
        .and_then(|components| components.map("schemas"))
        .unwrap_or_default();
    let wanted = body_type.and_then(|name| name.strip_prefix("models::"));
    let found = schemas
        .entries()
        .into_iter()
        .find(|(name, _)| Some(pascal(&name.to_string()).as_str()) == wanted);
    let Some((_, Node::Map(model))) = found else {
        return (properties, Vec::new());
    };
    let mut required = Vec::new();
    for part in model
        .list("allOf")
        .map_or_else(|| vec![model.clone()], |parts| maps(Some(parts)))
    {
        required.extend(part.list("required").unwrap_or_default().items());
        let base = referred(&part)
            .and_then(|name| schemas.map(&name))
            .unwrap_or(part);
        properties.update(&base.map("properties").unwrap_or_default());
    }
    (properties, required)
}

/// A body with the required fields of a model, as the generated tests have to post something
/// the request validation accepts.
fn sample_body(spec: &Map, body_type: Option<&str>) -> Map {
    let (properties, required) = model(spec, body_type);
    let body = Map::default();
    for name in required {
        let name = display(&name);
        let prop = properties.map(&name).unwrap_or_default();
        let choice = prop.list("enum").and_then(|choices| choices.get(0));
        let sample = choice.unwrap_or_else(|| match prop.str("type").as_deref() {
            Some("integer") => Node::Int(1),
            Some("number") => Node::Float(SAMPLE_NUMBER),
            Some("boolean") => Node::Bool(true),
            Some("array") => List::default().into(),
            _ => SAMPLE_TEXT.into(),
        });
        body.set(name, sample);
    }
    body
}

/// Whether something is an action of one of these names.
fn acts(operation: &Map, names: &[&str]) -> bool {
    operation
        .str("action")
        .is_some_and(|action| names.contains(&&*action))
}

fn describe(path: &str, method: &str, operation: &Map, tag: &str, ruleset: &Map) -> Result<Map> {
    let params = maps(operation.list("parameters"));
    let of_kind = |kind: &str| {
        params
            .iter()
            .filter(|param| param.str("in").as_deref() == Some(kind))
            .count()
    };
    let key = params
        .iter()
        .rfind(|param| param.str("in").as_deref() == Some("path"));
    let name = super::text(operation, "operationId")?;
    let (shape, attr) = shape(path);
    let body = body_type(operation);
    let success = success(operation);
    let action = success
        .as_ref()
        .and_then(|_| action(shape, method, body.is_some()));
    Ok(map! {
        "response" => format!("{}Response", pascal(&name)),
        "name" => name,
        "method" => method,
        "path" => path,
        "test_path" => test_path(path),
        "resource" => tag,
        "shape" => shape,
        "attr" => attr,
        "key" => key.and_then(|key| key.get("name")),
        "claims" => operation.truthy("security"),
        "path_params" => key.is_some(),
        "query_params" => of_kind("query") > 0,
        "success" => success,
        "rules" => ruleset.has(tag) && MUTATING.contains(&method),
        "action" => action,
        "implemented" => action.is_some(),
        // Whether the handler reads the key and the body, so that neither is bound to a name
        // nothing uses
        "uses_key" => key.is_some() && action.is_some_and(|action| !KEYLESS.contains(&action)),
        "uses_body" => body.is_some() && action.is_some_and(|action| WRITES.contains(&action)),
        "body" => body,
    })
}

/// Describe every operation the generated server expects an implementation of, by the trait
/// that declares it.
fn traits(spec: &Map, ruleset: &Map) -> Result<Map> {
    let mut by_tag: BTreeMap<String, Vec<(String, Map)>> = BTreeMap::new();
    for (path, methods) in spec.map("paths").unwrap_or_default().entries() {
        for (method, operation) in methods.to_map().entries() {
            let Some(operation) = operation
                .as_map()
                .filter(|operation| operation.has("operationId"))
            else {
                continue;
            };
            let tag = operation.list("tags").and_then(|tags| tags.get(0));
            let tag = tag.as_ref().map_or_else(|| DEFAULT.to_owned(), display);
            let described = describe(
                &path.to_string(),
                &method.to_string(),
                operation,
                &tag,
                ruleset,
            )?;
            by_tag
                .entry(tag)
                .or_default()
                .push((super::text(operation, "operationId")?, described));
        }
    }

    let traits = Map::default();
    for (tag, mut operations) in by_tag {
        operations.sort_by(|a, b| a.0.cmp(&b.0));
        let operations: Vec<Map> = operations
            .into_iter()
            .map(|(_, operation)| operation)
            .collect();
        let create = operations
            .iter()
            .find(|operation| acts(operation, &["create"]));
        let create_body = create.and_then(|create| create.str("body"));
        // A create returns the body it was given with the key the backend made put into it.
        // That goes through the typed model, which drops what it does not declare, so a key
        // that is not a property cannot come back.
        let key = operations
            .iter()
            .filter(|operation| operation.str("shape").as_deref() != Some("embedded"))
            .find_map(|operation| operation.text("key"))
            .filter(|key| model(spec, create_body.as_deref()).0.has(key));
        let described = map! {
            "module" => tag.as_str(),
            "trait" => pascal(&tag),
            "sample_body" => Json::default().write(&sample_body(spec, create_body.as_deref()).into()),
            "key_field" => key,
            // Only a trait with a secured operation declares the Claims type
            "claims" => operations.iter().any(|operation| operation.truthy("claims")),
            "operations" => operations,
        };
        traits.set(Key::from(tag), described);
    }
    Ok(traits)
}

/// Escape text for the inside of a Rust format string, braces included.
fn format_string(text: &str) -> String {
    let quoted = Json::default().string(text);
    quoted[1..quoted.len() - 1]
        .replace('{', "{{")
        .replace('}', "}}")
}

/// A semver crate version for an API version, which is often less than that, as in `1.0`.
fn crate_version(version: &str) -> String {
    let mut parts: Vec<&str> = version
        .split('.')
        .map(|part| part.trim_start_matches(['v', 'V']))
        .filter(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
        .collect();
    if parts.is_empty() {
        return DEFAULT_VERSION.to_owned();
    }
    parts.resize(VERSION_PARTS, "0");
    parts.join(".")
}

/// Add what the templates need to know to import exactly what they use: an unused import is
/// a warning, and a missing one an error.
fn set_needs(context: &Map, traits: &Map) {
    let traits: Vec<(Map, Vec<Map>)> = traits
        .entries()
        .iter()
        .map(|(_, described)| described.to_map())
        .map(|described| (described.clone(), maps(described.list("operations"))))
        .collect();
    let any = |test: &dyn Fn(&Map) -> bool| {
        traits
            .iter()
            .any(|(_, operations)| operations.iter().any(test))
    };
    let creates = |described: &Map, operations: &[Map]| {
        described.truthy("key_field")
            && operations
                .iter()
                .any(|operation| acts(operation, &["create"]))
    };
    let returns_key = traits
        .iter()
        .any(|(described, operations)| creates(described, operations));
    let round_trip = traits.iter().any(|(described, operations)| {
        creates(described, operations)
            && operations
                .iter()
                .any(|operation| acts(operation, &["fetch"]))
    });
    let secured = any(&|operation| operation.truthy("claims") && operation.truthy("action"));

    context.set("secured", any(&|operation| operation.truthy("claims")));
    context.set(
        "needs_value",
        returns_key || any(&|operation| acts(operation, &["list"])),
    );
    context.set(
        "needs_models",
        any(&|operation| {
            ["body", "path_params", "query_params"]
                .iter()
                .any(|key| operation.truthy(key))
        }),
    );
    context.set("needs_to_json", any(&|operation| acts(operation, &WRITES)));
    context.set("needs_json", round_trip || secured);
    let open_fetch = any(&|operation| acts(operation, &["fetch"]) && !operation.truthy("claims"));
    context.set("has_tests", round_trip || secured || open_fetch);
    let returns = |operation: &Map| {
        operation
            .map("success")
            .is_some_and(|success| success.truthy("payload"))
    };
    let reads = any(&|operation| {
        acts(operation, &READS) || (acts(operation, &MAY_READ) && returns(operation))
    });
    context.set("needs_from_json", reads);
}

/// Generate the crate: its files, by path.
///
/// `ruleset` has the rules the handlers enforce. Leave it empty for handlers that do not.
///
/// # Errors
/// When the document cannot be generated, or a template fails.
pub fn generate(
    resources: &[Map],
    project: Project<'_>,
    pkg: &str,
    api_pkg: &str,
    ruleset: &Map,
) -> Result<Files> {
    let documented = Project {
        summary: Some(project.description),
        ..project
    };
    let spec = yaml_read::parse(&openapi::generate(
        resources,
        documented,
        None,
        None,
        &Map::default(),
    )?)?
    .to_map();
    let traits = traits(&spec, ruleset)?;
    log::debug(|| format!("implementing {} trait(s) for {pkg}", traits.len()));

    let context = map! {
        // These end up in a TOML string, a format string and a doc comment, so each has a
        // form that cannot break out of where it is
        "title" => one_line(project.title),
        "title_toml" => Json::default().string(project.title),
        "title_fmt" => format_string(project.title),
        "description" => one_line(project.description),
        "description_toml" => Json::default().string(project.description),
        "version" => project.version,
        "crate_version" => crate_version(project.version),
        "pkg" => pkg,
        "api_pkg" => api_pkg,
        "traits" => traits.clone(),
        "validations" => !ruleset.is_empty(),
    };
    set_needs(&context, &traits);

    let mut names: Vec<&str> = GENERATED.into_iter().chain(SCAFFOLD).collect();
    names.retain(|name| match *name {
        "src/auth.rs" => context.truthy("secured"),
        "tests/api.rs" => context.truthy("has_tests"),
        _ => true,
    });
    if !ruleset.is_empty() {
        names.push("src/resolver.rs");
    }
    let mut files = Files::new();
    for name in names {
        files.push((
            name.to_owned(),
            render(&format!("server/rust/{name}.jinja2"), &context)?,
        ));
    }
    if !ruleset.is_empty() {
        let validation = validations::generate(ruleset, Language::Rust, true)?;
        files.extend(
            validation
                .into_iter()
                .map(|(name, content)| (format!("src/validation/{name}"), content)),
        );
    }
    Ok(finish(files))
}

#[cfg(test)]
#[path = "server_rust_tests.rs"]
mod server_rust_tests;
