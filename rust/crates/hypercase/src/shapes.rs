// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Compile-fail checks of the registrations Go refuses by their shape, as
//! the package initializes, and that don't compile here. The doctests of
//! [`Registration`](crate::Registration), [`Used`](crate::Used),
//! [`Suite`](crate::Suite), [`RawSuite`](crate::RawSuite),
//! [`Classifier`](crate::Classifier), [`Name`](crate::archive::Name),
//! [`Converter`](crate::Converter), [`FileConverter`](crate::FileConverter)
//! and [`T`](crate::T) show the others. Each snippet fails for that one
//! reason.
//!
//! Go's Register refuses a perturbation, "Register was given the perturbation
//! t":
//!
//! ```compile_fail,E0277
//! # use hypercase::archive::{Name, View};
//! # use hypercase::decl::{CorpusType, CorpusView, Perturbation};
//! # use hypercase::Registration;
//! # struct Sheet(CorpusView);
//! # impl CorpusType for Sheet {
//! #     fn from_view(view: CorpusView) -> Sheet { Sheet(view) }
//! #     fn view(&self) -> &View { self.0.view() }
//! # }
//! let t: Perturbation<Sheet> = Perturbation {
//!     name: Name::new("t"),
//!     description: "Changes it.".to_owned(),
//!     gives: Vec::new(),
//!     keeps: Vec::new(),
//!     probe: None,
//!     jenny: Default::default(),
//! };
//! Registration::new().register([t.into()]);
//! ```
//!
//! a converter, "Register was given the converter parse. Pass it to
//! hypercase.Own, in the package that owns its test, or to hypercase.Use,
//! in a package that only reads its product.":
//!
//! ```compile_fail,E0277
//! # use std::sync::Arc;
//! # use hypercase::archive::Name;
//! # use hypercase::{Converter, Registration};
//! let parse: Converter<String, usize> = Converter {
//!     name: Name::new("parse"),
//!     description: "Counts.".to_owned(),
//!     outputs: Vec::new(),
//!     run: Arc::new(|_, input: &String| Ok(input.len())),
//! };
//! Registration::new().register([parse.into()]);
//! ```
//!
//! and anything else, "Register was given a string, which is nothing
//! hypercase registers":
//!
//! ```compile_fail,E0277
//! # use hypercase::Registration;
//! Registration::new().register(["echo".to_owned().into()]);
//! ```
//!
//! Go's Own refuses anything but a test, a perturbation or a check:
//!
//! ```compile_fail,E0277
//! # use hypercase::own;
//! own(["echo".to_owned().into()]);
//! ```
//!
//! Go's Use refuses a perturbation, "hypercase.Use was given the perturbation
//! t", and anything but a converter:
//!
//! ```compile_fail,E0277
//! # use hypercase::archive::{Name, View};
//! # use hypercase::decl::{CorpusType, CorpusView, Perturbation};
//! # use hypercase::r#use;
//! # struct Sheet(CorpusView);
//! # impl CorpusType for Sheet {
//! #     fn from_view(view: CorpusView) -> Sheet { Sheet(view) }
//! #     fn view(&self) -> &View { self.0.view() }
//! # }
//! let t: Perturbation<Sheet> = Perturbation {
//!     name: Name::new("t"),
//!     description: "Changes it.".to_owned(),
//!     gives: Vec::new(),
//!     keeps: Vec::new(),
//!     probe: None,
//!     jenny: Default::default(),
//! };
//! r#use([t.into()]);
//! ```
//!
//! ```compile_fail,E0277
//! # use hypercase::r#use;
//! r#use(["echo".to_owned().into()]);
//! ```
//!
//! Go's Register refuses a corpus check with no Run, "the corpus check
//! tidy has no Run":
//!
//! ```compile_fail,E0063
//! # use hypercase::archive::Name;
//! # use hypercase::Check;
//! let tidy = Check {
//!     name: Name::new("tidy"),
//!     description: "Asserts.".to_owned(),
//! };
//! ```
//!
//! a hypothesis that names no property, "the hypothesis circular-stated
//! names no property":
//!
//! ```compile_fail,E0063
//! # use hypercase::archive::Name;
//! # use hypercase::Hypothesis;
//! let stated = Hypothesis {
//!     name: Name::new("circular-stated"),
//!     description: "Claims.".to_owned(),
//!     predicate: None,
//!     predictions: Vec::new(),
//! };
//! ```
//!
//! a predicate with no Classify, "the hypothesis circular-stated's
//! predicate has no Classify":
//!
//! ```compile_fail,E0063
//! # use hypercase::Predicate;
//! let p: Predicate<String> = Predicate {
//!     description: "Classifies nothing.".to_owned(),
//! };
//! ```
//!
//! and an output declaration whose Inputs is none of the three Go names,
//! as arithmetic on them makes, "with an Inputs that is none of
//! decl.InputsFunc, decl.AllInputs and decl.FromPositions":
//!
//! ```compile_fail,E0369
//! # use hypercase::decl::Inputs;
//! let other = Inputs::All + 2;
//! ```
//!
//! A converter that returns neither a product nor an error, which Go fails
//! at run time, "returned no product and no error", has no way to: its run
//! returns its product, or an error:
//!
//! ```compile_fail,E0308
//! # use std::sync::Arc;
//! # use hypercase::archive::Name;
//! # use hypercase::Converter;
//! let parse: Converter<String, Vec<String>> = Converter {
//!     name: Name::new("parse"),
//!     description: "Splits.".to_owned(),
//!     outputs: Vec::new(),
//!     run: Arc::new(|_, _| Ok(None)),
//! };
//! ```
//!
//! A predicate that gives no polarity, which Go fails at run time, "gave
//! Polarity(0), which is no polarity", has no way to: a Polarity is one of
//! its enum's three variants, and no arithmetic makes another:
//!
//! ```compile_fail,E0369
//! # use hypercase::Polarity;
//! let none = Polarity::P + 1;
//! ```
//!
//! A range of a case's input view has no negative line, which Go fails at
//! run time, "its Start, -1, or its End, 2, is negative":
//!
//! ```compile_fail,E0600
//! # use hypercase::decl::Range;
//! let r = Range { path: "sheet/A1".to_owned(), start: -1, end: 2 };
//! ```
