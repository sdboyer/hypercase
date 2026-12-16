// Ported from github.com/sdboyer/hypercase/internal/cases/cases.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! An archive's cases, read from its sections' names as `hypercase strip`
//! reads them: the case a section's name gives, whether the section is
//! part of that case, and the cases the archive's gaps lines mark, which
//! for a `variant/*` line it reads from the failure files the archive
//! commits. The root-package check reads them the same way, to say which
//! gaps lines keep strip from removing a section, and so do the corpus
//! checks and the report, to say which line marks a case. Nothing here is
//! harness-related.

#[allow(clippy::module_inception)]
mod cases;

pub use cases::*;
