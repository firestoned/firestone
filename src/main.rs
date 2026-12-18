// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! The `firestone` command.

use std::process::ExitCode;

use firestone::Failure;

const FAILED: u8 = 1;
const MISUSED: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let (err, code) = match firestone::run(&args, &mut std::io::stdout().lock()) {
        Ok(()) => return ExitCode::SUCCESS,
        Err(Failure::Usage(err)) => (err, MISUSED),
        Err(Failure::Failed(err)) => (err, FAILED),
    };
    eprintln!("Error: {err}");
    ExitCode::from(code)
}
