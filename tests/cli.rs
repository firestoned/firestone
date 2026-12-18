// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! The `firestone` command as it is run: its exit codes, and what goes to which stream.

#![allow(clippy::unwrap_used)]

use std::process::{Command, Output};

const ADDRESSBOOK: &str = "examples/addressbook/addressbook.yaml";

fn firestone(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_firestone"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(args)
        .output()
        .unwrap()
}

fn generate(resource: &str, args: &[&str]) -> Output {
    let common = [
        "--debug", "generate", "-t", "T", "-d", "D", "-v", "1", "-r", resource,
    ];
    firestone(&[&common, args].concat())
}

#[test]
fn only_the_output_goes_to_stdout() {
    let output = generate(ADDRESSBOOK, &["openapi"]);
    let (stdout, stderr) = (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    );
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.contains("/addressbook") && !stdout.contains("DEBUG"));
    assert!(
        stderr.contains(&format!("DEBUG reading {ADDRESSBOOK}")),
        "{stderr}"
    );
}

#[test]
fn a_mistake_in_the_arguments_is_2() {
    let output = firestone(&["generate", "--nope"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, [] as [u8; 0]);
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .starts_with("Error: there is no option '--nope'")
    );
}

#[test]
fn a_failure_is_1() {
    let output = generate("gone.yaml", &["openapi"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("Error: gone.yaml")
    );
}

#[test]
fn the_version() {
    let output = firestone(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .starts_with("firestone ")
    );
}
