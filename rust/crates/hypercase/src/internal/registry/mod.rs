// Ported from github.com/sdboyer/hypercase/internal/registry/registry.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A package's registry: everything the package registers with hypercase,
//! each with its description, and its corpus root. It lives at the top of
//! the package's repository, at `registry.json` in the package's harness
//! directory, `testdata/hypercase/<lang>/<dir>/`, named by the package's
//! path from there, each `/` written `~`, or `~` for the package at the
//! top, so a package's registry is one file whatever corpus root it names,
//! and the readers of every corpus root of the repository read one
//! directory, `testdata/hypercase/`. Tools read a registry instead of
//! parsing source.
//!
//! Nothing here is harness-related, so a command reads registries the same
//! way a test does. A corpus root's registries are read as a [`Set`], and
//! merged once, as a [`Declared`].

mod declared;
#[allow(clippy::module_inception)]
mod registry;

pub use declared::*;
pub use registry::*;
