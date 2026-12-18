// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! What is expected here is what Jinja2 3 gave for the same templates.

use crate::node::{List, Map};
use crate::templates::render_text;

fn render(source: &str) -> crate::error::Result<String> {
    let list = List::default();
    for item in ["b", "a", "b"] {
        list.push(item);
    }
    let map = Map::default();
    map.set("k", "v");
    let context = Map::default();
    context.set("type", "Vec<Option<String>>");
    context.set("spaced", "  one two  three ");
    context.set("lines", "ab\ncd\r\nef\n");
    context.set("list", list);
    context.set("map", map);
    render_text(source, &context)
}

#[track_caller]
fn check(cases: &[(&str, &str)]) {
    for (expression, expected) in cases {
        let source = format!("{{{{ {expression} }}}}");
        assert_eq!(render(&source).unwrap(), *expected, "{expression}");
    }
}

#[test]
fn stripping() {
    check(&[
        ("type.rstrip('>')", "Vec<Option<String"),
        ("type.lstrip('Vec<')", "Option<String>>"),
        ("type.strip('V>')", "ec<Option<String"),
        ("spaced.strip()", "one two  three"),
        ("spaced.strip(none)", "one two  three"),
        ("spaced.lstrip()", "one two  three "),
        ("spaced.rstrip()", "  one two  three"),
        ("type.removeprefix('Vec<')", "Option<String>>"),
        ("type.removesuffix('>')", "Vec<Option<String>"),
        ("type.removesuffix('x')", "Vec<Option<String>>"),
    ]);
}

#[test]
fn splitting() {
    check(&[
        ("'a,b,,c'.split(',')", "['a', 'b', '', 'c']"),
        ("'a,b,,c'.split(',', 1)", "['a', 'b,,c']"),
        ("'a,b,,c'.split(',', maxsplit=1)", "['a', 'b,,c']"),
        ("'a,b,,c'.split(sep=',')", "['a', 'b', '', 'c']"),
        ("'a,b,,c'.rsplit(',', 1)", "['a,b,', 'c']"),
        ("spaced.split()", "['one', 'two', 'three']"),
        ("spaced.split(none, 1)", "['one', 'two  three ']"),
        ("spaced.rsplit(none, 1)", "['  one two', 'three']"),
        ("'a.b.c'.partition('.')|join('|')", "a|.|b.c"),
        ("'a.b.c'.rpartition('.')|join('|')", "a.b|.|c"),
        ("'abc'.partition('.')|join('|')", "abc||"),
        ("'abc'.rpartition('.')|join('|')", "||abc"),
        ("lines.splitlines()", "['ab', 'cd', 'ef']"),
        ("lines.splitlines(true)", "['ab\\n', 'cd\\r\\n', 'ef\\n']"),
        ("'a\\nb'.splitlines()", "['a', 'b']"),
    ]);
}

#[test]
fn searching() {
    check(&[
        ("type.startswith('Vec')", "True"),
        ("type.startswith(('Map', 'Vec'))", "True"),
        ("type.startswith(('Map', 'Set'))", "False"),
        ("type.endswith(('x', '>'))", "True"),
        ("type.count('>')", "2"),
        ("'üa'.find('a')", "1"),
        ("'aba'.rfind('a')", "2"),
        ("'aba'.find('x')", "-1"),
        ("'aba'.index('b')", "1"),
        ("'aba'.rindex('a')", "2"),
        ("list.count('b')", "2"),
        ("list.index('a')", "1"),
        ("[1, 2, 2].count(2)", "2"),
    ]);
}

#[test]
fn changing() {
    check(&[
        ("'aaa'.replace('a', 'b')", "bbb"),
        ("'aaa'.replace('a', 'b', 2)", "bba"),
        ("'ab'.replace('', '-')", "-a-b-"),
        ("'-'.join('abc')", "a-b-c"),
        ("'-'.join(list)", "b-a-b"),
        ("'ab'.center(5, '*')", "**ab*"),
        ("'abc'.center(6, '*')", "*abc**"),
        ("'ab'|center(6)", "  ab  "),
        ("'ab'.ljust(4, '.')", "ab.."),
        ("'ab'.rjust(4, '.')", "..ab"),
        ("'-5'.zfill(4)", "-005"),
        ("'a\\tb'.expandtabs(4)", "a   b"),
        ("'a\\nb\\tc'.expandtabs()", "a\nb       c"),
        ("'a\\tb'.expandtabs(0)", "ab"),
        ("'{}-{}'.format('a', 1)", "a-1"),
        ("lines|indent(2)", "ab\n  cd\n  ef\n"),
        ("lines|indent(2, true)", "  ab\n  cd\n  ef\n"),
    ]);
}

#[test]
fn letters() {
    check(&[
        ("'aB'.upper()", "AB"),
        ("'aB'.lower()", "ab"),
        ("'aB'.swapcase()", "Ab"),
        ("'aB c'.capitalize()", "Ab c"),
        ("\"they're x_y\".title()", "They'Re X_Y"),
        ("'ßa'.title()", "Ssa"),
        ("'ab'.isalpha()", "True"),
        ("'a1'.isalnum()", "True"),
        ("'12'.isdigit()", "True"),
        ("'12'.isdecimal()", "True"),
        ("'12'.isnumeric()", "True"),
        ("''.isdigit()", "False"),
        ("' '.isspace()", "True"),
        ("'ü'.isascii()", "False"),
        ("'A1'.isupper()", "True"),
        ("'1'.islower()", "False"),
    ]);
}

#[test]
fn changing_lists_and_maps() {
    for (source, expected) in [
        (
            "{% set _ = list.extend(['c']) %}{{ list }}",
            "['b', 'a', 'b', 'c']",
        ),
        (
            "{% set _ = map.update({'a': 1}, b=2) %}{{ map }}",
            "{'k': 'v', 'a': 1, 'b': 2}",
        ),
        ("{{ map.setdefault('k', 1) }}{{ map.k }}", "vv"),
        ("{{ map.setdefault('q', 1) }}{{ map.q }}", "11"),
        ("{{ map.get('q') }}{{ map.get('q', 2) }}", "None2"),
    ] {
        assert_eq!(render(source).unwrap(), expected, "{source}");
    }
}

#[test]
fn what_python_refuses_is_an_error() {
    for expression in [
        "'a'.split('')",
        "'a'.partition('')",
        "'a'.strip('a', 'b')",
        "'a'.strip(1)",
        "'a'.upper(1)",
        "'a'.split(nope=1)",
        "'a'.split(',', sep=',')",
        "'a'.split(',', 'b')",
        "'a'.replace('a')",
        "'a'.index('x')",
        "'a'.startswith(1)",
        "','.join([1])",
        "'a'.center(5, 'ab')",
        "'a'.center()",
        "list.index('x')",
        "list.count()",
        "list.nope()",
        "[1].append(2)",
        "map.update(1)",
        "map.keys(1)",
        "{'a': 1}.update(b=1)",
    ] {
        let source = format!("{{{{ {expression} }}}}");
        assert!(render(&source).is_err(), "{expression}");
    }
}
