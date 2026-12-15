// Ported from github.com/sdboyer/hypercase/internal/diff/diff.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Line diffs for hypercase's failure messages and its report. A diff reads
//! the same in every process: nothing in it depends on the clock, map order
//! or a random choice.

#[allow(clippy::module_inception)]
mod diff;

pub use diff::*;
