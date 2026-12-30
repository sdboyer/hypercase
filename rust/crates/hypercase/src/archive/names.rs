// Ported from github.com/sdboyer/hypercase/archive/names.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::error::Error as StdError;
use std::fmt;

use jenny::fs::valid_path;
use jenny::quote::quote;

use super::archive::{TOP_LEVEL, cut, top_level_list};
use super::{
    ABOUT, CHECKS_DIR, DECLINED, DELETE, DIFFERENCES, FLAWS, GAPS, IN, NAME_RULE, OUT, PARAMS_TREE,
    PERTURBATION, PROPERTIES, REGISTRIES_DIR, VARIANT, VIA, valid_corpus_dir, valid_name,
    valid_test_name,
};
use crate::toolchain::LANG;

/// The kind of an input an archive has beside its base. Go: the strings
/// archive.Variant and archive.Perturbation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputKind {
    /// A hand-written variant, under `variant/<name>/`.
    Variant,
    /// A perturbation's variant, under `perturbation/<name>/<lang>/`.
    Perturbation,
}

impl InputKind {
    /// The kind's top-level name: [`VARIANT`] or [`PERTURBATION`].
    pub fn as_str(self) -> &'static str {
        match self {
            InputKind::Variant => VARIANT,
            InputKind::Perturbation => PERTURBATION,
        }
    }
}

/// Names one of an archive's inputs: its base, one of its hand-written
/// variants, or a perturbation's variant. Only [`parse_input`],
/// [`split_input`], [`InputId::variant`] and [`InputId::perturbation`] make
/// one other than [`InputId::BASE`].
///
/// Inputs order as an archive's are shown: the base first, then its
/// hand-written variants, then its perturbations' variants, each by name,
/// and a perturbation's by language after its name: the fields' order,
/// which the derived Ord compares in. Go: InputID, and InputID.Compare.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InputId {
    /// `None` for the base.
    kind: Option<InputKind>,
    name: String,
    /// A perturbation's variant's: the language of the hypercase that made
    /// it. "" for any other input.
    lang: String,
}

impl InputId {
    /// The base. Go: the zero InputID.
    pub const BASE: InputId = InputId {
        kind: None,
        name: String::new(),
        lang: String::new(),
    };

    /// The hand-written variant of the given name, whose sections are under
    /// `variant/<name>/`. The name is one the naming rule accepts;
    /// [`parse_input`] checks one written in text. Go: VariantID.
    pub fn variant(name: &str) -> InputId {
        InputId {
            kind: Some(InputKind::Variant),
            name: name.to_owned(),
            lang: String::new(),
        }
    }

    /// The variant the perturbation of the given name makes, as the
    /// hypercase of the given language runs the perturbation, whose
    /// sections are under `perturbation/<name>/<lang>/`. The name and the
    /// language are ones the naming rule accepts; [`parse_input`] checks
    /// ones written in text. Go: PerturbationID.
    pub fn perturbation(name: &str, lang: &str) -> InputId {
        InputId {
            kind: Some(InputKind::Perturbation),
            name: name.to_owned(),
            lang: lang.to_owned(),
        }
    }

    /// The kind of the input: `None` for the base. Go: InputID.Kind.
    pub fn kind(&self) -> Option<InputKind> {
        self.kind
    }

    /// A variant's name, or "" for the base. Go: InputID.Name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The language of the hypercase whose perturbation made a
    /// perturbation's variant, and "" for the base and a hand-written
    /// variant, which a person writes. Go: InputID.Lang.
    pub fn lang(&self) -> &str {
        &self.lang
    }

    /// A perturbation's variant by the perturbation's name and the language
    /// of the hypercase that made it, `<name>/<lang>`, as a flag and a list
    /// of perturbations give it; [`parse_perturbation_id`] parses it. It is
    /// "" for any other input. Go: InputID.NameAndLang.
    pub fn name_and_lang(&self) -> String {
        if self.kind != Some(InputKind::Perturbation) {
            return String::new();
        }
        format!("{}/{}", self.name, self.lang)
    }

    /// Whether the input is the base. Go: InputID.IsBase.
    pub fn is_base(&self) -> bool {
        self.kind.is_none()
    }

    /// What the names of the input's sections start with: "" for the base,
    /// `variant/<name>/`, or `perturbation/<name>/<lang>/`. Go:
    /// InputID.Prefix.
    pub fn prefix(&self) -> String {
        if self.is_base() {
            return String::new();
        }
        format!("{self}/")
    }

    /// What the names of the input's members in its archive's packed file
    /// in a harness directory start with: "" for the base,
    /// `variant/<name>/`, or `perturbation/<name>/`, as
    /// [`Member::harness_path`] gives them. Go: InputID.HarnessPrefix.
    pub fn harness_prefix(&self) -> String {
        match self.kind {
            None => String::new(),
            Some(k) => format!("{}/{}/", k.as_str(), self.name),
        }
    }

    /// What the names of the input's in/ sections start with: in/, after
    /// the input's prefix. Go: InputID.InDir.
    pub fn in_dir(&self) -> String {
        format!("{}{IN}/", self.prefix())
    }

    /// What the names of the input's sections of a test's case start with:
    /// `out/<test>/<lang>/`, after the input's prefix. Go: InputID.OutDir.
    pub fn out_dir(&self, test: &TestId) -> String {
        format!("{}{OUT}/{test}/", self.prefix())
    }

    /// What the names of the sections of a file converter's product in the
    /// input start with: `via/<converter>/<lang>/`, after the input's
    /// prefix. Go: InputID.ViaDir.
    pub fn via_dir(&self, converter: &TestId) -> String {
        format!("{}{VIA}/{converter}/", self.prefix())
    }

    /// The member of the input's in/ that records the file at `p`, a path
    /// in its input view: `in/<tree>/<file>`. Go: InputID.In.
    pub fn r#in(&self, p: &str) -> Member {
        self.member(IN, &TestId::ZERO, p)
    }

    /// The member of the input that records the file at `p`, a path below a
    /// test's directory, of the test's case: `out/<test>/<lang>/<p>`. Go:
    /// InputID.Out.
    pub fn out(&self, test: &TestId, p: &str) -> Member {
        self.member(OUT, test, p)
    }

    /// The member of the input that records the file at `p`, a path in the
    /// file converter's product, of the converter's case:
    /// `via/<converter>/<lang>/<tree>/<file>`. Go: InputID.Via.
    pub fn via(&self, converter: &TestId, p: &str) -> Member {
        self.member(VIA, converter, p)
    }

    /// The one member of the input named `top`, with nothing below it:
    /// [`FLAWS`], [`PROPERTIES`], [`GAPS`] or [`DIFFERENCES`]; or a
    /// variant's [`DELETE`], a hand-written variant's [`ABOUT`], or a
    /// perturbation's [`DECLINED`]. Go: InputID.Section.
    pub fn section(&self, top: &'static str) -> Member {
        self.member(top, &TestId::ZERO, "")
    }

    fn member(&self, top: &'static str, test: &TestId, path: &str) -> Member {
        Member {
            input: self.clone(),
            top,
            test: test.clone(),
            path: path.to_owned(),
        }
    }
}

/// The input's name, as a case's name and the report write it after its
/// archive's name: "" for the base, `variant/<name>`, or
/// `perturbation/<name>/<lang>`. Go: InputID.String.
impl fmt::Display for InputId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            None => Ok(()),
            Some(InputKind::Variant) => write!(f, "{VARIANT}/{}", self.name),
            Some(InputKind::Perturbation) => {
                write!(f, "{PERTURBATION}/{}/{}", self.name, self.lang)
            }
        }
    }
}

/// Why a name breaks the grammar of an archive's names, in words. Go: the
/// errors of ParseInput, ParseMember and ParseCaseID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameError {
    /// The name is no slash path, and so no file tree's, which
    /// [`conflicts`](super::conflicts) can't compare with others. Only
    /// [`parse_member`] gives it. Go: errNotPath.
    NotPath,
    /// The name breaks another rule of the grammar, as the text says.
    Grammar(String),
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NameError::NotPath => f.write_str("the name is not a valid slash path"),
            NameError::Grammar(msg) => f.write_str(msg),
        }
    }
}

impl StdError for NameError {}

impl From<NameError> for jenny::Error {
    fn from(e: NameError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

fn grammar(msg: String) -> NameError {
    NameError::Grammar(msg)
}

/// The refusal of a variant's name that breaks the naming rule.
fn bad_variant_name(name: &str) -> NameError {
    grammar(format!(
        "the variant's name, {}, breaks the naming rule: {NAME_RULE}",
        quote(name)
    ))
}

/// Splits a name into the input its first elements name and the rest: a
/// name under `variant/<name>/` or `perturbation/<name>/<lang>/` is that
/// variant's, and any other name is the base's, whole. It checks no part of
/// the name: [`parse_member`] and [`parse_input`] do. Go: SplitInput.
pub fn split_input(name: &str) -> (InputId, &str) {
    let (top, r) = cut(name, "/");
    match top {
        VARIANT => {
            let (n, rest) = cut(r, "/");
            (InputId::variant(n), rest)
        }
        PERTURBATION => {
            let (n, r) = cut(r, "/");
            let (lang, rest) = cut(r, "/");
            (InputId::perturbation(n, lang), rest)
        }
        _ => (InputId::BASE, name),
    }
}

/// Parses an input's name, as [`InputId`]'s Display writes it: "" for the
/// base, `variant/<name>`, or `perturbation/<name>/<lang>`, with a name and
/// a language the naming rule accepts. Go: ParseInput.
pub fn parse_input(s: &str) -> Result<InputId, NameError> {
    let (id, _) = split_input(s);
    if id.to_string() != s {
        return Err(grammar(format!(
            "{} names no input: an input is the base, named \"\", a hand-written variant, named {VARIANT}/<name>, or a perturbation's variant, named {PERTURBATION}/<name>/<lang>",
            quote(s)
        )));
    }
    if !id.is_base() && !valid_name(&id.name) {
        return Err(bad_variant_name(&id.name));
    }
    if id.kind == Some(InputKind::Perturbation) && !valid_name(&id.lang) {
        return Err(grammar(format!(
            "the variant's language, {}, breaks the naming rule: {NAME_RULE}",
            quote(&id.lang)
        )));
    }
    Ok(id)
}

/// Parses a perturbation's variant as [`InputId::name_and_lang`] writes
/// it: `<name>/<lang>`, each a name the naming rule accepts. Go:
/// ParsePerturbationID.
pub fn parse_perturbation_id(s: &str) -> Result<InputId, NameError> {
    match s.split_once('/') {
        Some((name, lang)) if valid_name(name) && valid_name(lang) => {
            Ok(InputId::perturbation(name, lang))
        }
        _ => Err(grammar(format!(
            "{} names no perturbation's variant: one is written <name>/<lang>, the perturbation's name and the language of the hypercase that made it, as looped/{}, each {NAME_RULE}",
            quote(s),
            LANG.rust
        ))),
    }
}

/// A section's name, taken apart by the grammar of an archive's names: the
/// input whose section it is, its top-level name among the input's
/// sections, the test or converter whose case it is part of, with the
/// language that ran it, and the path below that. Only [`parse_member`] and
/// [`InputId`]'s methods make one.
///
/// The grammar is `in/<tree>/<file>`, `out/<test>/<lang>/<file>`,
/// `via/<converter>/<lang>/<tree>/<file>`, flaws, properties, gaps and
/// differences, each optionally after `variant/<name>/` or
/// `perturbation/<name>/<lang>/`. A hand-written variant has about and delete
/// too, and a perturbation's variant has delete and declined, but none of
/// flaws, properties, gaps and differences. The hypercase that makes a
/// perturbation's variant runs its cases, so the out/ and via/ sections under
/// `perturbation/<name>/<lang>/` are of tests in that language. Go: Member.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Member {
    input: InputId,
    /// [`IN`], [`OUT`], [`VIA`], [`FLAWS`], [`PROPERTIES`], [`GAPS`],
    /// [`DIFFERENCES`], [`ABOUT`], [`DELETE`] or [`DECLINED`].
    top: &'static str,
    /// The test of an out/, or the converter of a via/.
    test: TestId,
    /// The path below in/, `out/<test>/<lang>/` or
    /// `via/<converter>/<lang>/`.
    path: String,
}

/// Parses a section's name. It refuses a name that breaks the grammar,
/// saying how, as [`Archive::check`](super::Archive::check) says it of the
/// section. Go: ParseMember.
pub fn parse_member(name: &str) -> Result<Member, NameError> {
    if !valid_path(name) || name == "." {
        return Err(NameError::NotPath);
    }
    let (first, _) = cut(name, "/");
    if !TOP_LEVEL.contains(&first) {
        return Err(grammar(format!(
            "{first} is not one of the framework's top-level names ({})",
            top_level_list()
        )));
    }
    let (id, rest) = split_input(name);
    if let Some(kind) = id.kind {
        if !valid_name(&id.name) {
            return Err(bad_variant_name(&id.name));
        }
        let under = format!(
            "a perturbation's variant's section belongs under its name and the language of the hypercase that made it, as {PERTURBATION}/<name>/<lang>/<section>"
        );
        if kind == InputKind::Perturbation && !valid_name(&id.lang) {
            return Err(grammar(format!(
                "{under}, and the language, {}, breaks the naming rule: {NAME_RULE}",
                quote(&id.lang)
            )));
        }
        if rest.is_empty() && kind == InputKind::Perturbation {
            return Err(grammar(under));
        }
        if rest.is_empty() {
            return Err(grammar(format!(
                "a variant's section belongs under its name, as {}/<name>/<section>",
                kind.as_str()
            )));
        }
    }
    let (top, below) = cut(rest, "/");
    let m = match top {
        IN => return parse_in(id, name, below),
        OUT => parse_out(id, name, below)?,
        VIA => parse_via(id, name, below)?,
        _ => return parse_one(id, top, below),
    };
    if m.input.kind == Some(InputKind::Perturbation) && m.test.lang != m.input.lang {
        return Err(grammar(format!(
            "the hypercase that makes a perturbation's variant runs its cases, so a section under {} belongs to a test of {}, not of {}",
            m.input.prefix(),
            m.input.lang,
            m.test.lang
        )));
    }
    Ok(m)
}

/// Takes a name's part that is one section: `top` is its first element
/// below the input's prefix, and `below` what follows it. Go: the end of
/// ParseMember.
fn parse_one(id: InputId, top: &str, below: &str) -> Result<Member, NameError> {
    // The rest are one section each: the base's flaws, properties, gaps and
    // differences, which its first element's check left, and a variant's own.
    let one: &[&'static str] = match id.kind {
        None => &[FLAWS, PROPERTIES, GAPS, DIFFERENCES],
        Some(InputKind::Variant) => &[ABOUT, DELETE, FLAWS, PROPERTIES, GAPS, DIFFERENCES],
        Some(InputKind::Perturbation) => &[DELETE, DECLINED],
    };
    match (one.iter().find(|&&t| t == top), id.kind) {
        (Some(&top), _) if below.is_empty() => Ok(id.section(top)),
        (Some(_), _) => Err(grammar(format!(
            "{top} is one section, with nothing below it"
        ))),
        (None, Some(InputKind::Variant)) => Err(grammar(format!(
            "{top} is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, differences, via and out"
        ))),
        (None, _) => Err(grammar(format!(
            "{top} is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written"
        ))),
    }
}

/// The directory of a name's part below in/, out/ or via/, `rest`, as a
/// message writes it: the name less `rest`, ending in a slash, a name that
/// ends at in, out or via included. Go: dirOf.
fn dir_of(name: &str, rest: &str) -> String {
    let mut dir = name.strip_suffix(rest).unwrap_or(name).to_owned();
    if !dir.ends_with('/') {
        dir.push('/');
    }
    dir
}

/// Takes in/'s part of a name: `name` is the whole name, and `rest` its
/// part below in/. Go: Member.parseIn.
fn parse_in(id: InputId, name: &str, rest: &str) -> Result<Member, NameError> {
    let (tree, file) = cut(rest, "/");
    if file.is_empty() {
        return Err(grammar(format!(
            "an input belongs in a tree, as {}<tree>/<file>",
            dir_of(name, rest)
        )));
    }
    if tree == PARAMS_TREE {
        return Err(grammar(
            "the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none".to_owned(),
        ));
    }
    Ok(id.r#in(rest))
}

/// Takes out/'s part of a name: `name` is the whole name, and `rest` its
/// part below out/. Go: Member.parseOut.
fn parse_out(id: InputId, name: &str, rest: &str) -> Result<Member, NameError> {
    let (test, r) = cut(rest, "/");
    let (lang, file) = cut(r, "/");
    if test.is_empty() || lang.is_empty() || file.is_empty() {
        return Err(grammar(format!(
            "an output belongs under its test and the language of the hypercase that ran it, as {}<test>/<lang>/<file>",
            dir_of(name, rest)
        )));
    }
    if !valid_name(lang) {
        return Err(bad_lang(lang));
    }
    Ok(id.out(&TestId::new(test, lang), file))
}

/// The refusal of a test's language that breaks the naming rule.
fn bad_lang(lang: &str) -> NameError {
    grammar(format!(
        "the language, {}, breaks the naming rule: {NAME_RULE}",
        quote(lang)
    ))
}

/// Takes via/'s part of a name, one file of a file converter's product:
/// `name` is the whole name, and `rest` its part below via/, empty for a
/// name that ends at via. The product is an input view, laid out as an
/// archive's in/ is. Go: Member.parseVia.
fn parse_via(id: InputId, name: &str, rest: &str) -> Result<Member, NameError> {
    let prefix = dir_of(name, rest);
    let (converter, r) = cut(rest, "/");
    let (lang, file) = cut(r, "/");
    let (tree, below) = cut(file, "/");
    if converter.is_empty() || lang.is_empty() || file.is_empty() {
        return Err(grammar(format!(
            "a product belongs under its converter and the language of the hypercase that ran it, as {prefix}<converter>/<lang>/<tree>/<file>"
        )));
    }
    if !valid_name(lang) {
        return Err(bad_lang(lang));
    }
    if below.is_empty() {
        return Err(grammar(format!(
            "a product's file belongs in a tree, as {prefix}{converter}/{lang}/<tree>/<file>"
        )));
    }
    if tree == PARAMS_TREE {
        return Err(grammar(
            "the tree name params is reserved in every input view, a product's included".to_owned(),
        ));
    }
    Ok(id.via(&TestId::new(converter, lang), file))
}

impl Member {
    /// The input whose section the member is. Go: Member.Input.
    pub fn input(&self) -> &InputId {
        &self.input
    }

    /// The member's top-level name among its input's sections: [`IN`],
    /// [`OUT`], [`VIA`], [`FLAWS`], [`PROPERTIES`], [`GAPS`] or
    /// [`DIFFERENCES`]; or a variant's [`DELETE`], a hand-written variant's
    /// [`ABOUT`], or a perturbation's [`DECLINED`]. Go: Member.Top.
    pub fn top(&self) -> &'static str {
        self.top
    }

    /// The test whose case an `out/<test>/<lang>/…` member is part of, or
    /// the converter whose product a `via/<converter>/<lang>/…` member is a
    /// file of, and the zero TestId for any other member. Go: Member.Test.
    pub fn test(&self) -> &TestId {
        &self.test
    }

    /// The path of the file the member records, below in/,
    /// `out/<test>/<lang>/` or `via/<converter>/<lang>/`: a path in the
    /// input view for in/ and in the product for via/. It is "" for a
    /// member that is one section. Go: Member.Path.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The name of an update-written member in its archive's packed file in
    /// a harness directory: its name less each language, since a harness
    /// directory is one language's. The base's `out/<test>/<lang>/<file>` is
    /// `out/<test>/<file>`, a hand-written variant's
    /// `variant/<name>/via/<converter>/<lang>/<tree>/<file>` is
    /// `variant/<name>/via/<converter>/<tree>/<file>`, and a perturbation's
    /// `perturbation/<name>/<lang>/out/<test>/<lang>/<file>` is
    /// `perturbation/<name>/out/<test>/<file>`. [`parse_harness_path`]
    /// takes it back. Go: Member.HarnessPath.
    pub fn harness_path(&self) -> String {
        let prefix = self.input.harness_prefix();
        match self.top {
            IN => format!("{prefix}{IN}/{}", self.path),
            OUT | VIA => format!("{prefix}{}/{}/{}", self.top, self.test.name(), self.path),
            _ => format!("{prefix}{}", self.top),
        }
    }

    /// Whether the member is written by a person and never touched by an
    /// update: any member of the base or a hand-written variant but its
    /// out/ and via/. Go: Member.HandWritten.
    pub fn hand_written(&self) -> bool {
        self.input.kind != Some(InputKind::Perturbation) && self.top != OUT && self.top != VIA
    }
}

/// The section's name. Go: Member.String.
impl fmt::Display for Member {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.top {
            IN => write!(f, "{}{}", self.input.in_dir(), self.path),
            OUT => write!(f, "{}{}", self.input.out_dir(&self.test), self.path),
            VIA => write!(f, "{}{}", self.input.via_dir(&self.test), self.path),
            _ => write!(f, "{}{}", self.input.prefix(), self.top),
        }
    }
}

/// Which members an archive's packed file has, in a message about one it
/// has no place for, and [`parse_harness_path`]'s refusal of a name that is
/// no update-written member's. Go: NoPlace, errNoPlace.
pub const NO_PLACE: &str = "an archive's packed file has out/<test>/<file>, via/<converter>/<tree>/<file>, and perturbation/<name>/ with in/<tree>/<file>, delete, declined, out/ and via/ below it, and has out/ and via/ under variant/<name>/ too";

/// The update-written member of the name `p` in its archive's packed file
/// in a harness directory of the language `lang`, as
/// [`Member::harness_path`] gives it. It refuses a name that is no
/// update-written member's. Go: ParseHarnessPath.
pub fn parse_harness_path(lang: &str, p: &str) -> Result<Member, jenny::Error> {
    let (mut prefix, mut rest) = (String::new(), p.to_owned());
    match cut(p, "/") {
        (VARIANT, r) => {
            let (n, below) = cut(r, "/");
            (prefix, rest) = (format!("{VARIANT}/{n}/"), below.to_owned());
        }
        (PERTURBATION, r) => {
            let (n, below) = cut(r, "/");
            (prefix, rest) = (format!("{PERTURBATION}/{n}/{lang}/"), below.to_owned());
        }
        _ => {}
    }
    let (top, r) = cut(&rest, "/");
    if (top == OUT || top == VIA)
        && let Some((test, file)) = r.split_once('/')
    {
        rest = format!("{top}/{test}/{lang}/{file}");
    }
    match parse_member(&format!("{prefix}{rest}")) {
        Ok(m) if !m.hand_written() && m.harness_path() == p => Ok(m),
        _ => Err(jenny::Error::new(NO_PLACE)),
    }
}

/// A test as one language's hypercase ran it: the test's name and the
/// language, written `<name>/<lang>`, as `evaluate/rust`. The same name in
/// two languages is one test, which each language's hypercase runs. The
/// zero TestId, [`TestId::ZERO`], names no test. Only [`TestId::new`],
/// [`parse_test_id`] and [`parse_member`] make another.
///
/// Tests order by name, then by language: the fields' order, which the
/// derived Ord compares in. Go: TestID, and TestID.Compare.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TestId {
    name: String,
    lang: String,
}

impl TestId {
    /// The zero TestId, which names no test. Go: the zero TestID.
    pub const ZERO: TestId = TestId {
        name: String::new(),
        lang: String::new(),
    };

    /// The test of the given name, as the hypercase of the given language
    /// runs it. The name is one [`valid_test_name`] accepts, and the
    /// language one the naming rule does; [`parse_test_id`] checks ones
    /// written in text. Go: NewTestID.
    pub fn new(name: &str, lang: &str) -> TestId {
        TestId {
            name: name.to_owned(),
            lang: lang.to_owned(),
        }
    }

    /// The test's name. Go: TestID.Name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The language of the hypercase that runs the test. Go: TestID.Lang.
    pub fn lang(&self) -> &str {
        &self.lang
    }

    /// Whether the TestId names no test. Go: TestID.IsZero.
    pub fn is_zero(&self) -> bool {
        self.name.is_empty() && self.lang.is_empty()
    }

    /// Whether [`parse_test_id`] takes the test as its Display writes it:
    /// whether its name is one [`valid_test_name`] accepts, and its
    /// language one the naming rule accepts. Go: TestID.Valid.
    pub fn valid(&self) -> bool {
        valid_test_name(&self.name) && valid_name(&self.lang)
    }
}

/// The test as an archive's names and a case's address write it:
/// `<name>/<lang>`, or "" for the zero TestId. Go: TestID.String.
impl fmt::Display for TestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_zero() {
            return Ok(());
        }
        write!(f, "{}/{}", self.name, self.lang)
    }
}

/// Parses a test as [`TestId`]'s Display writes it: its name, a name
/// [`valid_test_name`] accepts, then `/` and the language, a name the
/// naming rule accepts. Go: ParseTestID.
pub fn parse_test_id(s: &str) -> Result<TestId, NameError> {
    let Some((name, lang)) = s.split_once('/') else {
        return Err(grammar(format!(
            "{} names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/{} or evaluate/{}",
            quote(s),
            LANG.go,
            LANG.rust
        )));
    };
    if !valid_test_name(name) {
        return Err(grammar(format!(
            "{} names no test: a test's name is {NAME_RULE}, other than {VARIANT} and {PERTURBATION}",
            quote(s)
        )));
    }
    if !valid_name(lang) {
        return Err(grammar(format!(
            "{} names no test: the language after its name is {NAME_RULE}",
            quote(s)
        )));
    }
    Ok(TestId::new(name, lang))
}

/// A case's address, as a page's link names it: its input's corpus,
/// archive and name within the archive, then `#`, then its test and the
/// language that ran it, as `sheet/twice/variant/cycle#resolve/rust`. One
/// with no test addresses the input itself, `sheet/twice/variant/cycle`, as
/// a case's name and a page's link to the input's view do. Only
/// [`CaseId::new`] and [`parse_case_id`] make one.
///
/// Addresses order by corpus, then archive, then input as [`InputId`]
/// orders them, then test as [`TestId`] orders them: the fields' order. Go:
/// CaseID.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CaseId {
    corpus: String,
    archive: String,
    input: InputId,
    test: TestId,
}

impl CaseId {
    /// The address of the case of `input` and `test` in the archive of the
    /// given name in the corpus, or, with the zero TestId, of the input. Go:
    /// NewCaseID.
    pub fn new(corpus: &str, archive: &str, input: &InputId, test: &TestId) -> CaseId {
        CaseId {
            corpus: corpus.to_owned(),
            archive: archive.to_owned(),
            input: input.clone(),
            test: test.clone(),
        }
    }

    /// The directory of the case's corpus, `testdata/<corpus>/` under its
    /// corpus root. Go: CaseID.Corpus.
    pub fn corpus(&self) -> &str {
        &self.corpus
    }

    /// The name of the case's archive, less .txtar. Go: CaseID.Archive.
    pub fn archive(&self) -> &str {
        &self.archive
    }

    /// The case's input within its archive. Go: CaseID.Input.
    pub fn input(&self) -> &InputId {
        &self.input
    }

    /// The case's test, or the zero TestId for an address of the input
    /// itself. Go: CaseID.Test.
    pub fn test(&self) -> &TestId {
        &self.test
    }
}

/// The address: `<corpus>/<archive>`, then `/<input>` for a variant, then
/// `#<test>/<lang>` unless it addresses the input itself. Go:
/// CaseID.String.
impl fmt::Display for CaseId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.corpus, self.archive)?;
        if !self.input.is_base() {
            write!(f, "/{}", self.input)?;
        }
        if !self.test.is_zero() {
            write!(f, "#{}", self.test)?;
        }
        Ok(())
    }
}

/// Parses a case's address, as [`CaseId`]'s Display writes it: a corpus's
/// directory, a name [`valid_corpus_dir`] accepts, and an archive's name,
/// one the naming rule accepts, the input's name within the archive, if not
/// the base's, then `#` and the test, as [`parse_test_id`] takes it, unless
/// it addresses the input itself. It refuses any other way of writing an
/// address. Go: ParseCaseID.
pub fn parse_case_id(s: &str) -> Result<CaseId, NameError> {
    let (input, test_name) = match s.split_once('#') {
        Some((input, test)) => (input, Some(test)),
        None => (s, None),
    };
    let (corpus, rest) = cut(input, "/");
    let (name, input) = cut(rest, "/");
    if !valid_corpus_dir(corpus) || !valid_name(name) {
        return Err(grammar(format!(
            "{} is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each {NAME_RULE}, and no corpus's directory is {CHECKS_DIR} or {REGISTRIES_DIR}",
            quote(s)
        )));
    }
    let test = match test_name {
        Some(t) => parse_test_id(t).map_err(|err| {
            grammar(format!(
                "{} is no case's address: a test follows #, and {err}",
                quote(s)
            ))
        })?,
        None => TestId::ZERO,
    };
    let id = parse_input(input)
        .map_err(|err| grammar(format!("{} is no case's address: {err}", quote(s))))?;
    let c = CaseId::new(corpus, name, &id, &test);
    let written = c.to_string();
    if written != s {
        return Err(grammar(format!(
            "{} is no case's address: the address of that case is {}",
            quote(s),
            quote(&written)
        )));
    }
    Ok(c)
}

#[cfg(test)]
mod names_test;

#[cfg(test)]
mod harnesspath_test;
