// Ported from github.com/sdboyer/hypercase/checks.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use jenny::fs::FileMode;
use jenny::quote::quote;

use crate::Error;
use crate::archive::{
    self, CHECKS_DIR, DECLINED, InputKind, Name, OUT, OUTCOME_FILE, Outcome, PROPERTIES, Statement,
    VIA, parse_outcome, parse_properties, valid_name, variants,
};
use crate::crosschecks::{CrossCheckError, RegisteredCrossCheck, evaluate_cross_check};
use crate::harness::{NodeRun, Plan};
use crate::hypotheses::{HypothesisError, RegisteredHypothesis, Uncovered};
use crate::internal::cases as casemarks;
use crate::internal::{diff, osfs, registry, walk};
use crate::perturbations::trim_newline;
use crate::register::{Registrations, refuse};
use crate::rootcheck::must_rel;
use crate::run::{Called, Runner, and_list, call, committed_under, problem_list};
use crate::toolchain::{ROOT_POSSESSIVE, TEST_FILE, UPDATE_ORDER};

/// A corpus check: an assertion about a group of cases, read from their
/// committed files. It never runs a suite, a converter or a perturbation.
/// The package that registers it owns it, and [`main`](crate::main) runs it
/// as the case `checks/<name>`, once the package's cases have run.
///
/// Its findings are a golden, `testdata/checks/<name>.txt` in the package's
/// directory: one finding per line, sorted byte by byte, each once. A
/// normal run compares them, and an update writes them.
#[derive(Clone)]
pub struct Check {
    /// The check's name, and that of its findings' file, under the naming
    /// rule. Names are unique per package.
    pub name: Name,
    /// What the check asserts. It is required.
    pub description: String,
    /// Reads every case over the corpus root, known gaps included, and
    /// returns the check's findings, each one line, not empty. An error is
    /// a requirement the cases violate: it fails every run, updates
    /// included, and an update then writes no findings. So does a panic.
    pub run: CheckFn,
}

/// A corpus check's function: [`Check::run`].
pub type CheckFn = Rc<dyn Fn(&[Case]) -> Result<Vec<String>, Error>>;

/// A check the package registered: a corpus check, or a hypothesis or a
/// cross-check, whose findings the framework computes. Their findings
/// share `testdata/checks/`, so their names are one name space. Go: Check,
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
    Hypothesis(Rc<RegisteredHypothesis>),
    /// A cross-check, which the framework evaluates.
    CrossCheck(Rc<RegisteredCrossCheck>),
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
    pub(crate) fn hypothesis(&self) -> Option<&Rc<RegisteredHypothesis>> {
        match &self.of {
            CheckOf::Hypothesis(h) => Some(h),
            CheckOf::Corpus(_) | CheckOf::CrossCheck(_) => None,
        }
    }

    /// The cross-check the check evaluates, if it is one.
    pub(crate) fn cross_check(&self) -> Option<&Rc<RegisteredCrossCheck>> {
        match &self.of {
            CheckOf::CrossCheck(cl) => Some(cl),
            CheckOf::Corpus(_) | CheckOf::Hypothesis(_) => None,
        }
    }
}

/// A case as a corpus check sees it, one input through one test: what the
/// archives and the registries under the corpus root commit, read from
/// disk.
#[derive(Clone, Debug)]
pub struct Case {
    /// The input's corpus, by its directory, `testdata/<type>/` under the
    /// corpus root.
    pub r#type: String,
    /// The archive's name, less .txtar.
    pub archive: String,
    /// The input within the archive: "" for the archive's base, or
    /// `variant/<name>` or `perturbation/<name>` for one of its variants.
    pub input: String,
    /// The test's name.
    pub test: String,
    /// The case's committed outcome, or `None` when the case has no outcome
    /// file. Go: the zero Outcome.
    pub outcome: Option<Outcome>,
    /// The case's test, as its package's registry records it.
    pub entry: Entry,
    /// The converters the test's input passes through from the input's
    /// corpus type, nearest the test first, as the registry of the test's
    /// package records them: resolve, then parse, for evaluate's case of a
    /// sheet, and past a file converter, resolve, parse, then import, for
    /// its case of a CSV that import makes a sheet of. Each is a
    /// converter's test. Where the root-package check passes, each
    /// converter's case of the input is the one the case is built through:
    /// a package that uses a converter reaches it from each corpus by the
    /// path the converter's owner records. It is empty for a test that
    /// consumes its corpus type, and for a suite that runs over its
    /// corpus's raw input views.
    pub path: Vec<String>,
    /// What the input states: the base's flaws, a hand-written
    /// variant's own, or what a perturbation gives and each flaw it keeps
    /// that the base states.
    pub flaws: Vec<String>,
    /// The case's committed files, the outcome among them, by their paths
    /// under `out/<test>/`.
    pub files: BTreeMap<String, Vec<u8>>,
    /// A file converter's committed product, by its files' paths under
    /// `via/<test>/`, and empty when the input commits none. It is `None`
    /// for every other test.
    pub product: Option<BTreeMap<String, Vec<u8>>>,
    /// The text of the gaps line that marks the case, which no update
    /// writes while it has committed files: what is right, and the issue it waits
    /// on. It is "" when no line marks the case. A hand-written variant's
    /// lines are its own gaps'; a perturbation's variant's are the base's that
    /// start `perturbation/<name>`. The framework exempts no known gap from
    /// a check: each check decides whether a known gap excuses a case. The
    /// line's bytes are read as UTF-8, each invalid sequence as U+FFFD,
    /// where Go's string holds them as they are.
    pub gap: String,
    /// What the input states of properties, which hypotheses read, and no
    /// corpus check.
    pub(crate) stated: Vec<Statement>,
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

/// What a test is. Go: the strings "suite" and "converter".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestKind {
    Suite,
    Converter,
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
    /// in the package, whose findings share testdata/checks/: `kind` says
    /// which the new one is, as [`RegisteredCheck::kind`] does. Go:
    /// checkCheckName.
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
                    "a corpus check and a hypothesis are named {name}. Their findings share testdata/checks/, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."
                ));
            } else {
                let other = if was == "cross-check" { kind } else { was };
                refuse(&format!(
                    "a {other} and a cross-check are named {name}. Their findings share testdata/checks/, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."
                ));
            }
        }
    }
}

impl Runner {
    /// The directory of the package's findings. Go: findingsDir.
    fn findings_dir(&self) -> String {
        jenny::fs::join(&[self.pkg_dir.as_str(), "testdata", CHECKS_DIR])
    }
}

/// What each check reads, once the cases have run: the cases, and the
/// other corpus roots below this one, or why they can't be read.
type CheckCases = Rc<RefCell<Option<Result<ReadCases, CasesError>>>>;

/// The cases over the corpus root, and the other corpus roots below it, by
/// path, as [`Runner::read_cases`] gives them.
struct ReadCases {
    cases: Vec<Case>,
    others: BTreeSet<String>,
}

/// Plans the package's corpus checks, hypotheses and cross-checks, each
/// the test checks/<name>, over the cases as the files on disk commit
/// them, and, before them, the work on the run's root that fails each
/// findings file no check of the package owns, and that reads the cases,
/// whichever checks the harness's filter selects. Go: runChecks.
pub(crate) fn run_checks(plan: &mut Plan<Runner>, found: Vec<registry::Found>) {
    plan.work(|r, t| r.orphan_findings(t));
    let checks = plan.state().checks.clone();
    if checks.is_empty() {
        return;
    }
    let cases: CheckCases = Rc::default();
    {
        let cases = cases.clone();
        plan.work(move |r, _| {
            *cases.borrow_mut() = Some(
                r.read_cases(&found)
                    .map(|(cases, others)| ReadCases { cases, others }),
            )
        });
    }
    plan.checks();
    for c in checks {
        let (name, cases) = (c.name.clone(), cases.clone());
        plan.check(name.as_str(), move |r, t| {
            let cases = cases.borrow();
            match cases.as_ref().expect("the cases, read before any check runs") {
                Err(CasesError::Registry(reg)) if reg.tested => t.error(format_args!(
                    "{} can't read its cases: {} can't be read: {}. No check runs, and an update writes no findings.\nRun {} to write it.",
                    c.what(),
                    reg.path,
                    reg.err,
                    r.update_cmd()
                )),
                Err(CasesError::Registry(reg)) => t.error(format_args!(
                    "{} can't read its cases: {} can't be read: {}, and {} holds no {}, so no update writes it. No check runs, and an update writes no findings.\nDelete {}.",
                    c.what(),
                    reg.path,
                    reg.err,
                    reg.dir,
                    TEST_FILE.rust,
                    reg.path
                )),
                Err(CasesError::Other(err)) => t.error(format_args!(
                    "{} can't read its cases: {}\nFix what the message names. No check runs, and an update writes no findings.",
                    c.what(),
                    err
                )),
                Ok(read) => r.run_check(t, &c, read),
            }
        });
    }
    plan.end();
}

impl Runner {
    /// Runs one check, a corpus check's function or a hypothesis's or a
    /// cross-check's evaluation, and judges what it gave. The check reads
    /// the cases through a shared reference, so no check sees what another
    /// changed, as Go's copy of the cases for each check, cloneCases,
    /// ensures. Go: the body of runChecks' subtest.
    fn run_check(&self, t: &mut NodeRun<'_>, c: &RegisteredCheck, read: &ReadCases) {
        let mut ran = None;
        let p = match &c.of {
            CheckOf::Hypothesis(h) => {
                let missing = self.unrun_inputs(h, &read.cases);
                if !missing.is_empty() {
                    t.skip(format_args!(
                        "the hypothesis {} classifies inputs by its predicate, and the cases of {} didn't run, so the predicate didn't classify them. A run that runs every case evaluates it.",
                        h.name,
                        and_list(&missing)
                    ));
                    return;
                }
                let uncovered =
                    |property: &str| self.uncovered_corpora(&read.others, &read.cases, property);
                let mut got = None;
                let p = call(|_| got = Some(self.evaluate_hypothesis(h, &read.cases, &uncovered)));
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
                ran = got.map(|r| r.map_err(|err| err.to_string()));
                p
            }
            CheckOf::CrossCheck(cl) => {
                let own: Vec<String> = self.tests.iter().map(|t| t.name.clone()).collect();
                let mut got = None;
                let p = call(|_| got = Some(evaluate_cross_check(cl, &read.cases, &own)));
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
                ran = got.map(|r| r.map_err(|err| err.to_string()));
                p
            }
            CheckOf::Corpus(run) => {
                let p = call(|_| ran = Some(run(&read.cases).map_err(|err| err.to_string())));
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
        ran: Option<Result<Vec<String>, String>>,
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
                    CheckOf::Hypothesis(_) => t.error(format_args!(
                        "{} fails: {err}.\nAn update writes no findings.",
                        c.what()
                    )),
                    CheckOf::CrossCheck(_) => t.error(format_args!(
                        "{} fails: {err}\nAn update writes no findings.",
                        c.what()
                    )),
                    CheckOf::Corpus(_) => t.error(format_args!(
                        "the corpus check {} fails: {err}\nThe cases violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings.",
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
            if let Err(err) = archive::write_file(&golden, &data) {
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

    /// Fails each file under the package's testdata/checks/ that is no
    /// check's findings, in a normal run. An update leaves it. Go:
    /// orphanFindings.
    fn orphan_findings(&self, t: &mut NodeRun<'_>) {
        let dir = self.findings_dir();
        let entries = match osfs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => {
                if !err.is_not_exist() {
                    t.error(format_args!("reading {}: {}", self.rel(&dir), err));
                }
                return;
            }
        };
        for e in entries {
            let p = jenny::fs::join(&[dir.as_str(), e.name()]);
            let name = e.name().strip_suffix(".txt");
            if archive::is_temp(e.name()) {
                t.error(format_args!(
                    "{} is a temp file left by a write that was cut short.\nDelete it.",
                    self.rel(&p)
                ));
            } else if self.update {
            } else if e.is_dir()
                || !name.is_some_and(|name| self.checks.iter().any(|c| c.name.as_str() == name))
            {
                t.error(format_args!(
                    "{} is the findings of no corpus check or hypothesis the package registers.\nIf a check should write it, register the check. If not, delete it by hand; {} leaves it in place.",
                    self.rel(&p),
                    self.update_cmd()
                ));
            }
        }
    }

    /// Reads every case over the corpus root: each input of each archive in
    /// each corpus a registry under the corpus root has tests over, and
    /// each such test. They are sorted by corpus, then archive, then
    /// input, the base first, then its hand-written variants in the order
    /// written, then its perturbations' by name, then test. A registry or an
    /// archive that can't be read, or a case's outcome, is an error, and so
    /// is a perturbation's variant whose flaws can't be known: one no
    /// corpus type lists, or one its perturbation declines by the flaws
    /// the base states, unless the archive records the decline, holding the
    /// variant's declined section and none of its inputs. A variant whose
    /// decline the archive records has no cases. A registry that
    /// [`registry::parse`] refuses is a [`CasesError::Registry`]. It gives
    /// too the other corpus roots below this one, by path, which
    /// registries name. Go: readCases.
    #[allow(clippy::type_complexity)]
    fn read_cases(
        &self,
        found: &[registry::Found],
    ) -> Result<(Vec<Case>, BTreeSet<String>), CasesError> {
        /// A test over one corpus, and its path from the corpus.
        struct CorpusTest {
            entry: Entry,
            path: Vec<String>,
        }
        // corpus → its tests
        let mut tests: BTreeMap<String, Vec<CorpusTest>> = BTreeMap::new();
        // the file converters, by name
        let mut products: HashMap<String, bool> = HashMap::new();
        // corpus → perturbation → its declaration
        let mut perturbations: HashMap<String, HashMap<String, registry::Perturbation>> =
            HashMap::new();
        // the other corpus roots below this one, by path
        let mut others: BTreeSet<String> = BTreeSet::new();
        for f in found {
            let data = osfs::read_file(&f.path)?;
            if let Ok(h) = registry::peek(&data)
                && h.corpus_root != self.root_rel
            {
                // Go's filepath.FromSlash, the identity on Unix.
                others.insert(jenny::fs::join(&[
                    self.workspace_root.as_str(),
                    &h.corpus_root,
                ]));
                continue;
            }
            let g = registry::parse(&data).map_err(|err| {
                CasesError::Registry(UnreadableRegistry {
                    path: self.rel(&f.path),
                    dir: self.rel(&f.pkg),
                    tested: registry::has_test_file(&f.pkg),
                    err,
                })
            })?;
            let pkg = self.pkg_name(&f.pkg);
            // Parse refuses paths that aren't one from each corpus, so each
            // corpus has its path at its index.
            let mut add = |e: Entry, corpora: &[String], paths: &[registry::Path]| {
                for (i, corpus) in corpora.iter().enumerate() {
                    tests.entry(corpus.clone()).or_default().push(CorpusTest {
                        entry: e.clone(),
                        path: paths[i].converters.clone(),
                    });
                }
            };
            for s in &g.suites {
                let e = Entry {
                    kind: TestKind::Suite,
                    name: s.name.clone(),
                    description: s.description.clone(),
                    package: pkg.clone(),
                    classifier: s.classifier.as_ref().map(|cl| cl.name.clone()),
                };
                add(e, &s.corpora, &s.paths);
            }
            for l in &g.converters {
                if !l.owned {
                    continue;
                }
                products.insert(l.name.clone(), l.file);
                let e = Entry {
                    kind: TestKind::Converter,
                    name: l.name.clone(),
                    description: l.description.clone(),
                    package: pkg.clone(),
                    classifier: None,
                };
                add(e, &l.corpora, &l.paths);
            }
            for ct in &g.types {
                let trs = perturbations.entry(ct.dir.clone()).or_default();
                for tr in &ct.perturbations {
                    trs.entry(tr.name.clone()).or_insert_with(|| tr.clone());
                }
            }
        }
        let mut cases = Vec::new();
        for (corpus, tests) in &mut tests {
            tests.sort_by(|a, b| a.entry.name.cmp(&b.entry.name));
            let dir = jenny::fs::join(&[self.corpus_root.as_str(), "testdata", corpus]);
            let entries = match osfs::read_dir(&dir) {
                Ok(entries) => entries,
                // A declared directory with no archive yet.
                Err(err) if err.is_not_exist() => continue,
                Err(err) => return Err(err.into()),
            };
            for e in entries {
                let Some(name) = e.name().strip_suffix(".txtar") else {
                    continue;
                };
                if e.is_dir() {
                    continue;
                }
                let p = jenny::fs::join(&[dir.as_str(), e.name()]);
                if !valid_name(name) {
                    return Err(jenny::Error::new(format!(
                        "{}: the archive's name breaks the naming rule",
                        self.rel(&p)
                    ))
                    .into());
                }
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
                /// An input whose cases the checks read.
                struct CheckedInput {
                    input: String,
                    prefix: String,
                    /// The variant's kind and name, "" for the base.
                    kind: String,
                    name: String,
                    flaws: Vec<String>,
                    properties: Vec<Statement>,
                }
                let (stated, marks) = (a.flaws(), casemarks::marks(&a));
                let mut inputs = vec![CheckedInput {
                    input: String::new(),
                    prefix: String::new(),
                    kind: String::new(),
                    name: String::new(),
                    flaws: stated.clone(),
                    properties: a.properties(),
                }];
                for v in a.variants() {
                    let mut c = CheckedInput {
                        input: v.input(),
                        prefix: v.prefix(),
                        kind: v.kind.as_str().to_owned(),
                        name: v.name.clone(),
                        flaws: v.flaws.clone(),
                        properties: v.properties.clone(),
                    };
                    if v.kind == InputKind::Perturbation {
                        let Some(tr) = perturbations.get(corpus).and_then(|trs| trs.get(&v.name))
                        else {
                            return Err(jenny::Error::new(format!(
                                "{} holds {}, and no corpus type of testdata/{corpus}/ lists a perturbation named {}",
                                self.rel(&p),
                                v.input(),
                                v.name
                            ))
                            .into());
                        };
                        let declined = a
                            .archive()
                            .section(&format!("{}{DECLINED}", v.prefix()))
                            .is_some();
                        if declined && !v.inputs {
                            continue;
                        }
                        let neither;
                        (c.flaws, neither) = registry::variant_flaws(&tr.gives, &tr.keeps, &stated);
                        if !neither.is_empty() {
                            let unrecorded = if declined {
                                "The archive's declined section sits beside the variant's inputs, so it records no decline"
                            } else {
                                "The archive doesn't record the decline"
                            };
                            return Err(jenny::Error::new(format!(
                                "{} holds {}, and {} declines the base: the base states {}, which {} neither gives nor keeps. {unrecorded}: the update of the package that owns {} records it",
                                self.rel(&p),
                                v.input(),
                                v.name,
                                and_list(&neither),
                                v.name,
                                v.name
                            ))
                            .into());
                        }
                    }
                    inputs.push(c);
                }
                for c in &inputs {
                    for test in tests.iter() {
                        let e = &test.entry;
                        let files =
                            committed_under(a.archive(), &format!("{}{OUT}/{}/", c.prefix, e.name));
                        let product = (e.kind == TestKind::Converter
                            && products.get(&e.name).copied().unwrap_or(false))
                        .then(|| {
                            committed_under(a.archive(), &format!("{}{VIA}/{}/", c.prefix, e.name))
                        });
                        let outcome = match files.get(OUTCOME_FILE) {
                            None => None,
                            Some(data) => Some(parse_outcome(data).map_err(|err| {
                                jenny::Error::new(format!(
                                    "{}, {}{OUT}/{}/{OUTCOME_FILE}: {}",
                                    self.rel(&p),
                                    c.prefix,
                                    e.name,
                                    err
                                ))
                            })?),
                        };
                        cases.push(Case {
                            r#type: corpus.clone(),
                            archive: name.to_owned(),
                            input: c.input.clone(),
                            test: e.name.clone(),
                            outcome,
                            entry: e.clone(),
                            path: test.path.clone(),
                            flaws: c.flaws.clone(),
                            files,
                            product,
                            gap: marks
                                .get(&casemarks::Case {
                                    kind: c.kind.clone(),
                                    name: c.name.clone(),
                                    test: e.name.clone(),
                                })
                                .map(|m| String::from_utf8_lossy(&m.text).into_owned())
                                .unwrap_or_default(),
                            stated: c.properties.clone(),
                        });
                    }
                }
            }
        }
        Ok((cases, others))
    }

    /// The directories under the corpus root's testdata/ whose archives
    /// are inputs of no case, since no registry read has a test over their
    /// corpus, and the inputs there that state `property`, P or anti-P, in
    /// their properties sections. `others` are the other corpus roots below
    /// it, by path, as [`Runner::read_cases`] gives them. An archive's
    /// statements are read whether or not [`archive::Archive::check`]
    /// passes it, as [`archive::CheckedArchive::properties`] and
    /// [`archive::CheckedArchive::variants`] read them. Go:
    /// uncoveredCorpora.
    pub(crate) fn uncovered_corpora(
        &self,
        others: &BTreeSet<String>,
        cases: &[Case],
        property: &str,
    ) -> Uncovered {
        let covered: BTreeSet<&str> = cases.iter().map(|c| c.r#type.as_str()).collect();
        let td = jenny::fs::join(&[self.corpus_root.as_str(), "testdata"]);
        let mut found: BTreeSet<String> = BTreeSet::new();
        let mut archives = Vec::new();
        let (_, err) = walk::testdata(&td, others, &mut |p, d| {
            // Go's filepath.ToSlash, the identity on Unix.
            let dir = must_rel(&td, &jenny::fs::dir(p));
            if d.name().ends_with(".txtar") && dir != "." && !covered.contains(dir.as_str()) {
                found.insert(dir);
                archives.push(p.to_owned());
            }
        });
        if let Some(err) = err
            && !err.is_not_exist()
        {
            return Err(err);
        }
        let states = |stmts: &[Statement]| stmts.iter().any(|st| st.property == property);
        let mut stating = Vec::new();
        for p in &archives {
            let data = osfs::read_file(p)
                .map_err(|err| jenny::Error::new(format!("reading {}: {}", self.rel(p), err)))?;
            let a = archive::parse(&data);
            let rel = must_rel(&td, p);
            let name = rel.strip_suffix(".txtar").unwrap_or(&rel);
            let properties = a
                .section(PROPERTIES)
                .map_or_else(Vec::new, |data| parse_properties(data).0);
            if states(&properties) {
                stating.push(name.to_owned());
            }
            for v in variants(&a) {
                if v.kind == InputKind::Variant && states(&v.properties) {
                    stating.push(format!("{name}/{}", v.input()));
                }
            }
        }
        Ok((found.into_iter().collect(), stating))
    }
}

/// Why [`Runner::read_cases`] can't read the cases. Go: readCases' error,
/// which runChecks tells apart with errors.As.
enum CasesError {
    /// A registry that [`registry::parse`] refuses. Go: an
    /// `*unreadableRegistry`.
    Registry(UnreadableRegistry),
    /// Any other error.
    Other(jenny::Error),
}

impl From<jenny::Error> for CasesError {
    fn from(err: jenny::Error) -> CasesError {
        CasesError::Other(err)
    }
}

/// A registry [`Runner::read_cases`] can't read, by its path and its
/// package's directory, relative to the workspace root, whether the
/// directory holds a test file, as [`registry::has_test_file`] reports it,
/// and why. Go: unreadableRegistry, whose Error method no message gives,
/// since runChecks words each field of it.
struct UnreadableRegistry {
    path: String,
    dir: String,
    tested: bool,
    err: jenny::Error,
}
