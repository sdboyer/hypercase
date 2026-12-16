// Ported from github.com/sdboyer/hypercase/internal/registry/registry.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A package's registry, `testdata/hypercase.json` in the package's
//! directory: everything the package registers with hypercase, each with
//! its description. Tools read a registry instead of parsing source.
//!
//! Nothing here is harness-related, so a command reads registries the same
//! way a test does.

#[allow(clippy::module_inception)]
mod registry;

pub use registry::*;
