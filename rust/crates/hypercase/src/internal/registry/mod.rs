// Ported from github.com/sdboyer/hypercase/internal/registry/registry.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A harness's registry: everything the harness registers with hypercase,
//! each with its description. It lives under the harness's corpus root, at
//! `testdata/hypercase/<lang>/<harness>.json`, named by the harness's path
//! from there, so the readers of a corpus root's registries read one
//! directory. Tools read a registry instead of parsing source.
//!
//! Nothing here is harness-related, so a command reads registries the same
//! way a test does. A corpus root's registries are read as a [`Set`], and
//! merged once, as a [`Declared`].

mod declared;
#[allow(clippy::module_inception)]
mod registry;

pub use declared::*;
pub use registry::*;
