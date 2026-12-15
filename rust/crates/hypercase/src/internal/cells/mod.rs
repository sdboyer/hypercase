// Ported from github.com/sdboyer/hypercase/internal/cells/cells.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! An archive's cells, read from its sections' names as `hypercase strip`
//! reads them: the cell a section's name gives, whether the section is part
//! of that cell, and the cells the archive's gaps lines mark. The
//! root-package check reads them the same way, to say which gaps lines keep
//! strip from removing a section. Nothing here is harness-related.

#[allow(clippy::module_inception)]
mod cells;

pub use cells::*;
