// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Reading the command line.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::error::{Error, Result};

const LANGUAGES: &[&str] = &["python", "rust"];
const HELP_WIDTH: usize = 30;
const HELP: Opt = flag("help", None, "Show this message and exit");

/// An option of a command.
#[derive(Clone, Copy, Debug)]
pub struct Opt {
    /// The name, without the dashes.
    pub long: &'static str,
    short: Option<char>,
    /// What stands for the value in the help. A flag has none.
    metavar: Option<&'static str>,
    help: &'static str,
    required: bool,
    default: Option<&'static str>,
    choices: &'static [&'static str],
}

const fn flag(long: &'static str, short: Option<char>, help: &'static str) -> Opt {
    Opt {
        long,
        short,
        metavar: None,
        help,
        required: false,
        default: None,
        choices: &[],
    }
}

const fn value(
    long: &'static str,
    short: Option<char>,
    metavar: &'static str,
    help: &'static str,
) -> Opt {
    Opt {
        long,
        short,
        metavar: Some(metavar),
        help,
        required: false,
        default: None,
        choices: &[],
    }
}

impl Opt {
    const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    const fn default(mut self, default: &'static str) -> Self {
        self.default = Some(default);
        self
    }

    const fn choices(mut self, choices: &'static [&'static str]) -> Self {
        self.choices = choices;
        self
    }

    fn names(&self) -> String {
        let short = self
            .short
            .map(|short| format!("-{short}, "))
            .unwrap_or_default();
        let metavar = self
            .metavar
            .map(|metavar| format!(" {metavar}"))
            .unwrap_or_default();
        format!("{short}--{}{metavar}", self.long)
    }
}

/// A command, or a group of them.
#[derive(Debug)]
pub struct Command {
    /// What it is called.
    pub name: &'static str,
    about: &'static str,
    options: &'static [Opt],
    commands: &'static [Command],
}

const OUTPUT: Opt = value(
    "output",
    Some('O'),
    "FILE",
    "Write to this file, or `-` for stdout",
)
.default("-");
const OUTPUT_DIR: Opt = value(
    "output-dir",
    Some('o'),
    "DIRECTORY",
    "Write the generated files to this directory",
);
const AS_MODULES: Opt = flag("as-modules", None, "Output each resource as a module");
const TEMPLATE: Opt = value(
    "template",
    Some('T'),
    "FILE",
    "Render the resources with this Jinja template instead",
);

impl Command {
    /// The commands in this group.
    pub const fn commands(&self) -> &'static [Self] {
        self.commands
    }
}

/// The whole command line.
pub const FIRESTONE: Command = Command {
    name: "firestone",
    about: "Generate API specifications, clients and servers from resource schemas.",
    options: &[
        flag("debug", None, "Turn on debugging"),
        flag("version", Some('V'), "Show the version and exit"),
    ],
    commands: &[Command {
        name: "generate",
        about: "Generate something from one or more resources.",
        options: &[
            value("title", Some('t'), "TEXT", "The title of this project").required(),
            value(
                "description",
                Some('d'),
                "TEXT",
                "The description of this project",
            )
            .required(),
            value(
                "resources",
                Some('r'),
                "FILE,...",
                "One or more resource files in JSON Schema format, as JSON or YAML",
            )
            .required(),
            value(
                "version",
                Some('v'),
                "TEXT",
                "The overall version of this spec",
            )
            .required(),
            value(
                "summary",
                Some('s'),
                "TEXT",
                "The summary of this project, defaults to description",
            ),
        ],
        commands: &[
            Command {
                name: "openapi",
                about: "Generate an OpenAPI specification.",
                options: &[
                    OUTPUT,
                    value(
                        "prefix",
                        None,
                        "TEXT",
                        "A prefix to all URLs, as a 'servers' section in the spec",
                    ),
                    value("version", None, "TEXT", "Set the OpenAPI spec version").default("3.0.0"),
                ],
                commands: &[],
            },
            Command {
                name: "asyncapi",
                about: "Generate an AsyncAPI specification.",
                options: &[OUTPUT],
                commands: &[],
            },
            Command {
                name: "cli",
                about: "Generate a command line client: Python with Click, or Rust with Clap.",
                options: &[
                    value("pkg", None, "TEXT", "The package the CLI is part of").required(),
                    value(
                        "client-pkg",
                        None,
                        "TEXT",
                        "The package where the OpenAPI client code is",
                    )
                    .required(),
                    value(
                        "language",
                        Some('l'),
                        "LANGUAGE",
                        "The language to generate for",
                    )
                    .default("python")
                    .choices(LANGUAGES),
                    OUTPUT,
                    OUTPUT_DIR,
                    AS_MODULES,
                    TEMPLATE,
                ],
                commands: &[],
            },
            Command {
                name: "streamlit",
                about: "Generate a Streamlit web UI.",
                options: &[
                    value("backend-url", None, "URL", "The base URL of the API")
                        .default("https://localhost"),
                    value(
                        "col-mappings",
                        Some('C'),
                        "JSON",
                        "Column orders, e.g. {\"addressbook\": [\"street\"]}, or @file",
                    ),
                    OUTPUT,
                    OUTPUT_DIR,
                    AS_MODULES,
                    TEMPLATE,
                ],
                commands: &[],
            },
            Command {
                name: "validations",
                about: "Generate a server side package that enforces the validation rules.",
                options: &[
                    OUTPUT_DIR.required(),
                    flag(
                        "no-tests",
                        None,
                        "Do not generate a test suite from the rules' examples",
                    ),
                    value(
                        "language",
                        Some('l'),
                        "LANGUAGE",
                        "The language to generate for",
                    )
                    .default("python")
                    .choices(LANGUAGES),
                ],
                commands: &[],
            },
            Command {
                name: "server",
                about: "Generate the implementation of a server from openapi-generator's rust-axum.",
                options: &[
                    OUTPUT_DIR.required(),
                    value("pkg", None, "TEXT", "The name of the generated crate")
                        .default("api_server"),
                    value(
                        "api-pkg",
                        None,
                        "TEXT",
                        "The crate name openapi-generator was given",
                    )
                    .default("openapi"),
                    flag(
                        "no-validations",
                        None,
                        "Do not enforce the resources' validation rules",
                    ),
                    flag(
                        "force",
                        None,
                        "Overwrite the scaffolded files too, losing any edits made to them",
                    ),
                    value(
                        "language",
                        Some('l'),
                        "LANGUAGE",
                        "The language to generate for",
                    )
                    .default("rust")
                    .choices(&["rust"]),
                ],
                commands: &[],
            },
        ],
    }],
};

/// What the command line asks for.
#[derive(Debug)]
pub enum Request {
    /// Print this and stop.
    Print(String),
    /// Run a command: its options, with those of the groups it is in.
    Run(Vec<Parsed>),
}

/// A command and its options, as given.
#[derive(Debug)]
pub struct Parsed {
    /// The name of the command.
    pub command: &'static str,
    values: HashMap<&'static str, String>,
}

impl Parsed {
    /// The value of an option, or its default.
    pub fn get(&self, long: &str) -> Option<&str> {
        self.values.get(long).map(String::as_str)
    }

    /// The value of an option that always has one.
    pub fn text(&self, long: &str) -> &str {
        self.get(long).unwrap_or_default()
    }

    /// Whether a flag was given.
    pub fn has(&self, long: &str) -> bool {
        self.values.contains_key(long)
    }
}

/// Read the arguments, without the name of the program.
///
/// # Errors
/// When they do not make sense, with what is wrong and how to get help.
pub fn parse(args: &[String]) -> Result<Request> {
    let mut args = args.iter().map(String::as_str);
    let mut path = vec![&FIRESTONE];
    let mut given: Vec<Parsed> = vec![Parsed {
        command: FIRESTONE.name,
        values: HashMap::new(),
    }];

    while let (Some(command), Some(parsed)) = (path.last().copied(), given.last_mut()) {
        let Some(arg) = args.next() else { break };
        if let Some(option) = arg.strip_prefix("--") {
            let (name, inline) = option
                .split_once('=')
                .map_or((option, None), |(n, v)| (n, Some(v)));
            let opt = find(command, |opt| opt.long == name).ok_or_else(|| unknown(&path, arg))?;
            if !accept(&path, opt, inline, &mut args, parsed)? {
                return Ok(Request::Print(help(&path)));
            }
        } else if arg.len() > 1 && arg.starts_with('-') {
            let mut letters = arg[1..].chars();
            while let Some(letter) = letters.next() {
                let opt = find(command, |opt| opt.short == Some(letter))
                    .ok_or_else(|| unknown(&path, arg))?;
                let rest = letters.as_str();
                // What follows the letter is its value, unless it takes none
                let inline = (opt.metavar.is_some() && !rest.is_empty()).then_some(rest);
                accept(&path, opt, inline, &mut args, parsed)?;
                if inline.is_some() {
                    break;
                }
            }
        } else {
            let next = command
                .commands
                .iter()
                .find(|next| next.name == arg)
                .ok_or_else(|| usage(&path, &format!("there is no command '{arg}'")))?;
            path.push(next);
            given.push(Parsed {
                command: next.name,
                values: HashMap::new(),
            });
        }
    }

    if given.first().is_some_and(|root| root.has("version")) {
        return Ok(Request::Print(format!(
            "firestone {}\n",
            env!("CARGO_PKG_VERSION")
        )));
    }
    if path
        .last()
        .is_some_and(|command| !command.commands.is_empty())
    {
        return Ok(Request::Print(help(&path)));
    }
    for (at, (command, parsed)) in path.iter().zip(&mut given).enumerate() {
        for opt in command.options {
            if opt.required && !parsed.has(opt.long) {
                return Err(usage(
                    &path[..=at],
                    &format!("missing option '{}'", opt.names()),
                ));
            }
            if let Some(default) = opt.default {
                parsed
                    .values
                    .entry(opt.long)
                    .or_insert_with(|| default.to_owned());
            }
        }
    }
    Ok(Request::Run(given))
}

fn find(command: &Command, wanted: impl Fn(&Opt) -> bool) -> Option<Opt> {
    command.options.iter().copied().chain([HELP]).find(wanted)
}

/// Note an option down. Returns false if it asks for help instead.
fn accept<'a>(
    path: &[&Command],
    opt: Opt,
    inline: Option<&str>,
    args: &mut impl Iterator<Item = &'a str>,
    parsed: &mut Parsed,
) -> Result<bool> {
    if opt.long == HELP.long {
        return Ok(false);
    }
    if opt.metavar.is_none() {
        if inline.is_some() {
            return Err(usage(
                path,
                &format!("option '--{}' does not take a value", opt.long),
            ));
        }
        parsed.values.insert(opt.long, String::new());
        return Ok(true);
    }
    let value = inline
        .or_else(|| args.next())
        .ok_or_else(|| usage(path, &format!("option '--{}' needs a value", opt.long)))?;
    let mut value = value.to_owned();
    if !opt.choices.is_empty() {
        value = value.to_lowercase();
        if !opt.choices.contains(&value.as_str()) {
            let choices = opt.choices.join(", ");
            return Err(usage(
                path,
                &format!(
                    "'{value}' is not a value for '--{}', use one of: {choices}",
                    opt.long
                ),
            ));
        }
    }
    parsed.values.insert(opt.long, value);
    Ok(true)
}

fn unknown(path: &[&Command], arg: &str) -> Error {
    usage(path, &format!("there is no option '{arg}'"))
}

fn spelled(path: &[&Command]) -> String {
    path.iter()
        .map(|command| command.name)
        .collect::<Vec<_>>()
        .join(" ")
}

/// An error in how firestone was called.
pub fn usage(path: &[&Command], what: &str) -> Error {
    Error::new(format!("{what}\nTry '{} --help' for help.", spelled(path)))
}

fn help(path: &[&Command]) -> String {
    let mut out = String::new();
    let Some(command) = path.last() else {
        return out;
    };
    let takes = if command.commands.is_empty() {
        ""
    } else {
        " COMMAND ..."
    };
    _ = writeln!(
        out,
        "Usage: {} [OPTIONS]{takes}\n\n{}\n\nOptions:",
        spelled(path),
        command.about
    );
    for opt in command.options.iter().chain([&HELP]) {
        let mut notes = String::new();
        if !opt.choices.is_empty() {
            _ = write!(notes, " [{}]", opt.choices.join("|"));
        }
        if let Some(default) = opt.default {
            _ = write!(notes, " [default: {default}]");
        }
        if opt.required {
            notes.push_str(" [required]");
        }
        _ = writeln!(out, "  {:HELP_WIDTH$}  {}{notes}", opt.names(), opt.help);
    }
    if !command.commands.is_empty() {
        out.push_str("\nCommands:\n");
        for sub in command.commands {
            _ = writeln!(out, "  {:HELP_WIDTH$}  {}", sub.name, sub.about);
        }
    }
    out
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod cli_tests;
