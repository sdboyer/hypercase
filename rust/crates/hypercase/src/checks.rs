// Ported from github.com/sdboyer/hypercase/checks.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use jenny::fs::FileMode;
use jenny::quote::quote;

use crate::Error;
use crate::archive::{
    self, CHECKS_DIR, CaseKind, DECLINED, Gap, Name, OUT, OUTCOME_FILE, Outcome, VIA,
    parse_outcome, valid_name,
};
use crate::harness::{NodeRun, Plan};
use crate::internal::{diff, osfs, registry};
use crate::perturbations::trim_newline;
use crate::register::{Registrations, refuse};
use crate::run::{Runner, and_list, call, committed_under, problem_list};
use crate::toolchain::TEST_FILE;

/// A corpus check: an assertion about a group of cases, read from their
/// committed files. It never runs a suite, a lift or a perturbation. The
/// package that registers it owns it, and [`main`](crate::main) runs it as
/// the cell `checks/<name>`, once the package's cases have run.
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
    /// Reads every case over the corpus root, frozen ones included, and
    /// returns the check's findings, each one line, not empty. An error is
    /// a requirement the cases violate: it fails every run, updates
    /// included, and an update then writes no findings. So does a panic.
    pub run: CheckFn,
}

/// A corpus check's function: [`Check::run`].
pub type CheckFn = Rc<dyn Fn(&[Cell]) -> Result<Vec<String>, Error>>;

/// A case as a corpus check sees it, one input through one test: what the
/// archives and the registries under the corpus root commit, read from
/// disk.
#[derive(Clone, Debug)]
pub struct Cell {
    /// The input's corpus, by its directory, `testdata/<type>/` under the
    /// corpus root.
    pub r#type: String,
    /// The archive's name, less .txtar.
    pub archive: String,
    /// The input within the archive: "" for the archive's base, or
    /// `variant/<name>` or `perturbation/<name>` for one of its variants.
    pub case: String,
    /// The test's name.
    pub column: String,
    /// The case's committed outcome, or `None` when the case has no outcome
    /// file. Go: the zero Outcome.
    pub outcome: Option<Outcome>,
    /// The case's test, as its package's registry records it.
    pub entry: Entry,
    /// The lifts the test's input passes through from the input's corpus
    /// type, nearest the test first, as the registry of the test's package
    /// records them: resolve, then parse, for evaluate's case of a sheet,
    /// and past a file lift, resolve, parse, then import, for its case of a
    /// CSV that import makes a sheet of. Each is a lift's test. Where the
    /// root-package check passes, each lift's case of the input is the one
    /// the case is built through: a package that uses a lift reaches it
    /// from each corpus by the path the lift's owner records. It is empty
    /// for a test that consumes its corpus type, and for a suite that runs
    /// over its corpus's raw input views.
    pub path: Vec<String>,
    /// What the input states: the base's properties, a hand-written
    /// variant's own, or what a perturbation gives and each property it keeps
    /// that the base states.
    pub properties: Vec<String>,
    /// The case's committed files, the outcome among them, by their paths
    /// under `out/<column>/`.
    pub files: BTreeMap<String, Vec<u8>>,
    /// A file lift's committed product, by its files' paths under
    /// `via/<column>/`, and empty when the input commits none. It is `None`
    /// for every other test.
    pub product: Option<BTreeMap<String, Vec<u8>>>,
    /// The text of the gaps line that marks the case, and so freezes it
    /// while it has committed files: what is right, and the issue it waits
    /// on. It is "" when no line marks the case. A hand-written variant's
    /// lines are its own gaps'; a perturbation's variant's are the base's that
    /// start `perturbation/<name>`. The framework exempts no frozen case from
    /// a check: each check decides whether a known gap excuses a case. The
    /// line's bytes are read as UTF-8, each invalid sequence as U+FFFD,
    /// where Go's string holds them as they are.
    pub gap: String,
}

/// A test as its package's registry records it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: ColumnKind,
    pub name: String,
    pub description: String,
    /// The package that owns the test, by its directory relative to the
    /// workspace root: ., ./format.
    pub package: String,
    /// A suite's classifier, or `None` for none.
    pub classifier: Option<String>,
}

/// What a column is. Go: the strings "suite" and "lift".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    Suite,
    Lift,
}

impl Registrations {
    /// Go: addCheck. A check's name is a Name, and its function a required
    /// field, so Go's refusals of them don't arise.
    pub(crate) fn add_check(&mut self, c: Check) {
        for o in &self.checks {
            if o.name == c.name {
                refuse(&format!(
                    "two corpus checks are named {}. Check names are unique per package; rename one.",
                    c.name
                ));
            }
        }
        self.checks.push(c);
    }
}

impl Runner {
    /// The directory of the package's findings. Go: findingsDir.
    fn findings_dir(&self) -> String {
        jenny::fs::join(&[self.pkg_dir.as_str(), "testdata", CHECKS_DIR])
    }
}

/// What each corpus check reads, once the cases have run: the cells, or why
/// they can't be read.
type CheckCells = Rc<RefCell<Option<Result<Vec<Cell>, CellsError>>>>;

/// Plans the package's corpus checks, each the test checks/<name>, over
/// the cells as the files on disk commit them, and, before them, the work
/// on the run's root that fails each findings file no check of the package
/// owns, and that reads the cells, whichever checks the harness's filter
/// selects. Go: runChecks.
pub(crate) fn run_checks(plan: &mut Plan<Runner>, found: Vec<registry::Found>) {
    plan.work(|r, t| r.orphan_findings(t));
    let checks = plan.state().checks.clone();
    if checks.is_empty() {
        return;
    }
    let cells: CheckCells = Rc::default();
    {
        let cells = cells.clone();
        plan.work(move |r, _| *cells.borrow_mut() = Some(r.read_cells(&found)));
    }
    plan.checks();
    for c in checks {
        let (name, cells) = (c.name.clone(), cells.clone());
        plan.check(name.as_str(), move |r, t| {
            let cells = cells.borrow();
            match cells.as_ref().expect("the cells, read before any check runs") {
                Err(CellsError::Registry(reg)) if reg.tested => t.error(format_args!(
                    "the corpus check {} can't read its cells: {} can't be read: {}. No check runs, and an update writes no findings.\nRun {} to write it.",
                    c.name,
                    reg.path,
                    reg.err,
                    r.update_cmd()
                )),
                Err(CellsError::Registry(reg)) => t.error(format_args!(
                    "the corpus check {} can't read its cells: {} can't be read: {}, and {} holds no {}, so no update writes it. No check runs, and an update writes no findings.\nDelete {}.",
                    c.name,
                    reg.path,
                    reg.err,
                    reg.dir,
                    TEST_FILE.rust,
                    reg.path
                )),
                Err(CellsError::Other(err)) => t.error(format_args!(
                    "the corpus check {} can't read its cells: {}\nFix what the message names. No check runs, and an update writes no findings.",
                    c.name,
                    err
                )),
                Ok(cells) => r.run_check(t, &c, cells),
            }
        });
    }
    plan.end();
}

impl Runner {
    /// Runs one check, and compares its findings with their golden, or
    /// writes them in an update. The check reads the cells through a
    /// shared reference, so no check sees what another changed, as Go's
    /// copy of the cells for each check, cloneCells, ensures. Go: runCheck.
    fn run_check(&self, t: &mut NodeRun<'_>, c: &Check, cells: &[Cell]) {
        let mut ran = None;
        let p = call(|_| ran = Some((c.run)(cells)));
        if p.panicked {
            t.error(format_args!(
                "the corpus check {} panicked: {}\nFix the check. An update writes no findings.",
                c.name, p.panic_value
            ));
            return;
        }
        let mut findings = match ran.expect("a check that didn't panic returned") {
            Ok(findings) => findings,
            Err(err) => {
                t.error(format_args!(
                    "the corpus check {} fails: {err}\nThe cells violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings.",
                    c.name,
                ));
                return;
            }
        };
        for f in &findings {
            if f.is_empty() {
                t.error(format_args!(
                    "the corpus check {} gave an empty finding.\nFix the check: a finding says something, on one line. An update writes no findings.",
                    c.name
                ));
                return;
            }
            if f.contains('\n') {
                t.error(format_args!(
                    "the corpus check {} gave a finding that holds a newline: {}.\nFix the check: a finding is one line. An update writes no findings.",
                    c.name,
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
                "{}, the corpus check {}'s findings, has no golden.\nRun {} to write it, and read it before committing.",
                self.rel(&golden),
                c.name,
                self.update_cmd()
            )),
            Some(got) if got != data => t.error(format_args!(
                "{}, the corpus check {}'s findings, differs (-golden +got):\n{}\nIf the change is intended, run {} and read the diff before committing.",
                self.rel(&golden),
                c.name,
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
                    "{} is the findings of no corpus check the package registers.\nIf a check should write it, register the check. If not, delete it by hand; {} leaves it in place.",
                    self.rel(&p),
                    self.update_cmd()
                ));
            }
        }
    }

    /// Reads every cell over the corpus root: each case of each archive in
    /// each corpus a registry under the corpus root has columns over, and
    /// each such column. They are sorted by corpus, then archive, then
    /// case, the base first, then its hand-written variants in the order
    /// written, then its perturbations' by name, then column. A registry or an
    /// archive that can't be read, or a cell's outcome, is an error, and so
    /// is a perturbation's variant whose properties can't be known: one no
    /// corpus type lists, or one its perturbation declines by the properties
    /// the base states, unless the archive records the decline, holding the
    /// variant's declined section and none of its inputs. A variant whose
    /// decline the archive records has no cells. A registry that
    /// [`registry::parse`] refuses is a [`CellsError::Registry`]. Go:
    /// readCells.
    fn read_cells(&self, found: &[registry::Found]) -> Result<Vec<Cell>, CellsError> {
        /// A column over one corpus, and its path from the corpus.
        struct Col {
            entry: Entry,
            path: Vec<String>,
        }
        // corpus → its columns
        let mut columns: BTreeMap<String, Vec<Col>> = BTreeMap::new();
        // the file lifts, by name
        let mut products: HashMap<String, bool> = HashMap::new();
        // corpus → perturbation → its declaration
        let mut perturbations: HashMap<String, HashMap<String, registry::Perturbation>> =
            HashMap::new();
        for f in found {
            let data = osfs::read_file(&f.path)?;
            if let Ok(h) = registry::peek(&data)
                && h.corpus_root != self.root_rel
            {
                continue;
            }
            let g = registry::parse(&data).map_err(|err| {
                CellsError::Registry(UnreadableRegistry {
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
                    columns.entry(corpus.clone()).or_default().push(Col {
                        entry: e.clone(),
                        path: paths[i].lifts.clone(),
                    });
                }
            };
            for s in &g.suites {
                let e = Entry {
                    kind: ColumnKind::Suite,
                    name: s.name.clone(),
                    description: s.description.clone(),
                    package: pkg.clone(),
                    classifier: s.classifier.as_ref().map(|cl| cl.name.clone()),
                };
                add(e, &s.corpora, &s.paths);
            }
            for l in &g.lifts {
                if !l.owned {
                    continue;
                }
                products.insert(l.name.clone(), l.file);
                let e = Entry {
                    kind: ColumnKind::Lift,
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
        let mut cells = Vec::new();
        for (corpus, cols) in &mut columns {
            cols.sort_by(|a, b| a.entry.name.cmp(&b.entry.name));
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
                /// A case whose cells the checks read.
                struct CheckedCase {
                    name: String,
                    prefix: String,
                    properties: Vec<String>,
                    /// column → the text of the line that marks its cell
                    gaps: HashMap<String, String>,
                }
                let (stated, gaps) = (a.properties(), a.gaps());
                let mut cases = vec![CheckedCase {
                    name: String::new(),
                    prefix: String::new(),
                    properties: stated.clone(),
                    gaps: gap_texts("", &gaps),
                }];
                for v in a.variants() {
                    let mut c = CheckedCase {
                        name: v.case(),
                        prefix: v.prefix(),
                        properties: v.properties.clone(),
                        gaps: gap_texts("", &v.gaps),
                    };
                    if v.kind == CaseKind::Perturbation {
                        c.gaps = gap_texts(&v.name, &gaps);
                        let Some(tr) = perturbations.get(corpus).and_then(|trs| trs.get(&v.name))
                        else {
                            return Err(jenny::Error::new(format!(
                                "{} holds {}, and no corpus type of testdata/{corpus}/ lists a perturbation named {}",
                                self.rel(&p),
                                v.case(),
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
                        (c.properties, neither) =
                            registry::variant_properties(&tr.gives, &tr.keeps, &stated);
                        if !neither.is_empty() {
                            let unrecorded = if declined {
                                "The archive's declined section sits beside the variant's inputs, so it records no decline"
                            } else {
                                "The archive doesn't record the decline"
                            };
                            return Err(jenny::Error::new(format!(
                                "{} holds {}, and {} declines the base: the base states {}, which {} neither gives nor keeps. {unrecorded}: the update of the package that owns {} records it",
                                self.rel(&p),
                                v.case(),
                                v.name,
                                and_list(&neither),
                                v.name,
                                v.name
                            ))
                            .into());
                        }
                    }
                    cases.push(c);
                }
                for c in &cases {
                    for col in cols.iter() {
                        let e = &col.entry;
                        let files =
                            committed_under(a.archive(), &format!("{}{OUT}/{}/", c.prefix, e.name));
                        let product = (e.kind == ColumnKind::Lift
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
                        cells.push(Cell {
                            r#type: corpus.clone(),
                            archive: name.to_owned(),
                            case: c.name.clone(),
                            column: e.name.clone(),
                            outcome,
                            entry: e.clone(),
                            path: col.path.clone(),
                            properties: c.properties.clone(),
                            files,
                            product,
                            gap: c.gaps.get(&e.name).cloned().unwrap_or_default(),
                        });
                    }
                }
            }
        }
        Ok(cells)
    }
}

/// The text of each line of `gaps` that marks a cell of the named
/// perturbation's variant, or, for "", of the case's own, by column, each
/// invalid UTF-8 sequence as U+FFFD. Go: gapTexts.
fn gap_texts(perturbation: &str, gaps: &[Gap]) -> HashMap<String, String> {
    gaps.iter()
        .filter(|g| g.perturbation == perturbation)
        .map(|g| {
            (
                g.column.clone(),
                String::from_utf8_lossy(&g.text).into_owned(),
            )
        })
        .collect()
}

/// Why [`Runner::read_cells`] can't read the cells. Go: readCells' error,
/// which runChecks tells apart with errors.As.
enum CellsError {
    /// A registry that [`registry::parse`] refuses. Go: an
    /// `*unreadableRegistry`.
    Registry(UnreadableRegistry),
    /// Any other error.
    Other(jenny::Error),
}

impl From<jenny::Error> for CellsError {
    fn from(err: jenny::Error) -> CellsError {
        CellsError::Other(err)
    }
}

/// A registry [`Runner::read_cells`] can't read, by its path and its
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
