// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;

#[test]
fn a_clone_is_the_same_value_and_a_copy_is_not() {
    let map = map! {"list" => vec![1_i128.into(), Node::Null]};
    let (clone, shallow) = (map.clone(), map.shallow_copy());
    let deep = Node::from(map.clone()).deep_copy().to_map();
    map.set("new", true);
    map.list("list").unwrap().push("more");

    assert!(clone.has("new"));
    assert!(!shallow.has("new"));
    assert_eq!(shallow.list("list").unwrap().len(), 3);
    assert_eq!(deep.list("list").unwrap().len(), 2);
}

#[test]
fn a_deep_copy_keeps_what_is_shared_and_a_plain_one_does_not() {
    let shared = map! {"a" => 1_i128};
    let items = List::default();
    items.extend([shared.clone().into(), shared.into()]);
    let both: Node = vec![Node::from(items.clone()), items.into()].into();
    let is_shared = |copy: &Node, at: fn(&Node) -> Option<usize>| {
        let items = copy.as_list().unwrap().items();
        at(&items[0]) == at(&items[1])
    };
    let lists = |node: &Node| node.as_list().map(List::identity);

    assert!(is_shared(&both.deep_copy(), lists));
    assert!(!is_shared(&both.plain_copy(), lists));
    let inner = both.deep_copy().as_list().unwrap().get(0).unwrap();
    assert!(is_shared(&inner, |node| node.as_map().map(Map::identity)));
    assert_eq!(both, both.plain_copy());
}

#[test]
fn removing_a_key_keeps_the_order() {
    let map = map! {"a" => 1_i128, "b" => 2_i128, "c" => 3_i128};
    assert_eq!(map.remove("a"), Some(Node::Int(1)));
    assert_eq!(map.remove("a"), None);
    map.set("b", 4_i128);
    map.set(Key::Int(5), "five");
    assert_eq!(map.keys(), ["b", "c", "5"]);
    assert_eq!(map.get("c"), Some(Node::Int(3)));
    assert_eq!(map.get_key(&Key::Int(5)), Some("five".into()));
    assert!(!map.has("5"));
}

#[test]
fn values_of_the_wrong_type_are_not_there() {
    let map = map! {"text" => "", "number" => 1_i128};
    assert_eq!(map.str("number"), None);
    assert_eq!(map.str("text").as_deref(), Some(""));
    assert_eq!(map.text("text"), None);
    assert!(map.map("text").is_none() && map.list("text").is_none());
    assert!(Node::from("x").as_map().is_none() && Node::from("x").as_list().is_none());
    assert!(Node::Null.as_str().is_none() && Node::Null.to_map().is_empty());
}

#[test]
fn what_counts_as_true() {
    let empty = [
        Node::Null,
        false.into(),
        Node::Int(0),
        Node::Float(0.0),
        "".into(),
        List::default().into(),
        Map::default().into(),
    ];
    assert!(empty.iter().all(|node| !node.truthy()));
    let full: [Node; 4] = [
        Node::Int(1),
        Node::Float(0.5),
        vec![Node::Null].into(),
        map! {"a" => Node::Null}.into(),
    ];
    assert!(full.iter().all(Node::truthy));
}

#[test]
fn equality_does_not_mind_the_order_of_keys() {
    assert_eq!(
        map! {"a" => 1_i128, "b" => 2.5.to_string()},
        map! {"b" => "2.5", "a" => 1_i128}
    );
    assert_ne!(map! {"a" => 1_i128}, map! {"b" => 1_i128});
    assert_ne!(Node::Int(1), Node::Float(1.0));
    assert_eq!(Node::Float(1.0), Node::Float(1.0));
    assert_ne!(List::default(), [Node::Null].into_iter().collect());
}

#[test]
fn setting_past_the_end_of_a_list_does_nothing() {
    let list: List = [Node::Null].into_iter().collect();
    list.set(0, true.into());
    list.set(1, true.into());
    assert_eq!(list.items(), [Node::Bool(true)]);
}
