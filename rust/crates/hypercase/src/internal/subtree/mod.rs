// Ported from github.com/sdboyer/hypercase/internal/subtree/subtree.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What updates write: the files of each package's harness directory,
//! `testdata/hypercase/<lang>/<harness>/` at the top of its repository, as
//! a run, the report and every other reader take them. A harness directory
//! has the package's registry, `registry.json`, its corpus checks'
//! findings, under `checks/`, and the files of its cases, under
//! `<corpus>/<archive>/`, laid out as
//! [`Member::harness_path`](crate::archive::Member::harness_path) lays each
//! out. A reader merges the files of an archive's directory in each harness
//! directory it reads with the archive's sections, which people write, into
//! one archive in memory, with the names an archive's grammar gives every
//! section, as [`merge`] does.

#[allow(clippy::module_inception)]
mod subtree;

pub use subtree::*;
