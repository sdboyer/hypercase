// Ported from github.com/sdboyer/hypercase/closings_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What a claim's check observes of the runs, [`Updated`], and what it
//! gives, a [`Verdict`], which only an `Updated` makes.
//!
//! Go's TestClaimChecks reads each check's source with the type checker,
//! and fails a check that observes nothing the runs did: one that takes no
//! selector, index or method call on its second argument, or on an alias
//! of it, and passes it to no function that does. Here a check is a
//! [`Check`], and the only way to the `Verdict` it returns is a method of
//! the `Updated` it is given: no code outside this module builds a
//! `Verdict` or an `Updated`, so a check that never calls a method on its
//! second argument, or passes it to a function that does, has nothing to
//! return. The claim checks live in [`crate::claim_checks`], outside
//! [`crate::closings`], which alone builds an `Updated` and reads a
//! verdict's message.
//!
//! A check can't make its verdict itself:
//!
//! ```compile_fail,E0423
//! use hypercase_selftest::closings::NoteCheck;
//! use hypercase_selftest::closings::observe::{Updated, Verdict};
//!
//! fn check(_c: &NoteCheck<'_>, _u: &Updated) -> Verdict {
//!     Verdict(String::new())
//! }
//! ```
//!
//! nor take one that has no source:
//!
//! ```compile_fail,E0599
//! use hypercase_selftest::closings::NoteCheck;
//! use hypercase_selftest::closings::observe::{Updated, Verdict};
//!
//! fn check(_c: &NoteCheck<'_>, _u: &Updated) -> Verdict {
//!     Verdict::default()
//! }
//! ```
//!
//! nor make an `Updated` of its own to make one with:
//!
//! ```compile_fail,E0451
//! use hypercase_selftest::closings::NoteCheck;
//! use hypercase_selftest::closings::observe::{Updated, Verdict};
//!
//! fn check(_c: &NoteCheck<'_>, u: &Updated) -> Verdict {
//!     let mine = Updated { ..u.clone() };
//!     mine.holds()
//! }
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use hypercase::testkit::Observed;

use super::{CaseKey, ConverterKey, Indexed, NoteCheck};

/// A claim's check: what is wrong with the claim, by what the runs did,
/// or that it holds. Go: claimCheck's check, whose unobserved has no
/// counterpart: no check of Go's sets it, and a check that observes
/// nothing the runs did has no verdict to give.
pub type Check = fn(&NoteCheck<'_>, &Updated) -> Verdict;

/// What a claim's check finds: what is wrong, or "" where the claim holds.
/// Only an [`Updated`] makes one.
#[derive(Debug)]
pub struct Verdict(String);

impl Verdict {
    /// What is wrong, or "".
    pub(in crate::closings) fn message(self) -> String {
        self.0
    }
}

/// What the runs did, which a claim's check observes: every case's record
/// in the update, and the note's case's, the archive after it, the
/// converters whose functions it ran, the perturbations the registries it
/// wrote record a package owns, and each case's record in the normal run
/// after it, where the scenario runs one; and of the normal run before it,
/// each case's record and the converters whose functions it ran, in its
/// staging of an input as its update stages it too. Go: updated.
///
/// Its private field keeps code outside this module from building one:
/// `#[non_exhaustive]` would bind other crates alone, and the claim checks
/// are this crate's.
#[allow(clippy::manual_non_exhaustive)]
#[derive(Clone, Debug)]
pub struct Updated {
    pub case: Observed,
    pub cases: BTreeMap<CaseKey, Observed>,
    pub after: Rc<Indexed>,
    pub converters: BTreeSet<ConverterKey>,
    pub owners: BTreeSet<String>,
    pub post: BTreeMap<CaseKey, Observed>,
    pub normal: BTreeMap<CaseKey, Observed>,
    pub normal_converters: BTreeSet<ConverterKey>,
    /// Keeps code outside this module from building one.
    seal: (),
}

impl Updated {
    /// What the runs of a case did, with no note's case.
    pub(in crate::closings) fn new(
        after: Rc<Indexed>,
        owners: BTreeSet<String>,
        cases: BTreeMap<CaseKey, Observed>,
        converters: BTreeSet<ConverterKey>,
        normal: BTreeMap<CaseKey, Observed>,
        normal_converters: BTreeSet<ConverterKey>,
    ) -> Updated {
        Updated {
            case: Observed::default(),
            cases,
            after,
            converters,
            owners,
            post: BTreeMap::new(),
            normal,
            normal_converters,
            seal: (),
        }
    }

    /// The verdict that the claim holds.
    pub fn holds(&self) -> Verdict {
        Verdict(String::new())
    }

    /// The verdict `msg`: what is wrong, or "" where the claim holds.
    pub fn verdict(&self, msg: String) -> Verdict {
        let () = self.seal;
        Verdict(msg)
    }
}
