// Ported from github.com/sdboyer/hypercase/strip/strip.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, HashMap, HashSet};

use jenny::quote::quote;

use crate::archive::{
    Archive, CheckedArchive, InputId, InputKind, Member, NAME_RULE, PERTURBATION, TestId,
    hand_written, modify, parse_member, valid_name,
};
use crate::internal::cases::{self, Case};
use crate::internal::{root, walk};

/// Which update-written sections [`archive`] removes. The default Selection
/// is every one, but those of cases and variants a gap marks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// Limits it to the test's sections, in its language, at every level:
    /// `out/<test>/<lang>/…` and `via/<test>/<lang>/…`, and the same under
    /// each `variant/<name>/` and `perturbation/<name>/<lang>/`. The zero
    /// TestId is every test.
    pub test: TestId,
    /// Limits it to the sections under a perturbation's variant,
    /// `perturbation/<name>/<lang>/`: its in/…, its delete, its declined,
    /// and its cases' sections. Given with `test`, it limits it to the
    /// test's sections under that variant. The base, [`InputId::BASE`], is
    /// no limit by perturbation.
    pub perturbation: InputId,
    /// Strips the sections of cases and variants a gap marks too.
    pub gaps: bool,
    /// Of the tests over the archive's corpus that the caller knows, in
    /// each language, which are file converters: true for a file converter,
    /// false for any other test. A `via/<test>/<lang>/…` section is a file
    /// converter's product, part of the converter's case, and of no other
    /// test's. So a case a gap marks keeps its `via/<test>/<lang>/…` unless
    /// file_converters gives its test false, and then that section is
    /// removed like one of no case. A test file_converters doesn't name may
    /// be a file converter, so its case keeps its `via/<test>/<lang>/…` when
    /// a gap marks it. `None` knows no test.
    pub file_converters: Option<BTreeMap<TestId, bool>>,
}

impl Selection {
    /// Whether the selection selects the named section: an update-written
    /// one within its limits, whether or not it is part of a case a gap marks.
    pub fn selects(&self, section: &str) -> bool {
        parse_member(section).is_ok_and(|m| selected(&m, self))
    }

    /// A selection whose test has a name or a language that breaks the
    /// naming rule, or whose perturbation limit is no perturbation's
    /// variant.
    fn check(&self) -> Result<(), jenny::Error> {
        if !self.test.is_zero() && !self.test.valid() {
            return Err(jenny::Error::new(format!(
                "the test {} is no test, which is a test's name and the language of the hypercase that runs it, <name>/<lang>, each {NAME_RULE}. Give a test",
                quote(&self.test.to_string())
            )));
        }
        let p = &self.perturbation;
        if !p.is_base()
            && (p.kind() != Some(InputKind::Perturbation)
                || !valid_name(p.name())
                || !valid_name(p.lang()))
        {
            return Err(jenny::Error::new(format!(
                "the input {} is no perturbation's variant, which is the perturbation's name and the language of the hypercase that made it, {PERTURBATION}/<name>/<lang>, each {NAME_RULE}. Give a perturbation's variant",
                quote(&p.to_string())
            )));
        }
        Ok(())
    }
}

/// What [`archive`] did to one archive: the sections it removed, and the
/// cases and variants a gap marks that it left. Go: Result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StripResult {
    /// The sections removed, in archive order.
    pub removed: Vec<String>,
    /// The cases and variants a gap marks that it left in place, in the
    /// order of their first sections.
    pub gaps: Vec<Gap>,
}

/// A case a gap marks, or a perturbation's variant a gap marks, left in
/// place: one whose sections the selection would otherwise remove.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    /// The input whose case it is, or the variant, and `test` the case's
    /// test, or [`TestId::ZERO`] for a variant.
    pub input: InputId,
    pub test: TestId,
    /// The section of the gap that marks the case: gaps, for the base's
    /// cases, a perturbation's variant's and the variant itself, and a
    /// hand-written variant's that a variant/* gap marks, or
    /// `variant/<name>/gaps`, for a hand-written variant's that its own gap
    /// marks.
    pub gaps: String,
    /// The gap's line number in `gaps`.
    pub line: usize,
    /// The case's sections left, in archive order: its
    /// `out/<test>/<lang>/…`, and its `via/<test>/<lang>/…` unless the
    /// selection's file_converters says the test is no file converter; or a
    /// variant's `in/…`, `delete` and `declined`.
    pub sections: Vec<String>,
}

/// What [`archive`] removes from `a`, and the cases and variants a gap
/// marks that it leaves. It writes nothing. It takes an archive whose form passed the
/// check, the one kind `archive` strips.
pub fn plan(a: &CheckedArchive, sel: &Selection) -> StripResult {
    let marked = cases::marks(a);
    let no_converters = BTreeMap::new();
    let converters = sel.file_converters.as_ref().unwrap_or(&no_converters);
    let mut r = StripResult::default();
    // Each marked case's index in r.gaps.
    let mut gaps: HashMap<Case, usize> = HashMap::new();
    for s in &a.archive().sections {
        let Ok(member) = parse_member(&s.name) else {
            continue;
        };
        if !selected(&member, sel) {
            continue;
        }
        if let Some(c) = cases::of(&member)
            && !sel.gaps
            && cases::part(&member, converters)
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
                        sections: Vec::new(),
                    });
                    gaps.insert(c, i);
                    i
                }
            };
            r.gaps[i].sections.push(s.name.clone());
            continue;
        }
        r.removed.push(s.name.clone());
    }
    r
}

/// Whether `sel` selects a section, by its member: an update-written one,
/// within the selection's limits.
fn selected(m: &Member, sel: &Selection) -> bool {
    if m.hand_written() {
        return false;
    }
    if !sel.perturbation.is_base() && *m.input() != sel.perturbation {
        return false;
    }
    if !sel.test.is_zero() && !cases::of(m).is_some_and(|c| c.test == sel.test) {
        return false;
    }
    true
}

/// Removes from the archive at `path` every update-written section `sel`
/// selects, under the corpus root's lock, and returns what it removed and the
/// cases and variants a gap marks that it left. It takes the lock, reads the archive, writes
/// what is left to a temp file in the archive's directory, through the archive
/// module's read-back check, renames it over the archive, and only then
/// releases the lock. The sections left keep their bytes and their order. An
/// archive with nothing to remove isn't rewritten.
///
/// It refuses, and writes nothing to, a path that isn't an archive of the
/// corpus root (see [`check_path`]), and an archive with problems of form,
/// which no update writes. A write that fails leaves the archive as it
/// was, and removes its temp file. Go: Archive.
pub fn archive(root: &str, path: &str, sel: &Selection) -> Result<StripResult, jenny::Error> {
    sel.check()?;
    check_path(root, path)?;
    let mut r = StripResult::default();
    let mut refused: Option<jenny::Error> = None;
    let res = modify(&lock_path(root), path, |a, _| {
        let checked = match checked_form(a) {
            Ok(checked) => checked,
            Err(err) => {
                refused = Some(err.clone());
                return Err(err);
            }
        };
        r = plan(&checked, sel);
        if r.removed.is_empty() {
            return Ok(None);
        }
        Ok(Some(without(a, &r.removed)))
    });
    if let Err(err) = res {
        return Err(failed(err, refused.as_ref()));
    }
    Ok(r)
}

/// An error of [`modify`], worded: a refusal as it is, and anything else as
/// a failure that left the archive as it was.
fn failed(err: jenny::Error, refused: Option<&jenny::Error>) -> jenny::Error {
    if refused.is_some_and(|r| err.same(r)) {
        return err;
    }
    jenny::Error::wrap(
        format!("stripping it failed, and the archive is as it was: {err}. Fix what failed"),
        err,
    )
}

/// Removes the named sections from the archive at `path`, under the corpus
/// root's lock, as [`archive`] writes. Each must be update-written by
/// name: a hand-written name, one the archive lacks, and one named twice
/// are each refused, naming it, and nothing is written. A section of a
/// case a gap marks is removed like any other, since naming it is
/// the choice. Like
/// `archive`, it refuses a path that isn't an archive of the corpus root,
/// and an archive with problems of form.
pub fn remove(root: &str, path: &str, names: &[String]) -> Result<(), jenny::Error> {
    check_path(root, path)?;
    if names.is_empty() {
        return Ok(());
    }
    let mut refused: Option<jenny::Error> = None;
    let res = modify(&lock_path(root), path, |a, _| {
        if let Err(err) = check_form(a) {
            refused = Some(err.clone());
            return Err(err);
        }
        let have: HashSet<&str> = a.sections.iter().map(|s| s.name.as_str()).collect();
        let mut why = Vec::new();
        let mut seen = HashSet::new();
        for n in names {
            if seen.contains(n.as_str()) {
                why.push(format!("{n} is named twice"));
            } else if hand_written(n) {
                why.push(format!(
                    "{n} is hand-written, and only update-written sections are removed"
                ));
            } else if !have.contains(n.as_str()) {
                why.push(format!("the archive has no section {n}"));
            }
            seen.insert(n.as_str());
        }
        if !why.is_empty() {
            let err = jenny::Error::new(format!(
                "{}. Nothing was removed: name each update-written section to remove once",
                why.join("; ")
            ));
            refused = Some(err.clone());
            return Err(err);
        }
        Ok(Some(without(a, names)))
    });
    res.map_err(|err| failed(err, refused.as_ref()))
}

/// The archive less the named sections, the rest in their order.
fn without(a: &Archive, names: &[String]) -> Archive {
    let gone: HashSet<&str> = names.iter().map(String::as_str).collect();
    Archive {
        comment: a.comment.clone(),
        sections: a
            .sections
            .iter()
            .filter(|s| !gone.contains(s.name.as_str()))
            .cloned()
            .collect(),
    }
}

/// Why [`archive`] and [`remove`] refuse an archive for its form, if they
/// do: an archive with problems of form, none of whose cases run, so that
/// no update writes it, and no strip does either.
pub fn check_form(a: &Archive) -> Result<(), jenny::Error> {
    checked_form(a).map(|_| ())
}

/// The archive, checked, or why [`check_form`] refuses it. Go: CheckForm,
/// whose Plan takes the archive it checked as it is.
fn checked_form(a: &Archive) -> Result<CheckedArchive, jenny::Error> {
    a.check().map_err(|ps| {
        let lines: Vec<String> = ps.iter().map(ToString::to_string).collect();
        jenny::Error::new(format!(
            "the archive has problems of form, so no update writes it: {}. Fix the archive by hand",
            lines.join("; ")
        ))
    })
}

/// The corpus root's lock file, which every update under the root takes
/// around each read-modify-write of an archive.
fn lock_path(dir: &str) -> String {
    root::lock_in(dir)
}

/// Why `path` is no archive of the corpus root, if it isn't one: a file of
/// a corpus's directory, `testdata/<corpus>/<archive>.txtar` under the root,
/// where the corpus's directory is not testdata/checks/, the corpus checks'
/// findings, and each name follows the naming rule. Only such an archive's
/// cases run, so only it is one an update writes.
pub fn check_path(root: &str, path: &str) -> Result<(), jenny::Error> {
    walk::check_path(root, path)
}

#[cfg(test)]
mod lock_test;
#[cfg(test)]
mod strip_test;
