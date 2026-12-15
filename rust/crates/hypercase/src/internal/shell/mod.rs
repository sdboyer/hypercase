// Ported from github.com/sdboyer/hypercase/internal/shell/shell.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Words quoted for a shell, so that a command a message gives reads as
//! itself when it is pasted: in a POSIX shell, and in zsh, macOS's default
//! shell. Nothing here is harness-related.

#[allow(clippy::module_inception)]
mod shell;

pub use shell::*;
