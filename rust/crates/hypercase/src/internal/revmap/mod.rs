// Ported from github.com/sdboyer/hypercase/internal/revmap/revmap.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A hypercase's inputs file, `out/<test>/<lang>/inputs`: its reverse maps, which
//! give, for each of the hypercase's output files, the archive sections and
//! lines it comes from, or that it depends on all of the hypercase's inputs. The
//! framework writes it with [`format`](fn@format), and tests and the report
//! read it back with [`parse`]. Nothing here is harness-related.
//!
//! The file holds, for each output file, in path order, bytewise, a line
//! holding the file's path, then one line per range, indented two spaces:
//! the range's section alone for the whole section, as `in/sheet/A1`, or
//! the section and its lines, as `in/sheet/A1:1-3`. A file that depends on
//! all of the hypercase's inputs has the one line `  all inputs` in their place,
//! and a file with no ranges is its path line alone. A path or a section
//! that isn't plain is written as a Go string literal, `"like this"`, so
//! that no name an archive holds reads back otherwise: a name is plain when
//! it is printable ASCII, holds no colon, double quote or backslash,
//! neither starts nor ends with a space, doesn't start with a hyphen, which
//! a section's marker line starts with, and isn't `all inputs`.
//!
//! The file names a section without the language of the hypercase that
//! wrote it, as [`written`] writes it: a file of a file morphism's product
//! without the language of the morphism's hypercase, `via/parse/cells/A1` for
//! the section `via/parse/go/cells/A1` in Go's inputs file, and for
//! `via/parse/rust/cells/A1` in Rust's; and a section of a perturbation's
//! variant without the variant's language, `perturbation/looped/in/sheet/A1`
//! for `perturbation/looped/go/in/sheet/A1` in Go's, and for
//! `perturbation/looped/rust/in/sheet/A1` in Rust's. A hypercase reads its own
//! language's product, and the hypercase that makes a perturbation's
//! variant runs its hypercases, so a reader resolves each name in the hypercase's
//! language, as [`File::resolve`] does, and two languages' hypercases that read
//! the same lines write the same inputs file.

#[allow(clippy::module_inception)]
mod revmap;

pub use revmap::*;
