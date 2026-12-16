// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Compile-fail checks that, outside this crate, the guarded types can be
//! made only through their choke points: a value of a corpus type only from
//! a [`CorpusView`](crate::decl::CorpusView) hypercase made, a
//! [`CheckedArchive`](crate::archive::CheckedArchive) only by
//! [`Archive::check`](crate::archive::Archive::check), and a case's failure
//! only by `report`, from the case's notes. Each snippet fails for that one
//! reason.
//!
//! A CorpusView has no public constructor:
//!
//! ```compile_fail,E0451
//! use hypercase::archive::View;
//! use hypercase::decl::CorpusView;
//! let v = CorpusView { view: View::default() };
//! ```
//!
//! nor a Default:
//!
//! ```compile_fail,E0277
//! let v: hypercase::decl::CorpusView = Default::default();
//! ```
//!
//! A CheckedArchive has none either:
//!
//! ```compile_fail,E0451
//! use hypercase::archive::{Archive, CheckedArchive};
//! let c = CheckedArchive { archive: Archive::default() };
//! ```
//!
//! A case's failure, the one way a case's notes fail it, has no public
//! constructor:
//!
//! ```compile_fail,E0451
//! let f = hypercase::CaseFailure { text: String::new() };
//! ```
//!
//! nor a Default:
//!
//! ```compile_fail,E0277
//! let f: hypercase::CaseFailure = Default::default();
//! ```
//!
//! and the harness's tests' constructor, which fails a case with a text no
//! notes give, is in their build alone:
//!
//! ```compile_fail,E0599
//! let f = hypercase::CaseFailure::of_text("script/twice: shout fails");
//! ```
