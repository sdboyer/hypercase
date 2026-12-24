// Ported from github.com/sdboyer/hypercase/internal/registry/declared.go (25081a70).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use jenny::fs::Fs;
use jenny::quote::quote;

use super::{
    Converter, Flaw, Output, Path, Perturbation, Property, RAW_INPUT, Reg, Registry, Set,
    SetFailure, Suite, Type, TypeName, read_set,
};
use crate::archive::{InputId, TestId};
use crate::internal::root::{CorpusRoot, Pkg};
use crate::toolchain::{TEST_COMMAND, WORKSPACE};

/// What the registries of one corpus root declare, merged once. Every rule
/// of which registry's entry applies is decided here, and every reader of
/// the registries takes what it needs from a Declared, none walking them on
/// its own. [`declare`] refuses registries that disagree, so where two
/// registries list one thing, they list it alike.
///
/// Its lists are in one order: the registries, and the packages of each
/// entry, in their packages' order, as [`root::packages`] walks them;
/// flaws and properties by name; corpora by directory; tests by
/// [`TestId`]'s order; and a corpus's perturbations by [`InputId`]'s
/// order. The entries it gives are the registries' own, which no reader
/// changes. The default Declared has no registry. Go: Declared.
///
/// [`root::packages`]: crate::internal::root::packages
#[derive(Clone, Debug, Default)]
pub struct Declared {
    pub root: CorpusRoot,
    /// The corpus roots the tree's other registries record, sorted, each
    /// once.
    pub others: Vec<CorpusRoot>,
    /// The project's update variable, which every registry that records
    /// one records alike, or "" where none records one.
    pub update_var: String,
    /// The registries, in their packages' order.
    pub regs: Vec<Reg>,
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
    /// The types the registries name, by name, each once, with its path in
    /// each language whose registries name it.
    pub types: Vec<NamedType>,
    /// The index of each of `tests`, by ID.
    test_index: BTreeMap<TestId, usize>,
    /// The index of each of `corpora`, by directory.
    corpus_index: BTreeMap<String, usize>,
}

/// A type the registries name, as [`TypeName::name`] names it, and its path
/// in each language whose registries name it, by language: a language has
/// one type of each name. Go: NamedType.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedType {
    pub name: String,
    pub paths: Vec<LangPath>,
}

/// A type's path in one language, as [`TypeName::path`] gives it. Go:
/// LangPath.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LangPath {
    pub lang: String,
    pub path: String,
}

/// An entry that one or more registries list alike, and the packages whose
/// registries list it, in their order. Go: Listed.
#[derive(Clone, Debug)]
pub struct Listed<T> {
    pub entry: T,
    pub packages: Vec<Pkg>,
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
    /// The packages whose registries declare the directory.
    pub packages: Vec<Pkg>,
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
    /// The one package of its language that owns it, and writes and judges
    /// its variants' inputs.
    pub owner: Pkg,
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

    /// "suite" for a suite, and "converter" for a converter. Go: Test.Kind.
    pub fn kind(&self) -> &'static str {
        match &self.entry {
            TestEntry::Suite(_) => "suite",
            TestEntry::Converter(_) => "converter",
        }
    }

    /// The packages whose registries list the test: its owner's, or, for a
    /// converter that packages only use, every user's, in their order. Go:
    /// Test.Packages.
    pub fn packages(&self) -> Vec<Pkg> {
        match &self.owner {
            Some(g) => vec![g.package.clone()],
            None => self.uses.iter().map(|u| u.reg.package.clone()).collect(),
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

    /// The paths in each language of the type of a name, by language, or
    /// none where the registries name none. Go: Declared.Paths.
    pub fn paths(&self, name: &str) -> &[LangPath] {
        match self.types.binary_search_by(|t| t.name.as_str().cmp(name)) {
            Ok(i) => &self.types[i].paths,
            Err(_) => &[],
        }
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

/// Reads the registries of the corpus root `r` from `fsys`, as [`read_set`]
/// does, and merges them, as [`declare`] does. Go: ReadDeclared.
pub fn read_declared(fsys: &dyn Fs, r: &CorpusRoot) -> Result<Declared, DeclaredFailure> {
    let s = read_set(fsys, r).map_err(DeclaredFailure::Set)?;
    declare(s).map_err(DeclaredFailure::Disagree)
}

/// Merges a set's registries, and refuses them with [`Disagreements`] where
/// they disagree. It checks, in this order:
///   - that every registry records one update variable. Where they record
///     two or more, that is the one disagreement it gives, since the fix of
///     every other names the update;
///   - that each type name names one type in each language, by one path.
///     Where one names more, those are the disagreements it gives, since
///     every other compares types by their names;
///   - that each test, by its name and language, belongs to one package:
///     as a suite or a converter it owns, or, to every package that uses it
///     together, as a converter no package owns;
///   - that each corpus directory has one corpus type, or is the corpus of
///     suites over the raw input view: in each language, one entry, and
///     across languages, one name and one description, since every
///     language reads the same archives. Perturbations are each language's
///     own;
///   - that each perturbation of a corpus type, in the language of each
///     registry that lists it, is owned by one package of that language;
///   - that each flaw, and each property, has one entry;
///   - that every registry that owns or uses a converter lists it alike,
///     but for whether it owns it, its corpora and its paths;
///   - that a test of one name in more than one language is a suite in
///     each or a converter in each, and goes between types of the same
///     names in each.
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
        root: s.root,
        others: s.others,
        update_var,
        regs: s.regs,
        ..Declared::default()
    };
    // The update's command, or, where no registry records the update
    // variable, the update named with none, as strip names it.
    let update = if d.update_var.is_empty() {
        format!("the project's update over the whole {}", WORKSPACE.rust)
    } else {
        format!("{}=1 {}", d.update_var, TEST_COMMAND.rust)
    };
    let es = d.declare_types(&update);
    if !es.is_empty() {
        return Err(Disagreements(es));
    }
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
    es.extend(d.test_types(&update));
    if !es.is_empty() {
        return Err(Disagreements(es));
    }
    Ok(d)
}

impl Declared {
    /// Lists the types the registries name, each with its path in each
    /// language, and refuses each name that registries of one language give
    /// more than one path: registration refuses two types of one name in a
    /// package, and so do the readers across a language's packages.
    /// `update` is the update's command, or the update named. Go:
    /// declareTypes.
    fn declare_types(&mut self, update: &str) -> Vec<Disagreement> {
        // (name, language) → its paths, in the order the packages first
        // give them, each with the packages whose registries give it
        let mut paths: BTreeMap<(&str, &str), Vec<(&str, Vec<String>)>> = BTreeMap::new();
        for g in &self.regs {
            for n in g.registry.type_names() {
                let ps = paths
                    .entry((n.name.as_str(), g.registry.lang.as_str()))
                    .or_default();
                let i = match ps.iter().position(|(p, _)| *p == n.path) {
                    Some(i) => i,
                    None => {
                        ps.push((&n.path, Vec::new()));
                        ps.len() - 1
                    }
                };
                let pkgs = &mut ps[i].1;
                let pkg = pkg_name(&g.package);
                if pkgs.last() != Some(&pkg) {
                    pkgs.push(pkg);
                }
            }
        }
        let mut es = Vec::new();
        for ((name, lang), ps) in &paths {
            if ps.len() < 2 {
                continue;
            }
            let lines: Vec<String> = ps
                .iter()
                .map(|(p, pkgs)| format!("  {}: {p}", and_list(pkgs)))
                .collect();
            es.push(Disagreement {
                fact: format!(
                    "the name {name} names different types in {lang} registries:\n{}\nA registry names each type by its own name, without its package's path and through any pointer, as every language does, so a language has one type of each name.",
                    lines.join("\n")
                ),
                fix: format!(
                    "Rename one of the types, or make them one type. If the code has one type of the name already, a registry is stale: run {update}, which rewrites the registry of every package with tests."
                ),
            });
        }
        if !es.is_empty() {
            return es;
        }
        let mut types: Vec<NamedType> = Vec::new();
        for ((name, lang), ps) in &paths {
            if types.last().is_none_or(|t| t.name != *name) {
                types.push(NamedType {
                    name: (*name).to_owned(),
                    paths: Vec::new(),
                });
            }
            let t = types.last_mut().expect("a type of the name");
            t.paths.push(LangPath {
                lang: (*lang).to_owned(),
                path: ps[0].0.to_owned(),
            });
        }
        self.types = types;
        es
    }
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
                    .entry(TestId::new(&s.name, &r.lang))
                    .or_default()
                    .suites
                    .push((g.clone(), s.clone()));
            }
            for l in &r.converters {
                let h = by_id.entry(TestId::new(&l.name, &r.lang)).or_default();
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
    /// package of that language owns, or that more than one does. In one
    /// language, every registry that declares a directory declares it
    /// alike; across languages, the corpus type's name and description are
    /// alike, and its path and its perturbations are each language's own.
    /// `update` is the update's command, or the update named, and `stale`
    /// what the fix of two entries that differ says of a registry that is
    /// stale. Go: declareCorpora.
    fn declare_corpora(&mut self, update: &str, stale: &str) -> Vec<Disagreement> {
        /// One way the registries of a language declare a directory: its
        /// words, as the disagreement shows them, its type, `None` for the
        /// raw input view, and the packages whose registries declare it so.
        struct DirEntry {
            lang: String,
            words: String,
            r#type: Option<Type>,
            pkgs: Vec<Pkg>,
        }
        // directory → its entries, each in the order the packages first
        // declare it
        let mut by_dir: BTreeMap<String, Vec<DirEntry>> = BTreeMap::new();
        // directory → the packages whose registries declare it
        let mut pkgs: BTreeMap<String, Vec<Pkg>> = BTreeMap::new();
        // each perturbation a registry lists, by its directory and its
        // variant in a language → the packages that own it, each with its
        // entry
        let mut owners: BTreeMap<(String, InputId), Vec<(Pkg, Perturbation)>> = BTreeMap::new();
        for g in &self.regs {
            let lang = &g.registry.lang;
            for dc in g.registry.declarations() {
                let words = match dc.r#type {
                    Some(ct) => type_entry(ct),
                    None => raw_entry(),
                };
                let ps = pkgs.entry(dc.dir.clone()).or_default();
                if ps.last() != Some(&g.package) {
                    ps.push(g.package.clone());
                }
                let entries = by_dir.entry(dc.dir).or_default();
                let i = match entries
                    .iter()
                    .position(|e| e.lang == *lang && e.words == words)
                {
                    Some(i) => i,
                    None => {
                        entries.push(DirEntry {
                            lang: lang.clone(),
                            words,
                            r#type: dc.r#type.cloned(),
                            pkgs: Vec::new(),
                        });
                        entries.len() - 1
                    }
                };
                let e = &mut entries[i];
                if e.pkgs.last() != Some(&g.package) {
                    e.pkgs.push(g.package.clone());
                }
            }
            for ct in &g.registry.types {
                for tr in &ct.perturbations {
                    let k = (ct.dir.clone(), InputId::perturbation(&tr.name, lang));
                    let os = owners.entry(k).or_default();
                    if tr.owned {
                        os.push((g.package.clone(), tr.clone()));
                    }
                }
            }
        }
        // The disagreement of entries of a directory that give it two
        // different types, each shown by how `line` shows it.
        let two_types = |dir: &str, entries: &[&DirEntry], line: &dyn Fn(&DirEntry) -> String| {
            let lines: Vec<String> = entries.iter().map(|e| format!("  {}", line(e))).collect();
            let fix = if entries.iter().any(|e| e.r#type.is_none()) {
                format!(
                    "A suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run {update}, which rewrites the registry of every package with tests."
                )
            } else {
                format!(
                    "Declare the type once, in a package the others import, and register that declaration. {stale}"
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
                    es.push(two_types(&dir, &of, &|e| {
                        format!("{}: {}", and_list(&pkg_names(&e.pkgs)), e.words)
                    }));
                    continue 'dirs;
                }
            }
            // One entry per language, in the order the languages first
            // declare the directory.
            let typed: Vec<LangType<'_>> = entries
                .iter()
                .filter_map(|e| {
                    e.r#type.as_ref().map(|t| LangType {
                        pkgs: &e.pkgs,
                        lang: &e.lang,
                        t,
                    })
                })
                .collect();
            if !typed.is_empty() && typed.len() < entries.len() {
                let all: Vec<&DirEntry> = entries.iter().collect();
                es.push(two_types(&dir, &all, &|e| {
                    format!("{}: {}", pkgs_in(&e.pkgs, &e.lang), e.words)
                }));
                continue;
            }
            if let Some(e) = types_across(&dir, &typed, update) {
                es.push(e);
                continue;
            }
            let r#type = entries[0].r#type.clone().map(|t| Type {
                perturbations: Vec::new(),
                ..t
            });
            self.corpus_index.insert(dir.clone(), self.corpora.len());
            let packages = pkgs.remove(&dir).unwrap_or_default();
            self.corpora.push(Corpus {
                dir,
                r#type,
                packages,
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
                    let pkgs: Vec<Pkg> = os.into_iter().map(|(p, _)| p).collect();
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

/// A corpus directory's type in one language, and the packages whose
/// registries of that language declare it. Go: langType.
struct LangType<'a> {
    pkgs: &'a [Pkg],
    lang: &'a str,
    t: &'a Type,
}

/// Refuses a corpus directory's types in different languages, one in each,
/// whose names differ, or whose descriptions do: each language names its
/// own type alike, and describes it alike, since every language reads the
/// same archives. `update` is the update's command, or the update named.
/// Go: typesAcross.
fn types_across(dir: &str, ts: &[LangType<'_>], update: &str) -> Option<Disagreement> {
    let differ = |f: fn(&Type) -> &str| ts.iter().any(|t| f(t.t) != f(ts[0].t));
    if differ(|t| &t.r#type.name) {
        let lines: Vec<String> = ts
            .iter()
            .map(|t| format!("  {}: {}", pkgs_in(t.pkgs, t.lang), t.t.r#type))
            .collect();
        return Some(Disagreement {
            fact: format!(
                "the corpus directory {dir} has corpus types of different names in different languages:\n{}\nAn archive's directory gives its type, which every language names alike.",
                lines.join("\n")
            ),
            fix: name_fix(ts.iter().map(|t| t.t.r#type.name.as_str()), update),
        });
    }
    if differ(|t| &t.description) {
        let lines: Vec<String> = ts
            .iter()
            .map(|t| {
                format!(
                    "  {}, as {}: {}",
                    pkgs_in(t.pkgs, t.lang),
                    t.t.r#type.path,
                    quote(&t.t.description)
                )
            })
            .collect();
        return Some(Disagreement {
            fact: format!(
                "the corpus type {}, of testdata/{dir}/, has different descriptions in different languages:\n{}\nEvery language reads the same archives, so the type has one description.",
                ts[0].t.r#type.name,
                lines.join("\n")
            ),
            fix: format!(
                "Describe the type alike in every language. If the code describes it alike already, a registry is stale: run {update}, which rewrites the registry of every package with tests."
            ),
        });
    }
    None
}

/// The fix of a disagreement over the names of one type in different
/// languages, `names`: name it alike, and, where a name is no identifier,
/// why each language spells it its own way. `update` is the update's
/// command, or the update named. Go: nameFix.
fn name_fix<'a>(names: impl Iterator<Item = &'a str> + Clone, update: &str) -> String {
    let mut fix = "Name the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer.".to_owned();
    if names.clone().any(|n| name_kind_of(n) == NameKind::Unnamed) {
        fix.push_str(" A type with no name of its own, such as a slice, is named by its language's spelling of it: declare a named type in each language.");
    }
    if names.clone().any(|n| name_kind_of(n) == NameKind::Generic) {
        fix.push_str(" A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language.");
    }
    fix.push_str(&format!(
        " If the code names it alike already, a registry is stale: run {update}, which rewrites the registry of every package with tests."
    ));
    fix
}

/// What a type's own name, in any language, spells. Go: nameKind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameKind {
    /// An identifier: a named type's name. Go: identName.
    Ident,
    /// A generic type's name, with its type arguments. Go: genericName.
    Generic,
    /// A type with no name of its own. Go: unnamedName.
    Unnamed,
}

/// The kind of the own name `n`. An identifier is a run of characters each
/// of which is an ASCII letter, digit or underscore, or isn't ASCII: what
/// is an identifier in each language. A generic type's name is an
/// identifier followed by its type arguments, in `[ ]` or `< >`, though
/// Go's `map[` starts a map. Any other name spells a type with no name of
/// its own, such as a slice, a map, a function, a tuple or a trait object.
/// Go: nameKindOf.
fn name_kind_of(n: &str) -> NameKind {
    let Some(i) = n.find(|c: char| c.is_ascii() && c != '_' && !c.is_ascii_alphanumeric()) else {
        return NameKind::Ident;
    };
    let b = n.as_bytes()[i];
    if i > 0 && (b == b'<' || (b == b'[' && &n[..i] != "map")) {
        return NameKind::Generic;
    }
    NameKind::Unnamed
}

/// Names packages whose registries are of the language `lang`: "., in a go
/// registry", ". and ./b, in go registries". Go: pkgsIn.
fn pkgs_in(pkgs: &[Pkg], lang: &str) -> String {
    if let [pkg] = pkgs {
        return format!("{}, in a {lang} registry", pkg_name(pkg));
    }
    format!("{}, in {lang} registries", and_list(&pkg_names(pkgs)))
}

/// How a disagreement names the raw input view, which a suite that names a
/// Corpus consumes, as a directory's type. Go: rawEntry.
fn raw_entry() -> String {
    format!("the raw input view, {RAW_INPUT}, which a suite's Corpus names")
}

/// How a disagreement names a corpus type in one language: its name and
/// path, its description, and its perturbations, which every package of the
/// language that registers the type lists alike. Go: typeEntry.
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
/// the packages that list it, and the names whose entries differ, sorted.
/// A name whose entries differ is listed once for each entry, in the order
/// the packages first list them. Go: alike.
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
            if ps.last() != Some(&g.package) {
                ps.push(g.package.clone());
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
/// `name`, which `listed` lists by name, with the description of each. Go:
/// entriesDiffer.
fn entries_differ<T>(
    kind: &str,
    name: &str,
    listed: &[Listed<T>],
    name_of: impl Fn(&T) -> &String,
    description: impl Fn(&T) -> &String,
    stale: &str,
) -> Disagreement {
    let lines: Vec<String> = listed
        .iter()
        .filter(|l| name_of(&l.entry) == name)
        .map(|l| {
            format!(
                "  {}: {}",
                and_list(&pkg_names(&l.packages)),
                quote(description(&l.entry))
            )
        })
        .collect();
    Disagreement {
        fact: format!(
            "the {kind} {name} has two different entries:\n{}",
            lines.join("\n")
        ),
        fix: format!(
            "Declare the {kind} once, in a package the others import, and register that declaration. {stale}"
        ),
    }
}

impl Declared {
    /// Refuses each converter, by its name and language, that the
    /// registries that own or use it list otherwise, in one of
    /// [`CONVERTER_FIELDS`]. Go: converterEntries.
    fn converter_entries(&self, stale: &str) -> Vec<Disagreement> {
        // test → each registry's entry, and its package, in the packages'
        // order
        let mut by_id: BTreeMap<TestId, Vec<(&Pkg, &Converter)>> = BTreeMap::new();
        for g in &self.regs {
            for l in &g.registry.converters {
                by_id
                    .entry(TestId::new(&l.name, &g.registry.lang))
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

impl Declared {
    /// Refuses each test of one name in more than one language that is a
    /// suite in some and a converter in others, and each suite, and each
    /// converter, of one name in more than one language whose languages
    /// name the types it goes between otherwise: a suite's input, and a
    /// converter's input and product. A test of one name is one test, which
    /// each language runs, so it is a suite in every language or a
    /// converter in every one, and each names its types alike. Each
    /// language's entry is its owner's, or, for a converter that packages
    /// only use, its first user's, which
    /// [`converter_entries`](Declared::converter_entries) refuses where it
    /// differs from the others', and a disagreement lists the languages in
    /// the order of those packages. `update` is the update's command, or
    /// the update named. Go: testTypes.
    fn test_types(&self, update: &str) -> Vec<Disagreement> {
        // each package's place in the packages' order
        let order = |p: &Pkg| self.regs.iter().position(|g| g.package == *p);
        // name → the tests of the name, in the order of their first
        // packages
        let mut by_name: BTreeMap<&str, Vec<&Test>> = BTreeMap::new();
        for t in &self.tests {
            by_name.entry(t.id.name()).or_default().push(t);
        }
        for ts in by_name.values_mut() {
            // A stable sort, as Go's SortStableFunc.
            ts.sort_by_key(|t| order(&t.packages()[0]));
        }
        type Field = (&'static str, fn(&Test) -> &TypeName);
        const SUITE: &[Field] = &[("input", |t| &t.suite().expect("a suite").consumes)];
        const CONVERTER: &[Field] = &[
            ("input", |t| &t.converter().expect("a converter").input),
            ("product", |t| &t.converter().expect("a converter").product),
        ];
        let mut es = Vec::new();
        for (name, ts) in &by_name {
            if ts.len() < 2 {
                continue;
            }
            let kind = ts[0].kind();
            if ts.iter().any(|t| t.kind() != kind) {
                let lines: Vec<String> = ts
                    .iter()
                    .map(|t| format!("  {}: a {}", pkgs_in(&t.packages(), t.id.lang()), t.kind()))
                    .collect();
                es.push(Disagreement {
                    fact: format!(
                        "the test {name} is a suite in some languages and a converter in others:\n{}\nA test of one name is one test, which each language runs, so it is a suite in every language or a converter in every one.",
                        lines.join("\n")
                    ),
                    fix: format!(
                        "Make the test a suite in every language, or a converter in every one, or rename it in some. If the code does one of these already, a registry is stale: run {update}, which rewrites the registry of every package with tests."
                    ),
                });
                continue;
            }
            let fields = if kind == "suite" { SUITE } else { CONVERTER };
            for (field, of) in fields {
                if ts.iter().all(|t| of(t).name == of(ts[0]).name) {
                    continue;
                }
                let lines: Vec<String> = ts
                    .iter()
                    .map(|t| format!("  {}: {}", pkgs_in(&t.packages(), t.id.lang()), of(t)))
                    .collect();
                es.push(Disagreement {
                    fact: format!(
                        "the {kind} {name}'s {field} has different names in different languages:\n{}\nA test of one name is one test, which each language runs, so its {field} has one name.",
                        lines.join("\n")
                    ),
                    fix: name_fix(ts.iter().map(|t| of(t).name.as_str()), update),
                });
            }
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

/// Names a package by its directory, relative to the workspace root: `.`,
/// `./format`. Go: pkgName, which names it as go test does.
fn pkg_name(p: &Pkg) -> String {
    if p.dir() == "." {
        return ".".to_owned();
    }
    format!("./{}", p.dir())
}

/// Names packages as [`pkg_name`] does. Go: pkgNames.
fn pkg_names(ps: &[Pkg]) -> Vec<String> {
    ps.iter().map(pkg_name).collect()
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
