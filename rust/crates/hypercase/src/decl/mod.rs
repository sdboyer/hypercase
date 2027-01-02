// Ported from github.com/sdboyer/hypercase/decl/decl.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The declarations a project makes to hypercase: its [`Project`], its
//! [`Flaw`] and [`Property`] values, its formats ([`Format`]) and their
//! [`Perturbation`]s. The morphisms between types are the crate root's,
//! [`Morphism`](crate::Morphism) and
//! [`FileMorphism`](crate::FileMorphism).
//!
//! The module uses nothing of the test harness, so a project's ordinary
//! code can hold what it declares, and its commands can use the
//! declarations too. Go: `github.com/sdboyer/hypercase/decl`.

#[allow(clippy::module_inception)]
mod decl;
mod erase;

pub use decl::*;
pub use erase::FormatView;
// Snapshot's, once it is ported.
#[allow(unused_imports)]
pub(crate) use erase::new_format_value;
