// Ported from github.com/sdboyer/hypercase/internal/registry/registry.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::fmt;
use std::rc::Rc;

use jenny::fs::{FileMode, Fs};
use jenny::quote::quote;
use serde::{Deserialize, Serialize};

use crate::archive::{
    CHECKS_DIR, NAME_RULE, REGISTRIES_DIR, is_temp, is_temp_of, valid_corpus_dir, valid_name,
};
use crate::internal::conflict;
use crate::internal::crosscheck;
use crate::internal::gitfs;
use crate::internal::json::{self, Encoder};
use crate::internal::root::{
    GIT_ENTRY, HARNESS_DIR_RULE, Harness, REGISTRIES, REGISTRY_FILE, RepoDir, compare_harness,
    harness_of, package_of_harness_dir, parse_repo_dir, top_dir,
};

use super::declared::and_list;

// Each field's doc gives its JSON key, which Marshal writes and Parse
// reads: the registry's bytes keep Go's keys, Go's key order (the order of
// the fields here) and Go's format version. serde's derives give each type its
// encoding and its decoding, each field under its name in camelCase, which
// is Go's tag. A key absent from what Parse reads leaves its field at its
// default, as Go leaves a field at its zero value, and a key no field
// names is refused, as Go's decoder refuses it under DisallowUnknownFields.

/// The version of what a registry records and of what an update writes,
/// in its harness directory, and where. It changes on any change to
/// either. Go: Format.
pub const FORMAT: i64 = 23;

/// The harness directory of the package in `pkg`, of the language `lang`,
/// where its update writes everything it writes, a slash path from the
/// repository's top: `testdata/hypercase/<lang>/<harness>`, named as
/// [`RepoDir::harness_dir`] names it. Go: DirOf.
pub fn dir_of(lang: &str, pkg: &RepoDir) -> String {
    jenny::fs::join(&[REGISTRIES, lang, &pkg.harness_dir()])
}

/// The path of the registry of the package in `pkg`, of the language
/// `lang`, a slash path from the repository's top: the `registry.json` of
/// its harness directory, as [`dir_of`] names it. Go: PathOf.
pub fn path_of(lang: &str, pkg: &RepoDir) -> String {
    jenny::fs::join(&[&dir_of(lang, pkg), REGISTRY_FILE])
}

/// The directory of the findings of the corpus checks of the package in
/// `pkg`, of the language `lang`, a slash path from the repository's top:
/// the `checks/` of its harness directory, as [`dir_of`] names it. Go:
/// FindingsOf.
pub fn findings_of(lang: &str, pkg: &RepoDir) -> String {
    jenny::fs::join(&[&dir_of(lang, pkg), CHECKS_DIR])
}

/// What one package registers. Its path gives its language, the language
/// of the hypercase that ran the package's tests and wrote it, and its
/// package, the code that registers with hypercase, so it records
/// neither. Go: Registry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Registry {
    /// JSON: `format`.
    pub format: i64,
    /// The package's corpus root, the directory its tests read their
    /// inputs under, a slash path from the repository's top. The readers of
    /// that corpus root take the registry, and no others. JSON:
    /// `corpusRoot`.
    pub corpus_root: RepoDir,
    /// The patterns of the package's test files, relative to its
    /// directory, sorted: slash paths each of whose elements is a pattern
    /// in the syntax of Go's path.Match. The
    /// language's run writes them by its toolchain's rules, so a reader
    /// knows none: a registry none of whose patterns matches a test file, a
    /// regular file or a symbolic link to one, is stale, as [`read_set`]
    /// reads it. Adding a test file changes no pattern. JSON: `testFiles`.
    pub test_files: Vec<String>,
    /// The name of the test target whose run wrote the registry, for a
    /// Rust package: a crate has one test target that calls
    /// hypercase::main, and the run of another target fails on the
    /// package's harness directory. A Go package has one test binary, so
    /// Go writes none. JSON: `target`, left out where it is empty, as Go's
    /// omitempty leaves it out.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub target: String,
    /// The update that writes the registry. JSON: `update`.
    pub update: Update,
    /// The package runs the root-package check for its corpus root. JSON:
    /// `rootPackage`.
    pub root_package: bool,
    /// The project supplies Codes, which gives the outcome of each case
    /// that wrote an error its codes. JSON: `codes`.
    pub codes: bool,
    /// The project supplies Positions, which finds where an error points:
    /// the ranges of each `error.txt` whose declaration states
    /// FromPositions. JSON: `positions`.
    pub positions: bool,
    /// The project's link patterns, which link text naming an issue to the
    /// issue. JSON: `issueLinks`.
    pub issue_links: Vec<IssueLink>,
    /// JSON: `flaws`.
    pub flaws: Vec<Flaw>,
    /// The properties the package registers, which its hypotheses classify
    /// inputs by. JSON: `properties`.
    pub properties: Vec<Property>,
    /// JSON: `types`.
    pub types: Vec<Type>,
    /// JSON: `converters`.
    pub converters: Vec<Converter>,
    /// JSON: `suites`.
    pub suites: Vec<Suite>,
    /// The corpus checks, hypotheses and cross-checks the package
    /// registers, sorted by name: an empty list for a package that
    /// registers none. JSON: `checks`. Go: a nil or a non-nil slice.
    pub checks: Option<Vec<Check>>,
}

/// The update that writes a registry: a command, and the directory to run
/// it in. The language's run that writes the registry works both out, by
/// its toolchain's rules, so a reader knows neither: it prints them, as a
/// fix that says to run the update names it, and never reads the command.
/// Go: Update.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    /// The directory to run the command in, a slash path from the
    /// repository's top. JSON: `dir`.
    pub dir: RepoDir,
    /// The command, on one line, as a shell runs it. JSON: `command`.
    pub command: String,
}

/// What an update's JSON records, as serde's derive decodes it: each key
/// absent, or null, leaves its field at its default, as Go's decoding
/// leaves a field it reads null into.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct UpdateFields {
    dir: Option<RepoDir>,
    command: Option<String>,
}

/// Null decodes as no update, the default Update, as Go's decoding leaves
/// an Update it reads null into.
impl<'de> Deserialize<'de> for Update {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Update, D::Error> {
        let f = Option::<UpdateFields>::deserialize(d)?.unwrap_or_default();
        Ok(Update {
            dir: f.dir.unwrap_or_default(),
            command: f.command.unwrap_or_default(),
        })
    }
}

/// The update as a fix says to run it: its command, then in its
/// directory, or at the repository's top. Go: Update's String method.
impl fmt::Display for Update {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.dir == top_dir() {
            write!(f, "{} at the repository's top", self.command)
        } else {
            write!(f, "{} in {}", self.command, self.dir)
        }
    }
}

/// One of the project's link patterns: a regular expression, and the
/// template of the URL that each match links to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct IssueLink {
    /// JSON: `pattern`.
    pub pattern: String,
    /// JSON: `url`.
    pub url: String,
}

/// A registered flaw.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Flaw {
    /// JSON: `name`.
    pub name: String,
    /// JSON: `description`.
    pub description: String,
}

/// A registered property.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Property {
    /// JSON: `name`.
    pub name: String,
    /// JSON: `description`.
    pub description: String,
}

/// A registered corpus type.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Type {
    /// The directory of the type's archives, under the corpus root's
    /// `testdata/`. JSON: `dir`.
    pub dir: String,
    /// JSON: `description`.
    pub description: String,
    /// The corpus type, as its language writes it, and by its full path.
    /// JSON: `type`.
    pub r#type: TypeName,
    /// JSON: `perturbations`.
    pub perturbations: Vec<Perturbation>,
}

/// One of a corpus type's perturbations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Perturbation {
    /// JSON: `name`.
    pub name: String,
    /// JSON: `description`.
    pub description: String,
    /// The flaws the perturbation gives, so a tool computes its variants'
    /// flaws without running anything. JSON: `gives`.
    pub gives: Vec<String>,
    /// The flaws the perturbation keeps. JSON: `keeps`.
    pub keeps: Vec<String>,
    /// The perturbation has a probe. JSON: `probe`.
    pub probe: bool,
    /// The package owns the perturbation, and writes and judges its variants'
    /// inputs. JSON: `owned`.
    pub owned: bool,
}

/// A registered converter, which the package owns or only uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Converter {
    /// JSON: `name`.
    pub name: String,
    /// JSON: `description`.
    pub description: String,
    /// The type the converter goes from. JSON: `input`.
    pub input: TypeName,
    /// The type the converter goes to. JSON: `product`.
    pub product: TypeName,
    /// The package owns the converter's test. JSON: `owned`.
    pub owned: bool,
    /// A file converter: its product is a corpus type's input view, which each
    /// case commits under `via/<name>/<lang>/`, beside the converter's case's
    /// files under `out/<name>/<lang>/`. JSON: `file`.
    pub file: bool,
    /// The directories of the corpus types that reach the converter's
    /// input, under the corpus root's `testdata/`. JSON: `corpora`.
    pub corpora: Vec<String>,
    /// The paths of converters the converter's input passes through, one
    /// from each of `corpora`. JSON: `paths`.
    pub paths: Vec<Path>,
    /// JSON: `outputs`.
    pub outputs: Vec<Output>,
    /// A file converter's product's files, by their paths under
    /// `via/<name>/<lang>/`. Any other converter's is empty. JSON:
    /// `productFiles`.
    pub product_files: Vec<Output>,
}

/// A registered suite.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Suite {
    /// JSON: `name`.
    pub name: String,
    /// JSON: `description`.
    pub description: String,
    /// The type the suite consumes: one spelled [`RAW_INPUT`] for a suite
    /// over the raw input view, whose one corpus is the directory its
    /// Corpus names. JSON: `consumes`.
    pub consumes: TypeName,
    /// The directories of the corpus types that reach the type the suite
    /// consumes, under the corpus root's `testdata/`. JSON: `corpora`.
    pub corpora: Vec<String>,
    /// The paths of converters the suite's input passes through, one from
    /// each of `corpora`. JSON: `paths`.
    pub paths: Vec<Path>,
    /// Whether the suite has a probe. It is an `Option` so that [`parse`]
    /// refuses a registry that doesn't say. JSON: `probe`. Go: a pointer.
    pub probe: Option<bool>,
    /// JSON: `outputs`.
    pub outputs: Vec<Output>,
    /// The suite's classifier, which refines its cases' outcomes, or
    /// `None`. JSON: `classifier`.
    pub classifier: Option<Classifier>,
}

/// The path of converters a test's input passes through from one corpus
/// type, the one path the package plans from it, or from a suite's Corpus.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Path {
    /// The corpus type's directory, or the suite's Corpus, under the corpus
    /// root's `testdata/`. JSON: `corpus`.
    pub corpus: String,
    /// The path's converters, the nearest to the test first: from a sheet
    /// to a graph, resolve, then parse. It is empty for a test that
    /// consumes the corpus type, and for a suite over its Corpus's raw
    /// input views. JSON: `converters`.
    pub converters: Vec<String>,
}

/// A corpus check, a hypothesis or a cross-check the package registers.
/// Their findings share `checks/` in the package's harness directory, so
/// their names are one name space.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Check {
    /// JSON: `name`.
    pub name: String,
    /// JSON: `description`.
    pub description: String,
    /// The hypothesis the check evaluates, or `None` for a corpus check or
    /// a cross-check. JSON: `hypothesis`, null for none.
    pub hypothesis: Option<Hypothesis>,
    /// The cross-check the check evaluates, or `None` for a corpus check or
    /// a hypothesis. JSON: `crossCheck`, null for none.
    pub cross_check: Option<CrossCheck>,
}

/// What a registered cross-check declares: that the cases of the tests it
/// pairs commit the same files for every input.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct CrossCheck {
    /// The tests the cross-check relates, two or more, in the order the
    /// cross-check gives them: all by name, or all by pattern. JSON:
    /// `tests`.
    pub tests: Vec<String>,
    /// The files the cross-check compares, by path under
    /// `out/<test>/<lang>/`, sorted. When it is empty, the cross-check
    /// compares every file. JSON: `files`.
    pub files: Vec<String>,
}

/// What a registered hypothesis declares.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Hypothesis {
    /// The property it classifies inputs by, one the registry lists. JSON:
    /// `property`.
    pub property: String,
    /// Its predicate, or `None` for none. JSON: `predicate`.
    pub predicate: Option<Predicate>,
    /// Its predictions, sorted by test. JSON: `predictions`.
    pub predictions: Vec<Prediction>,
}

/// A hypothesis's predicate, which classifies inputs by their values of
/// the type it consumes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Predicate {
    /// JSON: `description`.
    pub description: String,
    /// The type the predicate consumes. JSON: `consumes`.
    pub consumes: TypeName,
    /// The directories of the corpus types that reach the type it
    /// consumes, under the corpus root's `testdata/`. JSON: `corpora`.
    pub corpora: Vec<String>,
    /// The paths of converters the predicate's input passes through, one
    /// from each of `corpora`: the converters each polarity it gives
    /// followed. JSON: `paths`.
    pub paths: Vec<Path>,
}

/// What a hypothesis predicts of one test's cases. `p` and `anti_p` are
/// outcomes on one line, as an outcome's line gives them less its reads,
/// or "" for none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Prediction {
    /// JSON: `test`.
    pub test: String,
    /// JSON: `p`.
    pub p: String,
    /// JSON: `antiP`.
    pub anti_p: String,
    /// JSON: `sameOutcome`.
    pub same_outcome: bool,
}

/// A suite's classifier.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Classifier {
    /// JSON: `name`.
    pub name: String,
    /// JSON: `description`.
    pub description: String,
}

/// One of a test's output declarations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Output {
    /// JSON: `pattern`.
    pub pattern: String,
    /// JSON: `description`.
    pub description: String,
    /// What the declaration states its files' ranges come from:
    /// [`INPUTS_FUNC`], [`INPUTS_POSITIONS`], [`INPUTS_ALL`] or
    /// [`INPUTS_NONE`]. JSON: `inputs`.
    pub inputs: String,
}

/// [`Output::inputs`] of a declaration that maps each file with a function.
/// Go: InputsFunc.
pub const INPUTS_FUNC: &str = "func";

/// [`Output::inputs`] of a declaration that takes an `error.txt`'s ranges
/// from where the error points, through the project's Positions. Go:
/// InputsPositions.
pub const INPUTS_POSITIONS: &str = "positions";

/// [`Output::inputs`] of a declaration that maps each file to the whole
/// input view. Go: InputsAll.
pub const INPUTS_ALL: &str = "all";

/// [`Output::inputs`] of a declaration that states nothing, which fails the
/// run. Go: InputsNone.
pub const INPUTS_NONE: &str = "none";

/// What a perturbation's variant of a base that states `base` states, and the
/// flaws of `base` the perturbation neither gives nor keeps: what the
/// perturbation gives, then each flaw it keeps that the base states, in the
/// base's order. A perturbation declines a base that states a flaw it
/// neither gives nor keeps: neither lists those, and the variant, which
/// isn't made, states nothing. Go: VariantFlaws, returning `(flaws,
/// neither)`.
pub fn variant_flaws(
    gives: &[String],
    keeps: &[String],
    base: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut flaws = gives.to_vec();
    let mut neither = Vec::new();
    for p in base {
        if keeps.contains(p) {
            if !flaws.contains(p) {
                flaws.push(p.clone());
            }
        } else if !gives.contains(p) {
            neither.push(p.clone());
        }
    }
    if !neither.is_empty() {
        return (Vec::new(), neither);
    }
    (flaws, Vec::new())
}

impl Registry {
    /// The registry's bytes: indented JSON, ending with a newline, with
    /// every list sorted, so the bytes depend only on what was registered.
    /// It writes today's format, which records whether each suite has a
    /// probe: a suite whose probe is `None` is written with a null probe,
    /// which [`parse`] refuses. Go encodes with SetEscapeHTML(false) and
    /// SetIndent("", "  "), and writes an empty list as `[]`.
    pub fn marshal(&self) -> Vec<u8> {
        let mut r = self.clone();
        r.format = FORMAT;
        r.test_files = sorted(&r.test_files, String::clone);
        r.issue_links = sorted(&r.issue_links, |l| format!("{}\x00{}", l.pattern, l.url));
        r.flaws = sorted(&r.flaws, |p| p.name.clone());
        r.properties = sorted(&r.properties, |p| p.name.clone());
        let mut types = sorted(&r.types, |t| t.dir.clone());
        for t in &mut types {
            let mut trs = sorted(&t.perturbations, |tr| tr.name.clone());
            for tr in &mut trs {
                tr.gives = sorted(&tr.gives, String::clone);
                tr.keeps = sorted(&tr.keeps, String::clone);
            }
            t.perturbations = trs;
        }
        r.types = types;
        let mut converters = sorted(&r.converters, |l| l.name.clone());
        for l in &mut converters {
            l.corpora = sorted(&l.corpora, String::clone);
            l.paths = sorted(&l.paths, |p| p.corpus.clone());
            l.outputs = sorted(&l.outputs, |o| o.pattern.clone());
            l.product_files = sorted(&l.product_files, |o| o.pattern.clone());
        }
        r.converters = converters;
        let mut suites = sorted(&r.suites, |s| s.name.clone());
        for s in &mut suites {
            s.corpora = sorted(&s.corpora, String::clone);
            s.paths = sorted(&s.paths, |p| p.corpus.clone());
            s.outputs = sorted(&s.outputs, |o| o.pattern.clone());
        }
        r.suites = suites;
        let mut checks = sorted(r.checks.as_deref().unwrap_or_default(), |c| c.name.clone());
        for c in &mut checks {
            if let Some(h) = &mut c.hypothesis {
                h.predictions = sorted(&h.predictions, |p| p.test.clone());
                if let Some(p) = &mut h.predicate {
                    p.corpora = sorted(&p.corpora, String::clone);
                    p.paths = sorted(&p.paths, |p| p.corpus.clone());
                }
            }
            if let Some(cl) = &mut c.cross_check {
                cl.files = sorted(&cl.files, String::clone);
            }
        }
        r.checks = Some(checks);
        let mut enc = Encoder::new();
        enc.set_escape_html(false);
        enc.set_indent("  ");
        enc.encode(&r).expect("a Registry always encodes")
    }

    /// The registry as it stands, unsorted, as indented JSON with no
    /// newline after it, escaped as encoding/json escapes HTML: what a
    /// registry edited by hand is written as, in the order the edit gives.
    /// A list is never null: Go's nil slice, which a Vec has no
    /// counterpart of, is written `[]`, as an empty one is. The checks,
    /// which may be nil, are written `null` when they are `None`. Go:
    /// json.MarshalIndent(g, "", "  ").
    pub fn marshal_indent(&self) -> Vec<u8> {
        json::marshal_indent(self, "  ").expect("a Registry always encodes")
    }

    /// The corpus directories the registry declares: the corpora of each
    /// suite over the raw input, in the suites' order, then each corpus
    /// type's dir, in the types' order. It is the one rule of what a
    /// registry declares, which [`declare`](super::declare) merges.
    pub fn declarations(&self) -> Vec<Declaration<'_>> {
        let mut ds = Vec::new();
        for s in &self.suites {
            if s.raw() {
                for d in &s.corpora {
                    ds.push(Declaration {
                        dir: d.clone(),
                        r#type: None,
                    });
                }
            }
        }
        for t in &self.types {
            ds.push(Declaration {
                dir: t.dir.clone(),
                r#type: Some(t),
            });
        }
        ds
    }

    /// The first of [`PARSE_CHECKS`] that refuses the registry.
    fn check(&self) -> Result<(), jenny::Error> {
        for c in PARSE_CHECKS {
            (c.check)(self)?;
        }
        Ok(())
    }
}

/// A sorted copy of `s`, by `key`, keeping the order of elements of one
/// key. Go: sorted, which returns a non-nil slice, so that an empty list
/// is written as `[]`, and sortedPaths, which sorts paths by their corpus
/// and keeps each path's converters in their order, non-nil too.
fn sorted<T: Clone>(s: &[T], key: impl Fn(&T) -> String) -> Vec<T> {
    let mut out = s.to_vec();
    out.sort_by_key(|a| key(a));
    out
}

/// A registry of a format version this hypercase doesn't read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatError {
    pub format: i64,
}

/// Go: `*FormatError`'s Error method, "it holds format %d, and this
/// hypercase reads format %d".
impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "it holds format {}, and this hypercase reads format {FORMAT}",
            self.format
        )
    }
}

impl StdError for FormatError {}

impl From<FormatError> for jenny::Error {
    fn from(e: FormatError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The [`FormatError`] of a registry of the format `format`.
fn format_error(format: i64) -> jenny::Error {
    FormatError { format }.into()
}

/// `err`, of reading what is no registry: serde_json's error, after Go's
/// words. Go: `fmt.Errorf("it is not a registry: %w", err)`, of
/// encoding/json's error.
fn not_a_registry(err: serde_json::Error) -> jenny::Error {
    let err = jenny::Error::new(err.to_string());
    jenny::Error::wrap(format!("it is not a registry: {err}"), err)
}

/// `err`, why a registry's head is refused, as no registry. Go:
/// `fmt.Errorf("it is not a registry: %w", err)`.
fn no_registry(err: jenny::Error) -> jenny::Error {
    jenny::Error::wrap(format!("it is not a registry: {err}"), err)
}

/// Parses a registry. One of another format version is a [`FormatError`]. So
/// that every reader of today's registries reads the tests and paths the update
/// writes, it refuses one the update couldn't have written: it records its
/// corpus root and the patterns of its test files, as [`peek`] reads them; it
/// records its update, with a directory and a command of one line; it
/// records each type by a spelling and a path, and spells only a suite's input
/// [`RAW_INPUT`]; it lists each suite and converter under a name of its own,
/// each corpus's directory it names is one registration admits, and a test runs
/// over each of its corpora once, and its paths are one from each, in their
/// order, and name only converters the registry lists, each once, never the
/// test itself, and none for a suite over the raw input view; each output
/// declaration records one of the statements of inputs, in a place registration
/// admits it; it lists its corpus checks, an empty list for none, each under a
/// name of its own; and it records whether each suite has a probe.
///
/// What doesn't decode as a registry is refused with serde_json's text
/// after `it is not a registry: `, such as ``it is not a registry: unknown
/// field `nope`, expected one of …``, where Go's is encoding/json's.
pub fn parse(data: &[u8]) -> Result<Registry, jenny::Error> {
    peek(data)?;
    let r = decode(data)?;
    r.check()?;
    Ok(r)
}

/// One of [`parse`]'s checks of what a registry records. Go: one of
/// parseChecks' funcs.
struct ParseCheck {
    check: fn(&Registry) -> Result<(), jenny::Error>,
    /// The check's name, for the tests' messages. Go: the name
    /// runtime.FuncForPC gives the check's function.
    #[cfg_attr(not(test), allow(dead_code))]
    name: &'static str,
}

/// [`parse`]'s checks of what a registry records, in the order parse
/// applies them: the update couldn't have written a registry that one of
/// them refuses. Go: parseChecks.
const PARSE_CHECKS: &[ParseCheck] = &[
    ParseCheck {
        check: check_update,
        name: "check_update",
    },
    ParseCheck {
        check: check_type_names,
        name: "check_type_names",
    },
    ParseCheck {
        check: check_names,
        name: "check_names",
    },
    ParseCheck {
        check: check_corpus_dirs,
        name: "check_corpus_dirs",
    },
    ParseCheck {
        check: check_corpora,
        name: "check_corpora",
    },
    ParseCheck {
        check: check_paths,
        name: "check_paths",
    },
    ParseCheck {
        check: check_inputs,
        name: "check_inputs",
    },
    ParseCheck {
        check: check_checks_listed,
        name: "check_checks_listed",
    },
    ParseCheck {
        check: check_check_names,
        name: "check_check_names",
    },
    ParseCheck {
        check: check_suite_probes,
        name: "check_suite_probes",
    },
    ParseCheck {
        check: check_property_names,
        name: "check_property_names",
    },
    ParseCheck {
        check: check_hypotheses,
        name: "check_hypotheses",
    },
    ParseCheck {
        check: check_cross_checks,
        name: "check_cross_checks",
    },
];

/// The index of the one pattern among `patterns` that matches the slash
/// path `p`, in the syntax of Go's path.Match, or `None` where none does
/// or more than one does: a file that more than one declaration matches
/// can't be judged, so no declaration decides it. A pattern that isn't one
/// in that syntax matches nothing. Go: OneMatch, which gives -1 for none.
pub fn one_match<S: AsRef<str>>(patterns: &[S], p: &str) -> Option<usize> {
    let mut at = None;
    for (i, pat) in patterns.iter().enumerate() {
        if jenny::fs::r#match(pat.as_ref(), p).unwrap_or(false) {
            if at.is_some() {
                return None;
            }
            at = Some(i);
        }
    }
    at
}

/// The output file that holds a test's error. Go: errorFile.
const ERROR_FILE: &str = "error.txt";

/// The first output declaration, a suite's, a converter's or a product
/// file's, whose inputs the update couldn't have written: one that records
/// none of the four statements, [`INPUTS_POSITIONS`] on a pattern that
/// isn't error.txt or on a product file, or [`INPUTS_FUNC`] on an output
/// pattern that matches error.txt. Registration refuses each of these. Go:
/// checkInputs.
fn check_inputs(r: &Registry) -> Result<(), jenny::Error> {
    let check = |kind: &str, name: &str, what: &str, outs: &[Output]| -> Result<(), jenny::Error> {
        for o in outs {
            // Go: path.Match.
            let matches = jenny::fs::r#match(&o.pattern, ERROR_FILE).unwrap_or(false);
            match o.inputs.as_str() {
                INPUTS_ALL | INPUTS_NONE => {}
                INPUTS_FUNC => {
                    if what == "output" && matches {
                        return Err(jenny::Error::new(format!(
                            "the {kind} {name} declares the {what} {} with inputs {}, and the pattern matches {ERROR_FILE}, where {ERROR_FILE}'s ranges come from Positions or the whole input view, never from a function",
                            o.pattern,
                            quote(&o.inputs)
                        )));
                    }
                }
                INPUTS_POSITIONS => {
                    if what != "output" || o.pattern != ERROR_FILE {
                        return Err(jenny::Error::new(format!(
                            "the {kind} {name} declares the {what} {} with inputs {}, where only an output whose pattern is {ERROR_FILE} takes its ranges from Positions",
                            o.pattern,
                            quote(&o.inputs)
                        )));
                    }
                }
                _ => {
                    return Err(jenny::Error::new(format!(
                        "the {kind} {name} declares the {what} {} with inputs {}, where a registry records {}, {}, {} or {}",
                        o.pattern,
                        quote(&o.inputs),
                        quote(INPUTS_FUNC),
                        quote(INPUTS_POSITIONS),
                        quote(INPUTS_ALL),
                        quote(INPUTS_NONE)
                    )));
                }
            }
        }
        Ok(())
    };
    for s in &r.suites {
        check("suite", &s.name, "output", &s.outputs)?;
    }
    for l in &r.converters {
        check("converter", &l.name, "output", &l.outputs)?;
        check("converter", &l.name, "product file", &l.product_files)?;
    }
    Ok(())
}

/// The first of a registry's test file patterns the update couldn't have
/// written, and a registry that records none: a pattern that isn't a slash
/// path relative to the package's directory,
/// [`valid_path`](jenny::fs::valid_path)'s, other than `.`, one of whose
/// elements isn't a pattern in the syntax of Go's path.Match, and one
/// listed twice. Go: testFilesError.
fn test_files_error(ps: &[String]) -> Result<(), jenny::Error> {
    if ps.is_empty() {
        return Err(jenny::Error::new(
            "the registry records no test file patterns, where a registry records the patterns of its package's test files",
        ));
    }
    for (i, p) in ps.iter().enumerate() {
        if !valid_test_files(p) {
            return Err(jenny::Error::new(format!(
                "the registry records the test file pattern {}, where each is a slash path relative to the package's directory, other than ., each of whose elements is a pattern in the syntax of path.Match",
                quote(p)
            )));
        }
        if ps[..i].contains(p) {
            return Err(jenny::Error::new(format!(
                "the registry records the test file pattern {p} twice, where it records each once"
            )));
        }
    }
    Ok(())
}

/// Whether `p` is a test file pattern a registry records, as
/// [`test_files_error`] says. Go: validTestFiles.
fn valid_test_files(p: &str) -> bool {
    if !jenny::fs::valid_path(p) || p == "." {
        return false;
    }
    p.split('/').all(|e| jenny::fs::r#match(e, "").is_ok())
}

/// A type a registry names, and what names it, as a refusal says: "the
/// input of the converter parse". `suite` records a suite's input, the one
/// type that may be the raw input view. Go: namedType.
pub(super) struct NamedType<'r> {
    pub(super) what: String,
    pub(super) r#type: &'r TypeName,
    pub(super) suite: bool,
}

impl Registry {
    /// Each type the registry names, as often as it names it: each corpus
    /// type, each suite's input, each converter's input and product, and
    /// each predicate's input, in that order. Go: Registry.namedTypes.
    pub(super) fn named_types(&self) -> Vec<NamedType<'_>> {
        let mut out = Vec::new();
        for t in &self.types {
            out.push(NamedType {
                what: format!("the corpus type of testdata/{}/", t.dir),
                r#type: &t.r#type,
                suite: false,
            });
        }
        for s in &self.suites {
            out.push(NamedType {
                what: format!("the input of the suite {}", s.name),
                r#type: &s.consumes,
                suite: true,
            });
        }
        for l in &self.converters {
            out.push(NamedType {
                what: format!("the input of the converter {}", l.name),
                r#type: &l.input,
                suite: false,
            });
            out.push(NamedType {
                what: format!("the product of the converter {}", l.name),
                r#type: &l.product,
                suite: false,
            });
        }
        for c in self.checks.iter().flatten() {
            if let Some(pred) = c.hypothesis.as_ref().and_then(|h| h.predicate.as_ref()) {
                out.push(NamedType {
                    what: format!("the input of the predicate of the hypothesis {}", c.name),
                    r#type: &pred.consumes,
                    suite: false,
                });
            }
        }
        out
    }
}

/// A registry that records no update, and an update the update couldn't
/// have written, with no directory, or a command that is empty or more
/// than one line. Go: checkUpdate.
fn check_update(r: &Registry) -> Result<(), jenny::Error> {
    let u = &r.update;
    if *u == Update::default() {
        return Err(jenny::Error::new(
            "the registry records no update, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command",
        ));
    }
    if u.dir == RepoDir::default() {
        return Err(jenny::Error::new(
            "the registry records its update with no directory, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command",
        ));
    }
    if u.command.is_empty() {
        return Err(jenny::Error::new(
            "the registry records its update with no command, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command",
        ));
    }
    if u.command.contains(['\r', '\n']) {
        return Err(jenny::Error::new(format!(
            "the registry records its update with the command {}, of more than one line, where an update's command is one line",
            quote(&u.command)
        )));
    }
    Ok(())
}

/// The first type the registry names that the update couldn't have
/// written: one with no spelling or no path, and one spelled [`RAW_INPUT`]
/// that isn't a suite's input. Go: checkTypeNames.
fn check_type_names(r: &Registry) -> Result<(), jenny::Error> {
    for n in r.named_types() {
        if n.r#type.spelling.is_empty() || n.r#type.path.is_empty() {
            return Err(jenny::Error::new(format!(
                "the registry records {} with the spelling {} and the path {}, where a registry records each type by its spelling and its path",
                n.what,
                quote(&n.r#type.spelling),
                quote(&n.r#type.path)
            )));
        }
        if n.r#type.spelling == RAW_INPUT && !n.suite {
            return Err(jenny::Error::new(format!(
                "the registry records {} as {RAW_INPUT}, where only a suite consumes the raw input view",
                n.what
            )));
        }
    }
    Ok(())
}

/// The first name the registry lists twice among its suites and converters,
/// owned or used: registration refuses a second test, or converter, of one
/// name. Go: checkNames.
fn check_names(r: &Registry) -> Result<(), jenny::Error> {
    let mut kinds: BTreeMap<&str, &str> = BTreeMap::new(); // name → "suite" or "converter"
    let suites = r.suites.iter().map(|s| ("suite", s.name.as_str()));
    let converters = r.converters.iter().map(|l| ("converter", l.name.as_str()));
    for (kind, name) in suites.chain(converters) {
        match kinds.get(name) {
            None => {
                kinds.insert(name, kind);
            }
            Some(&was) if was == kind => {
                return Err(jenny::Error::new(format!(
                    "the registry lists the {kind} {name} twice, where each suite and converter a package registers, owned or used, has a name of its own"
                )));
            }
            Some(_) => {
                return Err(jenny::Error::new(format!(
                    "the registry lists a suite and a converter named {name}, where each suite and converter a package registers, owned or used, has a name of its own"
                )));
            }
        }
    }
    Ok(())
}

/// The first corpus's directory the registry names, as a corpus type's or
/// among the corpora of a test or a predicate, that registration refuses,
/// by [`valid_corpus_dir`]. A tool takes each as the start of an input's
/// address, which no other name can be. Go: checkCorpusDirs.
fn check_corpus_dirs(r: &Registry) -> Result<(), jenny::Error> {
    let refused = |what: String, dir: &str| {
        jenny::Error::new(format!(
            "{what} {}, where a corpus's directory has a name that follows the naming rule, {NAME_RULE}, other than {CHECKS_DIR}, the directory of corpus checks' findings, and {REGISTRIES_DIR}, that of the repository's registries",
            quote(dir)
        ))
    };
    for t in &r.types {
        if !valid_corpus_dir(&t.dir) {
            return Err(refused(
                format!("the corpus type {} declares the directory", t.r#type),
                &t.dir,
            ));
        }
    }
    let check = |kind: &str, name: &str, corpora: &[String]| -> Result<(), jenny::Error> {
        for c in corpora {
            if !valid_corpus_dir(c) {
                return Err(refused(
                    format!("the {kind} {name} runs over the corpus"),
                    c,
                ));
            }
        }
        Ok(())
    };
    for s in &r.suites {
        check("suite", &s.name, &s.corpora)?;
    }
    for l in &r.converters {
        check("converter", &l.name, &l.corpora)?;
    }
    for c in r.checks.as_deref().unwrap_or_default() {
        if let Some(p) = c.hypothesis.as_ref().and_then(|h| h.predicate.as_ref()) {
            check("predicate of the hypothesis", &c.name, &p.corpora)?;
        }
    }
    Ok(())
}

/// The first test, suite or converter, owned or used, that the registry
/// lists as running over one corpus twice. Go: checkCorpora.
fn check_corpora(r: &Registry) -> Result<(), jenny::Error> {
    let check = |kind: &str, name: &str, corpora: &[String]| -> Result<(), jenny::Error> {
        for (i, c) in corpora.iter().enumerate() {
            if corpora[..i].contains(c) {
                return Err(jenny::Error::new(format!(
                    "the {kind} {name} runs over testdata/{c}/ twice, where a registry lists each corpus a test runs over once"
                )));
            }
        }
        Ok(())
    };
    for s in &r.suites {
        check("suite", &s.name, &s.corpora)?;
    }
    for l in &r.converters {
        check("converter", &l.name, &l.corpora)?;
    }
    Ok(())
}

/// A registry that gives no list of corpus checks, which the update
/// writes, empty where the package registers none. Go: checkChecksListed.
fn check_checks_listed(r: &Registry) -> Result<(), jenny::Error> {
    if r.checks.is_none() {
        return Err(jenny::Error::new(
            "the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none",
        ));
    }
    Ok(())
}

/// The first suite of which the registry doesn't say whether it has a
/// probe, which the update records for each suite. Go: checkSuiteProbes.
fn check_suite_probes(r: &Registry) -> Result<(), jenny::Error> {
    for s in &r.suites {
        if s.probe.is_none() {
            return Err(jenny::Error::new(format!(
                "the registry doesn't say whether the suite {} has a probe, where a registry records it for each suite",
                s.name
            )));
        }
    }
    Ok(())
}

/// The first corpus check the registry lists twice: registration refuses a
/// second check of one name in a package. Go: checkCheckNames.
fn check_check_names(r: &Registry) -> Result<(), jenny::Error> {
    let checks = r.checks.as_deref().unwrap_or_default();
    for (i, c) in checks.iter().enumerate() {
        if checks[..i].iter().any(|o| o.name == c.name) {
            return Err(jenny::Error::new(format!(
                "the registry lists the corpus check {} twice, where each corpus check a package registers has a name of its own",
                c.name
            )));
        }
    }
    Ok(())
}

/// The first property the registry lists twice: registration refuses a
/// second property of one name. Go: checkPropertyNames.
fn check_property_names(r: &Registry) -> Result<(), jenny::Error> {
    for (i, p) in r.properties.iter().enumerate() {
        if r.properties[..i].iter().any(|o| o.name == p.name) {
            return Err(jenny::Error::new(format!(
                "the registry lists the property {} twice, where a package registers each property once",
                p.name
            )));
        }
    }
    Ok(())
}

/// The first hypothesis the update couldn't have written: one whose
/// property the registry doesn't list, one with no predictions, or with a
/// prediction whose test is empty, or named twice, or that predicts
/// nothing, and one whose predicate runs over a corpus twice, or whose
/// paths are not one from each corpus, naming only converters the registry
/// lists, each once. It also refuses two hypotheses whose predicates
/// classify one property. Go: checkHypotheses.
fn check_hypotheses(r: &Registry) -> Result<(), jenny::Error> {
    let converters: Vec<&str> = r.converters.iter().map(|l| l.name.as_str()).collect();
    // property → the hypothesis whose predicate classifies it
    let mut predicated: BTreeMap<&str, &str> = BTreeMap::new();
    for c in r.checks.as_deref().unwrap_or_default() {
        let Some(h) = &c.hypothesis else {
            continue;
        };
        if !r.properties.iter().any(|p| p.name == h.property) {
            return Err(jenny::Error::new(format!(
                "the hypothesis {} classifies inputs by the property {}, which the registry doesn't list, where a package registers the property of each hypothesis it registers",
                c.name, h.property
            )));
        }
        if h.predictions.is_empty() {
            return Err(jenny::Error::new(format!(
                "the hypothesis {} has no predictions, where registration refuses a hypothesis that predicts nothing",
                c.name
            )));
        }
        for (i, p) in h.predictions.iter().enumerate() {
            if p.test.is_empty() {
                return Err(jenny::Error::new(format!(
                    "the hypothesis {} has a prediction of no test, where each prediction names its test",
                    c.name
                )));
            }
            if h.predictions[..i].iter().any(|o| o.test == p.test) {
                return Err(jenny::Error::new(format!(
                    "the hypothesis {} has two predictions of {}, where a hypothesis has one prediction per test",
                    c.name, p.test
                )));
            }
            if p.p.is_empty() && p.anti_p.is_empty() && !p.same_outcome {
                return Err(jenny::Error::new(format!(
                    "the hypothesis {}'s prediction of {} predicts nothing, where registration refuses one that does",
                    c.name, p.test
                )));
            }
        }
        let Some(pred) = &h.predicate else {
            continue;
        };
        if let Some(o) = predicated.get(h.property.as_str()) {
            return Err(jenny::Error::new(format!(
                "the hypotheses {o} and {} both classify inputs by a predicate for the property {}, where a corpus root has one predicate per property",
                c.name, h.property
            )));
        }
        predicated.insert(&h.property, &c.name);
        let what = "predicate of the hypothesis";
        for (i, d) in pred.corpora.iter().enumerate() {
            if pred.corpora[..i].contains(d) {
                return Err(jenny::Error::new(format!(
                    "the {what} {} runs over testdata/{d}/ twice, where a registry lists each corpus a predicate runs over once",
                    c.name
                )));
            }
        }
        check_paths_of(
            &converters,
            what,
            &c.name,
            false,
            &pred.corpora,
            &pred.paths,
        )?;
    }
    Ok(())
}

/// The first test, suite or converter, owned or used, whose paths the
/// update couldn't have written. Go: checkPaths.
fn check_paths(r: &Registry) -> Result<(), jenny::Error> {
    let converters: Vec<&str> = r.converters.iter().map(|l| l.name.as_str()).collect();
    for s in &r.suites {
        check_paths_of(&converters, "suite", &s.name, s.raw(), &s.corpora, &s.paths)?;
    }
    for l in &r.converters {
        check_paths_of(
            &converters,
            "converter",
            &l.name,
            false,
            &l.corpora,
            &l.paths,
        )?;
    }
    Ok(())
}

/// Paths the update couldn't have written, of what is named `kind` and
/// `name`: paths not one from each of its corpora, in their order, or one
/// that names a converter not in `converters`, or one converter twice, or,
/// for a test, the test itself, or that names a converter where `raw` says
/// it runs over the raw input view. Go: checkPathsOf.
fn check_paths_of(
    converters: &[&str],
    kind: &str,
    name: &str,
    raw: bool,
    corpora: &[String],
    paths: &[Path],
) -> Result<(), jenny::Error> {
    let from: Vec<String> = paths.iter().map(|p| p.corpus.clone()).collect();
    let test = kind == "suite" || kind == "converter";
    let noun = if test { "test" } else { "predicate" };
    if from != corpora {
        return Err(jenny::Error::new(format!(
            "the {kind} {name} runs over {}, and has paths from {}, where a registry gives each {noun} one path from each corpus it runs over, in the same order",
            dir_list(corpora),
            dir_list(&from)
        )));
    }
    for p in paths {
        if raw && !p.converters.is_empty() {
            return Err(jenny::Error::new(format!(
                "the {kind} {name} consumes the raw input view, and its path from testdata/{}/ names {}, where a suite over the raw input view passes through no converter",
                p.corpus,
                p.converters.join(", ")
            )));
        }
        for (i, l) in p.converters.iter().enumerate() {
            if test && l == name {
                return Err(jenny::Error::new(format!(
                    "the {kind} {name}'s path from testdata/{}/ names the {kind} itself, where a test's path names the converters before it",
                    p.corpus
                )));
            }
            if !converters.contains(&l.as_str()) {
                return Err(jenny::Error::new(format!(
                    "the {kind} {name}'s path from testdata/{}/ names {l}, and the registry lists no converter of that name, where every converter on a {noun}'s path is one its package registers",
                    p.corpus
                )));
            }
            if p.converters[..i].contains(l) {
                return Err(jenny::Error::new(format!(
                    "the {kind} {name}'s path from testdata/{}/ names {l} twice, where a {noun}'s path names each converter before it once",
                    p.corpus
                )));
            }
        }
    }
    Ok(())
}

/// Corpus directories, as `testdata/<dir>/` each, in prose, or none. Go:
/// dirList.
fn dir_list(dirs: &[String]) -> String {
    if dirs.is_empty() {
        return "none".to_owned();
    }
    let names: Vec<String> = dirs.iter().map(|d| format!("testdata/{d}/")).collect();
    if names.len() == 1 {
        return names[0].clone();
    }
    format!(
        "{} and {}",
        names[..names.len() - 1].join(", "),
        names[names.len() - 1]
    )
}

/// Decodes a registry, refusing a key its [`Registry`] doesn't hold. As
/// Go's json.Decoder does, it decodes the first JSON value of `data` and
/// leaves what follows unread. Go: decode.
fn decode(data: &[u8]) -> Result<Registry, jenny::Error> {
    match serde_json::Deserializer::from_slice(data)
        .into_iter::<Registry>()
        .next()
    {
        Some(r) => r.map_err(not_a_registry),
        // Go: the io.EOF of a Decoder given no value.
        None => {
            let err = jenny::Error::new("EOF");
            Err(jenny::Error::wrap(
                format!("it is not a registry: {err}"),
                err,
            ))
        }
    }
}

/// The first cross-check the update couldn't have written: one that is
/// also a hypothesis, one that gives fewer than two tests, a test that is
/// neither a name nor a pattern, a test twice, names and patterns together
/// or `*` first, and one that lists an empty file name or a file twice.
/// Go: checkCrossChecks.
fn check_cross_checks(r: &Registry) -> Result<(), jenny::Error> {
    for c in r.checks.as_deref().unwrap_or_default() {
        let Some(cl) = &c.cross_check else {
            continue;
        };
        if c.hypothesis.is_some() {
            return Err(jenny::Error::new(format!(
                "the check {} is both a hypothesis and a cross-check, where a check is one or the other, or neither",
                c.name
            )));
        }
        if cl.tests.len() < 2 {
            return Err(jenny::Error::new(format!(
                "the cross-check {} names fewer than two tests, where a cross-check relates two tests or more",
                c.name
            )));
        }
        for (i, t) in cl.tests.iter().enumerate() {
            if !valid_name(t) && !crosscheck::is_pattern(t) {
                return Err(jenny::Error::new(format!(
                    "the cross-check {} gives the test {}, which is neither a test's name nor a pattern, where a cross-check gives each of its tests by one or the other",
                    c.name,
                    quote(t)
                )));
            }
            if cl.tests[..i].contains(t) {
                return Err(jenny::Error::new(format!(
                    "the cross-check {} gives the test {t} twice, where a cross-check gives each of its tests once",
                    c.name
                )));
            }
            if crosscheck::is_pattern(t) != crosscheck::is_pattern(&cl.tests[0]) {
                return Err(jenny::Error::new(format!(
                    "the cross-check {} gives {} and {t}, a name and a pattern, where a cross-check gives every test by name or every test by pattern",
                    c.name, cl.tests[0]
                )));
            }
        }
        if cl.tests[0] == crosscheck::STAR {
            return Err(jenny::Error::new(format!(
                "the cross-check {} gives * first, where the first pattern picks the tests the cross-check pairs and * would pick every test",
                c.name
            )));
        }
        for (i, f) in cl.files.iter().enumerate() {
            if f.is_empty() {
                return Err(jenny::Error::new(format!(
                    "the cross-check {} lists a file with no name, where each file a cross-check compares has a path",
                    c.name
                )));
            }
            if cl.files[..i].contains(f) {
                return Err(jenny::Error::new(format!(
                    "the cross-check {} lists the file {f} twice, where a cross-check lists each file it compares once",
                    c.name
                )));
            }
        }
    }
    Ok(())
}

/// The spelling of the raw input view, the type a suite over it consumes,
/// as [`Suite::consumes`] records it in every language: the archives of
/// the one directory in its corpora, with no corpus type. Its path is the
/// type of an input view in the suite's language. No type a language
/// writes is spelled so. Go: RawInput.
pub const RAW_INPUT: &str = "raw";

/// A type as a registry records it: its spelling, as its language writes
/// it, such as `*sheet.Parsed` in Go or `Box<sheet::Parsed>` in Rust, and
/// its full path, which tells it from every other type of its language,
/// such as `alloc::boxed::Box<sheets::sheet::Parsed>`. Within a language, a
/// type is its path. Go: TypeName.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct TypeName {
    /// JSON: `spelling`.
    pub spelling: String,
    /// JSON: `path`.
    pub path: String,
}

/// Names the type as a disagreement does: its spelling, then its path in
/// parentheses. Go: TypeName.String.
impl fmt::Display for TypeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.spelling, self.path)
    }
}

impl Suite {
    /// Whether the suite consumes the raw input view. Go: Suite.Raw.
    pub fn raw(&self) -> bool {
        self.consumes.spelling == RAW_INPUT
    }
}

/// A corpus directory a registry declares, under the corpus root's
/// `testdata/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration<'r> {
    pub dir: String,
    /// The corpus type whose dir it is, or `None` for the corpus of a suite
    /// over the raw input. Go: `Type *Type`, into the registry.
    pub r#type: Option<&'r Type>,
}

/// What a registry records of its package, which a reader reads before
/// the rest. Go: Head.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// The package's corpus root, a slash path from the repository's top.
    pub corpus_root: RepoDir,
    /// The patterns of the package's test files.
    pub test_files: Vec<String>,
}

/// Reads a registry's head, so a reader can tell whose registry it is, and
/// whether it is stale, before it reads the rest. It is the one reader of
/// a registry's head: [`parse`] reads it so too. It reads the format first:
/// one with none is no registry, and one of another format than [`FORMAT`]
/// is a [`FormatError`], since its format may record its head otherwise.
/// Of today's format, it refuses as no registry one that records no
/// corpus root, or a corpus root [`parse_repo_dir`] refuses, or test file
/// patterns the update couldn't have written, as [`test_files_error`]
/// says. A file that isn't JSON and has git's conflict markers, as
/// [`conflict::find`] finds them, is a [`conflict::Error`], with no path,
/// which says how to end the conflict. Go: Peek.
pub fn peek(data: &[u8]) -> Result<Head, jenny::Error> {
    let f: PeekFormat = match serde_json::from_slice(data) {
        Ok(f) => f,
        Err(err) => {
            if let Some(offset) = conflict::find(data) {
                return Err(conflict::Error {
                    path: String::new(),
                    offset,
                }
                .into());
            }
            return Err(not_a_registry(err));
        }
    };
    if f.format < 1 {
        return Err(jenny::Error::new(
            "it is not a registry: it holds no format version",
        ));
    }
    if f.format != FORMAT {
        return Err(format_error(f.format));
    }
    let h: PeekHead = serde_json::from_slice(data).map_err(not_a_registry)?;
    let Some(corpus_root) = h.corpus_root else {
        return Err(jenny::Error::new(
            "it is not a registry: it records no corpus root, where a registry records its package's corpus root, from the repository's top",
        ));
    };
    let corpus_root = parse_repo_dir(&corpus_root).map_err(|err| {
        jenny::Error::wrap(format!("it is not a registry: the corpus root {err}"), err)
    })?;
    let test_files = h.test_files.unwrap_or_default();
    test_files_error(&test_files).map_err(no_registry)?;
    Ok(Head {
        corpus_root,
        test_files,
    })
}

/// What [`peek`] reads of a registry first, its format. Go: the anonymous
/// struct of Peek's `f`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct PeekFormat {
    format: i64,
}

/// What [`peek`] reads of a registry of today's format. Go: the anonymous
/// struct of Peek's `h`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PeekHead {
    corpus_root: Option<String>,
    test_files: Option<Vec<String>>,
}

/// Why a [`Set`] refuses a registry none of whose test file patterns
/// matches a test file in its package's directory: no test compares it
/// with what the package registers, so nothing keeps it so. Each
/// language's run refuses to write such a registry, by
/// [`package_tested`], so a package has one only once its test files are
/// gone, as where the package moved to another directory. Go: StaleError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaleError {
    /// The registry's test file patterns, as it records them.
    pub patterns: Vec<String>,
}

/// Go: `*StaleError`'s Error method.
impl fmt::Display for StaleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "its test file patterns, {}, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers",
            and_list(&self.patterns)
        )
    }
}

impl StdError for StaleError {}

/// Why a [`Set`] refuses a temp file a write left in a language's
/// directory of registries, as [`is_temp`] tells one, where no write is
/// running: the write was cut short, so the file is no registry's. One in
/// the language's directory is the temp directory of a package's first
/// update, which makes the harness directory with its registry in it. Go:
/// TempError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempError;

/// Go: `*TempError`'s Error method.
impl fmt::Display for TempError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("it is a temp file left by a write that was cut short")
    }
}

impl StdError for TempError {}

impl From<TempError> for jenny::Error {
    fn from(e: TempError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// Why a [`Set`] refuses a harness directory with no `registry.json`.
/// `temp` says the directory has a temp file a write of one left, as where
/// an update wrote one there and was cut short. Go: NoRegistryError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoRegistryError {
    pub temp: bool,
}

/// Go: `*NoRegistryError`'s Error method.
impl fmt::Display for NoRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.temp {
            return write!(
                f,
                "it has no {REGISTRY_FILE}, the package's registry, only a temp file a write of it left"
            );
        }
        write!(f, "it has no {REGISTRY_FILE}, the package's registry")
    }
}

impl StdError for NoRegistryError {}

impl From<NoRegistryError> for jenny::Error {
    fn from(e: NoRegistryError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// Why a [`Set`] refuses a regular file in a language's directory under
/// `testdata/hypercase/`, where each package's registry is the
/// `registry.json` of its harness directory. `err` is the [`FormatError`]
/// of a registry of another format, or `None` for a file that is no
/// registry. Go: FlatError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatError {
    pub err: Option<FormatError>,
}

/// Go: `*FlatError`'s Error method.
impl fmt::Display for FlatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.err {
            Some(fe) => write!(
                f,
                "it is a registry, of another format: {fe}, and a language's directory has only a harness directory for each package, with the package's registry, {REGISTRY_FILE}, in it"
            ),
            None => write!(
                f,
                "it is no registry's file: a language's directory has only a harness directory for each package, with the package's registry, {REGISTRY_FILE}, in it"
            ),
        }
    }
}

/// Go: `*FlatError`'s Unwrap method.
impl StdError for FlatError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        self.err.as_ref().map(|fe| fe as &(dyn StdError + 'static))
    }
}

impl From<FlatError> for jenny::Error {
    fn from(e: FlatError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// Why a regular file in a language's directory, of the bytes `data`, is
/// no registry, as a [`FlatError`]: of another format, as [`peek`] finds
/// it, or no registry at all. Go: flat.
fn flat(data: &[u8]) -> jenny::Error {
    let err = peek(data)
        .err()
        .and_then(|err| err.find::<FormatError>().cloned());
    FlatError { err }.into()
}

/// Why a [`Set`] refuses a registry whose package's path from the
/// repository's top goes through a symbolic link, as [`package_link`]
/// finds one: a reader of the files on disk follows the link to the
/// package's test files, and a revision's tree has no files under a link,
/// so a reader of a revision finds none. Each language's run refuses to
/// write such a registry, so no update writes it. Go: LinkError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkError {
    /// The registry's package.
    pub package: RepoDir,
    /// The symbolic link, by its path from the repository's top, as the
    /// package's path names it.
    pub link: String,
}

/// Go: `*LinkError`'s Error method.
impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "its package's path, {}, goes through the symbolic link {}, and a revision's tree has no files under a link, so only a reader of the files on disk would find the package's test files",
            self.package, self.link
        )
    }
}

impl StdError for LinkError {}

impl From<LinkError> for jenny::Error {
    fn from(e: LinkError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// Why a [`Set`] refuses a registry whose package's directory is in
/// another git repository, nested in the one whose top has the registry, as
/// [`package_repo`] finds it, as where the package lies in a submodule. A
/// reader of the repository can't match its test files, nor tell whose
/// registry it is. Each language's run refuses to write such a registry, so
/// no update writes it. Go: OutsideError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideError {
    /// The registry's package.
    pub package: RepoDir,
    /// The top of the nested repository that the package's directory is
    /// in, by its path from the top, as the package's path names it.
    pub repo: String,
}

/// Go: `*OutsideError`'s Error method.
impl fmt::Display for OutsideError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "its package's directory, {}, is outside the tree it is read from, in the git repository {} nested in it, and no revision of the tree has that repository's files",
            self.package, self.repo
        )
    }
}

impl StdError for OutsideError {}

impl From<OutsideError> for jenny::Error {
    fn from(e: OutsideError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// Why a [`Set`] refuses a registry whose corpus root a reader of a
/// revision's tree can't read as a reader of the files on disk does, as
/// [`check_root`] finds it: the corpus root's path from the top goes
/// through a symbolic link, under which a revision's tree has no files, or
/// into a git repository nested in the one whose top has the registry,
/// whose files no commit has. Each language's run refuses to write such a
/// registry, so no update writes it. Go: RootError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootError {
    /// The corpus root the registry names.
    pub root: RepoDir,
    /// The symbolic link, or the top of the nested repository, that the
    /// corpus root's path goes through first. Go: Link and Repo, one of
    /// which is empty.
    pub way: Way,
}

/// Go: `*RootError`'s Error method.
impl fmt::Display for RootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.way {
            Way::Link(link) => write!(
                f,
                "its corpus root's path, {}, goes through the symbolic link {link}, and a revision's tree has no files under a link, so only a reader of the files on disk would find the corpus root's inputs",
                self.root
            ),
            Way::Repo(repo) => write!(
                f,
                "its corpus root, {}, is outside the tree it is read from, in the git repository {repo} nested in it, and no revision of the tree has that repository's files",
                self.root
            ),
        }
    }
}

impl StdError for RootError {}

impl From<RootError> for jenny::Error {
    fn from(e: RootError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// A file [`read_set`] can't take into a corpus root's set. Go: SetError.
#[derive(Clone, Debug)]
pub struct SetError {
    /// The file, by its slash path from the repository's top.
    pub path: String,
    pub why: Refusal,
    /// The registry's language and package, as the file's path names them,
    /// where `why` is no [`Refusal::Unowned`]: the update that writes the
    /// file is that package's, in that language. Go: Lang and Package.
    pub lang: String,
    pub package: RepoDir,
}

/// The file's path and why, or, for a [`conflict::Error`], which names the
/// file, why alone. Go: `*SetError`'s Error method.
impl fmt::Display for SetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.why.conflict().is_some() {
            return self.why.fmt(f);
        }
        write!(f, "{}: {}", self.path, self.why)
    }
}

/// Why a [`Set`] refuses a file. Go: SetError's Err, with its Unowned.
#[derive(Clone, Debug)]
pub enum Refusal {
    /// No update writes the file: it is no registry's file, by its place or
    /// its name, or a temp file a write left, a [`TempError`], or [`peek`]
    /// refuses it, but for git's conflict markers in a registry, which its
    /// update writes, so a reader can't tell what corpus root it names, or
    /// which update writes it, or its package's path goes through a
    /// symbolic link, a [`LinkError`], or into another repository nested in
    /// this one, an [`OutsideError`], or its corpus root is one a
    /// [`RootError`] refuses. Go: Unowned, with its Err.
    Unowned(jenny::Error),
    /// None of the registry's test file patterns matches a test file, by
    /// [`has_test_file`]. Go: a `*StaleError`.
    Stale(StaleError),
    /// [`parse`] refuses the registry, or [`peek`] gives it a
    /// [`FormatError`], or a [`conflict::Error`], with the file's path.
    Parse(jenny::Error),
}

impl Refusal {
    /// The [`FormatError`] the refusal is, through what it wraps, if it is
    /// one: a registry of another format. Go: errors.As with a
    /// `*FormatError` target, of SetError's Err.
    pub fn format_error(&self) -> Option<&FormatError> {
        match self {
            Refusal::Unowned(err) | Refusal::Parse(err) => err.find::<FormatError>(),
            Refusal::Stale(_) => None,
        }
    }

    /// The [`conflict::Error`] the refusal is, if it is one: a registry a
    /// merge left git's conflict markers in. Go: errors.As with a
    /// `*conflict.Error` target, of SetError's Err.
    pub fn conflict(&self) -> Option<&conflict::Error> {
        match self {
            Refusal::Parse(err) => err.find::<conflict::Error>(),
            Refusal::Unowned(_) | Refusal::Stale(_) => None,
        }
    }

    /// Whether no update writes the file. Go: SetError's Unowned.
    pub fn unowned(&self) -> bool {
        matches!(self, Refusal::Unowned(_))
    }
}

/// Go: SetError's Err's Error method.
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Unowned(err) | Refusal::Parse(err) => err.fmt(f),
            Refusal::Stale(e) => e.fmt(f),
        }
    }
}

/// Why [`read_set`] gives no set. Go: ReadSet's error.
#[derive(Debug)]
pub enum SetFailure {
    /// The files the set can't take, each with its refusal, in their
    /// paths' order. Go: SetErrors.
    Refused(Vec<SetError>),
    /// A directory or a file the tree can't read: what is wrong is the
    /// tree's reading, not a registry. Go: ReadSet's other errors.
    Reading(jenny::Error),
}

/// The registries of one corpus root, read once. Every reader of a corpus
/// root's registries reads them as a Set. Go: Set.
#[derive(Clone, Debug, Default)]
pub struct Set {
    /// The root's registries, in their harnesses' order, as
    /// [`compare_harness`] orders them, and by language for one harness.
    pub regs: Vec<Reg>,
    /// The corpus roots the repository's registries name, each once, in
    /// order: the set's own among them, where it has a registry, and those
    /// the archive walk of its `testdata/` passes over.
    pub roots: Vec<RepoDir>,
}

/// A registry of a [`Set`], with its language and its package, as its path
/// gives them. A Reg is a handle: its clones share the registry, as Go's
/// Reg has a pointer to it. Go: Reg.
#[derive(Clone, Debug)]
pub struct Reg {
    pub lang: String,
    /// The package's directory, a slash path from the repository's top,
    /// which names the registry's file.
    pub dir: RepoDir,
    /// The package's harness: its directory, from the corpus root the
    /// registry names.
    pub package: Harness,
    pub registry: Rc<Registry>,
}

impl Reg {
    /// The registry's slash path from the repository's top. Go: Reg's
    /// Path.
    pub fn path(&self) -> String {
        path_of(&self.lang, &self.dir)
    }
}

/// A registry whose head [`peek`] read, before its package's test files
/// are matched and the rest is parsed. Go: head.
struct Read {
    lang: String,
    pkg: RepoDir,
    h: Head,
    data: Vec<u8>,
}

/// Reads the head of each registry of the repository whose top is
/// `fsys`'s root, by [`peek`], from its `testdata/hypercase/`, for
/// [`read_set`] and [`read_roots`], and gives a [`SetError`] for each file
/// whose head it can't read, as read_set says, in the second of the pair.
/// A directory or a file `fsys` can't read is the error, and so is
/// `testdata/` or `testdata/hypercase/` as a symbolic link, which a reader
/// of the files on disk follows, and under which a revision's tree has no
/// files, so that every reader refuses the link alike. Go: readHeads.
fn read_heads(fsys: &dyn Fs, in_flight: bool) -> Result<(Vec<Read>, Vec<SetError>), jenny::Error> {
    for p in [jenny::fs::dir(REGISTRIES).as_str(), REGISTRIES] {
        match fsys.lstat(p) {
            Err(err) if err.is_not_exist() => return Ok((Vec::new(), Vec::new())),
            Err(err) => return Err(read_err(p, err)),
            Ok(fi) if fi.mode().0 & FileMode::SYMLINK.0 != 0 => {
                return Err(jenny::Error::new(format!(
                    "{p} is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it"
                )));
            }
            Ok(_) => {}
        }
    }
    let langs = fsys
        .read_dir(REGISTRIES)
        .map_err(|err| read_err(REGISTRIES, err))?;
    let mut heads = Vec::new();
    let mut errs = Vec::new();
    let unowned = |errs: &mut Vec<SetError>, p: String, err: jenny::Error| {
        errs.push(SetError {
            path: p,
            why: Refusal::Unowned(err),
            lang: String::new(),
            package: RepoDir::default(),
        })
    };
    for l in langs {
        let lp = jenny::fs::join(&[REGISTRIES, l.name()]);
        if !l.is_dir() {
            unowned(
                &mut errs,
                lp,
                jenny::Error::new(format!(
                    "it is no registry's file: {REGISTRIES} has a directory for each language, of its registries"
                )),
            );
            continue;
        }
        if !valid_name(l.name()) {
            unowned(
                &mut errs,
                lp,
                jenny::Error::new(format!(
                    "its name, {}, breaks the naming rule, {NAME_RULE}, which a language's directory of registries follows",
                    quote(l.name())
                )),
            );
            continue;
        }
        let entries = fsys.read_dir(&lp).map_err(|err| read_err(&lp, err))?;
        for f in entries {
            let fp = jenny::fs::join(&[&lp, f.name()]);
            if is_temp(f.name()) {
                if !in_flight {
                    unowned(&mut errs, fp, TempError.into());
                }
                continue;
            }
            if f.type_bits().is_regular() {
                let data = fsys.read_file(&fp).map_err(|err| read_err(&fp, err))?;
                unowned(&mut errs, fp, flat(&data));
                continue;
            }
            let pkg = match package_of_harness_dir(f.name()) {
                Some(pkg) if f.is_dir() => pkg,
                _ => {
                    unowned(
                        &mut errs,
                        fp,
                        jenny::Error::new(format!(
                            "it is no harness directory: a package's harness directory is a directory, named by {HARNESS_DIR_RULE}"
                        )),
                    );
                    continue;
                }
            };
            let rp = jenny::fs::join(&[&fp, REGISTRY_FILE]);
            match fsys.lstat(&rp) {
                Err(err) if err.is_not_exist() => {
                    let es = fsys.read_dir(&fp).map_err(|err| read_err(&fp, err))?;
                    let temp = es.iter().any(|e| is_temp_of(e.name(), REGISTRY_FILE));
                    unowned(&mut errs, fp, NoRegistryError { temp }.into());
                    continue;
                }
                Err(err) => return Err(read_err(&rp, err)),
                Ok(fi) if !fi.mode().is_regular() => {
                    unowned(
                        &mut errs,
                        rp,
                        jenny::Error::new("it is no registry: a registry is a regular file"),
                    );
                    continue;
                }
                Ok(_) => {}
            }
            let temps = fsys.read_dir(&fp).map_err(|err| read_err(&fp, err))?;
            for e in temps {
                if is_temp_of(e.name(), REGISTRY_FILE) && !in_flight {
                    unowned(
                        &mut errs,
                        jenny::fs::join(&[&fp, e.name()]),
                        TempError.into(),
                    );
                }
            }
            let data = fsys.read_file(&rp).map_err(|err| read_err(&rp, err))?;
            let h = match peek(&data) {
                Err(err) if err.find::<conflict::Error>().is_some() => {
                    let offset = err.find::<conflict::Error>().map_or(0, |ce| ce.offset);
                    errs.push(SetError {
                        path: rp.clone(),
                        why: Refusal::Parse(
                            conflict::Error {
                                path: rp,
                                offset,
                            }
                            .into(),
                        ),
                        lang: l.name().to_owned(),
                        package: pkg,
                    });
                    continue;
                }
                Err(err) if err.find::<FormatError>().is_some() => {
                    errs.push(SetError {
                        path: rp,
                        why: Refusal::Parse(err),
                        lang: l.name().to_owned(),
                        package: pkg,
                    });
                    continue;
                }
                Err(err) => {
                    unowned(&mut errs, rp, err);
                    continue;
                }
                Ok(h) => h,
            };
            heads.push(Read {
                lang: l.name().to_owned(),
                pkg,
                h,
                data,
            });
        }
    }
    Ok((heads, errs))
}

/// The corpus roots the registries of the repository whose top is `fsys`'s root
/// name, each once, in order, as a command reads them to find its corpus root,
/// by [`nearest_root`](crate::internal::root::nearest_root). It reads and
/// checks every registry, as [`read_set`] does, and refuses with
/// [`SetFailure::Refused`] each file read_set refuses, so a file no reader
/// takes fails the finding of every corpus root, as it fails every reader. Go:
/// ReadRoots.
pub fn read_roots(fsys: &dyn Fs) -> Result<Vec<RepoDir>, SetFailure> {
    Ok(read_set(fsys, &RepoDir::default(), false)?.roots)
}

/// The corpus roots `heads` name, each once, in order. Go: rootsOf.
fn roots_of(heads: &[Read]) -> Vec<RepoDir> {
    let mut roots: Vec<RepoDir> = Vec::new();
    for hd in heads {
        if !roots.contains(&hd.h.corpus_root) {
            roots.push(hd.h.corpus_root.clone());
        }
    }
    roots.sort_by(|a, b| a.dir().cmp(b.dir()));
    roots
}

/// Reads the registries of the corpus root `c`, a directory of the
/// repository whose top is `fsys`'s root, from the repository's
/// `testdata/hypercase/`: every language's, in a directory there named by
/// the language, each the `registry.json` of a harness directory named by
/// its package, as [`package_of_harness_dir`] reads the name. It walks no tree, and knows no
/// language: what it needs of a registry, the registry and its path
/// record. It reads and checks every registry there, whatever corpus root
/// it names, and takes those that name `c`, so a file it can't take fails
/// every reader of every corpus root of the repository.
///
/// Of each registry, it reads the head, by [`peek`]. One of its test file
/// patterns must match a test file in its package's directory,
/// [`check_root`] must accept its corpus root, and [`parse`] must accept the
/// whole registry. A package whose path goes through a symbolic link, as
/// [`package_link`] finds one, is a [`LinkError`], and one whose path goes
/// into a git repository nested in `fsys`, as [`package_repo`] finds one,
/// is an [`OutsideError`], whatever tree `fsys` is. A corpus root
/// check_root refuses is a [`RootError`]. A temp file a write left in a language's directory, as
/// [`is_temp`] tells one, is a [`TempError`], unless `in_flight` says that
/// writes may be running there, as during an update, where other packages
/// write: it passes over a temp file then, since it may be one of theirs. A
/// repository with no `testdata/hypercase/` has no registry.
///
/// It refuses the set with [`SetFailure::Refused`], a [`SetError`] for each
/// file it can't take, in their paths' order. One that is no registry's file,
/// by its place or its name, or a temp file, or whose head peek refuses, or
/// whose package's path goes through a link, or into a nested repository, or
/// whose corpus root check_root refuses, is [`Refusal::Unowned`], since no
/// update writes it. One none of whose patterns matches is
/// [`Refusal::Stale`], which it tells, as it tells a link, before it checks
/// the corpus root and parses the rest. One parse refuses, a [`FormatError`] among them, is
/// [`Refusal::Parse`]. A directory or a file `fsys` can't read fails it at once
/// with [`SetFailure::Reading`], which names it by its path from the
/// repository's top, since then what is wrong is the tree's reading, not a
/// registry.
///
/// It matches each package's test files within `fsys`, so a symbolic link
/// among them resolves alike whatever tree a reader reads them from. Go:
/// ReadSet.
pub fn read_set(fsys: &dyn Fs, c: &RepoDir, in_flight: bool) -> Result<Set, SetFailure> {
    let (heads, mut errs) = read_heads(fsys, in_flight).map_err(SetFailure::Reading)?;
    let mut s = Set {
        regs: Vec::new(),
        roots: roots_of(&heads),
    };
    for hd in heads {
        let p = path_of(&hd.lang, &hd.pkg);
        let link = package_link(fsys, &hd.pkg)
            .map_err(|err| SetFailure::Reading(read_err(hd.pkg.dir(), err)))?;
        if !link.is_empty() {
            let err = LinkError {
                package: hd.pkg,
                link,
            };
            errs.push(SetError {
                path: p,
                why: Refusal::Unowned(err.into()),
                lang: String::new(),
                package: RepoDir::default(),
            });
            continue;
        }
        let repo = package_repo(fsys, &hd.pkg)
            .map_err(|err| SetFailure::Reading(read_err(hd.pkg.dir(), err)))?;
        if !repo.is_empty() {
            let err = OutsideError {
                package: hd.pkg,
                repo,
            };
            errs.push(SetError {
                path: p,
                why: Refusal::Unowned(err.into()),
                lang: String::new(),
                package: RepoDir::default(),
            });
            continue;
        }
        let tested = package_tested(fsys, &hd.pkg, &hd.h.test_files)
            .map_err(|err| SetFailure::Reading(read_err(hd.pkg.dir(), err)))?;
        if !tested {
            errs.push(SetError {
                path: p,
                why: Refusal::Stale(StaleError {
                    patterns: hd.h.test_files,
                }),
                lang: hd.lang,
                package: hd.pkg,
            });
            continue;
        }
        let root_error = check_root(fsys, &hd.h.corpus_root)
            .map_err(|err| SetFailure::Reading(read_err(hd.h.corpus_root.dir(), err)))?;
        if let Some(err) = root_error {
            errs.push(SetError {
                path: p,
                why: Refusal::Unowned(err.into()),
                lang: String::new(),
                package: RepoDir::default(),
            });
            continue;
        }
        match parse(&hd.data) {
            Ok(g) => {
                if g.corpus_root == *c {
                    s.regs.push(Reg {
                        lang: hd.lang,
                        package: harness_of(c, &hd.pkg),
                        dir: hd.pkg,
                        registry: Rc::new(g),
                    })
                }
            }
            Err(err) => errs.push(SetError {
                path: p,
                why: Refusal::Parse(err),
                lang: hd.lang,
                package: hd.pkg,
            }),
        }
    }
    if !errs.is_empty() {
        errs.sort_by(|a, b| a.path.cmp(&b.path));
        return Err(SetFailure::Refused(errs));
    }
    s.regs
        .sort_by(|a, b| compare_harness(&a.package, &b.package).then_with(|| a.lang.cmp(&b.lang)));
    Ok(s)
}

/// The first directory of the path of the package in `pkg`, from the
/// repository's top, `fsys`'s root, that is a symbolic link, by its path
/// from the top, or "" where none is, or where the top of another git
/// repository comes first, as [`package_way`] finds them. It finds a link
/// alike in every tree: on disk, where a reader follows the link, and in a
/// revision's tree, which has no files under it. A language's run asks it
/// of the package it writes the registry of, and [`read_set`] of each
/// registry's package. What `fsys` can't read is the error. Go:
/// PackageLink.
pub fn package_link(fsys: &dyn Fs, pkg: &RepoDir) -> Result<String, jenny::Error> {
    Ok(match package_way(fsys, pkg)? {
        Some(Way::Link(p)) => p,
        _ => String::new(),
    })
}

/// The first directory of the path of the package in `pkg`, from the
/// repository's top, `fsys`'s root, that is the top of another git
/// repository, nested in `fsys`, by its path from the top, or "" where none
/// is, or where a symbolic link comes first, as [`package_way`] finds them.
/// It finds a repository alike in every tree: on disk, and in a working
/// tree, where a reader finds the repository's files, and in a commit's
/// tree, which has none of them. A language's run asks it of the package
/// it writes the registry of, and [`read_set`] of each registry's package.
/// What `fsys` can't read is the error. Go: PackageRepo.
pub fn package_repo(fsys: &dyn Fs, pkg: &RepoDir) -> Result<String, jenny::Error> {
    Ok(match package_way(fsys, pkg)? {
        Some(Way::Repo(p)) => p,
        _ => String::new(),
    })
}

/// Where the path of the corpus root `c`, from the top of the repository,
/// `fsys`'s root, goes through a symbolic link, or into a git repository
/// nested in `fsys`, as [`package_way`] finds them, so that a reader of the
/// files on disk would find inputs that no reader of a revision's tree
/// finds, the [`RootError`] that says so. A corpus root that is gone
/// passes, as one with no files does: git records no empty directory, so a
/// commit has no directory of a corpus root with no inputs yet. A
/// language's run asks it of the corpus root it writes a registry for, and
/// [`read_set`] of each registry's. What `fsys` can't read is the error.
/// Go: CheckRoot.
pub fn check_root(fsys: &dyn Fs, c: &RepoDir) -> Result<Option<RootError>, jenny::Error> {
    Ok(package_way(fsys, c)?.map(|way| RootError {
        root: c.clone(),
        way,
    }))
}

/// A directory of a package's path, or of a corpus root's, that every
/// reader refuses a registry for, as [`package_way`] finds it, by its path
/// from the repository's top. Go: what packageWay returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// A symbolic link.
    Link(String),
    /// The top of another git repository.
    Repo(String),
}

/// The first directory of the path of `pkg`, a package's directory or a
/// corpus root, from the repository's top, `fsys`'s root, that is a
/// symbolic link or the top of another git repository, or `None` where none
/// is. A directory of the path
/// that is gone, or is no directory, ends it. It reads each by
/// [`Fs::lstat`], which follows no link. A directory is the top of another
/// repository where a [`GIT_ENTRY`] is in it, as on disk and in a working
/// tree, and a submodule, of the mode [`gitfs::MODE_SUBMODULE`], is one in
/// a commit's tree. What `fsys` can't read is the error. Go: packageWay.
fn package_way(fsys: &dyn Fs, pkg: &RepoDir) -> Result<Option<Way>, jenny::Error> {
    if pkg.dir() == "." {
        return Ok(None);
    }
    let mut p = ".".to_owned();
    for e in pkg.dir().split('/') {
        p = jenny::fs::join(&[&p, e]);
        let fi = match fsys.lstat(&p) {
            Err(err) if err.is_not_exist() => return Ok(None),
            Err(err) => return Err(err),
            Ok(fi) => fi,
        };
        if fi.mode().0 & FileMode::SYMLINK.0 != 0 {
            return Ok(Some(Way::Link(p)));
        }
        if fi.mode().type_bits() == gitfs::MODE_SUBMODULE {
            return Ok(Some(Way::Repo(p)));
        }
        if !fi.is_dir() {
            return Ok(None);
        }
        match fsys.lstat(&jenny::fs::join(&[&p, GIT_ENTRY])) {
            Ok(_) => return Ok(Some(Way::Repo(p))),
            Err(err) if err.is_not_exist() => {}
            Err(err) => return Err(err),
        }
    }
    Ok(None)
}

/// Whether one of `patterns`, the test file patterns of a registry of the
/// package in `pkg`, matches a test file in `pkg`, a directory of the
/// repository whose top is `fsys`'s root, as [`read_set`] matches them, by
/// [`has_test_file`]. A language's run asks it of the registry it writes,
/// and read_set of each registry it reads, so a run writes no registry
/// that a reader refuses as stale. What `fsys` can't read is the error.
/// Go: PackageTested.
pub fn package_tested(
    fsys: &dyn Fs,
    pkg: &RepoDir,
    patterns: &[String],
) -> Result<bool, jenny::Error> {
    has_test_file(fsys, pkg.dir(), patterns)
}

/// The error `fsys` gave reading `p`, or a file under it, a slash path
/// from the repository's top: what failed, named by `p`, whatever tree
/// `fsys` is, and why. Go: readErr, which unwraps a `*fs.PathError` to its Err.
fn read_err(p: &str, err: jenny::Error) -> jenny::Error {
    let err = match err.find::<jenny::fs::PathError>() {
        Some(pe) => pe.err.clone(),
        None => err,
    };
    jenny::Error::wrap(format!("reading {p}: {err}"), err)
}

/// Whether one of `patterns`, a registry's test file patterns, matches a
/// test file under the directory `dir` of `fsys`, by [`match_file`]. Where
/// `dir` is gone, or is no directory, none does. Go: hasTestFile.
fn has_test_file(fsys: &dyn Fs, dir: &str, patterns: &[String]) -> Result<bool, jenny::Error> {
    match fsys.stat(dir) {
        Err(err) if err.is_not_exist() => return Ok(false),
        Err(err) => return Err(err),
        Ok(fi) if !fi.is_dir() => return Ok(false),
        Ok(_) => {}
    }
    for p in patterns {
        let elems: Vec<&str> = p.split('/').collect();
        if match_file(fsys, dir, &elems)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `elems`, the elements of a test file pattern, match a test file
/// under the directory `dir` of `fsys`: the first matches the name of an
/// entry of `dir`, by Go's path.Match, which is a test file, by
/// [`is_test_file`], where it is the last element, and else a directory,
/// under which the rest match one. An entry's kind is the one `dir` lists
/// for it, so no symbolic link to a directory takes matching out of `dir`.
/// What `fsys` can't read is the error. Go: matchFile.
fn match_file(fsys: &dyn Fs, dir: &str, elems: &[&str]) -> Result<bool, jenny::Error> {
    for e in fsys.read_dir(dir)? {
        // Parse refuses a pattern that path.Match refuses.
        if !jenny::fs::r#match(elems[0], e.name()).unwrap_or(false) {
            continue;
        }
        let name = jenny::fs::join(&[dir, e.name()]);
        if elems.len() == 1 {
            if is_test_file(fsys, &name, e.type_bits())? {
                return Ok(true);
            }
            continue;
        }
        if !e.is_dir() {
            continue;
        }
        if match_file(fsys, &name, &elems[1..])? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `name`, a file of `fsys` of the type `typ`, is a test file, one
/// each toolchain compiles: a regular file, or a symbolic link that
/// resolves to one, by [`resolves_to_file`]. What `fsys` can't read is the
/// error. Go: isTestFile.
fn is_test_file(fsys: &dyn Fs, name: &str, typ: FileMode) -> Result<bool, jenny::Error> {
    if typ.is_regular() {
        return Ok(true);
    }
    if typ.0 & FileMode::SYMLINK.0 == 0 {
        return Ok(false);
    }
    resolves_to_file(fsys, name)
}

/// How many symbolic links [`resolves_to_file`] follows before it takes
/// the links for a loop, as Linux does. Go: maxLinks.
const MAX_LINKS: usize = 40;

/// Whether `name` resolves to a regular file of `fsys`, as the operating
/// system resolves a path, an element at a time, through each symbolic
/// link, by [`Fs::lstat`] and [`Fs::read_link`], but in `fsys` alone: a
/// link whose target is absolute, or a path that leaves the root of
/// `fsys`, resolves to nothing, as does a missing file, or a loop of links.
/// What `fsys` can't read is the error. Go: resolvesToFile.
fn resolves_to_file(fsys: &dyn Fs, name: &str) -> Result<bool, jenny::Error> {
    // cur is the directory resolved so far, and todo the elements left to
    // resolve in it, the next last.
    let mut cur = ".".to_owned();
    let mut todo: Vec<String> = name.split('/').rev().map(str::to_owned).collect();
    let mut links = 0;
    while let Some(e) = todo.pop() {
        match e.as_str() {
            "" | "." => continue,
            ".." => {
                if cur == "." {
                    return Ok(false);
                }
                cur = jenny::fs::dir(&cur);
                continue;
            }
            _ => {}
        }
        let next = jenny::fs::join(&[&cur, &e]);
        let fi = match fsys.lstat(&next) {
            Err(err) if err.is_not_exist() => return Ok(false),
            Err(err) => return Err(err),
            Ok(fi) => fi,
        };
        if fi.mode().0 & FileMode::SYMLINK.0 != 0 {
            links += 1;
            if links > MAX_LINKS {
                return Ok(false);
            }
            let target = fsys.read_link(&next)?;
            if target.starts_with('/') {
                return Ok(false);
            }
            // The target is relative to the link's directory, cur.
            todo.extend(target.split('/').rev().map(str::to_owned));
        } else if todo.is_empty() {
            return Ok(fi.mode().is_regular());
        } else if !fi.is_dir() {
            return Ok(false);
        } else {
            cur = next;
        }
    }
    // name resolves to a directory, which cur is.
    Ok(false)
}

#[cfg(test)]
mod registry_test;
