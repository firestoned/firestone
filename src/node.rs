// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! The value tree everything in firestone is read into and rendered from.
//!
//! Lists and maps are shared: cloning a [`Node`] gives another handle on the same
//! value, not a copy of it. A schema used by several operations of a document is one
//! value with several handles, which the YAML writer shows as an anchor and its aliases.
//! [`Node::deep_copy`] makes an independent copy.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A map key. Documents have string keys, apart from the HTTP statuses of an operation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    /// An integer key.
    Int(i128),
    /// A string key.
    Str(Arc<str>),
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(value) => write!(f, "{value}"),
            Self::Str(value) => f.write_str(value),
        }
    }
}

impl From<&str> for Key {
    fn from(value: &str) -> Self {
        Self::Str(Arc::from(value))
    }
}

impl From<String> for Key {
    fn from(value: String) -> Self {
        Self::Str(Arc::from(value))
    }
}

/// A JSON-like value.
#[derive(Clone, Debug, Default)]
pub enum Node {
    /// No value.
    #[default]
    Null,
    /// A boolean.
    Bool(bool),
    /// An integer.
    Int(i128),
    /// A floating point number.
    Float(f64),
    /// A string.
    Str(Arc<str>),
    /// A shared list.
    List(List),
    /// A shared map, in insertion order.
    Map(Map),
}

/// A shared list of nodes.
#[derive(Clone, Debug, Default)]
pub struct List(Arc<Mutex<Vec<Node>>>);

/// A shared map of nodes, which keeps the order its keys were added in.
#[derive(Clone, Debug, Default)]
pub struct Map(Arc<Mutex<Entries>>);

#[derive(Debug, Default)]
struct Entries {
    order: Vec<(Key, Node)>,
    index: HashMap<Key, usize>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing panics while holding one of these, so a poisoned lock is still sound.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl List {
    /// Append a value.
    pub fn push(&self, value: impl Into<Node>) {
        lock(&self.0).push(value.into());
    }

    /// Append the values of another list.
    pub fn extend(&self, values: impl IntoIterator<Item = Node>) {
        let values: Vec<Node> = values.into_iter().collect();
        lock(&self.0).extend(values);
    }

    /// Handles on the values, as they are now.
    pub fn items(&self) -> Vec<Node> {
        lock(&self.0).clone()
    }

    /// The value at a position.
    pub fn get(&self, index: usize) -> Option<Node> {
        lock(&self.0).get(index).cloned()
    }

    /// Replace the value at a position, if there is one.
    pub fn set(&self, index: usize, value: Node) {
        if let Some(slot) = lock(&self.0).get_mut(index) {
            *slot = value;
        }
    }

    /// How many values there are.
    pub fn len(&self) -> usize {
        lock(&self.0).len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the list holds this string.
    pub fn has(&self, wanted: &str) -> bool {
        lock(&self.0)
            .iter()
            .any(|item| item.as_str() == Some(wanted))
    }

    /// What tells this list apart from another with the same content.
    pub fn identity(&self) -> usize {
        Arc::as_ptr(&self.0).cast::<()>() as usize
    }
}

impl FromIterator<Node> for List {
    fn from_iter<I: IntoIterator<Item = Node>>(values: I) -> Self {
        Self(Arc::new(Mutex::new(values.into_iter().collect())))
    }
}

impl Map {
    /// Set a key, keeping its position if it is already there.
    pub fn set(&self, key: impl Into<Key>, value: impl Into<Node>) {
        let (key, value) = (key.into(), value.into());
        let mut entries = lock(&self.0);
        if let Some(&at) = entries.index.get(&key) {
            entries.order[at].1 = value;
            return;
        }
        let at = entries.order.len();
        entries.index.insert(key.clone(), at);
        entries.order.push((key, value));
    }

    /// The value of a string key.
    pub fn get(&self, key: &str) -> Option<Node> {
        self.get_key(&Key::from(key))
    }

    /// The value of any key.
    pub fn get_key(&self, key: &Key) -> Option<Node> {
        let entries = lock(&self.0);
        entries
            .index
            .get(key)
            .map(|&at| entries.order[at].1.clone())
    }

    /// Whether the map has this key.
    pub fn has(&self, key: &str) -> bool {
        lock(&self.0).index.contains_key(&Key::from(key))
    }

    /// Take a key out, if it is there.
    pub fn remove(&self, key: &str) -> Option<Node> {
        let mut entries = lock(&self.0);
        let at = entries.index.remove(&Key::from(key))?;
        let (_, value) = entries.order.remove(at);
        for position in entries.index.values_mut() {
            if *position > at {
                *position -= 1;
            }
        }
        Some(value)
    }

    /// Set every key of another map.
    pub fn update(&self, other: &Map) {
        for (key, value) in other.entries() {
            self.set(key, value);
        }
    }

    /// The keys and handles on their values, as they are now.
    pub fn entries(&self) -> Vec<(Key, Node)> {
        lock(&self.0).order.clone()
    }

    /// The keys, as strings.
    pub fn keys(&self) -> Vec<String> {
        lock(&self.0)
            .order
            .iter()
            .map(|(key, _)| key.to_string())
            .collect()
    }

    /// How many keys there are.
    pub fn len(&self) -> usize {
        lock(&self.0).order.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Another map with handles on the same values.
    #[must_use]
    pub fn shallow_copy(&self) -> Self {
        self.entries().into_iter().collect()
    }

    /// The string at a key.
    pub fn str(&self, key: &str) -> Option<Arc<str>> {
        match self.get(key) {
            Some(Node::Str(value)) => Some(value),
            _ => None,
        }
    }

    /// The string at a key, if it is not empty.
    pub fn text(&self, key: &str) -> Option<Arc<str>> {
        self.str(key).filter(|value| !value.is_empty())
    }

    /// The map at a key.
    pub fn map(&self, key: &str) -> Option<Map> {
        match self.get(key) {
            Some(Node::Map(value)) => Some(value),
            _ => None,
        }
    }

    /// The list at a key.
    pub fn list(&self, key: &str) -> Option<List> {
        match self.get(key) {
            Some(Node::List(value)) => Some(value),
            _ => None,
        }
    }

    /// Whether the value at a key counts as true. A missing key does not.
    pub fn truthy(&self, key: &str) -> bool {
        self.get(key).is_some_and(|value| value.truthy())
    }

    /// What tells this map apart from another with the same content.
    pub fn identity(&self) -> usize {
        Arc::as_ptr(&self.0).cast::<()>() as usize
    }
}

impl<K: Into<Key>> FromIterator<(K, Node)> for Map {
    fn from_iter<I: IntoIterator<Item = (K, Node)>>(values: I) -> Self {
        let map = Self::default();
        for (key, value) in values {
            map.set(key, value);
        }
        map
    }
}

impl Node {
    /// The string, if this is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(value) => Some(value),
            _ => None,
        }
    }

    /// The map, if this is one.
    pub fn as_map(&self) -> Option<&Map> {
        match self {
            Self::Map(value) => Some(value),
            _ => None,
        }
    }

    /// The list, if this is one.
    pub fn as_list(&self) -> Option<&List> {
        match self {
            Self::List(value) => Some(value),
            _ => None,
        }
    }

    /// The map, or an empty one.
    pub fn to_map(&self) -> Map {
        self.as_map().cloned().unwrap_or_default()
    }

    /// Whether this is null.
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// Whether the value counts as true: not null, false, zero or empty.
    pub fn truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(value) => *value,
            Self::Int(value) => *value != 0,
            Self::Float(value) => *value != 0.0,
            Self::Str(value) => !value.is_empty(),
            Self::List(value) => !value.is_empty(),
            Self::Map(value) => !value.is_empty(),
        }
    }

    /// An independent copy. What was shared inside the value is shared inside the copy.
    #[must_use]
    pub fn deep_copy(&self) -> Self {
        self.copy_into(&mut HashMap::new())
    }

    fn copy_into(&self, copied: &mut HashMap<usize, Node>) -> Self {
        match self {
            Self::List(list) => {
                if let Some(copy) = copied.get(&list.identity()) {
                    return copy.clone();
                }
                let copy = List::default();
                copied.insert(list.identity(), Self::List(copy.clone()));
                for item in list.items() {
                    copy.push(item.copy_into(copied));
                }
                Self::List(copy)
            }
            Self::Map(map) => {
                if let Some(copy) = copied.get(&map.identity()) {
                    return copy.clone();
                }
                let copy = Map::default();
                copied.insert(map.identity(), Self::Map(copy.clone()));
                for (key, value) in map.entries() {
                    copy.set(key, value.copy_into(copied));
                }
                Self::Map(copy)
            }
            scalar => scalar.clone(),
        }
    }

    /// A copy in which nothing is shared, and every key is a string, as JSON has it.
    #[must_use]
    pub fn plain_copy(&self) -> Self {
        match self {
            Self::List(list) => list.items().iter().map(Self::plain_copy).collect(),
            Self::Map(map) => Self::Map(
                map.entries()
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value.plain_copy()))
                    .collect(),
            ),
            scalar => scalar.clone(),
        }
    }
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => a == b,
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::List(a), Self::List(b)) => a == b,
            (Self::Map(a), Self::Map(b)) => a == b,
            _ => false,
        }
    }
}

impl PartialEq for List {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity() || self.items() == other.items()
    }
}

impl PartialEq for Map {
    /// The order of the keys does not matter.
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity()
            || (self.len() == other.len()
                && self
                    .entries()
                    .iter()
                    .all(|(key, value)| other.get_key(key).as_ref() == Some(value)))
    }
}

impl FromIterator<Node> for Node {
    fn from_iter<I: IntoIterator<Item = Node>>(values: I) -> Self {
        Self::List(values.into_iter().collect())
    }
}

impl From<&str> for Node {
    fn from(value: &str) -> Self {
        Self::Str(Arc::from(value))
    }
}

impl From<String> for Node {
    fn from(value: String) -> Self {
        Self::Str(Arc::from(value))
    }
}

impl From<Arc<str>> for Node {
    fn from(value: Arc<str>) -> Self {
        Self::Str(value)
    }
}

impl From<bool> for Node {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i128> for Node {
    fn from(value: i128) -> Self {
        Self::Int(value)
    }
}

impl From<List> for Node {
    fn from(value: List) -> Self {
        Self::List(value)
    }
}

impl From<Map> for Node {
    fn from(value: Map) -> Self {
        Self::Map(value)
    }
}

impl<T: Into<Node>> From<Option<T>> for Node {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

impl<T: Into<Node>> From<Vec<T>> for Node {
    fn from(values: Vec<T>) -> Self {
        values.into_iter().map(Into::into).collect()
    }
}

/// Build a [`Map`] from `key => value` pairs.
#[macro_export]
macro_rules! map {
    ($($key:expr => $value:expr),* $(,)?) => {{
        let map = $crate::node::Map::default();
        $(map.set($key, $value);)*
        map
    }};
}

#[cfg(test)]
#[path = "node_tests.rs"]
mod node_tests;
