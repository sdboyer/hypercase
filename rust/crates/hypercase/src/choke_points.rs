// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Compile-fail checks that, outside this crate, the guarded types can be
//! made only through their choke points: a value of a format's type only from
//! a [`FormatView`](crate::decl::FormatView) hypercase made, a
//! [`CheckedArchive`](crate::archive::CheckedArchive) only by
//! [`Archive::check`](crate::archive::Archive::check), and a hypercase's failure
//! only by `report`, from the hypercase's notes. Each snippet fails for that one
//! reason.
//!
//! A FormatView has no public constructor:
//!
//! ```compile_fail,E0451
//! use hypercase::archive::View;
//! use hypercase::decl::FormatView;
//! let v = FormatView { view: View::default() };
//! ```
//!
//! nor a Default:
//!
//! ```compile_fail,E0277
//! let v: hypercase::decl::FormatView = Default::default();
//! ```
//!
//! A CheckedArchive has none either:
//!
//! ```compile_fail,E0451
//! use hypercase::archive::{Archive, CheckedArchive};
//! let c = CheckedArchive { archive: Archive::default() };
//! ```
//!
//! A hypercase's failure, the one way a hypercase's notes fail it, has no public
//! constructor:
//!
//! ```compile_fail,E0451
//! let f = hypercase::HypercaseFailure { text: String::new() };
//! ```
//!
//! nor a Default:
//!
//! ```compile_fail,E0277
//! let f: hypercase::HypercaseFailure = Default::default();
//! ```
//!
//! and the harness's tests' constructor, which fails a hypercase with a text no
//! notes give, is in their build alone:
//!
//! ```compile_fail,E0599
//! let f = hypercase::HypercaseFailure::of_text("script/twice: shout fails");
//! ```
