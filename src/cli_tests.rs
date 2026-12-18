// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

use super::*;

fn args(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_owned).collect()
}

fn run(line: &str) -> Vec<Parsed> {
    match parse(&args(line)) {
        Ok(Request::Run(given)) => given,
        other => panic!("{line}: {other:?}"),
    }
}

fn printed(line: &str) -> String {
    match parse(&args(line)) {
        Ok(Request::Print(text)) => text,
        other => panic!("{line}: {other:?}"),
    }
}

const COMMON: &str = "generate -t T --description=D -rone,two -v 1";

#[test]
fn options_in_every_form() {
    let given = run(&format!(
        "--debug {COMMON} cli --pkg p --client-pkg=c --as-modules -l Rust -o out"
    ));
    let [root, common, command] = given.as_slice() else {
        panic!("{given:?}")
    };
    assert!(root.has("debug"));
    assert_eq!(
        ["title", "description", "resources", "version"].map(|name| common.text(name)),
        ["T", "D", "one,two", "1"]
    );
    assert_eq!(common.get("summary"), None);
    assert_eq!(command.command, "cli");
    assert!(command.has("as-modules"));
    assert_eq!(
        ["language", "output-dir", "output"].map(|name| command.text(name)),
        ["rust", "out", "-"]
    );
}

#[test]
fn a_command_has_options_of_the_same_name() {
    let given = run(&format!("{COMMON} openapi"));
    assert_eq!(
        (given[1].text("version"), given[2].text("version")),
        ("1", "3.0.0")
    );
}

#[test]
fn help() {
    for line in [
        "",
        "--help",
        "generate",
        "generate --help",
        "generate server --help",
        "generate -t x cli --help",
    ] {
        assert!(printed(line).starts_with("Usage: firestone"), "{line}");
    }
    let help = printed("generate cli --help");
    for part in [
        "firestone generate cli [OPTIONS]",
        "-l, --language LANGUAGE",
        "[python|rust] [default: python]",
        "[required]",
    ] {
        assert!(help.contains(part), "{part}: {help}");
    }
    assert!(printed("generate --help").contains("asyncapi"));
}

#[test]
fn version() {
    assert_eq!(
        printed("--version"),
        format!("firestone {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(printed("-V"), printed("--version"));
}

#[test]
fn mistakes() {
    for (line, message) in [
        ("nope", "there is no command 'nope'"),
        ("generate openapi", "missing option '-t, --title TEXT'"),
        ("generate --nope", "there is no option '--nope'"),
        ("generate -x", "there is no option '-x'"),
        ("generate -t", "'--title' needs a value"),
        ("--debug=1", "'--debug' does not take a value"),
        ("generate cli -l cobol", "use one of: python, rust"),
        (
            "generate -t T -d D -r R -v 1 openapi extra",
            "there is no command 'extra'",
        ),
    ] {
        let err = parse(&args(line)).expect_err(line).to_string();
        assert!(
            err.contains(message) && err.contains("--help' for help"),
            "{line}: {err}"
        );
    }
}
