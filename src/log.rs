// Copyright (c) 2026 Erick Bourgeois, firestoned
// SPDX-License-Identifier: Apache-2.0

//! Messages for the person running firestone, on stderr. Output goes to stdout.

use std::sync::atomic::{AtomicBool, Ordering};

static DEBUG: AtomicBool = AtomicBool::new(false);

/// Show debug messages from here on.
pub fn enable_debug() {
    DEBUG.store(true, Ordering::Relaxed);
}

/// Say what is being done, when asked to with `--debug`.
pub fn debug(message: impl FnOnce() -> String) {
    if DEBUG.load(Ordering::Relaxed) {
        eprintln!("DEBUG {}", message());
    }
}

/// Say what may not be what was meant.
pub fn warn(message: &str) {
    eprintln!("WARNING {message}");
}

/// Say what was done.
pub fn info(message: &str) {
    eprintln!("{message}");
}
