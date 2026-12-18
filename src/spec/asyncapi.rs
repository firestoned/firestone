// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Generate an `AsyncAPI` specification.

use super::{JSON, Project, Resource, attr_routes, child, maps, text};
use crate::error::Result;
use crate::map;
use crate::names::operation_id;
use crate::node::{List, Map, Node};
use crate::templates;

/// Where a channel gets its messages from.
struct Subject<'a> {
    /// The component.
    component: &'a str,
    /// The attribute of it, if the channel is for just one.
    attr: Option<&'a str>,
    /// The messages received are lists.
    is_list: bool,
}

/// Everything the channels of one resource are generated with.
struct Channels<'a> {
    /// The resource, without its schema.
    meta: Map,
    /// The `asyncapi.channels` block, which says what gets a channel.
    wanted: Map,
    schemas: &'a Map,
    /// The keys met so far, from the outside in.
    keys: Vec<Map>,
}

/// Whether a schema leaves out receiving.
fn skips_get(schema: &Map) -> bool {
    match schema.get("methods") {
        Some(Node::List(methods)) => !methods.is_empty() && !methods.has("get"),
        Some(Node::Map(methods)) => !methods.is_empty() && !methods.has("get"),
        _ => false,
    }
}

fn message(subject: &Subject<'_>, is_list: bool) -> Map {
    let component = format!("#/components/schemas/{}", subject.component);
    let reference = subject.attr.map_or_else(
        || component.clone(),
        |attr| format!("{component}/properties/{attr}"),
    );
    let mut payload = map! {"$ref" => reference};
    if is_list {
        payload = map! {"type" => "array", "items" => payload};
    }
    map! {"name" => subject.component, "contentType" => JSON, "payload" => payload}
}

fn operation(
    url: &str,
    name: &str,
    description: Node,
    message: Map,
    binding: Map,
    tag: &str,
) -> Map {
    map! {
        "operationId" => operation_id(url, name),
        "description" => description,
        "message" => message,
        "bindings" => map! {"ws" => binding},
        "tags" => vec![map! {"name" => tag}],
    }
}

impl Channels<'_> {
    fn binding(&self, schema: &Map, method: &str) -> Result<Map> {
        let query = Map::default();
        if let Some(params) = schema.list("query_params") {
            params.extend(
                self.meta
                    .list("default_query_params")
                    .unwrap_or_default()
                    .items(),
            );
            let required = List::default();
            let properties = Map::default();
            query.set("type", "object");
            query.set("required", required.clone());
            query.set("properties", properties.clone());
            for param in maps(Some(params)) {
                // Only the first of the two bindings is limited to the methods listed
                let methods = param.list("methods").unwrap_or_default();
                if !methods.is_empty() {
                    param.remove("methods");
                    if !methods.has(method) {
                        continue;
                    }
                }
                let name = text(&param, "name")?;
                if param.truthy("required") && !required.has(&name) {
                    required.push(name.as_str());
                }
                let property = map! {"description" => param.get("description")};
                property.update(
                    &param
                        .map("schema")
                        .unwrap_or_else(|| map! {"type" => "string"}),
                );
                properties.set(name, property);
            }
        }
        Ok(map! {"method" => method, "query" => query})
    }

    fn channel(&self, url: &str, schema: &Map, descs: &Map, subject: &Subject<'_>) -> Result<Map> {
        let parameters = Map::default();
        for key in &self.keys {
            let name = text(key, "name")?;
            if !url.contains(&format!("{{{name}}}")) {
                continue;
            }
            let described = map! {
                "description" => key.get("description").unwrap_or_else(|| format!("The {name} in {url}").into()),
                "schema" => key
                    .get("schema")
                    .filter(Node::truthy)
                    .unwrap_or_else(|| map! {"type" => "string"}.into()),
            };
            parameters.set(name, described);
        }
        let describe =
            |method: &str, default: String| descs.get(method).unwrap_or_else(|| default.into());
        let subscribe = operation(
            url,
            "subscribe",
            describe("get", format!("Subscribe from {url}")),
            message(subject, subject.is_list),
            self.binding(schema, "get")?,
            subject.component,
        );
        let publish = operation(
            url,
            "publish",
            describe("post", format!("Publish to {url}")),
            message(subject, false),
            self.binding(schema, "post")?,
            subject.component,
        );
        Ok(map! {
            "description" => format!("Channel for {url}"),
            "parameters" => parameters,
            "subscribe" => subscribe,
            "publish" => publish,
        })
    }

    /// Add the channels of a resource, or of one inside another.
    fn resource(&mut self, name: &str, schema: &Map, url: &str, channels: &Map) -> Result<()> {
        let key = child(schema, "key", name)?;
        let instance_url = format!("{url}/{{{}}}", text(&key, "name")?);
        self.keys.push(key);
        let descs = |of: &Map| of.map("descriptions").unwrap_or_default();

        if self.wanted.truthy("resources") && !skips_get(schema) {
            let subject = Subject {
                component: name,
                attr: None,
                is_list: true,
            };
            channels.set(url, self.channel(url, schema, &descs(schema), &subject)?);
        }
        let item_descs = descs(&child(schema, "items", name)?);
        if self.wanted.truthy("instances") && !skips_get(schema) {
            let subject = Subject {
                component: name,
                attr: None,
                is_list: false,
            };
            let channel = self.channel(&instance_url, schema, &item_descs, &subject)?;
            channels.set(instance_url.as_str(), channel);
        }
        if self.wanted.truthy("instance_attrs") && !skips_get(schema) {
            self.attributes(name, schema, &instance_url, &item_descs, channels)?;
        }
        Ok(())
    }

    fn attributes(
        &mut self,
        name: &str,
        schema: &Map,
        url: &str,
        descs: &Map,
        channels: &Map,
    ) -> Result<()> {
        let properties = child(&child(schema, "items", name)?, "properties", name)?;
        for (attr, prop) in properties.entries() {
            let (attr, prop) = (attr.to_string(), prop.to_map());
            if prop.has("expose") && !prop.truthy("expose") {
                continue;
            }
            let path = format!("{url}/{attr}");
            if let Some(embedded) = prop.map("schema") {
                self.schemas
                    .set(attr.as_str(), child(&embedded, "items", &attr)?);
                self.resource(&attr, &embedded, &path, channels)?;
                continue;
            }
            let subject = Subject {
                component: name,
                attr: Some(&attr),
                is_list: false,
            };
            channels.set(path.as_str(), self.channel(&path, &prop, descs, &subject)?);
        }
        Ok(())
    }
}

/// Generate an `AsyncAPI` document.
///
/// # Errors
/// When a resource lacks something a channel needs.
pub fn generate(resources: &[Map], project: Project<'_>) -> Result<String> {
    let schemas = Map::default();
    let servers = Map::default();
    let all = Map::default();
    // There is no channel for a single value of an attribute, only for the attribute
    for data in attr_routes::lift(resources, false)? {
        let resource = Resource::new(&data)?;
        let component = Node::from(child(&resource.schema, "items", &resource.kind)?)
            .deep_copy()
            .to_map();
        component.remove("descriptions");
        schemas.set(resource.kind.as_str(), component);

        let meta = data.shallow_copy();
        meta.remove("schema");
        let asyncapi = meta.map("asyncapi").unwrap_or_default();
        let mut generated = Channels {
            meta: Node::from(meta).deep_copy().to_map(),
            wanted: asyncapi.map("channels").unwrap_or_default(),
            schemas: &schemas,
            keys: Vec::new(),
        };
        let channels = Map::default();
        generated.resource(
            &resource.kind,
            &resource.schema,
            &resource.baseurl,
            &channels,
        )?;
        servers.update(&asyncapi.map("servers").unwrap_or_default());
        all.update(&channels);
    }

    let context = project.context();
    context.set("servers", servers);
    context.set("components", map! {"schemas" => schemas});
    context.set("channels", all);
    templates::render("asyncapi.jinja2", &context)
}

#[cfg(test)]
#[path = "asyncapi_tests.rs"]
mod asyncapi_tests;
