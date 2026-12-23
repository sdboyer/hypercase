// Ported from github.com/sdboyer/hypercase/internal/registry/registry.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::fmt;

use jenny::fs::Fs;
use jenny::quote::quote;
use serde::{Deserialize, Serialize};

use crate::archive::{CHECKS_DIR, NAME_RULE, valid_corpus_dir, valid_name};
use crate::internal::crosscheck;
use crate::internal::json::{self, Encoder};
use crate::internal::osfs;
use crate::internal::root::{self, CorpusRoot, Pkg, SkippedError, parse_corpus_root};
use crate::toolchain::{MANIFEST, TEST_SOURCE, TESTS_DIR};

// Each field's doc gives its JSON key, which Marshal writes and Parse
// reads: the registry's bytes keep Go's keys, Go's key order (the order of
// the fields here) and Go's format version. serde's derives give each type its
// encoding and its decoding, each field under its name in camelCase, which
// is Go's tag. A key absent from what Parse reads leaves its field at its
// default, as Go leaves a field at its zero value, and a key no field
// names is refused, as Go's decoder refuses it under DisallowUnknownFields.

/// The version of what a registry holds. It changes on any change to that.
pub const FORMAT: i64 = 16;

/// A registry's file name, in its package's `testdata/` directory. Go:
/// Name.
pub const NAME: &str = "hypercase.json";

/// The path of a package's registry, a slash path from the workspace root.
/// Go: PathOf.
pub fn path_of(p: &Pkg) -> String {
    jenny::fs::join(&[&p.testdata(), NAME])
}

/// The path a registry file would have in the directory `e` refuses as a
/// package's, a slash path from the root of the workspace `fsys` is, and
/// whether a registry file is there, as [`find_fs`] tells one, or the
/// error that keeps it from telling. No run writes such a file, and no
/// reader reads it. Go: Stray.
pub fn stray(fsys: &dyn Fs, e: &SkippedError) -> (String, Result<bool, jenny::Error>) {
    let p = jenny::fs::join(&[&e.testdata(), NAME]);
    let ok = is_file(fsys, &p);
    (p, ok)
}

/// Whether `p`, a slash path in `fsys`, is a registry file: a regular
/// file. Go: isFile.
fn is_file(fsys: &dyn Fs, p: &str) -> Result<bool, jenny::Error> {
    match fsys.stat(p) {
        Ok(fi) => Ok(fi.mode().is_regular()),
        Err(err) if err.is_not_exist() => Ok(false),
        Err(err) => Err(err),
    }
}

/// What one package registers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Registry {
    /// JSON: `format`.
    pub format: i64,
    /// The project's update variable, so a tool can print the update
    /// command. JSON: `updateVar`.
    pub update_var: String,
    /// The package's corpus root, relative to the workspace root: `.` for
    /// the workspace root itself. JSON: `corpusRoot`.
    pub corpus_root: CorpusRoot,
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
    /// The type, by its name. Go records its package's import path and its
    /// name. JSON: `goType`.
    pub go_type: String,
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
    pub input: String,
    /// The type the converter goes to. JSON: `product`.
    pub product: String,
    /// The package owns the converter's test. JSON: `owned`.
    pub owned: bool,
    /// A file converter: its product is a corpus type's input view, which
    /// each case commits under `via/<name>/`, beside the converter's case's
    /// files under `out/<name>/`. JSON: `file`.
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
    /// `via/<name>/`. Any other converter's is empty. JSON: `productFiles`.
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
    /// The type the suite consumes: [`RAW_INPUT`] for a suite over the raw
    /// input view, whose one corpus is the directory its Corpus names.
    /// JSON: `consumes`.
    pub consumes: String,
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
/// Their findings share `testdata/checks/`, so their names are one name
/// space.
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
    /// The files the cross-check compares, by path under `out/<test>/`,
    /// sorted. When it is empty, the cross-check compares every file.
    /// JSON: `files`.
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
    pub consumes: String,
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

/// What the registries say of the tests over each corpus, by corpus and
/// then test: whether the test is a file converter, whose `via/<test>/…` is
/// part of its case. A test is one when any of their entries for a
/// converter of its name over the corpus, owned or used, records a file
/// converter. Every other test they record over the corpus, a suite or a
/// converter, is none. So registries that disagree on a converter make it a
/// file converter, and a known gap keeps its `via/`. The root-package check
/// fails on each registry that makes them disagree. `hypercase strip` and
/// the root-package check both read the registries through it, so that the
/// check's advice on a known gap's `via/` is what strip does.
pub fn file_converters<'a>(
    regs: impl IntoIterator<Item = &'a Registry>,
) -> BTreeMap<String, BTreeMap<String, bool>> {
    let mut converters: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
    let mut test = |name: &str, file: bool, corpora: &[String]| {
        for c in corpora {
            let b = converters
                .entry(c.clone())
                .or_default()
                .entry(name.to_owned())
                .or_default();
            *b = *b || file;
        }
    };
    for r in regs {
        for s in &r.suites {
            test(&s.name, false, &s.corpora);
        }
        for l in &r.converters {
            test(&l.name, l.file, &l.corpora);
        }
    }
    converters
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
    /// registry declares, which the root-package check and
    /// `snapshot::create` share.
    pub fn declarations(&self) -> Vec<Declaration<'_>> {
        let mut ds = Vec::new();
        for s in &self.suites {
            if s.consumes == RAW_INPUT {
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

/// The corpus root `s` that a registry names, or, where
/// [`parse_corpus_root`] refuses it, why the registry is none. Go: the
/// refusal that decoding a Registry gives, through CorpusRoot's
/// UnmarshalText, which [`decode`] reads here only once this has accepted
/// the corpus root, so the refusal carries no position in the JSON.
fn named_root(s: &str) -> Result<CorpusRoot, jenny::Error> {
    parse_corpus_root(s)
        .map_err(|err| jenny::Error::wrap(format!("it is not a registry: {err}"), err))
}

/// Parses a registry. One of another format version is a [`FormatError`].
/// So that every reader of today's registries reads the tests and paths
/// the update writes, it refuses one the update couldn't have written: it
/// lists each suite and converter under a name of its own, each corpus's
/// directory it names is one registration admits, and a test runs over
/// each of its corpora once, and its paths are one from each, in their
/// order, and name only converters the registry lists, each once, never the
/// test itself, and none for a suite over the raw input view; each output
/// declaration records one of the statements of inputs, in a place
/// registration admits it; it lists its corpus checks, an empty list for
/// none, each under a name of its own; and it records whether each suite
/// has a probe. One that names no corpus root, or names one that
/// [`parse_corpus_root`] refuses, is refused as no registry.
///
/// What doesn't decode as a registry is refused with serde_json's text
/// after `it is not a registry: `, such as ``it is not a registry: unknown
/// field `nope`, expected one of …``, where Go's is encoding/json's.
pub fn parse(data: &[u8]) -> Result<Registry, jenny::Error> {
    let format = head_format(data)?;
    if format < 1 {
        return Err(jenny::Error::new(
            "it is not a registry: it holds no format version",
        ));
    }
    if format != FORMAT {
        return Err(format_error(format));
    }
    let head: RootHead = serde_json::from_slice(data).map_err(not_a_registry)?;
    if let Some(root) = &head.corpus_root {
        named_root(root)?;
    }
    let r = decode(data)?;
    if r.corpus_root == CorpusRoot::default() {
        return Err(jenny::Error::new(
            "it is not a registry: it names no corpus root",
        ));
    }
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
/// them refuses. [`parse_any`] applies each to every format it reads, so a
/// check of what a format after [`OLDEST`] adds needs a gate on the
/// registry's format while parse_any reads the format before it. Go:
/// parseChecks.
const PARSE_CHECKS: &[ParseCheck] = &[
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
            "{what} {}, where a corpus's directory has a name that follows the naming rule, {NAME_RULE}, other than {CHECKS_DIR}, the directory of corpus checks' findings",
            quote(dir)
        ))
    };
    for t in &r.types {
        if !valid_corpus_dir(&t.dir) {
            return Err(refused(
                format!("the corpus type {} declares the directory", t.go_type),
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
        check_paths_of(
            &converters,
            "suite",
            &s.name,
            s.consumes == RAW_INPUT,
            &s.corpora,
            &s.paths,
        )?;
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

/// The oldest format version [`parse_any`] reads. Go: Oldest.
pub const OLDEST: i64 = 16;

/// Parses a registry of any format version from [`OLDEST`] to [`FORMAT`],
/// as a tool reads the registries that other revisions committed. One of an
/// older format is given in today's form, with its own format, and is
/// refused as no registry if it holds a key a later format added. One that
/// names no corpus root, or names one that [`parse_corpus_root`] refuses,
/// is refused as no registry, as [`peek`] refuses it.
/// It refuses what [`parse`] refuses of what a registry records: each of
/// parse's checks applies. A format older than [`OLDEST`] or newer than
/// [`FORMAT`] is a [`FormatError`].
pub fn parse_any(data: &[u8]) -> Result<Registry, jenny::Error> {
    let format = head_format(data)?;
    if format < 1 {
        return Err(jenny::Error::new(
            "it is not a registry: it holds no format version",
        ));
    }
    if !(OLDEST..=FORMAT).contains(&format) {
        return Err(format_error(format));
    }
    let head: RootHead = serde_json::from_slice(data).map_err(not_a_registry)?;
    let Some(root) = &head.corpus_root else {
        return Err(jenny::Error::new(
            "it is not a registry: it names no corpus root",
        ));
    };
    let p: Presence = serde_json::from_slice(data).map_err(not_a_registry)?;
    for a in ADDED {
        if format < a.format && (a.holds)(&p) {
            return Err(jenny::Error::new(format!(
                "it is not a registry: it holds format {format}, and {}, which format {} added",
                a.key, a.format
            )));
        }
    }
    named_root(root)?;
    let r = decode(data)?;
    r.check()?;
    Ok(r)
}

/// What [`parse`] and [`parse_any`] read of a registry first, its format,
/// alone: a registry of another format is a [`FormatError`] whatever its
/// other keys are, as another format may give one of them another type.
/// Go: the anonymous struct of ParseAny's `head`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct FormatHead {
    format: i64,
}

/// The format of the registry `data`, by [`FormatHead`].
fn head_format(data: &[u8]) -> Result<i64, jenny::Error> {
    let head: FormatHead = serde_json::from_slice(data).map_err(not_a_registry)?;
    Ok(head.format)
}

/// What [`parse`] and [`parse_any`] read of a registry once they accept
/// its format: the corpus root it names, which it names none of where the
/// key is absent or null. Go: the anonymous struct of Peek, which reads
/// the format with it.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RootHead {
    corpus_root: Option<String>,
}

/// What a format version after [`OLDEST`] added to the one before it, by
/// its key, which a registry of an older format doesn't have.
struct Added {
    format: i64,
    key: &'static str,
    /// Whether a registry has the key.
    holds: fn(&Presence) -> bool,
}

/// What each format version after [`OLDEST`] added to the one before it,
/// by its key, which a registry of an older format doesn't have. No format
/// after OLDEST adds a key yet. Each format's keys are in Go's
/// `testdata/keys-<N>.txt`, which TestFormatKeys checks the table against.
/// Go: added.
const ADDED: &[Added] = &[];

/// Which of [`ADDED`]'s keys a registry has, a key given as null included.
/// It has a field for each key in ADDED. Go: presence.
#[derive(Default, Deserialize)]
struct Presence {}

/// The type a suite over the raw input view consumes, as
/// [`Suite::consumes`] names it: the archives of the one directory in its
/// corpora, with no corpus type. Go: RawInput, `"io/fs.FS"`, the name Go's
/// hypercase gives the raw input view's type, fs.FS, by its package's
/// import path and its name. Here it is the name [`std::any::type_name`]
/// gives the raw input view's type, [`View`](crate::archive::View), as
/// every type a registry names is named, and a test holds the two equal.
pub const RAW_INPUT: &str = "hypercase::archive::fs::View";

/// A corpus directory a registry declares, under the corpus root's
/// `testdata/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration<'r> {
    pub dir: String,
    /// The corpus type whose dir it is, or `None` for the corpus of a suite
    /// over the raw input. Go: `Type *Type`, into the registry.
    pub r#type: Option<&'r Type>,
}

/// What every format of a registry holds, read without its format's
/// version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// JSON: `format`.
    pub format: i64,
    /// JSON: `corpusRoot`.
    pub corpus_root: CorpusRoot,
    /// JSON: `rootPackage`.
    pub root_package: bool,
    /// The project's update variable. It is empty for a registry that holds
    /// none, as one of a later format might. JSON: `updateVar`.
    pub update_var: String,
}

/// Reads a registry's head, whatever its format, so a reader can tell
/// which corpus root a registry is of before it can read the rest. One
/// that names no corpus root, or names one that [`parse_corpus_root`]
/// refuses, is refused as no registry, but one of a newer format is a
/// [`FormatError`], since its format may record the corpus root otherwise.
pub fn peek(data: &[u8]) -> Result<Head, jenny::Error> {
    let h: PeekHead = serde_json::from_slice(data).map_err(not_a_registry)?;
    let format = h.format;
    let root = match h.corpus_root {
        None if format > FORMAT => return Err(format_error(format)),
        None => {
            return Err(jenny::Error::new(
                "it is not a registry: it names no corpus root",
            ));
        }
        Some(root) => root,
    };
    let corpus_root = match named_root(&root) {
        Err(_) if format > FORMAT => return Err(format_error(format)),
        Err(err) => return Err(err),
        Ok(c) => c,
    };
    Ok(Head {
        format,
        corpus_root,
        root_package: h.root_package,
        update_var: h.update_var,
    })
}

/// What [`peek`] reads of a registry. Go: the anonymous struct of Peek's
/// `h`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PeekHead {
    format: i64,
    corpus_root: Option<String>,
    root_package: bool,
    update_var: String,
}

/// A registry file under a workspace root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The registry file.
    pub path: String,
    /// The directory of the package it belongs to.
    pub pkg: String,
    /// That package, from the workspace root.
    pub package: Pkg,
}

/// The registries under a workspace root, sorted by path, and the walk's
/// error, which ends it: one at the registry's path, [`path_of`], of each
/// package directory [`root::packages`] gives, whether or not the package
/// has a manifest. Go: Find, which returns what it found before an error
/// with the error.
pub fn find(workspace_root: &str) -> (Vec<Found>, Option<jenny::Error>) {
    let (pkgs, err) = find_fs(&osfs::dir_fs(workspace_root));
    let found = pkgs
        .into_iter()
        .map(|p| Found {
            // Go's filepath.FromSlash, the identity on Unix.
            path: jenny::fs::join(&[workspace_root, &path_of(&p)]),
            pkg: jenny::fs::join(&[workspace_root, p.dir()]),
            package: p,
        })
        .collect();
    (found, err)
}

/// Whether `dir` is a package with tests: it holds a
/// [`MANIFEST`](crate::toolchain::MANIFEST), and its
/// [`TESTS_DIR`](crate::toolchain::TESTS_DIR) holds a file whose name ends in
/// [`TEST_SOURCE`](crate::toolchain::TEST_SOURCE), and isn't one the
/// toolchain ignores, by [`root::ignored`]. A registry in a package with no
/// tests records what no test runs. Go: HasTestFile.
pub fn has_test_file(dir: &str) -> bool {
    let manifest = jenny::fs::join(&[dir, MANIFEST.rust]);
    if !osfs::stat(&manifest).is_ok_and(|fi| fi.mode().is_regular()) {
        return false;
    }
    let Ok(entries) = osfs::read_dir(&jenny::fs::join(&[dir, TESTS_DIR])) else {
        return false;
    };
    entries.iter().any(|e| {
        let name = e.name();
        !e.is_dir() && name.ends_with(TEST_SOURCE.rust) && !root::ignored(name)
    })
}

/// [`find`] over a file system whose root is the workspace root, such as a
/// revision's tree. It returns each registry's package, and the walk's
/// error. Go: FindFS.
pub fn find_fs(fsys: &dyn Fs) -> (Vec<Pkg>, Option<jenny::Error>) {
    let (all, walk_err) = root::packages(fsys);
    let mut pkgs = Vec::new();
    for p in all {
        match is_file(fsys, &path_of(&p)) {
            Ok(true) => pkgs.push(p),
            Ok(false) => {}
            Err(err) => return (pkgs, Some(err)),
        }
    }
    (pkgs, walk_err)
}

#[cfg(test)]
mod registry_test;
