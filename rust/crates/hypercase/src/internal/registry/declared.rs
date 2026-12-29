// Ported from github.com/sdboyer/hypercase/internal/registry/declared.go (25081a70).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jenny::fs::Fs;
use jenny::quote::quote;

use super::{
    Converter, Flaw, Output, Path, Perturbation, Property, RAW_INPUT, Reg, Registry, Set,
    SetFailure, Suite, Type, TypeName, Update, read_set,
};
use crate::archive::{InputId, TestId};
use crate::internal::root::{Harness, RepoDir, top_dir};

/// What the registries of one corpus root declare, merged once. Every rule
/// of which registry's entry applies is decided here, and every reader of
/// the registries takes what it needs from a Declared, none walking them on
/// its own. [`declare`] refuses registries that disagree, so where two
/// registries list one thing, they list it alike.
///
/// Its lists are in one order: the registries, and the packages of each
/// entry, in the registries' order, by harness, as
/// [`compare_harness`](crate::internal::root::compare_harness) orders them,
/// and by language for one harness; flaws and properties by name; corpora
/// by directory; tests by [`TestId`]'s order; and a corpus's perturbations
/// by [`InputId`]'s order. The entries it gives are the registries' own,
/// which no reader changes. The default Declared has no registry. Go:
/// Declared.
#[derive(Clone, Debug, Default)]
pub struct Declared {
    /// The registries, in their packages' order.
    pub regs: Vec<Reg>,
    /// The corpus roots the repository's registries name, as [`Set::roots`]
    /// gives them.
    pub roots: Vec<RepoDir>,
    /// The flaws the registries list, by name, each once.
    pub flaws: Vec<Listed<Flaw>>,
    /// The properties the registries list, by name, each once.
    pub properties: Vec<Listed<Property>>,
    /// The corpus directories the registries declare, as
    /// [`Registry::declarations`](super::Registry::declarations) gives each
    /// registry's, by directory, each once.
    pub corpora: Vec<Corpus>,
    /// The tests the registries list: each suite, and each converter a
    /// package owns or only uses, by ID, each once.
    pub tests: Vec<Test>,
    /// The type graph's nodes, by ID: the types the registries name as a
    /// corpus directory's type, a test's input or a converter's product,
    /// each type of a language once, and the types of other languages that
    /// names the project gives relate to it, as [`declare`] relates them.
    pub types: Vec<TypeNode>,
    /// The index of each of `tests`, by ID.
    test_index: BTreeMap<TestId, usize>,
    /// The index of each of `corpora`, by directory.
    corpus_index: BTreeMap<String, usize>,
    /// The index of each of `types`, by each type of theirs.
    type_index: BTreeMap<TypeKey, usize>,
}

/// An entry that one or more registries list alike, and the packages whose
/// registries list it, in their order, each by its registry, which gives
/// its language and its harness. Go: Listed.
#[derive(Clone, Debug)]
pub struct Listed<T> {
    pub entry: T,
    pub packages: Vec<Reg>,
}

/// A corpus directory the registries declare, under the corpus root's
/// `testdata/`. Go: Corpus.
#[derive(Clone, Debug)]
pub struct Corpus {
    pub dir: String,
    /// The description of the directory's corpus type, which every
    /// registry that declares it gives alike, or "" for the corpus of
    /// suites over the raw input view.
    pub description: String,
    /// The directory's corpus type in each language whose registries
    /// declare it, by language, as every registry of the language records
    /// it, or none for the corpus of suites over the raw input view.
    pub types: Vec<LangType>,
    /// The packages whose registries declare the directory, each by its
    /// registry, which gives its language and its harness.
    pub packages: Vec<Reg>,
    /// The corpus type's perturbations, each by its variant in the
    /// language of the registries that list it: one for each language of a
    /// registry that declares the type.
    pub perturbations: Vec<CorpusPerturbation>,
}

/// A corpus type's perturbation, in one language. Go: CorpusPerturbation.
#[derive(Clone, Debug)]
pub struct CorpusPerturbation {
    /// Its variant, `perturbation/<name>/<lang>`.
    pub id: InputId,
    /// The perturbation, as its owner's registry lists it.
    pub entry: Perturbation,
    /// The registry of the one package of its language that owns it, and
    /// writes and judges its variants' inputs.
    pub owner: Reg,
}

/// A test the registries list: a suite, or a converter a package owns or
/// only uses. Go: Test.
#[derive(Clone, Debug)]
pub struct Test {
    pub id: TestId,
    /// The registry of the package that owns the test, or `None` for a
    /// converter that packages only use.
    pub owner: Option<Reg>,
    /// The test's entry: the owner's, or, for a converter that packages
    /// only use, the first user's. Every registry that owns or uses the
    /// converter lists it alike, but for whether it owns it, its corpora
    /// and its paths. Go: Suite and Converter, one of them nil.
    pub entry: TestEntry,
    /// The entries of the registries that use the converter without owning
    /// it.
    pub uses: Vec<Use>,
}

/// A test's registry entry: a suite's, or a converter's. Go: Test's Suite
/// and Converter.
#[derive(Clone, Debug)]
pub enum TestEntry {
    Suite(Suite),
    Converter(Converter),
}

/// A registry's entry of a converter its package uses without owning it.
/// Go: Use.
#[derive(Clone, Debug)]
pub struct Use {
    pub reg: Reg,
    pub converter: Converter,
}

/// A type of one language, as its registries record it. Go: LangType.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LangType {
    pub lang: String,
    pub r#type: TypeName,
}

/// A node of the type graph: a type of one language, and the type of each
/// other language, if any, that names the project gives relate to it, as
/// [`declare`] relates them; or the raw input view of a corpus directory,
/// which is one in every language. Go: TypeNode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeNode {
    /// The node's name: [`raw_id`] of the directory, for a raw input view,
    /// and otherwise the language and the path of its type in the first of
    /// its languages, by name, as `go:example.com/sheet.Sheet`. A suite
    /// over the raw input view of other than one directory consumes the
    /// node [`RAW_INPUT`].
    pub id: String,
    /// Whether the node is a raw input view; `corpus` is its directory, or
    /// "" for the node [`RAW_INPUT`].
    pub raw: bool,
    pub corpus: String,
    /// Its type in each language, by language: for a raw input view, as
    /// each language's suites over it record it.
    pub types: Vec<LangType>,
}

/// The ID of the type node of the raw input view of the corpus directory
/// `dir`. Go: RawID.
pub fn raw_id(dir: &str) -> String {
    format!("raw:{dir}")
}

/// A type as [`declare`] relates types: a type of a language, by its path,
/// or a raw input view, of every language, with no language: of a corpus
/// directory, by the directory, or of other than one, by none. Its order is
/// by language, a raw input view's first, then by path, then by directory.
/// Go: typeKey, and compareKeys its order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TypeKey {
    lang: String,
    path: String,
    dir: String,
    raw: bool,
}

impl TypeKey {
    /// A type of the language `lang`, by its path.
    fn typed(lang: &str, path: &str) -> TypeKey {
        TypeKey {
            lang: lang.to_owned(),
            path: path.to_owned(),
            dir: String::new(),
            raw: false,
        }
    }

    /// The raw input view of the corpus directory `dir`, or, for "", of
    /// other than one.
    fn raw(dir: &str) -> TypeKey {
        TypeKey {
            lang: String::new(),
            path: String::new(),
            dir: dir.to_owned(),
            raw: true,
        }
    }

    /// The ID of the node whose first type the key is. Go: typeKey.id.
    fn id(&self) -> String {
        match (self.raw, self.dir.is_empty()) {
            (true, false) => raw_id(&self.dir),
            (true, true) => RAW_INPUT.to_owned(),
            (false, _) => format!("{}:{}", self.lang, self.path),
        }
    }
}

/// The key of the type a test consumes, and the type, as its registry
/// records it. Go: inputKey.
fn input_key(t: &Test) -> (TypeKey, &TypeName) {
    match &t.entry {
        TestEntry::Suite(s) if s.raw() => {
            let dir = match s.corpora.as_slice() {
                [one] => one.as_str(),
                _ => "",
            };
            (TypeKey::raw(dir), &s.consumes)
        }
        TestEntry::Suite(s) => (TypeKey::typed(t.id.lang(), &s.consumes.path), &s.consumes),
        TestEntry::Converter(l) => (TypeKey::typed(t.id.lang(), &l.input.path), &l.input),
    }
}

/// The key of a converter's product, or `None` for a suite.
fn product_key(t: &Test) -> Option<(TypeKey, &TypeName)> {
    t.converter()
        .map(|l| (TypeKey::typed(t.id.lang(), &l.product.path), &l.product))
}

impl Test {
    /// "suite" for a suite, and "converter" for a converter. Go: Test.Kind.
    pub fn kind(&self) -> &'static str {
        match self.entry {
            TestEntry::Suite(_) => "suite",
            TestEntry::Converter(_) => "converter",
        }
    }

    /// The registries that list the test: its owner's, or, for a converter
    /// that packages only use, every user's, in their order. Go: Test.Regs.
    pub fn regs(&self) -> Vec<&Reg> {
        match &self.owner {
            Some(g) => vec![g],
            None => self.uses.iter().map(|u| &u.reg).collect(),
        }
    }

    /// The test's description: its suite's, or its converter's. Go:
    /// Test.Description.
    pub fn description(&self) -> &str {
        match &self.entry {
            TestEntry::Suite(s) => &s.description,
            TestEntry::Converter(l) => &l.description,
        }
    }

    /// The suite's entry, or `None` for a converter.
    pub fn suite(&self) -> Option<&Suite> {
        match &self.entry {
            TestEntry::Suite(s) => Some(s),
            TestEntry::Converter(_) => None,
        }
    }

    /// The converter's entry, or `None` for a suite.
    pub fn converter(&self) -> Option<&Converter> {
        match &self.entry {
            TestEntry::Suite(_) => None,
            TestEntry::Converter(l) => Some(l),
        }
    }

    /// The corpora the test runs over: its owner's entry's, or, for a
    /// converter that packages only use, every user's, sorted, each once.
    /// Go: Test.Corpora.
    pub fn corpora(&self) -> Vec<String> {
        match (&self.entry, &self.owner) {
            (TestEntry::Suite(s), _) => s.corpora.clone(),
            (TestEntry::Converter(l), Some(_)) => l.corpora.clone(),
            (TestEntry::Converter(_), None) => {
                let out: BTreeSet<&String> = self
                    .uses
                    .iter()
                    .flat_map(|u| &u.converter.corpora)
                    .collect();
                out.into_iter().cloned().collect()
            }
        }
    }

    /// The paths of converters the test's input passes through, one from
    /// each corpus: its owner's entry's, or, for a converter that packages
    /// only use, each user's, sorted by corpus and then by converters, each
    /// once. Go: Test.Paths.
    pub fn paths(&self) -> Vec<Path> {
        match (&self.entry, &self.owner) {
            (TestEntry::Suite(s), _) => s.paths.clone(),
            (TestEntry::Converter(l), Some(_)) => l.paths.clone(),
            (TestEntry::Converter(_), None) => {
                let out: BTreeSet<(&String, &Vec<String>)> = self
                    .uses
                    .iter()
                    .flat_map(|u| &u.converter.paths)
                    .map(|p| (&p.corpus, &p.converters))
                    .collect();
                out.into_iter()
                    .map(|(corpus, converters)| Path {
                        corpus: corpus.clone(),
                        converters: converters.clone(),
                    })
                    .collect()
            }
        }
    }
}

impl Declared {
    /// The test of an ID, or `None` where the registries list none. Go:
    /// Declared.Test.
    pub fn test(&self, id: &TestId) -> Option<&Test> {
        self.test_index.get(id).map(|&i| &self.tests[i])
    }

    /// The corpus of a directory, or `None` where the registries declare
    /// none. Go: Declared.Corpus.
    pub fn corpus(&self, dir: &str) -> Option<&Corpus> {
        self.corpus_index.get(dir).map(|&i| &self.corpora[i])
    }

    /// The node of the type a test consumes: a suite's input, or a
    /// converter's. Go: Declared.InputType.
    pub fn input_type(&self, t: &Test) -> &TypeNode {
        &self.types[self.type_index[&input_key(t).0]]
    }

    /// The node of a converter's product, or `None` for a suite. Go:
    /// Declared.ProductType.
    pub fn product_type(&self, t: &Test) -> Option<&TypeNode> {
        product_key(t).map(|(k, _)| &self.types[self.type_index[&k]])
    }

    /// The node of a corpus directory's type, or `None` for the corpus of
    /// suites over the raw input view, whose node is [`raw_id`]'s. Go:
    /// Declared.CorpusType.
    pub fn corpus_type(&self, c: &Corpus) -> Option<&TypeNode> {
        let lt = c.types.first()?;
        Some(&self.types[self.type_index[&TypeKey::typed(&lt.lang, &lt.r#type.path)]])
    }

    /// The flaw of a name, or `None` where the registries list none. Go:
    /// Declared.Flaw.
    pub fn flaw(&self, name: &str) -> Option<&Flaw> {
        let i = self
            .flaws
            .binary_search_by(|l| l.entry.name.as_str().cmp(name))
            .ok()?;
        Some(&self.flaws[i].entry)
    }

    /// The property of a name, or `None` where the registries list none.
    /// Go: Declared.Property.
    pub fn property(&self, name: &str) -> Option<&Property> {
        let i = self
            .properties
            .binary_search_by(|l| l.entry.name.as_str().cmp(name))
            .ok()?;
        Some(&self.properties[i].entry)
    }

    /// The tests a package owns over the corpus `dir`: each suite, and each
    /// converter with an owner, whose owner's entry runs it over `dir`. Go:
    /// Declared.Owned.
    pub fn owned(&self, dir: &str) -> Vec<&Test> {
        self.tests
            .iter()
            .filter(|t| t.owner.is_some() && t.corpora().iter().any(|c| c == dir))
            .collect()
    }

    /// What the registries say of the tests over the corpus `dir`, in the
    /// language of the registry that records each: whether the test is a
    /// file converter, whose `via/<test>/<lang>/…` is part of its case. It
    /// names each test an entry runs over `dir`: a suite, which is none,
    /// and a converter by any entry, owned or used, which is one where its
    /// entry says so. `hypercase strip`, the root-package check and the
    /// report read which tests are file converters through it. Go:
    /// Declared.FileConverters.
    pub fn file_converters(&self, dir: &str) -> BTreeMap<TestId, bool> {
        let mut out = BTreeMap::new();
        for t in &self.tests {
            let l = match &t.entry {
                TestEntry::Suite(s) => {
                    if s.corpora.iter().any(|c| c == dir) {
                        out.insert(t.id.clone(), false);
                    }
                    continue;
                }
                TestEntry::Converter(l) => l,
            };
            let over = (t.owner.is_some() && l.corpora.iter().any(|c| c == dir))
                || t.uses
                    .iter()
                    .any(|u| u.converter.corpora.iter().any(|c| c == dir));
            if over {
                out.insert(t.id.clone(), l.file);
            }
        }
        out
    }
}

/// A language that has registries over a corpus root, none of which records
/// the root-package check, as [`Declared::unchecked`] finds it: no run of
/// the language reports what no test there owns, and a corpus root has a
/// root package in each language whose tests run over it. Every reader of
/// the corpus root's registries but an update refuses them for it: a normal
/// run of any language, the report, the view, `hypercase strip` and
/// `snapshot::create`. A reader of any language says it, so it names no
/// language's own syntax or command. Go: RootCheckError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootCheckError {
    /// The language.
    pub lang: String,
}

/// Go: `*RootCheckError`'s Error method.
impl fmt::Display for RootCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "no {} registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it",
            self.lang
        )
    }
}

impl RootCheckError {
    /// How to end it. Go: Fix.
    pub fn fix(&self) -> String {
        format!(
            "Register the root-package check in one {} package over the corpus root, then run that package's update, which records the check in its registry.",
            self.lang
        )
    }
}

impl Declared {
    /// A [`RootCheckError`] for each language of the registries none of
    /// which records the root-package check, in the languages' order. Go:
    /// Declared.Unchecked.
    pub fn unchecked(&self) -> Vec<RootCheckError> {
        // Language → whether a registry of it records the check.
        let mut checked: BTreeMap<&str, bool> = BTreeMap::new();
        for g in &self.regs {
            *checked.entry(g.lang.as_str()).or_default() |= g.registry.root_package;
        }
        checked
            .into_iter()
            .filter(|&(_, c)| !c)
            .map(|(l, _)| RootCheckError { lang: l.to_owned() })
            .collect()
    }
}

/// What [`declare`] refuses in the registries of a corpus root: two entries
/// of one thing that differ, a test that more than one registry lists as
/// its own, or a perturbation that no package owns, or more than one does.
/// It is invalid state, and fails every reader of the registries. Go:
/// Disagreement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disagreement {
    /// What the registries disagree on, and how, on one line or more.
    pub fact: String,
    /// How to end it.
    pub fix: String,
}

/// The fact, then the fix, on the line after it. Go: Disagreement.Error.
impl fmt::Display for Disagreement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}\n{}", self.fact, self.fix)
    }
}

/// The disagreements [`declare`] finds, in the order it checks them, at
/// least one. Go: Disagreements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disagreements(pub Vec<Disagreement>);

/// Each disagreement, as it says itself, one after another, each on lines
/// of its own. Go: Disagreements.Error.
impl fmt::Display for Disagreements {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lines: Vec<String> = self.0.iter().map(Disagreement::to_string).collect();
        f.write_str(&lines.join("\n"))
    }
}

/// Why [`read_declared`] gives no [`Declared`]. Go: ReadDeclared's error.
#[derive(Debug)]
pub enum DeclaredFailure {
    /// [`read_set`] gives no set.
    Set(SetFailure),
    /// [`declare`] refuses the set's registries.
    Disagree(Disagreements),
}

/// Reads the registries of the corpus root `c`, a directory of the
/// repository whose top is `fsys`'s root, as [`read_set`] does, with
/// writes in flight there or not, and merges them, as [`declare`] does.
/// Go: ReadDeclared.
pub fn read_declared(
    fsys: &dyn Fs,
    c: &RepoDir,
    in_flight: bool,
) -> Result<Declared, DeclaredFailure> {
    let s = read_set(fsys, c, in_flight).map_err(DeclaredFailure::Set)?;
    declare(s).map_err(DeclaredFailure::Disagree)
}

/// Merges a set's registries, and refuses them with [`Disagreements`] where
/// they disagree. It checks, in this order:
///   - that the registries of one language whose updates run in one
///     directory record one command, as [`update_commands`] words it. Where
///     they record two or more, those are the only disagreements it gives,
///     since the fix of every other says to run each registry's update;
///   - that each test, by its name and language, belongs to one package:
///     as a suite or a converter it owns, or, to every package that uses it
///     together, as a converter no package owns;
///   - that each corpus directory has one corpus type in each language, or
///     is the corpus of suites over the raw input view in every language,
///     and that its type has one description in every language;
///   - that each perturbation of a corpus type, in the language of each
///     registry that lists it, is owned by one package of that language;
///   - that each flaw, and each property, has one entry;
///   - that every registry that owns or uses a converter lists it alike,
///     but for whether it owns it, its corpora and its paths;
///   - that each type of a language, by its path, has one spelling;
///   - that a test of one name in more than one language is a suite in
///     each or a converter in each;
///   - that a test of one name in more than one language, a suite in each
///     or a converter in each, is declared alike in every language: its
///     description and its output declarations;
///   - that a suite of one name in more than one language, over raw input
///     views in each, runs over the same corpora in every language: those
///     are its input, as a typed suite's type is;
///   - that a perturbation of one name over one corpus directory in more
///     than one language is declared alike in every language: its
///     description and the flaws it gives and keeps;
///   - that the names the project gives relate at most one type of each
///     language, as [`Declared::relate_types`] relates them.
///
/// Go: Declare.
pub fn declare(s: Set) -> Result<Declared, Disagreements> {
    let es = update_commands(&s.regs);
    if !es.is_empty() {
        return Err(Disagreements(es));
    }
    let mut d = Declared {
        regs: s.regs,
        roots: s.roots,
        ..Declared::default()
    };
    let mut es = Vec::new();
    es.extend(d.declare_tests());
    es.extend(d.declare_corpora());
    let differ;
    (d.flaws, differ) = alike(&d.regs, |r| &r.flaws, |f| &f.name);
    for name in &differ {
        es.push(entries_differ(
            "flaw",
            name,
            &d.flaws,
            |f| &f.name,
            |f| &f.description,
        ));
    }
    let differ;
    (d.properties, differ) = alike(&d.regs, |r| &r.properties, |p| &p.name);
    for name in &differ {
        es.push(entries_differ(
            "property",
            name,
            &d.properties,
            |p| &p.name,
            |p| &p.description,
        ));
    }
    es.extend(d.converter_entries());
    es.extend(d.declare_spellings());
    es.extend(d.test_kinds());
    es.extend(d.test_declarations());
    es.extend(d.raw_corpora());
    es.extend(d.perturbation_declarations());
    es.extend(d.relate_types());
    if !es.is_empty() {
        return Err(Disagreements(es));
    }
    Ok(d)
}

/// Refuses the registries of one language whose updates run in one
/// directory but record different commands. The packages there are of one
/// module, or one workspace, which has one update, rewriting each of their
/// registries: with two, each rewrites only the registries that record it,
/// and the tests of the others fail. Go: updateCommands.
fn update_commands(regs: &[Reg]) -> Vec<Disagreement> {
    // where updates run → each command → the registries that record it
    let mut commands: BTreeMap<(&str, &RepoDir), BTreeMap<&str, Vec<String>>> = BTreeMap::new();
    for g in regs {
        let u = &g.registry.update;
        commands
            .entry((g.lang.as_str(), &u.dir))
            .or_default()
            .entry(u.command.as_str())
            .or_default()
            .push(g.path());
    }
    let mut es = Vec::new();
    for ((lang, dir), cs) in &commands {
        if cs.len() < 2 {
            continue;
        }
        let each: Vec<String> = cs
            .iter()
            .map(|(c, paths)| format!("{c}, in {}", and_list(paths)))
            .collect();
        let at = if **dir == top_dir() {
            "at the repository's top".to_owned()
        } else {
            format!("in {dir}")
        };
        es.push(Disagreement {
            fact: format!(
                "the {lang} registries whose updates run {at} record different commands: {}.",
                each.join("; ")
            ),
            fix: "Packages whose updates run in one directory have one update, which rewrites each of their registries: give them one decl.Project, and run its update.".to_owned(),
        });
    }
    es
}

/// The updates `regs` record, each once, in the order of the first
/// registry that records it. Each registry records the update its
/// language's run works out, so registries of other languages, or of other
/// modules, record other updates. Go: Updates.
pub fn updates(regs: &[Reg]) -> Vec<Update> {
    let mut us: Vec<Update> = Vec::new();
    for g in regs {
        if !us.contains(&g.registry.update) {
            us.push(g.registry.update.clone());
        }
    }
    us
}

/// Says to run updates, as a fix says it: run, then each update, as
/// [`Update`]'s Display names it, in their order. Go: RunUpdates.
pub fn run_updates(us: &[Update]) -> String {
    let each: Vec<String> = us.iter().map(Update::to_string).collect();
    format!("run {}", and_list(&each))
}

/// Says how to rewrite `regs`, the registries a fix names, where one of
/// them is stale: by each registry's own update. Go: Rewrite.
pub fn rewrite(regs: &[Reg]) -> String {
    format!(
        "Each registry's update rewrites it: {}.",
        run_updates(&updates(regs))
    )
}

/// The fix of two entries that differ, of `regs`, the registries that list
/// them, where one of the registries is stale. Go: stale.
fn stale(regs: &[Reg]) -> String {
    format!(
        "If they register one declaration already, a registry is stale. {}",
        rewrite(regs)
    )
}

impl Declared {
    /// Lists the tests, and refuses each that more than one package claims,
    /// as [`duplicate_test`] words it. Go: declareTests.
    fn declare_tests(&mut self) -> Vec<Disagreement> {
        /// The claims of one test: the packages that own it as a suite, as
        /// a converter, and that use the converter, each with its entry.
        #[derive(Default)]
        struct Claims {
            suites: Vec<(Reg, Suite)>,
            owners: Vec<(Reg, Converter)>,
            users: Vec<Use>,
        }
        let mut by_id: BTreeMap<TestId, Claims> = BTreeMap::new();
        for g in &self.regs {
            let r = &g.registry;
            for s in &r.suites {
                by_id
                    .entry(TestId::new(&s.name, &g.lang))
                    .or_default()
                    .suites
                    .push((g.clone(), s.clone()));
            }
            for l in &r.converters {
                let h = by_id.entry(TestId::new(&l.name, &g.lang)).or_default();
                if l.owned {
                    h.owners.push((g.clone(), l.clone()));
                } else {
                    h.users.push(Use {
                        reg: g.clone(),
                        converter: l.clone(),
                    });
                }
            }
        }
        let mut es = Vec::new();
        for (id, mut h) in by_id {
            let suites: Vec<String> = h.suites.iter().map(|(g, _)| pkg_name(&g.package)).collect();
            let owners: Vec<String> = h.owners.iter().map(|(g, _)| pkg_name(&g.package)).collect();
            let users: Vec<String> = h.users.iter().map(|u| pkg_name(&u.reg.package)).collect();
            if let Some((by, why, fix)) = duplicate_test(&suites, &owners, &users) {
                es.push(Disagreement {
                    fact: format!("the test {id} is {by}. {why}"),
                    fix,
                });
                continue;
            }
            // One claim is left: a suite, a converter its package owns, or
            // the converter its users use.
            let (owner, entry) = if let Some((g, s)) = h.suites.pop() {
                (Some(g), TestEntry::Suite(s))
            } else if let Some((g, l)) = h.owners.pop() {
                (Some(g), TestEntry::Converter(l))
            } else {
                (None, TestEntry::Converter(h.users[0].converter.clone()))
            };
            self.test_index.insert(id.clone(), self.tests.len());
            self.tests.push(Test {
                id,
                owner,
                entry,
                uses: h.users,
            });
        }
        es
    }
}

/// Words the disagreement of a test, by its name and language, that two or
/// more packages claim: which claim it, and how, why that fails, and the
/// fix, or `None` when fewer claim it. `suites` are the packages that own
/// the test as a suite, `converters` those that own it as a converter, and
/// `users` those that use the converter. Each suite's owner claims it once,
/// and each converter's owner once. When no package owns the converter, its
/// users together claim it once, as the package that owned it would; when
/// one does, their uses claim nothing. The fix leaves one claim. Only a
/// converter's owners are offered hypercase.Use, and only when more than
/// one owns the converter, since a converter that one package owns has an
/// owner it needs. Go: duplicateTest, returning `(by, why, fix)`, each ""
/// when fewer claim the test.
fn duplicate_test(
    suites: &[String],
    converters: &[String],
    mut users: &[String],
) -> Option<(String, &'static str, String)> {
    if !converters.is_empty() {
        users = &[];
    }
    let mut n = suites.len() + converters.len();
    if !users.is_empty() {
        n += 1;
    }
    if n < 2 {
        return None;
    }
    // A converter owner that only reads the converter's product stops
    // owning it with hypercase.Use, so that is how the fix says to remove
    // one.
    let mut use_hint = String::new();
    if converters.len() > 1 {
        use_hint = format!(
            " Of {}, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own.",
            and_list(converters)
        );
    }
    Some(if converters.is_empty() && users.is_empty() {
        (
            format!("owned by {}", pkgs_as(suites, "suite")),
            "Test names are unique per language per corpus root, and one package owns each test.",
            leave_one(n, "one of the suites", "the suites"),
        )
    } else if suites.is_empty() {
        (
            format!("owned by {}", pkgs_as(converters, "converter")),
            "Test names are unique per language per corpus root, and one package owns each test.",
            leave_one(n, "one of the converters", "the converters") + &use_hint,
        )
    } else if !converters.is_empty() {
        (
            format!(
                "owned by {}, and by {}",
                pkgs_as(suites, "suite"),
                pkgs_as(converters, "converter")
            ),
            "Converters share the suites' test names, which are unique per language per corpus root, and one package owns each test.",
            leave_one(n, "the suite or the converter", "the tests") + &use_hint,
        )
    } else {
        (
            format!(
                "owned by {}, and used by {}",
                pkgs_as(suites, "suite"),
                pkgs_as(users, "converter")
            ),
            "Converters share the suites' test names, which are unique per language per corpus root. No package owns the converter, and owning it would add a test of the name.",
            leave_one(
                n,
                "the suite or the converter",
                "the suites and the converter",
            ) + " To remove the converter, drop it from hypercase.Use in every package that uses it.",
        )
    })
}

/// Words the fix that leaves one of `n` tests of a name: of two, rename or
/// remove one, which `two` names; of more, every one but one, of those
/// `many` names. Go: leaveOne.
fn leave_one(n: usize, two: &str, many: &str) -> String {
    if n == 2 {
        return format!("Rename {two}, or remove one.");
    }
    format!("Rename or remove all but one of {many}.")
}

/// Names packages, and what each claims a test as: "./b as a suite", ".
/// and ./b, each as a converter". Go: pkgsAs.
fn pkgs_as(pkgs: &[String], kind: &str) -> String {
    if let [pkg] = pkgs {
        return format!("{pkg} as a {kind}");
    }
    format!("{}, each as a {kind}", and_list(pkgs))
}

impl Declared {
    /// Lists the corpus directories, each with its corpus type in each
    /// language and its perturbations, and refuses each directory whose
    /// registries of one language give it two different types, each that is
    /// the corpus of suites over the raw input view in some languages and
    /// not in others, and each whose type has different descriptions in
    /// different languages; and each perturbation, in a language, that no
    /// package of that language owns, or that more than one does. Go:
    /// declareCorpora.
    fn declare_corpora(&mut self) -> Vec<Disagreement> {
        /// One way the registries of a language declare a directory: its
        /// words, as the disagreement shows them, its type, `None` for the
        /// raw input view, and the registries that declare it so, each a
        /// package's, by its language and its harness.
        struct DirEntry {
            lang: String,
            words: String,
            r#type: Option<Type>,
            pkgs: Vec<Reg>,
        }
        // directory → its entries, each in the order the packages first
        // declare it
        let mut by_dir: BTreeMap<String, Vec<DirEntry>> = BTreeMap::new();
        // directory → the registries that declare it, in their order
        let mut declarers: BTreeMap<String, Vec<Reg>> = BTreeMap::new();
        // each perturbation a registry lists, by its directory and its
        // variant in a language → the registries of the packages that own
        // it, each with its entry
        let mut owners: BTreeMap<(String, InputId), Vec<(Reg, Perturbation)>> = BTreeMap::new();
        for g in &self.regs {
            for dc in g.registry.declarations() {
                let words = match dc.r#type {
                    Some(ct) => type_entry(ct),
                    None => raw_entry(),
                };
                let ds = declarers.entry(dc.dir.clone()).or_default();
                if !ds.last().is_some_and(|last| same_package(last, g)) {
                    ds.push(g.clone());
                }
                let entries = by_dir.entry(dc.dir).or_default();
                let i = match entries
                    .iter()
                    .position(|e| e.lang == g.lang && e.words == words)
                {
                    Some(i) => i,
                    None => {
                        entries.push(DirEntry {
                            lang: g.lang.clone(),
                            words,
                            r#type: dc.r#type.cloned(),
                            pkgs: Vec::new(),
                        });
                        entries.len() - 1
                    }
                };
                let e = &mut entries[i];
                if !e.pkgs.last().is_some_and(|last| same_package(last, g)) {
                    e.pkgs.push(g.clone());
                }
            }
            for ct in &g.registry.types {
                for tr in &ct.perturbations {
                    let k = (ct.dir.clone(), InputId::perturbation(&tr.name, &g.lang));
                    let os = owners.entry(k).or_default();
                    if tr.owned {
                        os.push((g.clone(), tr.clone()));
                    }
                }
            }
        }
        // The disagreement of a directory's entries that differ.
        let two_types = |dir: &str, entries: &[&DirEntry]| {
            let mut lines = Vec::new();
            let mut regs = Vec::new();
            let mut raw = false;
            for e in entries {
                lines.push(format!("  {}: {}", reg_names(&e.pkgs), e.words));
                regs.extend(e.pkgs.iter().cloned());
                raw = raw || e.r#type.is_none();
            }
            let fix = if raw {
                format!(
                    "A suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale. {}",
                    rewrite(&regs)
                )
            } else {
                format!(
                    "Declare the type once, in a package the others import, and register that declaration. {}",
                    stale(&regs)
                )
            };
            Disagreement {
                fact: format!(
                    "the corpus directory {dir} has two different corpus types:\n{}\nAn archive's directory gives its type.",
                    lines.join("\n")
                ),
                fix,
            }
        };
        let mut es = Vec::new();
        'dirs: for (dir, entries) in by_dir {
            let mut langs: Vec<&str> = Vec::new();
            for e in &entries {
                if !langs.contains(&e.lang.as_str()) {
                    langs.push(&e.lang);
                }
            }
            for l in langs {
                let of: Vec<&DirEntry> = entries.iter().filter(|e| e.lang == l).collect();
                if of.len() > 1 {
                    es.push(two_types(&dir, &of));
                    continue 'dirs;
                }
            }
            // One entry for each language, in the order the languages first
            // declare the directory.
            let typed: Vec<(&DirEntry, &Type)> = entries
                .iter()
                .filter_map(|e| e.r#type.as_ref().map(|t| (e, t)))
                .collect();
            if !typed.is_empty() && typed.len() < entries.len() {
                es.push(two_types(&dir, &entries.iter().collect::<Vec<_>>()));
                continue;
            }
            if typed
                .iter()
                .any(|(_, t)| t.description != typed[0].1.description)
            {
                let lines: Vec<String> = typed
                    .iter()
                    .map(|(e, t)| {
                        format!(
                            "  {}, as {}: {}",
                            reg_names(&e.pkgs),
                            t.r#type,
                            quote(&t.description)
                        )
                    })
                    .collect();
                es.push(Disagreement {
                    fact: format!(
                        "the corpus type of testdata/{dir}/ has different descriptions in different languages:\n{}\nEvery language reads the same archives, so the type has one description.",
                        lines.join("\n")
                    ),
                    fix: format!(
                        "Describe the type alike in every language. If the code describes it alike already, a registry is stale. {}",
                        rewrite(
                            &typed
                                .iter()
                                .flat_map(|(e, _)| e.pkgs.iter().cloned())
                                .collect::<Vec<_>>()
                        )
                    ),
                });
                continue;
            }
            let mut types: Vec<LangType> = typed
                .iter()
                .map(|(e, t)| LangType {
                    lang: e.lang.clone(),
                    r#type: t.r#type.clone(),
                })
                .collect();
            types.sort_by(|a, b| a.lang.cmp(&b.lang));
            let description = typed
                .first()
                .map(|(_, t)| t.description.clone())
                .unwrap_or_default();
            self.corpus_index.insert(dir.clone(), self.corpora.len());
            self.corpora.push(Corpus {
                packages: declarers.remove(&dir).unwrap_or_default(),
                dir,
                description,
                types,
                perturbations: Vec::new(),
            });
        }
        for ((dir, id), mut os) in owners {
            match os.len() {
                0 => es.push(Disagreement {
                    fact: format!(
                        "the perturbation {}, of testdata/{dir}/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.",
                        id.name_and_lang()
                    ),
                    fix: "Give it to hypercase.Own in one package that registers its corpus type."
                        .to_owned(),
                }),
                1 => {
                    let (owner, entry) = os.remove(0);
                    if let Some(&i) = self.corpus_index.get(&dir) {
                        self.corpora[i]
                            .perturbations
                            .push(CorpusPerturbation { id, entry, owner });
                    }
                }
                _ => {
                    let pkgs: Vec<Harness> = os.into_iter().map(|(g, _)| g.package).collect();
                    es.push(Disagreement {
                        fact: format!(
                            "the perturbation {}, of testdata/{dir}/, is owned by {}. One package owns each perturbation.",
                            id.name_and_lang(),
                            and_list(&pkg_names(&pkgs))
                        ),
                        fix: "Own it in one of them.".to_owned(),
                    });
                }
            }
        }
        es
    }
}

/// How a disagreement names the raw input view, which a suite that names a
/// Corpus consumes, as a directory's type. Go: rawEntry.
fn raw_entry() -> String {
    format!("the raw input view, {RAW_INPUT}, which a suite's Corpus names")
}

/// How a disagreement names a corpus type in one language: its type and
/// description, and its perturbations, which every package of the language
/// that registers the type lists alike. Go: typeEntry.
fn type_entry(ct: &Type) -> String {
    let mut e = format!("{}: {}", ct.r#type, quote(&ct.description));
    for tr in &ct.perturbations {
        e += &format!(
            "; the perturbation {}: {}, gives [{}], keeps [{}]",
            tr.name,
            quote(&tr.description),
            tr.gives.join(" "),
            tr.keeps.join(" ")
        );
        if tr.probe {
            e += ", with a probe";
        }
    }
    e
}

/// The entries the registries list of one kind, by name, each once, with
/// the packages that list it, each by its registry, and the names whose
/// entries differ, sorted. A name whose entries differ is listed once for
/// each entry, in the order the packages first list them. Go: alike.
fn alike<T: Clone + PartialEq>(
    regs: &[Reg],
    list: impl Fn(&Registry) -> &Vec<T>,
    name: impl Fn(&T) -> &String,
) -> (Vec<Listed<T>>, Vec<String>) {
    let mut out: Vec<Listed<T>> = Vec::new();
    for g in regs {
        for e in list(&g.registry) {
            let i = match out.iter().position(|l| l.entry == *e) {
                Some(i) => i,
                None => {
                    out.push(Listed {
                        entry: e.clone(),
                        packages: Vec::new(),
                    });
                    out.len() - 1
                }
            };
            let ps = &mut out[i].packages;
            if !ps.last().is_some_and(|last| same_package(last, g)) {
                ps.push(g.clone());
            }
        }
    }
    // A stable sort, as Go's SortStableFunc.
    out.sort_by(|a, b| name(&a.entry).cmp(name(&b.entry)));
    let mut differ: Vec<String> = Vec::new();
    for w in out.windows(2) {
        let n = name(&w[1].entry);
        if n == name(&w[0].entry) && !differ.contains(n) {
            differ.push(n.clone());
        }
    }
    (out, differ)
}

/// The disagreement of the entries of the flaw or the property named
/// `name`, which `listed` lists by name, with the description of each.
/// Where packages of more than one language list it, no package imports
/// another language's declaration, so the fix declares it alike in each
/// language. Go: entriesDiffer.
fn entries_differ<T>(
    kind: &str,
    name: &str,
    listed: &[Listed<T>],
    name_of: impl Fn(&T) -> &String,
    description: impl Fn(&T) -> &String,
) -> Disagreement {
    let mut lines = Vec::new();
    let mut regs = Vec::new();
    let mut langs = BTreeSet::new();
    for l in listed.iter().filter(|l| name_of(&l.entry) == name) {
        lines.push(format!(
            "  {}: {}",
            reg_names(&l.packages),
            quote(description(&l.entry))
        ));
        regs.extend(l.packages.iter().cloned());
        langs.extend(l.packages.iter().map(|g| g.lang.as_str()));
    }
    let stale = stale(&regs);
    let fix = if langs.len() > 1 {
        format!(
            "Declare the {kind} alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. {stale}"
        )
    } else {
        format!(
            "Declare the {kind} once, in a package the others import, and register that declaration. {stale}"
        )
    };
    Disagreement {
        fact: format!(
            "the {kind} {name} has two different entries:\n{}",
            lines.join("\n")
        ),
        fix,
    }
}

impl Declared {
    /// Refuses each converter, by its name and language, that the
    /// registries that own or use it list otherwise, in one of
    /// [`CONVERTER_FIELDS`]. Go: converterEntries.
    fn converter_entries(&self) -> Vec<Disagreement> {
        // test → each registry's entry, and its registry, in the packages'
        // order
        let mut by_id: BTreeMap<TestId, Vec<(&Reg, &Converter)>> = BTreeMap::new();
        for g in &self.regs {
            for l in &g.registry.converters {
                by_id
                    .entry(TestId::new(&l.name, &g.lang))
                    .or_default()
                    .push((g, l));
            }
        }
        let mut es = Vec::new();
        for (id, entries) in &by_id {
            let mut differ = Vec::new();
            let mut blocks = Vec::new();
            let file = entries.iter().any(|(_, l)| l.file);
            for f in CONVERTER_FIELDS {
                // each value, in the order the packages first give it, with
                // the packages that give it
                let mut values: Vec<(String, Vec<String>)> = Vec::new();
                for (g, l) in entries {
                    let v = (f.value)(l);
                    match values.iter_mut().find(|(w, _)| *w == v) {
                        Some((_, pkgs)) => pkgs.push(pkg_name(&g.package)),
                        None => values.push((v, vec![pkg_name(&g.package)])),
                    }
                }
                if values.len() < 2 {
                    continue;
                }
                differ.push(f.name.to_owned());
                blocks.push(format!("  {}:", f.name));
                for (v, pkgs) in &values {
                    blocks.push(format!("    {}: {v}", and_list(pkgs)));
                }
            }
            if differ.is_empty() {
                continue;
            }
            let why = if file {
                "a package that only uses a file converter tells by its own declaration whether an update writes the converter's case, and so the cases past it"
            } else {
                "a package that only uses a converter runs its own declaration of it to stage the cases past it, and the converter's case, which the package that owns it writes, records what the owner's declaration does"
            };
            es.push(Disagreement {
                fact: format!(
                    "the registries that own or use the converter {id} differ in {}:\n{}",
                    and_list(&differ),
                    blocks.join("\n")
                ),
                fix: format!(
                    "Every package that owns or uses a converter registers one declaration of it: {why}. Declare the converter once, in a package the others import, and register that declaration. {}",
                    stale(
                        &entries
                            .iter()
                            .map(|(g, _)| (*g).clone())
                            .collect::<Vec<_>>()
                    )
                ),
            });
        }
        es
    }
}

/// One field of a converter's registry entry that [`CONVERTER_FIELDS`]
/// compares: its key in the registry, and its value as a disagreement shows
/// it.
struct ConverterField {
    name: &'static str,
    value: fn(&Converter) -> String,
}

/// The fields of a converter's registry entry that every registry that owns
/// or uses the converter records alike, each by its key in the registry and
/// as a disagreement shows it. Whether a package owns the converter differs
/// between them, and so may the corpora that reach it, and the paths from
/// them, where the owner runs the converter over each corpus a user reaches
/// it from, by the user's path, which the root-package check compares. Go:
/// converterFields.
const CONVERTER_FIELDS: &[ConverterField] = &[
    ConverterField {
        name: "description",
        value: |l| quote(&l.description),
    },
    ConverterField {
        name: "input",
        value: |l| l.input.to_string(),
    },
    ConverterField {
        name: "product",
        value: |l| l.product.to_string(),
    },
    ConverterField {
        name: "file",
        value: |l| l.file.to_string(),
    },
    ConverterField {
        name: "outputs",
        value: |l| outputs_entry(&l.outputs),
    },
    ConverterField {
        name: "productFiles",
        value: |l| outputs_entry(&l.product_files),
    },
];

/// Shows a registry's output declarations: each pattern, with its
/// description and what its inputs states. Go: outputsEntry.
fn outputs_entry(outs: &[Output]) -> String {
    if outs.is_empty() {
        return "none".to_owned();
    }
    outs.iter()
        .map(|o| {
            format!(
                "{} {} (inputs: {})",
                o.pattern,
                quote(&o.description),
                o.inputs
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// One field of a test's registry entry that [`TEST_FIELDS`] compares: its
/// key in the registry, and its value as a disagreement shows it.
struct TestField {
    name: &'static str,
    value: fn(&Test) -> String,
}

/// The fields of a test's registry entry that every language declares alike
/// for a test of one name, each by its key in the registry and as a
/// disagreement shows it: its description, and its output declarations, a
/// file converter's product files among them. Go: testFields.
const TEST_FIELDS: &[TestField] = &[
    TestField {
        name: "description",
        value: |t| quote(t.description()),
    },
    TestField {
        name: "outputs",
        value: |t| match &t.entry {
            TestEntry::Suite(s) => outputs_entry(&s.outputs),
            TestEntry::Converter(l) => outputs_entry(&l.outputs),
        },
    },
    TestField {
        name: "productFiles",
        value: |t| match &t.entry {
            TestEntry::Suite(_) => outputs_entry(&[]),
            TestEntry::Converter(l) => outputs_entry(&l.product_files),
        },
    },
];

/// One field of a perturbation's registry entry that
/// [`PERTURBATION_FIELDS`] compares: its key in the registry, and its value
/// as a disagreement shows it.
struct PerturbationField {
    name: &'static str,
    value: fn(&Perturbation) -> String,
}

/// The fields of a perturbation's registry entry that every language lists
/// alike for a perturbation of one name over one corpus directory, each by
/// its key in the registry and as a disagreement shows it: its description,
/// and the flaws it gives and keeps. Go: perturbationFields.
const PERTURBATION_FIELDS: &[PerturbationField] = &[
    PerturbationField {
        name: "description",
        value: |p| quote(&p.description),
    },
    PerturbationField {
        name: "gives",
        value: |p| flaws_entry(&p.gives),
    },
    PerturbationField {
        name: "keeps",
        value: |p| flaws_entry(&p.keeps),
    },
];

/// Shows the flaws a perturbation gives or keeps, in their order. Go:
/// flawsEntry.
fn flaws_entry(flaws: &[String]) -> String {
    if flaws.is_empty() {
        return "none".to_owned();
    }
    flaws.join(", ")
}

impl Declared {
    /// Refuses each type of a language, by its path, that the language's
    /// registries spell more than one way: a language spells each of its
    /// types one way, as its registries record it, but for the raw input
    /// view, which a suite's input records as [`RAW_INPUT`]. Go:
    /// declareSpellings.
    fn declare_spellings(&self) -> Vec<Disagreement> {
        /// One spelling of a type, and the registries that spell it so.
        struct Spelled<'a> {
            spelling: &'a str,
            regs: Vec<Reg>,
        }
        // each type of a language, by its path → its spellings, each in the
        // order the registries first spell it
        let mut by_key: BTreeMap<TypeKey, Vec<Spelled>> = BTreeMap::new();
        for g in &self.regs {
            for n in g.registry.named_types() {
                if n.r#type.spelling == RAW_INPUT {
                    continue;
                }
                let sps = by_key
                    .entry(TypeKey::typed(&g.lang, &n.r#type.path))
                    .or_default();
                let i = match sps.iter().position(|sp| sp.spelling == n.r#type.spelling) {
                    Some(i) => i,
                    None => {
                        sps.push(Spelled {
                            spelling: &n.r#type.spelling,
                            regs: Vec::new(),
                        });
                        sps.len() - 1
                    }
                };
                let sp = &mut sps[i];
                if !sp.regs.last().is_some_and(|last| same_package(last, g)) {
                    sp.regs.push(g.clone());
                }
            }
        }
        let mut es = Vec::new();
        for (k, sps) in by_key {
            if sps.len() < 2 {
                continue;
            }
            let lines: Vec<String> = sps
                .iter()
                .map(|sp| format!("  {}: {}", reg_names(&sp.regs), sp.spelling))
                .collect();
            es.push(Disagreement {
                fact: format!(
                    "the {} type {} has different spellings:\n{}\nA language spells each of its types one way.",
                    k.lang,
                    k.path,
                    lines.join("\n")
                ),
                fix: format!(
                    "A registry is stale. {}",
                    rewrite(
                        &sps.iter()
                            .flat_map(|sp| sp.regs.iter().cloned())
                            .collect::<Vec<_>>()
                    )
                ),
            });
        }
        es
    }

    /// The tests of each name, by name, each name's in the order of the
    /// registries of their owners, or of their first users. Go:
    /// Declared.byName.
    fn by_name(&self) -> BTreeMap<&str, Vec<&Test>> {
        // each registry's place in the registries' order
        let order = |g: &Reg| {
            self.regs
                .iter()
                .position(|r| same_package(r, g))
                .unwrap_or(usize::MAX)
        };
        let mut out: BTreeMap<&str, Vec<&Test>> = BTreeMap::new();
        for t in &self.tests {
            out.entry(t.id.name()).or_default().push(t);
        }
        for ts in out.values_mut() {
            ts.sort_by_key(|t| order(t.regs()[0]));
        }
        out
    }

    /// Refuses each test of one name in more than one language that is a
    /// suite in some and a converter in others: a test of one name is one
    /// test, which each language runs. A disagreement lists the languages in
    /// the order of the registries of the tests' owners, or of their first
    /// users. Go: testKinds.
    fn test_kinds(&self) -> Vec<Disagreement> {
        let mut es = Vec::new();
        for (name, ts) in self.by_name() {
            if ts.iter().all(|t| t.kind() == ts[0].kind()) {
                continue;
            }
            let lines: Vec<String> = ts
                .iter()
                .map(|t| {
                    let regs: Vec<Reg> = t.regs().into_iter().cloned().collect();
                    format!("  {}: a {}", reg_names(&regs), t.kind())
                })
                .collect();
            es.push(Disagreement {
                fact: format!(
                    "the test {name} is a suite in some languages and a converter in others:\n{}\nA test of one name is one test, which each language runs, so it is a suite in every language or a converter in every one.",
                    lines.join("\n")
                ),
                fix: format!(
                    "Make the test a suite in every language, or a converter in every one, or rename it in some. If the code does one of these already, a registry is stale. {}",
                    rewrite(
                        &ts.iter()
                            .flat_map(|t| t.regs().into_iter().cloned())
                            .collect::<Vec<_>>()
                    )
                ),
            });
        }
        es
    }

    /// Refuses each test of one name in more than one language that the
    /// languages declare otherwise, in one of [`TEST_FIELDS`]: a test of one
    /// name is one test, which each language runs, so it has one
    /// description, as a corpus type does, and one declaration of each
    /// output, as a converter has in every package that owns or uses it. A
    /// test that is a suite in some languages and a converter in others,
    /// which [`Declared::test_kinds`] refuses, isn't compared. A disagreement
    /// lists the languages in the order of the registries of the tests'
    /// owners, or of their first users. Go: testDeclarations.
    fn test_declarations(&self) -> Vec<Disagreement> {
        let mut es = Vec::new();
        for (name, ts) in self.by_name() {
            if ts.iter().any(|t| t.kind() != ts[0].kind()) {
                continue;
            }
            let mut differ = Vec::new();
            let mut blocks = Vec::new();
            for f in TEST_FIELDS {
                if ts.iter().all(|t| (f.value)(t) == (f.value)(ts[0])) {
                    continue;
                }
                differ.push(f.name.to_owned());
                blocks.push(format!("  {}:", f.name));
                for t in &ts {
                    let regs: Vec<Reg> = t.regs().into_iter().cloned().collect();
                    blocks.push(format!("    {}: {}", reg_names(&regs), (f.value)(t)));
                }
            }
            if differ.is_empty() {
                continue;
            }
            es.push(Disagreement {
                fact: format!(
                    "the test {name} is declared otherwise in different languages, in {}:\n{}\nA test of one name is one test, which each language runs, so every language declares it alike: its description, and each of its outputs.",
                    and_list(&differ),
                    blocks.join("\n")
                ),
                fix: format!(
                    "Declare the test alike in every language. If the code declares it alike already, a registry is stale. {}",
                    rewrite(
                        &ts.iter()
                            .flat_map(|t| t.regs().into_iter().cloned())
                            .collect::<Vec<_>>()
                    )
                ),
            });
        }
        es
    }

    /// Refuses each suite of one name in more than one language, over raw input
    /// views in every one, that runs over different corpora in different
    /// languages. A test of one name is one test, which each language runs, so
    /// it has one input. A typed suite's input is its type, and the corpora it
    /// runs over may differ by language only through the converters by which
    /// each language reaches its type from them. A suite over raw input views
    /// has no converters, and its input is the corpora it reads, so the same
    /// corpora in every language are, for it, what the same type in every
    /// language is for a typed suite. The type graph's node of the raw input
    /// views of more than one corpus, [`RAW_INPUT`], is one for any of them, so
    /// it tells no two such inputs apart, and a name relates no raw input
    /// views, as [`Declared::relate_types`] says: nothing else refuses them. A
    /// name some of whose tests aren't suites over raw input views isn't
    /// compared here: [`Declared::test_kinds`] refuses a suite beside a
    /// converter, and [`Declared::relate_types`] a raw input view beside a
    /// type. A disagreement lists the languages in the order of the registries
    /// of the suites' owners, each with its corpora, sorted. Go: rawCorpora.
    fn raw_corpora(&self) -> Vec<Disagreement> {
        let mut es = Vec::new();
        for (name, ts) in self.by_name() {
            if ts.len() < 2 || !ts.iter().all(|t| t.suite().is_some_and(Suite::raw)) {
                continue;
            }
            let corpora = |t: &Test| {
                let mut cs = t.corpora();
                cs.sort();
                cs
            };
            if ts.iter().all(|t| corpora(t) == corpora(ts[0])) {
                continue;
            }
            let lines: Vec<String> = ts
                .iter()
                .map(|t| {
                    let regs: Vec<Reg> = t.regs().into_iter().cloned().collect();
                    let dirs: Vec<String> = corpora(t)
                        .iter()
                        .map(|c| format!("testdata/{c}/"))
                        .collect();
                    format!("  {}: {}", reg_names(&regs), and_list(&dirs))
                })
                .collect();
            es.push(Disagreement {
                fact: format!(
                    "the suite {name} runs over the raw input views of different corpora in different languages:\n{}\nA test of one name is one test, which each language runs, so it has one input. The input of a suite over raw input views is the corpora it reads, as a typed suite's is its type, so it runs over the same corpora in every language.",
                    lines.join("\n")
                ),
                fix: format!(
                    "Make the suites run over the same corpora in every language, or rename one of them. If the code does one of these already, a registry is stale. {}",
                    rewrite(
                        &ts.iter()
                            .flat_map(|t| t.regs().into_iter().cloned())
                            .collect::<Vec<_>>()
                    )
                ),
            });
        }
        es
    }

    /// The corpus type's perturbations of `c` by name, each in its
    /// language, in the order of their owners' registries: a perturbation of
    /// one name over one corpus directory is one perturbation, which each
    /// language runs. Go: Declared.PerturbationLangs.
    pub fn perturbation_langs<'a>(
        &self,
        c: &'a Corpus,
    ) -> BTreeMap<&'a str, Vec<&'a CorpusPerturbation>> {
        // each registry's place in the registries' order
        let order = |g: &Reg| {
            self.regs
                .iter()
                .position(|r| same_package(r, g))
                .unwrap_or(usize::MAX)
        };
        let mut out: BTreeMap<&str, Vec<&CorpusPerturbation>> = BTreeMap::new();
        for p in &c.perturbations {
            out.entry(p.id.name()).or_default().push(p);
        }
        for ps in out.values_mut() {
            ps.sort_by_key(|p| order(&p.owner));
        }
        out
    }

    /// Refuses each perturbation of one name over a corpus directory that
    /// two languages list otherwise, in one of [`PERTURBATION_FIELDS`]: a
    /// perturbation of one name is one perturbation, which each language
    /// runs, so it makes the same variants in every language, as the
    /// root-package check compares them, and every language declares it
    /// alike. A disagreement lists the languages in the order of the
    /// registries of the perturbation's owners. Go:
    /// perturbationDeclarations.
    fn perturbation_declarations(&self) -> Vec<Disagreement> {
        let mut es = Vec::new();
        for c in &self.corpora {
            for (name, ps) in self.perturbation_langs(c) {
                let mut differ = Vec::new();
                let mut blocks = Vec::new();
                for f in PERTURBATION_FIELDS {
                    if ps
                        .iter()
                        .all(|p| (f.value)(&p.entry) == (f.value)(&ps[0].entry))
                    {
                        continue;
                    }
                    differ.push(f.name.to_owned());
                    blocks.push(format!("  {}:", f.name));
                    for p in &ps {
                        blocks.push(format!(
                            "    {}: {}",
                            reg_names(std::slice::from_ref(&p.owner)),
                            (f.value)(&p.entry)
                        ));
                    }
                }
                if differ.is_empty() {
                    continue;
                }
                es.push(Disagreement {
                    fact: format!(
                        "the perturbation {name}, of testdata/{}/, is declared otherwise in different languages, in {}:\n{}\nA perturbation of one name is one perturbation, which each language runs, so every language declares it alike: its description, and the flaws it gives and keeps.",
                        c.dir,
                        and_list(&differ),
                        blocks.join("\n")
                    ),
                    fix: format!(
                        "Declare the perturbation alike in every language. If the code declares it alike already, a registry is stale. {}",
                        rewrite(&ps.iter().map(|p| p.owner.clone()).collect::<Vec<_>>())
                    ),
                });
            }
        }
        es
    }

    /// Lists the type graph's nodes: each type the registries name as a corpus
    /// directory's type, a test's input or a converter's product, as one node
    /// with the types of other languages that names the project gives relate to
    /// it. A corpus directory relates its type in each language that declares
    /// it; a test's name relates its input in each language, and a converter's
    /// its product too; and the raw input view of a directory is one in every
    /// language, by its directory alone, so a test's name whose inputs are all
    /// raw input views relates none of them, and [`Declared::raw_corpora`]
    /// refuses those over different corpora. Relations chain: the types related
    /// to one type are one node. A test that is a suite in one language and a
    /// converter in another relates nothing, as [`Declared::test_kinds`]
    /// refuses it. It refuses each node that would have two types of one
    /// language, the raw input view being a type of every language. The fix
    /// of a node it refuses names the updates of the registries whose
    /// directories and tests relate its types. Go: relateTypes.
    fn relate_types(&mut self) -> Vec<Disagreement> {
        /// A name the project gives that relates types of more than one
        /// language: what it is, as a disagreement says, its type in each
        /// language, by language, and the registries that give it.
        struct Relation {
            what: String,
            members: Vec<(String, TypeKey)>,
            regs: Vec<Reg>,
        }
        // Each type, by its key, in the order first named, with its type in
        // each language: one for a language's type, and each language's
        // spelling of a raw input view.
        let mut keys: Vec<TypeKey> = Vec::new();
        let mut types: BTreeMap<TypeKey, Vec<LangType>> = BTreeMap::new();
        let mut parent: BTreeMap<TypeKey, TypeKey> = BTreeMap::new();
        fn add(
            keys: &mut Vec<TypeKey>,
            types: &mut BTreeMap<TypeKey, Vec<LangType>>,
            parent: &mut BTreeMap<TypeKey, TypeKey>,
            k: TypeKey,
            lang: &str,
            t: &TypeName,
        ) {
            if !parent.contains_key(&k) {
                parent.insert(k.clone(), k.clone());
                keys.push(k.clone());
            }
            let lts = types.entry(k).or_default();
            if !lts.iter().any(|lt| lt.lang == lang) {
                lts.push(LangType {
                    lang: lang.to_owned(),
                    r#type: t.clone(),
                });
            }
        }
        fn find(parent: &BTreeMap<TypeKey, TypeKey>, k: &TypeKey) -> TypeKey {
            let mut k = k;
            while parent[k] != *k {
                k = &parent[k];
            }
            k.clone()
        }
        let mut rels: Vec<Relation> = Vec::new();
        let mut relate = |parent: &mut BTreeMap<TypeKey, TypeKey>,
                          what: String,
                          members: Vec<(String, TypeKey)>,
                          regs: Vec<Reg>| {
            if members.len() < 2 {
                return;
            }
            for (_, k) in &members[1..] {
                let (a, b) = (find(parent, &members[0].1), find(parent, k));
                if a != b {
                    parent.insert(b, a);
                }
            }
            rels.push(Relation {
                what,
                members,
                regs,
            });
        };
        for c in &self.corpora {
            let mut ms = Vec::new();
            for lt in &c.types {
                let k = TypeKey::typed(&lt.lang, &lt.r#type.path);
                add(
                    &mut keys,
                    &mut types,
                    &mut parent,
                    k.clone(),
                    &lt.lang,
                    &lt.r#type,
                );
                ms.push((lt.lang.clone(), k));
            }
            relate(
                &mut parent,
                format!("the corpus directory {}", c.dir),
                ms,
                c.packages.clone(),
            );
        }
        for t in &self.tests {
            let (k, n) = input_key(t);
            add(&mut keys, &mut types, &mut parent, k, t.id.lang(), n);
            if let Some((k, n)) = product_key(t) {
                add(&mut keys, &mut types, &mut parent, k, t.id.lang(), n);
            }
        }
        for (name, ts) in self.by_name() {
            if ts.iter().any(|t| t.kind() != ts[0].kind()) {
                continue;
            }
            let mut ts = ts;
            ts.sort_by(|a, b| a.id.lang().cmp(b.id.lang()));
            let mut ins = Vec::new();
            let mut outs = Vec::new();
            let mut regs: Vec<Reg> = Vec::new();
            for t in &ts {
                ins.push((t.id.lang().to_owned(), input_key(t).0));
                if let Some((k, _)) = product_key(t) {
                    outs.push((t.id.lang().to_owned(), k));
                }
                regs.extend(t.regs().into_iter().cloned());
            }
            if ins.iter().any(|(_, k)| !k.raw) {
                relate(
                    &mut parent,
                    format!("the {} {name}'s input", ts[0].kind()),
                    ins,
                    regs.clone(),
                );
            }
            relate(
                &mut parent,
                format!("the converter {name}'s product"),
                outs,
                regs,
            );
        }
        // Names a type of a language, or a raw input view.
        let type_of = |k: &TypeKey| -> String {
            match (k.raw, k.dir.as_str()) {
                (false, _) => types[k][0].r#type.to_string(),
                (true, "") => "the raw input view of other than one corpus".to_owned(),
                (true, dir) => format!("the raw input view of testdata/{dir}/"),
            }
        };
        // each node's types, by its first, in the order first named
        let mut roots: Vec<TypeKey> = Vec::new();
        let mut sets: BTreeMap<TypeKey, Vec<TypeKey>> = BTreeMap::new();
        for k in &keys {
            let r = find(&parent, k);
            if !sets.contains_key(&r) {
                roots.push(r.clone());
            }
            sets.entry(r).or_default().push(k.clone());
        }
        let mut es = Vec::new();
        let mut nodes: Vec<TypeNode> = Vec::new();
        let mut index: BTreeMap<TypeKey, usize> = BTreeMap::new();
        for r in &roots {
            let set = &sets[r];
            let mut raws: Vec<&TypeKey> = Vec::new();
            // language → its types
            let mut typed: BTreeMap<&str, Vec<&TypeKey>> = BTreeMap::new();
            let mut langs: BTreeSet<&str> = BTreeSet::new();
            for k in set {
                if k.raw {
                    raws.push(k);
                    langs.extend(types[k].iter().map(|lt| lt.lang.as_str()));
                    continue;
                }
                typed.entry(&k.lang).or_default().push(k);
                langs.insert(&k.lang);
            }
            let mut two = Vec::new();
            for l in langs {
                let mut of: Vec<&TypeKey> = raws.clone();
                of.extend(typed.get(l).into_iter().flatten());
                if of.len() < 2 {
                    continue;
                }
                of.sort();
                let names: Vec<String> = of.iter().map(|k| type_of(k)).collect();
                two.push(format!("in {l}, {}", and_list(&names)));
            }
            if !two.is_empty() {
                let node: Vec<&Relation> = rels
                    .iter()
                    .filter(|rel| find(&parent, &rel.members[0].1) == *r)
                    .collect();
                let lines: Vec<String> = node
                    .iter()
                    .map(|rel| {
                        let each: Vec<String> = rel
                            .members
                            .iter()
                            .map(|(lang, k)| format!("{} in {lang}", type_of(k)))
                            .collect();
                        format!("  {}: {}", rel.what, each.join(", "))
                    })
                    .collect();
                let regs: Vec<Reg> = node
                    .iter()
                    .flat_map(|rel| rel.regs.iter().cloned())
                    .collect();
                es.push(Disagreement {
                    fact: format!(
                        "names the project gives relate more than one type of one language: {}.\n{}\nA corpus directory relates its type in each language, a test's name its input in each language unless all of them are raw input views, and a converter's name its product too, and the types related to one type are one type, so they relate at most one type of each language.",
                        two.join("; "),
                        lines.join("\n")
                    ),
                    fix: format!(
                        "Give these directories and tests one type in each language, or rename one of them. If the code does one of these already, a registry is stale. {}",
                        rewrite(&regs)
                    ),
                });
                continue;
            }
            let mut n = match raws.first() {
                Some(k) => TypeNode {
                    id: k.id(),
                    raw: true,
                    corpus: k.dir.clone(),
                    types: types[*k].clone(),
                },
                None => TypeNode {
                    id: set.iter().min().map(TypeKey::id).unwrap_or_default(),
                    raw: false,
                    corpus: String::new(),
                    types: set.iter().map(|k| types[k][0].clone()).collect(),
                },
            };
            n.types.sort_by(|a, b| a.lang.cmp(&b.lang));
            for k in set {
                index.insert(k.clone(), nodes.len());
            }
            nodes.push(n);
        }
        // The nodes in ID order.
        let mut order: Vec<usize> = (0..nodes.len()).collect();
        order.sort_by(|&a, &b| nodes[a].id.cmp(&nodes[b].id));
        // a node's index before → its index in ID order
        let mut at = vec![0; order.len()];
        for (to, &from) in order.iter().enumerate() {
            at[from] = to;
        }
        let mut sorted: Vec<Option<TypeNode>> = Vec::new();
        sorted.resize_with(nodes.len(), || None);
        for (from, n) in nodes.into_iter().enumerate() {
            sorted[at[from]] = Some(n);
        }
        self.types = sorted.into_iter().flatten().collect();
        self.type_index = index.into_iter().map(|(k, i)| (k, at[i])).collect();
        es
    }
}

/// Names a harness by its path from the corpus root, as go test names a
/// package: `.`, `./format`, and `..` and `../go` for those outside it.
/// Go: pkgName.
fn pkg_name(p: &Harness) -> String {
    if p.dir() == "." || p.up() > 0 {
        return p.dir().to_owned();
    }
    format!("./{}", p.dir())
}

/// Names packages as [`pkg_name`] does. Go: pkgNames.
fn pkg_names(ps: &[Harness]) -> Vec<String> {
    ps.iter().map(pkg_name).collect()
}

/// Whether two registries are one package's: of one language and one
/// harness. Go: Reg's ==.
fn same_package(a: &Reg, b: &Reg) -> bool {
    a.lang == b.lang && a.package == b.package
}

/// Names the packages of registries, as a line of a disagreement gives
/// them: for each language, in the languages' order, its packages, as
/// [`pkg_name`] names them, in their order, then the language, as ". and
/// ./a in go", or ". and ./a in go, and . in rust". Go: regNames.
fn reg_names(regs: &[Reg]) -> String {
    // language → its packages' names
    let mut by_lang: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for g in regs {
        by_lang
            .entry(g.lang.as_str())
            .or_default()
            .push(pkg_name(&g.package));
    }
    by_lang
        .iter()
        .map(|(l, pkgs)| format!("{} in {l}", and_list(pkgs)))
        .collect::<Vec<_>>()
        .join(", and ")
}

/// Joins names as a list in prose: a, b and c. Go: andList.
pub(super) fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

#[cfg(test)]
mod declared_fields_test;
#[cfg(test)]
mod declared_test;
