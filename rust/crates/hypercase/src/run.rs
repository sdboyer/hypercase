// Ported from github.com/sdboyer/hypercase/run.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::{Any, TypeId};
use std::backtrace::Backtrace;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};

use jenny::fs::{FileMode, valid_path};
use jenny::quote::{quote, quote_bytes};

use crate::archive::{
    self, Archive, Base, CheckedArchive, Code, DECLINED, DELETE, Detail, GAPS, Gap, HypercaseId,
    IN, InputId, InputKind, Outcome, Section, TestId, VIA, parse_member, parse_outcome,
};
use crate::checks::{CheckOf, RegisteredCheck};
use crate::closing::{
    Claims, Closing, NoteKind, Notes, observing, report, skipped as skipped_outcome,
    stopped as stopped_outcome,
};
use crate::decl::{
    CodesFn, Flaw, InputFault, IssueLink, PositionsFn, Property, Range, RenderErrorFn,
};
use crate::harness::{self, HypercaseRun, NodeRun, Plan, Selection, Steps};
use crate::hypotheses::Classified;
use crate::inputs::{Origin, base_origin};
use crate::internal::root::{self as introot, CorpusRoot, Pkg, REGISTRY_FILE, RepoDir};
use crate::internal::{conflict, diff, hypercases, osfs, registry, rootlock, subtree, walk};
use crate::perturbations::{Perturbation, PlannedVariant, emit_variant, trim_newline};
use crate::register::Registrations;
use crate::stages::{
    CorpusPlan, InputState, MorphismKey, MorphismRun, Stoppage, UpdateFate, key, nothing,
    probe_fault, probe_panics,
};
use crate::suite::{RegisteredMorphism, RegisteredType, Test, own_gaps, test_id};
use crate::t::{Cleanup, Goexit, T};
use crate::toolchain::{
    DOWNLOAD, LANG, LATER_UPDATES, MANIFEST, OWN_ROOT, REGISTRATION_SITE, ROOT, ROOT_MODIFIER,
    ROOT_POSSESSIVE, TEST_COMMAND, UPDATE_RUNS,
};
use crate::{Registration, RunResult, records};

/// Runs every input through every test the registration declares, as the
/// test harness of a corpus test target, `harness = false` in its
/// manifest, whose `main` is `hypercase::main(registration)`, with
/// `registration` the function that builds what the package registers.
///
/// It builds the registration first. A refusal, a panic whose text starts
/// `hypercase: `, from the registration or from a declaration's
/// constructor, such as [`UpdateVar::new`](crate::decl::UpdateVar::new),
/// is recorded in the record stream ([`records`](crate::records)), and the
/// process panics with it; no test runs.
///
/// It parses the harness's arguments as Rust's own test harness does
/// ([`libtest_mimic::Arguments`]), plans the whole matrix, and runs one test
/// per hypercase, in order: one per corpus, archive and test, named
/// `<corpus>/<archive>/<test>`, so `recipe/pancakes/scale` is the hypercase of the
/// input recipe/pancakes through the test scale. A variant's hypercases are under
/// `<corpus>/<archive>/variant/<name>/` and
/// `<corpus>/<archive>/perturbation/<name>/<lang>/`, and a corpus check is the
/// test `checks/<name>`. The harness's filter, `--exact` and `--skip` select
/// tests, as Go's `-run` selects subtests. When the registration registers
/// [`root_package`](crate::root_package), the root-package check runs first.
/// The hypercases run on the main thread, unless the registration registers
/// [`concurrent_inputs`](crate::concurrent_inputs): then the archives of each
/// corpus run at once, each on a thread of its own, and the tests report in the
/// order they do without it.
///
/// What concerns no one hypercase, such as an archive's writes in an update,
/// happens in its place among the hypercases: an archive's once its hypercases have
/// run. Its messages print as the run gives them, and its failure fails
/// the run. A failing hypercase's messages are its test's failure, and a
/// skipped hypercase's its test's reason. When the environment variable
/// [`records::ENV`](crate::records::ENV) names a file, the run appends to
/// it a record of each message and each result ([`records`](crate::records)).
///
/// Without the project's update variable, it only reads: each output is
/// compared with its golden, and the package's registry with its own. With
/// it set to 1, it writes them. It exits the process with the harness's
/// status. Go: Test, which runs the hypercases as subtests of a testing.T, of
/// what the package's init functions registered.
///
/// A corpus's inputs are the archives in its directory,
/// `testdata/<corpus>/` under the corpus root: each regular file
/// `<name>.txtar` whose name follows the naming rule. It passes over an
/// entry whose name starts with `.` or `_`, but a temp file a write left,
/// and fails on any other entry before any hypercase runs or anything is
/// written. An update passes over a temp file too, since another package's
/// write may be in flight there.
///
/// The package's registry is at the top of its git repository, the nearest
/// directory, from the package's upward, with a `.git`, at `registry.json`
/// in its harness directory, `testdata/hypercase/rust/<dir>/`, named by the
/// package's path from the top, each `/` written `~`:
/// `testdata/hypercase/rust/_top/registry.json` for a package at the top, and
/// `testdata/hypercase/rust/cmd~sheet/registry.json` for one at
/// `cmd/sheet`. It records the package's corpus root, by its path from
/// the top, and the patterns of the package's test files, so that the
/// report, the view, hypercase strip and the root-package check, in any
/// language, read every registry of the repository from
/// `testdata/hypercase/`, take those that name their corpus root, and tell whether each is stale
/// without knowing Cargo. It refuses, and writes nothing for, a package in
/// no git repository, as a package download is in none, and a package
/// whose corpus root is outside its repository, as in a repository nested
/// in it. It refuses, and writes nothing for, a package in a directory
/// where it registers none: in
/// or below a directory that
/// [`IGNORED_DIRS`](crate::toolchain::IGNORED_DIRS) names, or one whose
/// name starts with one of
/// [`IGNORED_PREFIXES`](crate::toolchain::IGNORED_PREFIXES), or a nested
/// workspace, inside the package's workspace. It reads the patterns from
/// the package's Cargo.toml, line by line: the files of its tests
/// directory, unless their test targets are off, by `autotests = false`, or
/// by a `[[test]]` table in the 2015 edition, and the file of each
/// `[[test]]` table. It refuses a manifest that gives these in a form it
/// doesn't read, as an inline `test = [...]` array, and a test target's
/// file outside the package's directory. And it refuses a package none of
/// whose files the patterns match, as one whose registration runs from a
/// unit test with no tests directory, whose registry every reader would
/// refuse as stale. A crate has one test target that calls `main`, and the
/// registry records that target's name: the run of another target of the
/// crate, an update or a normal run, fails on the registry, and writes
/// nothing. A run finds its corpus root by its directory, and it fails
/// where none is there, saying where it looked.
pub fn main(registration: impl FnOnce() -> Registration) -> ! {
    #[cfg(feature = "testkit")]
    crate::testkit::init();
    let registration = build(registration);
    harness::main(move |run, sel| plan(registration, run, sel))
}

/// Runs as [`main`] does, and logs `then`'s messages about the run once the
/// rest of it has run: what hypercase's self-tests' child does, as Go's
/// TestCorpus logs what ran once hypercase.Test returns.
#[cfg(feature = "testkit")]
pub fn main_then(
    registration: impl FnOnce() -> Registration,
    then: impl FnOnce() -> Vec<String> + 'static,
) -> ! {
    crate::testkit::init();
    let registration = build(registration);
    harness::main(move |run, sel| {
        let mut p = plan(registration, run, sel);
        p.work(move |_, root| {
            for m in then() {
                root.log(format_args!("{m}"));
            }
        });
        p
    })
}

/// Runs as [`main`] does, with `args` in place of the process's arguments,
/// and returns the status [`main`] exits the process with:
/// [`testkit::run`](crate::testkit::run).
#[cfg(feature = "testkit")]
pub(crate) fn run_args(registration: impl FnOnce() -> Registration, args: &[&str]) -> i32 {
    crate::testkit::init();
    let registration = build(registration);
    harness::run(args, move |run, sel| plan(registration, run, sel))
}

/// Builds the registration, recording a refusal, a panic whose text starts
/// `hypercase: `, before the panic goes on. Go's refuse panics in an init
/// function, before any test, and records nothing; here the record stream
/// records it, as the run's only record.
fn build(registration: impl FnOnce() -> Registration) -> Registration {
    match panic::catch_unwind(AssertUnwindSafe(registration)) {
        Ok(r) => r,
        Err(payload) => {
            let text = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied());
            if let Some(text) = text
                && text.starts_with("hypercase: ")
            {
                records::refusal(text);
            }
            panic::resume_unwind(payload)
        }
    }
}

/// The framework's files of a hypercase, under `out/<test>/<lang>/`. Go: errorFile,
/// stdoutFile, stderrFile, outcomeFile, inputsFile and failureFile.
pub(crate) const ERROR_FILE: &str = "error.txt";
pub(crate) const STDOUT_FILE: &str = "stdout.txt";
pub(crate) const STDERR_FILE: &str = "stderr.txt";
pub(crate) const OUTCOME_FILE: &str = crate::archive::OUTCOME_FILE;
pub(crate) const INPUTS_FILE: &str = "inputs";
pub(crate) const FAILURE_FILE: &str = crate::archive::FAILURE_FILE;

/// The names the framework owns directly under a test's directory. Go:
/// frameworkFiles.
const FRAMEWORK_FILES: [&str; 6] = [
    ERROR_FILE,
    STDOUT_FILE,
    STDERR_FILE,
    OUTCOME_FILE,
    INPUTS_FILE,
    FAILURE_FILE,
];

/// The framework's files every hypercase that ran has: those the upgrade adds
/// to a known gap that lacks them, when its committed files match its
/// run. Go: ranFiles.
pub(crate) const RAN_FILES: [&str; 2] = [OUTCOME_FILE, INPUTS_FILE];

/// Whether each input's hypercases run in reverse test-name order. Only
/// hypercase's own tests set it, through [`testkit`](crate::testkit), to
/// show that no hypercase's bytes depend on the hypercases before it. Go:
/// reverseHypercases.
pub(crate) static REVERSE_HYPERCASES: AtomicBool = AtomicBool::new(false);

/// A project's hooks into a hypercase's verdict. Go: the runner's renderError,
/// codes and positions.
#[derive(Clone, Default)]
pub(crate) struct Hooks {
    pub(crate) render_error: Option<RenderErrorFn>,
    pub(crate) codes: Option<CodesFn>,
    pub(crate) positions: Option<PositionsFn>,
}

impl Hooks {
    /// The hooks of a bare Project: one whose RenderError renders every
    /// error as an empty line, which gives no Codes, and whose Positions
    /// finds no range, so none of them fails a hypercase. What keeps an update
    /// from writing a hypercase under the bare Project keeps it from writing the
    /// hypercase, as the same declaration gives it, under any Project. Go:
    /// runner.bare, which copies the runner with these hooks.
    pub(crate) fn bare() -> Hooks {
        Hooks {
            render_error: Some(Arc::new(|_, _| b"\n".to_vec())),
            codes: None,
            positions: Some(Arc::new(|_, _| Vec::<Range>::new())),
        }
    }
}

/// One run of [`main`]: what it found of the registration, and the state
/// its hypercases share. Go: runner.
#[derive(Default)]
pub(crate) struct Runner {
    pub(crate) update: bool,
    pub(crate) update_var: String,
    pub(crate) hooks: Hooks,
    pub(crate) issue_links: Vec<IssueLink>,
    /// The workspace root. Go: moduleRoot.
    pub(crate) workspace_root: String,
    pub(crate) pkg: Pkg,
    /// The package's directory, on disk.
    pub(crate) pkg_dir: String,
    /// The patterns of the package's test files, as its registry records
    /// them, by [`introot::test_files`] of its manifest and the
    /// workspace's. Go: the one pattern, root.TestFiles.
    pub(crate) test_files: Vec<String>,
    pub(crate) root: CorpusRoot,
    /// The corpus root's directory, on disk.
    pub(crate) corpus_root: String,
    /// The top of the package's repository, on disk, where its registry is.
    pub(crate) top: String,
    /// The package's harness directory, a slash path from the top.
    pub(crate) harness: String,
    /// The name of the test target the run is of, by [`target_of`]. Go has
    /// no counterpart: a Go package has one test binary.
    pub(crate) target: String,
    /// The tree at the top, which the run reads harness directories from.
    pub(crate) harness_fs: Option<crate::subtree::HarnessFs>,
    /// The package's directory, from the top of its repository, which names
    /// its registry. Go: pkgAt.
    pub(crate) pkg_at: RepoDir,
    /// The corpus root's directory, from the top of the package's
    /// repository, which its registry records. Go: rootAt.
    pub(crate) root_at: RepoDir,
    /// The directory, from the top of the package's repository, that the
    /// package's registry records its update is run in. Go: updateAt.
    pub(crate) update_at: RepoDir,
    /// The other corpus roots the repository's registries name, on disk,
    /// which the archive walk of the corpus root's testdata/ passes over,
    /// as [`Runner::read_declared`] reads them.
    pub(crate) others: Vec<String>,
    pub(crate) root_package: bool,
    /// The run runs each corpus's archives at once: see
    /// [`concurrent_inputs`](crate::concurrent_inputs).
    pub(crate) concurrent_inputs: bool,
    pub(crate) flaws: Vec<Flaw>,
    pub(crate) properties: Vec<Property>,
    pub(crate) types: Vec<Arc<RegisteredType>>,
    /// The morphisms, owned and used.
    pub(crate) morphisms: Vec<Arc<RegisteredMorphism>>,
    /// The packages that own the file morphisms and the perturbations the
    /// package uses, as the corpus root's registries record them, whose
    /// harness directories a run reads those files from.
    pub(crate) owners: crate::subtree::Owners,
    /// The owned suites and morphisms, sorted by name.
    pub(crate) tests: Vec<Arc<Test>>,
    /// One per corpus type and per suite's Corpus, by directory.
    pub(crate) plans: Vec<Arc<CorpusPlan>>,
    /// Each morphism's and suite's corpus directories, sorted.
    pub(crate) corpora: HashMap<String, Vec<String>>,
    /// Each morphism's and suite's path from each of its corpora, in their
    /// order.
    pub(crate) paths: HashMap<String, Vec<registry::Path>>,
    pub(crate) stats: Mutex<HashMap<String, TestStats>>,
    /// The types' perturbations the package owns.
    pub(crate) owned: Vec<Arc<Perturbation>>,
    /// Each file morphism's product's corpus type.
    pub(crate) products: HashMap<MorphismKey, Arc<RegisteredType>>,
    /// The corpus checks, the hypotheses and the cross-checks, sorted by
    /// name.
    pub(crate) checks: Vec<RegisteredCheck>,
    /// Each hypothesis's predicate's corpus directories, sorted, by the
    /// hypothesis's name.
    pub(crate) predicate_corpora: HashMap<String, Vec<String>>,
    /// Each hypothesis's predicate's path from each of its corpora, in
    /// their order, by the hypothesis's name.
    pub(crate) predicate_paths: HashMap<String, Vec<registry::Path>>,
    /// What each predicate said of each input whose hypercases ran.
    pub(crate) classified: Mutex<Classified>,
    /// The inputs whose nodes ran, by name: the harness's filter and its
    /// `--skip` keep the others from running.
    pub(crate) ran: Mutex<BTreeSet<String>>,
}

/// A suite's hypercases, counted for the check that it applies to some input.
/// Go: testStats.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TestStats {
    /// The hypercases the suite has: its corpora's archives whose hypercases run.
    pub(crate) total: usize,
    /// Those that ran, which the harness's filter can make fewer.
    pub(crate) ran: usize,
    /// Those the suite's probe said were for it.
    pub(crate) applied: usize,
}

/// A message a plan gives the run's root, in its place among the hypercases:
/// planCorpus's, which Go gives as each corpus's archives are read, after
/// the corpora before it have run. It holds the call that gives the
/// message, made where planCorpus makes it, so the message's words are a
/// literal there.
struct RootMsg(Box<dyn FnOnce(&mut NodeRun<'_>)>);

impl RootMsg {
    fn new(give: impl FnOnce(&mut NodeRun<'_>) + 'static) -> RootMsg {
        RootMsg(Box::new(give))
    }

    fn give(self, t: &mut NodeRun<'_>) {
        (self.0)(t)
    }
}

/// Plans the run: Go's Test up to the subtests it runs. It reports on the
/// run's root what it finds before any hypercase runs, newRunner's and the
/// root-package check's findings among them, and returns the plan of the
/// rest, each hypercase, each variant's and each archive's work, and each check
/// in its place, and the work of the root between them: planCorpus's
/// messages, appliesToNoInput and runChecks'. The selection tells which
/// hypercases the harness runs; a hypercase it leaves out runs nothing, so it lowers
/// testStats.ran just as Go's -run does, and appliesToNoInput gives no
/// verdict on a suite whose hypercases it leaves out. Once the archives are
/// read, and before any hypercase runs, it finds the stale files of the
/// package's harness directory, as [`Runner::stale_files`] does, unless the
/// harness only lists its tests.
fn plan(registration: Registration, t: &mut NodeRun<'_>, sel: &Selection) -> Plan<Runner> {
    let Some(mut r) = new_runner(t, registration.into_registrations()) else {
        return Plan::new(Runner::default());
    };
    r.check_descriptions(t);
    r.check_statements(t);
    if r.refuse_target(t) {
        return Plan::new(r);
    }
    if r.update && r.refuse_links(t) {
        return Plan::new(r);
    }
    let Some(listed) = r.list_corpora(t) else {
        return Plan::new(r);
    };
    r.check_registry(t);
    // The corpus root's registries, read once and merged once. Registries
    // that can't be read, or that disagree, fail a normal run. They fail no
    // update, and stop none from writing what its hypercases make, so an update
    // can still write a registry that ends them.
    let declared = r.read_declared();
    if let Err(err) = &declared {
        r.refuse_registries(t, err);
    }
    r.set_owners(declared.as_ref().ok());
    if !r.update
        && let Ok(d) = &declared
    {
        r.require_root_check(t, d);
    }
    if r.root_package {
        if r.update {
            t.log(format_args!(
                "The root-package check for {} runs in normal runs, so it runs after the update: {}",
                r.root_name(),
                TEST_COMMAND.rust
            ));
        } else if let Ok(d) = &declared {
            r.root_check(t, d);
        }
    }
    let (read, corpora) = r.plan_corpora(t, &listed);
    if !sel.listing() {
        r.stale_files(t, &read);
    }
    let concurrent = r.concurrent_inputs;
    let mut plan = Plan::new(r);
    if concurrent {
        plan.concurrent_inputs();
    }
    for (p, msgs, archives) in corpora {
        if !msgs.is_empty() {
            plan.work(move |_, t| {
                for m in msgs {
                    m.give(t);
                }
            });
        }
        plan.corpus(&p.root.dir);
        for pc in &archives {
            emit_archive(&mut plan, &p, pc);
        }
        plan.end();
    }
    plan.work(|r, t| r.applies_to_no_input(t));
    crate::checks::run_checks(&mut plan, declared);
    plan
}

impl Runner {
    /// Refuses to run an update, failing it, when a walk of the corpus
    /// root's testdata/, as the root-package check walks it but into the
    /// directories it passes over too, finds a symbolic link there,
    /// testdata/ itself included, or can't finish, and likewise the
    /// package's harness directory, where the update writes, and each
    /// directory on the way to it from the repository's top. Every write
    /// the update makes would go through such a link, and the check runs in
    /// normal runs alone, so the update walks before it writes anything. A
    /// link made while the update runs is left to the next normal run's
    /// check.
    ///
    /// The check passes over the repository's registries, and leaves another
    /// corpus root to that root's check. The update's walk of testdata/
    /// passes over the repository's testdata/hypercase/ alone, where it
    /// walks only the package's harness directory, so it refuses every link
    /// under this root's testdata/, some that no check reports among them:
    /// one in another corpus root's directory, outside that root's own
    /// testdata/. Go: refuseLinks.
    fn refuse_links(&self, t: &mut NodeRun<'_>) -> bool {
        let td = self.abs(&self.root.testdata());
        // The repository's testdata/hypercase/, by its path under td, where
        // td is the repository's testdata/, which the walk of td passes
        // over.
        let mut registries = String::new();
        if let Ok((_, a)) = osfs::stat_id(&td)
            && let Ok((_, b)) = osfs::stat_id(&jenny::fs::join(&[
                self.top.as_str(),
                &jenny::fs::dir(introot::REGISTRIES),
            ]))
            && osfs::same_file(&a, &b)
        {
            registries = jenny::fs::join(&[td.as_str(), &jenny::fs::base(introot::REGISTRIES)]);
        }
        let refused = |t: &mut NodeRun<'_>, dir: &str, err: &jenny::Error| {
            t.error(format_args!(
                "reading {}: {}, so the update wrote nothing.\nFix what failed, then run {} again.",
                self.rel(dir),
                err,
                self.update_cmd()
            ));
            true
        };
        let mut links = Vec::new();
        match osfs::lstat(&td) {
            Ok(_) => {
                let (found, err) = walk::links_outside(&td, &registries);
                if let Some(err) = err {
                    return refused(t, &td, &err);
                }
                links.extend(found);
            }
            Err(err) if err.is_not_exist() => {}
            Err(err) => return refused(t, &td, &err),
        }
        // The harness directory, and each directory on the way to it, but
        // one the walk of testdata/ found already.
        let mut dir = Some(self.top.clone());
        for name in self.harness.split('/') {
            let d = jenny::fs::join(&[dir.as_deref().expect("a directory on the way"), name]);
            match osfs::lstat(&d) {
                Err(err) if err.is_not_exist() => dir = None,
                Err(err) => return refused(t, &d, &err),
                Ok(fi) if (fi.mode() & FileMode::SYMLINK).0 != 0 => {
                    if !links.contains(&d) {
                        links.push(d);
                    }
                    dir = None;
                }
                Ok(_) => dir = Some(d),
            }
            if dir.is_none() {
                break;
            }
        }
        if let Some(dir) = dir {
            let (found, err) = walk::links(&dir);
            if let Some(err) = err {
                return refused(t, &dir, &err);
            }
            links.extend(found);
        }
        if !links.is_empty() {
            links.sort();
            let (reason, it) = walk::link_reason(&td, &links, &|p| self.rel(p));
            t.error(format_args!(
                "{reason}, so the update wrote nothing.\n{}, then run {} again.",
                walk::LINK_FIX.replacen("%s", it, 1),
                self.update_cmd()
            ));
            return true;
        }
        false
    }
}

/// The name of the test target whose binary is at `exe`: the binary's file
/// name, less the `-` and 16 hex digits after it that Cargo adds to the
/// name of a test target's binary. Cargo names that binary after the
/// target's crate, the target's name with each `-` written `_`, and a
/// binary target's after the target. A running program has no other
/// record of its target. Go has no counterpart: a Go package has one test
/// binary.
fn target_of(exe: &str) -> String {
    let name = jenny::fs::base(exe);
    match name.rsplit_once('-') {
        Some((target, hash))
            if hash.len() == 16
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
        {
            target.to_owned()
        }
        _ => name.to_owned(),
    }
}

/// The runner of a registration, or none, once it has failed the run:
/// Go's newRunner. A runner whose registrations disagree, or whose paths
/// don't plan, is none.
fn new_runner(t: &mut NodeRun<'_>, reg: Registrations) -> Option<Runner> {
    let Registrations {
        project,
        flaws,
        properties,
        types,
        morphisms,
        tests,
        owned_perturbations,
        checks,
        root,
        root_set,
        root_package,
        concurrent_inputs,
        ..
    } = reg;
    let Some(project) = project else {
        t.error(format_args!(
            "the package registered no decl.Project.\nRegister the project, with its UpdateVar, {}.",
            REGISTRATION_SITE.rust
        ));
        return None;
    };
    let mut r = Runner {
        update_var: project.update_var.as_str().to_owned(),
        hooks: Hooks {
            render_error: project.render_error,
            codes: project.codes,
            positions: project.positions,
        },
        issue_links: project.issue_links,
        root,
        root_package,
        concurrent_inputs,
        flaws,
        properties,
        types,
        morphisms,
        tests,
        checks,
        ..Runner::default()
    };
    r.tests.sort_by(|a, b| a.name.cmp(&b.name));
    r.checks
        .sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
    for c in &r.tests {
        r.stats
            .get_mut()
            .expect("the counts")
            .insert(c.name.clone(), TestStats::default());
    }
    match osfs::getenv(&r.update_var).as_str() {
        "" => {}
        "1" => r.update = true,
        v => {
            t.error(format_args!(
                "{} is set to {}.\nSet it to 1 to run an update, or unset it.",
                r.update_var,
                quote(v)
            ));
            return None;
        }
    }
    r.target = match std::env::current_exe() {
        Ok(exe) => target_of(&exe.to_string_lossy()),
        Err(err) => {
            t.error(format_args!("finding the test target's binary: {}", err));
            return None;
        }
    };
    let wd = match osfs::getwd() {
        Ok(wd) => wd,
        Err(err) => {
            t.error(format_args!("finding the package's directory: {}", err));
            return None;
        }
    };
    r.workspace_root = match introot::workspace(&wd) {
        Ok(w) => w,
        Err(err) => {
            t.error(format_args!("finding the {}: {}", ROOT.rust, err));
            return None;
        }
    };
    r.corpus_root = r.abs(r.root.as_str());
    r.pkg = match introot::package_of(&osfs::dir_fs(&r.workspace_root), &r.rel(&wd)) {
        Ok(p) => p,
        Err(err) => {
            t.error(format_args!(
                "{err}. The run writes nothing.\nMove the package to a directory hypercase registers packages in, or make its directory {}.",
                OWN_ROOT.rust
            ));
            return None;
        }
    };
    r.pkg_dir = r.abs(r.pkg.dir());
    // The package's manifest, and the workspace's, whose edition the
    // package may inherit.
    let manifests = [&r.pkg_dir, &r.workspace_root].map(|d| jenny::fs::join(&[d, MANIFEST.rust]));
    let mut data = Vec::new();
    for m in &manifests {
        match osfs::read_file(m) {
            Ok(d) => data.push(d),
            Err(err) if err.is_not_exist() => data.push(Vec::new()),
            Err(err) => {
                t.error(format_args!("reading {}: {}", r.rel(m), err));
                return None;
            }
        }
    }
    let manifest = r.rel(&manifests[0]);
    r.test_files = match introot::test_files(&data[0], &data[1]) {
        Ok(ps) => ps,
        Err(err @ introot::TestFilesError::Outside(_)) => {
            t.error(format_args!(
                "{manifest}: {err}. A harness's test files are inside its directory, where the readers of its registry match its test file patterns, so the run writes nothing.\nMove the test file into the package's directory, and give its path relative to it."
            ));
            return None;
        }
        Err(err @ introot::TestFilesError::Unread(_)) => {
            t.error(format_args!(
                "{manifest}: {err}. hypercase reads a manifest's lines, not its whole TOML, so the run writes nothing, rather than record test file patterns that may not be the package's.\nGive each test target a [[test]] table, with its name and path each a string on a line of its own, and give autotests as true or false, and the edition as a string or edition.workspace = true, in the [package] table. Where that table has a workspace key, give autotests, or the edition as a string."
            ));
            return None;
        }
        Err(err @ introot::TestFilesError::NoTarget) => {
            t.error(format_args!(
                "{manifest}: {err}. The run writes nothing.\nRun hypercase::main from a test target that a [[test]] table of the manifest gives."
            ));
            return None;
        }
        Err(err @ introot::TestFilesError::NoWorkspaceEdition) => {
            t.error(format_args!(
                "{manifest}: {err}. The run writes nothing.\nGive the edition as a string on a line of the [package] table, or of the workspace's [workspace.package] table, in {}.",
                r.rel(&manifests[1])
            ));
            return None;
        }
    };
    if !r.find_repo(t) || !r.find_root(t) {
        return None;
    }
    match registry::package_link(&osfs::dir_fs(&r.top), &r.pkg_at) {
        Err(err) => {
            t.error(format_args!(
                "reading the package's path from the top of its repository: {err}"
            ));
            return None;
        }
        Ok(link) if !link.is_empty() => {
            t.error(format_args!(
                "every reader would refuse the package's registry: {}. The run writes nothing.\nRun the package's tests by its real path.",
                registry::LinkError {
                    package: r.pkg_at.clone(),
                    link
                }
            ));
            return None;
        }
        Ok(_) => {}
    }
    match registry::check_root(&osfs::dir_fs(&r.top), &r.root_at) {
        Err(err) => {
            t.error(format_args!(
                "reading the path of {} from the top of its repository: {err}",
                r.root_name()
            ));
            return None;
        }
        Ok(Some(err)) => {
            t.error(format_args!(
                "every reader would refuse the package's registry: {err}. The run writes nothing.\nPass hypercase.Root the corpus root's real path, a directory of the package's repository."
            ));
            return None;
        }
        Ok(None) => {}
    }
    // A reader matches the patterns against the files of the package's
    // directory, as this does, and not against the file the run starts
    // from. So a run from a file they don't cover, as a unit test in
    // src/lib.rs or an example with test = true, passes here where another
    // file matches them, and the readers accept its registry all the same.
    match registry::package_tested(&osfs::dir_fs(&r.top), &r.pkg_at, &r.test_files) {
        Err(err) => {
            t.error(format_args!("reading the package's test files: {err}"));
            return None;
        }
        Ok(false) => {
            t.error(format_args!(
                "every reader would refuse the package's registry: {}. The run writes nothing.\nRun hypercase::main from a test file those patterns cover.",
                registry::StaleError {
                    patterns: r.test_files.clone()
                }
            ));
            return None;
        }
        Ok(true) => {}
    }
    // A package elsewhere registers the check for the workspace-root corpus
    // where it names that corpus root explicitly, with hypercase::root(".").
    if r.root_package && r.root == CorpusRoot::workspace_root() && !root_set && r.pkg.dir() != "." {
        t.error(format_args!(
            "the package registers the root-package check for the {} corpus, and is not the {} root package, {}.\nRegister hypercase.RootPackage() in the {} root package, or pass this package's corpus root with hypercase.Root.",
            ROOT_MODIFIER.rust, ROOT_POSSESSIVE.rust, r.workspace_root, ROOT_POSSESSIVE.rust
        ));
        return None;
    }
    let mut related = r.check_relations(t, &owned_perturbations);
    related = r.check_hypothesis_relations(t) && related;
    let planned = r.plan_paths(t);
    (planned && related).then_some(r)
}

impl Runner {
    /// Checks what relates two registrations, once the registration is
    /// complete: each flaw a perturbation gives or keeps is registered,
    /// each perturbation the package owns is one a corpus type it registers
    /// lists, and each file morphism's product is a corpus type it
    /// registers. Go: checkRelations.
    fn check_relations(
        &mut self,
        t: &mut NodeRun<'_>,
        owned_perturbations: &[Arc<Perturbation>],
    ) -> bool {
        let mut ok = self.check_perturbation_relations(t, owned_perturbations);
        self.products.clear();
        for l in &self.morphisms {
            if !l.file {
                continue;
            }
            match self.types.iter().find(|ct| ct.go_type == l.output) {
                None => {
                    t.error(format_args!(
                        "the file morphism {}'s product, {}, is a corpus type the package doesn't register.\nRegister the corpus type, whose input view the morphism's product is.",
                        l.name, l.output
                    ));
                    ok = false;
                }
                Some(ct) => {
                    self.products.insert(key(l), ct.clone());
                }
            }
        }
        if !ok {
            t.log(format_args!("No test runs until the registrations agree."));
        }
        ok
    }
}

/// Checks that each flaw of one of a registration's lists is one the
/// package registers, as it registers it: `what` names the registration,
/// as "the perturbation circle", `verb` says what it does with the list's
/// flaws, as "gives", and `list` names the list, as "circle's
/// Gives". Go: checkRegistered, which looks the flaw up in the
/// package's registrations, as `registered` holds them.
pub(crate) fn check_registered(
    registered: &[Flaw],
    t: &mut NodeRun<'_>,
    what: &str,
    verb: &str,
    list: &str,
    ps: &[Flaw],
) -> bool {
    let mut ok = true;
    for p in ps {
        match registered.iter().find(|q| q.name == p.name) {
            None => {
                t.error(format_args!(
                    "{what} {verb} {}, and the package registers no flaw of that name.\nRegister the flaw, or remove it from {list}.",
                    p.name
                ));
                ok = false;
            }
            Some(q) if q != p => {
                t.error(format_args!(
                    "{what} {verb} a flaw named {}, which the package registers with another description.\nKeep one declaration of {}, with one description: register it, and list it in {list}.",
                    p.name, p.name
                ));
                ok = false;
            }
            Some(_) => {}
        }
    }
    ok
}

impl Runner {
    /// The command that runs an update. Go: updateCmd.
    pub(crate) fn update_cmd(&self) -> String {
        format!("{}=1 {}", self.update_var, TEST_COMMAND.rust)
    }

    /// The update the package's registry records: [`Runner::update_cmd`],
    /// run in `update_at`. Go: ownUpdate.
    pub(crate) fn own_update(&self) -> registry::Update {
        registry::Update {
            dir: self.update_at.clone(),
            command: self.update_cmd(),
        }
    }

    /// A path relative to the workspace root, with slashes, so a message
    /// reads the same wherever the tests ran. Go: rel.
    pub(crate) fn rel(&self, p: &str) -> String {
        introot::rel(&self.workspace_root, p)
    }

    /// `rel`, a slash path from the workspace root, on disk. Go: abs.
    pub(crate) fn abs(&self, rel: &str) -> String {
        // Go's filepath.FromSlash, the identity on Unix.
        jenny::fs::join(&[self.workspace_root.as_str(), rel])
    }

    /// The path of the corpus root's lock, on disk, which the run takes
    /// around the writes and reads of harness directories, as
    /// [`rootlock`] says. Go: lockPath.
    pub(crate) fn lock_path(&self) -> String {
        introot::lock_in(&self.corpus_root)
    }

    /// `rel`, a slash path from the corpus root, on disk. Go: underRoot.
    pub(crate) fn under_root(&self, rel: &str) -> String {
        // Go's filepath.FromSlash, the identity on Unix.
        jenny::fs::join(&[self.corpus_root.as_str(), rel])
    }

    /// `rel`, a slash path from the corpus root, relative to the workspace
    /// root, as [`Runner::rel`] gives it. Go: inRoot.
    pub(crate) fn in_root(&self, rel: &str) -> String {
        self.rel(&self.under_root(rel))
    }

    /// The corpus root's directory as a file system, whose paths are slash
    /// paths from the corpus root. Go: rootFS.
    pub(crate) fn root_fs(&self) -> walk::OsDir<'_> {
        walk::OsDir(&self.corpus_root)
    }

    /// Whether the run finds the package's repository, where the package's
    /// registry is, at its top, the nearest directory with a `.git` from
    /// the package's directory upward, and the corpus root in it, failing
    /// it where it doesn't: where the package is in no git repository, as a
    /// package download is in none; where the package's path from the top
    /// can't name a registry's file; and where the corpus root's
    /// repository, the nearest with a `.git` from the corpus root upward,
    /// isn't the package's, as where either is in a repository nested in
    /// the other's, so that no reader of the corpus root reads the
    /// package's registry. So no directory of the package's path from the
    /// top is the top of another repository, as every reader requires. It
    /// sets `top`, `pkg_at` and `root_at`, and `update_at`: the workspace
    /// root, where the workspace root is in the package's repository, and
    /// else, where the workspace root is above the top, the top, where the
    /// tests of the workspace's packages in the repository run. Go:
    /// findRepo.
    fn find_repo(&mut self, t: &mut NodeRun<'_>) -> bool {
        let (top, rel) = match introot::repo_on_disk(&self.pkg_dir) {
            Ok(found) => found,
            Err(err) if err.find::<introot::NoRepoError>().is_some() => {
                t.error(format_args!(
                    "the run finds no repository of the package: {err}. A repository's registries are at its top, the nearest directory with a .git, so the run writes nothing. {}\nRun the package's tests in a git checkout of its repository.",
                    DOWNLOAD.rust
                ));
                return false;
            }
            Err(err) => {
                t.error(format_args!("finding the package's repository: {err}"));
                return false;
            }
        };
        self.pkg_at = match introot::parse_package(&rel) {
            Ok(pkg) => pkg,
            Err(err) => {
                t.error(format_args!(
                    "the package's path from the top of its repository is {err}, so no registry is named for it. The run writes nothing.\nRename the package's directory."
                ));
                return false;
            }
        };
        self.top = top;
        self.harness = registry::dir_of(LANG.rust, &self.pkg_at);
        self.harness_fs = Some(crate::subtree::HarnessFs::new(
            Box::new(osfs::dir_fs(&self.top)),
            &self.harness,
        ));
        let (ctop, crel) = match introot::repo_on_disk(&self.corpus_root) {
            Ok(found) => (Some(found.0), found.1),
            Err(err) if err.find::<introot::NoRepoError>().is_some() => (None, String::new()),
            Err(err) => {
                t.error(format_args!(
                    "finding the repository of {}: {err}",
                    self.root_name()
                ));
                return false;
            }
        };
        if ctop.as_ref() != Some(&self.top) {
            t.error(format_args!(
                "{} is outside the package's repository, whose top is {}, from the {}, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing.\nPass hypercase.Root a corpus root in the package's repository.",
                self.root_name(),
                self.rel(&self.top),
                ROOT.rust
            ));
            return false;
        }
        self.root_at = match introot::parse_repo_dir(&crel) {
            Ok(c) => c,
            Err(err) => {
                t.error(format_args!(
                    "finding {} in the package's repository: {err}",
                    self.root_name()
                ));
                return false;
            }
        };
        self.update_at = match introot::repo_on_disk(&self.workspace_root) {
            Ok((wtop, wrel)) if wtop == self.top => match introot::parse_repo_dir(&wrel) {
                Ok(w) => w,
                Err(err) => {
                    t.error(format_args!(
                        "finding the {} in the package's repository: {err}",
                        ROOT.rust
                    ));
                    return false;
                }
            },
            Ok(_) => introot::top_dir(),
            Err(err) if err.find::<introot::NoRepoError>().is_some() => introot::top_dir(),
            Err(err) => {
                t.error(format_args!(
                    "finding the repository of the {}: {err}",
                    ROOT.rust
                ));
                return false;
            }
        };
        true
    }

    /// Whether the run finds its corpus root, failing it, saying where it
    /// looked, where it doesn't: it finds the corpus root by its directory.
    /// An update writes the package's registry, which names the corpus root,
    /// and a normal run compares the package's registry with what the
    /// package registers, so where no registry names the corpus root yet,
    /// the normal run fails on the package's registry, and says to run the
    /// update. Go: findRoot.
    fn find_root(&self, t: &mut NodeRun<'_>) -> bool {
        if !osfs::stat(&self.corpus_root).is_ok_and(|fi| fi.is_dir()) {
            t.error(format_args!(
                "the run can't find {}, which the package passes to hypercase.Root: it looked for the directory {}, from the {}, and none is there, so it writes nothing.\nMake the directory, or pass hypercase.Root the corpus root's path from the {}.",
                self.root_name(),
                self.rel(&self.corpus_root),
                ROOT.rust,
                ROOT.rust
            ));
            return false;
        }
        true
    }

    /// Reads the corpus root's registries, as [`registry::read_declared`]
    /// does, from the top of the package's repository, as a reader of the
    /// repository's tree reads them, and sets `others`. In an update, other
    /// packages' writes may be in flight there. Go: readDeclared.
    pub(crate) fn read_declared(
        &mut self,
    ) -> Result<registry::Declared, registry::DeclaredFailure> {
        let d = registry::read_declared(&osfs::dir_fs(&self.top), &self.root_at, self.update)?;
        self.others = walk::others(&self.top, &self.root_at, &d.roots);
        Ok(d)
    }

    /// `rel`, a slash path from the top of the package's repository,
    /// relative to the workspace root, as [`Runner::rel`] gives it. Go:
    /// inTop.
    pub(crate) fn in_top(&self, rel: &str) -> String {
        self.rel(&jenny::fs::join(&[self.top.as_str(), rel]))
    }

    /// The corpus root, in a message. Go: rootName.
    pub(crate) fn root_name(&self) -> String {
        self.root.named()
    }

    fn check_descriptions(&self, t: &mut NodeRun<'_>) {
        for p in &self.flaws {
            if p.description.trim().is_empty() {
                t.error(format_args!(
                    "the flaw {} has no description.\nAdd one: it says what the fact about an input is, in prose.",
                    p.name
                ));
            }
        }
        for ct in &self.types {
            if ct.description.trim().is_empty() {
                t.error(format_args!(
                    "the corpus type {}, of testdata/{}/, has no description.\nAdd one: it says what the type's inputs are, in prose.",
                    ct.go_type, ct.dir
                ));
            }
            for tr in &ct.perturbations {
                if tr.description.trim().is_empty() {
                    t.error(format_args!(
                        "the perturbation {}, of the corpus type {}, has no description.\nAdd one: it says what the perturbation changes, in prose, and it describes each variant the perturbation makes.",
                        tr.name, ct.go_type
                    ));
                }
            }
        }
        for l in &self.morphisms {
            if !l.owned {
                check_test_descriptions(t, "morphism", &l.name, &l.description, &l.outputs);
            }
            for o in &l.product {
                if o.description.trim().is_empty() {
                    t.error(format_args!(
                        "the morphism {} declares the product file {} with no description.\nAdd one: it says what the files hold, in prose.",
                        l.name, o.pattern
                    ));
                }
            }
        }
        for c in &self.tests {
            check_test_descriptions(t, c.kind(), &c.name, &c.description, &c.outputs);
            if let Some(cl) = &c.classifier
                && cl.description.trim().is_empty()
            {
                t.error(format_args!(
                    "the suite {}'s classifier {} has no description.\nAdd one: it says what the classifier's details mean, in prose.",
                    c.name, cl.name
                ));
            }
        }
        for p in &self.properties {
            if p.description.trim().is_empty() {
                t.error(format_args!(
                    "the property {} has no description.\nAdd one: it says what the fact about an input is, in prose.",
                    p.name
                ));
            }
        }
        for c in &self.checks {
            if c.description.trim().is_empty() {
                match c.of {
                    CheckOf::Hypothesis(_) => t.error(format_args!(
                        "the hypothesis {} has no description.\nAdd one: it says what the hypothesis claims, in prose.",
                        c.name
                    )),
                    CheckOf::CrossCheck(_) => t.error(format_args!(
                        "the cross-check {} has no description.\nAdd one: it says what the cross-check's tests have in common, in prose.",
                        c.name
                    )),
                    CheckOf::Corpus(_) => t.error(format_args!(
                        "the corpus check {} has no description.\nAdd one: it says what the check asserts, in prose.",
                        c.name
                    )),
                }
            }
            if let Some(p) = c.hypothesis().and_then(|h| h.predicate.as_ref())
                && p.description.trim().is_empty()
            {
                t.error(format_args!(
                    "the hypothesis {}'s predicate has no description.\nAdd one: it says how the predicate classifies an input, in prose.",
                    c.name
                ));
            }
        }
    }
}

fn check_test_descriptions(
    t: &mut NodeRun<'_>,
    kind: &str,
    name: &str,
    description: &str,
    outputs: &[crate::decl::Output],
) {
    if description.trim().is_empty() {
        t.error(format_args!(
            "the {kind} {name} has no description.\nAdd one: it says what the {kind} does, in prose."
        ));
    }
    for o in outputs {
        if o.description.trim().is_empty() {
            t.error(format_args!(
                "the {kind} {name} declares the output {} with no description.\nAdd one: it says what the files hold, in prose.",
                o.pattern
            ));
        }
    }
}

impl Runner {
    /// Reports `err`, why [`registry::read_declared`] refused the corpus
    /// root's registries: the registries a [`registry::Set`] can't take,
    /// or the disagreements of those it takes. A normal run fails, for each
    /// registry the set can't take, with what the registry is and how to
    /// end it, and for each disagreement, with what it is and how to end it.
    /// An update fails on none, as it fails on no hypothesis another
    /// package's update may yet settle: the workspace's update runs packages
    /// one after another, and a later package's update may yet write some of
    /// the registries. It logs each, and the normal run after it fails on
    /// each still there. An error that is neither fails either run. Go:
    /// refuseRegistries.
    fn refuse_registries(&self, t: &mut NodeRun<'_>, err: &registry::DeclaredFailure) {
        let errs = match err {
            registry::DeclaredFailure::Disagree(ds) if self.update => {
                let whys: Vec<String> =
                    ds.0.iter()
                        .map(|d| format!("  {}", d.fact.replace('\n', "\n  ")))
                        .collect();
                t.log(format_args!(
                    "The update fails on none of the disagreements of the registries of {}:\n{}\nThe {} update {}, and {} may yet write some of the registries. The normal run after it fails on each disagreement still there, and says how to end it: {}",
                    self.root_name(),
                    whys.join("\n"),
                    ROOT_POSSESSIVE.rust,
                    UPDATE_RUNS.rust,
                    LATER_UPDATES.rust,
                    TEST_COMMAND.rust
                ));
                return;
            }
            registry::DeclaredFailure::Disagree(ds) => {
                for d in &ds.0 {
                    t.error(format_args!(
                        "the registries of {} disagree: {}\n{}",
                        self.root_name(),
                        d.fact,
                        d.fix
                    ));
                }
                return;
            }
            registry::DeclaredFailure::Set(registry::SetFailure::Reading(err)) => {
                t.error(format_args!(
                    "reading the registries of {}: {}",
                    self.root_name(),
                    err
                ));
                return;
            }
            registry::DeclaredFailure::Set(registry::SetFailure::Refused(errs)) => errs,
        };
        if self.update {
            let whys: Vec<String> = errs
                .iter()
                .map(|e| match e.why.conflict() {
                    Some(ce) => format!(
                        "  {}",
                        conflict::Error {
                            path: self.in_top(&e.path),
                            offset: ce.offset
                        }
                    ),
                    None => format!("  {}: {}", self.in_top(&e.path), e.why),
                })
                .collect();
            t.log(format_args!(
                "The update fails on none of the registries the run refuses:\n{}\nThe {} update {}, and {} may yet write some of them. The normal run after it fails on each still refused, and says how to end it: {}",
                whys.join("\n"),
                ROOT_POSSESSIVE.rust,
                UPDATE_RUNS.rust,
                LATER_UPDATES.rust,
                TEST_COMMAND.rust
            ));
            return;
        }
        for e in errs {
            let reg = self.in_top(&e.path);
            // dir is the harness directory of a refused registry, whose
            // other files go with it.
            let dir = format!("{}/", self.in_top(&jenny::fs::dir(&e.path)));
            if let Some(ce) = e.why.conflict() {
                t.error(format_args!(
                    "{reg} has git's conflict markers at byte {}. {}",
                    ce.offset,
                    conflict::PROCEDURE
                ));
                continue;
            }
            match &e.why {
                registry::Refusal::Stale(_) => t.error(format_args!(
                    "{reg} is a registry, and {}.\nDelete its harness directory, {dir}, or restore its package's tests.",
                    e.why
                )),
                registry::Refusal::Unowned(err) if err.find::<registry::TempError>().is_some() => {
                    t.error(format_args!(
                        "{reg} is a temp file left by a write that was cut short.\nDelete it."
                    ))
                }
                registry::Refusal::Unowned(err) if err.find::<registry::LinkError>().is_some() => {
                    t.error(format_args!(
                        "{reg} is a registry, and {err}.\nDelete its harness directory, {dir}, and run its package's tests by the package's real path."
                    ))
                }
                registry::Refusal::Unowned(err)
                    if err.find::<registry::OutsideError>().is_some() =>
                {
                    t.error(format_args!(
                        "{reg} is a registry, and {err}.\nDelete its harness directory, {dir}, and pass hypercase.Root, in its package, a corpus root in the package's repository."
                    ))
                }
                registry::Refusal::Unowned(err) if err.find::<registry::RootError>().is_some() => {
                    t.error(format_args!(
                        "{reg} is a registry, and {err}.\nDelete its harness directory, {dir}, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository."
                    ))
                }
                registry::Refusal::Unowned(err)
                    if err.find::<registry::NoRegistryError>().is_some()
                        && e.path == self.harness =>
                {
                    // The package's own registry is missing, which
                    // Runner::check_registry reports, with the update that
                    // writes it.
                }
                registry::Refusal::Unowned(err)
                    if err.find::<registry::NoRegistryError>().is_some() =>
                {
                    t.error(format_args!(
                        "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its {REGISTRY_FILE}."
                    ))
                }
                registry::Refusal::Unowned(err) if jenny::fs::base(&e.path) == REGISTRY_FILE => {
                    t.error(format_args!(
                        "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete its harness directory, {dir}."
                    ))
                }
                registry::Refusal::Unowned(err) => t.error(format_args!(
                    "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete it."
                )),
                registry::Refusal::Parse(err)
                    if e.lang == LANG.rust && e.package == self.pkg_at =>
                {
                    t.error(format_args!(
                        "{reg} can't be read: {err}.\nRun {} to write it.",
                        self.update_cmd()
                    ))
                }
                registry::Refusal::Parse(err) => t.error(format_args!(
                    "{reg} can't be read: {err}.\nRun the update of the {} package in {} to write it.",
                    e.lang,
                    self.in_top(e.package.dir())
                )),
            }
        }
    }

    /// Fails for each language of the corpus root's registries, merged as
    /// `d`, none of whose registries records the root-package check, as
    /// [`registry::Declared::unchecked`] finds them: nothing else reports
    /// what no test of that language owns, and a corpus root has a root
    /// package in each language whose tests run over it, so that each
    /// language's runs check it as a whole. A run of any language fails for
    /// each, as the report, the view, `hypercase strip` and
    /// `snapshot::create` refuse the registries. Updates write registries,
    /// so only a normal run checks. Go: requireRootCheck.
    fn require_root_check(&self, t: &mut NodeRun<'_>, d: &registry::Declared) {
        for e in d.unchecked() {
            t.error(format_args!("for {}, {e}.\n{}", self.root_name(), e.fix()));
        }
    }
}

/// An archive whose hypercases run, with its variants. Go: plannedArchive.
pub(crate) struct PlannedArchive {
    /// The archive's name.
    pub(crate) name: String,
    /// Its corpus's directory.
    pub(crate) corpus: String,
    pub(crate) path: String,
    pub(crate) data: Vec<u8>,
    /// The archive merged with the files of the package's harness
    /// directory, and of those of the packages that own the file morphisms
    /// and perturbations it uses, as [`Runner::read_input`] merges them.
    pub(crate) a: Arc<CheckedArchive>,
    /// The files of the package's own harness directory, by their members'
    /// names, as the update found them before it wrote.
    pub(crate) own: BTreeMap<String, Vec<u8>>,
    /// Read once, for the base's hypercases and the variants'.
    pub(crate) base: Base,
    pub(crate) variants: Vec<PlannedVariant>,
}

impl PlannedArchive {
    /// The count of the archive's inputs whose hypercases run: its base, and
    /// each variant a perturbation doesn't decline or fail on.
    fn inputs(&self) -> usize {
        1 + self.variants.iter().filter(|v| v.runs()).count()
    }
}

/// A corpus as the plan runs it: its plan, the messages its archives'
/// planning gives the run's root, and its archives whose hypercases run.
type PlannedCorpus = (Arc<CorpusPlan>, Vec<RootMsg>, Vec<Arc<PlannedArchive>>);

/// An archive [`Runner::list_corpora`] listed, as [`Runner::read_archives`]
/// read it: `a`, with `form_ok` saying whether its check passed, or none
/// where it couldn't be read. Go: readArchive.
pub(crate) struct ReadArchive {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) data: Vec<u8>,
    pub(crate) a: Option<Archive>,
    pub(crate) form_ok: bool,
}

/// The archives of each corpus the package reads, as
/// [`Runner::read_archives`] read them, by the corpus's directory.
pub(crate) type ReadCorpora = BTreeMap<String, Vec<ReadArchive>>;

impl Runner {
    /// Whether the package reads the plan's corpus: whether its tests run
    /// over the corpus type, or its hypotheses' predicates classify its
    /// inputs, or it owns one of the type's perturbations. Go: reads.
    fn reads(&self, p: &CorpusPlan) -> bool {
        !p.tests.is_empty()
            || !p.predicates.is_empty()
            || p.root.perturbations.iter().any(|tr| self.owns(tr))
    }

    /// Lists the inputs of each corpus the package reads, with
    /// [`walk::inputs`], before any hypercase runs or anything is written, and
    /// gives them by the corpus's directory, or `None` once it has failed
    /// the run on the first entry of a corpus's directory that is no input.
    /// An update passes over a temp file a write leaves, since another
    /// package's write may be in flight there; a normal run fails on it.
    /// First, it fails the run on a symbolic link in place of testdata/ or
    /// of a corpus's directory, or anywhere in one, which a run would read
    /// through, in the words the root-package check, `hypercase strip` and
    /// an update give it. Go: listCorpora, which records each corpus's
    /// inputs on its plan.
    fn list_corpora(&self, t: &mut NodeRun<'_>) -> Option<BTreeMap<String, Vec<walk::Input>>> {
        let read: Vec<&Arc<CorpusPlan>> = self.plans.iter().filter(|p| self.reads(p)).collect();
        let mut listed = BTreeMap::new();
        if read.is_empty() {
            return Some(listed);
        }
        let td = self.abs(&self.root.testdata());
        let mut links: Vec<String> = Vec::new();
        if osfs::lstat(&td).is_ok_and(|fi| (fi.mode() & FileMode::SYMLINK).0 != 0) {
            links.push(td.clone());
        }
        for p in &read {
            if links.first() == Some(&td) {
                break;
            }
            let dir = self.abs(&self.root.corpus(&p.root.dir));
            if osfs::lstat(&dir).is_err_and(|err| err.is_not_exist()) {
                continue;
            }
            let (found, err) = walk::links(&dir);
            if let Some(err) = err {
                t.error(format_args!("reading {}: {}", self.rel(&dir), err));
                return None;
            }
            links.extend(found);
        }
        if !links.is_empty() {
            let (reason, it) = walk::link_reason(&td, &links, &|p| self.rel(p));
            t.error(format_args!(
                "{reason}.\n{}.",
                walk::LINK_FIX.replacen("%s", it, 1)
            ));
            return None;
        }
        let fsys = self.root_fs();
        for p in &read {
            let dir = introot::corpus(&p.root.dir);
            match walk::inputs(&fsys, &dir, self.update) {
                Ok(inputs) => {
                    listed.insert(p.root.dir.clone(), inputs);
                }
                Err(err) => {
                    match err.find::<walk::EntryError>() {
                        Some(e) if e.reason.is_empty() => t.error(format_args!(
                            "{} is a temp file left by a write that was cut short.\n{}.",
                            self.in_root(&e.path),
                            e.fix
                        )),
                        Some(e) => t.error(format_args!(
                            "{} is no archive a run reads: {}.\n{}.",
                            self.in_root(&e.path),
                            e.reason,
                            e.fix
                        )),
                        None => t.error(format_args!("reading {}: {err}", self.in_root(&dir))),
                    }
                    return None;
                }
            }
        }
        Some(listed)
    }

    /// Plans the hypercases of each corpus the package reads, over the inputs
    /// `listed` gives by the corpus's directory, as
    /// [`Runner::list_corpora`] lists them. It reads every archive first,
    /// as the run is planned, and makes each perturbation's variants, so
    /// the count of each suite's hypercases doesn't depend on the harness's
    /// filter. It returns the archives read too, by the corpus's directory.
    /// Go: the part of runCorpora before its subtests.
    fn plan_corpora(
        &self,
        t: &mut NodeRun<'_>,
        listed: &BTreeMap<String, Vec<walk::Input>>,
    ) -> (ReadCorpora, Vec<PlannedCorpus>) {
        let mut read = ReadCorpora::new();
        for p in &self.plans {
            if self.reads(p) {
                read.insert(
                    p.root.dir.clone(),
                    self.read_archives(t, &listed[&p.root.dir]),
                );
            }
        }
        let mut out = Vec::new();
        for p in &self.plans {
            if !self.reads(p) {
                continue;
            }
            let mut msgs = Vec::new();
            let archives = self.plan_corpus(&mut msgs, p, &read[&p.root.dir]);
            for test in &p.tests {
                if test.morphism.is_none() {
                    for pc in &archives {
                        self.stat(&test.name, |st| st.total += pc.inputs());
                    }
                }
            }
            out.push((
                p.clone(),
                msgs,
                archives.into_iter().map(Arc::new).collect(),
            ));
        }
        (read, out)
    }

    /// Reads the archives [`Runner::list_corpora`] listed in a corpus,
    /// `inputs`. One that can't be read fails the run. Go: readArchives.
    fn read_archives(&self, t: &mut NodeRun<'_>, inputs: &[walk::Input]) -> Vec<ReadArchive> {
        let mut read = Vec::new();
        for input in inputs {
            let path = self.under_root(&input.path);
            let mut ra = ReadArchive {
                name: input.name.clone(),
                path: path.clone(),
                data: Vec::new(),
                a: None,
                form_ok: false,
            };
            match osfs::read_file(&path) {
                Ok(data) => {
                    let a = archive::parse(&data);
                    ra.form_ok = a.check().is_ok();
                    ra.data = data;
                    ra.a = Some(a);
                }
                Err(err) => t.error(format_args!("reading {}: {}", self.rel(&path), err)),
            }
            read.push(ra);
        }
        read
    }

    /// Plans the archives of a corpus [`Runner::read_archives`] read, each
    /// merged with the files of the harness directories the package reads,
    /// as [`Runner::read_input`] merges them. One with problems of form is
    /// left out, with a line in the log: the root-package check reports it.
    /// Go: planCorpus, whose messages go to the run's root as it plans.
    fn plan_corpus(
        &self,
        msgs: &mut Vec<RootMsg>,
        p: &CorpusPlan,
        read: &[ReadArchive],
    ) -> Vec<PlannedArchive> {
        let mut archives = Vec::new();
        for ra in read {
            let Some(a) = &ra.a else {
                continue;
            };
            if !ra.form_ok {
                let rel = self.rel(&ra.path);
                msgs.push(RootMsg::new(move |t| {
                    t.log(format_args!(
                        "{} has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them.",
                        rel
                    ))
                }));
                continue;
            }
            let (merged, own) = match self.read_input(p, &ra.name, a, ra.form_ok) {
                Ok(found) => found,
                Err(err) => {
                    let (rel, err) = (self.rel(&ra.path), err.to_string());
                    msgs.push(RootMsg::new(move |t| {
                        t.error(format_args!("reading the files of {}: {}", rel, err))
                    }));
                    continue;
                }
            };
            // The archive's check passed, and each file merged is a member
            // a harness directory's layout has a place for, whose path a
            // checkout can keep, as subtree::read reads none other, of a
            // test, file morphism or perturbation the archive's sections
            // don't name,
            // and of no hand-written variant the archive doesn't list, with
            // a declined file's reason UTF-8, so the merge has no problem of
            // form either. Go reads the merge unchecked.
            let a = merged
                .check_with_written()
                .expect("an archive whose check passed, merged with harness directories");
            let base = a.archive().base();
            let variants = self.plan_variants(p, &a, &base);
            archives.push(PlannedArchive {
                name: ra.name.clone(),
                corpus: p.root.dir.clone(),
                path: ra.path.clone(),
                data: ra.data.clone(),
                a: Arc::new(a),
                own,
                base,
                variants,
            });
        }
        archives
    }

    /// Changes a test's counts of hypercases.
    fn stat(&self, test: &str, f: impl FnOnce(&mut TestStats)) {
        f(self
            .stats
            .lock()
            .expect("the counts")
            .get_mut(test)
            .expect("a test's counts"));
    }
}

/// One input: an archive's base, or one of its variants. Go: anInput.
pub(crate) struct AnInput {
    /// `<corpus>/<archive>`, then `/variant/<name>` or
    /// `/perturbation/<name>/<lang>` for a variant.
    pub(crate) name: String,
    /// The archive's name.
    pub(crate) archive: String,
    /// The archive's file.
    pub(crate) path: String,
    pub(crate) id: InputId,
    /// The input's description.
    pub(crate) about: Vec<u8>,
    /// The section that holds the input's gaps.
    pub(crate) gaps_at: String,
    pub(crate) a: Arc<CheckedArchive>,
    pub(crate) flaws: Vec<String>,
    /// The lines that mark the input's hypercases.
    pub(crate) gaps: Vec<Gap>,
    /// For a hand-written variant, the base's `variant/*` lines, by test,
    /// and the base, whose failures they match. Go: shared and base.
    pub(crate) shared: BTreeMap<String, Gap>,
    pub(crate) base: Option<Rc<AnInput>>,
    /// What this run learned of the input's hypercases that the base's
    /// `variant/*` lines turn on.
    pub(crate) seen: RefCell<HypercasesSeen>,
    /// What the input's hypercases read, once the input has its view.
    pub(crate) state: RefCell<Option<Rc<InputState>>>,
    /// The perturbation whose variant the input is, if any.
    pub(crate) tr: Option<Arc<Perturbation>>,
    /// The cleanups the morphisms' runs on the input registered, with each
    /// morphism's T, in the order the morphisms ran, which run when the
    /// input's run ends. Go: the cleanups of the input's Go test, which a
    /// morphism's T registers its own with.
    pub(crate) morphism_cleanups: RefCell<Vec<(Rc<T>, Vec<Cleanup>)>>,
}

/// An input of an archive, with no view yet. Go: runner.newInput.
pub(crate) fn new_input(
    p: &CorpusPlan,
    pc: &PlannedArchive,
    id: InputId,
    about: Vec<u8>,
    gaps_at: &str,
    flaws: Vec<String>,
    gaps: Vec<Gap>,
) -> AnInput {
    AnInput {
        name: HypercaseId::new(&p.root.dir, &pc.name, &id, &TestId::ZERO).to_string(),
        archive: pc.name.clone(),
        path: pc.path.clone(),
        id,
        about,
        gaps_at: gaps_at.to_owned(),
        a: pc.a.clone(),
        flaws,
        gaps,
        shared: BTreeMap::new(),
        base: None,
        seen: RefCell::new(HypercasesSeen::default()),
        state: RefCell::new(None),
        tr: None,
        morphism_cleanups: RefCell::new(Vec::new()),
    }
}

/// What a run learned of an input's hypercases, by test: the tests whose
/// hypercase it judged, those whose test ran, those whose run says its
/// input can't be judged, the failure of each whose test failed, those
/// whose test panicked, those a `variant/*` line of the base's marked, and
/// those it would have marked but that the hypercase's test panicked in
/// this run. Go: anInput's judged, ran, faulted, failures, panics, byShared
/// and byPanic.
#[derive(Default)]
pub(crate) struct HypercasesSeen {
    judged: BTreeSet<String>,
    ran: BTreeSet<String>,
    faulted: BTreeSet<String>,
    failures: BTreeMap<String, Vec<u8>>,
    panics: BTreeSet<String>,
    by_shared: BTreeSet<String>,
    by_panic: BTreeSet<String>,
}

/// Puts `test` in `set` where `is` is true, and takes it out otherwise.
/// Go: assigning a map[string]bool's entry.
fn put(set: &mut BTreeSet<String>, test: &str, is: bool) {
    if is {
        set.insert(test.to_owned());
    } else {
        set.remove(test);
    }
}

impl AnInput {
    /// What to fix for the inputs to change: the input, or, for a
    /// perturbation's variant, which an update rewrites, the jenny that makes
    /// it.
    pub(crate) fn inputs_at(&self) -> String {
        if let Some(tr) = &self.tr {
            return format!("{}'s jenny, which makes the variant", tr.name);
        }
        "the input".to_owned()
    }

    /// The T of a test's run on the input: a suite's, or a morphism's.
    /// `own` says whether the package owns the test, whose Has it then
    /// checks against the flaws the package registers. Go: inputState.newT,
    /// whose testing.TB has no counterpart.
    pub(crate) fn new_t(&self, r: &Runner, test: &str, is_morphism: bool, own: bool) -> T {
        T::new(
            &self.archive,
            test,
            is_morphism,
            self.flaws.clone(),
            own.then(|| r.flaws.clone()),
        )
    }

    /// Takes the cleanups a morphism's run registered with its T, to run
    /// when the input's run ends.
    pub(crate) fn add_morphism_cleanups(&self, t: &Rc<T>) {
        let fs = t.take_cleanups();
        if !fs.is_empty() {
            self.morphism_cleanups.borrow_mut().push((t.clone(), fs));
        }
    }

    /// Runs the cleanups the morphisms' runs on the input registered, last
    /// registered first, as the input's run ends: a base input's after its
    /// archive's variants and, in an update, the archive's writes. They
    /// come after the morphisms' verdicts, so a call of T's that writes
    /// panics. A panic in one fails `t`, the input's node, which reports
    /// it, and the rest run. Go: the input's Go test's cleanups, each of
    /// which T.Cleanup wraps in a recover.
    pub(crate) fn run_morphism_cleanups(&self, t: &mut NodeRun<'_>) {
        let morphisms = std::mem::take(&mut *self.morphism_cleanups.borrow_mut());
        let mut all: Vec<(Rc<T>, Cleanup)> = Vec::new();
        for (lt, fs) in morphisms {
            for f in fs {
                all.push((lt.clone(), f));
            }
        }
        while let Some((lt, f)) = all.pop() {
            let e = go_run(|| f(&lt));
            if e.panicked {
                t.error(format_args!(
                    "A cleanup of the morphism {} on {} panicked: {}",
                    lt.test(),
                    self.archive,
                    e.value
                ));
                t.log(format_args!("stack of the panic:\n{}", e.stack));
            }
        }
    }

    /// What the input's hypercases read: the input has its view.
    pub(crate) fn state(&self) -> Rc<InputState> {
        self.state.borrow().clone().expect("the input's view")
    }

    /// Gives the input its view, and the values its hypercases read: among them
    /// the corpus type's value of the view, which the type's from_view
    /// makes. Where from_view panics, the input has no view, and the error
    /// is the panic. Go: setView, whose corpus type's constructor is
    /// hypercase's own and can't panic.
    pub(crate) fn set_view(
        &self,
        r: &Runner,
        p: &Arc<CorpusPlan>,
        from: Origin,
    ) -> Result<(), Called> {
        let mut root = None;
        let c = call(|_| root = Some((p.root.new)(from.view.clone())));
        let Some(root) = root else {
            return Err(c);
        };
        *self.state.borrow_mut() = Some(Rc::new(InputState {
            plan: p.clone(),
            root,
            origin: Rc::new(from),
            runs: Default::default(),
            reads: RefCell::new(HashMap::new()),
            update: r.update,
            made: None,
            as_update: RefCell::new(None),
            normal: None,
        }));
        Ok(())
    }

    /// Gives the input its view, as [`set_view`](Self::set_view) does, and
    /// returns whether it did. Where the corpus type's from_view panics, it
    /// fails the input's node, `t`, with the panic, and stops the archive,
    /// `stop`. Go has none: its corpus type's constructor can't panic.
    pub(crate) fn view_or_stop(
        &self,
        r: &Runner,
        t: &mut NodeRun<'_>,
        p: &Arc<CorpusPlan>,
        from: Origin,
        stop: &Stop,
    ) -> bool {
        let Err(c) = self.set_view(r, p, from) else {
            return true;
        };
        t.error(format_args!(
            "The corpus type {}'s from_view panicked on {}: {}",
            p.root.go_type, self.name, c.panic_value
        ));
        t.log(format_args!("stack of the panic:\n{}", c.stack));
        *stop.0.borrow_mut() = Some(format!(
            "the corpus type {}'s from_view panicked on {}",
            p.root.go_type, self.name
        ));
        false
    }

    /// Records the input view a perturbation makes, where a normal run stages
    /// its variant on the committed inputs, which differ from it. No hypercase
    /// has read the input yet. Go: c.state.made = ...
    pub(crate) fn set_made(&self, made: Origin) {
        let mut state = self.state.borrow_mut();
        let state = Rc::get_mut(state.as_mut().expect("the input's view"))
            .expect("an input no hypercase has read");
        state.made = Some(Rc::new(made));
    }

    /// The input's own known gap that marks a test's hypercase, if any: a line
    /// of the input's gaps, or, for a perturbation's variant, one of the
    /// base's that names the perturbation.
    pub(crate) fn gap(&self, test: &str) -> Option<&Gap> {
        let id = test_id(test);
        self.gaps.iter().find(|g| g.test == id)
    }

    /// The known gap that marks a test's hypercase, if any, given `out`, the
    /// hypercase's run: the input's own, or, for a hand-written variant whose
    /// own gaps don't mark the hypercase, the base's `variant/*` line for the
    /// test, where the hypercase's test failed with the base's failure, byte
    /// for byte, and didn't panic. Where the hypercase's test didn't run, `out`
    /// being none or having no T, as where the input stopped before it or
    /// its probe skipped it, failed or panicked, or where its run said the
    /// input can't be judged, which the caller passes as none, the
    /// hypercase's committed files and the base's say how they failed, as
    /// [`hypercases::marks`] reads them, so that the run, like everything
    /// that reads the archive, takes the hypercase as marked. Go: mark.
    pub(crate) fn mark(&self, test: &str, out: Option<&Called>) -> Option<&Gap> {
        if let Some(g) = self.gap(test) {
            return Some(g);
        }
        let g = self.shared.get(test)?;
        let base = self.base.as_ref().expect("a hand-written variant's base");
        let (out, t) = match out {
            Some(out @ Called { t: Some(t), .. }) => (out, t),
            _ => {
                put(&mut self.seen.borrow_mut().by_panic, test, false);
                let a = self.a.archive();
                let want = a.section(&base.out_name(test, FAILURE_FILE))?;
                if !hypercases::commits_failure(a, &self.id, &test_id(test), want) {
                    return None;
                }
                return Some(g);
            }
        };
        let (failed, failure) = {
            let st = t.st();
            (st.failed, st.failure())
        };
        let shares = base
            .failure(test)
            .is_some_and(|want| failed && failure == want);
        put(
            &mut self.seen.borrow_mut().by_panic,
            test,
            shares && out.panicked,
        );
        if !shares || out.panicked {
            return None;
        }
        Some(g)
    }

    /// The input's failure on a test, if it has one: what the test said
    /// where the input's hypercase's test ran in this run and failed, or the
    /// failure file the input commits for the hypercase where its test
    /// didn't run, as under a filter that leaves the hypercase out, or where
    /// the input stopped before it or its probe said no or panicked, or
    /// where its run said the input can't be judged. A hypercase whose
    /// committed files are its run's commits its run's failure. Go: failure.
    pub(crate) fn failure(&self, test: &str) -> Option<Vec<u8>> {
        let seen = self.seen.borrow();
        if seen.ran.contains(test) {
            return seen.failures.get(test).cloned();
        }
        self.a
            .archive()
            .section(&self.out_name(test, FAILURE_FILE))
            .map(<[u8]>::to_vec)
    }

    /// The section that has a gap that marks the input's hypercases: the
    /// base's gaps for a `variant/*` line, and the input's own otherwise.
    /// Go: gapsOf.
    pub(crate) fn gaps_of(&self, g: &Gap) -> String {
        if g.variants {
            base_gaps()
        } else {
            self.gaps_at.clone()
        }
    }

    /// A gap, in a message.
    pub(crate) fn gap_at(&self, g: &Gap) -> String {
        format!("{}, line {},", self.gaps_of(g), g.line)
    }

    /// Records that this run judged a test's hypercase. Go: c.judged[test] =
    /// true.
    fn judged(&self, test: &str) {
        self.seen.borrow_mut().judged.insert(test.to_owned());
    }

    /// Records whether a `variant/*` line of the base's marks a test's
    /// hypercase, given the line that marks it, if any. Go: c.byShared[test] =
    /// marked && gap.Variants.
    fn by_shared(&self, test: &str, gap: Option<&Gap>) {
        put(
            &mut self.seen.borrow_mut().by_shared,
            test,
            gap.is_some_and(|g| g.variants),
        );
    }

    /// Records how a test's hypercase ran: whether its run says its input
    /// can't be judged, `fault`, whether its test ran, its failure if it
    /// failed, and whether it panicked. A faulted run records none of the
    /// last three, as a hypercase that ran nothing. Go: the assignments of
    /// c.faulted, c.ran, c.failures and c.panics in runHypercase.
    fn ran(&self, test: &str, out: &Called, fault: bool) {
        let mut seen = self.seen.borrow_mut();
        put(&mut seen.faulted, test, fault);
        put(&mut seen.ran, test, out.t.is_some() && !fault);
        if let Some(t) = &out.t {
            let st = t.st();
            if st.failed && !fault {
                seen.failures.insert(test.to_owned(), st.failure());
            }
        }
        put(
            &mut seen.panics,
            test,
            out.panicked && !out.in_probe && !fault,
        );
    }

    /// The directory of a test's files in the input, which a message names
    /// them under: the start of their members' names in the archive's
    /// packed file in a harness directory, as `out/<test>/` or
    /// `perturbation/<name>/out/<test>/`. Go: outDir.
    pub(crate) fn out_dir(&self, test: &str) -> String {
        format!("{}{}/{}/", self.id.harness_prefix(), archive::OUT, test)
    }

    /// One of a test's files in the input, in a message, by its member's
    /// name in the archive's packed file in a harness directory. Go: out.
    pub(crate) fn out(&self, test: &str, p: &str) -> String {
        self.out_dir(test) + p
    }

    /// The name of one of a test's files in the input, the merged input's
    /// section of it. Go: outName.
    pub(crate) fn out_name(&self, test: &str, p: &str) -> String {
        self.id.out(&test_id(test), p).to_string()
    }

    /// The directory of a file morphism's product in the input, in a
    /// message, as [`AnInput::out_dir`] names a test's. Go: viaDir.
    pub(crate) fn via_dir(&self, morphism: &str) -> String {
        format!("{}{}/{}/", self.id.harness_prefix(), VIA, morphism)
    }

    /// One of a file morphism's product's files in the input, in a
    /// message, as [`AnInput::out`] names a test's. Go: via.
    pub(crate) fn via(&self, l: &RegisteredMorphism, p: &str) -> String {
        self.via_dir(&l.name) + p
    }

    /// A test's committed files, by path under its directory.
    pub(crate) fn goldens(&self, test: &str) -> BTreeMap<String, Vec<u8>> {
        hypercases::committed(self.a.archive(), &self.id.out_dir(&test_id(test)))
    }

    /// The input's name and description, which head each of its hypercases'
    /// failures. The description's bytes are read as UTF-8, each invalid
    /// sequence as U+FFFD, where Go's string holds them as they are.
    pub(crate) fn header(&self) -> String {
        let about = String::from_utf8_lossy(&self.about);
        format!("{}: {}", self.name, indent(about.trim(), "  "))
    }

    /// What the input commits for a test's hypercase.
    pub(crate) fn committed(&self, test: &Test) -> HypercaseFiles {
        HypercaseFiles {
            goldens: self.goldens(&test.name),
            product: match &test.morphism {
                Some(l) if l.file => self.product(l),
                _ => BTreeMap::new(),
            },
        }
    }

    /// A file morphism's committed product in the input, by path in it.
    pub(crate) fn product(&self, l: &RegisteredMorphism) -> BTreeMap<String, Vec<u8>> {
        hypercases::committed(self.a.archive(), &self.id.via_dir(&test_id(&l.name)))
    }
}

/// The section of the base's gaps. Go: baseGaps.
pub(crate) fn base_gaps() -> String {
    InputId::BASE.section(GAPS).to_string()
}

/// Plans an archive's inputs: its base's hypercases, then each variant's, as a
/// node named for the variant, and, in an update, the archive's writes, at
/// once. In a plan of concurrent inputs, the thread that runs the archive
/// adds its steps again, so what they share, the inputs, their views and
/// what their morphisms make, is made and kept there. Go: runArchive, as
/// the archive's subtest runs it.
fn emit_archive(plan: &mut Plan<Runner>, p: &Arc<CorpusPlan>, pc: &Arc<PlannedArchive>) {
    let (p, pc) = (p.clone(), pc.clone());
    plan.archive(&pc.name.clone(), move |steps| archive_steps(steps, &p, &pc));
}

/// Adds an archive's steps, as [`emit_archive`] plans them.
fn archive_steps(plan: &mut Steps<Runner>, p: &Arc<CorpusPlan>, pc: &Arc<PlannedArchive>) {
    let (mut gaps, mut shared) = (Vec::new(), Vec::new());
    for g in own_gaps(pc.a.gaps()) {
        if g.variants {
            shared.push(g);
        } else if g.perturbation.is_base() {
            gaps.push(g);
        }
    }
    let base = Rc::new(new_input(
        p,
        pc,
        InputId::BASE,
        pc.a.archive().comment.clone(),
        &base_gaps(),
        pc.a.flaws(),
        gaps,
    ));
    let w = Rc::new(RefCell::new(ArchiveWrites::default()));
    let stop = Rc::new(Stop::default());
    {
        // The view copies the base's files, so it is made here, where the
        // base's hypercases read it.
        let (base, p, pc, stop) = (base.clone(), p.clone(), pc.clone(), stop.clone());
        plan.work(move |r, t| {
            r.mark_ran(&base);
            base.view_or_stop(r, t, &p, base_origin(pc.base.view()), &stop);
        });
    }
    emit_hypercases(plan, &base, &p.tests, &w, &stop);
    let shared = Rc::new(shared);
    // The hand-written variants whose nodes ran.
    let hand: Rc<RefCell<Vec<Rc<AnInput>>>> = Rc::default();
    for vi in 0..pc.variants.len() {
        emit_variant(plan, p, pc, vi, &base, &shared, &hand, &w, &stop);
    }
    let (p, pc) = (p.clone(), pc.clone());
    plan.work(move |r, t| {
        if !stop.stopped() {
            r.marked_none(t, &p, &pc, &base, &shared, &hand.borrow());
            if r.update {
                r.write(t, &pc, &w.borrow());
            }
        }
        base.run_morphism_cleanups(t);
    });
}

/// Why the rest of an archive doesn't run, once it doesn't: the corpus
/// type's from_view panicked on one of the archive's inputs, which got no
/// view. Each later step of the archive runs nothing but its inputs'
/// morphisms' cleanups, and each later hypercase skips, saying why. Go has
/// none: its corpus type's constructor is hypercase's own, and can't panic.
#[derive(Default)]
pub(crate) struct Stop(RefCell<Option<String>>);

impl Stop {
    /// Whether the archive stopped.
    pub(crate) fn stopped(&self) -> bool {
        self.0.borrow().is_some()
    }

    /// Why the archive stopped, if it did.
    pub(crate) fn why(&self) -> Option<String> {
        self.0.borrow().clone()
    }
}

impl Runner {
    /// Fails the archive's node for each of the base's `variant/*` lines,
    /// `shared`, that marks no hypercase: the package runs the line's test, and
    /// this run judged every hand-written variant's hypercase of it, `hand`
    /// having those whose nodes ran, and the line marked none. A run that
    /// leaves a hand-written variant's hypercase out, as the harness's filter
    /// can, doesn't judge the line. Go: markedNone.
    fn marked_none(
        &self,
        t: &mut NodeRun<'_>,
        p: &CorpusPlan,
        pc: &PlannedArchive,
        base: &AnInput,
        shared: &[Gap],
        hand: &[Rc<AnInput>],
    ) {
        let n = pc
            .variants
            .iter()
            .filter(|v| v.id.kind() == Some(InputKind::Variant))
            .count();
        let mut ns = Notes::default();
        for g in shared {
            let name = g.test.name();
            if !p.tests.iter().any(|test| test.name == name) || hand.len() < n {
                continue;
            }
            let judged = hand.iter().all(|c| c.seen.borrow().judged.contains(name));
            let marked = hand
                .iter()
                .any(|c| c.seen.borrow().by_shared.contains(name));
            if !judged || marked {
                continue;
            }
            let test = &g.test;
            let failed = base.failure(name).is_some();
            let seen = base.seen.borrow();
            let (why, advice) = if failed
                && hand.iter().any(|c| c.seen.borrow().by_panic.contains(name))
            {
                (
                    format!(
                        "each hand-written variant's hypercase of {test} that fails with the base's failure panicked too, and the line marks no hypercase that panicked"
                    ),
                    "Fix what panics, or give each such variant a gap of its own, and remove this one.",
                )
            } else if failed
                && hand
                    .iter()
                    .any(|c| c.seen.borrow().faulted.contains(name) && c.gap(name).is_none())
            {
                (
                    format!(
                        "no hand-written variant's hypercase of {test} that the variant's own gaps don't mark fails with the base's failure, and some say their input can't be judged"
                    ),
                    "Fix those variants' inputs. If no variant shares the base's gap then, remove the line.",
                )
            } else if failed {
                (
                    format!(
                        "no hand-written variant's hypercase of {test} that the variant's own gaps don't mark fails with the base's failure"
                    ),
                    "If no variant shares the base's gap, remove the line.",
                )
            } else if !seen.judged.contains(name) {
                (
                    format!(
                        "the base's hypercase of {test} commits no failure, and this run left it out"
                    ),
                    "Run the base's hypercase too, to learn why.",
                )
            } else if seen.faulted.contains(name) {
                (
                    format!(
                        "the base's hypercase of {test} says its input can't be judged, and commits no failure"
                    ),
                    "Fix the base's input, or remove the line.",
                )
            } else if !seen.ran.contains(name) {
                (
                    format!("the base's hypercase of {test} ran nothing, and commits no failure"),
                    "Fix what keeps the base's hypercase from running, or remove the line.",
                )
            } else if seen.panics.contains(name) {
                (
                    format!(
                        "the base's hypercase of {test} panicked without failing, and the line matches only a failure"
                    ),
                    "Give each variant that panics as the base does a gap of its own, and remove this one.",
                )
            } else {
                (
                    format!("the base's hypercase of {test} has no failure"),
                    "If the gap is closed, remove the line.",
                )
            };
            ns.add(
                NoteKind::VariantsGap,
                format!(
                    "{} marks the hypercase of {test} in each hand-written variant whose failure is the base's, and it marks none: {why}.",
                    base.gap_at(g)
                ),
                Closing::advice(advice),
            );
        }
        if !ns.is_empty() {
            t.fail(report(&base.header(), ns, &mut self.variant_staging(base)));
        }
    }
}

/// Plans an input's hypercases, one test each, named for its test, and, once
/// they have run, the work that adds what an update writes for them to
/// `w`, and classifies the input by each predicate that reaches it. Once
/// the archive stops, `stop`, each hypercase skips, and the work does nothing.
/// Go: runHypercases, and the call of classify after it.
pub(crate) fn emit_hypercases(
    plan: &mut Steps<Runner>,
    c: &Rc<AnInput>,
    tests: &[Arc<Test>],
    w: &Rc<RefCell<ArchiveWrites>>,
    stop: &Rc<Stop>,
) {
    let results: Rc<RefCell<Vec<HypercaseResult>>> = Rc::new(RefCell::new(
        tests.iter().map(|_| HypercaseResult::default()).collect(),
    ));
    let mut order: Vec<usize> = (0..tests.len()).collect();
    if REVERSE_HYPERCASES.load(Ordering::Relaxed) {
        order.reverse();
    }
    for i in order {
        let (c, test, results, stop) = (c.clone(), tests[i].clone(), results.clone(), stop.clone());
        plan.hypercase(&tests[i].name, move |r, t| {
            if let Some(why) = stop.why() {
                t.skip(format_args!(
                    "{}: {}'s hypercase doesn't run, since {why}.",
                    c.name, test.name
                ));
                return;
            }
            let mut res = HypercaseResult::default();
            r.run_hypercase(t, &c, &test, &mut res);
            res.failed = t.failed();
            results.borrow_mut()[i] = res;
        });
    }
    let (c, tests, w, stop) = (c.clone(), tests.to_vec(), w.clone(), stop.clone());
    plan.work(move |r, _| {
        if stop.stopped() {
            return;
        }
        collect_hypercases(r, &c, &tests, &results.borrow(), &mut w.borrow_mut());
        r.classify(&c);
    });
}

/// Adds what an update writes for an input's hypercases to `w`, once they have
/// run, in the order of `tests`. Go: the end of runHypercases.
fn collect_hypercases(
    r: &Runner,
    c: &AnInput,
    tests: &[Arc<Test>],
    results: &[HypercaseResult],
    w: &mut ArchiveWrites,
) {
    let hook = observing().hypercase.clone();
    for (test, res) in tests.iter().zip(results) {
        if let Some(hook) = &hook {
            hook(r, c, test, res, res.failed);
        }
        if res.ran && res.writable {
            for (p, data) in &res.files {
                w.set.insert(c.out_name(&test.name, p), data.clone());
            }
            if !res.files.contains_key(FAILURE_FILE) && !res.upgrade {
                w.verdicts.push(c.out_name(&test.name, FAILURE_FILE));
            }
            if res.via {
                let l = test.morphism.as_ref().expect("a morphism's test");
                w.replace_product(&c.id, &test_id(&l.name), &res.product);
            }
        }
    }
}

/// What an update writes to one archive: the sections it sets, the
/// perturbations whose inputs it replaces whole, the file morphisms'
/// products it replaces whole, and the failure files of the hypercases it writes
/// with none, which it removes. Go: archiveWrites.
#[derive(Default)]
pub(crate) struct ArchiveWrites {
    set: BTreeMap<String, Vec<u8>>,
    /// Perturbations' variants.
    replace: Vec<InputId>,
    /// The products it replaces.
    products: Vec<Product>,
    /// Failure files' sections.
    verdicts: Vec<String>,
}

/// A file morphism's product in one input: the sections of the input's
/// `via/<morphism>/<lang>/`. Go: product.
#[derive(PartialEq, Eq)]
struct Product {
    input: InputId,
    morphism: TestId,
}

impl ArchiveWrites {
    /// Replaces the inputs of a perturbation's variant, its in/ and delete,
    /// and its declined section, with the given sections: a file it no
    /// longer makes is removed, and so is the declined section of a
    /// perturbation that makes its variant, or the inputs of one that
    /// declines the base.
    pub(crate) fn replace_inputs(&mut self, variant: &InputId, sections: &[Section]) {
        self.replace.push(variant.clone());
        for s in sections {
            self.set.insert(s.name.clone(), s.data.clone());
        }
    }

    /// Replaces a file morphism's product in one input, the sections of
    /// its `via/<morphism>/<lang>/`, with the given files, by their paths
    /// in the product: a file it no longer makes is removed, and so is every
    /// file, for a morphism with no product.
    pub(crate) fn replace_product(
        &mut self,
        input: &InputId,
        morphism: &TestId,
        files: &BTreeMap<String, Vec<u8>>,
    ) {
        self.products.push(Product {
            input: input.clone(),
            morphism: morphism.clone(),
        });
        for (p, data) in files {
            self.set
                .insert(input.via(morphism, p).to_string(), data.clone());
        }
    }

    /// Whether a section, of an archive the check passes, is one of the
    /// inputs, products or failure files this replaces.
    fn replaced(&self, section: &str) -> bool {
        if self.verdicts.iter().any(|v| v == section) {
            return true;
        }
        let Ok(m) = parse_member(section) else {
            return false;
        };
        if m.top() == VIA
            && self
                .products
                .iter()
                .any(|pr| pr.input == *m.input() && pr.morphism == *m.test())
        {
            return true;
        }
        let input = m.input();
        if input.kind() != Some(InputKind::Perturbation) || !self.replace.contains(input) {
            return false;
        }
        m.top() == IN || m.top() == DELETE || m.top() == DECLINED
    }
}

impl Runner {
    /// Writes the members of one archive's hypercases that `w` gives in the
    /// archive's packed file in the package's harness directory,
    /// `<corpus>/<archive>.hypercase`: each whose bytes differ from those
    /// the plan read, and it removes each the plan read that it no longer
    /// writes, as [`subtree::rewrite`] rewrites the file.
    ///
    /// It takes the corpus root's lock exclusively around the write, as
    /// [`rootlock`] says, so a run that reads the archive's packed file in
    /// the package's harness directory reads it before the write or after
    /// it.
    ///
    /// The hypercases ran on the archive the plan read, and outputs written
    /// beside other inputs would make an update that passed and a normal
    /// run that fails, so write first reads the archive again, under the
    /// lock, and writes nothing where its bytes differ. The packed file
    /// needs no such check, since only the package's own update writes it.
    /// snapshot writes archives under the lock, so none of its edits comes
    /// between that read and the write. A person's edit can, and goes
    /// unseen: the members written are of the archive before the edit, and
    /// the next normal run reports each the edit changes. Go: write.
    fn write(&self, t: &mut NodeRun<'_>, pc: &PlannedArchive, w: &ArchiveWrites) {
        let mut next: BTreeMap<String, Vec<u8>> = pc
            .own
            .iter()
            .filter(|(name, _)| !w.replaced(name))
            .map(|(name, data)| (name.clone(), data.clone()))
            .collect();
        next.extend(
            w.set
                .iter()
                .map(|(name, data)| (name.clone(), data.clone())),
        );
        let mut set = BTreeMap::new();
        for (name, data) in &next {
            if pc.own.get(name) != Some(data) {
                set.insert(harness_path(name), data.clone());
            }
        }
        let remove: Vec<String> = pc
            .own
            .keys()
            .filter(|name| !next.contains_key(*name))
            .map(|name| harness_path(name))
            .collect();
        if set.is_empty() && remove.is_empty() {
            return;
        }
        let rel = self.rel(&pc.path);
        let _lock = match rootlock::exclusive(&self.lock_path()) {
            Ok(lock) => lock,
            Err(err) => {
                t.error(format_args!(
                    "taking the lock of {} to write the files of {rel}: {err}",
                    self.root_name()
                ));
                return;
            }
        };
        let data = match osfs::read_file(&pc.path) {
            Ok(data) => data,
            Err(err) => {
                t.error(format_args!("reading {rel} again: {err}"));
                return;
            }
        };
        if data != pc.data {
            t.error(format_args!(
                "{rel} changed while the update ran: its bytes differ from those its hypercases ran on, so the update wrote nothing for it.\nRun {} again.",
                self.update_cmd()
            ));
            return;
        }
        let file = jenny::fs::join(&[
            self.top.as_str(),
            &self.harness,
            &subtree::packed_file(&pc.corpus, &pc.name),
        ]);
        let written = subtree::rewrite(&file, |m| {
            for name in &remove {
                m.remove(name);
            }
            m.extend(set);
        });
        if let Err(err) = written {
            t.error(format_args!("writing the files of {rel}: {err}"));
        }
        self.harness_fs().forget();
    }
}

/// The name of the update-written section of the given name in its
/// archive's packed file in a harness directory. Go: harnessPath.
fn harness_path(name: &str) -> String {
    match parse_member(name) {
        Ok(m) => m.harness_path(),
        Err(err) => panic!("hypercase: the update writes {name}, which the grammar refuses: {err}"),
    }
}

/// What a hypercase leaves for its input's update. Go: hypercaseResult.
#[derive(Default)]
pub(crate) struct HypercaseResult {
    /// The hypercase's fate in this run, as fate_words words the update's:
    /// stopped, skipped, failed by its probe, or run.
    pub(crate) fate: UpdateFate,
    pub(crate) ran: bool,
    /// Whether an update writes the hypercase's files.
    pub(crate) writable: bool,
    /// The hypercase's outputs, by path under out/<test>/<lang>/.
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    /// The hypercase ran on a value: its run, or its morphism's, past its
    /// probe, if it has one. `origin` is the input view the value comes
    /// from, or none where the input stops on the hypercase's path.
    pub(crate) on_value: bool,
    pub(crate) origin: Option<Rc<Origin>>,
    /// An update that writes the hypercase replaces its file morphism's
    /// product, under via/<test>/<lang>/, with `product`: the files of the
    /// product, by path in it, or none, for a morphism with no product.
    pub(crate) via: bool,
    pub(crate) product: BTreeMap<String, Vec<u8>>,
    /// The files are only the framework's files a known gap lacks, which
    /// an update adds, changing nothing the hypercase has.
    pub(crate) upgrade: bool,
    /// The hypercase's test failed. Go: what runHypercases' t.Run returns.
    pub(crate) failed: bool,
}

/// An error a test's function returned, as the hypercase's verdict shares it
/// among its readers: error.txt, the project's hooks and the classifier.
pub(crate) type SharedError = Rc<dyn std::error::Error + Send + Sync>;

/// What one call of a test's function left: a test's run, a probe's or a
/// classifier's. Go: called, whose noProduct, a morphism that returned
/// neither a product nor an error, has no counterpart: a morphism returns
/// one or the other.
#[derive(Default)]
pub(crate) struct Called {
    /// The T of a test's run, `None` for any other call.
    pub(crate) t: Option<Rc<T>>,
    /// The error the test wrote, or a morphism returned.
    pub(crate) err: Option<SharedError>,
    pub(crate) panicked: bool,
    /// The panic's value, as Go's %v gives it: a string payload's text, an
    /// error's, or Rust's words for any other payload.
    pub(crate) panic_value: String,
    /// The function the panic came from, as [`panic_site`] finds it in
    /// its backtrace: empty where it finds none. Go: panicSite.
    pub(crate) panic_site: String,
    /// The backtrace of the panic.
    pub(crate) stack: String,
    /// The panic was the probe's.
    pub(crate) in_probe: bool,
    /// The test's run ended through T's fail_now. Go: fatal, whose
    /// skipped, misused and goexit have no counterpart: T has no skip, no
    /// Run or Parallel to misuse, and no embedded testing.TB to end a run
    /// through.
    pub(crate) fatal: bool,
}

impl Called {
    /// Whether a morphism's run left no product: it panicked, returned an
    /// error, or ended through fail_now. Go: none.
    pub(crate) fn none(&self) -> bool {
        self.panicked || self.err.is_some() || self.fatal
    }
}

/// Whether the error a hypercase's test wrote, or its morphism returned, says
/// the hypercase's input can't be judged: whether an [`InputFault`] is in its
/// tree, the error itself or one it wraps through `source`, or, in jenny's
/// error, one [`jenny::Error::find`] finds. Go: inputFault.
pub(crate) fn input_fault(out: &Called) -> bool {
    let Some(err) = &out.err else {
        return false;
    };
    let mut at: Option<&(dyn std::error::Error + 'static)> = Some(&**err);
    while let Some(e) = at {
        if e.is::<InputFault>()
            || e.downcast_ref::<jenny::Error>()
                .is_some_and(|je| je.find::<InputFault>().is_some())
        {
            return true;
        }
        at = e.source();
    }
    false
}

thread_local! {
    /// How many calls of [`catching`] are running on the thread.
    static IN_CALL: Cell<usize> = const { Cell::new(0) };
    /// The backtraces of the panics the panic hook saw in the innermost call
    /// of [`catching`] running on the thread, by their values, as
    /// [`value_key`] gives them: the last of each, unresolved.
    static STACK: RefCell<BTreeMap<(TypeId, String), Backtrace>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// Runs `f`, catching a panic. A panic it catches prints nothing, as Go's
/// recover leaves nothing printed, and comes with the backtrace of the last
/// panic of its value, as [`value_key`] gives it, the panic hook saw during
/// the call, or none. A panic of another value the call's code caught, as a
/// drop during the unwinding may, doesn't name it; one of the same value
/// does (hypercase#337). A panic resumed through `std::panic::resume_unwind`
/// reaches no hook, so it has the backtrace of the panic it resumes, where
/// the call's code caught that one, and none otherwise. Any other panic goes
/// to the panic hook that was in place. What the hook saw in one call stays
/// in it: a call starts with no backtraces, and gives back to the call it
/// runs in the ones that call had.
fn catching<R>(f: impl FnOnce() -> R) -> Result<R, (Box<dyn Any + Send>, String)> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let prev = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if IN_CALL.with(Cell::get) > 0 {
                let key = value_key(info.payload());
                let stack = Backtrace::force_capture();
                STACK.with(|s| s.borrow_mut().insert(key, stack));
                return;
            }
            prev(info);
        }));
    });
    let outer = STACK.with(|s| std::mem::take(&mut *s.borrow_mut()));
    IN_CALL.with(|n| n.set(n.get() + 1));
    let ran = panic::catch_unwind(AssertUnwindSafe(f));
    IN_CALL.with(|n| n.set(n.get() - 1));
    let seen = STACK.with(|s| std::mem::replace(&mut *s.borrow_mut(), outer));
    ran.map_err(|payload| {
        let stack = seen.get(&value_key(&*payload)).map(Backtrace::to_string);
        (payload, stack.unwrap_or_default())
    })
}

/// Whether a call of [`catching`] is running on the thread, so that a
/// panic now prints nothing. Go has none: recover prints nothing anyway.
pub(crate) fn catching_now() -> bool {
    IN_CALL.with(Cell::get) > 0
}

/// Runs `f`, catching a panic, whose value and backtrace it records. Go:
/// call.
pub(crate) fn call(f: impl FnOnce(&mut Called)) -> Called {
    let mut c = Called::default();
    if let Err((payload, stack)) = catching(|| f(&mut c)) {
        c.panicked = true;
        c.panic_value = panic_text(&*payload);
        c.panic_site = panic_site(&stack);
        c.stack = stack;
    }
    c
}

/// Calls a test's run `f` with its T, and records the T. T's fail_now ends
/// the run by unwinding with a payload of its own, which no code under
/// test's panic hook sees; called on the run's thread, it ends the run even
/// if the code under test catches the unwind, as no recover stops Go's
/// runtime.Goexit. A panic is caught as [`call`] catches one. Once
/// the run has ended, however it ended, run_t runs a suite's cleanups, last
/// registered first, each caught as the run is. A morphism's it leaves
/// registered, for the runner to run when the input's run ends.
/// The first panic, the run's or a cleanup's, is the hypercase's; a later one, a
/// fault. Go: runT, which runs the run and each cleanup on a goroutine of
/// its own, as testing runs a test, cancels the T's Context, and handles a
/// runtime.Goexit that T didn't make and the panics of T.Run and
/// T.Parallel, none of which this T has.
pub(crate) fn run_t(t: &Rc<T>, f: impl FnOnce(&T, &mut Called)) -> Called {
    let mut c = Called {
        t: Some(t.clone()),
        ..Called::default()
    };
    t.st().run_thread = Some(std::thread::current().id());
    let mut e = go_run(|| f(t, &mut c));
    let (ended, ended_run) = {
        let st = t.st();
        (st.ended, st.ended_run)
    };
    if t.is_morphism() {
        t.set_returned();
    } else {
        while let Some(f) = t.pop_cleanup() {
            let ce = go_run(|| f(t));
            if ce.panicked && e.panicked {
                t.add_fault(
                    format!(
                        "A cleanup of {}'s run panicked, after an earlier panic: {}",
                        t.test(),
                        ce.value
                    ),
                    "Fix the code.",
                );
            }
            if ce.panicked && !e.panicked {
                e.panicked = true;
                e.value = ce.value;
                e.site = ce.site;
                e.stack = ce.stack;
            }
        }
    }
    c.panicked = e.panicked;
    c.panic_value = e.value;
    c.panic_site = e.site;
    c.stack = e.stack;
    c.fatal = (e.exited && ended) || ended_run;
    if c.err.is_none() {
        c.err = t.st().err.take().map(SharedError::from);
    }
    c
}

/// How a function [`go_run`] ran ended, if not by returning. Go: runEnd,
/// whose misused has no counterpart.
#[derive(Default)]
struct RunEnd {
    /// Through T's fail_now. Go: exited, through runtime.Goexit.
    exited: bool,
    /// Through a panic, caught.
    panicked: bool,
    value: String,
    /// The function the panic came from, as [`panic_site`] finds it.
    site: String,
    stack: String,
}

/// Runs `f`, and reports how it ended. Go: goRun, which runs fn on a
/// goroutine of its own.
fn go_run(f: impl FnOnce()) -> RunEnd {
    match catching(f) {
        Ok(()) => RunEnd::default(),
        Err((payload, _)) if payload.is::<Goexit>() => RunEnd {
            exited: true,
            ..RunEnd::default()
        },
        Err((payload, stack)) => RunEnd {
            panicked: true,
            value: panic_text(&*payload),
            site: panic_site(&stack),
            stack,
            ..RunEnd::default()
        },
    }
}

/// A panic's value, as [`catching`] tells one from another: its text, as
/// [`panic_text`] gives it, and its type, with a `&str` and a `String`, the
/// values `panic!` gives, of one type, since code that resumes a caught
/// panic's message may resume it as either.
fn value_key(value: &(dyn Any + Send)) -> (TypeId, String) {
    let ty = if value.is::<&str>() || value.is::<String>() {
        TypeId::of::<String>()
    } else {
        value.type_id()
    };
    (ty, panic_text(value))
}

/// Names the function a panic came from, from its backtrace as
/// `std::backtrace::Backtrace` prints it, as the panic hook of [`catching`]
/// captures it, whatever `RUST_BACKTRACE` says: the innermost frame below
/// std's `panicking` frames that is outside the standard library, whose
/// crates, `std`, `core` and `alloc`, raise the panics of Rust's own
/// operations, as an `unwrap` of `None` or an index out of bounds, from
/// frames of their own. The name is the function's alone, with no file,
/// line, address or hash, spelled one way whichever mangling its symbol
/// has, as [`canonical`] spells it, so it reads the same on every machine.
/// The backtrace follows how the code was built, so a release build, which
/// inlines, names another function (hypercase#332). It returns "" where it
/// finds no such frame, or no backtrace. Its tests read backtraces printed
/// on Linux and macOS; how it reads one printed on Windows is untested. Go:
/// panicSite, which passes over the runtime's frames.
pub(crate) fn panic_site(stack: &str) -> String {
    let mut below = false;
    for line in stack.lines() {
        // Each symbol is a line: a frame's first as `<n>: <name>`, and
        // each further one, of a function inlined into it, as `<name>`;
        // each may be followed by its `at <file>` line.
        let line = line.trim_start();
        if line.starts_with("at ") {
            continue;
        }
        let name = match line.split_once(": ") {
            Some((n, name)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => name,
            _ => line,
        };
        if name.starts_with("std::panicking::") {
            below = true;
        } else if below && !in_std(name) && !of_panic_macro(name) {
            return canonical(name);
        }
    }
    String::new()
}

/// Spells a function's name one way, whichever mangling its symbol has. A
/// backtrace spells a name as its symbol's mangling does, legacy or v0,
/// whichever the rustc that built the code used. So a closure is named by
/// the function it is written in, as [`enclosing`] names it; generic
/// arguments and higher-ranked binders are dropped, as [`without_generics`]
/// drops them, since v0 gives the types a function was instantiated with,
/// and a `dyn` type's binder, where legacy gives its parameters' names, or
/// none; and an item of an inherent impl, v0's `<Type>::method`, is `Type::method`, as
/// legacy spells it, wherever it is in the name, as [`unqualified`] spells
/// it. A method of a trait's impl is `<Type as Trait>::method`, as v0
/// spells it, and as legacy does unless the impl is in a module of its own,
/// which [`as_v0_impl`] reads. The types of a tuple or of a function
/// pointer's parameters are separated by `, `, as v0 spells them, where
/// legacy leaves out the space, and a tuple of one type is `(T,)`; so are
/// the traits of a `dyn` type by ` + `. Go: enclosing, since Go spells a
/// function's name one way.
fn canonical(name: &str) -> String {
    let name = without_generics(&as_v0_impl(enclosing(name)))
        .replace(", ", ",")
        .replace(',', ", ")
        .replace(", )", ",)")
        .replace(" + ", "+")
        .replace('+', " + ");
    unqualified(&name)
}

/// Names the function a closure is written in, from the closure's name,
/// and returns any other function's name as it is. A backtrace names the
/// first closure written in `f` `f::{closure#0}` with v0 mangling, and a
/// closure in a closure after both, so a closure's number moves when a
/// closure is written before it; legacy mangling names each
/// `f::{{closure}}`.
fn enclosing(mut name: &str) -> &str {
    while let Some((outer, last)) = name.rsplit_once("::")
        && (last == "{{closure}}"
            || last
                .strip_prefix("{closure#")
                .and_then(|n| n.strip_suffix('}'))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
    {
        name = outer;
    }
    name
}

/// A name with each impl that legacy mangling spells in a module neither
/// its type's nor, for a trait's impl, its trait's, `module::<impl Type>`
/// or `module::<impl Trait for Type>`, spelled as v0 spells it, `<Type>` or
/// `<Type as Trait>`, where it is: the whole name, or a type inside it, as
/// `core::ptr::drop_in_place<sheets::resolve::<impl sheets::Resolver>::lookup::Names>`
/// has one. The module may be a function an impl is written in, as
/// `<sheets::Grid as core::fmt::Display>::fmt::<impl sheets::Eval for sheets::Cell>`,
/// which v0 spells as the impl alone too. The last is spelled first, so an
/// impl inside another's type, or written in another's method, is spelled
/// before it. Any other name is returned as it is.
fn as_v0_impl(name: &str) -> String {
    let mut name = name.to_owned();
    while let Some(at) = name.rfind("<impl ") {
        let start = match name[..at].strip_suffix("::") {
            Some(module) => path_start(module),
            None => at,
        };
        let Some(v0) = impl_as_v0(&name[at + "<impl ".len()..]) else {
            break;
        };
        name = format!("{}{v0}", &name[..start]);
    }
    name
}

/// Where the path that ends a text starts: after the last space, comma,
/// `&`, `*` or opening bracket that no bracket of the path closes, or at
/// the text's start. The path an impl sits in may have a qualified type in
/// it, as `<sheets::Grid as core::fmt::Display>::fmt` does where the impl
/// is written in that method.
fn path_start(text: &str) -> usize {
    let (mut depth, mut chars) = (0usize, text.char_indices().rev().peekable());
    while let Some((i, c)) = chars.next() {
        match c {
            '>' if chars.peek().is_some_and(|&(_, p)| p == '-') => {}
            '>' | ')' | ']' => depth += 1,
            '<' | '(' | '[' if depth == 0 => return i + 1,
            '<' | '(' | '[' => depth -= 1,
            ' ' | ',' | '&' | '*' if depth == 0 => return i + 1,
            _ => {}
        }
    }
    0
}

/// The text that follows legacy's `<impl `, `Type>rest` or
/// `Trait for Type>rest`, as v0 spells it, `<Type>rest` or
/// `<Type as Trait>rest`, or none where its brackets don't close.
fn impl_as_v0(inner: &str) -> Option<String> {
    let (mut depth, mut prev, mut split) = (0usize, ' ', None);
    for (i, c) in inner.char_indices() {
        match c {
            '<' => depth += 1,
            '>' if prev == '-' => {}
            '>' if depth == 0 => {
                let rest = &inner[i + 1..];
                return Some(match split {
                    Some(f) => format!(
                        "<{} as {}>{rest}",
                        &inner[f + " for ".len()..i],
                        &inner[..f]
                    ),
                    None => format!("<{}>{rest}", &inner[..i]),
                });
            }
            '>' => depth -= 1,
            ' ' if depth == 0 && inner[i..].starts_with(" for ") => split = Some(i),
            _ => {}
        }
        prev = c;
    }
    None
}

/// A name less its generic arguments: each `<...>` right after a name, as
/// in `Sheet<i32>`, and each `::<...>`, as in `parse::<i32>`; and less each
/// higher-ranked binder, `for<'a> `, which v0 spells in a `dyn` type and
/// legacy leaves out. A qualified type at the name's start or after a
/// space, as `<Type as Trait>`, stays, less the arguments inside it.
fn without_generics(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars().peekable();
    let ident = |p: char| p.is_alphanumeric() || p == '_';
    while let Some(c) = chars.next() {
        let after_name = out.chars().next_back().is_some_and(ident);
        if c != '<' || !(after_name || out.ends_with("::")) {
            out.push(c);
            continue;
        }
        let binder = out
            .strip_suffix("for")
            .is_some_and(|before| !before.chars().next_back().is_some_and(ident));
        if binder {
            out.truncate(out.len() - "for".len());
        } else if let Some(kept) = out.strip_suffix("::") {
            out.truncate(kept.len());
        }
        let (mut depth, mut prev) = (1usize, c);
        for c in chars.by_ref() {
            match c {
                '>' if prev == '-' => {}
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            prev = c;
        }
        if binder {
            chars.next_if_eq(&' ');
        }
    }
    out
}

/// The name with each path of an inherent impl's item, as v0 spells one,
/// `<Type>::item`, spelled `Type::item`, wherever it is: a method's, or a
/// type's declared in a method, inside another path, as
/// `<<sheets::Grid>::eval::Local as core::ops::index::Index>::index` has.
/// A qualified path, `<Type as Trait>::item`, keeps its brackets, as does
/// the path of an item of a type that isn't a path, as
/// `<dyn sheets::Eval>::run` is, which both manglings spell with them.
fn unqualified(name: &str) -> String {
    // The byte offset of each `<` open, and whether ` as ` follows it at
    // its own depth; and the offsets of the brackets to leave out.
    let (mut open, mut drop, mut prev) = (Vec::<(usize, bool)>::new(), Vec::new(), ' ');
    for (i, c) in name.char_indices() {
        match c {
            '<' => open.push((i, false)),
            '>' if prev == '-' => {}
            '>' => {
                if let Some((at, qualified)) = open.pop()
                    && !qualified
                    && name[i + 1..].starts_with("::")
                    && is_path(&name[at + 1..])
                {
                    drop.extend([at, i]);
                }
            }
            ' ' if name[i..].starts_with(" as ") => {
                if let Some(last) = open.last_mut() {
                    last.1 = true;
                }
            }
            _ => {}
        }
        prev = c;
    }
    name.char_indices()
        .filter(|(i, _)| !drop.contains(i))
        .map(|(_, c)| c)
        .collect()
}

/// Whether the type a text starts with is a path, as `sheets::Grid` or
/// `<sheets::Grid>::eval::Local` is, not a `dyn` type, a function pointer,
/// an `impl` left as legacy spells it, a slice, a tuple, a reference or a
/// pointer.
fn is_path(ty: &str) -> bool {
    ty.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '<')
        && !["dyn ", "fn(", "unsafe ", "extern ", "for<", "impl "]
            .iter()
            .any(|p| ty.starts_with(p))
}

/// Whether a function is one `panic!` defines where it is written:
/// `panic!()` calls a function it names `panic_cold_explicit`, and
/// `panic!("{}", value)` one it names `panic_cold_display`, in the function
/// that wrote it, so its path is that function's. It is a frame of its own
/// where the compiler doesn't fold it into another, as in the legacy
/// backtraces the tests read.
fn of_panic_macro(name: &str) -> bool {
    let name = without_generics(name);
    let last = name.rsplit_once("::").map_or(name.as_str(), |(_, l)| l);
    last == "panic_cold_explicit" || last == "panic_cold_display"
}

/// Whether a function, named as a backtrace names it, is the standard
/// library's, or a part of the panic runtime with no path: `__rustc::`'s, or
/// one the backtrace couldn't name. A name is read as v0 spells it, which
/// [`as_v0_impl`] gives of legacy's `module::<impl Trait for Type>`. A
/// method of an impl of a trait, `<Type as Trait>::method`, is the standard
/// library's where the trait is and its type is too; a method of an
/// inherent impl, `<Type>::method`, where its type is. A primitive, a slice
/// or an array, or any type named with no path, is the standard library's,
/// which alone defines inherent impls on them. Legacy mangling spells an
/// inherent method of the standard library's with its type's path, as
/// `core::option::Option<T>::unwrap`.
///
/// The names can't tell the standard library's code from a crate's
/// everywhere, today (hypercase#338). A crate's impl of a standard library
/// trait for a standard library type, a `Box` of its own type included,
/// with a type of the crate's among the trait's arguments, reads as the
/// standard library's: v0 spells the standard library's own impls with the
/// crate's type there too, as
/// `<HashMap<sheets::Key, u8> as Index<&sheets::Key>>::index`, so reading
/// the arguments would name that impl with v0 and its caller with legacy.
/// And code of the standard library's run for a crate's type, as a trait's
/// provided method is, v0 spells with that type, so it reads as the
/// crate's.
fn in_std(name: &str) -> bool {
    if name == "<unknown>" || name.starts_with("__rustc::") {
        return true;
    }
    let name = as_v0_impl(name);
    let Some(inner) = name.strip_prefix('<') else {
        return std_path(&name);
    };
    let mut depth = 0usize;
    let mut prev = ' ';
    for (i, c) in inner.char_indices() {
        match c {
            '<' => depth += 1,
            '>' if prev == '-' => {}
            '>' if depth == 0 => return std_type(&inner[..i]),
            '>' => depth -= 1,
            ' ' if depth == 0 && inner[i..].starts_with(" as ") => {
                let (ty, tr) = (&inner[..i], &inner[i + " as ".len()..]);
                return std_path(tr) && std_type(ty);
            }
            _ => {}
        }
        prev = c;
    }
    false
}

/// Whether a type is no crate's own but the standard library's: one of
/// its crates' types, a slice, an array, a tuple or a function pointer,
/// whatever it holds, or a type named with no path, as a primitive is. A
/// reference is its referent's, whose crate can implement a trait for it.
fn std_type(ty: &str) -> bool {
    let mut bare = ty;
    loop {
        let before = bare;
        for prefix in ["&", "mut ", "*const ", "*mut "] {
            bare = bare.strip_prefix(prefix).unwrap_or(bare);
        }
        // A lifetime, as `&'a T` has, or a higher-ranked function
        // pointer's binder, `for<'a> fn(&'a T)`.
        if bare.starts_with('\'') || bare.starts_with("for<") {
            let end = if bare.starts_with('\'') { " " } else { "> " };
            if let Some((_, rest)) = bare.split_once(end) {
                bare = rest;
            }
        }
        if bare == before {
            break;
        }
    }
    ["[", "(", "fn(", "unsafe ", "extern "]
        .iter()
        .any(|p| bare.starts_with(p))
        || std_path(bare)
        || !path_of(bare).contains("::")
}

/// Whether a path names an item of the standard library's crates.
fn std_path(p: &str) -> bool {
    let p = path_of(p);
    ["std::", "core::", "alloc::"]
        .iter()
        .any(|c| p.starts_with(c))
}

/// A type's path, less the references, pointers, `dyn` and brackets
/// before it.
fn path_of(mut ty: &str) -> &str {
    loop {
        let before = ty;
        for prefix in ["&", "mut ", "*const ", "*mut ", "dyn ", "[", "("] {
            ty = ty.strip_prefix(prefix).unwrap_or(ty);
        }
        if ty == before {
            return ty;
        }
    }
}

/// A panicked hypercase's error.txt: the panic's value, as Go's %v gives
/// it, then the function it came from, on a line of its own, as
/// `in <function>`, where [`panic_site`] found one. Go: panicError.
fn panic_error(out: &Called) -> Vec<u8> {
    let mut data = format!("{}\n", out.panic_value);
    if !out.panic_site.is_empty() {
        data.push_str(&format!("in {}\n", out.panic_site));
    }
    data.into_bytes()
}

/// A panic's value, as Go's %v gives a recovered value.
pub(crate) fn panic_text(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        return (*s).to_owned();
    }
    if let Some(s) = payload.downcast_ref::<String>() {
        return s.clone();
    }
    if let Some(err) = payload.downcast_ref::<jenny::Error>() {
        return err.to_string();
    }
    "Box<dyn Any>".to_owned()
}

impl Runner {
    /// Runs one hypercase. Go: runHypercase.
    fn run_hypercase(
        &self,
        t: &mut HypercaseRun<'_>,
        c: &AnInput,
        test: &Test,
        res: &mut HypercaseResult,
    ) {
        self.stat(&test.name, |st| st.ran += 1);
        c.judged(&test.name);
        let header = format!("{}\n{}: {}", c.header(), test.name, test.description);
        // A hypercase that runs nothing has no run to tell how it failed, so a
        // variant/* line marks it by its committed files.
        let gap = c.mark(&test.name, None);
        let marked = gap.is_some();
        c.by_shared(&test.name, gap);
        let cf = c.committed(test);
        let state = c.state();

        let (input, from) = match state.stage(self, c, test.consumes) {
            Ok(staged) => staged,
            Err(by) => {
                self.stat(&test.name, |st| st.applied += 1);
                res.fate = UpdateFate::Stopped(by.clone());
                if by.broken {
                    // Only an update runs a file morphism past which it
                    // finds this.
                    let mut ns = Notes::default();
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "The hypercase of the morphism {}, on {}'s path, has a problem, which that hypercase reports, in the package that owns it. A normal run reads the committed product and outcome of {}, so this hypercase runs nothing.",
                            by.morphism.name, test.name, by.morphism.name
                        ),
                        Closing::new(
                            format!("Fix what {}'s hypercase reports.", by.morphism.name),
                            Claims {
                                unwritten: by.morphism.name.clone(),
                                ..Claims::default()
                            },
                        ),
                    );
                    let mut stg = self.staging(
                        c,
                        test,
                        res.fate.clone(),
                        false,
                        cf.marked_with_files(marked),
                        None,
                    );
                    t.fail(report(&header, ns, &mut stg));
                    return;
                }
                self.stopped(t, c, &header, test, &by, gap, marked, &cf, res);
                return;
            }
        };
        res.origin = Some(from.clone());

        let mut out = None;
        let mut lr = None;
        if let Some(l) = &test.morphism {
            // A morphism's hypercase records its function's one run on the
            // input, which an earlier hypercase may have made.
            let run = state.run_morphism(self, c, l, &input);
            out = Some(run.borrow().out.clone());
            lr = Some(run);
        } else if let Some(probe) = &test.probe {
            let mut said = Ok(());
            let mut p = call(|_| said = probe(&*input));
            if p.panicked {
                p.in_probe = true;
                res.fate = UpdateFate::Fault {
                    fault: probe_panics(test, &p.panic_value),
                    panicked: true,
                };
                out = Some(Rc::new(p));
            } else if let Err(why) = said {
                let fault = probe_fault(test, &why);
                if !fault.is_empty() {
                    self.stat(&test.name, |st| st.applied += 1);
                    res.fate = UpdateFate::Fault {
                        fault,
                        panicked: false,
                    };
                    self.probe_failed(t, c, &header, test, &why, marked, &cf, res);
                    return;
                }
                res.fate = UpdateFate::Skipped(why.clone());
                self.skipped(t, c, &header, test, &why, gap, marked, &cf.goldens, res);
                return;
            }
        }
        self.stat(&test.name, |st| st.applied += 1);
        res.ran = true;
        res.on_value = true;

        let out = match out {
            Some(out) => out,
            None => {
                let run = test.run.clone().expect("a suite's run");
                let tt = Rc::new(c.new_t(self, &test.name, false, true));
                Rc::new(run_t(&tt, |tt, _| run(tt, &*input)))
            }
        };
        // A run whose input can't be judged tells nothing of how the
        // hypercase fails: its committed files tell, as for a hypercase that
        // ran nothing.
        let fault = input_fault(&out);
        c.ran(&test.name, &out, fault);
        // A variant/* line of the base's marks the hypercase by how its test
        // failed, which only its run tells.
        let gap = c.mark(&test.name, if fault { None } else { Some(&*out) });
        let marked = gap.is_some();
        c.by_shared(&test.name, gap);
        let marked_with_files = cf.marked_with_files(marked);
        // What the update does with the hypercase, which a normal run tells
        // once, when a closing first needs it.
        let mut stg = self.staging(c, test, res.fate.clone(), true, marked_with_files, None);

        let mut ns = Notes::default();
        let morphism = test.morphism.as_ref().filter(|l| l.file);
        let (mut files, unjudged, mut writable) = match (morphism, &lr) {
            (Some(l), Some(lr)) => {
                // In an update, the hypercases past the morphism may have asked
                // for the verdict first, to learn whether the update writes
                // this hypercase.
                let v = state.morphism_verdict(self, c, l, lr, &input, &from);
                ns.append(&v.notes);
                (v.files.clone(), v.unjudged.clone(), v.writable)
            }
            _ => self.verdict(&self.hooks, &mut ns, c, test, &input, &from, &out, None),
        };
        if fault {
            // The input can't be judged, as the verdict's note says: the
            // hypercase has nothing to compare, and a gap that marks it
            // changes nothing.
            t.fail(report(&header, ns, &mut stg));
            if out.panicked {
                t.log(format_args!("stack of the panic:\n{}", out.stack));
            }
            // No stdout.txt or stderr.txt is checked, so the log is where
            // what the test wrote to them shows, as a clue to what the input
            // lacks.
            if let Some(tt) = &out.t {
                let st = tt.st();
                if !st.stdout.is_empty() {
                    t.log(format_args!(
                        "{} wrote to stdout:\n{}",
                        test.name,
                        trim_newline(&String::from_utf8_lossy(&st.stdout))
                    ));
                }
                if !st.stderr.is_empty() {
                    t.log(format_args!(
                        "{} wrote to stderr:\n{}",
                        test.name,
                        trim_newline(&String::from_utf8_lossy(&st.stderr))
                    ));
                }
            }
            return;
        }
        // A file morphism's hypercase includes its product. A fault of its
        // jenny leaves the product uncompared: the fault comes first.
        let (product, held) = match &lr {
            Some(lr) if morphism.is_some() => {
                let lr = lr.borrow();
                (lr.product.clone(), lr.problems.is_empty())
            }
            _ => (BTreeMap::new(), true),
        };

        // A gap on a hypercase whose test passes is closed, which its note
        // says, and no update writes the hypercase.
        let closed = marked && outcome_state(&files) == Some(archive::PASSED);
        if marked_with_files {
            // A gap marks the hypercase, which has committed files: they
            // record today's behavior, and no update writes to the hypercase, but
            // to add the framework's files of a hypercase marked before they were
            // written, when nothing else keeps an update from writing it.
            // could_write is true when nothing else does.
            let gap = gap.expect("a gap that marks the hypercase");
            let could_write = writable;
            writable = false;
            let goldens = &cf.goldens;
            let missing = lacking(goldens);
            let mut diffs = gap_diffs(&|p: &str| c.out(&test.name, p), goldens, &files, &unjudged);
            let mut product_diffs = Vec::new();
            if let Some(l) = morphism
                && held
            {
                product_diffs = gap_diffs(
                    &|p: &str| c.via(l, p),
                    &cf.product,
                    &product,
                    &BTreeSet::new(),
                );
                diffs.extend(product_diffs.iter().cloned());
            }
            // The upgrade adds the missing files the run made.
            let adds: Vec<&str> = missing
                .into_iter()
                .filter(|p| files.contains_key(*p) && !unjudged.contains(*p))
                .collect();
            if closed {
            } else if !diffs.is_empty() {
                let mut cl = Closing::advice(
                    "If the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files.",
                );
                if let Some(l) = morphism {
                    cl.advice = format!(
                        "If the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files and its product, under {} and {}.",
                        c.out_dir(&test.name),
                        c.via_dir(&l.name)
                    );
                }
                if !could_write {
                    cl = Closing::new(
                        "Fix the problems above.",
                        Claims {
                            nothing: true,
                            marked_with_files: true,
                            ..Claims::default()
                        },
                    );
                }
                // A normal run gives the hypercases past a file morphism what
                // its hypercase commits, and an update, which writes them unless
                // it writes nothing for the morphism's hypercase, what the
                // morphism makes now. They part when one outcome accepts
                // and the other doesn't, or when both accept and the
                // products differ.
                if morphism.is_some() && could_write {
                    let (was, is) = (gives_product(goldens), gives_product(&files));
                    cl.claims.past_fresh = was != is || is && !product_diffs.is_empty();
                }
                ns.add(
                    NoteKind::KnownGap,
                    format!(
                        "{} marks the hypercase: {}\nIts committed files record today's behavior, and the run now produces different ones:\n{}",
                        c.gap_at(gap),
                        quote_bytes(&gap.raw),
                        diffs.join("\n")
                    ),
                    cl,
                );
            } else if adds.is_empty() || !could_write {
            } else if self.update {
                // The upgrade, the one write an update makes to a known
                // gap: it adds the framework's files the hypercase lacks, and
                // changes nothing the hypercase has.
                writable = true;
                res.upgrade = true;
                let upgrade = adds
                    .iter()
                    .map(|p| ((*p).to_owned(), files[*p].clone()))
                    .collect();
                files = upgrade;
            } else {
                let sections: Vec<String> = adds.iter().map(|p| c.out(&test.name, p)).collect();
                ns.add(
                    NoteKind::KnownGap,
                    format!(
                        "{} marks the hypercase: {}\nIts committed files match the run, and {}.",
                        c.gap_at(gap),
                        quote_bytes(&gap.raw),
                        lacks(&sections)
                    ),
                    Closing::claims(Claims {
                        only_adds: sections,
                        ..Claims::default()
                    }),
                );
            }
        } else {
            self.compare(&mut ns, c, test, &files, &cf.goldens, &unjudged, writable);
            if let Some(l) = morphism
                && held
            {
                self.compare_product(&mut ns, c, l, &out, &product, &cf.product, writable);
            }
        }
        if !ns.is_empty() {
            stg.outcome = files.get(OUTCOME_FILE).cloned();
            t.fail(report(&header, ns, &mut stg));
            if out.panicked && !marked {
                t.log(format_args!("stack of the panic:\n{}", out.stack));
            }
        }
        res.writable = writable;
        res.files = files;
        // An update writes a known gap only to add the framework's files
        // it lacks.
        res.via = morphism.is_some() && !marked_with_files;
        res.product = product;
    }

    /// A hypercase's files, what it made and what the framework writes for it,
    /// with its outcome and its inputs file, the files left unjudged, and
    /// whether an update may write the hypercase, its gap aside. It adds what
    /// is wrong to `ns`. `from` is the hypercase's input view, `lr` the run
    /// of a file morphism's hypercase, none for any other test, and `hooks`
    /// the project's, or a bare Project's. A hypercase whose error says its
    /// input can't be judged has no files, whatever else its run did, and a
    /// note that says so, beside one for each fault of T and for the test's
    /// panic, if it had any. Go: verdict, of the runner or of its bare copy.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn verdict(
        &self,
        hooks: &Hooks,
        ns: &mut Notes,
        c: &AnInput,
        test: &Test,
        input: &Rc<dyn Any>,
        from: &Origin,
        out: &Called,
        lr: Option<&MorphismRun>,
    ) -> (BTreeMap<String, Vec<u8>>, BTreeSet<String>, bool) {
        if let Some(err) = &out.err
            && input_fault(out)
        {
            ns.add(
                NoteKind::Fault,
                format!(
                    "{} says the input can't be judged: {}",
                    test.name,
                    indent(trim_newline(&err.to_string()), "  ")
                ),
                Closing::new("Fix the input.", nothing()),
            );
            // The faults of T and the test's panic are the code's, whatever
            // the input. Its failure is its verdict on an input it can't
            // judge, which says nothing, and the files it wrote come from
            // that input, so none is checked.
            if let Some(t) = &out.t {
                for f in &t.st().faults {
                    ns.add(
                        NoteKind::Fault,
                        f.body.clone(),
                        Closing::new(f.advice.clone(), nothing()),
                    );
                }
            }
            if out.panicked {
                ns.add(
                    NoteKind::Fault,
                    format!("{} panicked too: {}", test.name, out.panic_value),
                    Closing::new("Fix the code.", nothing()),
                );
            }
            return (BTreeMap::new(), BTreeSet::new(), false);
        }
        let (mut files, mut unjudged, mut writable) =
            self.outputs(hooks, ns, c, test, &from.view, out);
        match self.outcome(hooks, ns, test, input, out, &files) {
            Some(o) => {
                files.insert(OUTCOME_FILE.to_owned(), o.format());
                if !self.judge(ns, c, test, &o, out, &mut unjudged) {
                    writable = false;
                }
            }
            None => {
                // The hypercase has no outcome, so a committed one is no orphan.
                writable = false;
                unjudged.insert(OUTCOME_FILE.to_owned());
            }
        }
        let (data, ok, fault) =
            self.map_inputs(hooks, ns, c, test, from, &files, &unjudged, out, lr);
        if ok {
            files.insert(INPUTS_FILE.to_owned(), data);
        } else {
            if fault {
                writable = false;
            }
            unjudged.insert(INPUTS_FILE.to_owned());
        }
        (files, unjudged, writable)
    }

    /// Judges a hypercase by its outcome, the test's verdict: a hypercase whose test
    /// failed or panicked fails, and no update writes it, unless a gap marks
    /// it, and a hypercase a gap marks whose test passes says its gap is closed, and
    /// no update writes it either. It returns whether an update may write the
    /// hypercase. A hypercase that fails leaves its outcome and failure unjudged: its
    /// note says what they hold. Go: judge.
    fn judge(
        &self,
        ns: &mut Notes,
        c: &AnInput,
        test: &Test,
        o: &Outcome,
        out: &Called,
        unjudged: &mut BTreeSet<String>,
    ) -> bool {
        let gap = c.mark(&test.name, Some(out));
        let state = o.state();
        let failures = out
            .t
            .as_ref()
            .map(|t| t.st().failures.clone())
            .unwrap_or_default();
        match gap {
            Some(gap) if state == archive::PASSED => {
                let mut cl = Closing::new("If the gap is closed, remove the line.", nothing());
                if c.committed(test).marked_with_files(true) {
                    cl.claims.marked_with_files = true;
                }
                ns.add(
                    NoteKind::Closed,
                    format!(
                        "{} marks the hypercase, and its test passes.",
                        c.gap_at(gap)
                    ),
                    cl,
                );
                return false;
            }
            Some(_) => return true,
            None => {}
        }
        if state == archive::PANICKED && out.in_probe {
            ns.add(
                NoteKind::Fault,
                format!("{}'s probe panicked: {}", test.name, out.panic_value),
                Closing::new("Fix the probe.", nothing()),
            );
        } else if state == archive::PANICKED {
            ns.add(
                NoteKind::Fault,
                format!("{} panicked: {}", test.name, out.panic_value),
                Closing::new("Fix the code.", nothing()),
            );
        } else if state == archive::FAILED && failures.is_empty() {
            ns.add(
                NoteKind::Fault,
                format!("{} failed, with no message.", test.name),
                Closing::new("Fix the code or the test.", nothing()),
            );
        } else if state == archive::FAILED {
            let t = out.t.as_ref().expect("a failed test's T");
            let (failure, read) = {
                let st = t.st();
                (st.failure(), st.read_any())
            };
            let mut msg = format!(
                "{} failed:\n  {}",
                test.name,
                indent(trim_newline(&String::from_utf8_lossy(&failure)), "  ")
            );
            let mut advice = "Fix the code or the test.".to_owned();
            if let Some(tr) = &c.tr
                && read
            {
                // The test read what the variant states, which the
                // perturbation gives and keeps, not the archive.
                let stated = if c.flaws.is_empty() {
                    "nothing".to_owned()
                } else {
                    and_list(&c.flaws)
                };
                msg.push_str(&format!("\n{} Here, that is {stated}.", tr.states()));
                advice = format!(
                    "Fix the code or the test, or {}'s jenny, Gives or Keeps.",
                    tr.name
                );
            }
            if let Some(g) = c.shared.get(&test.name) {
                // The base's variant/* line marks the hypercase only where it
                // fails as the base's does.
                let base = c.base.as_ref().expect("a hand-written variant's base");
                advice =
                    "Fix the code or the test, or give the variant a gap of its own.".to_owned();
                match base.failure(&test.name) {
                    Some(want) => msg.push_str(&format!(
                        "\n{} marks the hypercase where it fails with the base's failure, which is:\n  {}",
                        c.gap_at(g),
                        indent(trim_newline(&String::from_utf8_lossy(&want)), "  ")
                    )),
                    None if base.seen.borrow().faulted.contains(&test.name) => {
                        msg.push_str(&format!(
                            "\n{} marks the hypercase where it fails with the base's failure, and the base's hypercase says its input can't be judged, and commits none.",
                            c.gap_at(g)
                        ));
                        advice =
                            "Fix the base's input, or give the variant a gap of its own.".to_owned();
                    }
                    None => msg.push_str(&format!(
                        "\n{} marks the hypercase where it fails with the base's failure, and the base's hypercase has none.",
                        c.gap_at(g)
                    )),
                }
            }
            ns.add(NoteKind::Fault, msg, Closing::new(advice, nothing()));
        } else {
            return true;
        }
        unjudged.insert(OUTCOME_FILE.to_owned());
        unjudged.insert(FAILURE_FILE.to_owned());
        false
    }
}

/// A file morphism's hypercase's verdict on an input, and what the hypercase reports
/// of it. Go: morphismVerdict.
pub(crate) struct MorphismVerdict {
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    pub(crate) unjudged: BTreeSet<String>,
    pub(crate) writable: bool,
    pub(crate) notes: Notes,
}

/// What an input commits for a test's hypercase: its files, by path under
/// out/<test>/<lang>/, and a file morphism's product, by path under
/// via/<test>/<lang>/, which is empty for any other test. Go: hypercaseFiles.
pub(crate) struct HypercaseFiles {
    pub(crate) goldens: BTreeMap<String, Vec<u8>>,
    pub(crate) product: BTreeMap<String, Vec<u8>>,
}

impl HypercaseFiles {
    /// Whether a gap marks the hypercase: `marked` says whether one marks
    /// it, and the hypercase has committed files, a file morphism's product
    /// included.
    pub(crate) fn marked_with_files(&self, marked: bool) -> bool {
        marked && (!self.goldens.is_empty() || !self.product.is_empty())
    }
}

/// The state of the outcome among a hypercase's files, or none where they have
/// none, or one that isn't an outcome. Go: outcomeState, whose "" is none.
pub(crate) fn outcome_state(files: &BTreeMap<String, Vec<u8>>) -> Option<&'static str> {
    let o = parse_outcome(files.get(OUTCOME_FILE)?).ok()?;
    Some(o.state())
}

/// Whether a file morphism's hypercase's files give the hypercases past it its
/// product: its test ran and returned, passed or failed, with no error. No
/// outcome, or data that isn't one, gives none. Go: givesProduct.
pub(crate) fn gives_product(files: &BTreeMap<String, Vec<u8>>) -> bool {
    let erred = files.contains_key(ERROR_FILE);
    match outcome_state(files) {
        Some(archive::PASSED | archive::FAILED) => !erred,
        _ => false,
    }
}

/// The files of [`RAN_FILES`] that a hypercase's committed files lack, in its
/// order.
fn lacking(committed: &BTreeMap<String, Vec<u8>>) -> Vec<&'static str> {
    RAN_FILES
        .into_iter()
        .filter(|p| !committed.contains_key(*p))
        .collect()
}

/// Says, in a known gap's note, that the hypercase has none of the sections,
/// the framework's files it lacks, and which hypercases have them.
fn lacks(sections: &[String]) -> String {
    format!(
        "it has no {}, which every hypercase that ran has",
        sections.join(" or ")
    )
}

/// How the files a known gap's run made, `got`, differ from its committed
/// ones, each named by `section` of its path: its files under
/// out/<test>/<lang>/, or a file morphism's product under
/// via/<morphism>/<lang>/. A path that `unjudged` holds is left out, and
/// so is a framework file every hypercase that ran has, which the upgrade adds
/// when the hypercase lacks it. No product file is one: each is in a tree.
fn gap_diffs(
    section: &dyn Fn(&str) -> String,
    committed: &BTreeMap<String, Vec<u8>>,
    got: &BTreeMap<String, Vec<u8>>,
    unjudged: &BTreeSet<String>,
) -> Vec<String> {
    let mut diffs = Vec::new();
    for (p, data) in got {
        match committed.get(p) {
            _ if unjudged.contains(p) => {}
            None if RAN_FILES.contains(&p.as_str()) => {}
            None => diffs.push(format!("{} is new", section(p))),
            Some(g) if g != data => diffs.push(format!(
                "{} differs (-committed +got):\n{}",
                section(p),
                trim_newline(&diff::lines(g, data))
            )),
            Some(_) => {}
        }
    }
    for p in committed.keys() {
        if !got.contains_key(p) && !unjudged.contains(p) {
            diffs.push(format!("{} is no longer produced", section(p)));
        }
    }
    diffs
}

impl Runner {
    /// Finishes a hypercase whose probe said the input isn't for its test. The
    /// hypercase runs nothing: its outcome is its one file, and its other
    /// committed files are orphans, which an update leaves in place, but for
    /// a failure file, which an update that writes the outcome removes. Go:
    /// skipped.
    #[allow(clippy::too_many_arguments)]
    fn skipped(
        &self,
        t: &mut HypercaseRun<'_>,
        c: &AnInput,
        header: &str,
        test: &Test,
        why: &str,
        gap: Option<&Gap>,
        marked: bool,
        goldens: &BTreeMap<String, Vec<u8>>,
        res: &mut HypercaseResult,
    ) {
        let mut ns = Notes::default();
        let marked_with_files = marked && !goldens.is_empty();
        if let Some(g) = gap {
            ns.add(
                NoteKind::Gap,
                format!(
                    "{} marks the hypercase, and {}'s probe says the input isn't for it: {why}",
                    c.gap_at(g),
                    test.name
                ),
                Closing::advice("Remove the line, or fix the probe."),
            );
        }
        let o = skipped_outcome(why);
        self.ran_nothing(&mut ns, c, test, &o, marked_with_files, goldens, res);
        for p in goldens.keys() {
            if p == FAILURE_FILE && !marked_with_files {
                if !self.update {
                    let out = c.out(&test.name, p);
                    ns.add_file(
                        NoteKind::Orphan,
                        out.clone(),
                        format!(
                            "{out} records a failure, and {}'s probe says the input isn't for it: {why}",
                            test.name
                        ),
                        Closing::claims(Claims {
                            removes: out,
                            ..Claims::default()
                        }),
                    );
                }
            } else if p != OUTCOME_FILE {
                let out = c.out(&test.name, p);
                ns.add_file(
                    NoteKind::Orphan,
                    out.clone(),
                    format!(
                        "{out} is recorded, and {}'s probe says the input isn't for it: {why}",
                        test.name
                    ),
                    Closing::new(
                        "If the suite should run on the input, fix the probe. If not, delete the file by hand;",
                        Claims {
                            leaves: out,
                            ..Claims::default()
                        },
                    ),
                );
            }
        }
        if !ns.is_empty() {
            let mut stg = self.staging(
                c,
                test,
                res.fate.clone(),
                false,
                marked_with_files,
                Some(o.format()),
            );
            t.fail(report(header, ns, &mut stg));
            return;
        }
        t.skip(format_args!(
            "{}: {}'s probe says the input isn't for it: {why}",
            c.name, test.name
        ));
    }

    /// Finishes a hypercase whose probe said the input isn't for its test with
    /// no reason, or with one an outcome can't hold. The hypercase has no
    /// outcome, and an update writes nothing for it. When the update does
    /// otherwise with the hypercase, as it may past a file morphism, or on a
    /// perturbation's variant whose committed inputs give another input view
    /// than the one the perturbation makes, where the probe reads another
    /// value, a normal run says so of the hypercase's committed files too. Go:
    /// probeFailed.
    #[allow(clippy::too_many_arguments)]
    fn probe_failed(
        &self,
        t: &mut HypercaseRun<'_>,
        c: &AnInput,
        header: &str,
        test: &Test,
        why: &str,
        marked: bool,
        cf: &HypercaseFiles,
        res: &HypercaseResult,
    ) {
        let mut stg = self.staging(
            c,
            test,
            res.fate.clone(),
            false,
            cf.marked_with_files(marked),
            None,
        );
        let mut ns = Notes::default();
        if why.trim().is_empty() {
            ns.add(
                NoteKind::ProbeFault,
                format!(
                    "{}'s probe said the input isn't for it, and gave no reason.",
                    test.name
                ),
                Closing::advice("Fix the probe: when it says no, it says why."),
            );
        } else {
            let err = Detail::parse(why).expect_err("a reason probe_fault refused");
            ns.add(
                NoteKind::ProbeFault,
                format!(
                    "{}'s probe said the input isn't for it, with a reason an outcome can't hold: {}.",
                    test.name,
                    err
                ),
                Closing::new("Fix the probe.", nothing()),
            );
        }
        if !self.update && stg.differs() {
            for p in cf.goldens.keys() {
                if p != OUTCOME_FILE {
                    let out = c.out(&test.name, p);
                    ns.add_file(
                        NoteKind::Orphan,
                        out.clone(),
                        format!("{out} is recorded, and {}.", res.fate.fault()),
                        Closing::claims(Claims {
                            nothing: true,
                            leaves: out,
                            ..Claims::default()
                        }),
                    );
                }
            }
        }
        t.fail(report(header, ns, &mut stg));
    }

    /// Finishes a hypercase before which the input stopped, at a morphism on
    /// its path that has no product for the input, in this run or as the
    /// archive commits it. The hypercase runs nothing: its outcome is its one
    /// file, and its other committed files are orphans, which an update
    /// leaves in place, but for a failure file, which an update that writes
    /// the outcome removes. A file morphism before which the input
    /// stopped has no product, so its owner's update removes the committed
    /// one, which other hypercases read. Go: stopped, whose cases of a morphism
    /// that returned neither a product nor an error, skipped, misused T or
    /// ended through a runtime.Goexit that T didn't make have no
    /// counterpart.
    #[allow(clippy::too_many_arguments)]
    fn stopped(
        &self,
        t: &mut HypercaseRun<'_>,
        c: &AnInput,
        header: &str,
        test: &Test,
        b: &Stoppage,
        gap: Option<&Gap>,
        marked: bool,
        cf: &HypercaseFiles,
        res: &mut HypercaseResult,
    ) {
        let mut ns = Notes::default();
        let why = b.why(test);
        let goldens = &cf.goldens;
        if let Some(g) = gap {
            ns.add(
                NoteKind::Gap,
                format!(
                    "{} marks the hypercase, and {why}, so the hypercase runs nothing.",
                    c.gap_at(g)
                ),
                Closing::advice(format!(
                    "Remove the line, or fix the morphism or {}.",
                    c.inputs_at()
                )),
            );
        }
        let marked_with_files = cf.marked_with_files(marked);
        let o = stopped_outcome(&b.failed);
        self.ran_nothing(&mut ns, c, test, &o, marked_with_files, goldens, res);
        for p in goldens.keys() {
            if p == FAILURE_FILE && !marked_with_files {
                if !self.update {
                    let out = c.out(&test.name, p);
                    ns.add_file(
                        NoteKind::Orphan,
                        out.clone(),
                        format!("{out} records a failure, and {why}."),
                        Closing::claims(Claims {
                            removes: out,
                            ..Claims::default()
                        }),
                    );
                }
            } else if p != OUTCOME_FILE {
                let out = c.out(&test.name, p);
                ns.add_file(
                    NoteKind::Orphan,
                    out.clone(),
                    format!("{out} is recorded, and {why}."),
                    Closing::new(
                        format!(
                            "If the hypercase should run, fix the morphism or {}. If not, delete the file by hand;",
                            c.inputs_at()
                        ),
                        Claims {
                            leaves: out,
                            ..Claims::default()
                        },
                    ),
                );
            }
        }
        if let Some(l) = test.morphism.as_ref().filter(|l| l.file)
            && !marked_with_files
        {
            res.via = true;
            if !self.update {
                for p in cf.product.keys() {
                    let at = c.via(l, p);
                    ns.add_file(
                        NoteKind::ProductOrphan,
                        at.clone(),
                        format!(
                            "{at} is recorded, and {why}, so {} has no product in this run.",
                            test.name
                        ),
                        Closing::claims(Claims {
                            removes: at,
                            ..Claims::default()
                        }),
                    );
                }
            }
        }
        if !ns.is_empty() {
            let mut stg = self.staging(
                c,
                test,
                res.fate.clone(),
                false,
                marked_with_files,
                Some(o.format()),
            );
            t.fail(report(header, ns, &mut stg));
            return;
        }
        if b.missing {
            t.skip(format_args!(
                "{}: the input stopped at {}, on {}'s path, where {} holds no {}, the morphism's outcome, which the hypercases past it read in a normal run.",
                c.name,
                b.morphism.name,
                test.name,
                self.rel(&c.path),
                b.outcome
            ));
        } else if !b.outcome.is_empty() && b.failed != b.morphism.name {
            t.skip(format_args!(
                "{}: the morphism {}, on {}'s path, has the committed outcome {}, in {}, {}, which records that the input stopped at {}.",
                c.name,
                b.morphism.name,
                test.name,
                quote_bytes(&b.committed),
                self.rel(&c.path),
                b.outcome,
                b.failed
            ));
        } else if !b.erred.is_empty() {
            t.skip(format_args!(
                "{}: the input stopped at {}, on {}'s path, where {}, {}, records the morphism's error.",
                c.name,
                b.morphism.name,
                test.name,
                self.rel(&c.path),
                b.erred
            ));
        } else if !b.outcome.is_empty() {
            t.skip(format_args!(
                "{}: the input stopped at {}, on {}'s path, where {}, {}, records the morphism's outcome as {}.",
                c.name,
                b.morphism.name,
                test.name,
                self.rel(&c.path),
                b.outcome,
                quote_bytes(&b.committed)
            ));
        } else if let Some(out) = self.stopped_run(c, b)
            && out.fatal
        {
            t.skip(format_args!(
                "{}: the input stopped at {}, on {}'s path, where the morphism has no product for the input: its run ended before it returned.",
                c.name, b.failed, test.name
            ));
        } else if let Some(out) = self.stopped_run(c, b)
            && out.panicked
        {
            t.skip(format_args!(
                "{}: the input stopped at {}, on {}'s path, where the morphism panicked on the input.",
                c.name, b.failed, test.name
            ));
        } else if let Some(out) = self.stopped_run(c, b)
            && input_fault(&out)
        {
            t.skip(format_args!(
                "{}: the input stopped at {}, on {}'s path, where the morphism says the input can't be judged, so it has no product for the input.",
                c.name, b.failed, test.name
            ));
        } else if !self.update
            && c.a
                .archive()
                .section(&c.out_name(&b.failed, ERROR_FILE))
                .is_some()
        {
            // An update's archive may be another package's to write, in its
            // own update, which the workspace's test command runs at once:
            // only a normal run reads what it commits.
            t.skip(format_args!(
                "{}: the input stopped at {}, on {}'s path, where the morphism returned an error, so it has no product for the input, and {}, {}, records the error.",
                c.name,
                b.failed,
                test.name,
                self.rel(&c.path),
                c.out(&b.failed, ERROR_FILE)
            ));
        } else {
            t.skip(format_args!(
                "{}: the input stopped at {}, on {}'s path, where the morphism returned an error, so it has no product for the input.",
                c.name, b.failed, test.name
            ));
        }
    }

    /// The run of the morphism where the input stopped before a hypercase, in
    /// the hypercase's staging. Go: c.state.runs[b.morphism].out.
    fn stopped_run(&self, c: &AnInput, b: &Stoppage) -> Option<Rc<Called>> {
        let state = c.state();
        let runs = state.runs.borrow();
        let out = runs.get(&key(&b.morphism))?.borrow().out.clone();
        Some(out)
    }
}

impl Stoppage {
    /// Says, in a message about a hypercase, where the input stopped before it,
    /// and why. Where a file morphism's committed outcome says the input
    /// stopped at another morphism, it says that the outcome records so,
    /// naming the morphism the hypercase's outcome names, which nothing checks
    /// against the path (#100).
    pub(crate) fn why(&self, test: &Test) -> String {
        if self.missing {
            return format!(
                "the input stopped at {}, on {}'s path, where the morphism has no committed outcome, {}, which a normal run reads",
                self.morphism.name, test.name, self.outcome
            );
        }
        if !self.outcome.is_empty() && self.failed != self.morphism.name {
            return format!(
                "the morphism {}, on {}'s path, has the committed outcome {}, in {}, which records that the input stopped at {}",
                self.morphism.name,
                test.name,
                quote_bytes(&self.committed),
                self.outcome,
                self.failed
            );
        }
        if !self.erred.is_empty() {
            return format!(
                "the input stopped at {}, on {}'s path, where the morphism has a committed error, {}, which a normal run reads",
                self.morphism.name, test.name, self.erred
            );
        }
        if !self.outcome.is_empty() {
            return format!(
                "the input stopped at {}, on {}'s path, where the morphism has the committed outcome {}, in {}",
                self.morphism.name,
                test.name,
                quote_bytes(&self.committed),
                self.outcome
            );
        }
        format!(
            "the input stopped at {}, on {}'s path, where the morphism has no product for it",
            self.failed, test.name
        )
    }
}

impl Runner {
    /// Records the outcome of a hypercase that ran nothing, its one file: a
    /// normal run compares it with its golden, and an update writes it. A
    /// known gap, a hypercase a gap marks that has committed files, keeps
    /// them as they are: its gap fails it already, and since the run made
    /// none of its files but the outcome, the upgrade that adds a missing
    /// outcome to a known gap whose files match the run's doesn't apply.
    /// Go: ranNothing.
    #[allow(clippy::too_many_arguments)]
    fn ran_nothing(
        &self,
        ns: &mut Notes,
        c: &AnInput,
        test: &Test,
        o: &Outcome,
        marked_with_files: bool,
        goldens: &BTreeMap<String, Vec<u8>>,
        res: &mut HypercaseResult,
    ) {
        let data = o.format();
        res.ran = true;
        res.writable = true;
        res.files = BTreeMap::from([(OUTCOME_FILE.to_owned(), data.clone())]);
        if marked_with_files {
            res.writable = false;
            return;
        }
        if self.update {
            return;
        }
        let out = c.out(&test.name, OUTCOME_FILE);
        match goldens.get(OUTCOME_FILE) {
            None => ns.add_file(
                NoteKind::Outcome,
                out.clone(),
                format!("{out} has no golden."),
                Closing::claims(Claims {
                    writes: out,
                    ..Claims::default()
                }),
            ),
            Some(g) if *g != data => ns.add_file(
                NoteKind::Outcome,
                out.clone(),
                format!(
                    "{out} differs (-golden +got):\n{}",
                    trim_newline(&diff::lines(g, &data))
                ),
                Closing::advice(format!(
                    "If the change is intended, run {} and read the diff before committing.",
                    self.update_cmd()
                )),
            ),
            Some(_) => {}
        }
    }

    /// A hypercase's outcome, from what its run did, which its test's
    /// classifier, if any, refines: panicked, or the test's verdict, passed
    /// or failed, with the codes of the error it wrote and the flaws its
    /// input states that it read. It reports a misuse of T, a code, a classifier or a detail
    /// that fails, and a morphism whose run ended through fail_now; the
    /// hypercase then has no outcome, and an update writes nothing for it. Each
    /// fails the hypercase whether or not a gap marks it: the gap marks
    /// the test's verdict, and such a hypercase has none. The test's panic and
    /// its failure, if it panicked or failed, are then reported too, which
    /// no other note shows. Go: outcome, whose report of a morphism that
    /// returned neither a product nor an error, and of a runtime.Goexit
    /// that T didn't make, have no counterpart.
    fn outcome(
        &self,
        hooks: &Hooks,
        ns: &mut Notes,
        test: &Test,
        input: &Rc<dyn Any>,
        out: &Called,
        files: &BTreeMap<String, Vec<u8>>,
    ) -> Option<Outcome> {
        // A note covers the test's failure.
        let mut quoted = false;
        let o = self.outcome_of(hooks, ns, test, input, out, files, &mut quoted);
        if let Some(t) = &out.t
            && o.is_none()
            && !quoted
        {
            let st = t.st();
            if st.failed && st.failures.is_empty() {
                ns.add(
                    NoteKind::Fault,
                    format!("{} failed too, with no message.", test.name),
                    Closing::new("Fix the code or the test.", nothing()),
                );
            } else if st.failed {
                ns.add(
                    NoteKind::Fault,
                    format!(
                        "{} failed too:\n  {}",
                        test.name,
                        indent(trim_newline(&String::from_utf8_lossy(&st.failure())), "  ")
                    ),
                    Closing::new("Fix the code or the test.", nothing()),
                );
            }
        }
        o
    }

    /// The outcome itself, with what [`Runner::outcome`] reports but the
    /// test's failure, unless `quoted` comes back set: a note covers it.
    #[allow(clippy::too_many_arguments)]
    fn outcome_of(
        &self,
        hooks: &Hooks,
        ns: &mut Notes,
        test: &Test,
        input: &Rc<dyn Any>,
        out: &Called,
        files: &BTreeMap<String, Vec<u8>>,
        quoted: &mut bool,
    ) -> Option<Outcome> {
        let mut reads = BTreeSet::new();
        let mut failed = false;
        if let Some(t) = &out.t {
            let st = t.st();
            for f in &st.faults {
                ns.add(
                    NoteKind::Fault,
                    f.body.clone(),
                    Closing::new(f.advice.clone(), nothing()),
                );
            }
            if !st.faults.is_empty() {
                if out.panicked {
                    ns.add(
                        NoteKind::Fault,
                        format!("{} panicked too: {}", test.name, out.panic_value),
                        Closing::new("Fix the code.", nothing()),
                    );
                }
                return None;
            }
            reads = t.read(&st);
            failed = st.failed;
        }
        if out.panicked {
            return Some(Outcome::Panicked { reads });
        }
        if out.fatal {
            // Only a morphism's: a suite's test that ends through fail_now
            // failed.
            if test.morphism.is_some() {
                let mut msg = format!(
                    "{} ended its run through FailNow, as t.Fatal does, so it returned no product and no error.",
                    test.name
                );
                if let Some(t) = &out.t {
                    let st = t.st();
                    if !st.failures.is_empty() {
                        msg.push_str(&format!(
                            " It failed:\n  {}",
                            indent(trim_newline(&String::from_utf8_lossy(&st.failure())), "  ")
                        ));
                    }
                }
                *quoted = true;
                ns.add(
                    NoteKind::Fault,
                    msg,
                    Closing::new(
                        "Fix the morphism: it returns its product, or an error that says why the input has none.",
                        nothing(),
                    ),
                );
                return None;
            }
        }
        let codes = match &out.err {
            Some(err) => self.error_codes(hooks, ns, test, &**err)?,
            None => BTreeSet::new(),
        };
        let outcome = |detail| {
            if failed {
                Outcome::Failed {
                    detail,
                    codes: codes.clone(),
                    reads: reads.clone(),
                }
            } else {
                Outcome::Passed {
                    detail,
                    codes: codes.clone(),
                    reads: reads.clone(),
                }
            }
        };
        let Some(cl) = &test.classifier else {
            return Some(outcome(None));
        };
        let mut got = Ok(None);
        let p = call(|_| {
            got = (cl.classify)(&**input, &RunResult::new(files, out.err.clone(), failed))
        });
        if p.panicked {
            ns.add(
                NoteKind::Fault,
                format!(
                    "{}'s classifier {} panicked: {}",
                    test.name, cl.name, p.panic_value
                ),
                Closing::new("Fix the classifier.", nothing()),
            );
            return None;
        }
        let detail = match got {
            Err(err) => {
                ns.add(
                    NoteKind::Fault,
                    format!("{}'s classifier {} failed: {err}", test.name, cl.name),
                    Closing::new("Fix the classifier.", nothing()),
                );
                return None;
            }
            Ok(None) => None,
            Ok(Some(d)) if d.is_empty() => None,
            Ok(Some(d)) => match Detail::parse(&d) {
                Ok(d) => Some(d),
                Err(err) => {
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "{}'s classifier {} gave a detail an outcome can't hold: {}.",
                            test.name, cl.name, err
                        ),
                        Closing::new("Fix the classifier.", nothing()),
                    );
                    return None;
                }
            },
        };
        Some(outcome(detail))
    }

    /// An error's codes, through the project's Codes: sorted, each once. It
    /// reports a Codes that panics, or gives a code an outcome can't hold.
    /// Go: errorCodes.
    fn error_codes(
        &self,
        hooks: &Hooks,
        ns: &mut Notes,
        test: &Test,
        err: &(dyn std::error::Error + 'static),
    ) -> Option<BTreeSet<Code>> {
        let Some(codes_of) = &hooks.codes else {
            return Some(BTreeSet::new());
        };
        let mut codes = Vec::new();
        let p = call(|_| codes = codes_of(err));
        if p.panicked {
            ns.add(
                NoteKind::Fault,
                format!(
                    "The project's Codes panicked on {}'s error: {}",
                    test.name, p.panic_value
                ),
                Closing::new("Fix Codes.", nothing()),
            );
            return None;
        }
        let mut set = BTreeSet::new();
        for code in &codes {
            match Code::parse(code) {
                Ok(code) => {
                    set.insert(code);
                }
                Err(err) => {
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "The project's Codes gave {}'s error a code an outcome can't hold: {}.",
                            test.name, err
                        ),
                        Closing::new("Fix Codes.", nothing()),
                    );
                    return None;
                }
            }
        }
        Some(set)
    }

    /// Collects a hypercase's files: what its function returned, and what the
    /// framework writes for it. It reports outputs whose shape is wrong or
    /// that no declaration matches, which are left unjudged, and whether an
    /// update may write the hypercase. `view` is the hypercase's input view, which a
    /// renderer of the error reads. Go: outputs.
    fn outputs(
        &self,
        hooks: &Hooks,
        ns: &mut Notes,
        c: &AnInput,
        test: &Test,
        view: &crate::archive::View,
        out: &Called,
    ) -> (BTreeMap<String, Vec<u8>>, BTreeSet<String>, bool) {
        let mut files = BTreeMap::new();
        let mut unjudged = BTreeSet::new();
        let mut writable = true;
        if let Some(t) = &out.t {
            let st = t.st();
            for f in &st.files {
                if !valid_path(&f.path) || f.path == "." {
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "The test wrote a file at {}, which is not a valid slash path under {}.",
                            quote(&f.path),
                            c.out_dir(&test.name)
                        ),
                        Closing::new("Fix the test.", nothing()),
                    );
                    writable = false;
                } else if FRAMEWORK_FILES.contains(&f.path.as_str()) {
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "The test wrote a file at {}, a name the framework owns under {}.",
                            f.path,
                            c.out_dir(&test.name)
                        ),
                        Closing::new("Rename the file.", nothing()),
                    );
                    writable = false;
                } else if f
                    .path
                    .strip_prefix(VIA)
                    .is_some_and(|rest| rest.starts_with('/'))
                {
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "The test wrote a file at {}, under via/, where an inputs file names a file morphism's product.",
                            f.path
                        ),
                        Closing::new("Write the file outside via/.", nothing()),
                    );
                    writable = false;
                } else if files.contains_key(&f.path) {
                    ns.add(
                        NoteKind::Fault,
                        format!("The test wrote two files at {}.", f.path),
                        Closing::new("Fix the test.", nothing()),
                    );
                    writable = false;
                } else {
                    files.insert(f.path.clone(), f.data.clone());
                }
            }
            if !st.stdout.is_empty() {
                files.insert(STDOUT_FILE.to_owned(), st.stdout.clone());
            }
            if !st.stderr.is_empty() {
                files.insert(STDERR_FILE.to_owned(), st.stderr.clone());
            }
            if st.failed {
                files.insert(FAILURE_FILE.to_owned(), st.failure());
            }
        }
        if out.panicked {
            files.insert(ERROR_FILE.to_owned(), panic_error(out));
        } else if let Some(err) = &out.err {
            let (data, ok) = self.render(hooks, ns, test, view, &**err);
            files.insert(ERROR_FILE.to_owned(), data);
            if !ok {
                writable = false;
                unjudged.insert(ERROR_FILE.to_owned());
            }
        }
        // Every hypercase that ran has the files of RAN_FILES, and a failed one
        // its failure.
        let mut names: Vec<String> = RAN_FILES
            .iter()
            .chain([&FAILURE_FILE])
            .map(|p| c.out(&test.name, p))
            .collect();
        names.extend(files.keys().map(|p| c.out(&test.name, p)));
        for p in archive::conflicts(&names)
            .into_iter()
            .chain(archive::unpackable(&names))
        {
            ns.add(
                NoteKind::Fault,
                format!("{} can't be written: {}.", p.section, p.msg),
                Closing::new("Fix the code.", nothing()),
            );
            writable = false;
        }
        for p in files.keys() {
            if unjudged.contains(p) || p == FAILURE_FILE {
                continue;
            }
            let hit = test.declared(p);
            match hit.len() {
                0 => {
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "{}{} is not declared.",
                            c.out(&test.name, p),
                            holds_words(p)
                        ),
                        Closing::new(
                            format!(
                                "Declare it in {}'s Outputs, with a description, or fix the code.",
                                test.name
                            ),
                            nothing(),
                        ),
                    );
                    writable = false;
                    unjudged.insert(p.clone());
                }
                1 => {}
                _ => {
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "{} matches two of {}'s output declarations, {} and {}.",
                            c.out(&test.name, p),
                            test.name,
                            hit[0],
                            hit[1]
                        ),
                        Closing::new(
                            "Change the patterns so that one declaration matches each file.",
                            nothing(),
                        ),
                    );
                    writable = false;
                    unjudged.insert(p.clone());
                }
            }
        }
        (files, unjudged, writable)
    }

    /// Renders an error a test's function returned, for error.txt:
    /// through the project's RenderError, which receives the hypercase's input
    /// view, or as the error's text. It reports a RenderError that panics,
    /// or whose bytes don't end with a newline. Go: render.
    fn render(
        &self,
        hooks: &Hooks,
        ns: &mut Notes,
        test: &Test,
        view: &crate::archive::View,
        err: &(dyn std::error::Error + 'static),
    ) -> (Vec<u8>, bool) {
        let Some(render) = &hooks.render_error else {
            return (format!("{err}\n").into_bytes(), true);
        };
        let mut data = Vec::new();
        let p = call(|_| data = render(view, err));
        if p.panicked {
            ns.add(
                NoteKind::Fault,
                format!(
                    "The project's RenderError panicked on {}'s error: {}",
                    test.name, p.panic_value
                ),
                Closing::new("Fix RenderError.", nothing()),
            );
            return (Vec::new(), false);
        }
        if !data.ends_with(b"\n") {
            ns.add(
                NoteKind::Fault,
                format!(
                    "The project's RenderError returned {} for {}'s error, which doesn't end with a newline.",
                    quote_bytes(&data),
                    test.name
                ),
                Closing::new(
                    "Its output must end with a newline: fix RenderError.",
                    nothing(),
                ),
            );
            return (Vec::new(), false);
        }
        (data, true)
    }
}

/// What a file the framework writes holds. Go: holds.
fn holds_words(p: &str) -> &'static str {
    match p {
        ERROR_FILE => ", which holds the error the test wrote,",
        STDOUT_FILE => ", which holds what the run wrote to stdout,",
        STDERR_FILE => ", which holds what the run wrote to stderr,",
        _ => "",
    }
}

impl Runner {
    /// Compares a hypercase's files with its goldens, and reports orphans. In a
    /// hypercase no update writes, a file with no golden isn't reported, and one
    /// that differs says the hypercase's problems come first. Go: compare.
    #[allow(clippy::too_many_arguments)]
    fn compare(
        &self,
        ns: &mut Notes,
        c: &AnInput,
        test: &Test,
        files: &BTreeMap<String, Vec<u8>>,
        goldens: &BTreeMap<String, Vec<u8>>,
        unjudged: &BTreeSet<String>,
        writable: bool,
    ) {
        if !self.update {
            for (p, data) in files {
                if !unjudged.contains(p) {
                    let kind = if p == OUTCOME_FILE {
                        NoteKind::Outcome
                    } else {
                        NoteKind::File
                    };
                    self.compare_file(
                        ns,
                        kind,
                        &c.out(&test.name, p),
                        goldens.get(p).map(Vec::as_slice),
                        data,
                        writable,
                    );
                }
            }
        }
        for p in goldens.keys() {
            if files.contains_key(p) || unjudged.contains(p) {
                continue;
            }
            let what = match p.as_str() {
                ERROR_FILE => "records an error, but the run has none",
                STDOUT_FILE => "records output, but the run wrote nothing to stdout",
                STDERR_FILE => "records output, but the run wrote nothing to stderr",
                FAILURE_FILE => {
                    // A failure file is the verdict's, as the outcome is, so
                    // an update that writes the hypercase removes it.
                    if self.update {
                        continue;
                    }
                    let out = c.out(&test.name, p);
                    let mut cl = Closing::claims(Claims {
                        removes: out.clone(),
                        ..Claims::default()
                    });
                    if !writable {
                        cl = Closing::new("Fix the problems above first.", nothing());
                    }
                    ns.add_file(
                        NoteKind::Orphan,
                        out.clone(),
                        format!("{out} records a failure, and the test reported none."),
                        cl,
                    );
                    continue;
                }
                _ => "is an output the run no longer produces",
            };
            let out = c.out(&test.name, p);
            ns.add_file(
                NoteKind::Orphan,
                out.clone(),
                format!("{out} {what}."),
                Closing::new(
                    "If the run should still write it, fix the code. If not, delete the file by hand;",
                    Claims {
                        leaves: out,
                        ..Claims::default()
                    },
                ),
            );
        }
    }

    /// Compares one file a hypercase made with its golden, in a normal run, as a
    /// note of the given kind: `name` is its section, and `golden` what the
    /// hypercase commits, if it commits it. In a hypercase no update writes, a file
    /// with no golden isn't one to write, so it isn't reported, and one
    /// that differs says the hypercase's problems come first. Go: compareFile.
    fn compare_file(
        &self,
        ns: &mut Notes,
        kind: NoteKind,
        name: &str,
        golden: Option<&[u8]>,
        got: &[u8],
        writable: bool,
    ) {
        match golden {
            None if !writable => {}
            None => ns.add_file(
                kind,
                name,
                format!("{name} has no golden."),
                Closing::claims(Claims {
                    writes: name.to_owned(),
                    ..Claims::default()
                }),
            ),
            Some(g) if g != got && !writable => ns.add_file(
                kind,
                name,
                format!(
                    "{name} differs (-golden +got):\n{}",
                    trim_newline(&diff::lines(g, got))
                ),
                Closing::new("Fix the problems above first.", nothing()),
            ),
            Some(g) if g != got => ns.add_file(
                kind,
                name,
                format!(
                    "{name} differs (-golden +got):\n{}",
                    trim_newline(&diff::lines(g, got))
                ),
                Closing::advice(format!(
                    "If the change is intended, run {} and read the diff before committing.",
                    self.update_cmd()
                )),
            ),
            Some(_) => {}
        }
    }

    /// Compares a file morphism's product with the one the input commits,
    /// under via/<morphism>/<lang>/, in a normal run, as compare does a
    /// hypercase's files with its goldens. An update that writes the morphism's
    /// hypercase replaces the committed product whole, so a committed file the
    /// morphism doesn't make is no orphan: the update removes it. Go:
    /// compareProduct.
    #[allow(clippy::too_many_arguments)]
    fn compare_product(
        &self,
        ns: &mut Notes,
        c: &AnInput,
        l: &RegisteredMorphism,
        out: &Called,
        product: &BTreeMap<String, Vec<u8>>,
        committed: &BTreeMap<String, Vec<u8>>,
        writable: bool,
    ) {
        if self.update {
            return;
        }
        for (p, data) in product {
            self.compare_file(
                ns,
                NoteKind::File,
                &c.via(l, p),
                committed.get(p).map(Vec::as_slice),
                data,
                writable,
            );
        }
        let failed = out.none();
        for p in committed.keys() {
            if product.contains_key(p) {
                continue;
            }
            let at = c.via(l, p);
            let mut should = format!("If it should, fix {}'s jenny.", l.name);
            if failed {
                should = format!(
                    "If it should make one, fix {} or {}.",
                    l.name,
                    c.inputs_at()
                );
            }
            let mut cl = Closing::new(
                format!("{should} If not,"),
                Claims {
                    removes: at.clone(),
                    ..Claims::default()
                },
            );
            if !writable {
                cl = Closing::new(
                    format!("{should} If not, fix the problems above first."),
                    nothing(),
                );
            }
            if failed {
                ns.add_file(
                    NoteKind::ProductOrphan,
                    at.clone(),
                    format!(
                        "{at} is recorded, and {} has no product for the input in this run.",
                        l.name
                    ),
                    cl,
                );
                continue;
            }
            ns.add_file(
                NoteKind::ProductOrphan,
                at.clone(),
                format!(
                    "{at} is a file of {}'s committed product, which this run of {} doesn't make.",
                    l.name, l.name
                ),
                cl,
            );
        }
    }

    /// Fails each suite that applies to no input: one whose corpora hold no
    /// archive whose hypercases run, or whose probe said no to every input. The
    /// verdict needs every one of the suite's hypercases to have run, so under a
    /// filter that leaves some out, it isn't given. A morphism's test that
    /// no archive reaches is no failure: a morphism is declared with its
    /// type, often before the type's first archive. Go: appliesToNoInput.
    fn applies_to_no_input(&self, t: &mut NodeRun<'_>) {
        let stats = self.stats.lock().expect("the counts");
        for c in &self.tests {
            if c.morphism.is_some() {
                continue;
            }
            let st = stats[&c.name];
            let corpora = self
                .corpora
                .get(&c.name)
                .map(Vec::as_slice)
                .unwrap_or_default();
            if st.ran < st.total || st.applied > 0 {
            } else if st.total == 0 {
                let dirs: Vec<String> = corpora
                    .iter()
                    .map(|d| format!("{}/", self.root.corpus(d)))
                    .collect();
                let what = if dirs.len() > 1 {
                    format!("its corpora, {}, hold", and_list(&dirs))
                } else {
                    format!("its corpus, {}, holds", and_list(&dirs))
                };
                t.error(format_args!(
                    "the suite {} applies to no input: {what} no archive whose hypercases run.\nA suite that applies to no input checks nothing. Add an input it applies to.",
                    c.name
                ));
            } else {
                t.error(format_args!(
                    "the suite {} applies to no input: its probe says no to every input of {}.\nA suite that applies to no input checks nothing. Add an input it applies to, or fix the probe.",
                    c.name,
                    and_list(corpora)
                ));
            }
        }
    }
}

/// Items, as a list in prose: "a", "a and b", "a, b and c". Go: andList.
pub(crate) fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// `s` with `prefix` after each newline. Go: indent.
pub(crate) fn indent(s: &str, prefix: &str) -> String {
    s.replace('\n', &format!("\n{prefix}"))
}

/// An archive's problems, one to an indented line. Go: problemList.
pub(crate) fn problem_list(ps: &[archive::Problem]) -> String {
    ps.iter()
        .map(|p| format!("  {p}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// An archive's problems, one to a line. Go: problemLines.
pub(crate) fn problem_lines(ps: &[archive::Problem]) -> String {
    ps.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use std::fmt;

    use super::*;

    /// A test target's name is its binary's file name, less the hash Cargo
    /// adds to a test target's binary, and the whole file name of a binary
    /// target's binary, or of one whose last `-` comes before anything but
    /// 16 lowercase hex digits.
    #[test]
    fn test_target_of() {
        for (exe, want) in [
            (
                "/w/target/debug/deps/corpus_test-0123456789abcdef",
                "corpus_test",
            ),
            (
                "/w/target/debug/deps/my_corpus-9f9ed85d6cd86922",
                "my_corpus",
            ),
            (
                "/w/target/debug/hypercase-selftest-child",
                "hypercase-selftest-child",
            ),
            ("/w/target/debug/step10-throwaway", "step10-throwaway"),
            (
                "/w/target/debug/deps/x-0123456789ABCDEF",
                "x-0123456789ABCDEF",
            ),
            (
                "/w/target/debug/deps/x-0123456789abcde",
                "x-0123456789abcde",
            ),
            (
                "/w/target/debug/deps/x-0123456789abcdefa",
                "x-0123456789abcdefa",
            ),
            ("/w/second_target", "second_target"),
        ] {
            assert_eq!(target_of(exe), want, "the target of {exe}");
        }
    }
    use crate::archive::{Name, View};
    use crate::suite::Suite;

    /// An error whose text leaves out the error it wraps, as a Rust error's
    /// `Display` does by convention, and which `source` gives.
    #[derive(Debug)]
    struct Reading(std::io::Error);

    impl fmt::Display for Reading {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("reading sheet/A1")
        }
    }

    impl std::error::Error for Reading {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    /// An error whose text leaves out the error it wraps, which `source`
    /// gives: any error, as Go's fmt.Errorf wraps one with %w.
    #[derive(Debug)]
    struct Around(crate::Error);

    impl fmt::Display for Around {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("reading the view")
        }
    }

    impl std::error::Error for Around {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&*self.0)
        }
    }

    /// An input fault is found where Go's errors.As finds Go's: the error
    /// itself, one it wraps through `source`, and one inside jenny's error,
    /// where a file morphism's generator returned it. An error with none in
    /// its tree is no input fault.
    #[test]
    fn input_fault_is_found_as_errors_as_finds_it() {
        let fault = || InputFault {
            err: "the view has no sheet/ tree".into(),
        };
        let cases: Vec<(crate::Error, bool)> = vec![
            (fault().into(), true),
            (Box::new(Around(fault().into())), true),
            (Box::new(Around(Box::new(Around(fault().into())))), true),
            (
                jenny::Error::wrap("sheet: generating", jenny::Error::typed(fault())).into(),
                true,
            ),
            (Box::new(Around(jenny::Error::typed(fault()).into())), true),
            ("A1: cycle".into(), false),
            (
                Box::new(Reading(std::io::Error::other("permission denied"))),
                false,
            ),
            (jenny::Error::new("sheet: generating").into(), false),
        ];
        for (err, want) in cases {
            let text = err.to_string();
            let out = Called {
                err: Some(SharedError::from(err)),
                ..Called::default()
            };
            assert_eq!(input_fault(&out), want, "{text}");
        }
        assert!(!input_fault(&Called::default()), "no error");
    }

    /// With no RenderError, error.txt holds the error's text and a newline:
    /// a Go error's, wrapped or joined, as Go's fmt.Errorf and errors.Join
    /// make its Error method give it, and a Rust error's `Display`, without
    /// its source, which only RenderError may add.
    #[test]
    fn error_txt_holds_the_errors_text() {
        let test = Suite::<String> {
            name: Name::new("echo"),
            description: "Echoes.".to_owned(),
            probe: None,
            outputs: Vec::new(),
            run: Arc::new(|_, _| {}),
            classifier: None,
        }
        .test();
        let joined = jenny::Error::join([
            jenny::Error::new("A1: unexpected \"-\""),
            jenny::Error::new("B1: no such cell"),
        ])
        .expect("two errors");
        let wrapped = jenny::Error::wrap(format!("evaluate: {joined}"), joined.clone());
        let cases: Vec<(crate::Error, &str)> = vec![
            (joined.into(), "A1: unexpected \"-\"\nB1: no such cell\n"),
            (
                wrapped.into(),
                "evaluate: A1: unexpected \"-\"\nB1: no such cell\n",
            ),
            (
                Box::new(Reading(std::io::Error::other("permission denied"))),
                "reading sheet/A1\n",
            ),
            ("A1: cycle".into(), "A1: cycle\n"),
        ];
        let view = View::new(BTreeMap::new());
        for (err, want) in cases {
            let mut ns = Notes::default();
            let err = SharedError::from(err);
            let (data, ok) =
                Runner::default().render(&Hooks::default(), &mut ns, &test, &view, &*err);
            assert!(
                ok && ns.is_empty(),
                "{err}: no RenderError fails no hypercase"
            );
            assert_eq!(String::from_utf8(data).unwrap(), want);
        }
    }

    // The functions panic_site_names_the_function panics in, each named
    // for where its panic comes from.

    struct Evaluator {
        cells: BTreeMap<String, i32>,
    }

    struct Resolver {
        names: BTreeMap<String, i32>,
    }

    impl Evaluator {
        /// Unwraps a lookup of a cell there is none of: the panic of
        /// [`Resolver::resolve`], from another function.
        fn eval(&self, cell: &str) -> i32 {
            *self.cells.get(cell).unwrap()
        }
    }

    impl Resolver {
        /// Unwraps a lookup of a name there is none of.
        fn resolve(&self, name: &str) -> i32 {
            *self.names.get(name).unwrap()
        }
    }

    /// Panics with a value of its own.
    fn explicit() {
        panic!("a cycle through A1")
    }

    /// Indexes past its array's end, a panic core raises.
    fn indexed(i: usize) -> i32 {
        [1, 2][i]
    }

    /// Borrows a RefCell twice, a panic core raises.
    fn borrowed() {
        let cell = RefCell::new(1);
        let _first = cell.borrow_mut();
        let _second = cell.borrow_mut();
    }

    /// Assigns to an index of a JSON object, a panic serde_json raises.
    fn assigned() {
        let mut v = serde_json::json!({});
        v[0] = serde_json::Value::Null;
    }

    /// Catches the panic of [`explicit`], then panics again, with its
    /// value.
    fn repanicked() {
        if let Err(p) = panic::catch_unwind(explicit) {
            panic!("{}", panic_text(&*p));
        }
    }

    /// Resumes a panic, which no panic hook sees.
    fn resumed() {
        panic::resume_unwind(Box::new("resumed"));
    }

    /// Catches the panic of [`explicit`], then resumes it, as code that
    /// cleans up after a panic does.
    fn caught_and_resumed() {
        if let Err(p) = panic::catch_unwind(explicit) {
            panic::resume_unwind(p);
        }
    }

    /// Catches the panic of [`explicit`], then resumes a panic of another
    /// value.
    fn caught_then_resumed() {
        let _ = panic::catch_unwind(explicit);
        resumed();
    }

    /// Panics in [`explicit`] while a value is alive whose drop, run as the
    /// panic unwinds, catches a panic of its own.
    fn guarded() {
        struct Flush;
        impl Drop for Flush {
            fn drop(&mut self) {
                let _ = panic::catch_unwind(|| panic!("the flush failed"));
            }
        }
        let _flush = Flush;
        explicit();
    }

    /// Panics in [`explicit`] while a value is alive whose drop, run as the
    /// panic unwinds, catches a panic of the same value, from [`nested`].
    fn guarded_alike() {
        struct Flush;
        impl Drop for Flush {
            fn drop(&mut self) {
                let _ = panic::catch_unwind(nested);
            }
        }
        let _flush = Flush;
        explicit();
    }

    /// Catches a panic of one type, then resumes a panic of another, each
    /// a value with no text of its own.
    fn caught_then_resumed_other_type() {
        struct Cycle;
        struct Overflow;
        let _ = panic::catch_unwind(|| panic::panic_any(Cycle));
        panic::resume_unwind(Box::new(Overflow));
    }

    /// A cell of a sheet, a type of the crate's own.
    #[derive(Clone, Copy)]
    struct Cell(i32);

    /// Indexes past the end of a Vec of the crate's own type, a panic core
    /// raises through the slice's Index.
    fn celled(i: usize) -> i32 {
        let cells = vec![Cell(1)];
        cells[i].0
    }

    /// Catches the panic of [`explicit`], then resumes its message as a
    /// `String`.
    fn resumed_as_string() {
        let Err(p) = panic::catch_unwind(explicit) else {
            unreachable!("explicit panics");
        };
        let text = p.downcast_ref::<&str>().map(|s| s.to_string());
        panic::resume_unwind(Box::new(text.unwrap_or_default()));
    }

    /// Catches the panic of [`explicit`], and goes on.
    fn caught() {
        let _ = panic::catch_unwind(explicit);
    }

    /// Indexes past its slice's end in a closure.
    fn summed(cells: &[i32]) -> i32 {
        let at = |i: usize| cells[i];
        at(0) + at(std::hint::black_box(5))
    }

    /// Panics with no value, through a function `panic!` defines.
    fn bare() {
        panic!()
    }

    /// Panics in a closure in a closure.
    fn nested() {
        (|| (|| panic!("a cycle through A1"))())();
    }

    /// A caught panic records the function it came from, by name alone,
    /// the innermost frame outside the standard library: core's own
    /// frames, which raise an `unwrap` of `None`, an index out of bounds or
    /// a RefCell borrowed twice, are passed over, and a panic raised in a
    /// dependency, as serde_json raises one, names the dependency's
    /// function. Two panics of one value, from two functions, differ by it.
    /// A closure's panic names the function the closure is written in, a
    /// `panic!` that calls a function of its own names the function that
    /// wrote it, and a method of an inherent impl is `Type::method`,
    /// whichever mangling the target uses. A panic the call's code caught
    /// while another unwound doesn't name the other, unless the two are of
    /// one value, today (hypercase#337). A panic resumed with
    /// no hook to see it names none, unless the call's code caught it
    /// before, as when it resumes what it caught; so, today, does a panic
    /// once another panic hook replaced hypercase's (hypercase#335). A panic in a test's
    /// run records it as a call does. Go: TestPanicSite.
    #[test]
    fn panic_site_names_the_function() {
        const M: &str = "hypercase::run::tests::";
        let cases: Vec<(&str, fn(), String)> = vec![
            (
                "unwrap in eval",
                || {
                    Evaluator {
                        cells: BTreeMap::new(),
                    }
                    .eval("A1");
                },
                format!("{M}Evaluator::eval"),
            ),
            (
                "unwrap in resolve",
                || {
                    Resolver {
                        names: BTreeMap::new(),
                    }
                    .resolve("total");
                },
                format!("{M}Resolver::resolve"),
            ),
            ("explicit", explicit, format!("{M}explicit")),
            (
                "index out of bounds",
                || {
                    indexed(std::hint::black_box(2));
                },
                format!("{M}indexed"),
            ),
            ("borrowed twice", borrowed, format!("{M}borrowed")),
            (
                "in a dependency",
                assigned,
                "<usize as serde_json::value::index::Index>::index_or_insert".to_owned(),
            ),
            (
                "panicked again, after a catch",
                repanicked,
                format!("{M}repanicked"),
            ),
            ("resumed", resumed, String::new()),
            (
                "caught, then resumed",
                caught_and_resumed,
                format!("{M}explicit"),
            ),
            (
                "caught, then another resumed",
                caught_then_resumed,
                String::new(),
            ),
            (
                "caught another in a drop as it unwound",
                guarded,
                format!("{M}explicit"),
            ),
            (
                "caught one of another type, then resumed one",
                caught_then_resumed_other_type,
                String::new(),
            ),
            // Wrong today: the drop's panic, of the same value, is the
            // last the hook saw (hypercase#337).
            (
                "caught one alike in a drop as it unwound",
                guarded_alike,
                format!("{M}nested"),
            ),
            (
                "caught, then its message resumed as a String",
                resumed_as_string,
                format!("{M}explicit"),
            ),
            (
                "index out of bounds of a Vec of the crate's type",
                || {
                    celled(std::hint::black_box(3));
                },
                format!("{M}celled"),
            ),
            (
                "in a closure",
                || {
                    summed(&[1]);
                },
                format!("{M}summed"),
            ),
            ("in a closure in a closure", nested, format!("{M}nested")),
            ("panic!() with no value", bare, format!("{M}bare")),
        ];
        for (name, f, site) in cases {
            let c = call(|_| f());
            assert!(c.panicked, "{name}: call panicked");
            assert_eq!(c.panic_site, site, "{name}: call");
            let e = go_run(f);
            assert!(e.panicked, "{name}: go_run panicked");
            assert_eq!(e.site, site, "{name}: go_run");
        }
    }

    /// What the panic hook saw in one call stays in it: a panic the call's
    /// code caught names nothing in a later call, where a panic of its
    /// value is resumed with no hook to see it, nor in the call that runs
    /// it, which gets back what it saw once the inner call ends.
    #[test]
    fn panic_site_is_the_calls_own() {
        /// Resumes a panic of [`explicit`]'s value, which no hook sees.
        fn resumed_as_explicit() {
            panic::resume_unwind(Box::new("a cycle through A1"));
        }
        assert!(!call(|_| caught()).panicked);
        let c = call(|_| resumed_as_explicit());
        assert_eq!(c.panic_site, "", "a later call");
        assert!(!go_run(caught).panicked);
        assert_eq!(go_run(resumed_as_explicit).site, "", "a later go_run");
        let outer = call(|_| {
            let Err(p) = panic::catch_unwind(explicit) else {
                unreachable!("explicit panics");
            };
            let inner = call(|_| {
                let _ = panic::catch_unwind(nested);
            });
            assert!(!inner.panicked);
            panic::resume_unwind(p);
        });
        assert_eq!(
            outer.panic_site, "hypercase::run::tests::explicit",
            "the outer call's own"
        );
    }

    /// The site is read from a backtrace as std prints it: past the
    /// panic hook's own frames, above std's panicking, and past each
    /// frame of the standard library, the panic runtime's and one with no
    /// name, whether a frame's first symbol or one inlined into it.
    #[test]
    fn panic_site_reads_a_backtrace() {
        let stack = "   0: <std::backtrace::Backtrace>::create
             at /rustc/0/library/std/src/backtrace.rs:331:13
   1: sheets::hook::{closure#0}
   2: std::panicking::panic_with_hook
   3: __rustc::rust_begin_unwind
   4: core::panicking::panic_fmt
   5: <unknown>
   6: core::option::unwrap_failed
      <core::option::Option<i32>>::unwrap
             at /rustc/0/library/core/src/option.rs:1010:21
      <sheets::Evaluator>::eval
             at ./src/eval.rs:10:5
   7: sheets::main
";
        assert_eq!(panic_site(stack), "sheets::Evaluator::eval");
        assert_eq!(panic_site(""), "");
        assert_eq!(panic_site("   0: sheets::main\n"), "", "no panicking frame");
    }

    /// Today the site follows how the code was built (hypercase#332). A
    /// release build with no debuginfo leaves out a function inlined into
    /// its caller, so the caller is named; with line tables, it names the
    /// inlined function without its path.
    #[test]
    fn panic_site_follows_the_build() {
        let head = "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: __rustc::rust_begin_unwind
   5: core::panicking::panic_fmt
   6: core::panicking::panic
   7: core::option::unwrap_failed
";
        for (build, rest, want) in [
            (
                "dev",
                "   8: <core::option::Option<i32>>::unwrap\n   9: <sheets::Evaluator>::eval\n  10: sheets::main::{closure#3}\n",
                "sheets::Evaluator::eval",
            ),
            (
                "release",
                "   8: sheets::main::{closure#3}\n   9: sheets::main\n",
                "sheets::main",
            ),
            (
                "release, with line tables",
                "   8: unwrap<i32>\n      eval\n      {closure#3}\n",
                "unwrap",
            ),
        ] {
            assert_eq!(panic_site(&format!("{head}{rest}")), want, "{build}");
        }
    }

    /// The same panics, in backtraces of the same code, one with each mangling,
    /// legacy and v0, name the same functions. The panics are an `unwrap` of
    /// `None` in a method, a panic in a closure, a `panic!("{}", value)` and a
    /// `panic!()`, whose functions the legacy backtraces give frames of their
    /// own, an `unwrap` of `None` in a method of an impl in a module of its
    /// own, in a trait's impl in a module of its own, and in a method of a
    /// generic type, an index out of bounds of a `Vec` of the crate's own type,
    /// which core raises in impls on a slice of it, and a missing key of a
    /// `HashMap` keyed by the crate's type, which std raises in its `Index`
    /// impl, which v0 spells with that type, and panics in impls on types
    /// declared in methods, of an impl and of an impl in a module of its own.
    /// Each backtrace is the start of one printed by hand, less its `at` lines:
    /// the legacy ones by rustc 1.89, the v0 ones by rustc 1.100 (not tested).
    /// A panic in `Ord::clamp`, run for the crate's type, and one in the
    /// crate's impl of `From` for a tuple, reached through `Into`, are named
    /// differently by each, today, and one in the crate's impl of `From` for
    /// `String` is named as its caller by both (hypercase#338).
    #[test]
    fn panic_site_is_one_name_for_either_mangling() {
        let legacy = [
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic
  11: core::option::unwrap_failed
  12: core::option::Option<T>::unwrap
  13: sheets::Evaluator::eval
  14: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: sheets::closure::{{closure}}
  11: sheets::closure
  12: core::ops::function::Fn::call
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic_display
  11: sheets::redisplayed::panic_cold_display
  12: sheets::redisplayed
  13: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic_display
  11: core::panicking::panic_explicit
  12: sheets::bare::panic_cold_explicit
  13: sheets::bare
  14: core::ops::function::Fn::call
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic
  11: core::option::unwrap_failed
  12: core::option::Option<T>::unwrap
  13: sheets::resolve::<impl sheets::Resolver>::resolve
  14: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic
  11: core::option::unwrap_failed
  12: core::option::Option<T>::unwrap
  13: sheets::conv::<impl core::convert::From<&sheets::Resolver> for sheets::Total>::from
  14: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic
  11: core::option::unwrap_failed
  12: core::option::Option<T>::unwrap
  13: sheets::Sheet<T>::get
  14: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic_bounds_check
  11: <usize as core::slice::index::SliceIndex<[T]>>::index
  12: core::slice::index::<impl core::ops::index::Index<I> for [T]>::index
  13: <alloc::vec::Vec<T,A> as core::ops::index::Index<I>>::index
  14: sheets::celled
  15: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic_display
  11: core::option::expect_failed
  12: core::option::Option<T>::expect
  13: <std::collections::hash::map::HashMap<K,V,S> as core::ops::index::Index<&Q>>::index
  14: sheets::looked_up
  15: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic_bounds_check
  11: <usize as core::slice::index::SliceIndex<[T]>>::index
  12: core::slice::index::<impl core::ops::index::Index<I> for [T]>::index
  13: <alloc::vec::Vec<T,A> as core::ops::index::Index<I>>::index
  14: <sheets::Grid::eval::Local as core::ops::index::Index<usize>>::index
  15: sheets::Grid::eval
  16: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: <sheets::resolve::<impl sheets::Resolver>::lookup::Names as core::ops::drop::Drop>::drop
  11: core::ptr::drop_in_place<sheets::resolve::<impl sheets::Resolver>::lookup::Names>
  12: sheets::resolve::<impl sheets::Resolver>::lookup
  13: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: <sheets::Grid as core::fmt::Display>::fmt::<impl sheets::Eval for sheets::Cell>::eval
  11: <sheets::Grid as core::fmt::Display>::fmt
  12: <T as alloc::string::SpecToString>::spec_to_string
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: sheets::resolve::<impl sheets::Resolver>::nested::<impl sheets::Eval for sheets::Range>::eval
  11: sheets::resolve::<impl sheets::Resolver>::nested
  12: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: <dyn sheets::Eval+core::marker::Send>::run
  11: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: <[sheets::Cell; 3] as sheets::Eval>::eval
  11: sheets::main::{{closure}}
",
            "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: <dyn sheets::Lens>::run
  11: sheets::main::{{closure}}
",
        ];
        let v0 = [
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic
   8: core::option::unwrap_failed
   9: <core::option::Option<i32>>::unwrap
  10: <sheets::Evaluator>::eval
  11: sheets::main::{closure#3}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: sheets::closure::{closure#0}
   8: sheets::closure
   9: <sheets::closure as core::ops::function::Fn<()>>::call
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic_display::<alloc::string::String>
   8: sheets::redisplayed
   9: sheets::main::{closure#9}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic
   8: sheets::bare
   9: <sheets::bare as core::ops::function::Fn<()>>::call
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic
   8: core::option::unwrap_failed
   9: <core::option::Option<i32>>::unwrap
  10: <sheets::Resolver>::resolve
  11: sheets::main::{closure#10}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic
   8: core::option::unwrap_failed
   9: <core::option::Option<i32>>::unwrap
  10: <sheets::Total as core::convert::From<&sheets::Resolver>>::from
  11: sheets::main::{closure#11}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic
   8: core::option::unwrap_failed
   9: <core::option::Option<i32>>::unwrap
  10: <sheets::Sheet<i32>>::get
  11: sheets::main::{closure#12}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic_bounds_check
   8: <usize as core::slice::index::SliceIndex<[sheets::Cell]>>::index
   9: <[sheets::Cell] as core::ops::index::Index<usize>>::index
  10: <alloc::vec::Vec<sheets::Cell> as core::ops::index::Index<usize>>::index
  11: sheets::celled
  12: sheets::main::{closure#13}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::option::expect_failed
   8: <core::option::Option<&u8>>::expect
   9: <std::collections::hash::map::HashMap<sheets::Key, u8> as core::ops::index::Index<&sheets::Key>>::index
  10: sheets::looked_up
  11: sheets::main::{closure#15}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic_bounds_check
   8: <usize as core::slice::index::SliceIndex<[i32]>>::index
   9: <[i32] as core::ops::index::Index<usize>>::index
  10: <alloc::vec::Vec<i32> as core::ops::index::Index<usize>>::index
  11: <<sheets::Grid>::eval::Local as core::ops::index::Index<usize>>::index
  12: <sheets::Grid>::eval
  13: sheets::main::{closure#17}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: <<sheets::Resolver>::lookup::Names as core::ops::drop::Drop>::drop
   8: core::ptr::drop_glue::<<sheets::Resolver>::lookup::Names>
   9: <sheets::Resolver>::lookup
  10: sheets::main::{closure#18}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: <sheets::Cell as sheets::Eval>::eval
   8: <sheets::Grid as core::fmt::Display>::fmt
   9: <sheets::Grid as alloc::string::SpecToString>::spec_to_string
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: <sheets::Range as sheets::Eval>::eval
   8: <sheets::Resolver>::nested
   9: sheets::main::{closure#21}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: <dyn sheets::Eval + core::marker::Send>::run
   8: sheets::main::{closure#20}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: <[sheets::Cell; 3] as sheets::Eval>::eval
   8: sheets::main::{closure#23}
",
            "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: <dyn for<'a> sheets::Lens<'a>>::run
   8: sheets::main::{closure#22}
",
        ];
        for (i, want) in [
            "sheets::Evaluator::eval",
            "sheets::closure",
            "sheets::redisplayed",
            "sheets::bare",
            "sheets::Resolver::resolve",
            "<sheets::Total as core::convert::From>::from",
            "sheets::Sheet::get",
            "sheets::celled",
            "sheets::looked_up",
            "<sheets::Grid::eval::Local as core::ops::index::Index>::index",
            "<sheets::Resolver::lookup::Names as core::ops::drop::Drop>::drop",
            "<sheets::Cell as sheets::Eval>::eval",
            "<sheets::Range as sheets::Eval>::eval",
            "<dyn sheets::Eval + core::marker::Send>::run",
            "<[sheets::Cell; 3] as sheets::Eval>::eval",
            "<dyn sheets::Lens>::run",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(panic_site(legacy[i]), *want, "legacy {i}");
            assert_eq!(panic_site(v0[i]), *want, "v0 {i}");
        }
        // Wrong today: `Ord::clamp`, a provided method, run for the crate's
        // type, is core's under legacy and the crate's under v0
        // (hypercase#338).
        let legacy_clamp = "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic
  11: core::cmp::Ord::clamp
  12: sheets::rank
  13: sheets::main::{{closure}}
";
        let v0_clamp = "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic
   8: <sheets::Score as core::cmp::Ord>::clamp
   9: sheets::rank
  10: sheets::main::{closure#15}
";
        assert_eq!(panic_site(legacy_clamp), "sheets::rank", "legacy clamp");
        // Wrong today: a panic in the crate's impl of `From` for a tuple,
        // reached through `Into`, std's blanket impl, reads as std's, so
        // legacy names the caller, and v0, which spells `Into`'s impl with
        // the crate's type, names that (hypercase#338).
        let legacy_tupled = "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic_bounds_check
  11: <usize as core::slice::index::SliceIndex<[T]>>::index
  12: core::slice::index::<impl core::ops::index::Index<I> for [T]>::index
  13: <alloc::vec::Vec<T,A> as core::ops::index::Index<I>>::index
  14: <(sheets::Cell,sheets::Cell) as core::convert::From<sheets::Range>>::from
  15: <T as core::convert::Into<U>>::into
  16: sheets::tupled
";
        let v0_tupled = "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic_bounds_check
   8: <usize as core::slice::index::SliceIndex<[sheets::Cell]>>::index
   9: <[sheets::Cell] as core::ops::index::Index<usize>>::index
  10: <alloc::vec::Vec<sheets::Cell> as core::ops::index::Index<usize>>::index
  11: <(sheets::Cell, sheets::Cell) as core::convert::From<sheets::Range>>::from
  12: <sheets::Range as core::convert::Into<(sheets::Cell, sheets::Cell)>>::into
  13: sheets::tupled
  14: sheets::main::{closure#14}
";
        assert_eq!(panic_site(legacy_tupled), "sheets::tupled", "legacy tupled");
        // Wrong today, but the same under both: a panic in the crate's impl
        // of `From` for `String` reads as std's, so the caller is named,
        // where legacy spells the impl in its module, `sheets::<impl ...>`,
        // and v0 as `<alloc::string::String as ...>` (hypercase#338).
        let legacy_stringed = "   0: std::backtrace_rs::backtrace::libunwind::trace
   1: std::backtrace_rs::backtrace::trace_unsynchronized
   2: std::backtrace::Backtrace::create
   3: sheets::main::{{closure}}
   4: <alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call
   5: std::panicking::rust_panic_with_hook
   6: std::panicking::begin_panic_handler::{{closure}}
   7: std::sys::backtrace::__rust_end_short_backtrace
   8: __rustc::rust_begin_unwind
   9: core::panicking::panic_fmt
  10: core::panicking::panic_bounds_check
  11: <usize as core::slice::index::SliceIndex<[T]>>::index
  12: core::slice::index::<impl core::ops::index::Index<I> for [T]>::index
  13: <alloc::vec::Vec<T,A> as core::ops::index::Index<I>>::index
  14: sheets::<impl core::convert::From<sheets::Cell> for alloc::string::String>::from
  15: sheets::stringed
  16: sheets::main::{{closure}}
";
        let v0_stringed = "   0: <std::backtrace::Backtrace>::create
   1: sheets::main::{closure#0}
   2: std::panicking::panic_with_hook
   3: std::panicking::panic_handler::{closure#0}
   4: std::sys::backtrace::__rust_end_short_backtrace::<std::panicking::panic_handler::{closure#0}, !>
   5: __rustc::rust_begin_unwind
   6: core::panicking::panic_fmt
   7: core::panicking::panic_bounds_check
   8: <usize as core::slice::index::SliceIndex<[i32]>>::index
   9: <[i32] as core::ops::index::Index<usize>>::index
  10: <alloc::vec::Vec<i32> as core::ops::index::Index<usize>>::index
  11: <alloc::string::String as core::convert::From<sheets::Cell>>::from
  12: sheets::stringed
  13: sheets::main::{closure#16}
";
        assert_eq!(
            panic_site(legacy_stringed),
            "sheets::stringed",
            "legacy stringed"
        );
        assert_eq!(panic_site(v0_stringed), "sheets::stringed", "v0 stringed");
        assert_eq!(
            panic_site(v0_tupled),
            "<sheets::Range as core::convert::Into>::into",
            "v0 tupled"
        );
        assert_eq!(
            panic_site(v0_clamp),
            "<sheets::Score as core::cmp::Ord>::clamp",
            "v0 clamp"
        );
    }

    /// A closure's name gives the function it is written in, and any other
    /// name is kept as it is. Go: TestEnclosing.
    #[test]
    fn enclosing_names_a_closures_function() {
        for (name, want) in [
            ("sheets::eval", "sheets::eval"),
            ("sheets::eval::{closure#0}", "sheets::eval"),
            ("sheets::eval::{closure#1}::{closure#0}", "sheets::eval"),
            (
                "<sheets::Evaluator>::eval::{closure#2}",
                "<sheets::Evaluator>::eval",
            ),
            (
                "sheets::catching::<()>::{closure#0}",
                "sheets::catching::<()>",
            ),
            (
                "<sheets::eval::{closure#0} as core::ops::function::FnOnce<()>>::call_once",
                "<sheets::eval::{closure#0} as core::ops::function::FnOnce<()>>::call_once",
            ),
            ("sheets::{closure#}", "sheets::{closure#}"),
            ("sheets::eval::{{closure}}", "sheets::eval"),
            ("sheets::eval::{{closure}}::{{closure}}", "sheets::eval"),
            ("sheets::{{closures}}", "sheets::{{closures}}"),
        ] {
            assert_eq!(enclosing(name), want, "{name}");
        }
    }

    /// A name is spelled one way whichever mangling gave it: a closure by
    /// its function, with no generic arguments, and a method of an inherent
    /// impl as `Type::method`, wherever its impl is. A method of a trait's
    /// impl keeps its qualified type. Go: TestEnclosing, as Go spells a name one way.
    #[test]
    fn canonical_spells_either_mangling_one_way() {
        for (v0, legacy, want) in [
            ("sheets::eval", "sheets::eval", "sheets::eval"),
            (
                "<(sheets::Cell, u8) as core::convert::From<sheets::Range>>::from",
                "<(sheets::Cell,u8) as core::convert::From<sheets::Range>>::from",
                "<(sheets::Cell, u8) as core::convert::From>::from",
            ),
            (
                "<<sheets::Resolver>::lookup::Names as core::ops::drop::Drop>::drop",
                "<sheets::resolve::<impl sheets::Resolver>::lookup::Names as core::ops::drop::Drop>::drop",
                "<sheets::Resolver::lookup::Names as core::ops::drop::Drop>::drop",
            ),
            (
                "<(sheets::Cell,) as sheets::Eval>::eval",
                "<(sheets::Cell,) as sheets::Eval>::eval",
                "<(sheets::Cell,) as sheets::Eval>::eval",
            ),
            (
                "<sheets::Evaluator>::eval",
                "sheets::Evaluator::eval",
                "sheets::Evaluator::eval",
            ),
            (
                "<sheets::Evaluator>::eval::{closure#0}",
                "sheets::Evaluator::eval::{{closure}}",
                "sheets::Evaluator::eval",
            ),
            (
                "<sheets::Sheet<i32>>::get",
                "sheets::Sheet<T>::get",
                "sheets::Sheet::get",
            ),
            ("sheets::parse::<i32>", "sheets::parse", "sheets::parse"),
            (
                "sheets::catching::<()>::{closure#0}",
                "sheets::catching::{{closure}}",
                "sheets::catching",
            ),
            (
                "<sheets::Sheet<'_>>::cells::<fn() -> u8>",
                "sheets::Sheet::cells",
                "sheets::Sheet::cells",
            ),
            (
                "<sheets::Resolver>::resolve",
                "sheets::resolve::<impl sheets::Resolver>::resolve",
                "sheets::Resolver::resolve",
            ),
            (
                "<sheets::Total as core::convert::From<&sheets::Resolver>>::from",
                "sheets::conv::<impl core::convert::From<&sheets::Resolver> for sheets::Total>::from",
                "<sheets::Total as core::convert::From>::from",
            ),
            (
                "<sheets::Resolver>::resolve::{closure#0}",
                "sheets::resolve::<impl sheets::Resolver>::resolve::{{closure}}",
                "sheets::Resolver::resolve",
            ),
            (
                "<sheets::Cell as core::fmt::Display>::fmt",
                "<sheets::Cell as core::fmt::Display>::fmt",
                "<sheets::Cell as core::fmt::Display>::fmt",
            ),
            (
                "<sheets::Sheet<i32> as sheets::Eval<u8>>::eval",
                "<sheets::Sheet<T> as sheets::Eval<U>>::eval",
                "<sheets::Sheet as sheets::Eval>::eval",
            ),
            (
                "<usize as serde_json::value::index::Index>::index_or_insert",
                "<usize as serde_json::value::index::Index>::index_or_insert",
                "<usize as serde_json::value::index::Index>::index_or_insert",
            ),
            (
                "<sheets::Cell as sheets::Eval>::eval",
                "<sheets::Grid as core::fmt::Display>::fmt::<impl sheets::Eval for sheets::Cell>::eval",
                "<sheets::Cell as sheets::Eval>::eval",
            ),
            (
                "<sheets::Range as sheets::Eval>::eval",
                "sheets::resolve::<impl sheets::Resolver>::nested::<impl sheets::Eval for sheets::Range>::eval",
                "<sheets::Range as sheets::Eval>::eval",
            ),
            (
                "<dyn sheets::Eval + core::marker::Send>::run",
                "<dyn sheets::Eval+core::marker::Send>::run",
                "<dyn sheets::Eval + core::marker::Send>::run",
            ),
            (
                "<[sheets::Cell; 3] as sheets::Eval>::eval",
                "<[sheets::Cell; 3] as sheets::Eval>::eval",
                "<[sheets::Cell; 3] as sheets::Eval>::eval",
            ),
            (
                "<dyn for<'a> sheets::Lens<'a>>::run",
                "<dyn sheets::Lens>::run",
                "<dyn sheets::Lens>::run",
            ),
        ] {
            assert_eq!(canonical(v0), want, "v0 {v0}");
            assert_eq!(canonical(legacy), want, "legacy {legacy}");
        }
        // An item of a type that isn't a path keeps its brackets, though no
        // crate's inherent impl is on such a type but a `dyn` one's, and a
        // legacy impl `as_v0_impl` couldn't read stays as it is.
        for name in [
            "<dyn sheets::Eval>::run",
            "<fn(u8)>::run",
            "<unsafe fn()>::run",
            "<extern \"C\" fn()>::run",
            "<for<'a> fn(&'a u8)>::run",
            "<impl sheets::Eval>::run",
            "<[sheets::Cell]>::run",
            "<&sheets::Cell>::run",
        ] {
            assert_eq!(unqualified(name), name, "{name}");
        }
    }

    /// A function is the standard library's by its crate; a method of a
    /// trait's impl, by its trait and its type, in either mangling; a method
    /// of an inherent impl, by its type.
    #[test]
    fn in_std_by_crate_trait_and_type() {
        for (name, want) in [
            ("core::panicking::panic_fmt", true),
            ("std::panicking::begin_panic::<&str>", true),
            ("alloc::raw_vec::capacity_overflow", true),
            ("__rustc::rust_begin_unwind", true),
            ("<unknown>", true),
            ("<core::option::Option<i32>>::unwrap", true),
            ("<[u8]>::repeat", true),
            ("<str>::repeat", true),
            ("<dyn core::any::Any>::downcast_ref::<i32>", true),
            ("<dyn sheets::Sheet>::cells", false),
            ("<dyn sheets::Eval+core::marker::Send>::run", false),
            (
                "<sheets::Grid as core::fmt::Display>::fmt::<impl sheets::Eval for sheets::Cell>::eval",
                false,
            ),
            (
                "<usize as core::slice::index::SliceIndex<[i32]>>::index",
                true,
            ),
            ("<[i32; 2] as core::ops::index::Index<usize>>::index", true),
            (
                "<&mut [i32] as core::ops::index::Index<usize>>::index",
                true,
            ),
            (
                "<fn() -> u8 as core::ops::function::FnOnce<()>>::call_once",
                true,
            ),
            (
                "<alloc::vec::Vec<i32> as core::ops::index::Index<usize>>::index",
                true,
            ),
            ("sheets::eval", false),
            ("sheets::eval::{closure#0}", false),
            ("<sheets::Evaluator>::eval", false),
            ("<sheets::Cell as core::fmt::Display>::fmt", false),
            ("<alloc::string::String as sheets::Parse>::parse", false),
            ("core::option::Option<T>::unwrap", true),
            (
                "<[sheets::Cell] as core::ops::index::Index<usize>>::index",
                true,
            ),
            ("<(sheets::Cell, u8) as core::fmt::Debug>::fmt", true),
            (
                "<fn(sheets::Cell) -> u8 as core::ops::function::FnOnce<(sheets::Cell,)>>::call_once",
                true,
            ),
            (
                "<&[sheets::Cell] as core::iter::traits::collect::IntoIterator>::into_iter",
                true,
            ),
            ("<[sheets::Cell] as sheets::Eval>::eval", false),
            (
                "<std::collections::hash::map::HashMap<sheets::Key, u8> as core::ops::index::Index<&sheets::Key>>::index",
                true,
            ),
            (
                "core::ptr::drop_in_place<sheets::resolve::<impl sheets::Resolver>::lookup::Names>",
                true,
            ),
            (
                "<sheets::resolve::<impl sheets::Resolver>::lookup::Names as core::ops::drop::Drop>::drop",
                false,
            ),
            (
                "<[sheets::Cell] as core::slice::CloneFromSpec<sheets::Cell>>::spec_clone_from",
                true,
            ),
            (
                "<usize as core::slice::index::SliceIndex<[sheets::Cell]>>::index",
                true,
            ),
            (
                "<for<'a> fn(&'a sheets::Cell) -> u8 as core::ops::function::FnOnce<(&sheets::Cell,)>>::call_once",
                true,
            ),
            (
                "<alloc::boxed::Box<dyn core::ops::function::Fn<(), Output = ()>> as core::ops::function::Fn<()>>::call",
                true,
            ),
            (
                "<&'static str as core::convert::Into<alloc::string::String>>::into",
                true,
            ),
            (
                "<sheets::Cell as core::ops::function::FnOnce<(sheets::Range,)>>::call_once",
                false,
            ),
            // Wrong today: a crate's impl of a std trait for a std type,
            // with the crate's type as the trait's argument, reads as std's,
            // as std's own impls of that shape do (hypercase#338).
            (
                "<(sheets::Cell, sheets::Cell) as core::convert::From<sheets::Range>>::from",
                true,
            ),
            (
                "<[sheets::Cell] as core::cmp::PartialEq<sheets::Cell>>::eq",
                true,
            ),
            (
                "<alloc::string::String as core::convert::From<sheets::Cell>>::from",
                true,
            ),
            (
                "sheets::<impl core::convert::From<sheets::Cell> for alloc::string::String>::from",
                true,
            ),
            (
                "<alloc::string::String as core::convert::From<alloc::boxed::Box<sheets::Cell>>>::from",
                true,
            ),
            (
                "<sheets::Grid as core::fmt::Display>::fmt::<impl core::convert::From<sheets::Cell> for alloc::string::String>::from",
                true,
            ),
            // Wrong today: a `Box` of the crate's type is the crate's own to
            // the orphan rule, but std's blanket impls on it are spelled the
            // same way (hypercase#338).
            (
                "<alloc::boxed::Box<sheets::Cell> as core::fmt::Display>::fmt",
                true,
            ),
            // Wrong today: code of the standard library's run for the
            // crate's type, a trait's provided method or a blanket impl's,
            // reads as the crate's with v0 (hypercase#338).
            ("<sheets::Score as core::cmp::Ord>::clamp", false),
            ("<&sheets::Cell as core::fmt::Display>::fmt", false),
            ("core::slice::<impl [T]>::len", true),
            ("alloc::str::<impl str>::repeat", true),
            (
                "<alloc::boxed::Box<F,A> as core::ops::function::Fn<Args>>::call",
                true,
            ),
            ("sheets::Evaluator::eval", false),
            ("sheets::eval::{{closure}}", false),
            (
                "<usize as serde_json::value::index::Index>::index_or_insert",
                false,
            ),
        ] {
            assert_eq!(in_std(name), want, "{name}");
        }
    }

    /// A panicked hypercase's error.txt is the panic's value, then the
    /// function it came from, on a line of its own; with no function found,
    /// the value alone. Go: TestPanicError.
    #[test]
    fn error_txt_of_a_panic_names_its_function() {
        let out = call(|_| explicit());
        assert_eq!(
            String::from_utf8(panic_error(&out)).unwrap(),
            "a cycle through A1\nin hypercase::run::tests::explicit\n"
        );
        let out = call(|_| resumed());
        assert_eq!(String::from_utf8(panic_error(&out)).unwrap(), "resumed\n");
    }
}
