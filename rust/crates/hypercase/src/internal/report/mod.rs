// Ported from github.com/sdboyer/hypercase/internal/report/report.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! `hypercase report`: what changed in a corpus root between two git
//! revisions, read from the repository's object store.
//!
//! It reads registries, archives and corpus checks' findings files, never
//! source code, and works from the cells' committed outcomes alone: a cell
//! exists at a revision when its outcome file does. It shows each corpus
//! check whose findings changed, and ranks the changes: changed outcomes
//! first, then cells that appeared, then cells that disappeared, then cells
//! whose files changed under the same outcome, then cells whose inputs file
//! alone changed, each with a line diff of its files, what changed in their
//! reverse maps, and the input lines they come from. It shows the matrix of
//! each corpus at the second revision, each case with the properties it
//! states and each known gap on the cell it marks, linked to its issue; the
//! descriptions of what the registries and archives declare; and the
//! problems it found, where it doesn't pick.

mod describe;
mod findings;
mod html;
mod inputs;
mod links;
mod load;
mod matrix;
#[allow(clippy::module_inception)]
mod report;
mod text;

pub use describe::*;
pub use findings::*;
pub use inputs::*;
pub use links::*;
pub use load::*;
pub use matrix::*;
pub use report::*;
