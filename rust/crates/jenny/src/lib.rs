// Ported from github.com/sdboyer/jenny/doc.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! jenny is a framework for building modular code generators out of small,
//! single-purpose generator funcs, and for writing their output to disk or
//! verifying that output already on disk is up to date.
//!
//! This crate is a port of the Go module github.com/sdboyer/jenny at
//! 6ed1519. Its names are Go's, snake_cased; [Differences from
//! Go](#differences-from-go) lists where it departs from Go's API and
//! behavior.
//!
//! # One jenny, one purpose
//!
//! Code generators tend to become spaghetti. Without a rule for where new
//! output belongs, one generator grows to emit several kinds of file. It
//! sprouts knobs for each new variant and fills up with conditionals that
//! check them, and outputs start reaching into each other's code. jenny is
//! built on one constraint: a jenny maps an input type to a file with a
//! single functional purpose. Types for a resource are one jenny. A list of
//! endpoints that references those types is another, a many-input jenny
//! over the same inputs. A jenny that produces several files is ordinarily
//! an aggregator.
//!
//! Generator funcs don't call each other. Each jenny takes on one
//! responsibility, and jennies are combined through the composition
//! operations below. Anything that operates on another jenny's output,
//! such as adding a header, is itself composed in through those operations.
//! The generator funcs themselves are ordinary Rust, written however you
//! like.
//!
//! The constraint is enforced by the language, not by convention. A jenny's
//! signature is inputs in and files out, and its func never sees what other
//! jennies produce. Where a hand-rolled generator would add a knob and a
//! conditional, a jenny-based one usually adds a jenny. That doesn't
//! guarantee cleanly defined responsibilities, but it tends to produce
//! them.
//!
//! # Generator funcs and jennies
//!
//! A generator func takes one or many inputs and produces one or many files
//! ([`File`]). Any of the four shapes in [`GenFunc`] will do:
//!
//! ```text
//! Fn(&I) -> Result<Option<File>, Error>    // one input, one file
//! Fn(&I) -> Result<Files, Error>           // one input, many files
//! Fn(&[I]) -> Result<Option<File>, Error>  // many inputs, one file
//! Fn(&[I]) -> Result<Files, Error>         // many inputs, many files
//! ```
//!
//! Returning `None` or an empty Files means "nothing to generate for this
//! input". Single-input funcs are called once per input; many-input funcs
//! are called once with all inputs.
//!
//! A File holds its content in one of two kinds: [`Bytes`], made with
//! [`new_file`], or [`Tree`], a value such as a syntax tree, rendered to
//! bytes only when needed.
//!
//! [`Builder::new`] turns a generator func into a [`Jenny`], which is a
//! generator func with a name. Every jenny has the same type regardless of
//! the shape of the func it was made from, so everything that works with
//! jennies is written once and works with all of them. A [`Builder`] fixes
//! the input type, so it's the only place a type argument is written:
//!
//! ```
//! # use jenny::{Error, File, new_file};
//! struct Kind {
//!     name: String,
//! }
//!
//! fn gen_types(k: &Kind) -> Result<Option<File>, Error> {
//!     Ok(Some(new_file(format!("{}.rs", k.name), "", &[]).into()))
//! }
//!
//! let kind = jenny::r#for::<Kind>([]);
//! let types = kind.new("Types", gen_types);
//! # let fl = types.generate(&[Kind { name: "user".into() }]).unwrap();
//! # assert_eq!(fl[0].path(), "user.rs");
//! ```
//!
//! The framework handles what each generator would otherwise repeat: it
//! wraps errors with the jenny's name (and the input's, given
//! [`input_name`]), drops empty outputs, records the jenny's name in each
//! File's [`File::from`], and validates paths and path uniqueness.
//!
//! # Composition
//!
//! [`pipeline`] runs a list of jennies that take the same input type, over
//! the same inputs, into one path namespace. A pipeline is itself a Jenny,
//! so pipelines nest.
//!
//! Methods decorate a single jenny, applied left to right in the order they
//! read:
//!
//! - [`Jenny::prefix`] places its files under a directory.
//! - [`Jenny::map`] passes its files through a [`FileMapper`], e.g. to add a
//!   header. [`bytes_mapper`] and [`tree_mapper`] make FileMappers.
//! - [`Jenny::with`] applies wrappers defined outside this crate.
//!
//! The functions [`prefix`] and [`map`] do the same for a group of jennies.
//!
//! [`Builder::adapt`] runs a pipeline of jennies of one input type from
//! within a pipeline of another, given a func that converts between them.
//! Like a generator func, the adapter func's shape determines how it's
//! called: a single-input adapter converts and runs its pipeline once per
//! input; a many-input adapter converts all inputs and runs its pipeline
//! once. Jennies in an adapted pipeline behave exactly as they would at the
//! top level.
//!
//! ```text
//! let r#gen = jenny::map(header, [
//!     group.new("GroupDocs", gen_group_docs).prefix("docs"),
//!     group.adapt(split_group, [ // Fn(&Group) -> Result<Vec<Type>, Error>
//!         typ.new("Types", gen_types).prefix("types"),
//!         typ.new("TypeIndex", gen_type_index), // Fn(&[Type]) -> Result<Option<File>, Error>
//!     ]),
//! ]);
//! ```
//!
//! [`Builder::prefix_by`] is [`Jenny::prefix`] with a directory that
//! depends on the input. Its func takes one input, so like a single-input
//! adapter, it runs its pipeline once per input, and places that input's
//! files under the directory the func returns for it. Inside an adapted
//! pipeline, it sees the adapted inputs.
//!
//! ```text
//! jenny::map(module_from_dir, [ // a FileMapper: module name from directory
//!     lineage.adapt(schemas_of, [ // Fn(&Lineage) -> Result<Vec<Schema>, Error>
//!         schema.prefix_by(version_dir, [ // Fn(&Schema) -> String, e.g. "v1_0"
//!             schema.new("Types", gen_types), // writes types.rs
//!         ]),
//!     ]),
//! ])
//! ```
//!
//! # Asking what a File holds
//!
//! A [`File`] is opaque. Ask what it holds with [`tree_of`] and
//! [`bytes_of`], and call [`File::render`] for any File's content as bytes.
//!
//! # Output
//!
//! [`Jenny::generate_fs`] runs a jenny and collects its output into an
//! [`FS`], which can [`FS::write`] the files beneath a directory, or
//! [`FS::verify`] that the files beneath a directory match. Generators
//! conventionally do the latter in CI, so that checked-in generated code
//! can't drift from its inputs. [`FS::verify_fs`] checks against any
//! [`Fs`](fs::Fs) instead, and both report each file that drifted as
//! a [`DriftError`]. On wasm, which has no file system, only
//! [`FS::verify_fs`] of the three is built.
//!
//! # Observing a run
//!
//! [`Jenny::generate_with`] runs a jenny as [`Jenny::generate`] does, and
//! tells an observer of each call it makes as the call returns: each
//! generator func, adapter func and [`FileMapper`], with what it was given
//! and what it returned, and each check of jenny's own that fails (see
//! [`Call`]). Generate returns one error that joins the failures it
//! reached; an observer sees each of the same failures on its own, as the
//! func returned it, before jenny labels it. That serves logging and
//! telemetry, and a test framework that judges each generator's result
//! apart from the rest.
//!
//! # Drawing a pipeline
//!
//! [`Jenny::mermaid`] draws a jenny as a Mermaid flowchart, from its
//! declaration alone, without generating anything. The flowchart shows:
//!
//! - the input types, and the type each Adapt converts to
//! - every jenny, and whether it's given one input at a time or all at once
//! - the directory each jenny's files are placed under, and how many files
//!   it makes, in terms of the number of inputs
//! - frames around the jennies a Map or With applies to, and around those
//!   that are run once per input
//!
//! Jenny is the successor to github.com/grafana/codejen.
//!
//! # Differences from Go
//!
//! Rust has no nil, no interface type a nil pointer can satisfy, and no
//! type unions; where Go's jenny guards against nil, or switches on a func's
//! type, Rust's types do the work instead:
//!
//! - A File is never nil, nor a nil pointer. `Option<File>` stands where Go
//!   has a File that may be nil: in what a single-file generator func
//!   returns. A [`Files`] cannot hold a nil, a [`FileMapper`] always returns
//!   a File, and a [`Tree`] always has a render func, so the errors Go
//!   reports for them have no counterpart. Go's IsNil, and the normalizing
//!   of pointers to the values they point to, have none either.
//! - Go's jennylint analyzer, a module of its own that reports nil
//!   comparisons, type switches and type assertions on a File, is not
//!   ported: a Rust File can be none of those things.
//! - The arity of a [`GenFunc`] or an [`AdaptFunc`] is chosen by trait
//!   impls over its `Fn` signature, with a marker from [`shape`]. Go picks
//!   it with a type switch.
//! - Inputs are passed by reference: `&I` to a single-input func, `&[I]` to
//!   a many-input one and to [`Jenny::generate`].
//! - An adapter's As are never dropped: Go drops nil As of a nilable type.
//! - A [`Call`] holds the inputs and As it reports as `&dyn Any`, where Go's
//!   holds `any`, so [`Builder::new`], [`Builder::adapt`] and
//!   [`Builder::prefix_by`] take only `'static` input types, as
//!   [`Any`](std::any::Any) does. A Call borrows them for the observer's
//!   call alone, where Go's may be kept. Its Files are copies, which nothing
//!   the run does later changes; Go's share their content with the run.
//! - [`Jenny::generate_with`] takes an observer, and [`Jenny::generate`] is
//!   the run without one: Go's GenerateWith takes a nil observer for that.
//! - A Jenny captures what its funcs borrow for `'a`. Go's zero Jenny is
//!   [`Jenny::default`], which [`Jenny::is_zero`] tells from every other
//!   Jenny, where Go's callers use `reflect.Value.IsZero`.
//! - Variadic arguments are slices or iterators, and Go's Option type is
//!   [`BuilderOption`].
//! - Go's Generate, Write and Verify take a context, and Write and Verify
//!   work on up to twelve files at once. Here nothing takes a context, and
//!   [`FS::write`] and [`FS::verify_fs`] work on one file at a time in path
//!   order, so that they stop at, and report, the first file in path order
//!   that fails, where Go reports the first to fail in time.
//! - [`FS`] is for one thread: Go's has mutexes. Adding to it takes
//!   `&mut self`, so an FS can't be merged into itself, and the subtree that
//!   [`FS::sub`] returns borrows it, where Go's observes later additions.
//!   Its [`Fs`](fs::Fs) implementation has no Open.
//! - [`DriftError::diff`] is a line diff of this crate's own, where Go's is
//!   go-cmp's Diff, which is deliberately unstable.
//! - Go reports the paths that [`Files::validate`] finds shared in the
//!   random order of a map; here they are in the order of their first
//!   File.
//! - A [`Tree`]'s type is named `jenny::Tree<T>`, with T as
//!   [`std::any::type_name`] gives it, where Go prints its reflect.Type.
//! - [`Jenny::mermaid`] names a type as [`std::any::type_name`] gives it,
//!   without module paths, and a func by the path of its fn item's type.
//!   It places a func that isn't a fn item, such as a closure or a fn
//!   pointer, at the call it was given to, through `#[track_caller]`. Go
//!   names and places every func through its runtime, at the func's
//!   declaration.
//! - Go's DiagramDocs, which makes Mermaid read the Go source of the
//!   packages a pipeline's types and funcs come from, for tooltips and for
//!   the expressions given to Map, has no counterpart, and neither has the
//!   error Go's Mermaid returns, which only DiagramDocs causes.

mod adapt;
mod choke_points;
mod describe;
mod error;
mod file;
pub mod fs;
mod fs_iofs;
mod fs_verify;
mod iofs;
mod jenny;
mod mermaid;
mod observe;
mod paths;
mod pipeline;
mod prefixby;
pub mod quote;
pub mod shape;
mod tree;

pub use adapt::AdaptFunc;
pub use error::Error;
pub use file::{Bytes, File, Files, bytes_of, r#move, new_file, tree_of};
pub use fs::{FS, FileMapper, bytes_mapper, new_fs};
pub use fs_verify::DriftError;
pub use jenny::{Builder, BuilderOption, GenFunc, Jenny, NamedJenny, r#for, input_name};
pub use observe::{Call, Kind};
pub use pipeline::{map, pipeline, prefix};
pub use tree::{Tree, new_tree, tree_mapper};
