// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::spec::maps;
use crate::testing::{BOOKS, yaml};

fn names(operations: &Map, level: &str) -> Vec<String> {
    key_names(&maps(operations.list(level)))
}

#[test]
fn an_empty_list_of_methods_is_none() {
    let books = yaml(BOOKS);
    books.set("methods", yaml("{resource: [], instance: []}"));
    let resource = Resource::new(&books).unwrap();
    for dialect in [Dialect::Python, Dialect::Rust, Dialect::Streamlit] {
        let operations = operations(&resource, &mut Vec::new(), dialect).unwrap();
        assert!(
            names(&operations, "resource").is_empty() && names(&operations, "instance").is_empty()
        );
    }
}

#[test]
fn what_operations_are_called() {
    let books = yaml(BOOKS);
    books.remove("methods");
    let operations = operations(
        &Resource::new(&books).unwrap(),
        &mut Vec::new(),
        Dialect::Rust,
    )
    .unwrap();
    assert_eq!(
        names(&operations, "resource"),
        ["delete", "list", "update", "create"]
    );
    assert_eq!(
        names(&operations, "instance"),
        ["delete", "get", "update", "update"]
    );
}

#[test]
fn of_two_options_of_a_name_the_one_that_is_no_argument_is_kept() {
    let attr = |name: &str, argument: bool| map! {"name" => name, "argument" => argument};
    let kept = without_duplicates(vec![
        attr("a", true),
        attr("a", false),
        attr("a", true),
        attr("b", true),
    ]);
    assert_eq!(kept, [attr("a", false), attr("b", true)]);
}
