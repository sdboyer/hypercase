// Ported from github.com/sdboyer/hypercase/checks.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use jenny::fs::FileMode;
use jenny::quote::quote;

use crate::Error;
use crate::archive::{
    self, DECLINED, HypercaseId, InputId, InputKind, Name, OUTCOME_FILE, Outcome, PROPERTIES,
    Statement, TestId, parse_outcome, parse_properties, variants,
};
use crate::crosschecks::{CrossCheckError, RegisteredCrossCheck, evaluate_cross_check};
use crate::harness::{NodeRun, Plan};
use crate::hypotheses::{HypothesisError, RegisteredHypothesis, Uncovered, UncoveredInput};
use crate::internal::hypercases as hcmarks;
use crate::internal::root as introot;
use crate::internal::{diff, osfs, registry, subtree, tempwrite, walk};
use crate::perturbations::trim_newline;
use crate::register::{Registrations, refuse};
use crate::rootcheck::must_rel;
use crate::run::{Called, Runner, and_list, call, problem_list};
use crate::toolchain::{LANG, LATER_UPDATES, ROOT_POSSESSIVE, UPDATE_ORDER, UPDATE_RUNS};

/// A corpus check: an assertion about a group of hypercases, read from their
/// committed files. It never runs a suite, a morphism or a perturbation.
/// The package that registers it owns it, and [`main`](crate::main) runs it
/// as the subtest `checks/<name>`, once the package's hypercases have run.
///
/// Its findings are a golden, `checks/<name>.txt` in the package's harness
/// directory, under `testdata/hypercase/` at the repository's top: one
/// finding per line, sorted byte by byte, each once. A normal run compares
/// them, and an update writes them.
#[derive(Clone)]
pub struct Check {
    /// The check's name, and that of its findings' file, under the naming
    /// rule. Names are unique per package.
    pub name: Name,
    /// What the check asserts. It is required.
    pub description: String,
    /// Reads every hypercase over the corpus root, known gaps included, and
    /// returns the check's findings, each one line, not empty. An error is
    /// a requirement the hypercases violate: it fails every run, updates
    /// included, and an update then writes no findings. So does a panic.
    pub run: CheckFn,
}

/// A corpus check's function: [`Check::run`].
pub type CheckFn = Arc<dyn Fn(&[Hypercase]) -> Result<Vec<String>, Error> + Send + Sync>;

/// A check the package registered: a corpus check, or a hypothesis or a
/// cross-check, whose findings the framework computes. Their findings
/// share `checks/` in the package's harness directory, so their names are
/// one name space. Go: Check,
/// whose hypothesis field a hypothesis sets, and whose crossCheck field a
/// cross-check sets.
#[derive(Clone)]
pub(crate) struct RegisteredCheck {
    pub(crate) name: Name,
    pub(crate) description: String,
    pub(crate) of: CheckOf,
}

/// What a registered check is. Go: which of Check's Run, hypothesis and
/// crossCheck is set.
#[derive(Clone)]
pub(crate) enum CheckOf {
    /// A corpus check, and its function.
    Corpus(CheckFn),
    /// A hypothesis, which the framework evaluates.
    Hypothesis(Arc<RegisteredHypothesis>),
    /// A cross-check, which the framework evaluates.
    CrossCheck(Arc<RegisteredCrossCheck>),
}

impl RegisteredCheck {
    /// What the check is, in a message: a corpus check, a hypothesis or a
    /// cross-check. Go: Check.kind.
    pub(crate) fn kind(&self) -> &'static str {
        match self.of {
            CheckOf::Corpus(_) => "corpus check",
            CheckOf::Hypothesis(_) => "hypothesis",
            CheckOf::CrossCheck(_) => "cross-check",
        }
    }

    /// The check in a message: the corpus check, the hypothesis or the
    /// cross-check, and its name. Go: Check.what.
    pub(crate) fn what(&self) -> String {
        format!("the {} {}", self.kind(), self.name)
    }

    /// The hypothesis the check evaluates, if it is one.
    pub(crate) fn hypothesis(&self) -> Option<&Arc<RegisteredHypothesis>> {
        match &self.of {
            CheckOf::Hypothesis(h) => Some(h),
            CheckOf::Corpus(_) | CheckOf::CrossCheck(_) => None,
        }
    }

    /// The cross-check the check evaluates, if it is one.
    pub(crate) fn cross_check(&self) -> Option<&Arc<RegisteredCrossCheck>> {
        match &self.of {
            CheckOf::CrossCheck(cl) => Some(cl),
            CheckOf::Corpus(_) | CheckOf::Hypothesis(_) => None,
        }
    }
}

/// A hypercase as a corpus check sees it, one input through one test: what the
/// archives and the registries under the corpus root commit, read from
/// disk.
#[derive(Clone, Debug)]
pub struct Hypercase {
    /// The input's corpus, by its directory, `testdata/<type>/` under the
    /// corpus root.
    pub r#type: String,
    /// The archive's name, less .txtar.
    pub archive: String,
    /// The input within the archive: its base, or one of its variants.
    pub input: InputId,
    /// The hypercase's test: its name, and the language of the hypercase that
    /// ran it, which wrote the registry that records it. A test of one name
    /// in two languages has a hypercase in each.
    pub test: TestId,
    /// The hypercase's committed outcome, or `None` when the hypercase has no outcome
    /// file. Go: the zero Outcome.
    pub outcome: Option<Outcome>,
    /// The hypercase's test, as its package's registry records it.
    pub entry: Entry,
    /// The morphisms the test's input passes through from the input's
    /// corpus type, nearest the test first, as the registry of the test's
    /// package records them: resolve, then parse, for evaluate's hypercase of a
    /// sheet, and past a file morphism, resolve, parse, then import, for
    /// its hypercase of a CSV that import makes a sheet of. Each is a
    /// morphism's test, in the test's language. Where the root-package
    /// check passes, each morphism's hypercase of the input is the one the hypercase
    /// is built through: a package that uses a morphism reaches it from
    /// each corpus by the path the morphism's owner records. It is empty
    /// for a test that consumes its corpus type, and for a suite that runs
    /// over its corpus's raw input views.
    pub path: Vec<TestId>,
    /// What the input states: the base's flaws, a hand-written
    /// variant's own, or what a perturbation gives and each flaw it keeps
    /// that the base states.
    pub flaws: Vec<String>,
    /// The hypercase's committed files, the outcome among them, by their paths
    /// under `out/<test>/<lang>/`.
    pub files: BTreeMap<String, Vec<u8>>,
    /// A file morphism's committed product, by its files' paths under
    /// `via/<test>/<lang>/`, and empty when the input commits none. It is
    /// `None` for every other test.
    pub product: Option<BTreeMap<String, Vec<u8>>>,
    /// The text of the gap that marks the hypercase, which no update writes
    /// while it has committed files: what is right, and the issue it waits
    /// on. It is "" when no gap marks the hypercase. A hand-written variant's
    /// gaps are its own; a perturbation's variant's are the base's that
    /// start `perturbation/<name>/<lang>`. The framework exempts no known
    /// gap from a check: each check decides whether a known gap excuses a
    /// hypercase. The gap's bytes are read as UTF-8, each invalid sequence as
    /// U+FFFD, where Go's string holds them as they are.
    pub gap: String,
    /// For a hypercase on a perturbation's variant, the text of the gap that
    /// marks the variant itself, a line of the base's that starts
    /// `perturbation/<name>/<lang> *`, which says the variant is wrong, and
    /// with it what each of its hypercases commits. It is "" where no gap marks
    /// the variant. A check decides whether it excuses the hypercase, as for
    /// `gap`, and its bytes are read as `gap`'s are. Go: Hypercase.VariantGap.
    pub variant_gap: String,
    /// What the input states of properties, which hypotheses read, and no
    /// corpus check.
    pub(crate) stated: Vec<Statement>,
}

impl Hypercase {
    /// The hypercase's address, as a page's link names it: `<type>/<archive>`,
    /// then `/<input>` for a variant, then `#<test>/<lang>`. Go: Hypercase.ID.
    pub fn id(&self) -> HypercaseId {
        HypercaseId::new(&self.r#type, &self.archive, &self.input, &self.test)
    }

    /// The hypercase's input, as its node names it: `<type>/<archive>`, then
    /// `/<input>` for a variant. Go: Hypercase.inputName.
    pub(crate) fn input_name(&self) -> String {
        HypercaseId::new(&self.r#type, &self.archive, &self.input, &TestId::ZERO).to_string()
    }
}

/// A test as its package's registry records it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: TestKind,
    pub name: String,
    pub description: String,
    /// The package that owns the test, by its directory relative to the
    /// workspace root: ., ./format.
    pub package: String,
    /// A suite's classifier, or `None` for none.
    pub classifier: Option<String>,
}

/// What a test is. Go: the strings "suite" and "morphism".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestKind {
    Suite,
    Morphism,
}

impl Registrations {
    /// Go: addCheck. A check's name is a Name, and its function a required
    /// field, so Go's refusals of them don't arise.
    pub(crate) fn add_check(&mut self, c: Check) {
        self.check_check_name(&c.name, "corpus check");
        self.checks.push(RegisteredCheck {
            name: c.name,
            description: c.description,
            of: CheckOf::Corpus(c.run),
        });
    }

    /// Refuses a second corpus check, hypothesis or cross-check of one name
    /// in the package, whose findings share checks/ in the package's harness
    /// directory: `kind` says which the new one is, as
    /// [`RegisteredCheck::kind`] does. Go: checkCheckName.
    pub(crate) fn check_check_name(&self, name: &Name, kind: &str) {
        for o in &self.checks {
            if o.name != *name {
                continue;
            }
            let was = o.kind();
            if was == kind && kind == "corpus check" {
                refuse(&format!(
                    "two corpus checks are named {name}. Check names are unique per package; rename one."
                ));
            } else if was == kind && kind == "hypothesis" {
                refuse(&format!(
                    "two hypotheses are named {name}. Hypothesis names are unique per package; rename one."
                ));
            } else if was == kind {
                refuse(&format!(
                    "two cross-checks are named {name}. Cross-check names are unique per package; rename one."
                ));
            } else if was != "cross-check" && kind != "cross-check" {
                refuse(&format!(
                    "a corpus check and a hypothesis are named {name}. Their findings share checks/ in the package's harness directory, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."
                ));
            } else {
                let other = if was == "cross-check" { kind } else { was };
                refuse(&format!(
                    "a {other} and a cross-check are named {name}. Their findings share checks/ in the package's harness directory, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."
                ));
            }
        }
    }
}

impl Runner {
    /// The directory of the package's findings, `checks/` in its harness
    /// directory. Go: findingsDir.
    fn findings_dir(&self) -> String {
        jenny::fs::join(&[&self.top, &self.harness, subtree::CHECKS_DIR])
    }
}

/// What each check reads, once the hypercases have run: the hypercases, or why they
/// can't be read.
type CheckHypercases = Rc<RefCell<Option<Result<ReadHypercases, HypercasesError>>>>;

/// The hypercases over the corpus root, as [`Runner::read_hypercases`] gives them.
struct ReadHypercases {
    hypercases: Vec<Hypercase>,
}

/// Plans the package's corpus checks, hypotheses and cross-checks, each
/// the test checks/<name>, over the hypercases as the files on disk commit
/// them, and, before them, the work on the run's root that reads the
/// hypercases, whichever checks the harness's filter selects. Go: runChecks.
pub(crate) fn run_checks(
    plan: &mut Plan<Runner>,
    declared: Result<registry::Declared, registry::DeclaredFailure>,
) {
    let checks = plan.state().checks.clone();
    if checks.is_empty() {
        return;
    }
    let hypercases: CheckHypercases = Rc::default();
    {
        let hypercases = hypercases.clone();
        plan.work(move |r, _| {
            let read = match &declared {
                Ok(d) => r.read_hypercases(d),
                Err(registry::DeclaredFailure::Set(registry::SetFailure::Refused(_))) => {
                    Err(HypercasesError::Refused)
                }
                Err(registry::DeclaredFailure::Set(registry::SetFailure::Reading(err))) => {
                    Err(HypercasesError::Other(err.clone()))
                }
                Err(registry::DeclaredFailure::Disagree(_)) => Err(HypercasesError::Disagree),
            };
            *hypercases.borrow_mut() = Some(read.map(|hypercases| ReadHypercases { hypercases }))
        });
    }
    plan.checks();
    for c in checks {
        let (name, hypercases) = (c.name.clone(), hypercases.clone());
        plan.check(name.as_str(), move |r, t| {
            let hypercases = hypercases.borrow();
            match hypercases.as_ref().expect("the hypercases, read before any check runs") {
                Err(HypercasesError::Refused) if r.update => t.skip(format_args!(
                    "{} can't read its hypercases yet: the run refuses registries of {}, and says why of each.\nThe {} update {}, so {} may yet write some of them, and this update writes no findings for the check. An update runs it once the registries can be read, and until then a normal run fails on them.",
                    c.what(),
                    r.root_name(),
                    ROOT_POSSESSIVE.rust,
                    UPDATE_RUNS.rust,
                    LATER_UPDATES.rust
                )),
                Err(HypercasesError::Refused) => t.error(format_args!(
                    "{} can't read its hypercases: the run refuses registries of {}, and says why of each. No check runs, and an update writes no findings.",
                    c.what(),
                    r.root_name()
                )),
                Err(HypercasesError::Disagree) if r.update => t.skip(format_args!(
                    "{} can't read its hypercases yet: the registries of {} disagree, and the run says how.\nThe {} update {}, so {} may yet write some of them, and this update writes no findings for the check. An update runs it once the registries agree, and until then a normal run fails on them.",
                    c.what(),
                    r.root_name(),
                    ROOT_POSSESSIVE.rust,
                    UPDATE_RUNS.rust,
                    LATER_UPDATES.rust
                )),
                Err(HypercasesError::Disagree) => t.error(format_args!(
                    "{} can't read its hypercases: the registries of {} disagree, and the run says how. No check runs, and an update writes no findings.",
                    c.what(),
                    r.root_name()
                )),
                Err(HypercasesError::Other(err)) => match err.find::<walk::EntryError>() {
                    Some(entry) => t.error(format_args!(
                        "{} can't read its hypercases: {}. No check runs, and an update writes no findings.\n{}.",
                        c.what(),
                        entry.what(&entry.path),
                        entry.fix
                    )),
                    None => t.error(format_args!(
                        "{} can't read its hypercases: {}\nFix what the message names. No check runs, and an update writes no findings.",
                        c.what(),
                        err
                    )),
                },
                Ok(read) => r.run_check(t, &c, read),
            }
        });
    }
    plan.end();
}

impl Runner {
    /// Runs one check, a corpus check's function or a hypothesis's or a
    /// cross-check's evaluation, and judges what it gave. The check reads
    /// the hypercases through a shared reference, so no check sees what another
    /// changed, as Go's copy of the hypercases for each check, cloneHypercases,
    /// ensures. Go: the body of runChecks' subtest.
    fn run_check(&self, t: &mut NodeRun<'_>, c: &RegisteredCheck, read: &ReadHypercases) {
        let mut ran = None;
        let p = match &c.of {
            CheckOf::Hypothesis(h) => {
                let own = own_hypercases(&read.hypercases);
                let missing = self.unrun_inputs(h, &own);
                if !missing.is_empty() {
                    t.skip(format_args!(
                        "the hypothesis {} classifies inputs by its predicate, and the hypercases of {} didn't run, so the predicate didn't classify them. A run that runs every hypercase evaluates it.",
                        h.name,
                        and_list(&missing)
                    ));
                    return;
                }
                let uncovered = |property: &str| self.uncovered_corpora(&own, property);
                let mut got = None;
                let p = call(|_| got = Some(self.evaluate_hypothesis(h, &own, &uncovered)));
                // The workspace's update runs packages one after another,
                // so a package whose update runs later writes its registry
                // after this one reads it.
                if self.update
                    && let Some(Err(unsettled @ HypothesisError::Unsettled(_))) = &got
                {
                    t.skip(format_args!(
                        "the hypothesis {} can't be evaluated yet: {}.\nThe {} update {} the registry that settles it, and this update writes no findings for the hypothesis. An update evaluates it once the registries settle it, and until then a normal run fails on it.",
                        h.name,
                        unsettled,
                        ROOT_POSSESSIVE.rust,
                        UPDATE_ORDER.rust
                    ));
                    return;
                }
                ran = got.map(|r| {
                    r.map_err(|err| match err {
                        HypothesisError::Read(err) => err,
                        err => jenny::Error::new(err.to_string()),
                    })
                });
                p
            }
            CheckOf::CrossCheck(cl) => {
                let own: Vec<String> = self.tests.iter().map(|t| t.name.clone()).collect();
                let mut got = None;
                let hypercases = own_hypercases(&read.hypercases);
                let p = call(|_| got = Some(evaluate_cross_check(cl, &hypercases, &own)));
                // The workspace's update runs packages one after another,
                // so a package whose update runs later writes the files the
                // cross-check compares after this one reads them.
                if self.update
                    && let Some(Err(unsettled @ CrossCheckError::Unsettled(_))) = &got
                {
                    t.skip(format_args!(
                        "the cross-check {} can't be checked yet: {}\nThe {} update {} the files it compares, and this update writes no findings for the cross-check. An update checks it once those files settle, and until then a normal run fails on it.",
                        c.name,
                        unsettled,
                        ROOT_POSSESSIVE.rust,
                        UPDATE_ORDER.rust
                    ));
                    return;
                }
                ran = got.map(|r| r.map_err(|err| jenny::Error::new(err.to_string())));
                p
            }
            CheckOf::Corpus(run) => {
                let p = call(|_| {
                    ran = Some(
                        run(&read.hypercases).map_err(|err| jenny::Error::new(err.to_string())),
                    )
                });
                p
            }
        };
        self.judge_check(t, c, &p, ran);
    }

    /// Judges what one check gave, a corpus check's run or a hypothesis's
    /// or a cross-check's evaluation, as [`call`] caught it: it fails on a
    /// panic or an error, and otherwise compares the findings with their
    /// golden, or writes them in an update. Go: judgeCheck.
    fn judge_check(
        &self,
        t: &mut NodeRun<'_>,
        c: &RegisteredCheck,
        p: &Called,
        ran: Option<Result<Vec<String>, jenny::Error>>,
    ) {
        if p.panicked {
            t.error(format_args!(
                "{} panicked: {}\nFix the check. An update writes no findings.",
                c.what(),
                p.panic_value
            ));
            return;
        }
        let mut findings = match ran.expect("a check that didn't panic returned") {
            Ok(findings) => findings,
            Err(err) => {
                match c.of {
                    CheckOf::Hypothesis(_) => match err.find::<walk::EntryError>() {
                        Some(entry) => t.error(format_args!(
                            "{} can't read the inputs no {} test runs over: {}. An update writes no findings.\n{}.",
                            c.what(),
                            LANG.rust,
                            entry.what(&entry.path),
                            entry.fix
                        )),
                        None => t.error(format_args!(
                            "{} fails: {err}.\nAn update writes no findings.",
                            c.what()
                        )),
                    },
                    CheckOf::CrossCheck(_) => t.error(format_args!(
                        "{} fails: {err}\nAn update writes no findings.",
                        c.what()
                    )),
                    CheckOf::Corpus(_) => t.error(format_args!(
                        "the corpus check {} fails: {err}\nThe hypercases violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings.",
                        c.name,
                    )),
                }
                return;
            }
        };
        for f in &findings {
            if f.is_empty() {
                t.error(format_args!(
                    "{} gave an empty finding.\nFix the check: a finding says something, on one line. An update writes no findings.",
                    c.what()
                ));
                return;
            }
            if f.contains('\n') {
                t.error(format_args!(
                    "{} gave a finding that holds a newline: {}.\nFix the check: a finding is one line. An update writes no findings.",
                    c.what(),
                    quote(f)
                ));
                return;
            }
        }
        findings.sort();
        findings.dedup();
        let mut data = Vec::new();
        for f in &findings {
            data.extend_from_slice(f.as_bytes());
            data.push(b'\n');
        }
        let dir = self.findings_dir();
        let golden = jenny::fs::join(&[dir.as_str(), &format!("{}.txt", c.name)]);
        let got = match osfs::read_file(&golden) {
            Ok(got) => Some(got),
            Err(err) if err.is_not_exist() => None,
            Err(err) => {
                t.error(format_args!("reading {}: {}", self.rel(&golden), err));
                return;
            }
        };
        if self.update {
            if got.as_ref() == Some(&data) {
                return;
            }
            if let Err(err) = osfs::mkdir_all(&dir, FileMode(0o755)) {
                t.error(format_args!("writing {}: {}", self.rel(&golden), err));
                return;
            }
            if let Err(err) = tempwrite::unsynced(&golden, &data) {
                t.error(format_args!("writing {}: {}", self.rel(&golden), err));
            }
            return;
        }
        match got {
            None => t.error(format_args!(
                "{}, {}'s findings, has no golden.\nRun {} to write it, and read it before committing.",
                self.rel(&golden),
                c.what(),
                self.update_cmd()
            )),
            Some(got) if got != data => t.error(format_args!(
                "{}, {}'s findings, differs (-golden +got):\n{}\nIf the change is intended, run {} and read the diff before committing.",
                self.rel(&golden),
                c.what(),
                trim_newline(&diff::lines(&got, &data)),
                self.update_cmd()
            )),
            Some(_) => {}
        }
    }

    /// Reads every hypercase over the corpus root: each input of each archive in
    /// each corpus `d`, its registries merged, has tests packages own over,
    /// and each such test. They are sorted by corpus, then archive, then
    /// input, the base first, then its hand-written variants in the order
    /// written, then its perturbations' by name, then test. An archive that
    /// can't be read, or a hypercase's outcome, is an error, and so is a
    /// perturbation's variant whose flaws can't be known: one no corpus
    /// type lists, or one its perturbation declines by the flaws the base
    /// states, unless the archive records the decline, with the variant's
    /// declined section and none of its inputs, or a gap marks the variant,
    /// whose committed inputs no update rewrites while the gap stands. A
    /// variant whose decline the archive records has no hypercases. An entry of
    /// a corpus's directory that [`walk::inputs`] refuses is a
    /// [`walk::EntryError`]. Go: readHypercases.
    fn read_hypercases(&self, d: &registry::Declared) -> Result<Vec<Hypercase>, HypercasesError> {
        /// A test over one corpus, and its path from the corpus.
        struct CorpusTest {
            entry: Entry,
            id: TestId,
            path: Vec<TestId>,
        }
        // corpus → its tests
        let mut tests: BTreeMap<String, Vec<CorpusTest>> = BTreeMap::new();
        // corpus → perturbation's variant → its declaration
        let mut perturbations: HashMap<&str, HashMap<&InputId, &registry::Perturbation>> =
            HashMap::new();
        for c in &d.corpora {
            perturbations.insert(
                &c.dir,
                c.perturbations
                    .iter()
                    .map(|tr| (&tr.id, &tr.entry))
                    .collect(),
            );
        }
        for test in &d.tests {
            let Some(owner) = &test.owner else {
                continue;
            };
            let (kind, description, classifier) = match &test.entry {
                registry::TestEntry::Suite(s) => (
                    TestKind::Suite,
                    &s.description,
                    s.classifier.as_ref().map(|cl| cl.name.clone()),
                ),
                registry::TestEntry::Morphism(l) => (TestKind::Morphism, &l.description, None),
            };
            let e = Entry {
                kind,
                name: test.id.name().to_string(),
                description: description.clone(),
                package: self.pkg_name(&self.under_root(owner.package.dir())),
                classifier,
            };
            // Parse refuses paths that aren't one from each corpus, so each
            // corpus has its path at its index.
            let paths = test.paths();
            for (i, corpus) in test.corpora().into_iter().enumerate() {
                let path = paths[i]
                    .morphisms
                    .iter()
                    .map(|l| TestId::new(l, test.id.lang()))
                    .collect();
                tests.entry(corpus).or_default().push(CorpusTest {
                    entry: e.clone(),
                    id: test.id.clone(),
                    path,
                });
            }
        }
        let mut hypercases = Vec::new();
        for (corpus, tests) in &mut tests {
            tests.sort_by(|a, b| a.id.cmp(&b.id));
            let listed = walk::inputs(&self.root_fs(), &introot::corpus(corpus), self.update)?;
            for input in listed {
                let (name, p) = (input.name.as_str(), self.under_root(&input.path));
                let data = osfs::read_file(&p)?;
                let a = match archive::parse(&data).check() {
                    Ok(a) => a,
                    Err(ps) => {
                        return Err(jenny::Error::new(format!(
                            "{} has problems of form:\n{}",
                            self.rel(&p),
                            problem_list(&ps)
                        ))
                        .into());
                    }
                };
                let merged = self
                    .read_merged(d, corpus, name, a.archive())
                    .map_err(|err| {
                        jenny::Error::new(format!(
                            "reading the files of {} in the harness directories: {}",
                            self.rel(&p),
                            err
                        ))
                    })?;
                // The archive's check passed, and each file merged is a
                // member a harness directory's layout has a place for, whose
                // path a checkout can keep, as subtree::read reads none
                // other, of a test or perturbation the archive's sections
                // don't name,
                // each read from the one package that owns it, so the merge
                // has no problem of form either. Go reads the merge
                // unchecked.
                let a = merged
                    .check_with_written()
                    .expect("an archive whose check passed, merged with harness directories");
                /// An input whose hypercases the checks read.
                struct CheckedInput {
                    id: InputId,
                    flaws: Vec<String>,
                    properties: Vec<Statement>,
                    /// The text of the gap that marks a perturbation's
                    /// variant.
                    variant_gap: String,
                }
                let (stated, marks) = (a.flaws(), hcmarks::marks(&a));
                let mut inputs = vec![CheckedInput {
                    id: InputId::BASE,
                    flaws: stated.clone(),
                    properties: a.properties(),
                    variant_gap: String::new(),
                }];
                for v in a.variants() {
                    let mut c = CheckedInput {
                        id: v.id.clone(),
                        flaws: v.flaws.clone(),
                        properties: v.properties.clone(),
                        variant_gap: String::new(),
                    };
                    let tr_name = v.id.name();
                    if v.id.kind() == Some(InputKind::Perturbation) {
                        // read_declared reads the variants of the
                        // perturbations the corpus type lists alone.
                        let tr = perturbations
                            .get(corpus.as_str())
                            .and_then(|trs| trs.get(&v.id))
                            .expect("a perturbation the corpus type lists");
                        let declined = a
                            .archive()
                            .section(&v.id.section(DECLINED).to_string())
                            .is_some();
                        if declined && !v.inputs {
                            continue;
                        }
                        // A gap that marks the variant whose files are
                        // committed keeps its committed inputs, whatever the
                        // perturbation makes now, and the run of the package
                        // that owns it reports a decline.
                        let mark = marks
                            .get(&hcmarks::Hypercase {
                                input: v.id.clone(),
                                test: TestId::ZERO,
                            })
                            .filter(|_| v.inputs || declined);
                        if let Some(m) = mark {
                            c.variant_gap = String::from_utf8_lossy(&m.text).into_owned();
                        }
                        let neither;
                        (c.flaws, neither) = registry::variant_flaws(&tr.gives, &tr.keeps, &stated);
                        if !neither.is_empty() && mark.is_none() {
                            let unrecorded = if declined {
                                "Its declined file sits beside the variant's inputs, so it records no decline"
                            } else {
                                "Its committed files don't record the decline"
                            };
                            return Err(jenny::Error::new(format!(
                                "{}: {} has committed files, and {tr_name} declines the base: the base states {}, which {tr_name} neither gives nor keeps. {unrecorded}: the update of the package that owns {tr_name} records it",
                                self.rel(&p),
                                v.id,
                                and_list(&neither)
                            ))
                            .into());
                        }
                    }
                    inputs.push(c);
                }
                for c in &inputs {
                    for test in tests.iter() {
                        // A perturbation's variant is made, and its hypercases
                        // run, by the hypercase of its language.
                        if c.id.kind() == Some(InputKind::Perturbation)
                            && c.id.lang() != test.id.lang()
                        {
                            continue;
                        }
                        let e = &test.entry;
                        let files = hcmarks::committed(a.archive(), &c.id.out_dir(&test.id));
                        let product = d
                            .test(&test.id)
                            .and_then(|l| l.morphism())
                            .is_some_and(|l| l.file)
                            .then(|| hcmarks::committed(a.archive(), &c.id.via_dir(&test.id)));
                        let outcome = match files.get(OUTCOME_FILE) {
                            None => None,
                            Some(data) => Some(parse_outcome(data).map_err(|err| {
                                jenny::Error::new(format!(
                                    "{}, {}: {}",
                                    self.rel(&p),
                                    c.id.out(&test.id, OUTCOME_FILE),
                                    err
                                ))
                            })?),
                        };
                        hypercases.push(Hypercase {
                            r#type: corpus.clone(),
                            archive: name.to_owned(),
                            input: c.id.clone(),
                            test: test.id.clone(),
                            outcome,
                            entry: e.clone(),
                            path: test.path.clone(),
                            flaws: c.flaws.clone(),
                            files,
                            product,
                            gap: marks
                                .get(&hcmarks::Hypercase {
                                    input: c.id.clone(),
                                    test: test.id.clone(),
                                })
                                .map(|m| String::from_utf8_lossy(&m.text).into_owned())
                                .unwrap_or_default(),
                            variant_gap: c.variant_gap.clone(),
                            stated: c.properties.clone(),
                        });
                    }
                }
            }
        }
        Ok(hypercases)
    }

    /// The directories under the corpus root's testdata/ whose archives
    /// are inputs of none of `hypercases`, the hypercases of this language's tests,
    /// since no registry of the language has a test over their corpus, and
    /// the inputs there, as [`walk::inputs`] lists them, that state
    /// `property`, P or anti-P, in their properties sections. An entry of
    /// such a directory that [`walk::inputs`] refuses is a
    /// [`walk::EntryError`]. An archive's statements are read whether or not
    /// [`archive::Archive::check`] passes it, as
    /// [`archive::CheckedArchive::properties`] and
    /// [`archive::CheckedArchive::variants`] read them. Go:
    /// uncoveredCorpora.
    pub(crate) fn uncovered_corpora(&self, hypercases: &[Hypercase], property: &str) -> Uncovered {
        let covered: BTreeSet<String> = hypercases.iter().map(|c| c.r#type.clone()).collect();
        let td = self.abs(&self.root.testdata());
        let (outside, _, err) = walk::archives_outside(&td, &self.others, &covered);
        if let Some(err) = err
            && !err.is_not_exist()
        {
            return Err(err);
        }
        let mut found: BTreeSet<String> = BTreeSet::new();
        for p in &outside {
            // Go's filepath.ToSlash, the identity on Unix.
            let dir = must_rel(&td, &jenny::fs::dir(p));
            if dir != "." {
                found.insert(dir);
            }
        }
        let states = |stmts: &[Statement]| stmts.iter().any(|st| st.property == property);
        let dirs: Vec<String> = found.into_iter().collect();
        let fsys = self.root_fs();
        let mut stating = Vec::new();
        for dir in &dirs {
            for input in walk::inputs(&fsys, &introot::corpus(dir), self.update)? {
                let data = osfs::read_file(&self.under_root(&input.path)).map_err(|err| {
                    jenny::Error::new(format!("reading {}: {}", self.in_root(&input.path), err))
                })?;
                let a = archive::parse(&data);
                let properties = a
                    .section(PROPERTIES)
                    .map_or_else(Vec::new, |data| parse_properties(data).0);
                if states(&properties) {
                    stating.push(UncoveredInput {
                        dir: dir.clone(),
                        name: HypercaseId::new(dir, &input.name, &InputId::BASE, &TestId::ZERO)
                            .to_string(),
                    });
                }
                for v in variants(&a) {
                    if v.id.kind() == Some(InputKind::Variant) && states(&v.properties) {
                        stating.push(UncoveredInput {
                            dir: dir.clone(),
                            name: HypercaseId::new(dir, &input.name, &v.id, &TestId::ZERO)
                                .to_string(),
                        });
                    }
                }
            }
        }
        Ok((dirs, stating))
    }
}

/// The hypercases of this hypercase's tests: those whose test is in its
/// language, which hypotheses and cross-checks compare. Go: ownHypercases.
fn own_hypercases(hypercases: &[Hypercase]) -> Vec<Hypercase> {
    hypercases
        .iter()
        .filter(|c| c.test.lang() == LANG.rust)
        .cloned()
        .collect()
}

/// Why the checks can't read the hypercases. Go: the error runChecks reads,
/// ReadDeclared's or readHypercases', which it tells apart with errors.As.
enum HypercasesError {
    /// The run refuses registries of the corpus root, as
    /// [`registry::SetFailure::Refused`] gives them, and the run's root
    /// says why of each. Go: registry.SetErrors.
    Refused,
    /// The corpus root's registries disagree, as
    /// [`registry::DeclaredFailure::Disagree`] gives them, and the run's
    /// root says how. Go: registry.Disagreements.
    Disagree,
    /// Any other error.
    Other(jenny::Error),
}

impl From<jenny::Error> for HypercasesError {
    fn from(err: jenny::Error) -> HypercasesError {
        HypercasesError::Other(err)
    }
}
