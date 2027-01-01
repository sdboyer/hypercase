// Ported from github.com/sdboyer/hypercase/internal/view/find.go (1b132d7c).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::sync::LazyLock;

use regex::Regex;
use regex_syntax::hir::{ClassUnicode, ClassUnicodeRange};
use serde::{Deserialize, Serialize};

use super::{Hypercase, Model, PERTURBATION_VARIANT, Problem, Segment, Stated, Text, plain_text};
use crate::archive::InputId;
use crate::internal::json;

#[cfg(test)]
mod find_test;

/// What `hypercase find` asks a model for. Each of its fields that is empty
/// asks nothing. A field with more than one member asks for any of them,
/// and the fields together ask for all of what they ask. Go: Query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// Error codes, which a hypercase's outcome records.
    pub codes: Vec<String>,
    /// Issues, each as a text names it: by its link's text or URL, or by
    /// what the text says.
    pub issues: Vec<String>,
    /// Tests, by their names, as `evaluate/go`.
    pub tests: Vec<String>,
    /// Words that a gap's or an input's texts have, as [`Model::find`]
    /// says.
    pub words: Vec<String>,
}

/// What a model has that a query asks for: the gaps, then the inputs, each
/// in the model's order, and the model's problems, whatever the query,
/// since a gap the loader can't place is among them. Go: Found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Found {
    /// The model's corpus root.
    pub root: String,
    pub gaps: Vec<FoundGap>,
    pub inputs: Vec<FoundInput>,
    pub problems: Vec<Problem>,
}

/// A gap, by the address it marks: a known gap, where the run runs the
/// hypercase and judges it failed, or any other address a gap marks; or by
/// the perturbation's variant it marks. Go: FoundGap.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FoundGap {
    /// The hypercase's address, `input` its row's input and `test` its test's
    /// name; or, for a gap that marks a variant, the variant's address, its
    /// row's input, and "".
    pub address: String,
    pub input: String,
    pub test: String,
    /// The path of the archive whose gaps section has the line.
    pub archive: String,
    /// The hypercase's outcome on one line, or empty where the hypercase has none,
    /// and `codes` the codes it records.
    pub outcome: String,
    pub codes: Vec<String>,
    /// The gap's text, and `issues` the links it makes, each once, in the
    /// order the text makes them first.
    pub gap: String,
    pub issues: Vec<Segment>,
    /// The line is the base's `variant/*` line.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub shared: bool,
    /// The line marks a perturbation's variant itself, which has no
    /// outcome.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub variant: bool,
    /// As [`Hypercase`]'s fields: the hypercase is a known gap; the run fails it as
    /// it is committed; its test passed, a closed gap; or it ran nothing, a
    /// misplaced gap, which the run refuses. A gap on a hypercase with no
    /// outcome has none of them. A gap that marks a variant is a known gap,
    /// or closed, as its row's `gap_closed` says, which the run fails, or
    /// `unrecorded`, as its row's `gap_unrecorded` says.
    pub known_gap: bool,
    pub fails: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub closed: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub misplaced: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub unrecorded: bool,
}

/// An input: an archive's base, or one of its variants. Go: FoundInput.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FoundInput {
    /// Its name, as [`Row::input`](super::Row::input) gives it, `archive`
    /// its archive's path, and `kind` its kind, [`BASE`](super::BASE),
    /// [`HAND_VARIANT`](super::HAND_VARIANT) or [`PERTURBATION_VARIANT`].
    pub input: String,
    pub archive: String,
    pub kind: String,
    /// Its description, or, for a perturbation's variant, its
    /// perturbation's, where a registry lists the perturbation. `issues`
    /// are the links the description makes, each once, in the order it
    /// makes them first.
    pub description: String,
    pub issues: Vec<Segment>,
    /// The flaws it states.
    pub flaws: Vec<Stated>,
    /// Its hypercases that the query's tests and codes ask for, where it asks
    /// for either, and otherwise none.
    pub hypercases: Vec<FoundHypercase>,
}

/// A hypercase of a found input. Go: FoundHypercase.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FoundHypercase {
    pub address: String,
    pub test: String,
    pub outcome: String,
    pub codes: Vec<String>,
}

impl Model {
    /// What the model has that `q` asks for. It reads a model that
    /// [`build_view`](crate::internal::report::build_view) built, whose
    /// hypercases have their addresses ([`Model::add_stages`]).
    ///
    /// A hypercase matches q's tests where its test is one of them, and q's codes
    /// where its outcome records one of them, whatever the case of their
    /// letters. A gap is found where the hypercase it marks matches q's tests and
    /// codes, its text names one of q's issues, and each of q's words is in the
    /// hypercase's address or outcome, the gap's text, or one of its input's texts.
    /// A gap that marks a perturbation's variant, which has no hypercase, is found
    /// where q asks for no test and no code, its text names one of q's issues,
    /// and each of q's words is in the variant's address, the gap's text, or
    /// one of the variant's texts. An input is found where one of its hypercases
    /// matches q's tests and codes, its description names one of q's issues,
    /// and each of q's words is in one of its texts: its name, its description
    /// and the names of the flaws it states. A text names an issue where one of
    /// its links has the issue as its text or its URL, or where the text has
    /// the issue with no letter or digit next to it, each whatever the case of
    /// their letters. A word is in a text where the text has it, whatever the
    /// case of its letters, with each run of white space in either read as one
    /// space. Go: Model.Find.
    pub fn find(&self, q: &Query) -> Found {
        let mut f = Found {
            root: self.root.clone(),
            problems: self.problems.clone(),
            ..Found::default()
        };
        let words: Vec<String> = q.words.iter().map(|w| folded(w)).collect();
        // Whether each word is in one of the texts.
        let has_words = |texts: &[&str]| {
            let texts: Vec<String> = texts.iter().map(|t| folded(t)).collect();
            words
                .iter()
                .all(|w| texts.iter().any(|t| t.contains(w.as_str())))
        };
        let names_issue = |t: &Text| {
            if q.issues.is_empty() {
                return true;
            }
            let plain = lower(&plain_text(&t.0));
            q.issues.iter().any(|issue| {
                t.0.iter().any(|seg| {
                    !seg.url.is_empty()
                        && (equal_fold(issue, &seg.text) || equal_fold(issue, &seg.url))
                }) || alone(&plain, &lower(issue))
            })
        };
        let matches = |c: &Hypercase| {
            (q.tests.is_empty() || q.tests.contains(&c.test))
                && (q.codes.is_empty()
                    || c.codes
                        .iter()
                        .any(|code| q.codes.iter().any(|want| equal_fold(want, code))))
        };
        let asks_hypercases = !q.tests.is_empty() || !q.codes.is_empty();
        for corpus in &self.corpora {
            for r in &corpus.rows {
                let mut desc = &r.description;
                if r.kind == PERTURBATION_VARIANT {
                    for p in &corpus.perturbations {
                        if InputId::perturbation(&p.name, &p.lang) == *r.id.input() {
                            desc = &p.description;
                        }
                    }
                }
                let desc_text = plain_text(&desc.0);
                let mut texts = vec![r.input.as_str(), desc_text.as_str()];
                texts.extend(r.flaws.iter().map(|st| st.name.as_str()));
                if !r.gap.is_empty() && !asks_hypercases && names_issue(&r.gap) {
                    let (address, gap) = (r.id.to_string(), plain_text(&r.gap.0));
                    let mut gap_texts = vec![address.as_str(), gap.as_str()];
                    gap_texts.extend(&texts);
                    if has_words(&gap_texts) {
                        f.gaps.push(FoundGap {
                            address: address.clone(),
                            input: r.input.clone(),
                            archive: r.archive.clone(),
                            gap,
                            issues: links(&r.gap),
                            variant: true,
                            known_gap: !r.gap_closed && !r.gap_unrecorded,
                            fails: r.gap_closed,
                            closed: r.gap_closed,
                            unrecorded: r.gap_unrecorded,
                            ..FoundGap::default()
                        });
                    }
                }
                for c in &r.hypercases {
                    let gap = plain_text(&c.gap.0);
                    let mut gap_texts = vec![c.address.as_str(), c.outcome.as_str(), gap.as_str()];
                    gap_texts.extend(&texts);
                    if !c.gap.is_empty()
                        && matches(c)
                        && names_issue(&c.gap)
                        && has_words(&gap_texts)
                    {
                        f.gaps.push(FoundGap {
                            address: c.address.clone(),
                            input: r.input.clone(),
                            test: c.test.clone(),
                            archive: r.archive.clone(),
                            outcome: c.outcome.clone(),
                            codes: c.codes.clone(),
                            gap,
                            issues: links(&c.gap),
                            shared: c.shared,
                            variant: false,
                            known_gap: c.known_gap,
                            fails: c.fails,
                            closed: c.closed,
                            misplaced: c.misplaced,
                            unrecorded: false,
                        });
                    }
                }
                let mut hypercases = Vec::new();
                if asks_hypercases {
                    for c in r.hypercases.iter().filter(|c| matches(c)) {
                        hypercases.push(FoundHypercase {
                            address: c.address.clone(),
                            test: c.test.clone(),
                            outcome: c.outcome.clone(),
                            codes: c.codes.clone(),
                        });
                    }
                }
                if (asks_hypercases && hypercases.is_empty())
                    || !names_issue(desc)
                    || !has_words(&texts)
                {
                    continue;
                }
                f.inputs.push(FoundInput {
                    input: r.input.clone(),
                    archive: r.archive.clone(),
                    kind: r.kind.clone(),
                    description: desc_text,
                    issues: links(desc),
                    flaws: r.flaws.clone(),
                    hypercases,
                });
            }
        }
        f
    }
}

/// `s` as [`Model::find`] compares words: its letters in lower case, and
/// each run of white space one space. Go: folded.
fn folded(s: &str) -> String {
    lower(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `s` in lower case, a character at a time, as Go's `strings.ToLower`
/// writes it: each character's own lower case, where Rust's lower case of
/// U+0130 is two characters, and Go's one. A character whose case Unicode
/// gave after the version Rust's tables are of keeps its case here.
fn lower(s: &str) -> String {
    s.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

/// Whether `a` and `b` are the same text whatever the case of their
/// letters, as Go's `strings.EqualFold` compares them: as many characters,
/// each one the other's, or one of the characters its simple case folding
/// makes it equal to. Unicode's tables may be of another version than
/// Go's, which can differ for a character whose case one version gave and
/// the other didn't. Go: strings.EqualFold.
fn equal_fold(a: &str, b: &str) -> bool {
    let (mut x, mut y) = (a.chars(), b.chars());
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(c), Some(d)) if c == d || folds_to(c, d) => {}
            _ => return false,
        }
    }
}

/// Whether simple case folding makes `c` equal to `d`: whether `d` is one
/// of the characters `c` folds to, as regex-syntax's case-insensitive
/// classes have them.
fn folds_to(c: char, d: char) -> bool {
    if c.is_ascii() && d.is_ascii() {
        return c.eq_ignore_ascii_case(&d);
    }
    let mut class = ClassUnicode::new([ClassUnicodeRange::new(c, c)]);
    class.case_fold_simple();
    class
        .ranges()
        .iter()
        .any(|r| r.start() <= d && d <= r.end())
}

/// Whether `s` has `sub` with no letter or digit next to it, on either
/// side. Go: holdsAlone.
fn alone(s: &str, sub: &str) -> bool {
    if sub.is_empty() {
        return false;
    }
    let mut i = 0;
    while i + sub.len() <= s.len() {
        let Some(at) = s[i..].find(sub) else {
            return false;
        };
        let j = i + at;
        let before = s[..j].chars().next_back();
        let after = s[j + sub.len()..].chars().next();
        if !before.is_some_and(word_char) && !after.is_some_and(word_char) {
            return true;
        }
        i = j + s[j..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// The letters and the decimal digits, as Go's `unicode.IsLetter` and
/// `unicode.IsDigit` tell them: Unicode's general categories L and Nd.
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{L}\p{Nd}]$").expect("the class compiles"));

/// Whether `c` is a letter or a digit. Go: wordRune.
fn word_char(c: char) -> bool {
    WORD.is_match(c.encode_utf8(&mut [0; 4]))
}

/// The links a text makes, each once, in the order it makes them first.
/// Go: links.
fn links(t: &Text) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    for seg in &t.0 {
        if !seg.url.is_empty() && !out.contains(seg) {
            out.push(seg.clone());
        }
    }
    out
}
