// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! What firestone generates is byte for byte what it is meant to be.
//!
//! The files in `tests/golden` were captured from v0.11.1, the last release in Python, so
//! they hold this version to that one. Where a change to the output is intended, run the
//! tests with `UPDATE_GOLDEN=1` and review the difference.

#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use firestone::json;
use firestone::map;
use firestone::node::{Map, Node};
use firestone::text::Json;

const EXAMPLE: [&str; 3] = ["addressbook.yaml", "person.yaml", "postal_codes.yaml"];
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

fn golden(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name)
}

fn updating() -> bool {
    std::env::var_os("UPDATE_GOLDEN").is_some()
}

/// The arguments of every variant, by name.
fn variants() -> Vec<(String, String)> {
    let text = std::fs::read_to_string(golden("variants.txt")).unwrap();
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(": "))
        .map(|(name, args)| (name.to_owned(), args.to_owned()))
        .collect()
}

/// An empty directory for one test.
fn temp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn files_in(dir: &Path, root: &Path, found: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_in(&path, root, found);
            continue;
        }
        let name = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        found.push((name, std::fs::read_to_string(&path).unwrap()));
    }
}

/// Everything one run writes, as one text.
fn generate(resources: &[PathBuf], args: &str, out: &Path) -> Result<String, String> {
    _ = std::fs::remove_dir_all(out);
    let resources: Vec<&str> = resources
        .iter()
        .map(|path| path.to_str().unwrap())
        .collect();
    let resources = resources.join(",");
    let common = [
        "generate",
        "-t",
        "A \"title\" {x}",
        "-d",
        "It's a <description>",
        "-v",
        "1.0",
        "-r",
        &resources,
    ];
    let rest = args.split(' ').map(|arg| {
        if arg == "@" {
            out.to_str().unwrap()
        } else {
            arg
        }
    });
    let args: Vec<String> = common.into_iter().chain(rest).map(str::to_owned).collect();

    let mut stdout = Vec::new();
    firestone::run(&args, &mut stdout).map_err(|failure| format!("{failure:?}"))?;
    let mut files = Vec::new();
    files_in(out, out, &mut files);
    if !out.exists() {
        files.push(("stdout".to_owned(), String::from_utf8(stdout).unwrap()));
    }
    files.sort();
    Ok(files
        .iter()
        .fold(String::new(), |mut text, (name, content)| {
            _ = writeln!(text, "==> {name} <==\n{content}");
            text
        }))
}

fn digest(text: &str) -> String {
    let hash = text.bytes().fold(FNV_OFFSET, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
    });
    format!("{hash:016x}")
}

/// The first line two texts differ in.
fn difference(expected: &str, actual: &str) -> String {
    let lines = expected.lines().chain([""]).zip(actual.lines().chain([""]));
    lines.zip(1..).find(|((a, b), _)| a != b).map_or_else(
        || "one is longer".to_owned(),
        |((a, b), line)| format!("line {line}\n  expected: {a}\n  actual:   {b}"),
    )
}

#[test]
fn the_example_generates_what_it_did_before() {
    let dir = temp("example");
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/addressbook");
    let resources = EXAMPLE.map(|name| examples.join(name));
    for (name, args) in variants() {
        let path = golden("addressbook").join(format!("{name}.txt"));
        let actual = generate(&resources, &args, &dir.join(&name)).unwrap();
        if updating() {
            std::fs::write(&path, actual).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&path).unwrap();
        assert!(
            expected == actual,
            "{name}: {}",
            difference(&expected, &actual)
        );
    }
}

/// Generate every variant of one set, and compare the hashes. Gives the row of the corpus as
/// it is now.
fn check_set(row: &Map, dir: &Path, problems: &mut Vec<String>) -> Map {
    let name = row.str("name").unwrap();
    let resources = row.list("resources").unwrap();
    let mut paths = Vec::new();
    for (index, resource) in resources.items().iter().enumerate() {
        paths.push(dir.join(format!("{name}_{index}.json")));
        std::fs::write(&paths[index], Json::default().write(resource)).unwrap();
    }
    let expected = row.map("expected").unwrap();
    let now = Map::default();
    for (variant, args) in variants() {
        let out = dir.join(format!("{name}_{variant}"));
        let actual = generate(&paths, &args, &out).ok().map(|text| digest(&text));
        // Without a hash, v0.11.1 failed on this set. Most of those it was right to refuse.
        if expected
            .str(&variant)
            .is_some_and(|hash| Some(&*hash) != actual.as_deref())
        {
            problems.push(format!("{name} {variant}"));
        }
        // An update keeps that record of what v0.11.1 failed on
        let failed_before = expected.get(&variant).is_some_and(|hash| hash.is_null());
        now.set(variant, if failed_before { None } else { actual });
    }
    map! {"name" => name, "resources" => resources, "expected" => now}
}

#[test]
fn the_corpus_generates_what_it_did_before() {
    let dir = temp("corpus");
    let corpus = std::fs::read_to_string(golden("corpus.jsonl")).unwrap();
    let rows: Vec<&str> = corpus.lines().collect();
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let size = rows.len().div_ceil(workers);
    let results: Vec<(Vec<String>, Vec<String>)> = std::thread::scope(|scope| {
        let check = |rows: &[&str]| {
            let mut problems = Vec::new();
            let now: Vec<String> = rows
                .iter()
                .map(|row| check_set(&json::parse(row).unwrap().to_map(), &dir, &mut problems))
                .map(|row| Json::default().write(&Node::from(row)))
                .collect();
            (now, problems)
        };
        let handles: Vec<_> = rows
            .chunks(size)
            .map(|rows| scope.spawn(move || check(rows)))
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    let (now, problems): (Vec<Vec<String>>, Vec<Vec<String>>) = results.into_iter().unzip();
    if updating() {
        std::fs::write(golden("corpus.jsonl"), now.concat().join("\n") + "\n").unwrap();
        return;
    }
    let problems = problems.concat();
    assert!(
        problems.is_empty(),
        "{} differ: {}",
        problems.len(),
        problems.join(", ")
    );
}
