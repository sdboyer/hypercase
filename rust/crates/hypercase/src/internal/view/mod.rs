// Ported from github.com/sdboyer/hypercase/internal/view/model.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The model of hypercase view: one revision of a corpus root, as its
//! registries and archives commit it, in a form that any page or tool can
//! read without the report's loader. The report module builds a [`Model`],
//! the view's page renders one as a static page, and [`Model::find`]
//! answers `hypercase find` from one; a Model's JSON is the whole of what
//! the page reads, but the highlighting of its sections, which the page
//! derives from it.
//!
//! Every field is derived from registries and cases: one revision's, and,
//! for [`Model::changes`], a base revision's as well. Nothing in a Model is
//! written by hand, and nothing in it depends on map iteration order, so
//! one revision gives one Model, and one Model gives the same bytes.
//!
//! The JSON is Go's, key for key: each field's key is its name in
//! camelCase, as Go's tags give it, in the order of the fields. Where Go
//! has a slice that may be nil, which encoding/json writes as `null`, the
//! field is an `Option`, `None` for nil; a `Vec` is a slice no producer
//! leaves nil, written as a list. A field Go tags `omitempty` is left out
//! where it is empty, as [`json::is_empty`](crate::internal::json::is_empty)
//! says. A string that comes from bytes that aren't UTF-8 has U+FFFD for
//! each byte that starts no character, which the JSON writes as the
//! character itself, where Go writes the escape `\ufffd`.

mod changes;
mod find;
mod hypercase;
mod model;
pub mod page;
mod stages;
mod todo;

pub use changes::*;
pub use find::*;
pub use hypercase::*;
pub use model::*;
pub use stages::*;
pub use todo::*;
