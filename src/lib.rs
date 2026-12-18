// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Generate API specifications, clients and servers from resource schemas.
//!
//! This is a library for the sake of its tests. What is stable is the command line.

pub mod cli;
pub mod error;
pub mod json;
pub mod log;
pub mod methods;
pub mod names;
pub mod node;
pub mod resource;
pub mod schema;
pub mod spec;
pub mod templates;
pub mod text;
pub mod yaml_read;
pub mod yaml_scalar;
pub mod yaml_write;

use std::io::Write;
use std::path::Path;

use cli::{FIRESTONE, Parsed, Request};
use error::{Context, Error, Result};
use node::{Map, Node};
use spec::validations::Language;
use spec::{Files, Project, cli_python, cli_rust, openapi, rules, server_rust, streamlit};
use templates::Template;

const STDOUT: &str = "-";
const CARGO_TOML: &str = "Cargo.toml";

/// Why firestone stopped.
#[derive(Debug)]
pub enum Failure {
    /// It was called the wrong way.
    Usage(Error),
    /// It could not do what it was asked.
    Failed(Error),
}

impl From<Error> for Failure {
    fn from(err: Error) -> Self {
        Self::Failed(err)
    }
}

/// Run firestone with these arguments, the name of the program not included.
///
/// # Errors
/// When the arguments make no sense, or what they ask for cannot be done.
pub fn run(args: &[String], out: &mut dyn Write) -> std::result::Result<(), Failure> {
    let given = match cli::parse(args).map_err(Failure::Usage)? {
        Request::Print(text) => return Ok(out.write_all(text.as_bytes()).context(STDOUT)?),
        Request::Run(given) => given,
    };
    let [root, common, command] = given.as_slice() else {
        return Err(Failure::Usage(cli::usage(
            &[&FIRESTONE],
            "there is nothing to do",
        )));
    };
    if root.has("debug") {
        log::enable_debug();
    }
    let has_dir = command.get("output-dir").is_some();
    if command.has("as-modules") && !has_dir {
        let path = [&FIRESTONE, &FIRESTONE.commands()[0]];
        let what = "you must supply an --output-dir when using --as-modules";
        return Err(Failure::Usage(cli::usage(&path, what)));
    }
    Ok(generate(common, command, out)?)
}

/// What every generator starts from.
struct Input<'a> {
    project: Project<'a>,
    resources: Vec<Map>,
    ruleset: Map,
}

fn generate(common: &Parsed, command: &Parsed, out: &mut dyn Write) -> Result<()> {
    let mut resources = Vec::new();
    for path in common.text("resources").split(',') {
        log::debug(|| format!("reading {path}"));
        resources.push(resource::load(Path::new(path))?);
    }
    let input = Input {
        project: Project {
            title: common.text("title"),
            description: common.text("description"),
            summary: common.get("summary"),
            version: common.text("version"),
        },
        ruleset: rules::extract(&resources)?,
        resources: rules::strip(&resources),
    };
    match command.command {
        "openapi" => {
            let (prefix, version) = (command.get("prefix"), command.get("version"));
            let document = openapi::generate(
                &input.resources,
                input.project,
                prefix,
                version,
                &input.ruleset,
            )?;
            write_output(command, &document, out)
        }
        "asyncapi" => {
            let document = spec::asyncapi::generate(&input.resources, input.project)?;
            write_output(command, &document, out)
        }
        "cli" => client(&input, command, out),
        "streamlit" => web_ui(&input, command, out),
        "validations" => validation_package(&input, command),
        _ => server(&input, command),
    }
}

fn language(command: &Parsed) -> Language {
    if command.text("language") == "rust" {
        Language::Rust
    } else {
        Language::Python
    }
}

fn client(input: &Input<'_>, command: &Parsed, out: &mut dyn Write) -> Result<()> {
    let as_modules = command.has("as-modules");
    let (pkg, client_pkg) = (command.text("pkg"), command.text("client-pkg"));
    let custom = command.get("template").map(Path::new);
    let (generate, single, module, extension): (cli_python::Generate, _, _, _) =
        match language(command) {
            Language::Python => (
                cli_python::generate,
                cli_python::SINGLE,
                cli_python::MODULE,
                "py",
            ),
            Language::Rust => (cli_rust::generate, cli_rust::SINGLE, cli_rust::MODULE, "rs"),
        };
    let template = Template::load(custom, if as_modules { module } else { single })?;
    let files = generate(
        &input.resources,
        input.project,
        pkg,
        client_pkg,
        &template,
        as_modules,
    )?;
    if !as_modules {
        return write_single(command, &files, out);
    }
    write_modules(command, files, extension)?;
    if language(command) == Language::Rust {
        // So that what is generated is a crate, with nothing left to wire up
        let content = cli_rust::cargo_toml(&input.resources, input.project, pkg, client_pkg)?;
        write_file(
            &Path::new(command.text("output-dir")).join(CARGO_TOML),
            &content,
        )?;
    }
    Ok(())
}

fn web_ui(input: &Input<'_>, command: &Parsed, out: &mut dyn Write) -> Result<()> {
    let as_modules = command.has("as-modules");
    let columns = command
        .get("col-mappings")
        .map_or_else(|| Ok(Map::default()), columns)?;
    let fallback = if as_modules {
        streamlit::MODULE
    } else {
        streamlit::SINGLE
    };
    let template = Template::load(command.get("template").map(Path::new), fallback)?;
    let files = streamlit::generate(
        &input.resources,
        input.project,
        command.text("backend-url"),
        &columns,
        &template,
        as_modules,
    )?;
    if as_modules {
        write_modules(command, files, "py")
    } else {
        write_single(command, &files, out)
    }
}

/// Read column mappings: JSON or YAML, or the name of a file with it after an `@`. The
/// environment can be used in it, as in a template.
fn columns(given: &str) -> Result<Map> {
    let text = match given.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path).context(path)?,
        None => given.to_owned(),
    };
    let environment = std::env::vars_os()
        .filter_map(|(name, value)| {
            Some((
                name.into_string().ok()?,
                Node::from(value.into_string().ok()?),
            ))
        })
        .collect();
    let text = templates::render_text(&text, &environment)?;
    let read = json::parse(&text)
        .or_else(|_| yaml_read::parse(&text))
        .context("--col-mappings")?;
    read.as_map()
        .cloned()
        .ok_or_else(|| Error::new("--col-mappings: expected a list of columns for each resource"))
}

fn validation_package(input: &Input<'_>, command: &Parsed) -> Result<()> {
    if input.ruleset.is_empty() {
        log::info(
            "No resource declares any 'references' or 'validations', so there is nothing to generate.",
        );
        return Ok(());
    }
    let dir = command.text("output-dir");
    let files =
        spec::validations::generate(&input.ruleset, language(command), !command.has("no-tests"))?;
    for (name, content) in &files {
        write_file(&Path::new(dir).join(name), content)?;
    }
    let rules: usize = input
        .ruleset
        .entries()
        .iter()
        .filter_map(|(_, rules)| rules.as_list())
        .map(node::List::len)
        .sum();
    log::info(&format!(
        "Wrote {} file(s) to {dir} for {rules} rule(s) across {} resource(s).",
        files.len(),
        input.ruleset.len()
    ));
    Ok(())
}

fn server(input: &Input<'_>, command: &Parsed) -> Result<()> {
    let ruleset = if command.has("no-validations") {
        Map::default()
    } else {
        input.ruleset.clone()
    };
    let files = server_rust::generate(
        &input.resources,
        input.project,
        command.text("pkg"),
        command.text("api-pkg"),
        &ruleset,
    )?;
    let dir = command.text("output-dir");
    let mut kept = Vec::new();
    let mut written = 0;
    for (name, content) in &files {
        let path = Path::new(dir).join(name);
        // A scaffolded file is the user's once it exists
        if server_rust::SCAFFOLD.contains(&name.as_str()) && !command.has("force") && path.exists()
        {
            kept.push(name.as_str());
            continue;
        }
        write_file(&path, content)?;
        written += 1;
    }
    log::info(&format!("Wrote {written} file(s) to {dir}."));
    if !kept.is_empty() {
        kept.sort_unstable();
        log::info(&format!(
            "Kept {} file(s) you own: {}. Pass --force to overwrite them.",
            kept.len(),
            kept.join(", ")
        ));
    }
    Ok(())
}

fn write_single(command: &Parsed, files: &Files, out: &mut dyn Write) -> Result<()> {
    files
        .iter()
        .try_for_each(|(_, content)| write_output(command, content, out))
}

fn write_modules(command: &Parsed, files: Files, extension: &str) -> Result<()> {
    let dir = Path::new(command.text("output-dir"));
    files.into_iter().try_for_each(|(name, content)| {
        write_file(&dir.join(format!("{name}.{extension}")), &content)
    })
}

/// Write to where `--output` says.
fn write_output(command: &Parsed, content: &str, out: &mut dyn Write) -> Result<()> {
    let content = format!("{content}\n");
    match command.text("output") {
        STDOUT => out.write_all(content.as_bytes()).context("stdout"),
        path => std::fs::write(path, content).context(path),
    }
}

/// Write a file, with the directories it is in.
fn write_file(path: &Path, content: &str) -> Result<()> {
    log::debug(|| format!("writing {}", path.display()));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context(parent.display())?;
    }
    std::fs::write(path, content).context(path.display())
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
#[cfg(test)]
mod testing;
