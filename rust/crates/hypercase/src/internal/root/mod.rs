// Ported from github.com/sdboyer/hypercase/internal/root/root.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The workspace root a test runs under. Nothing here is harness-related, so a
//! command finds the root the same way a test does.

#[allow(clippy::module_inception)]
mod root;

pub use root::*;
