// Ported from github.com/sdboyer/hypercase/decl/decl.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The declarations a project makes to hypercase: its [`Project`], its
//! [`Flaw`] and [`Property`] values, its corpus types ([`Type`]) and their
//! [`Perturbation`]s. The converters between types are the crate root's,
//! [`Converter`](crate::Converter) and
//! [`FileConverter`](crate::FileConverter).
//!
//! The module uses nothing of the test harness, so a project's ordinary
//! code can hold what it declares, and its commands can use the
//! declarations too. Go: `github.com/sdboyer/hypercase/decl`.

#[allow(clippy::module_inception)]
mod decl;
mod erase;

pub use decl::*;
pub use erase::CorpusView;
// Snapshot's, once it is ported.
#[allow(unused_imports)]
pub(crate) use erase::new_corpus;
