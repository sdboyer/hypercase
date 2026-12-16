// Ported from github.com/sdboyer/hypercase/internal/crosscheck/crosscheck.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What a cross-check gives as its tests: two or more, by name or by
//! pattern. A cross-check says that, for every input, the cases of the
//! tests it pairs commit the same files. Nothing here is harness-related.

#[allow(clippy::module_inception)]
mod crosscheck;

pub use crosscheck::*;
