// Ported from github.com/sdboyer/hypercase/internal/strip/strip.go (b3764b40).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Decides which of an archive's files `hypercase strip` removes: the
//! files updates write for the archive's hypercases, the members of its packed
//! file in each harness directory of the corpus root's packages,
//! `testdata/hypercase/<lang>/<harness>/<corpus>/<archive>.hypercase` at
//! the top of the repository. The command `hypercase strip` is built on it.
//! A person runs it; no update does, and no package's tests run it as
//! [`main`](crate::main) runs them.
//!
//! The files of a hypercase a gap marks, and the in/, delete and declined files
//! of a perturbation's variant a gap marks, are left in place unless the
//! selection says to remove them too. [`plan`] reads which hypercases a gap
//! marks from the archive merged with the files a reader reads, as a run
//! reads the archive, and leaves a file only where a reader reads it: a
//! file no update writes any longer is part of no hypercase.
//!
//! The module uses nothing of the test harness, and the runner uses
//! nothing of it. Go: `github.com/sdboyer/hypercase/internal/strip`.

#[allow(clippy::module_inception)]
mod strip;

pub use strip::*;
