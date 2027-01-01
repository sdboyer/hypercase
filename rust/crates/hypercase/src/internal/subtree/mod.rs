// Ported from github.com/sdboyer/hypercase/internal/subtree/subtree.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What updates write: the files of each package's harness directory,
//! `testdata/hypercase/<lang>/<harness>/` at the top of its repository, as
//! a run, the report and every other reader take them. A harness directory
//! has the package's registry, `registry.json`, its corpus checks'
//! findings, under `checks/`, and a packed file for each archive it has
//! members of, `<corpus>/<archive>.hypercase`, whose members are what the
//! package's update writes for the archive's hypercases and variants, each named
//! as [`Member::harness_path`](crate::archive::Member::harness_path) names
//! it. A reader merges the members of an archive's packed file in each
//! harness directory it reads with the archive's sections, which people
//! write, into one archive in memory, with the names an archive's grammar
//! gives every section, as [`merge`] does. A message names a member by its
//! packed file's path, a slash and its name, as if the packed file were a
//! directory.

mod pack;
#[allow(clippy::module_inception)]
mod subtree;

pub use pack::*;
pub use subtree::*;
