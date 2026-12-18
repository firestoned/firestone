// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Generate an `OpenAPI` specification.

use super::{
    JSON, Project, Resource, add_key, attr_routes, child, key_name, maps, rules, text, wants,
};
use crate::error::{Error, Result};
use crate::map;
use crate::names::{capitalize, operation_id};
use crate::node::{Key, List, Map, Node};
use crate::templates;

/// The methods of a collection.
pub const RESOURCE_METHODS: [&str; 5] = ["delete", "get", "head", "patch", "post"];
/// The methods of an instance of a resource.
pub const INSTANCE_METHODS: [&str; 5] = ["delete", "get", "head", "patch", "put"];
/// The methods of an attribute of an instance.
const ATTR_METHODS: [&str; 4] = ["delete", "get", "head", "put"];

const OK: i128 = 200;
const CREATED: i128 = 201;

/// What firestone keeps in a schema for itself, and takes out of a request body.
const OWN_KEYS: [&str; 4] = ["descriptions", "key", "methods", "query_params"];

fn component_ref(name: &str) -> Map {
    map! {"$ref" => format!("#/components/schemas/{name}")}
}

/// What a method's body is called: creating and updating have a model of their own.
fn component_name(name: &str, method: &str) -> String {
    match method {
        "post" => format!("Create{}", capitalize(name)),
        "put" => format!("Update{}", capitalize(name)),
        _ => name.to_owned(),
    }
}

/// What an operation takes and returns.
#[derive(Clone, Copy, Debug)]
enum Body<'a> {
    /// A component, by name.
    Component(&'a str),
    /// A list of them.
    ListOf(&'a str),
    /// A schema written out in place.
    Inline(&'a Map),
}

/// The responses of an operation, and the schema in the one for success.
fn responses(method: &str, body: Body<'_>) -> Result<(Map, Option<Map>)> {
    let found = Map::default();
    if method == "head" {
        // A real status rather than 'default': a HEAD answers 200 with no body, and a
        // generator reading 'default' has no code to put on the response. rust-axum emits
        // status 0 for it, which is not a status a response can carry.
        found.set(
            Key::Int(OK),
            map! {"description" => "Default HEAD response"},
        );
        return Ok((found, None));
    }
    let schema = match body {
        Body::Component(name) => component_ref(name),
        Body::ListOf(name) => map! {"type" => "array", "items" => component_ref(name)},
        Body::Inline(schema) => {
            let wraps = schema.has("items") && text(schema, "type")? != "array";
            if wraps {
                child(schema, "items", "schema")?
            } else {
                schema.clone()
            }
        }
    };
    let (status, name) = if method == "post" {
        (CREATED, "CREATED")
    } else {
        (OK, "OK")
    };
    let response = map! {
        "description" => format!("Response for {name}"),
        "content" => map! {JSON => map! {"schema" => schema.clone()}},
    };
    found.set(Key::Int(status), response);
    Ok((found, Some(schema)))
}

/// Describe one operation, without its parameters.
fn operation(path: &str, method: &str, description: Option<Node>, body: Body<'_>) -> Result<Map> {
    let (responses, response_schema) = responses(method, body)?;
    let operation = map! {
        "description" => description
            .filter(Node::truthy)
            .unwrap_or_else(|| format!("{method} operation for {path}").into()),
        "operationId" => operation_id(path, method),
        "responses" => responses,
    };

    let request = match (method, body) {
        // What is created is what comes back, so it is the same schema
        ("post", _) => response_schema,
        ("put", Body::Component(name) | Body::ListOf(name)) => Some(component_ref(name)),
        ("put", Body::Inline(schema)) => {
            Some(Node::from(schema.clone()).deep_copy().to_map()).filter(|copy| !copy.is_empty())
        }
        _ => None,
    };
    let Some(request) = request else {
        return Ok(operation);
    };
    for key in OWN_KEYS {
        request.remove(key);
    }
    let body = map! {
        "description" => format!("The request body for {path}"),
        "required" => true,
        "content" => map! {JSON => map! {"schema" => request}},
    };
    operation.set("requestBody", body);
    Ok(operation)
}

/// Get the query parameters of a method, and the parameters in its path.
///
/// # Errors
/// When a parameter or a key has no name.
pub fn query_and_path_params(
    url: &str,
    method: &str,
    schema: &Map,
    keys: &[Map],
) -> Result<Vec<Map>> {
    let mut params = Vec::new();
    for param in maps(schema.list("query_params")) {
        let param = Node::from(param).deep_copy().to_map();
        let methods = param.list("methods").unwrap_or_default();
        if !methods.is_empty() && !methods.has(method) {
            continue;
        }
        let described = map! {
            "name" => text(&param, "name")?,
            "in" => "query",
            "required" => param.get("required").unwrap_or(Node::Bool(false)),
            "schema" => param.get("schema").unwrap_or_else(|| map! {"type" => "string"}.into()),
            "description" => param.get("description"),
        };
        if let Some(default) = param.get("default").filter(|default| !default.is_null()) {
            described.set("default", default);
        }
        params.push(described);
    }
    for key in keys {
        let name = text(key, "name")?;
        if url.contains(&format!("{{{name}}}")) {
            params.push(map! {
                "name" => name,
                "in" => "path",
                "required" => true,
                "schema" => map! {"type" => "string"},
            });
        }
    }
    Ok(params)
}

fn without_duplicates(params: Vec<Map>) -> Vec<Map> {
    let mut seen: Vec<Option<Node>> = Vec::new();
    params
        .into_iter()
        .filter(|param| {
            let name = param.get("name");
            let is_new = !seen.contains(&name);
            seen.push(name);
            is_new
        })
        .collect()
}

/// Everything the paths of one resource are generated with.
struct Generator<'a> {
    paths: Map,
    components: &'a Map,
    /// The name the operations are grouped by.
    tag: &'a str,
    security: Map,
    default_query_params: Vec<Map>,
    /// The keys met so far, from the outside in.
    keys: Vec<Map>,
}

impl Generator<'_> {
    /// Require authentication, if the resource asks for it at one of these levels.
    fn secure(&self, operation: &Map, method: &str, levels: &[&str]) -> Result<()> {
        let secured = levels.iter().any(|level| {
            self.security
                .list(level)
                .is_some_and(|methods| methods.has(method))
        });
        if !secured {
            return Ok(());
        }
        let scheme = child(&self.security, "scheme", "security")?
            .keys()
            .into_iter()
            .next();
        let scheme = scheme.ok_or_else(|| Error::new("security: 'scheme' is empty"))?;
        operation.set("security", vec![map! {scheme => List::default()}]);
        Ok(())
    }

    fn tags(&self) -> Vec<&str> {
        vec![self.tag]
    }

    /// The operations of a collection.
    fn collection(
        &self,
        name: &str,
        schema: &Map,
        url: &str,
        methods: Option<&List>,
        descs: &Map,
    ) -> Result<()> {
        // An empty list is none at all, as opposed to no list, which is all of them
        if methods.is_some_and(List::is_empty) {
            self.paths.remove(url);
            return Ok(());
        }
        let operations = Map::default();
        self.paths.set(url, operations.clone());
        for method in RESOURCE_METHODS
            .into_iter()
            .filter(|method| wants(methods, method))
        {
            let component = component_name(name, method);
            let body = if method == "get" {
                Body::ListOf(&component)
            } else {
                Body::Component(&component)
            };
            let operation = operation(url, method, descs.get(method), body)?;
            operation.set("tags", self.tags());
            self.secure(&operation, method, &["resource"])?;
            let mut params = query_and_path_params(url, method, schema, &self.keys)?;
            if !self.default_query_params.is_empty() {
                params.extend(self.default_query_params.iter().cloned());
                params = without_duplicates(params);
            }
            operation.set("parameters", params);
            operations.set(method, operation);
        }
        Ok(())
    }

    /// The operations of an instance.
    fn instance(
        &self,
        name: &str,
        schema: &Map,
        url: &str,
        methods: &List,
        descs: &Map,
    ) -> Result<()> {
        let operations = Map::default();
        self.paths.set(url, operations.clone());
        for method in INSTANCE_METHODS
            .into_iter()
            .filter(|method| methods.has(method))
        {
            let component = component_name(name, method);
            let operation = operation(url, method, descs.get(method), Body::Component(&component))?;
            self.secure(&operation, method, &["instance"])?;
            operation.set(
                "parameters",
                query_and_path_params(url, method, schema, &self.keys)?,
            );
            operation.set("tags", self.tags());
            operations.set(method, operation);
        }
        Ok(())
    }

    /// The operations of every attribute of an instance, and of the resources in them.
    fn attributes(&mut self, name: &str, schema: &Map, url: &str, methods: &Map) -> Result<()> {
        let wanted = methods.list("instance_attrs").unwrap_or_default();
        let properties = child(&child(schema, "items", name)?, "properties", name)?;
        for attr in properties.keys() {
            let path = format!("{url}/{attr}");
            // Looked up again each time, as a resource inside another one may have been
            // replaced by a reference to its component
            let prop = child(&properties, &attr, name)?;
            if prop.has("expose") && !prop.truthy("expose") {
                continue;
            }
            let operations = Map::default();
            self.paths.set(path.as_str(), operations.clone());
            for method in ATTR_METHODS.into_iter().filter(|method| wanted.has(method)) {
                let operation = operation(&path, method, None, Body::Inline(&prop))?;
                self.secure(&operation, method, &["instance_attrs"])?;
                operation.set(
                    "parameters",
                    query_and_path_params(url, method, schema, &self.keys)?,
                );
                operation.set("tags", self.tags());
                operations.set(method, operation);
                if prop.has("schema") {
                    self.embedded(name, &attr, &child(&prop, "schema", &attr)?, &path, methods)?;
                }
            }
        }
        Ok(())
    }

    /// The component and the paths of a resource inside another one.
    fn embedded(
        &mut self,
        parent: &str,
        attr: &str,
        schema: &Map,
        path: &str,
        methods: &Map,
    ) -> Result<()> {
        let items = child(schema, "items", attr)?;
        schema.remove("descriptions");
        items.remove("descriptions");
        add_components(self.components, attr, methods, schema, &self.security)?;
        let schemas = self.components.map("schemas").unwrap_or_default();
        schemas.set(attr, items);
        let parent = schemas
            .map(parent)
            .and_then(|parent| parent.map("properties"));
        if let Some(parent) = parent.filter(|properties| properties.has(attr)) {
            parent.set(attr, component_ref(attr));
        }
        self.resource(attr, schema, schema, path, false)
    }

    /// The operations for the individual values of an attribute.
    ///
    /// These come from `extends_attribute` blocks, and only ever add to the document.
    fn values(&self, name: &str, schema: &Map, url: &str) -> Result<()> {
        let schemas = self.components.map("schemas").unwrap_or_default();
        for route in attr_routes::routes(name, schema, url)? {
            let item = match &route.component {
                Some(component) => {
                    schemas.set(component.as_str(), route.item.clone());
                    component_ref(component)
                }
                None => route.item.clone(),
            };
            let mut keys = self.keys.clone();
            keys.push(route.key.clone());
            let operations = Map::default();
            self.paths.set(route.path.as_str(), operations.clone());
            for method in &route.methods {
                let operation = operation(
                    &route.path,
                    method,
                    route.descriptions.get(method),
                    Body::Inline(&item),
                )?;
                if !route.has_body {
                    operation.remove("requestBody");
                }
                // A value belongs to both levels: it is addressed like an instance, and
                // changes the attribute. Securing either one has to cover it, or it would
                // be a way around.
                self.secure(&operation, method, &["instance", "instance_attrs"])?;
                operation.set(
                    "parameters",
                    query_and_path_params(&route.path, method, &route.block, &keys)?,
                );
                operation.set("tags", self.tags());
                operations.set(*method, operation);
            }
        }
        Ok(())
    }

    /// Every path of a resource. `data` is what has its methods and descriptions: the
    /// resource file, or the schema itself for a resource inside another one.
    fn resource(
        &mut self,
        name: &str,
        data: &Map,
        schema: &Map,
        url: &str,
        top_level: bool,
    ) -> Result<()> {
        let is_list = text(schema, "type")? == "array";
        if !schema.has("key")
            && is_list
            && text(&child(schema, "items", name)?, "type")? == "object"
        {
            return Err(Error::new(format!(
                "{name}: a 'key' is missing in the schema"
            )));
        }
        add_key(schema, &mut self.keys);
        let methods = data.map("methods").unwrap_or_default();
        let descs = |level: &str| {
            data.map("descriptions")
                .and_then(|descs| descs.map(level))
                .unwrap_or_default()
        };
        self.collection(
            name,
            schema,
            url,
            methods.list("resource").as_ref(),
            &descs("resource"),
        )?;

        let url = format!("{url}/{{{}}}", key_name(schema, name)?);
        if let Some(wanted) = methods.list("instance").filter(|wanted| !wanted.is_empty()) {
            self.instance(name, schema, &url, &wanted, &descs("instance"))?;
        }
        if methods.truthy("instance_attrs") {
            self.attributes(name, schema, &url, &methods)?;
        }
        // An embedded resource only gets these if its instances are exposed in the first
        // place
        if top_level || methods.truthy("instance") || methods.truthy("instance_attrs") {
            self.values(name, schema, &url)?;
        }
        Ok(())
    }
}

/// Add the components of a resource: itself, and what it takes to create or update one.
fn add_components(
    components: &Map,
    name: &str,
    methods: &Map,
    schema: &Map,
    security: &Map,
) -> Result<()> {
    let schemas = components.map("schemas").unwrap_or_default();
    let items = child(schema, "items", name)?;
    let component = Node::from(items.clone()).deep_copy().to_map();
    component.remove("descriptions");
    let required = items.get("required").filter(Node::truthy);
    if required.is_some() {
        component.remove("required");
    }
    schemas.set(name, component);
    if let Some(scheme) = security.get("scheme") {
        components.set("securitySchemes", scheme);
    }

    // Every collection method is there when methods.resource is absent, so the components
    // have to be worked out the same way, or the document ends up referring to a schema it
    // never defines.
    let collection = methods.list("resource");
    let instance = methods.list("instance").unwrap_or_default();
    let has = |method: &str| {
        let on_collection = collection.as_ref().map_or_else(
            || RESOURCE_METHODS.contains(&method),
            |methods| methods.has(method),
        );
        on_collection || instance.has(method)
    };
    if has("post") {
        let extra = map! {"type" => "object"};
        if let Some(required) = required {
            extra.set("required", required);
        }
        schemas.set(
            component_name(name, "post"),
            map! {"allOf" => vec![component_ref(name), extra]},
        );
    }
    if has("put") {
        let extra = map! {"type" => "object"};
        schemas.set(
            component_name(name, "put"),
            map! {"allOf" => vec![component_ref(name), extra]},
        );
    }
    Ok(())
}

/// Add the validation error responses to every operation the rules cover.
///
/// Updating one attribute of a resource can just as easily break a rule about the whole
/// resource, so the attributes advertise the same failures. Only the methods at least one
/// rule runs on are touched.
fn add_validation_responses(paths: &Map, resource: &Resource, ruleset: &List) -> Result<()> {
    let instance = resource.instance_url()?;
    let properties = child(
        &child(&resource.schema, "items", &resource.kind)?,
        "properties",
        &resource.kind,
    )?;
    let exposed = properties.entries().into_iter().filter(|(_, prop)| {
        prop.as_map()
            .is_none_or(|prop| !prop.has("expose") || prop.truthy("expose"))
    });
    let mut covered = vec![resource.baseurl.clone(), instance.clone()];
    covered.extend(exposed.map(|(attr, _)| format!("{instance}/{attr}")));
    // Changing one value of an attribute can break a rule like changing them all
    covered.extend(
        attr_routes::relative_paths(&resource.schema)
            .iter()
            .map(|path| format!("{instance}/{path}")),
    );

    for path in covered {
        let Some(operations) = paths.map(&path) else {
            continue;
        };
        for method in rules::methods_with_rules(ruleset) {
            let Some(responses) = operations
                .map(&method)
                .and_then(|operation| operation.map("responses"))
            else {
                continue;
            };
            responses.update(&rules::problem_responses(ruleset, &method));
        }
    }
    Ok(())
}

/// Generate an `OpenAPI` document.
///
/// `ruleset` is what [`rules::extract`] found. Leave it empty for a document without
/// validations.
///
/// # Errors
/// When a resource lacks something a path needs.
pub fn generate(
    resources: &[Map],
    project: Project<'_>,
    prefix: Option<&str>,
    openapi_version: Option<&str>,
    ruleset: &Map,
) -> Result<String> {
    // 'references' and 'validations' are firestone's, not JSON Schema, so they never make
    // it into the components or the paths
    let resources = attr_routes::lift(&rules::strip(resources), true)?;
    let schemas = Map::default();
    let components = map! {"schemas" => schemas.clone()};
    if !ruleset.is_empty() {
        schemas.set(rules::PROBLEM_COMPONENT, rules::problem_component());
    }

    let paths = Map::default();
    for data in &resources {
        let resource = Resource::new(data)?;
        let security = resource.section("security");
        add_components(
            &components,
            &resource.singular,
            &resource.section("methods"),
            &resource.schema,
            &security,
        )?;
        let mut generated = Generator {
            paths: Map::default(),
            components: &components,
            tag: &resource.plural,
            security,
            default_query_params: maps(data.list("default_query_params")),
            keys: Vec::new(),
        };
        generated.resource(
            &resource.singular,
            data,
            &resource.schema,
            &resource.baseurl,
            true,
        )?;
        if let Some(ruleset) = ruleset.list(&resource.kind) {
            add_validation_responses(&generated.paths, &resource, &ruleset)?;
        }
        paths.update(&generated.paths);
    }

    let servers: Vec<Map> = prefix
        .filter(|prefix| !prefix.is_empty())
        .map(|prefix| map! {"url" => prefix})
        .into_iter()
        .collect();
    let context = project.context();
    context.set("components", components);
    context.set("paths", paths);
    context.set("servers", servers);
    context.set("openapi_version", openapi_version);
    context.set("validations", rules::published(ruleset));
    templates::render("openapi.jinja2", &context)
}

#[cfg(test)]
#[path = "openapi_tests.rs"]
mod openapi_tests;
