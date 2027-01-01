// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The sheets toy's declarations at step 11, which the step's three
//! packages share: its project, with the codes of its errors and its issue
//! links, its flaws, its corpus types, the sheet with its perturbations and
//! the CSV export, the file morphism from an export to a sheet, the
//! morphisms from a sheet, which write what they make of it, and the maps
//! of a hypercase's outputs to the files they come from, each cell of an import
//! to the lines of the export its field spans among them. Go: the package
//! step11/sheetcorpus.

mod inputs;
mod project;
mod types;

pub use inputs::*;
pub use project::*;
pub use types::*;
