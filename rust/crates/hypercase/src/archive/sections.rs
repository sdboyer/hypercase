// Ported from github.com/sdboyer/hypercase/archive/sections.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;

use jenny::fs::valid_path;
use jenny::quote::quote_bytes;

use super::{
    CheckedArchive, DIFFERENCES, FLAWS, GAPS, InputId, InputKind, PERTURBATION, PROPERTIES,
    Problem, TestId, VARIANT, parse_input, parse_test_id, split_input,
};
use crate::toolchain::LANG;

/// The naming rule in words, as a literal, so that [`Name::new`]'s
/// compile-time refusal can say it.
macro_rules! name_rule {
    () => {
        "lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter"
    };
}

/// hypercase's naming rule, in words. It covers archives, tests, flaws,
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

/// Whether `s` is a name a test may have: one the naming rule accepts,
/// other than variant and perturbation, the names an input's subtests give
/// its variants. Registration refuses any other name of a suite or a
/// converter. Go: ValidTestName.
pub fn valid_test_name(s: &str) -> bool {
    valid_name(s) && s != VARIANT && s != PERTURBATION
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

/// Parses a flaws section: each line is exactly one flaw's name. A blank
/// line, a name stated twice and an empty section are each a problem of
/// form.
pub fn parse_flaws(data: &[u8]) -> (Vec<String>, Vec<Problem>) {
    parse_flaws_in(FLAWS, data)
}

/// Parses the flaws section of the given name: the base's, flaws, or a
/// hand-written variant's, `variant/<name>/flaws`. Its problems name the
/// section.
pub fn parse_flaws_in(section: &str, data: &[u8]) -> (Vec<String>, Vec<Problem>) {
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
                "the section is empty; an input with no flaws has no flaws section".to_owned(),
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
                    "{} is not one flaw's name, which is {NAME_RULE}",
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

/// One line of a properties section: what an input states of one
/// property, by hand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statement {
    /// The property's name.
    pub property: String,
    /// The line states anti-P: `anti <name>`. A line that is the name
    /// alone states P.
    pub anti: bool,
}

/// What starts a line of a properties section that states anti-P, after
/// which one space and the property's name follow.
pub const ANTI_MARK: &str = "anti";

/// The statement as its line is written: `circular`, or `anti circular`.
impl fmt::Display for Statement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.anti {
            write!(f, "{ANTI_MARK} ")?;
        }
        f.write_str(&self.property)
    }
}

/// Parses a properties section: each line is a property's name, which
/// states P, or anti, one space and a property's name, which states
/// anti-P. A blank line, a property stated twice and an empty section are
/// each a problem of form.
pub fn parse_properties(data: &[u8]) -> (Vec<Statement>, Vec<Problem>) {
    parse_properties_in(PROPERTIES, data)
}

/// Parses the properties section of the given name: the base's,
/// properties, or a hand-written variant's, `variant/<name>/properties`.
/// Its problems name the section.
pub fn parse_properties_in(section: &str, data: &[u8]) -> (Vec<Statement>, Vec<Problem>) {
    let mut stmts = Vec::new();
    let mut ps = Vec::new();
    let mut seen: HashMap<&[u8], usize> = HashMap::new();
    let ls = lines(data);
    if ls.is_empty() {
        return (
            Vec::new(),
            vec![problem(
                section,
                0,
                "the section is empty; an input that states no property has no properties section"
                    .to_owned(),
            )],
        );
    }
    let anti_prefix = format!("{ANTI_MARK} ");
    for (i, l) in ls.into_iter().enumerate() {
        let n = i + 1;
        let (property, anti) = match l.strip_prefix(anti_prefix.as_bytes()) {
            Some(name) => (name, true),
            None => (l, false),
        };
        if l.is_empty() {
            ps.push(problem(section, n, "the line is blank".to_owned()));
        } else if !valid_name_bytes(property) {
            ps.push(problem(
                section,
                n,
                format!(
                    "{} is neither a property's name, which states P, nor {ANTI_MARK}, one space and a property's name, which states anti-P; a name is {NAME_RULE}",
                    quote_bytes(l)
                ),
            ));
        } else if let Some(&first) = seen.get(property) {
            ps.push(problem(
                section,
                n,
                format!(
                    "{} is stated on lines {first} and {n}, where a section states a property once",
                    line_string(property)
                ),
            ));
        } else {
            seen.insert(property, n);
            stmts.push(Statement {
                property: line_string(property),
                anti,
            });
        }
    }
    (stmts, ps)
}

fn problem(section: &str, line: usize, msg: String) -> Problem {
    Problem {
        section: section.to_owned(),
        line,
        msg,
    }
}

/// One line of a gaps section: a known gap, which marks one case as known
/// to be wrong, so that no update rewrites its files, or, for a line of
/// the base's that starts `variant/*`, the cases of one test that the
/// base's hand-written variants share the base's gap in, or, for a line of
/// the base's that names a perturbation's variant, then `*`, the variant
/// itself, so that no update rewrites its in/, delete and declined
/// sections.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    /// The perturbation's variant that is the input of the case the line
    /// marks, or the variant the line marks, for a line of the base's gaps
    /// that starts `perturbation/<name>/<lang>`. It is the base,
    /// [`InputId::BASE`], for a line that marks a case of the section's own
    /// input.
    pub perturbation: InputId,
    /// The line is one of the base's gaps that starts `variant/*`: it marks
    /// each hand-written variant's case of its test whose failure file is
    /// the base's case's, byte for byte, where the variant's own gaps don't
    /// mark the case.
    pub variants: bool,
    /// The test whose case the line marks, or [`TestId::ZERO`] for a line
    /// that marks a perturbation's variant itself, whose test is written
    /// [`ANY_TEST`].
    pub test: TestId,
    /// What is right, and the issue it waits on: the line's bytes after
    /// the test and its space, which need not be UTF-8, as a Go string's
    /// needn't.
    pub text: Vec<u8>,
    /// The line's number in the section.
    pub line: usize,
    /// The line as written, its bytes as they are.
    pub raw: Vec<u8>,
}

/// What starts a line of the base's gaps that marks the case of its test
/// in each hand-written variant that shares the base's gap, after which
/// one space, the test, one space and the text follow. Go: VariantsMark.
pub const VARIANTS_MARK: &str = "variant/*";

/// What stands in a perturbation's line of the base's gaps where its test
/// would: `perturbation/<name>/<lang> * <text>` marks the variant itself,
/// whatever the test. Go: AnyTest.
pub const ANY_TEST: &str = "*";

impl Gap {
    /// Whether the line marks a perturbation's variant itself:
    /// `perturbation/<name>/<lang>`, then [`ANY_TEST`]. Go: Gap.MarksVariant.
    pub fn marks_variant(&self) -> bool {
        !self.perturbation.is_base() && self.test.is_zero()
    }

    /// The language of the hypercase whose files the line marks: its
    /// test's, or, for a line that marks a perturbation's variant, the
    /// language of the hypercase that made the variant. Go: Gap.Lang.
    pub fn lang(&self) -> &str {
        if self.marks_variant() {
            return self.perturbation.lang();
        }
        self.test.lang()
    }

    /// The case the line marks, in a message: the test, after
    /// `perturbation/<name>/<lang>` for a case of a perturbation's variant,
    /// or after `variant/*` for the cases of the hand-written variants that
    /// share the base's gap; or, for a line that marks a perturbation's
    /// variant, the variant, `perturbation/<name>/<lang>`, then
    /// [`ANY_TEST`]. Go: Gap.Case.
    pub fn case(&self) -> String {
        if self.marks_variant() {
            return format!("{} {ANY_TEST}", self.perturbation);
        }
        if !self.perturbation.is_base() {
            return format!("{} {}", self.perturbation, self.test);
        }
        if self.variants {
            return format!("{VARIANTS_MARK} {}", self.test);
        }
        self.test.to_string()
    }
}

/// Parses the base's gaps section. Each line is one of these, each space
/// in it one space:
///
///   - `<test> <text>`, which marks the base's case of the test;
///   - `perturbation/<name>/<lang> <test> <text>`, where the test is one of
///     the language `<lang>`, which marks the test's case on the variant of
///     the perturbation `<name>` that the hypercase of `<lang>` makes;
///   - `perturbation/<name>/<lang> * <text>`, which marks that variant
///     itself, whatever the test;
///   - `variant/* <test> <text>`, which marks the test's case in each
///     hand-written variant that shares the base's gap.
///
/// A test is written `<name>/<lang>`, as [`parse_test_id`] takes it, and
/// the text, which says what is right and names the issue it waits on,
/// runs to the end of the line. Text that is empty or starts with a space,
/// a blank line, two lines for one case or one variant, a perturbation's
/// line whose next word is neither `*` nor a test of the variant's
/// language, a `variant/*` line for a test whose base's case no line marks,
/// and an empty section are each a problem of form. Go: ParseGaps.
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
/// for perturbations' variants, and `variant/*` lines: a hand-written
/// variant's marks its own cases. Its problems name the section, in the
/// order of their lines.
pub fn parse_gaps_in(section: &str, data: &[u8]) -> (Vec<Gap>, Vec<Problem>) {
    let base = split_input(section).0.is_base();
    let mut gaps: Vec<Gap> = Vec::new();
    let mut ps = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    // The tests the base's own lines name.
    let mut named: HashSet<TestId> = HashSet::new();
    let ls = lines(data);
    if ls.is_empty() {
        return (
            Vec::new(),
            vec![problem(
                section,
                0,
                "the section is empty; an input with no known gaps has no gaps section".to_owned(),
            )],
        );
    }
    for (i, l) in ls.into_iter().enumerate() {
        let n = i + 1;
        let (head, mut text) = cut_space(l);
        // A head under perturbation/ names a perturbation's variant by its
        // input's name, and one under variant/ is variant/*; any other is
        // the test, the bare words variant and perturbation among them.
        // The head's bytes need not be UTF-8; the replacement characters of
        // the lossy string make no slash and no input's kind, and its name
        // only words a message.
        let (id, _) = split_input(&line_string(head));
        // A perturbation's variant is named as InputId's Display writes it,
        // which parse_input alone takes; a head that isn't UTF-8 names none.
        let not_input = std::str::from_utf8(head).map_or(true, |h| parse_input(h).is_err());
        let is_perturbation =
            id.kind() == Some(InputKind::Perturbation) && head != PERTURBATION.as_bytes();
        let under_variant = id.kind() == Some(InputKind::Variant) && head != VARIANT.as_bytes();
        let is_variants = head == VARIANTS_MARK.as_bytes();
        let mut written = head;
        let mut marks_variant = false;
        if is_variants {
            (written, text) = cut_space(text);
        } else if is_perturbation {
            // The next word is the test whose case on the variant the line
            // marks, or ANY_TEST, for the variant itself.
            (written, text) = cut_space(text);
            marks_variant = written == ANY_TEST.as_bytes();
        }
        let test = if marks_variant {
            Some(TestId::ZERO)
        } else {
            std::str::from_utf8(written)
                .ok()
                .and_then(|w| parse_test_id(w).ok())
        };
        let g = Gap {
            perturbation: if is_perturbation {
                id.clone()
            } else {
                InputId::BASE
            },
            variants: is_variants,
            test: test.clone().unwrap_or_default(),
            text: text.to_vec(),
            line: n,
            raw: l.to_vec(),
        };
        if base
            && !is_perturbation
            && !under_variant
            && let Some(test) = &test
        {
            named.insert(test.clone());
        }
        if l.is_empty() {
            ps.push(problem(section, n, "the line is blank".to_owned()));
        } else if is_perturbation && !base {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line starts with {}, and a hand-written variant's gaps mark its own cases. A known gap in a perturbation's variant is a line of the base's gaps",
                    line_string(head)
                ),
            ));
        } else if is_variants && !base {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line starts with {}, and a hand-written variant's gaps mark its own cases. A gap the base's hand-written variants share is a line of the base's gaps",
                    line_string(head)
                ),
            ));
        } else if is_perturbation && not_input {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line starts with {}, which is not perturbation/<name>/<lang> for a perturbation's name and the language of the hypercase that made its variant",
                    quote_bytes(head)
                ),
            ));
        } else if base && under_variant && !is_variants {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line starts with {}, which is not {VARIANTS_MARK}: a hand-written variant's own gaps mark its cases",
                    quote_bytes(head)
                ),
            ));
        } else if test.is_none() && is_perturbation {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line {} {}, which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/{}; or {ANY_TEST}, which marks the variant itself",
                    gap_lead(true, head),
                    quote_bytes(written),
                    LANG.rust
                ),
            ));
        } else if test.is_none() {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line {} {}, which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/{}",
                    gap_lead(is_variants, head),
                    quote_bytes(written),
                    LANG.rust
                ),
            ));
        } else if is_perturbation && !marks_variant && g.test.lang() != id.lang() {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line names {}, then {}, a test of another language: the hypercase that makes a perturbation's variant runs its cases, so the test is {}",
                    line_string(head),
                    g.test,
                    TestId::new(g.test.name(), id.lang())
                ),
            ));
        } else if text.is_empty() {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line names {} and has no text: say what is right, and the issue it waits on",
                    g.case()
                ),
            ));
        } else if text[0] == b' ' {
            let msg = if marks_variant {
                format!("the {ANY_TEST} is followed by more than one space")
            } else {
                "the test is followed by more than one space".to_owned()
            };
            ps.push(problem(section, n, msg));
        } else if let Some(&first) = seen.get(&g.case()) {
            let msg = if is_variants {
                format!("lines {first} and {n} are both {}", g.case())
            } else if marks_variant {
                format!(
                    "lines {first} and {n} both mark the variant {}",
                    g.perturbation
                )
            } else {
                format!("lines {first} and {n} both mark the case of {}", g.case())
            };
            ps.push(problem(section, n, msg));
        } else {
            seen.insert(g.case(), n);
            gaps.push(g);
        }
    }
    // A variant/* line matches the base's failure, so it needs the base's
    // own line for its test, wherever that line is, and whatever problems
    // that line has of its own.
    for g in &gaps {
        if g.variants && !named.contains(&g.test) {
            ps.push(problem(
                section,
                g.line,
                format!(
                    "the line marks the case of {} in each hand-written variant whose failure is the base's, and no line marks the base's case of {}. Add the base's line, or remove this one",
                    g.test, g.test
                ),
            ));
        }
    }
    // Go: slices.SortStableFunc by line; sort_by_key is stable.
    ps.sort_by_key(|p| p.line);
    (gaps, ps)
}

fn gap_lead(prefixed: bool, head: &[u8]) -> String {
    if prefixed {
        return format!("names {}, then", line_string(head));
    }
    "starts with".to_owned()
}

/// One line of a differences section: it says that two languages' cases of
/// one test, on the section's input, differ by design, and cites the
/// document that says why. A test of one name is one test, so its cases
/// commit the same files in every language, and hypercase compares them;
/// the line accepts a difference between the two cases it names, and fails
/// the comparison once they commit the same files again. A gap says one
/// language's case is wrong and names the issue its fix waits on; a
/// difference says neither case is wrong.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Difference {
    /// The two cases' tests, in the order written: one test's name, in two
    /// languages.
    pub tests: [TestId; 2],
    /// The document that says why the cases differ: a URL, or a slash path
    /// from the top of the repository. Its bytes need not be UTF-8, as a Go
    /// string's needn't.
    pub doc: Vec<u8>,
    /// Why the cases differ: the line's bytes after the document and its
    /// space.
    pub text: Vec<u8>,
    /// The line's number in the section.
    pub line: usize,
    /// The line as written, its bytes as they are.
    pub raw: Vec<u8>,
}

impl Difference {
    /// The line's two cases in a message: their tests, in the order written,
    /// with "and" between them. Go: Difference.Pair.
    pub fn pair(&self) -> String {
        format!("{} and {}", self.tests[0], self.tests[1])
    }
}

/// Parses the base's differences section. Each line is
/// `<test> <test> <doc> <text>`, one space after each of the first three:
/// two tests of one name in two languages, each written `<name>/<lang>`, as
/// [`parse_test_id`] takes it; the document that says why their cases
/// differ, a URL, which has `://` in it, or a slash path from the top of the
/// repository; and the text, which says why, to the end of the line. A
/// blank line, a line that starts with a space or has more than one between
/// two words before its text, a word that is not a test, two tests of
/// different names or of one language, a line with no document or no text,
/// two lines for one pair of cases, and an empty section are each a problem
/// of form. Nothing checks that the document exists. Go: ParseDifferences.
pub fn parse_differences(data: &[u8]) -> (Vec<Difference>, Vec<Problem>) {
    parse_differences_in(DIFFERENCES, data)
}

/// Parses the differences section of the given name: the base's,
/// differences, or a hand-written variant's, `variant/<name>/differences`,
/// each of which marks its own input's cases. Its problems name the
/// section. Go: ParseDifferencesIn.
pub fn parse_differences_in(section: &str, data: &[u8]) -> (Vec<Difference>, Vec<Problem>) {
    let mut out: Vec<Difference> = Vec::new();
    let mut ps = Vec::new();
    let mut seen: HashMap<[TestId; 2], usize> = HashMap::new();
    let ls = lines(data);
    if ls.is_empty() {
        return (
            Vec::new(),
            vec![problem(
                section,
                0,
                "the section is empty; an input whose languages' cases differ by design in no test has no differences section".to_owned(),
            )],
        );
    }
    'lines: for (i, l) in ls.into_iter().enumerate() {
        let n = i + 1;
        if l.is_empty() {
            ps.push(problem(section, n, "the line is blank".to_owned()));
            continue;
        }
        // Go: strings.SplitN(l, " ", 4).
        let words: Vec<&[u8]> = l.splitn(4, |&c| c == b' ').collect();
        if words[..words.len() - 1].iter().any(|w| w.is_empty())
            || words.get(3).is_some_and(|w| w.first() == Some(&b' '))
        {
            ps.push(problem(
                section,
                n,
                "the line starts with a space, or has two in a row before its text: one space separates each two of its words".to_owned(),
            ));
            continue;
        }
        if words.get(1).is_none_or(|w| w.is_empty()) {
            ps.push(problem(
                section,
                n,
                "the line names one case, and a line names two cases: <name>/<lang> <name>/<lang>, one test's name in two languages, then the document that says why their cases differ, then why".to_owned(),
            ));
            continue;
        }
        let mut tests: [TestId; 2] = Default::default();
        for (k, test) in tests.iter_mut().enumerate() {
            let word = words[k];
            match std::str::from_utf8(word)
                .ok()
                .and_then(|w| parse_test_id(w).ok())
            {
                Some(id) => *test = id,
                None => {
                    ps.push(problem(
                        section,
                        n,
                        format!(
                            "the line's word {} is {}, which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/{}",
                            k + 1,
                            quote_bytes(word),
                            LANG.rust
                        ),
                    ));
                    continue 'lines;
                }
            }
        }
        let [x, y] = &tests;
        if x.name() != y.name() {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line names {x} and {y}, cases of two tests: a line says that one test's cases differ in two languages, so both are of one name"
                ),
            ));
            continue;
        }
        if x.lang() == y.lang() {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line names {x} twice: a line says that one test's cases differ in two languages"
                ),
            ));
            continue;
        }
        let mut d = Difference {
            tests: tests.clone(),
            line: n,
            raw: l.to_vec(),
            ..Default::default()
        };
        let Some(&doc) = words.get(2).filter(|w| !w.is_empty()) else {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line names {} and cites no document: after the two cases, cite the document that says why they differ, a URL or a slash path from the top of the repository, then say why",
                    d.pair()
                ),
            ));
            continue;
        };
        let url = doc.windows(3).any(|w| w == b"://");
        let path = std::str::from_utf8(doc).is_ok_and(valid_path);
        if !url && !path || doc == b"." {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line cites {}, which is neither a URL nor a slash path from the top of the repository",
                    quote_bytes(doc)
                ),
            ));
            continue;
        }
        d.doc = doc.to_vec();
        let Some(&text) = words.get(3).filter(|w| !w.is_empty()) else {
            ps.push(problem(
                section,
                n,
                format!(
                    "the line cites {} and says nothing of why {} differ: say why after the document",
                    line_string(doc),
                    d.pair()
                ),
            ));
            continue;
        };
        d.text = text.to_vec();
        let mut key = tests;
        if key[1].lang() < key[0].lang() {
            key.swap(0, 1);
        }
        if let Some(&first) = seen.get(&key) {
            ps.push(problem(
                section,
                n,
                format!("lines {first} and {n} both say {} differ", d.pair()),
            ));
            continue;
        }
        seen.insert(key, n);
        out.push(d);
    }
    (out, ps)
}

impl CheckedArchive {
    /// The flaws the base states, in the order written. Go: Archive.Flaws,
    /// meant for an archive Check passes.
    pub fn flaws(&self) -> Vec<String> {
        match self.archive().section(FLAWS) {
            Some(data) => parse_flaws(data).0,
            None => Vec::new(),
        }
    }

    /// What the base states of properties, in the order written. Go:
    /// Archive.Properties, meant for an archive Check passes.
    pub fn properties(&self) -> Vec<Statement> {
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

    /// The lines of the base's differences section, in the order written.
    /// Go: Archive.Differences, meant for an archive Check passes.
    pub fn differences(&self) -> Vec<Difference> {
        match self.archive().section(DIFFERENCES) {
            Some(data) => parse_differences(data).0,
            None => Vec::new(),
        }
    }
}
