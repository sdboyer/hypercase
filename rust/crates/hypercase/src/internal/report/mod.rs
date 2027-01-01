// Ported from github.com/sdboyer/hypercase/internal/report/report.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! `hypercase report`: what changed in a corpus root between two git
//! revisions, read from the repository's object store.
//!
//! It reads registries, archives and corpus checks' findings files, never
//! source code, and works from the hypercases' committed outcomes alone: a hypercase
//! exists at a revision when its outcome file does. It shows each corpus check
//! whose findings changed, and each perturbation's variant whose own gap
//! changed, and ranks the changes: changed outcomes first, then hypercases that
//! disappeared, then hypercases whose files changed under the same outcome, then
//! hypercases whose inputs file alone changed, then hypercases that appeared, each with a
//! line diff of its files, what changed in their reverse maps, and the input
//! lines they come from, and the known gap the change closed, where it closed
//! one. It shows the matrix of each corpus at the second revision, each input
//! with the flaws it states, and, for a perturbation's variant, the gap that
//! marks it, each known gap on the hypercase it marks, linked to its issue, and each
//! hypercase as the run judges it, as the view does; the descriptions of what the
//! registries and archives declare; and the problems it found, where it doesn't
//! pick. It writes the report as an HTML page, as plain text, or as Markdown
//! for a comment on a pull or merge request.
//!
//! It also builds the model of `hypercase view`, [`build_view`]: one
//! revision, the working tree or a commit, read through the same loader.

mod describe;
mod findings;
mod html;
mod inputs;
mod links;
mod load;
mod markdown;
mod matrix;
#[allow(clippy::module_inception)]
mod report;
mod text;
mod view;
mod viewchanges;

pub use describe::*;
pub use findings::*;
pub use inputs::*;
pub use links::*;
pub use load::*;
pub use markdown::*;
pub use matrix::*;
pub use report::*;
pub use view::*;
