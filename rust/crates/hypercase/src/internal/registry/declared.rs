// Ported from github.com/sdboyer/hypercase/internal/registry/declared.go (25081a70).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jenny::fs::Fs;
use jenny::quote::quote;

use super::{
    Converter, Flaw, Output, Path, Perturbation, Property, Reg, Registry, Set, SetFailure, Suite,
    Type, read_set,
};
use crate::archive::{InputId, TestId};
use crate::internal::root::{Harness, RepoDir};
use crate::toolchain::{TEST_COMMAND, WORKSPACE};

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
    /// The project's update variable, which every registry that records
    /// one records alike, or "" where none records one.
    pub update_var: String,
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
    /// The index of each of `tests`, by ID.
    test_index: BTreeMap<TestId, usize>,
    /// The index of each of `corpora`, by directory.
    corpus_index: BTreeMap<String, usize>,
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
    /// The directory's corpus type, as every registry that declares it
    /// lists it, less its perturbations, which `perturbations` gives, or
    /// `None` for the corpus of suites over the raw input view.
    pub r#type: Option<Type>,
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

impl Test {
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
///   - that every registry records one update variable. Where they record
///     two or more, that is the one disagreement it gives, since the fix of
///     every other names the update;
///   - that each test, by its name and language, belongs to one package:
///     as a suite or a converter it owns, or, to every package that uses it
///     together, as a converter no package owns;
///   - that each corpus directory has one corpus type, or is the corpus of
///     suites over the raw input view;
///   - that each perturbation of a corpus type, in the language of each
///     registry that lists it, is owned by one package of that language;
///   - that each flaw, and each property, has one entry;
///   - that every registry that owns or uses a converter lists it alike,
///     but for whether it owns it, its corpora and its paths.
///
/// Go: Declare.
pub fn declare(s: Set) -> Result<Declared, Disagreements> {
    if let Some(e) = update_vars(&s.regs) {
        return Err(Disagreements(vec![e]));
    }
    let update_var = s
        .regs
        .iter()
        .map(|g| g.registry.update_var.as_str())
        .find(|v| !v.is_empty())
        .unwrap_or_default()
        .to_owned();
    let mut d = Declared {
        update_var,
        regs: s.regs,
        roots: s.roots,
        ..Declared::default()
    };
    // The update's command, or, where no registry records the update
    // variable, the update named with none, as strip names it.
    let update = if d.update_var.is_empty() {
        format!("the project's update over the whole {}", WORKSPACE.rust)
    } else {
        format!("{}=1 {}", d.update_var, TEST_COMMAND.rust)
    };
    let stale = format!(
        "If they register one declaration already, a registry is stale: run {update}, which rewrites the registry of every package with tests."
    );
    let mut es = Vec::new();
    es.extend(d.declare_tests());
    es.extend(d.declare_corpora(&update, &stale));
    let differ;
    (d.flaws, differ) = alike(&d.regs, |r| &r.flaws, |f| &f.name);
    for name in &differ {
        es.push(entries_differ(
            "flaw",
            name,
            &d.flaws,
            |f| &f.name,
            |f| &f.description,
            &stale,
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
            &stale,
        ));
    }
    es.extend(d.converter_entries(&stale));
    if !es.is_empty() {
        return Err(Disagreements(es));
    }
    Ok(d)
}

/// Refuses registries that record different update variables. A registry
/// that records none, which no update writes, differs from none. Go:
/// updateVars.
fn update_vars(regs: &[Reg]) -> Option<Disagreement> {
    // update variable → the registries that record it
    let mut vars: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for g in regs {
        let v = g.registry.update_var.as_str();
        if !v.is_empty() {
            vars.entry(v).or_default().push(g.path());
        }
    }
    if vars.len() < 2 {
        return None;
    }
    let each: Vec<String> = vars
        .iter()
        .map(|(v, paths)| format!("{v}, in {}", and_list(paths)))
        .collect();
    Some(Disagreement {
        fact: format!(
            "they record different update variables: {}.",
            each.join("; ")
        ),
        fix: "One project's registries record its one update variable: give every package over the corpus root the same decl.Project, and run its update.".to_owned(),
    })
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
    /// Lists the corpus directories, each with its corpus type and its
    /// perturbations, and refuses each directory whose registries give it
    /// two different types, and each perturbation, in a language, that no
    /// package of that language owns, or that more than one does. `update`
    /// is the update's command, or the update named, and `stale` what the
    /// fix of two entries that differ says of a registry that is stale. Go:
    /// declareCorpora.
    fn declare_corpora(&mut self, update: &str, stale: &str) -> Vec<Disagreement> {
        /// One way the registries declare a directory: its words, as the
        /// disagreement shows them, its type, `None` for the raw input
        /// view, and the registries that declare it so, each a package's,
        /// by its language and its harness.
        struct DirEntry {
            words: String,
            r#type: Option<Type>,
            pkgs: Vec<Reg>,
        }
        // directory → its entries, each in the order the packages first
        // declare it
        let mut by_dir: BTreeMap<String, Vec<DirEntry>> = BTreeMap::new();
        // each perturbation a registry lists, by its directory and its
        // variant in a language → the registries of the packages that own
        // it, each with its entry
        let mut owners: BTreeMap<(String, InputId), Vec<(Reg, Perturbation)>> = BTreeMap::new();
        for g in &self.regs {
            for dc in g.registry.declarations() {
                let words = match dc.r#type {
                    Some(ct) => type_entry(ct),
                    None => RAW_ENTRY.to_owned(),
                };
                let entries = by_dir.entry(dc.dir).or_default();
                let i = match entries.iter().position(|e| e.words == words) {
                    Some(i) => i,
                    None => {
                        entries.push(DirEntry {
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
        let mut es = Vec::new();
        for (dir, mut entries) in by_dir {
            if entries.len() > 1 {
                let mut lines = Vec::new();
                let mut raw = false;
                for e in &entries {
                    lines.push(format!("  {}: {}", reg_names(&e.pkgs), e.words));
                    raw = raw || e.r#type.is_none();
                }
                let fix = if raw {
                    format!(
                        "A suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run {update}, which rewrites the registry of every package with tests."
                    )
                } else {
                    format!(
                        "Declare the type once, in a package the others import, and register that declaration. {stale}"
                    )
                };
                es.push(Disagreement {
                    fact: format!(
                        "the corpus directory {dir} has two different corpus types:\n{}\nAn archive's directory gives its type.",
                        lines.join("\n")
                    ),
                    fix,
                });
                continue;
            }
            let e = entries.remove(0);
            let r#type = e.r#type.map(|t| Type {
                perturbations: Vec::new(),
                ..t
            });
            self.corpus_index.insert(dir.clone(), self.corpora.len());
            self.corpora.push(Corpus {
                dir,
                r#type,
                packages: e.pkgs,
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
const RAW_ENTRY: &str = "the raw input view, fs.FS, which a suite's Corpus names";

/// How a disagreement names a corpus type: its type and description, and
/// its perturbations, which every package that registers the type lists
/// alike. Go: typeEntry.
fn type_entry(ct: &Type) -> String {
    let mut e = format!("{}: {}", ct.go_type, quote(&ct.description));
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
    stale: &str,
) -> Disagreement {
    let mut lines = Vec::new();
    let mut langs = BTreeSet::new();
    for l in listed.iter().filter(|l| name_of(&l.entry) == name) {
        lines.push(format!(
            "  {}: {}",
            reg_names(&l.packages),
            quote(description(&l.entry))
        ));
        langs.extend(l.packages.iter().map(|g| g.lang.as_str()));
    }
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
    fn converter_entries(&self, stale: &str) -> Vec<Disagreement> {
        // test → each registry's entry, and its package, in the packages'
        // order
        let mut by_id: BTreeMap<TestId, Vec<(&Harness, &Converter)>> = BTreeMap::new();
        for g in &self.regs {
            for l in &g.registry.converters {
                by_id
                    .entry(TestId::new(&l.name, &g.lang))
                    .or_default()
                    .push((&g.package, l));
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
                for (pkg, l) in entries {
                    let v = (f.value)(l);
                    match values.iter_mut().find(|(w, _)| *w == v) {
                        Some((_, pkgs)) => pkgs.push(pkg_name(pkg)),
                        None => values.push((v, vec![pkg_name(pkg)])),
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
                    "Every package that owns or uses a converter registers one declaration of it: {why}. Declare the converter once, in a package the others import, and register that declaration. {stale}"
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
        value: |l| l.input.clone(),
    },
    ConverterField {
        name: "product",
        value: |l| l.product.clone(),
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
