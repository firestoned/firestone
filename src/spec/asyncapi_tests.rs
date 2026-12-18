// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::testing::{BOOKS, PROJECT, at, map_at, properties, yaml};

fn channels(resource: Map) -> Map {
    map_at(&yaml(&generate(&[resource], PROJECT).unwrap()), "channels")
}

#[test]
fn a_resource_is_named_by_its_kind() {
    for with_params in [true, false] {
        let books = yaml(BOOKS);
        if !with_params {
            books.remove("default_query_params");
        }
        let message = map_at(&channels(books), "~1v1~1books/subscribe/message");
        assert_eq!(message.get("name"), Some("books".into()));
        assert_eq!(
            at(&message, "payload/items/$ref"),
            Some("#/components/schemas/books".into())
        );
    }
}

#[test]
fn only_what_is_asked_for_has_channels() {
    for (wanted, expected) in [
        ("{}", vec![]),
        ("{resources: true}", vec!["/v1/books"]),
        ("{instances: true}", vec!["/v1/books/{book_id}"]),
        (
            "{instance_attrs: true}",
            vec!["/v1/books/{book_id}/guest_authors"],
        ),
    ] {
        let books = yaml(BOOKS);
        map_at(&properties(&books), "name").set("expose", false);
        map_at(&books, "asyncapi").set("channels", yaml(wanted));
        assert_eq!(channels(books).keys(), expected, "{wanted}");
    }
}

#[test]
fn an_embedded_resource_can_leave_out_receiving() {
    for (methods, count) in [(vec!["get"], 2), (vec!["post"], 0)] {
        let libraries = yaml(BOOKS);
        map_at(&libraries, "schema/key").set("name", "library_id");
        map_at(&libraries, "asyncapi/channels").set("instance_attrs", true);
        let embedded = map_at(&yaml(BOOKS), "schema");
        embedded.set("methods", methods);
        properties(&libraries).set("novels", map! {"schema" => embedded});
        let urls = channels(libraries).keys();
        let found = urls
            .iter()
            .filter(|url| url.contains("/novels") && url.matches('/').count() < 6);
        assert_eq!(found.count(), count);
    }
}
