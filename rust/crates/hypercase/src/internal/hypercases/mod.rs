// Ported from github.com/sdboyer/hypercase/internal/cases/cases.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! An archive's hypercases, read from its sections' names as `hypercase strip`
//! reads them: the hypercase a section's name gives, whether the section is part
//! of that hypercase, the sections a hypercase or a variant commits, and the hypercases the
//! archive's gaps mark, which for a `variant/*` gap it reads from the failure
//! files the archive commits. The root-package check reads them the same
//! way, to say which gaps keep strip from removing a section, and so do the
//! corpus checks and the report, to say which gap marks a hypercase. Nothing here
//! is harness-related.

#[allow(clippy::module_inception)]
mod hypercases;

pub use hypercases::*;
