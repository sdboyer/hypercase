// Ported from github.com/sdboyer/hypercase/internal/crosscheck/crosscheck.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Compares the committed files of the hypercases that a cross-check relates. A
//! cross-check gives two or more tests, by name or by pattern, and says
//! that, for every input, the hypercases of the tests it pairs commit the same
//! files. The framework's run pairs tests and compares through this
//! module, as hypercase view is to, so the two agree on what a cross-check
//! means. Nothing here is harness-related.

#[allow(clippy::module_inception)]
mod crosscheck;
pub mod langs;

pub use crosscheck::*;
