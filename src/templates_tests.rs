// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::map;

fn rendered(source: &str) -> String {
    let context = map! {
        "none" => Node::Null,
        "text" => "It's <here>",
        "list" => vec![Node::Int(1), "two".into(), true.into()],
        "map" => map! {"b" => 1_i128, "a" => Node::Float(2.0)},
    };
    render_text(source, &context).unwrap_or_else(|err| panic!("{source}: {err}"))
}

#[test]
fn values_print_as_in_python() {
    for (source, expected) in [
        ("{{ none }} {{ true }} {{ missing }}.", "None True ."),
        ("{{ text }}", "It's <here>"),
        (
            "{{ list }} {{ map }}",
            "[1, 'two', True] {'b': 1, 'a': 2.0}",
        ),
        ("{{ [1, none] }} {{ {'k': 1.5} }}", "[1, None] {'k': 1.5}"),
        ("{{ map|string }} {{ 1.0 }}", "{'b': 1, 'a': 2.0} 1.0"),
        (
            "{{ map|tojson }} {{ text|tojson }}",
            r#"{"a": 2.0, "b": 1} "It\u0027s \u003chere\u003e""#,
        ),
        ("{{ map|yaml_pretty }}", "  a: 2.0\n  b: 1"),
        ("{{ 'a_b'|pascal }}", "AB"),
        ("{{ map ~ '' }}", "{'b': 1, 'a': 2.0}"),
    ] {
        assert_eq!(rendered(source), expected, "{source}");
    }
}

#[test]
fn python_methods() {
    for (source, expected) in [
        (
            "{{ 'aB'.capitalize() }}{{ 'aB'.lower() }}{{ 'aB'.upper() }}",
            "AbabAB",
        ),
        ("{{ ' a '.strip() }}{{ 'a-b'.replace('-', '_') }}", "aa_b"),
        (
            "{{ 'ab'.startswith('a') }}{{ 'ab'.endswith('a') }}",
            "TrueFalse",
        ),
        (
            "{{ 'a_b'.split('_') }}{{ ' a  b '.split() }}",
            "['a', 'b']['a', 'b']",
        ),
        ("{{ '-'.join(['a', 'b']) }}", "a-b"),
        (
            "{{ map.get('b') }}{{ map.get('x') }}{{ map.get('x', 3) }}",
            "1None3",
        ),
        (
            "{% for k, v in map.items() %}{{ k }}={{ v }};{% endfor %}",
            "b=1;a=2.0;",
        ),
        (
            "{{ map.keys()|list }}{{ map.values()|list }}",
            "['b', 'a'][1, 2.0]",
        ),
    ] {
        assert_eq!(rendered(source), expected, "{source}");
    }
}

#[test]
fn lists_can_be_appended_to() {
    let source = "{% set seen = [] -%}{% for x in list %}{% set _ = seen.append(x) %}{% endfor %}{{ seen }}{{ 'two' in seen }}{{ seen|length }}";
    assert_eq!(rendered(source), "[1, 'two', True]True3");
}

#[test]
fn errors_say_why() {
    for source in [
        "{{ 'a'.nope() }}",
        "{{ map.nope() }}",
        "{{ 1.nope() }}",
        "{% if %}",
        "{{ ','.join(1) }}",
    ] {
        assert!(render_text(source, &Map::default()).is_err(), "{source}");
    }
    assert!(
        render("nope.jinja2", &Map::default())
            .unwrap_err()
            .to_string()
            .contains("nope.jinja2")
    );
}

#[test]
fn every_template_is_embedded() {
    fn count(dir: &Path) -> usize {
        let entries = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path());
        entries
            .map(|path| if path.is_dir() { count(&path) } else { 1 })
            .sum()
    }
    assert_eq!(
        count(&Path::new(env!("CARGO_MANIFEST_DIR")).join("templates")),
        TEMPLATES.len()
    );
}

#[test]
fn custom_templates() {
    let path = std::env::temp_dir().join(format!("firestone-{}-custom", std::process::id()));
    std::fs::write(&path, "{{ title }}!").unwrap();
    let template = Template::load(Some(&path), "main.py.jinja2").unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(template.render(&map! {"title" => "Hi"}).unwrap(), "Hi!");
    assert!(Template::load(Some(&path), "main.py.jinja2").is_err());
}
