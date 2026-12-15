// Ported from github.com/sdboyer/hypercase/archive/sections.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;

use jenny::quote::quote_bytes;

use super::{CheckedArchive, GAPS, PERTURBATION, PROPERTIES, Problem, split_case};

/// The naming rule in words, as a literal, so that [`Name::new`]'s
/// compile-time refusal can say it.
macro_rules! name_rule {
    () => {
        "lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter"
    };
}

/// hypercase's naming rule, in words. It covers archives, tests,
/// properties, corpus directories, perturbations, classifiers and corpus
/// checks.
pub const NAME_RULE: &str = name_rule!();

/// Whether `s` follows hypercase's naming rule, [`NAME_RULE`]: Go's
/// `^[a-z][a-z0-9]*(-[a-z0-9]+)*$`. Go: ValidName, which matches the
/// regular expression; this reads the bytes, so that it runs in a const
/// context.
///
/// ```
/// use hypercase::archive::valid_name;
///
/// assert!(valid_name("parse"));
/// assert!(valid_name("step-05"));
/// assert!(!valid_name("Parse"));
/// assert!(!valid_name("two--hyphens"));
/// assert!(!valid_name("trailing-"));
/// assert!(!valid_name("5th"));
/// ```
pub const fn valid_name(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || !b[0].is_ascii_lowercase() {
        return false;
    }
    let mut hyphen = false;
    let mut i = 1;
    while i < b.len() {
        let c = b[i];
        if c == b'-' {
            if hyphen {
                return false;
            }
            hyphen = true;
        } else if c.is_ascii_lowercase() || c.is_ascii_digit() {
            hyphen = false;
        } else {
            return false;
        }
        i += 1;
    }
    !hyphen
}

/// A name that follows hypercase's naming rule, [`NAME_RULE`]. A name
/// written in the source is checked as it compiles:
///
/// ```
/// use hypercase::archive::Name;
///
/// const PARSE: Name = Name::new("parse");
/// assert_eq!(PARSE.as_str(), "parse");
/// ```
///
/// A const name that breaks the rule doesn't compile:
///
/// ```compile_fail
/// use hypercase::archive::Name;
///
/// const PARSE: Name = Name::new("Parse");
/// let _ = PARSE;
/// ```
///
/// A name read at run time is parsed, with [`Name::parse`]. Go checks each
/// name it is given at registration, and refuses one that breaks the rule.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(Cow<'static, str>);

impl Name {
    /// The name `s`. Called in a const context, it fails to compile when
    /// `s` breaks the naming rule; called at run time, it panics.
    pub const fn new(s: &'static str) -> Name {
        if !valid_name(s) {
            panic!(concat!(
                "hypercase: the name breaks the naming rule: ",
                name_rule!()
            ));
        }
        Name(Cow::Borrowed(s))
    }

    /// The name `s`, if it follows the naming rule.
    pub fn parse(s: &str) -> Option<Name> {
        valid_name(s).then(|| Name(Cow::Owned(s.to_owned())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether a line of a section follows the naming rule. A line that isn't
/// UTF-8 doesn't, as no Go string that isn't matches Go's expression.
fn valid_name_bytes(l: &[u8]) -> bool {
    std::str::from_utf8(l).is_ok_and(valid_name)
}

/// A section's lines, less their newlines, as its bytes. Go: lines, which
/// returns Go strings, whose bytes need not be UTF-8.
pub(super) fn lines(data: &[u8]) -> Vec<&[u8]> {
    if data.is_empty() {
        return Vec::new();
    }
    let data = data.strip_suffix(b"\n").unwrap_or(data);
    data.split(|&c| c == b'\n').collect()
}

/// A line as a Rust string: as it is when it is UTF-8, and with U+FFFD in
/// place of each invalid sequence otherwise. Go keeps the line's bytes. It
/// is used for a message's text, which reads invalid UTF-8 as U+FFFD, and
/// for a name the naming rule passed, which is ASCII; what a line holds
/// past its checks stays bytes, as a gap's text.
pub(super) fn line_string(l: &[u8]) -> String {
    String::from_utf8_lossy(l).into_owned()
}

/// Parses a properties section: each line is exactly one property's name.
/// A blank line, a name stated twice and an empty section are each a
/// problem of form.
pub fn parse_properties(data: &[u8]) -> (Vec<String>, Vec<Problem>) {
    parse_properties_in(PROPERTIES, data)
}

/// Parses the properties section of the given name: the base's,
/// properties, or a hand-written variant's, `variant/<name>/properties`. Its
/// problems name the section.
pub fn parse_properties_in(section: &str, data: &[u8]) -> (Vec<String>, Vec<Problem>) {
    let mut names = Vec::new();
    let mut ps = Vec::new();
    let mut seen: HashMap<&[u8], usize> = HashMap::new();
    let ls = lines(data);
    if ls.is_empty() {
        return (
            Vec::new(),
            vec![problem(
                section,
                0,
                "the section is empty; a case with no properties has no properties section"
                    .to_owned(),
            )],
        );
    }
    for (i, l) in ls.into_iter().enumerate() {
        let n = i + 1;
        if l.is_empty() {
            ps.push(problem(section, n, "the line is blank".to_owned()));
        } else if !valid_name_bytes(l) {
            ps.push(problem(
                section,
                n,
                format!(
                    "{} is not one property's name, which is {NAME_RULE}",
                    quote_bytes(l)
                ),
            ));
        } else if let Some(&first) = seen.get(l) {
            ps.push(problem(
                section,
                n,
                format!(
                    "{} is stated twice, on lines {first} and {n}",
                    line_string(l)
                ),
            ));
        } else {
            seen.insert(l, n);
            names.push(line_string(l));
        }
    }
    (names, ps)
}

fn problem(section: &str, line: usize, msg: String) -> Problem {
    Problem {
        section: section.to_owned(),
        line,
        msg,
    }
}

/// One line of a gaps section: a known gap, which marks one case as known
/// to be wrong, and freezes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    /// The perturbation whose variant is the input of the case the line
    /// marks, for a line of the base's gaps that starts
    /// `perturbation/<name>`. It is "" for a line that marks a case of the
    /// section's own input.
    pub perturbation: String,
    /// The test whose case the line marks.
    pub column: String,
    /// What is right, and the issue it waits on: the line's bytes after
    /// the test's name and its space, which need not be UTF-8, as a Go
    /// string's needn't.
    pub text: Vec<u8>,
    /// The line's number in the section.
    pub line: usize,
    /// The line as written, its bytes as they are.
    pub raw: Vec<u8>,
}

impl Gap {
    /// The case the line marks, in a message: the test, after
    /// `perturbation/<name>` for a case of a perturbation's variant.
    pub fn cell(&self) -> String {
        cell(self.perturbation.as_bytes(), self.column.as_bytes())
    }
}

/// Go: Gap.Cell, of a line's perturbation and test as written.
fn cell(perturbation: &[u8], column: &[u8]) -> String {
    if !perturbation.is_empty() {
        return format!(
            "{PERTURBATION}/{} {}",
            line_string(perturbation),
            line_string(column)
        );
    }
    line_string(column)
}

/// Parses the base's gaps section. Each line is a test's name, one space,
/// then the text, to the end of the line; a line that marks a case of a
/// perturbation's variant starts with `perturbation/<name>` and one space.
/// Text that is empty or starts with a space, a blank line, two lines for
/// one case and an empty section are each a problem of form.
pub fn parse_gaps(data: &[u8]) -> (Vec<Gap>, Vec<Problem>) {
    parse_gaps_in(GAPS, data)
}

/// Go: strings.Cut of a line's bytes at its first space.
fn cut_space(s: &[u8]) -> (&[u8], &[u8]) {
    match s.iter().position(|&c| c == b' ') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, &[]),
    }
}

/// Parses the gaps section of the given name: the base's, gaps, or a
/// hand-written variant's, `variant/<name>/gaps`. Only the base's has lines
/// for perturbations' variants: a hand-written variant's marks its own cases.
/// Its problems name the section.
pub fn parse_gaps_in(section: &str, data: &[u8]) -> (Vec<Gap>, Vec<Problem>) {
    let perturbations = split_case(section).0.is_none();
    let mut gaps = Vec::new();
    let mut ps = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let ls = lines(data);
    if ls.is_empty() {
        return (
            Vec::new(),
            vec![problem(
                section,
                0,
                "the section is empty; a case with no known gaps has no gaps section".to_owned(),
            )],
        );
    }
    let perturbation_prefix = format!("{PERTURBATION}/");
    for (i, l) in ls.into_iter().enumerate() {
        let n = i + 1;
        let (head, mut text) = cut_space(l);
        let (mut tr, is_perturbation) = match head.strip_prefix(perturbation_prefix.as_bytes()) {
            Some(tr) => (tr, true),
            None => (head, false),
        };
        let mut col = head;
        if is_perturbation {
            (col, text) = cut_space(text);
        } else {
            tr = &[];
        }
        let g_cell = cell(tr, col);
        if l.is_empty() {
            ps.push(problem(section, n, "the line is blank".to_owned()));
        } else if is_perturbation && !perturbations {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line starts with {}, and a hand-written variant's gaps mark its own cells. A known gap in a perturbation's variant is a line of the base's gaps",
                    line_string(head)
                ),
            ));
        } else if is_perturbation && !valid_name_bytes(tr) {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line starts with {}, which is not perturbation/<name> for a perturbation's name",
                    quote_bytes(head)
                ),
            ));
        } else if !valid_name_bytes(col) {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line {} {}, which is not a column's name",
                    gap_lead(is_perturbation, head),
                    quote_bytes(col)
                ),
            ));
        } else if text.is_empty() {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line names {g_cell} and has no text: say what is right, and the issue it waits on"
                ),
            ));
        } else if text[0] == b' ' {
            ps.push(problem(
                section,
                n,
                "the column's name is followed by more than one space".to_owned(),
            ));
        } else if let Some(&first) = seen.get(&g_cell) {
            ps.push(problem(
                section,
                n,
                format!("lines {first} and {n} both mark the cell of {g_cell}"),
            ));
        } else {
            seen.insert(g_cell, n);
            gaps.push(Gap {
                perturbation: line_string(tr),
                column: line_string(col),
                text: text.to_vec(),
                line: n,
                raw: l.to_vec(),
            });
        }
    }
    (gaps, ps)
}

fn gap_lead(is_perturbation: bool, head: &[u8]) -> String {
    if is_perturbation {
        return format!("names {}, then", line_string(head));
    }
    "starts with".to_owned()
}

impl CheckedArchive {
    /// The properties the base states, in the order written. Go:
    /// Archive.Properties, meant for an archive Check passes.
    pub fn properties(&self) -> Vec<String> {
        match self.archive().section(PROPERTIES) {
            Some(data) => parse_properties(data).0,
            None => Vec::new(),
        }
    }

    /// The known gaps of the base's gaps section, in the order written. Go:
    /// Archive.Gaps, meant for an archive Check passes.
    pub fn gaps(&self) -> Vec<Gap> {
        match self.archive().section(GAPS) {
            Some(data) => parse_gaps(data).0,
            None => Vec::new(),
        }
    }
}
