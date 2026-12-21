// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::text::Json;

fn round_trip(text: &str) -> String {
    Json {
        unicode: true,
        ..Json::default()
    }
    .write(&parse(text).unwrap())
}

#[test]
fn values() {
    for text in [
        r#"{"a": [1, -2, 1.5, 1e+16], "b": {"c": null}, "d": true, "e": false}"#,
        "[]",
        "{}",
        r#""text""#,
        "170141183460469231731687303715884105727",
    ] {
        assert_eq!(round_trip(text), text);
    }
    assert_eq!(round_trip(" [ 1 ,\n\t{ } , [ ] ]\r\n"), "[1, {}, []]");
    assert_eq!(round_trip("1E2"), "100.0");
}

#[test]
fn escapes() {
    assert_eq!(
        parse(r#""\"\\\/\b\f\n\r\t\u00e9\ud83d\ude00""#).unwrap(),
        "\"\\/\u{8}\u{c}\n\r\té😀".into()
    );
}

#[test]
fn errors_say_where() {
    for (text, message) in [
        ("", "expected a value at line 1, column 1"),
        ("[1,\n x]", "expected a value at line 2, column 2"),
        ("[1 2]", "expected ',' or ']'"),
        ("{1: 2}", "expected a quoted key"),
        (r#"{"a" 1}"#, "expected ':'"),
        (r#"{"a": 1 "b"}"#, "expected ',' or '}'"),
        (r#""a"#, "unterminated string"),
        ("\"a\nb\"", "unterminated string"),
        (r#""\x""#, "unknown escape"),
        (r#""\u12""#, ""),
        (r#""\ud83d""#, ""),
        (r#""\ud83dx""#, ""),
        (r#""\ude00""#, ""),
        ("1 2", "unexpected text after the value"),
        ("01", ""),
        ("1.", ""),
        ("-", ""),
        ("1e", ""),
    ] {
        let err = parse(text).expect_err(text).to_string();
        assert!(err.contains(message), "{text}: {err}");
    }
}

#[test]
fn nesting_has_a_limit() {
    let nested = |depth| "[".repeat(depth) + &"]".repeat(depth);
    assert!(parse(&nested(MAX_DEPTH)).is_ok());
    assert!(
        parse(&nested(MAX_DEPTH + 1))
            .unwrap_err()
            .to_string()
            .contains("too deep")
    );
}
