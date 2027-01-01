// Ported from github.com/sdboyer/hypercase/internal/strip/strip.go (b3764b40).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashMap;

use crate::archive::{Archive, InputId, Member, TestId};
use crate::internal::hypercases::{self, Hypercase};

/// Which files [`plan`] removes. The default Selection is every one, but
/// those of hypercases and variants a gap marks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// Limits it to the test's files, at every level: `out/<test>/…` and
    /// `via/<test>/…`, and the same under each `variant/<name>/` and
    /// `perturbation/<name>/`, in a harness directory of the test's
    /// language. The zero TestId is every test.
    pub test: TestId,
    /// Limits it to the files under a perturbation's variant,
    /// `perturbation/<name>/`, in a harness directory of the variant's
    /// language: its in/…, its delete, its declined, and its hypercases' files.
    /// Given with `test`, it limits it to the test's files under that
    /// variant. The base, [`InputId::BASE`], is no limit by perturbation.
    pub perturbation: InputId,
    /// Removes the files of hypercases and variants a gap marks too.
    pub gaps: bool,
}

impl Selection {
    /// Whether the selection selects the file of the member `m`, within its
    /// limits, whether or not it is part of a hypercase a gap marks. Go:
    /// Selects.
    pub fn selects(&self, m: &Member) -> bool {
        if m.hand_written() {
            return false;
        }
        if !self.perturbation.is_base() && *m.input() != self.perturbation {
            return false;
        }
        if !self.test.is_zero() && hypercases::of(m).is_none_or(|c| c.test != self.test) {
            return false;
        }
        true
    }
}

/// A file of an archive's hypercases in a harness directory: a member of the
/// archive's packed file there. Go: File.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Its packed file's slash path from the top of the repository, a slash
    /// and its name.
    pub path: String,
    /// The member it is the file of, as
    /// [`parse_harness_path`](crate::archive::parse_harness_path) gives it
    /// for the language of its harness directory.
    pub member: Member,
    /// Whether a reader of the archive reads it: whether an update of the
    /// package whose harness directory has it still writes it.
    pub read: bool,
}

/// What [`plan`] removes of an archive's files, and the hypercases and variants
/// a gap marks that it leaves. Go: Result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StripResult {
    /// The paths of the files it removes, in the order of the files given.
    pub removed: Vec<String>,
    /// The hypercases and variants a gap marks that it leaves, in the order of
    /// their first files.
    pub gaps: Vec<Gap>,
}

/// A hypercase a gap marks, or a perturbation's variant a gap marks, left in
/// place: one whose files the selection would otherwise remove. Go: Gap.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    /// The input whose hypercase it is, or the variant, and `test` the hypercase's
    /// test, or [`TestId::ZERO`] for a variant.
    pub input: InputId,
    pub test: TestId,
    /// The section of the gap that marks the hypercase: gaps, for the base's
    /// hypercases, a perturbation's variant's and the variant itself, and a
    /// hand-written variant's that a variant/* gap marks, or
    /// `variant/<name>/gaps`, for a hand-written variant's that its own gap
    /// marks.
    pub gaps: String,
    /// The gap's line number in `gaps`.
    pub line: usize,
    /// The paths of the hypercase's files left, in the order of the files
    /// given: its `out/<test>/…` and, for a file morphism, its
    /// `via/<test>/…`; or a variant's `in/…`, `delete` and `declined`.
    pub files: Vec<String>,
}

/// Which of `files`, the files of one archive's hypercases in the harness
/// directories of its corpus root, `sel` removes, and the hypercases and
/// variants a gap marks that it leaves. It writes nothing. `a` is the
/// archive merged with the files that are read, as a run reads it, whose
/// gaps, and the failure files a variant/* gap compares, say which hypercases a
/// gap marks. A file that isn't read is part of no hypercase, so no gap leaves
/// it. Go: Plan.
pub fn plan(a: &Archive, files: &[File], sel: &Selection) -> StripResult {
    let marked = hypercases::marks_of(a);
    let mut r = StripResult::default();
    // Each marked hypercase's index in r.gaps.
    let mut gaps: HashMap<Hypercase, usize> = HashMap::new();
    for f in files {
        if !sel.selects(&f.member) {
            continue;
        }
        if let Some(c) = hypercases::of(&f.member)
            && f.read
            && !sel.gaps
            && let Some(m) = marked.get(&c)
        {
            let i = match gaps.get(&c) {
                Some(&i) => i,
                None => {
                    let i = r.gaps.len();
                    r.gaps.push(Gap {
                        input: m.input.clone(),
                        test: c.test.clone(),
                        gaps: m.gaps.clone(),
                        line: m.line,
                        files: Vec::new(),
                    });
                    gaps.insert(c, i);
                    i
                }
            };
            r.gaps[i].files.push(f.path.clone());
            continue;
        }
        r.removed.push(f.path.clone());
    }
    r
}

#[cfg(test)]
mod strip_test;
