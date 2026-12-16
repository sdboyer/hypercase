// Ported from github.com/sdboyer/hypercase/internal/erase/erase.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The type-erased forms of decl's generic declarations.
//! [`decl`](crate::decl) builds them, and the runner reads them, so decl's
//! declarations need no public method for the framework.

#[allow(clippy::module_inception)]
mod erase;

pub(crate) use erase::*;
