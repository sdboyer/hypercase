// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The harness: a run of [`main`](crate::main) as libtest-mimic's tests,
//! one per hypercase and one per corpus check, and the record stream of what it
//! did ([`records`](crate::records)). It ports no Go file: Go's hypercase
//! runs its inputs and hypercases as subtests of a `testing.T`.
//!
//! The runner plans the whole run before any of it runs, since libtest-mimic
//! takes its tests whole. A [`Plan`] is a tree of nodes: the run itself, its
//! corpora, their archives, the archives' variants and the corpus checks,
//! whose leaves are the tests, the hypercases and the checks. The work of a node
//! that is no test, such as an archive's writes in an update, has its place
//! among the tests. libtest-mimic runs the tests in order, on the main
//! thread, and each test, once its hypercase has run, runs the work that comes
//! before the next test the harness runs. So the run does what it would do
//! node by node, whichever tests the harness's filter leaves out.
//!
//! A plan of concurrent inputs runs the archives of each corpus at once
//! instead, each on a thread of its own: once the run reaches a corpus's
//! first archive, threads run the corpus's archives, each its archive's work
//! and hypercases in order, and record what each step reported, and what a panic
//! that nothing caught would have printed. Each test, and the work around
//! it, then gives the run what its step reported, in the order a plan of one
//! archive at a time runs them, so the run reports the same messages and
//! results in the same order, and prints each panic where that plan does.
//!
//! A node reports through its handle, a [`HypercaseRun`] for a hypercase and a
//! [`NodeRun`] for any other: it logs a message, fails, or skips. A hypercase
//! fails only with a [`HypercaseFailure`], which only `report` makes. A test
//! fails, skips or passes as its node does, and carries its node's
//! messages; another node's messages print as the run gives them. A failed
//! node fails the run, so the process exits as libtest-mimic's does when a
//! test fails.

use std::any::Any;
use std::backtrace::Backtrace;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fmt;
use std::ops::Range;
use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, mpsc};

use libtest_mimic::{Arguments, Completion, Failed, Trial};

use crate::archive::{self, InputId};
use crate::closing::HypercaseFailure;
use crate::records::{Record, Status, Stream};

/// What the harness's arguments select: Go's `-run`, here the filter,
/// `--exact` and `--skip` of Rust's test harness, which libtest-mimic
/// applies to each test's name.
pub(crate) struct Selection {
    args: Arguments,
}

impl Selection {
    /// Whether the arguments select the test named `name`, as
    /// libtest-mimic decides it: its filter, `--exact` and `--skip` keep
    /// it, and `--ignored` or `--bench` don't leave it out.
    pub(crate) fn selects(&self, name: &str) -> bool {
        let t = Trial::test(name, || Ok(()));
        !self.args.is_filtered_out(&t) && !self.args.is_ignored(&t)
    }

    /// Whether the harness only lists its tests, `--list`: it runs none
    /// of them, and no node's work, and the run's messages go nowhere.
    pub(crate) fn listing(&self) -> bool {
        self.args.list
    }
}

/// What a node of the run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The run itself. Go: the testing.T that Test gets.
    Root,
    /// A corpus, by its directory under testdata/. Go: runCorpora's
    /// t.Run(p.root.dir) (run.go:451).
    Corpus,
    /// An archive, by its name. Go: runCorpora's t.Run(pc.name)
    /// (run.go:453).
    Archive,
    /// One of an archive's variants, by its input's name: `variant/<name>`
    /// or `perturbation/<name>/<lang>`. Go: runArchive's t.Run(v.id.String())
    /// (run.go:830).
    Variant,
    /// A hypercase, by its test's name. Go: runHypercases' t.Run(test.name)
    /// (run.go:777).
    Hypercase,
    /// The corpus checks. Go: runChecks' t.Run(archive.ChecksDir)
    /// (checks.go:192).
    Checks,
    /// A corpus check, by its name. Go: runChecks' t.Run(c.Name)
    /// (checks.go:194).
    Check,
}

impl Kind {
    /// Whether the node is a test of the harness.
    fn is_test(self) -> bool {
        matches!(self, Kind::Hypercase | Kind::Check)
    }

    /// The kinds of node a node of this kind may be below.
    fn parents(self) -> &'static [Kind] {
        match self {
            Kind::Root => &[],
            Kind::Corpus | Kind::Checks => &[Kind::Root],
            Kind::Archive => &[Kind::Corpus],
            Kind::Variant => &[Kind::Archive],
            Kind::Hypercase => &[Kind::Archive, Kind::Variant],
            Kind::Check => &[Kind::Checks],
        }
    }
}

/// A node of a plan.
#[derive(Clone)]
struct Info {
    kind: Kind,
    parent: Option<usize>,
    /// The node's path: its segments from the run's root.
    path: Vec<String>,
}

/// What runs on a node that is no hypercase: its work, or a corpus check.
type NodeFn<S> = Box<dyn FnOnce(&S, &mut NodeRun<'_>)>;

/// What runs as a hypercase.
type HypercaseFn<S> = Box<dyn FnOnce(&S, &mut HypercaseRun<'_>)>;

/// What adds an archive's steps below its node: its hypercases, its variants and
/// their hypercases, and its work. It is called as the plan is made, and, in a
/// plan of concurrent inputs, again on the thread that runs the archive, so
/// that what the steps share is made there.
type BuildFn<S> = Arc<dyn Fn(&mut Steps<S>) + Send + Sync>;

/// One step of a run, in the order the run takes them.
enum Entry<S> {
    /// Work on a node that is no test.
    Work(usize, NodeFn<S>),
    /// A hypercase's test.
    Hypercase(usize, HypercaseFn<S>),
    /// A corpus check's test.
    Check(usize, NodeFn<S>),
    /// The end of a node that is no test, which gives its result.
    End(usize),
}

impl<S> Entry<S> {
    /// The entry less what runs: what it is, and its node.
    fn shape(&self) -> (u8, usize) {
        match self {
            Entry::Work(id, _) => (0, *id),
            Entry::Hypercase(id, _) => (1, *id),
            Entry::Check(id, _) => (2, *id),
            Entry::End(id) => (3, *id),
        }
    }
}

/// The nodes of a plan and the steps of its run, in the order the run takes
/// them. They are added in that order, entering each node, adding what runs
/// in it, and ending it.
pub(crate) struct Steps<S> {
    /// The nodes, from the node `base`: every node of the plan, as the plan
    /// is made, or the nodes of one archive, as a thread adds its steps
    /// again.
    nodes: Vec<Info>,
    base: usize,
    entries: Vec<Entry<S>>,
    /// The node entered last and not ended yet.
    current: usize,
    /// The node the steps added now can't end: the run's root, or the
    /// archive whose steps they are.
    floor: usize,
    /// The paths of the plan's nodes, to refuse two of one name.
    seen: HashSet<Vec<String>>,
    /// As a thread adds an archive's steps again, the node they reach
    /// next, which the plan has made already.
    again: Option<usize>,
}

impl<S> Steps<S> {
    /// The node `id`.
    fn info(&self, id: usize) -> &Info {
        &self.nodes[id - self.base]
    }

    /// Enters a variant of the current archive, by its input: the
    /// hand-written variant `variant/<name>`, or the variant
    /// `perturbation/<name>/<lang>` of the perturbation `name` of the
    /// hypercase of the language `lang`.
    pub(crate) fn variant(&mut self, id: &InputId) {
        assert!(!id.is_base(), "a variant's input, not the base");
        self.current = self.node(Kind::Variant, id.to_string());
    }

    /// Ends the node entered last. Its result comes once what runs in it
    /// has run.
    pub(crate) fn end(&mut self) {
        let id = self.current;
        assert!(id != 0, "the plan ends its root");
        assert!(
            id != self.floor,
            "the plan ends the archive {} in its steps",
            self.info(id).path.join("/")
        );
        let parent = self.info(id).parent.expect("a node below the root");
        self.entries.push(Entry::End(id));
        self.current = parent;
    }

    /// Adds work on the node entered last, the run's root if none is: what
    /// it does at this place in the run, when the run reaches the node.
    pub(crate) fn work(&mut self, f: impl FnOnce(&S, &mut NodeRun<'_>) + 'static) {
        self.entries.push(Entry::Work(self.current, Box::new(f)));
    }

    /// Adds the hypercase of the test `test` of the input entered last, an
    /// archive's base or a variant, as a test.
    pub(crate) fn hypercase(
        &mut self,
        test: &str,
        f: impl FnOnce(&S, &mut HypercaseRun<'_>) + 'static,
    ) {
        let id = self.node(Kind::Hypercase, segment(test));
        self.entries.push(Entry::Hypercase(id, Box::new(f)));
    }

    /// Adds a node of `kind`, named `seg`, below the current node: a new
    /// node as the plan is made, or, as a thread adds an archive's steps
    /// again, the node the plan made in its place.
    fn node(&mut self, kind: Kind, seg: String) -> usize {
        let parent = self.current;
        let mut path = self.info(parent).path.clone();
        path.push(seg);
        assert!(
            kind.parents().contains(&self.info(parent).kind),
            "the plan puts the {kind:?} {} in a {:?}",
            path.join("/"),
            self.info(parent).kind
        );
        if let Some(id) = self.again {
            let planned = self.nodes.get(id - self.base);
            assert!(
                planned
                    .is_some_and(|n| n.kind == kind && n.parent == Some(parent) && n.path == path),
                "the steps of an archive add {} again where its plan has {}",
                path.join("/"),
                planned.map_or("no node".to_owned(), |n| n.path.join("/"))
            );
            self.again = Some(id + 1);
            return id;
        }
        assert!(
            self.seen.insert(path.clone()),
            "the plan names two nodes {}",
            path.join("/")
        );
        self.nodes.push(Info {
            kind,
            parent: Some(parent),
            path,
        });
        self.nodes.len() - 1
    }
}

/// An archive's place in a plan: its nodes, its entries, from the first of
/// its steps to its end, and what adds its steps.
struct Segment<S> {
    nodes: Range<usize>,
    entries: Range<usize>,
    build: BuildFn<S>,
}

impl<S> Segment<S> {
    /// The archive's node.
    fn archive(&self) -> usize {
        self.nodes.start
    }
}

/// The plan of a run: its tree of nodes, the tests and the work of the
/// other nodes in the order the run takes them, and `S`, the state they
/// share. The plan is built in that order, entering each node, adding what
/// runs in it, and ending it; the run itself, the root, is the node a new
/// plan is in, and ends with the run.
pub(crate) struct Plan<S> {
    state: S,
    steps: Steps<S>,
    /// Each archive's place.
    archives: Vec<Segment<S>>,
    /// The plan runs the archives of each corpus at once.
    concurrent: bool,
}

impl<S: 'static> Plan<S> {
    /// A plan with nothing in its run but the root, and the state its work
    /// and its tests share.
    pub(crate) fn new(state: S) -> Plan<S> {
        Plan {
            state,
            steps: Steps {
                nodes: vec![Info {
                    kind: Kind::Root,
                    parent: None,
                    path: Vec::new(),
                }],
                base: 0,
                entries: Vec::new(),
                current: 0,
                floor: 0,
                seen: HashSet::new(),
                again: None,
            },
            archives: Vec::new(),
            concurrent: false,
        }
    }

    /// Makes the plan one of concurrent inputs: the run runs the archives
    /// of each corpus at once, as many as [`archive_threads`] counts. Go:
    /// ConcurrentInputs, under which each archive's subtest calls
    /// t.Parallel.
    pub(crate) fn concurrent_inputs(&mut self) {
        self.concurrent = true;
    }

    /// The state the plan's work and its tests share, as it is while the
    /// run is planned.
    pub(crate) fn state(&self) -> &S {
        &self.state
    }

    /// Enters the corpus of the directory `testdata/<dir>/`.
    pub(crate) fn corpus(&mut self, dir: &str) {
        self.steps.current = self.steps.node(Kind::Corpus, segment(dir));
    }

    /// Adds the archive `name`, less .txtar, to the current corpus, with
    /// the steps `build` adds below it, and ends it. `build` ends each node
    /// it enters.
    pub(crate) fn archive(
        &mut self,
        name: &str,
        build: impl Fn(&mut Steps<S>) + Send + Sync + 'static,
    ) {
        let id = self.steps.node(Kind::Archive, segment(name));
        let first = self.steps.entries.len();
        self.steps.current = id;
        self.steps.floor = id;
        build(&mut self.steps);
        let open = self.steps.current;
        assert!(
            open == id,
            "the plan leaves {} open",
            self.steps.info(open).path.join("/")
        );
        self.steps.floor = 0;
        self.steps.end();
        self.archives.push(Segment {
            nodes: id..self.steps.nodes.len(),
            entries: first..self.steps.entries.len(),
            build: Arc::new(build),
        });
    }

    /// Enters the corpus checks, `checks`.
    pub(crate) fn checks(&mut self) {
        self.steps.current = self
            .steps
            .node(Kind::Checks, archive::CHECKS_DIR.to_string());
    }

    /// Ends the node entered last. Its result comes once what runs in it
    /// has run.
    pub(crate) fn end(&mut self) {
        self.steps.end();
    }

    /// Adds work on the node entered last, the run's root if none is: what
    /// it does at this place in the run, when the run reaches the node.
    pub(crate) fn work(&mut self, f: impl FnOnce(&S, &mut NodeRun<'_>) + 'static) {
        self.steps.work(f);
    }

    /// Adds the corpus check `name`, in the corpus checks, as a test.
    pub(crate) fn check(&mut self, name: &str, f: impl FnOnce(&S, &mut NodeRun<'_>) + 'static) {
        let id = self.steps.node(Kind::Check, segment(name));
        self.steps.entries.push(Entry::Check(id, Box::new(f)));
    }
}

/// A name as a segment of a path: not empty, and with no slash in it.
fn segment(name: &str) -> String {
    assert!(
        !name.is_empty() && !name.contains('/'),
        "{name:?} can't name a node of the run"
    );
    name.to_string()
}

/// Where a node's reports go: the run itself, or, for a node of an archive
/// that a thread runs, the record of the step that thread runs.
trait Sink {
    fn message(&mut self, id: usize, text: String);
    fn fail(&mut self, id: usize);
    fn skip(&mut self, id: usize);
    fn failed(&self, id: usize) -> bool;
}

/// What a run knows of its nodes as it runs, and where its messages go.
struct RunState {
    nodes: Vec<NodeState>,
    stream: Stream,
    /// The run only lists its tests: no message goes anywhere.
    quiet: bool,
    /// The test that is running, and its messages, which its outcome
    /// carries.
    test: Option<(usize, Vec<String>)>,
}

/// A node of the run, as the run knows it.
struct NodeState {
    kind: Kind,
    parent: Option<usize>,
    path: Vec<String>,
    /// The harness runs the node: see [`Session::new`].
    selected: bool,
    /// The node, or one below it, failed. Go: t.Failed, which a subtest's
    /// failure sets in each test above it.
    failed: bool,
    /// The node skipped. Go: t.Skipped.
    skipped: bool,
}

impl Sink for RunState {
    fn message(&mut self, id: usize, text: String) {
        if self.quiet {
            return;
        }
        self.stream.write(&Record::Message {
            path: self.nodes[id].path.clone(),
            text: text.clone(),
        });
        match &mut self.test {
            Some((t, messages)) if *t == id => messages.push(text),
            _ => println!("{text}"),
        }
    }

    fn fail(&mut self, id: usize) {
        let mut at = Some(id);
        while let Some(id) = at {
            self.nodes[id].failed = true;
            at = self.nodes[id].parent;
        }
    }

    fn skip(&mut self, id: usize) {
        self.nodes[id].skipped = true;
    }

    fn failed(&self, id: usize) -> bool {
        self.nodes[id].failed
    }
}

impl RunState {
    fn status(&self, id: usize) -> Status {
        let n = &self.nodes[id];
        if n.failed {
            Status::Fail
        } else if n.skipped {
            Status::Skip
        } else {
            Status::Pass
        }
    }

    /// Ends a node: records its result.
    fn end(&mut self, id: usize) -> Status {
        let status = self.status(id);
        if !self.quiet {
            self.stream.write(&Record::Result {
                path: self.nodes[id].path.clone(),
                status,
            });
        }
        status
    }

    /// Gives the run what a thread recorded of a step: its reports, in
    /// order, each panic's text printed among them, and the panic that ended
    /// it, if one did.
    fn give(&mut self, ran: Ran) -> Option<Box<dyn Any + Send>> {
        for r in ran.reports {
            match r {
                Report::Message(id, text) => self.message(id, text),
                Report::Fail(id) => self.fail(id),
                Report::Skip(id) => self.skip(id),
                Report::Panic(text) => eprint!("{text}"),
            }
        }
        ran.panic
    }
}

/// What a step of an archive's that a thread ran reported.
enum Report {
    Message(usize, String),
    Fail(usize),
    Skip(usize),
    /// What the panic hook would have printed of a panic on the thread, as
    /// it struck, which the run prints to stderr, as it gives the step.
    Panic(String),
}

/// What a thread recorded of a step it ran: what the step reported, and the
/// panic that ended it, if one did.
#[derive(Default)]
struct Ran {
    reports: Vec<Report>,
    panic: Option<Box<dyn Any + Send>>,
}

/// What a thread that runs an archive knows of the archive's nodes, from
/// the node `base`, the archive's, and what the step it runs reported.
struct Local {
    base: usize,
    nodes: Vec<LocalNode>,
    reports: Vec<Report>,
}

/// One of an archive's nodes, as the thread that runs the archive knows
/// it. Its failures are those of the nodes below it, all of which the
/// thread runs.
struct LocalNode {
    parent: Option<usize>,
    selected: bool,
    failed: bool,
}

impl Local {
    fn node(&mut self, id: usize) -> &mut LocalNode {
        &mut self.nodes[id - self.base]
    }

    /// Adds a report of the step, after the panics the hook deferred on
    /// the thread before it.
    fn report(&mut self, r: Report) {
        self.deferred();
        self.reports.push(r);
    }

    /// Adds the panics the hook deferred on the thread, in order, to the
    /// step's reports.
    fn deferred(&mut self) {
        DEFERRED.with(|d| {
            self.reports
                .extend(d.borrow_mut().drain(..).map(Report::Panic));
        });
    }
}

impl Sink for Local {
    fn message(&mut self, id: usize, text: String) {
        self.report(Report::Message(id, text));
    }

    fn fail(&mut self, id: usize) {
        let mut at = Some(id);
        while let Some(id) = at.filter(|&id| id >= self.base) {
            self.node(id).failed = true;
            at = self.node(id).parent;
        }
        self.report(Report::Fail(id));
    }

    fn skip(&mut self, id: usize) {
        self.report(Report::Skip(id));
    }

    fn failed(&self, id: usize) -> bool {
        self.nodes[id - self.base].failed
    }
}

/// The handle through which a node that is no hypercase reports: the run
/// itself, a corpus, an archive, a variant, the corpus checks, or a corpus
/// check. Go: the node's testing.T, of which it has the methods that write
/// a message, fail or skip, and Failed.
pub(crate) struct NodeRun<'a> {
    run: &'a mut dyn Sink,
    id: usize,
}

impl NodeRun<'_> {
    /// Logs a message about the node. Go: t.Logf.
    pub(crate) fn log(&mut self, msg: fmt::Arguments<'_>) {
        self.run.message(self.id, msg.to_string());
    }

    /// Fails the node with a message, which is no hypercase's note: an error
    /// of the run, an archive's or a check's. Go: t.Errorf.
    pub(crate) fn error(&mut self, msg: fmt::Arguments<'_>) {
        self.run.message(self.id, msg.to_string());
        self.run.fail(self.id);
    }

    /// Fails the node with notes that [`report`](crate::closing::report)
    /// words, as a variant's are. Go: report, through the node's t.Errorf.
    pub(crate) fn fail(&mut self, f: HypercaseFailure) {
        self.run.message(self.id, f.text().to_string());
        self.run.fail(self.id);
    }

    /// Skips the node, saying why. What does the skipping returns at once.
    /// Go: t.Skipf.
    pub(crate) fn skip(&mut self, reason: fmt::Arguments<'_>) {
        self.run.message(self.id, reason.to_string());
        self.run.skip(self.id);
    }

    /// Whether the node, or one below it, failed. Go: t.Failed.
    pub(crate) fn failed(&self) -> bool {
        self.run.failed(self.id)
    }
}

/// The handle through which a hypercase reports. Its one way to fail is a
/// [`HypercaseFailure`], so a hypercase fails only with notes that
/// [`report`](crate::closing::report) words. Go: the hypercase's testing.T, of
/// which it has report's t.Errorf, t.Logf, t.Skipf and t.Failed.
pub(crate) struct HypercaseRun<'a> {
    run: &'a mut dyn Sink,
    id: usize,
}

impl HypercaseRun<'_> {
    /// Fails the hypercase with notes that report words. Go: report, through the
    /// hypercase's t.Errorf.
    pub(crate) fn fail(&mut self, f: HypercaseFailure) {
        self.run.message(self.id, f.text().to_string());
        self.run.fail(self.id);
    }

    /// Logs a message about the hypercase. Go: t.Logf.
    pub(crate) fn log(&mut self, msg: fmt::Arguments<'_>) {
        self.run.message(self.id, msg.to_string());
    }

    /// Skips the hypercase, saying why. What does the skipping returns at once.
    /// Go: t.Skipf.
    pub(crate) fn skip(&mut self, reason: fmt::Arguments<'_>) {
        self.run.message(self.id, reason.to_string());
        self.run.skip(self.id);
    }

    /// Whether the hypercase failed. Go: t.Failed.
    pub(crate) fn failed(&self) -> bool {
        self.run.failed(self.id)
    }
}

/// The archives of one corpus, which a plan of concurrent inputs runs at
/// once, by their places in the plan's list of archives.
struct Group {
    archives: Range<usize>,
    /// The threads have run the group's archives.
    ran: bool,
}

/// What a session of a plan of concurrent inputs knows of its archives.
struct AtOnce<S> {
    /// The most archives that run at once.
    threads: usize,
    archives: Vec<Segment<S>>,
    /// The shape of each of the plan's entries, which an archive's steps,
    /// added again, must have.
    shapes: Vec<(u8, usize)>,
    groups: Vec<Group>,
    /// The group each entry of an archive is in.
    group: Vec<Option<usize>>,
    /// What the threads recorded of each entry of the groups they ran,
    /// until the run gives it.
    ran: Vec<Option<Ran>>,
}

/// A plan as it runs.
struct Session<S> {
    state: S,
    run: RunState,
    /// The plan's entries; each is taken when the run reaches it.
    entries: Vec<Option<Entry<S>>>,
    /// The entry the run reaches next.
    cursor: usize,
    /// Each test's entry, in the order of the run.
    tests: Vec<usize>,
    /// For a plan of concurrent inputs, its archives.
    at_once: Option<AtOnce<S>>,
}

/// The run that is running, on the main thread, where libtest-mimic runs
/// each test, whose function, which must be Send, reaches it by its index.
trait Driver {
    fn test(&mut self, k: usize) -> Result<Completion, Failed>;
    fn finish(&mut self) -> bool;
}

thread_local! {
    static SESSION: RefCell<Option<Box<dyn Driver>>> = const { RefCell::new(None) };
}

/// The environment variable that gives Rust's own test harness its
/// threads, where `--test-threads` doesn't.
const THREADS_ENV: &str = "RUST_TEST_THREADS";

/// How many archives a plan of concurrent inputs runs at once: `flag`, the
/// harness's `--test-threads`, or, without it, the number [`THREADS_ENV`]
/// gives, or, without that, as many as
/// [`std::thread::available_parallelism`] counts. It panics, saying why,
/// where the one it takes gives no whole number of 1 or more, or the
/// machine's parallelism can't be counted.
fn archive_threads(flag: Option<usize>) -> usize {
    if let Some(n) = flag {
        assert!(
            n > 0,
            "a plan of concurrent inputs runs its archives on --test-threads threads, and 0 runs none: give 1 or more"
        );
        return n;
    }
    if let Some(v) = std::env::var_os(THREADS_ENV) {
        return v
            .to_str()
            .and_then(|s| s.parse().ok())
            .filter(|&n| n > 0)
            .unwrap_or_else(|| {
                panic!(
                    "a plan of concurrent inputs runs its archives on {THREADS_ENV} threads, which is {v:?}: give a whole number, 1 or more"
                )
            });
    }
    std::thread::available_parallelism()
        .unwrap_or_else(|err| {
            panic!(
                "a plan of concurrent inputs runs as many archives at once as --test-threads gives, or, without it, {THREADS_ENV}, or, without that, as many as std::thread::available_parallelism counts, which failed: {err}. Give --test-threads or {THREADS_ENV}"
            )
        })
        .get()
}

impl<S: Sync + 'static> Session<S> {
    /// The session of a plan, whose root's state so far is `root`, and its
    /// tests for libtest-mimic. The harness runs a test the selection
    /// selects, every node above one, a node with no test below it that
    /// the selection selects as it would a test of the node's path, and
    /// the run's root. A plan of concurrent inputs runs as many archives at
    /// once as [`archive_threads`] counts, from `threads`, the harness's
    /// `--test-threads`. A listing runs no archive, so it counts no threads.
    fn new(
        plan: Plan<S>,
        root: NodeState,
        stream: Stream,
        sel: &Selection,
        threads: Option<usize>,
    ) -> (Session<S>, Vec<Trial>) {
        let Plan {
            state,
            steps:
                Steps {
                    nodes,
                    mut entries,
                    current,
                    ..
                },
            archives,
            concurrent,
        } = plan;
        assert!(
            current == 0,
            "the plan leaves {} open",
            nodes[current].path.join("/")
        );
        entries.push(Entry::End(0));
        let mut selected = vec![false; nodes.len()];
        let mut has_tests = vec![false; nodes.len()];
        // Each node comes after the node it is below.
        for id in (1..nodes.len()).rev() {
            let n = &nodes[id];
            let name = n.path.join("/");
            selected[id] =
                selected[id] || sel.selects(&name) && (n.kind.is_test() || !has_tests[id]);
            let parent = n.parent.expect("a node below the root");
            has_tests[parent] |= has_tests[id] || n.kind.is_test();
            selected[parent] |= selected[id];
        }
        selected[0] = true;
        let mut states: Vec<NodeState> = nodes
            .into_iter()
            .zip(selected)
            .map(|(n, selected)| NodeState {
                kind: n.kind,
                parent: n.parent,
                path: n.path,
                selected,
                failed: false,
                skipped: false,
            })
            .collect();
        states[0] = NodeState {
            selected: true,
            ..root
        };
        let quiet = sel.listing();
        let mut tests = Vec::new();
        let mut trials = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            if let Entry::Hypercase(id, _) | Entry::Check(id, _) = e {
                let k = tests.len();
                tests.push(i);
                trials.push(Trial::ignorable_test(
                    states[*id].path.join("/"),
                    move || drive(k),
                ));
            }
        }
        let at_once = (concurrent && !quiet).then(|| {
            let threads = archive_threads(threads);
            let mut groups: Vec<Group> = Vec::new();
            let mut group = vec![None; entries.len()];
            for (a, seg) in archives.iter().enumerate() {
                let corpus = states[seg.archive()].parent;
                match groups.last_mut() {
                    Some(g) if states[archives[g.archives.start].archive()].parent == corpus => {
                        g.archives.end = a + 1;
                    }
                    _ => groups.push(Group {
                        archives: a..a + 1,
                        ran: false,
                    }),
                }
                for g in &mut group[seg.entries.clone()] {
                    *g = Some(groups.len() - 1);
                }
            }
            AtOnce {
                threads,
                shapes: entries.iter().map(Entry::shape).collect(),
                ran: entries.iter().map(|_| None).collect(),
                archives,
                groups,
                group,
            }
        });
        let session = Session {
            state,
            run: RunState {
                nodes: states,
                stream,
                quiet,
                test: None,
            },
            entries: entries.into_iter().map(Some).collect(),
            cursor: 0,
            tests,
            at_once,
        };
        (session, trials)
    }

    /// The entry of the first test from the `k`th that the harness runs,
    /// or the end of the run.
    fn next_test(&self, k: usize) -> usize {
        self.tests[k..]
            .iter()
            .copied()
            .find(|&e| {
                let id = match &self.entries[e] {
                    Some(Entry::Hypercase(id, _) | Entry::Check(id, _)) => *id,
                    _ => return false,
                };
                self.run.nodes[id].selected
            })
            .unwrap_or(self.entries.len())
    }

    /// Runs the entries up to `target`: the work of each node the harness
    /// runs, and the end of each such node. A test before `target` is one
    /// the harness doesn't run.
    fn run_until(&mut self, target: usize) {
        while self.cursor < target {
            let i = self.cursor;
            self.reach(i);
            let e = self.entries[i].take();
            self.cursor += 1;
            match e {
                Some(Entry::Work(id, f)) if self.run.nodes[id].selected => match self.recorded(i) {
                    Some(ran) => {
                        if let Some(payload) = self.run.give(ran) {
                            panic::resume_unwind(payload);
                        }
                    }
                    None => f(
                        &self.state,
                        &mut NodeRun {
                            run: &mut self.run,
                            id,
                        },
                    ),
                },
                Some(Entry::End(id)) if self.run.nodes[id].selected => {
                    self.run.end(id);
                }
                _ => {}
            }
        }
    }

    /// Readies the entry `i`: in a plan of concurrent inputs, an entry of
    /// an archive whose corpus's archives haven't run yet runs them, each
    /// on a thread of its own, named after it, with a stack of
    /// [`ARCHIVE_STACK`], no more at once than the plan's threads. Every
    /// thread's record is kept, so no step runs twice: an archive whose
    /// thread panicked outside its steps, or that hypercase couldn't start
    /// a thread for, runs none of them, and its first test gives the panic,
    /// or why, as [`Lost::record`] says.
    fn reach(&mut self, i: usize) {
        let Some(at) = &mut self.at_once else {
            return;
        };
        let Some(g) = at.group[i] else {
            return;
        };
        if at.groups[g].ran {
            return;
        }
        at.groups[g].ran = true;
        let archives = &at.archives[at.groups[g].archives.clone()];
        let (state, nodes, shapes) = (&self.state, &self.run.nodes[..], &at.shapes[..]);
        let todo: Vec<&Segment<S>> = archives
            .iter()
            .filter(|seg| nodes[seg.archive()].selected)
            .collect();
        defer_panics();
        let ran: Vec<(&Segment<S>, Result<Vec<Ran>, Lost>)> = std::thread::scope(|s| {
            // Each thread says when it ends, which frees its place.
            let (ended, end) = mpsc::channel();
            let mut threads = Vec::with_capacity(todo.len());
            let mut running = 0;
            for &seg in &todo {
                if running == at.threads {
                    end.recv().expect("a thread that ends");
                    running -= 1;
                }
                let ended = ended.clone();
                let path = nodes[seg.archive()].path.join("/");
                let thread = std::thread::Builder::new()
                    .name(path.clone())
                    .stack_size(archive_stack())
                    .spawn_scoped(s, move || {
                        DEFERS.with(|d| d.set(true));
                        let ran = panic::catch_unwind(AssertUnwindSafe(|| {
                            run_archive(state, seg, nodes, shapes)
                        }))
                        .map_err(|payload| Lost {
                            payload,
                            printed: DEFERRED.with(RefCell::take),
                        });
                        let _ = ended.send(());
                        ran
                    })
                    .map_err(|err| Lost {
                        payload: Box::new(format!(
                            "hypercase couldn't start a thread to run the archive {path}: {err}"
                        )),
                        printed: Vec::new(),
                    });
                running += usize::from(thread.is_ok());
                threads.push((seg, thread));
            }
            threads
                .into_iter()
                .map(|(seg, t)| {
                    let ran = t.and_then(|t| {
                        t.join()
                            .unwrap_or_else(|payload| panic::resume_unwind(payload))
                    });
                    (seg, ran)
                })
                .collect()
        });
        for (seg, ran) in ran {
            match ran {
                Ok(rans) => {
                    for (k, r) in rans.into_iter().enumerate() {
                        at.ran[seg.entries.start + k] = Some(r);
                    }
                }
                Err(lost) => lost.record(seg, nodes, shapes, &mut at.ran),
            }
        }
    }

    /// What a thread recorded of the entry `i`, if one ran it.
    fn recorded(&mut self, i: usize) -> Option<Ran> {
        self.at_once.as_mut()?.ran[i].take()
    }
}

/// The stack of each thread that runs an archive: 8 MiB, the main thread's
/// on Linux and macOS, where a plan of one archive at a time runs its hypercases.
const ARCHIVE_STACK: usize = 8 << 20;

#[cfg(test)]
thread_local! {
    /// The stack a test of the harness's gives each archive's thread that
    /// a run on the test's thread starts, in place of [`ARCHIVE_STACK`].
    static TEST_STACK: Cell<Option<usize>> = const { Cell::new(None) };
}

/// The stack of each thread that runs an archive: [`ARCHIVE_STACK`], or,
/// in a test of the harness's, the one [`TEST_STACK`] gives.
fn archive_stack() -> usize {
    #[cfg(test)]
    if let Some(stack) = TEST_STACK.with(Cell::get) {
        return stack;
    }
    ARCHIVE_STACK
}

thread_local! {
    /// The thread runs an archive, so the hook defers what a panic on it
    /// prints: see [`defer_panics`].
    static DEFERS: Cell<bool> = const { Cell::new(false) };
    /// What the hook deferred on the thread, in order, until a step's
    /// reports take it.
    static DEFERRED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Installs, once, the panic hook that defers what a panic on a thread that
/// runs an archive prints, as [`hook_text`] words it, to where the run gives
/// the step it struck in: the run prints it then, as a plan of one archive
/// at a time prints it as it strikes. A panic hypercase catches as it
/// catches the package's code prints nothing anyway, and a panic on any
/// other thread goes to the hook that was in place.
fn defer_panics() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let prev = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if DEFERS.with(Cell::get) && !crate::run::catching_now() {
                let text = hook_text(info);
                DEFERRED.with(|d| d.borrow_mut().push(text));
                return;
            }
            prev(info);
        }));
    });
}

/// What the panic hook std installs prints of a panic, in its form, as
/// RUST_BACKTRACE asks, which std reads to choose it: the thread, where the
/// panic struck, and its message; then, where RUST_BACKTRACE is unset or 0,
/// std's note on backtraces, with the first panic whose text this gives;
/// where it is full, a backtrace in std's full form; and otherwise, one in
/// std's short form, and std's note on the details that form leaves out.
/// The backtrace is captured here, so its frames aren't those std prints.
/// std's own choice, `std::panic::get_backtrace_style`, isn't stable.
fn hook_text(info: &PanicHookInfo<'_>) -> String {
    /// The note on backtraces has been given.
    static NOTED: AtomicBool = AtomicBool::new(false);
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("<unnamed>");
    let at = info.location().expect("where the panic struck");
    let payload = info.payload();
    let msg = match (
        payload.downcast_ref::<&str>(),
        payload.downcast_ref::<String>(),
    ) {
        (Some(s), _) => s,
        (_, Some(s)) => s.as_str(),
        _ => "Box<dyn Any>",
    };
    let mut text = format!("\nthread '{name}' panicked at {at}:\n{msg}\n");
    match std::env::var_os("RUST_BACKTRACE") {
        Some(v) if v == "full" => {
            text.push_str(&format!("stack backtrace:\n{:#}", Backtrace::force_capture()));
        }
        Some(v) if v != "0" => text.push_str(&format!(
            "stack backtrace:\n{}note: Some details are omitted, run with `RUST_BACKTRACE=full` for a verbose backtrace.\n",
            Backtrace::force_capture()
        )),
        _ if !NOTED.swap(true, Ordering::Relaxed) => text.push_str(
            "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n",
        ),
        _ => {}
    }
    text
}

/// What a thread that ran an archive left where it panicked outside the
/// archive's steps, as it added them again: the panic, and what the hook
/// deferred of it. Where hypercase couldn't start the thread, the payload
/// says why, and nothing was deferred.
struct Lost {
    payload: Box<dyn Any + Send>,
    printed: Vec<String>,
}

impl Lost {
    /// Records, in `ran`, that none of the archive `seg`'s steps ran: its
    /// work runs nothing, its first test the harness runs gives the panic,
    /// printing what the hook deferred of it, and each later test fails
    /// with the panic's message. An archive with no test the harness runs
    /// gives the panic as its first work. `nodes` are the run's nodes, and
    /// `shapes` the plan's entries' shapes.
    fn record(
        self,
        seg: &Segment<impl Sized>,
        nodes: &[NodeState],
        shapes: &[(u8, usize)],
        ran: &mut [Option<Ran>],
    ) {
        let message = crate::run::panic_text(&*self.payload);
        let selected = |e: usize| nodes[shapes[e].1].selected;
        // A hypercase's shape is 1, and a check's, which no archive has, 2.
        let test = |e: usize| matches!(shapes[e].0, 1 | 2) && selected(e);
        let gives = seg
            .entries
            .clone()
            .find(|&e| test(e))
            .or_else(|| {
                seg.entries
                    .clone()
                    .find(|&e| shapes[e].0 == 0 && selected(e))
            })
            .expect("a step of the archive that the harness runs");
        let mut lost = Some(self);
        for e in seg.entries.clone() {
            ran[e] = Some(match lost.take_if(|_| e == gives) {
                Some(Lost { payload, printed }) => Ran {
                    reports: printed.into_iter().map(Report::Panic).collect(),
                    panic: Some(payload),
                },
                None if test(e) => Ran {
                    reports: Vec::new(),
                    panic: Some(Box::new(message.clone())),
                },
                None => Ran::default(),
            });
        }
    }
}

/// Runs an archive's steps on the thread that runs the archive: adds them
/// again, there, and runs them in order, each its plan's harness runs,
/// recording what each reported and the panic that ended it, if one did.
/// `nodes` are the run's nodes, and `shapes` the plan's entries' shapes.
fn run_archive<S>(
    state: &S,
    seg: &Segment<S>,
    nodes: &[NodeState],
    shapes: &[(u8, usize)],
) -> Vec<Ran> {
    let archive = seg.archive();
    let mut steps = Steps {
        nodes: nodes[seg.nodes.clone()]
            .iter()
            .map(|n| Info {
                kind: n.kind,
                parent: n.parent,
                path: n.path.clone(),
            })
            .collect(),
        base: archive,
        entries: Vec::new(),
        current: archive,
        floor: archive,
        seen: HashSet::new(),
        again: Some(archive + 1),
    };
    (seg.build)(&mut steps);
    assert!(
        steps.current == archive && steps.again == Some(seg.nodes.end),
        "the steps of the archive {} differ from its plan",
        nodes[archive].path.join("/")
    );
    steps.floor = 0;
    steps.end();
    let got: Vec<(u8, usize)> = steps.entries.iter().map(Entry::shape).collect();
    assert!(
        got == shapes[seg.entries.clone()],
        "the steps of the archive {} differ from its plan",
        nodes[archive].path.join("/")
    );
    let mut local = Local {
        base: archive,
        nodes: nodes[seg.nodes.clone()]
            .iter()
            .map(|n| LocalNode {
                parent: n.parent,
                selected: n.selected,
                failed: false,
            })
            .collect(),
        reports: Vec::new(),
    };
    let mut out = Vec::with_capacity(steps.entries.len());
    for e in steps.entries {
        let mut ran = Ran::default();
        match e {
            Entry::Work(id, f) if local.node(id).selected => {
                let run = &mut local;
                if let Err(payload) =
                    panic::catch_unwind(AssertUnwindSafe(|| f(state, &mut NodeRun { run, id })))
                {
                    ran.panic = Some(payload);
                }
            }
            Entry::Hypercase(id, f) if local.node(id).selected => {
                let run = &mut local;
                if let Err(payload) = panic::catch_unwind(AssertUnwindSafe(|| {
                    f(state, &mut HypercaseRun { run, id })
                })) {
                    local.fail(id);
                    ran.panic = Some(payload);
                }
            }
            _ => {}
        }
        local.deferred();
        ran.reports = std::mem::take(&mut local.reports);
        out.push(ran);
    }
    out
}

impl<S: Sync + 'static> Driver for Session<S> {
    /// Runs the `k`th test: first what the run reaches before it, then its
    /// hypercase or check, and then, unless it panicked, what comes before the
    /// next test the harness runs. In a plan of concurrent inputs, a hypercase
    /// a thread ran gives the run what it reported.
    fn test(&mut self, k: usize) -> Result<Completion, Failed> {
        let e = self.tests[k];
        self.run_until(e);
        self.reach(e);
        self.cursor = e + 1;
        let entry = self.entries[e].take().expect("a test runs once");
        let id = match &entry {
            Entry::Hypercase(id, _) | Entry::Check(id, _) => *id,
            _ => unreachable!("a test's entry is a hypercase's or a check's"),
        };
        self.run.test = Some((id, Vec::new()));
        let ran = match self.recorded(e) {
            Some(ran) => self.run.give(ran).map_or(Ok(()), Err),
            None => {
                let (state, run) = (&self.state, &mut self.run);
                panic::catch_unwind(AssertUnwindSafe(|| match entry {
                    Entry::Hypercase(id, f) => f(state, &mut HypercaseRun { run, id }),
                    Entry::Check(id, f) => f(state, &mut NodeRun { run, id }),
                    _ => unreachable!(),
                }))
            }
        };
        let (_, messages) = self.run.test.take().expect("the test's messages");
        if let Err(payload) = ran {
            // The test fails as libtest-mimic fails a test that panics, and
            // what comes after it runs before the next test, or once the
            // last is over.
            self.run.fail(id);
            self.run.end(id);
            panic::resume_unwind(payload);
        }
        let status = self.run.end(id);
        let text = messages.join("\n");
        let outcome = match status {
            Status::Fail if text.is_empty() => Err(Failed::without_message()),
            Status::Fail => Err(text.into()),
            Status::Skip => Ok(Completion::Ignored {
                reason: (!text.is_empty()).then_some(text),
            }),
            Status::Pass => {
                for m in messages {
                    println!("{m}");
                }
                Ok(Completion::Completed)
            }
        };
        let next = self.next_test(k + 1);
        self.run_until(next);
        outcome
    }

    /// Runs what is left of the run, and returns whether it failed.
    fn finish(&mut self) -> bool {
        self.run_until(self.entries.len());
        self.run.nodes[0].failed
    }
}

/// Runs the `k`th test of the session that is running.
fn drive(k: usize) -> Result<Completion, Failed> {
    SESSION.with(|s| {
        s.borrow_mut()
            .as_mut()
            .expect("a test of hypercase's harness runs on the thread that runs the harness")
            .test(k)
    })
}

/// Runs a corpus test target's harness, with the process's arguments and
/// the record stream [`records::ENV`](crate::records::ENV) names, and exits
/// the process with its status.
///
/// `plan` plans the run: it reports on the run's root, through the
/// [`NodeRun`] it is given, what it finds before any hypercase runs, and returns
/// the plan of the rest.
pub(crate) fn main<S: Sync + 'static>(
    plan: impl FnOnce(&mut NodeRun<'_>, &Selection) -> Plan<S>,
) -> ! {
    let code = execute(Arguments::from_args(), Stream::from_env(), plan);
    std::process::exit(code)
}

/// Runs a corpus test target's harness as [`main`] does, with `args` in
/// place of the process's arguments, the first naming the program, and
/// returns the status [`main`] exits the process with.
#[cfg(feature = "testkit")]
pub(crate) fn run<S: Sync + 'static>(
    args: &[&str],
    plan: impl FnOnce(&mut NodeRun<'_>, &Selection) -> Plan<S>,
) -> i32 {
    execute(Arguments::from_iter(args), Stream::from_env(), plan)
}

/// Runs the harness, as [`main`] does, with `args` and `stream`, and
/// returns the status the process exits with: 101, as libtest-mimic's, when
/// a test or another node failed, and 0 when none did, or the harness only
/// lists its tests.
fn execute<S: Sync + 'static>(
    mut args: Arguments,
    stream: Stream,
    plan: impl FnOnce(&mut NodeRun<'_>, &Selection) -> Plan<S>,
) -> i32 {
    let threads = args.test_threads;
    // The tests run in order, on this thread, where the run's state is.
    args.test_threads = Some(1);
    let sel = Selection { args: args.clone() };
    let mut run = RunState {
        nodes: vec![NodeState {
            kind: Kind::Root,
            parent: None,
            path: Vec::new(),
            selected: true,
            failed: false,
            skipped: false,
        }],
        stream,
        quiet: sel.listing(),
        test: None,
    };
    let plan = plan(
        &mut NodeRun {
            run: &mut run,
            id: 0,
        },
        &sel,
    );
    let RunState {
        mut nodes, stream, ..
    } = run;
    let root = nodes.swap_remove(0);
    let (mut session, trials) = Session::new(plan, root, stream, &sel, threads);
    if sel.listing() {
        let _ = libtest_mimic::run(&args, trials);
        return 0;
    }
    let first = session.next_test(0);
    session.run_until(first);
    SESSION.with(|s| *s.borrow_mut() = Some(Box::new(session)));
    let conclusion = libtest_mimic::run(&args, trials);
    let mut session = SESSION
        .with(|s| s.borrow_mut().take())
        .expect("the session the harness ran");
    let failed = session.finish();
    if conclusion.has_failed() || failed {
        101
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::Write;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    use super::*;
    use crate::records;

    /// A record stream in memory.
    #[derive(Clone, Default)]
    struct Memory(Rc<RefCell<Vec<u8>>>);

    impl Write for Memory {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Memory {
        fn records(&self) -> Vec<Record> {
            records::parse(std::str::from_utf8(&self.0.borrow()).unwrap()).unwrap()
        }
    }

    /// A file libtest-mimic writes its output to, so a test's output stays
    /// out of the test's, removed when dropped.
    struct Log(PathBuf);

    impl Log {
        fn new() -> Log {
            static N: AtomicUsize = AtomicUsize::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            Log(std::env::temp_dir()
                .join(format!("hypercase-harness-{}-{n}.log", std::process::id())))
        }

        fn text(&self) -> String {
            std::fs::read_to_string(&self.0).unwrap_or_default()
        }
    }

    impl Drop for Log {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// What a run of the harness left: its status, its records, and
    /// libtest-mimic's output.
    #[derive(Debug, PartialEq)]
    struct Done {
        code: i32,
        records: Vec<Record>,
        output: String,
    }

    fn execute_with<S: Sync + 'static>(
        args: &[&str],
        plan: impl FnOnce(&mut NodeRun<'_>, &Selection) -> Plan<S>,
    ) -> Done {
        let log = Log::new();
        let path = log.0.to_str().unwrap().to_string();
        let mut argv = vec!["corpus", "--logfile", &path, "--color", "never"];
        argv.extend_from_slice(args);
        let mem = Memory::default();
        let stream = Stream::to("memory", Box::new(mem.clone()));
        let code = execute(Arguments::from_iter(argv), stream, plan);
        Done {
            code,
            records: mem.records(),
            output: log.text(),
        }
    }

    /// Runs the plan `plan` makes as [`execute_with`] does, and again as a
    /// plan of concurrent inputs, with one thread and with two, and returns
    /// the first run, once each of the others has reported the same, less
    /// libtest-mimic's timings.
    fn execute_both<S: Sync + 'static>(
        args: &[&str],
        plan: impl Fn(&mut NodeRun<'_>, &Selection) -> Plan<S>,
    ) -> Done {
        let one = execute_with(args, &plan);
        for threads in ["1", "2"] {
            let mut at_once_args = args.to_vec();
            at_once_args.extend(["--test-threads", threads]);
            let at_once = execute_with(&at_once_args, |root, sel| {
                let mut p = plan(root, sel);
                p.concurrent_inputs();
                p
            });
            assert_eq!(
                untimed(&at_once),
                untimed(&one),
                "the plan of concurrent inputs, on {threads} threads, reports otherwise"
            );
        }
        one
    }

    /// A run, less the time libtest-mimic says it took.
    fn untimed(d: &Done) -> Done {
        let output = d
            .output
            .lines()
            .map(|l| match l.find("; finished in ") {
                Some(i) => &l[..i],
                None => l,
            })
            .collect::<Vec<_>>()
            .join("\n");
        Done {
            code: d.code,
            records: d.records.clone(),
            output,
        }
    }

    /// `s` with each run of spaces made one, as libtest-mimic pads the
    /// names of the tests it lists to one width.
    fn spaced(s: &str) -> String {
        let mut out = String::new();
        for c in s.chars() {
            if !(c == ' ' && out.ends_with(' ')) {
                out.push(c);
            }
        }
        out
    }

    fn path(p: &str) -> Vec<String> {
        if p.is_empty() {
            return Vec::new();
        }
        p.split(' ').map(str::to_string).collect()
    }

    fn msg(p: &str, text: &str) -> Record {
        Record::Message {
            path: path(p),
            text: text.to_string(),
        }
    }

    fn res(p: &str, status: Status) -> Record {
        Record::Result {
            path: path(p),
            status,
        }
    }

    /// What ran, in order, as the plans below record it.
    type Order = Mutex<Vec<String>>;

    fn push(s: &Order, step: &str) {
        s.lock().unwrap().push(step.to_owned());
    }

    fn order(s: &Order) -> Vec<String> {
        s.lock().unwrap().clone()
    }

    /// A plan over two corpora: script, whose archive twice has a hypercase per
    /// test, echo and shout, and a variant with an echo hypercase, and whose
    /// archive blank has none; and grid, whose archive sheet has one hypercase.
    /// Then the corpus check coverage. Each step pushes its name onto the
    /// state, and the hypercases act as their names say.
    fn matrix(_: &mut NodeRun<'_>, _: &Selection) -> Plan<Order> {
        let mut p = Plan::new(Order::default());
        p.work(|s: &Order, root| {
            push(s, "plan script");
            root.log(format_args!("planned script"));
        });
        p.corpus("script");
        p.archive("twice", |a| {
            a.hypercase("echo", |s: &Order, c| {
                push(s, "echo");
                c.log(format_args!("echo ran"));
            });
            a.hypercase("shout", |s: &Order, c| {
                push(s, "shout");
                c.fail(HypercaseFailure::of_text("script/twice: shout fails"));
                c.log(format_args!("stack of the panic:\nat shout"));
            });
            a.variant(&InputId::variant("cycle"));
            a.work(|s: &Order, v| {
                push(s, "cycle before");
                assert!(!v.failed());
            });
            a.hypercase("echo", |s: &Order, c| {
                push(s, "cycle echo");
                c.skip(format_args!(
                    "script/twice/variant/cycle: echo's probe says the input isn't for it: no"
                ));
            });
            a.work(|s: &Order, v| {
                push(s, "cycle after");
                assert!(!v.failed(), "a skipped hypercase fails no variant");
            });
            a.end();
            a.work(|s: &Order, a| {
                assert_eq!(
                    a.failed(),
                    order(s).iter().any(|s| s == "shout"),
                    "shout, where it ran, fails the archive"
                );
                push(s, "twice write");
                a.log(format_args!("wrote twice"));
            });
        });
        p.archive("blank", |a| {
            a.work(|s: &Order, _| push(s, "blank write"));
        });
        p.end();
        p.work(|s: &Order, root| {
            push(s, "plan grid");
            root.log(format_args!("planned grid"));
        });
        p.corpus("grid");
        p.archive("sheet", |a| {
            a.hypercase("echo", |s: &Order, _| push(s, "grid echo"));
        });
        p.end();
        p.work(|s: &Order, root| {
            push(s, "applies");
            root.log(format_args!("ran {}", order(s).len()));
        });
        p.checks();
        p.check("coverage", |s: &Order, c| {
            push(s, "coverage");
            c.error(format_args!("the corpus check coverage fails: no"));
        });
        p.end();
        p.work(|s: &Order, _| push(s, "done"));
        p
    }

    /// The plan's hypercases and checks are tests named by their paths, as Go
    /// names its subtests below TestCorpus, and in the order of the run.
    #[test]
    fn tests_are_named_by_their_paths() {
        let ran = execute_both(&["--list"], matrix);
        assert_eq!(ran.code, 0);
        assert_eq!(ran.records, []);
        let listed: Vec<&str> = ran
            .output
            .lines()
            .filter_map(|l| l.strip_suffix(": test"))
            .collect();
        assert_eq!(
            listed,
            [
                "script/twice/echo",
                "script/twice/shout",
                "script/twice/variant/cycle/echo",
                "grid/sheet/echo",
                "checks/coverage",
            ]
        );
    }

    #[test]
    fn a_run_records_each_node_in_order() {
        let orders = Rc::new(RefCell::new(Vec::new()));
        let plan = |root: &mut NodeRun<'_>, sel: &Selection| {
            root.log(format_args!("found before planning"));
            let mut p = matrix(root, sel);
            let o = orders.clone();
            p.work(move |s: &Order, _| o.borrow_mut().push(self::order(s)));
            p.work(|_, root| root.log(format_args!("what ran, in order:\n  x")));
            p
        };
        let ran = execute_both(&[], plan);
        assert_eq!(ran.code, 101);
        let want = [
            "plan script",
            "echo",
            "shout",
            "cycle before",
            "cycle echo",
            "cycle after",
            "twice write",
            "blank write",
            "plan grid",
            "grid echo",
            "applies",
            "coverage",
            "done",
        ];
        // The plan ran one archive at a time, then as a plan of concurrent
        // inputs on one thread and on two, whose archives' steps can come
        // in any order, each archive's in its own.
        let orders = orders.borrow();
        assert_eq!(orders.len(), 3, "{orders:?}");
        assert_eq!(orders[0], want, "one archive at a time");
        let mut sorted = want;
        sorted.sort();
        for (threads, order) in ["1", "2"].iter().zip(&orders[1..]) {
            let mut order = order.clone();
            order.sort();
            assert_eq!(order, sorted, "concurrent inputs on {threads} threads");
        }
        use Status::*;
        assert_eq!(
            ran.records,
            [
                msg("", "found before planning"),
                msg("", "planned script"),
                msg("script twice echo", "echo ran"),
                res("script twice echo", Pass),
                msg("script twice shout", "script/twice: shout fails"),
                msg("script twice shout", "stack of the panic:\nat shout"),
                res("script twice shout", Fail),
                msg(
                    "script twice variant/cycle echo",
                    "script/twice/variant/cycle: echo's probe says the input isn't for it: no"
                ),
                res("script twice variant/cycle echo", Skip),
                res("script twice variant/cycle", Pass),
                msg("script twice", "wrote twice"),
                res("script twice", Fail),
                res("script blank", Pass),
                res("script", Fail),
                msg("", "planned grid"),
                res("grid sheet echo", Pass),
                res("grid sheet", Pass),
                res("grid", Pass),
                msg("", "ran 11"),
                msg("checks coverage", "the corpus check coverage fails: no"),
                res("checks coverage", Fail),
                res("checks", Fail),
                msg("", "what ran, in order:\n  x"),
                res("", Fail),
            ]
        );
        // A test carries its node's messages; a failure's and a skip's are
        // libtest-mimic's to show.
        let output = spaced(&ran.output);
        for want in [
            "test script/twice/echo ... ok",
            "test script/twice/shout ... FAILED",
            "test script/twice/variant/cycle/echo ... ignored (script/twice/variant/cycle: echo's probe says the input isn't for it: no)",
            "test checks/coverage ... FAILED",
            "---- script/twice/shout ----\nscript/twice: shout fails\nstack of the panic:\nat shout\n",
            "test result: FAILED. 2 passed; 2 failed; 1 ignored; 0 measured; 0 filtered out;",
        ] {
            assert!(output.contains(want), "{want:?} not in:\n{output}");
        }
    }

    /// The steps of one archive run in order, in a plan of one archive at
    /// a time and in a plan of concurrent inputs alike.
    #[test]
    fn an_archives_steps_run_in_order() {
        for concurrent in [false, true] {
            let order = Rc::new(RefCell::new(Vec::new()));
            let o = order.clone();
            execute_with(&["--test-threads", "2"], move |root, sel| {
                let mut p = matrix(root, sel);
                if concurrent {
                    p.concurrent_inputs();
                }
                p.work(move |s: &Order, _| *o.borrow_mut() = self::order(s));
                p
            });
            let twice: Vec<String> = order
                .borrow()
                .iter()
                .filter(|s| !matches!(s.as_str(), "blank write" | "plan script"))
                .take(6)
                .cloned()
                .collect();
            assert_eq!(
                twice,
                [
                    "echo",
                    "shout",
                    "cycle before",
                    "cycle echo",
                    "cycle after",
                    "twice write"
                ],
                "concurrent: {concurrent}"
            );
        }
    }

    /// A node that is no test fails the run, though every test passes.
    #[test]
    fn a_failed_node_fails_the_run() {
        let plan = |_: &mut NodeRun<'_>, _: &Selection| {
            let mut p = Plan::new(());
            p.corpus("script");
            p.archive("twice", |a| {
                a.hypercase("echo", |_, _| {});
                a.work(|_, a| {
                    a.error(format_args!(
                        "writing testdata/script/twice.txtar: the disk is full"
                    ))
                });
            });
            p.end();
            p
        };
        let ran = execute_both(&[], plan);
        assert_eq!(ran.code, 101);
        use Status::*;
        assert_eq!(
            ran.records,
            [
                res("script twice echo", Pass),
                msg(
                    "script twice",
                    "writing testdata/script/twice.txtar: the disk is full"
                ),
                res("script twice", Fail),
                res("script", Fail),
                res("", Fail),
            ]
        );
        assert!(
            spaced(&ran.output)
                .contains("test script/twice/echo ... ok\n\ntest result: ok. 1 passed; 0 failed;"),
            "{}",
            ran.output
        );
    }

    /// A run with no test runs its work and ends, and so does one whose
    /// planning finds the run fails before any hypercase.
    #[test]
    fn a_run_without_tests_runs_its_work() {
        let plan = |root: &mut NodeRun<'_>, _: &Selection| {
            root.error(format_args!(
                "the package registered no decl.Project.\nRegister the project."
            ));
            Plan::new(())
        };
        let ran = execute_both(&[], plan);
        assert_eq!(ran.code, 101);
        assert_eq!(
            ran.records,
            [
                msg(
                    "",
                    "the package registered no decl.Project.\nRegister the project."
                ),
                res("", Status::Fail),
            ]
        );
        assert!(ran.output.contains("running 0 tests"), "{}", ran.output);

        let plan = |_: &mut NodeRun<'_>, _: &Selection| {
            let mut p = Plan::new(());
            p.corpus("script");
            p.work(|_, c| c.log(format_args!("nothing to run")));
            p.end();
            p
        };
        let ran = execute_both(&[], plan);
        assert_eq!(ran.code, 0);
        assert_eq!(
            ran.records,
            [
                msg("script", "nothing to run"),
                res("script", Status::Pass),
                res("", Status::Pass),
            ]
        );
    }

    /// The harness's filter selects tests by their names, and the run
    /// reaches the nodes above them, and no others: the work of each of
    /// those runs, and the root's runs whatever the filter.
    #[test]
    fn a_filter_selects_tests_and_the_nodes_above_them() {
        let order = Rc::new(RefCell::new(Vec::new()));
        let plan = |root: &mut NodeRun<'_>, sel: &Selection| {
            assert!(sel.selects("script/twice/variant/cycle/echo"));
            assert!(!sel.selects("script/twice/echo"));
            let mut p = matrix(root, sel);
            let o = order.clone();
            p.work(move |s: &Order, _| *o.borrow_mut() = self::order(s));
            p
        };
        let ran = execute_both(&["variant/"], plan);
        assert_eq!(ran.code, 0);
        assert_eq!(
            *order.borrow(),
            [
                "plan script",
                "cycle before",
                "cycle echo",
                "cycle after",
                "twice write",
                "plan grid",
                "applies",
                "done",
            ]
        );
        use Status::*;
        assert_eq!(
            ran.records,
            [
                msg("", "planned script"),
                msg(
                    "script twice variant/cycle echo",
                    "script/twice/variant/cycle: echo's probe says the input isn't for it: no"
                ),
                res("script twice variant/cycle echo", Skip),
                res("script twice variant/cycle", Pass),
                msg("script twice", "wrote twice"),
                res("script twice", Pass),
                res("script", Pass),
                msg("", "planned grid"),
                msg("", "ran 7"),
                res("", Pass),
            ]
        );
        assert!(ran.output.contains("4 filtered out"), "{}", ran.output);
    }

    /// --exact and --skip select as the filter does, and a node with no
    /// test below it is selected as a test of its path would be.
    #[test]
    fn exact_and_skip_select_too() {
        let order = Rc::new(RefCell::new(Vec::new()));
        let plan = |root: &mut NodeRun<'_>, sel: &Selection| {
            let mut p = matrix(root, sel);
            let o = order.clone();
            p.work(move |s: &Order, _| *o.borrow_mut() = self::order(s));
            p
        };
        let ran = execute_both(&["--exact", "grid/sheet/echo"], plan);
        assert_eq!(ran.code, 0);
        assert_eq!(
            *order.borrow(),
            ["plan script", "plan grid", "grid echo", "applies", "done"]
        );

        let ran = execute_both(&["--skip", "twice", "--skip", "checks"], plan);
        assert_eq!(ran.code, 0);
        assert_eq!(
            *order.borrow(),
            [
                "plan script",
                "blank write",
                "plan grid",
                "grid echo",
                "applies",
                "done"
            ]
        );
        assert!(ran.records.contains(&res("script blank", Status::Pass)));
        assert!(!ran.records.iter().any(|r| matches!(r, Record::Result { path, .. } if path.first().is_some_and(|s| s == "checks"))));

        execute_both(&["script/blank"], plan);
        assert_eq!(
            *order.borrow(),
            ["plan script", "blank write", "plan grid", "applies", "done"]
        );
    }

    /// A listing runs no work and no test, and records nothing.
    #[test]
    fn a_listing_runs_nothing() {
        let plan = |root: &mut NodeRun<'_>, sel: &Selection| {
            assert!(sel.listing());
            root.error(format_args!("found before planning"));
            let mut p = Plan::new(());
            p.work(|_, _| panic!("a listing runs no work"));
            p.corpus("script");
            p.archive("twice", |a| {
                a.hypercase("echo", |_, _| panic!("a listing runs no test"));
            });
            p.end();
            p.work(|_, _| panic!("a listing runs nothing after"));
            p
        };
        let ran = execute_both(&["--list"], plan);
        assert_eq!(ran.code, 0);
        assert_eq!(ran.records, []);
        assert_eq!(ran.output, "script/twice/echo: test\n");
    }

    /// A test that panics fails, as libtest-mimic fails it, and the run
    /// goes on: the work after it runs before the next test, and the run's
    /// end once the last test is over.
    #[test]
    fn a_panicking_test_fails_and_the_run_goes_on() {
        let plan = |_: &mut NodeRun<'_>, _: &Selection| {
            let mut p = Plan::new(());
            p.corpus("script");
            p.archive("a", |a| {
                a.hypercase("echo", |_, c| {
                    c.log(format_args!("before the panic"));
                    panic!("not yet implemented");
                });
                a.work(|_, a| a.log(format_args!("a's work")));
            });
            p.archive("b", |b| {
                b.hypercase("echo", |_, _| panic!("again"));
                b.work(|_, b| b.log(format_args!("b's work")));
            });
            p.end();
            p
        };
        let ran = execute_both(&[], plan);
        assert_eq!(ran.code, 101);
        use Status::*;
        assert_eq!(
            ran.records,
            [
                msg("script a echo", "before the panic"),
                res("script a echo", Fail),
                msg("script a", "a's work"),
                res("script a", Fail),
                res("script b echo", Fail),
                msg("script b", "b's work"),
                res("script b", Fail),
                res("script", Fail),
                res("", Fail),
            ]
        );
        assert!(
            ran.output.contains("test panicked: not yet implemented"),
            "{}",
            ran.output
        );
    }

    /// Where the meeting `name` is: how many have come, and the condition
    /// each that comes waits on.
    #[derive(Default)]
    struct Meeting {
        came: Mutex<usize>,
        all: Condvar,
    }

    impl Meeting {
        /// Comes to the meeting, and waits until `count` have come, for
        /// `within` at most: whether they all came.
        fn meet(&self, count: usize, within: Duration) -> bool {
            let mut came = self.came.lock().unwrap();
            *came += 1;
            self.all.notify_all();
            let (came, _) = self
                .all
                .wait_timeout_while(came, within, |came| *came < count)
                .unwrap();
            *came >= count
        }
    }

    /// A plan over one corpus of `n` archives, each with one hypercase, which
    /// comes to a meeting of all `n` hypercases, and fails where they don't all
    /// come within `within`.
    fn meeting(
        n: usize,
        concurrent: bool,
        within: Duration,
    ) -> impl Fn(&mut NodeRun<'_>, &Selection) -> Plan<Meeting> {
        move |_, _| {
            let mut p = Plan::new(Meeting::default());
            if concurrent {
                p.concurrent_inputs();
            }
            p.corpus("script");
            for i in 0..n {
                p.archive(&format!("a{i}"), move |a| {
                    a.hypercase("meet", move |m: &Meeting, c| {
                        if !m.meet(n, within) {
                            c.fail(HypercaseFailure::of_text(&format!(
                                "the {n} hypercases that meet didn't all come: their inputs didn't run at once"
                            )));
                        }
                    });
                });
            }
            p.end();
            p
        }
    }

    /// A plan of concurrent inputs runs a corpus's archives at once: each
    /// archive's hypercase waits until every archive's hypercase has come.
    #[test]
    fn concurrent_inputs_run_at_once() {
        let ran = execute_with(
            &["--test-threads", "3"],
            meeting(3, true, Duration::from_secs(60)),
        );
        assert_eq!(ran.code, 0, "{}", ran.output);
        assert_eq!(
            ran.records.last(),
            Some(&res("", Status::Pass)),
            "{:?}",
            ran.records
        );
    }

    /// How many archives run at once, as [`counting`] counts them.
    #[derive(Default)]
    struct Count {
        now: AtomicUsize,
        most: AtomicUsize,
    }

    /// A plan of concurrent inputs over `archives` archives, which fails
    /// where more than `threads` of them run at once: where the largest
    /// count of archives whose work has begun and not ended is larger.
    fn counting(
        archives: usize,
        threads: usize,
    ) -> impl Fn(&mut NodeRun<'_>, &Selection) -> Plan<Count> {
        move |_, _| {
            let mut p = Plan::new(Count::default());
            p.concurrent_inputs();
            p.corpus("script");
            for i in 0..archives {
                p.archive(&format!("a{i}"), |a| {
                    a.work(|c: &Count, _| {
                        let now = c.now.fetch_add(1, Ordering::SeqCst) + 1;
                        c.most.fetch_max(now, Ordering::SeqCst);
                    });
                    a.hypercase("echo", |_, _| std::thread::yield_now());
                    a.work(|c: &Count, _| {
                        c.now.fetch_sub(1, Ordering::SeqCst);
                    });
                });
            }
            p.end();
            p.work(move |c: &Count, root| {
                let most = c.most.load(Ordering::SeqCst);
                if most > threads {
                    root.error(format_args!(
                        "{most} archives ran at once, on {threads} threads"
                    ));
                }
            });
            p
        }
    }

    /// No more archives run at once than the harness's threads.
    #[test]
    fn concurrent_inputs_run_on_the_threads_given() {
        for threads in [1, 2] {
            let ran = execute_with(
                &["--test-threads", &threads.to_string()],
                counting(6, threads),
            );
            assert_eq!(ran.code, 0, "{:?}", ran.records);
        }
    }

    /// Marks a process [`threads_child`] runs this test binary in, and
    /// gives [`the_threads_plan`] what to run: the count of archives that
    /// run at once, then the harness's arguments, each after a space.
    const THREADS_CHILD: &str = "HYPERCASE_HARNESS_THREADS";

    /// Runs [`meeting`] and [`counting`] in a process [`threads_child`]
    /// runs, as [`THREADS_CHILD`] asks: `n` archives' hypercases meet, and of
    /// `n + 1` archives, no more than `n` run at once. Anywhere else, it
    /// does nothing.
    #[test]
    fn the_threads_plan() {
        let Some(how) = std::env::var_os(THREADS_CHILD) else {
            return;
        };
        let how = how.into_string().expect("a UTF-8 run");
        let mut words = how.split(' ');
        let n: usize = words
            .next()
            .and_then(|w| w.parse().ok())
            .expect("a count of archives");
        let args: Vec<&str> = words.collect();
        let ran = execute_with(&args, meeting(n, true, Duration::from_secs(60)));
        assert_eq!(ran.code, 0, "{}", ran.output);
        let ran = execute_with(&args, counting(n + 1, n));
        assert_eq!(ran.code, 0, "{:?}", ran.records);
    }

    /// Runs [`the_threads_plan`] in a process of this test binary, as
    /// `how` asks, with [`THREADS_ENV`] set to `env`, or unset: whether it
    /// passed, and what it printed. The process's own harness has
    /// `--test-threads`, so it doesn't read [`THREADS_ENV`].
    fn threads_child(how: &str, env: Option<&str>) -> (bool, String) {
        let test = format!(
            "{}::the_threads_plan",
            module_path!().split_once("::").expect("a crate's module").1
        );
        let mut cmd = std::process::Command::new(std::env::current_exe().expect("the test binary"));
        cmd.args([test.as_str(), "--exact", "--test-threads=1", "--nocapture"])
            .env(THREADS_CHILD, how)
            .env_remove(THREADS_ENV)
            .stdin(std::process::Stdio::null());
        if let Some(v) = env {
            cmd.env(THREADS_ENV, v);
        }
        let out = cmd.output().expect("run the test binary");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(text.contains("running 1 test"), "{text}");
        (out.status.success(), text)
    }

    /// The machine's parallelism, as [`std::thread::available_parallelism`]
    /// counts it.
    fn parallelism() -> usize {
        std::thread::available_parallelism()
            .expect("the machine's parallelism")
            .get()
    }

    /// Without `--test-threads` or [`THREADS_ENV`], as many archives run at
    /// once as [`std::thread::available_parallelism`] counts.
    #[test]
    fn concurrent_inputs_run_on_the_machines_parallelism() {
        let (passed, text) = threads_child(&parallelism().to_string(), None);
        assert!(passed, "{text}");
    }

    /// Without `--test-threads`, as many archives run at once as
    /// [`THREADS_ENV`] gives: here, one more than the machine's
    /// parallelism, so that they meet shows the count is the environment's.
    #[test]
    fn concurrent_inputs_run_on_the_environments_threads() {
        let n = (parallelism() + 1).to_string();
        let (passed, text) = threads_child(&n, Some(&n));
        assert!(passed, "{text}");
    }

    /// `--test-threads` counts before [`THREADS_ENV`], which the run then
    /// doesn't read, so a value it would refuse makes no difference.
    #[test]
    fn the_flag_counts_before_the_environment() {
        let (passed, text) = threads_child("2 --test-threads 2", Some("two"));
        assert!(passed, "{text}");
    }

    /// A plan of concurrent inputs refuses a [`THREADS_ENV`] that gives no
    /// whole number of 1 or more, as it does `--test-threads 0`.
    #[test]
    fn concurrent_inputs_refuse_an_environment_without_threads() {
        for v in ["0", "two", ""] {
            let (passed, text) = threads_child("1", Some(v));
            assert!(!passed, "{v:?}: {text}");
            let want = format!(
                "a plan of concurrent inputs runs its archives on RUST_TEST_THREADS threads, which is {v:?}: give a whole number, 1 or more"
            );
            assert!(text.contains(&want), "{want:?} not in:\n{text}");
        }
    }

    /// An archive hypercase can't start a thread for runs none of its
    /// steps, and its test fails, saying why, as an archive whose thread
    /// panics outside its steps does: here, each archive's thread asks for
    /// a stack larger than any machine's memory.
    #[test]
    fn an_archive_without_a_thread_says_why() {
        TEST_STACK.with(|s| s.set(Some(1 << 50)));
        let ran = execute_with(&["--test-threads", "2"], |_, _| {
            let mut p = Plan::new(Order::default());
            p.concurrent_inputs();
            p.corpus("script");
            p.archive("a", |a| {
                a.hypercase("echo", |s: &Order, _| push(s, "a echo"));
                a.work(|s: &Order, _| push(s, "a write"));
            });
            p.archive("b", |b| {
                b.hypercase("echo", |s: &Order, _| push(s, "b echo"));
                b.work(|s: &Order, _| push(s, "b write"));
            });
            p.end();
            p.work(|s: &Order, root| root.log(format_args!("ran {:?}", order(s))));
            p
        });
        TEST_STACK.with(|s| s.set(None));
        assert_eq!(ran.code, 101);
        use Status::*;
        assert_eq!(
            ran.records,
            [
                res("script a echo", Fail),
                res("script a", Fail),
                res("script b echo", Fail),
                res("script b", Fail),
                res("script", Fail),
                msg("", "ran []"),
                res("", Fail),
            ]
        );
        for a in ["a", "b"] {
            let why = format!(
                "test panicked: hypercase couldn't start a thread to run the archive script/{a}: "
            );
            assert!(ran.output.contains(&why), "{}", ran.output);
        }
    }

    /// A plan of concurrent inputs refuses `--test-threads 0`, on which no
    /// archive would run.
    #[test]
    #[should_panic(
        expected = "a plan of concurrent inputs runs its archives on --test-threads threads, and 0 runs none: give 1 or more"
    )]
    fn concurrent_inputs_need_a_thread() {
        execute_with(
            &["--test-threads", "0"],
            meeting(1, true, Duration::from_secs(60)),
        );
    }

    /// A listing runs no archive, so a plan of concurrent inputs counts no
    /// threads to list its tests: it lists them under `--test-threads 0`,
    /// and under a [`THREADS_ENV`] of 0, which a run refuses.
    #[test]
    fn a_listing_counts_no_threads() {
        let (passed, text) = threads_child("1 --list", Some("0"));
        assert!(passed, "{text}");
        let ran = execute_with(
            &["--list", "--test-threads", "0"],
            meeting(2, true, Duration::from_secs(60)),
        );
        assert_eq!(ran.code, 0, "{}", ran.output);
        assert_eq!(ran.records, []);
        let listed: Vec<&str> = ran
            .output
            .lines()
            .filter_map(|l| l.strip_suffix(": test"))
            .collect();
        assert_eq!(listed, ["script/a0/meet", "script/a1/meet"]);
    }

    /// The archives of a corpus run one at a time where the harness has
    /// one thread, as they do without concurrent inputs: so the meeting of
    /// two never fills, whatever the time it waits, and the run fails
    /// rather than waiting on it forever.
    #[test]
    fn concurrent_inputs_on_one_thread_run_one_at_a_time() {
        for concurrent in [false, true] {
            let ran = execute_with(
                &["--test-threads", "1"],
                meeting(2, concurrent, Duration::from_millis(10)),
            );
            assert_eq!(ran.code, 101, "concurrent: {concurrent}");
            assert!(
                ran.records.contains(&msg(
                    "script a0 meet",
                    "the 2 hypercases that meet didn't all come: their inputs didn't run at once"
                )),
                "concurrent: {concurrent}: {:?}",
                ran.records
            );
        }
    }

    #[test]
    #[should_panic(
        expected = "the plan puts the Variant script/twice/variant/a/variant/b in a Variant"
    )]
    fn a_variant_belongs_to_an_archive() {
        let mut p = Plan::new(());
        p.corpus("script");
        p.archive("twice", |a| {
            a.variant(&InputId::variant("a"));
            a.variant(&InputId::variant("b"));
        });
    }

    #[test]
    #[should_panic(expected = "the plan ends the archive script/twice in its steps")]
    fn an_archives_steps_leave_it_to_the_plan_to_end() {
        let mut p = Plan::new(());
        p.corpus("script");
        p.archive("twice", |a| a.end());
    }

    #[test]
    #[should_panic(expected = "the plan names two nodes script/twice/echo")]
    fn a_plan_names_each_node_once() {
        let mut p = Plan::new(());
        p.corpus("script");
        p.archive("twice", |a| {
            a.hypercase("echo", |_, _| {});
            a.hypercase("echo", |_, _| {});
        });
    }

    #[test]
    #[should_panic(expected = "the plan ends its root")]
    fn a_plan_never_ends_its_root() {
        Plan::new(()).end();
    }

    #[test]
    #[should_panic(expected = "the plan leaves script/twice/variant/cycle open")]
    fn a_plan_ends_what_it_enters() {
        let mut p = Plan::new(());
        p.corpus("script");
        p.archive("twice", |a| a.variant(&InputId::variant("cycle")));
    }

    #[test]
    #[should_panic(expected = "the plan leaves script open")]
    fn a_plan_ends_each_corpus() {
        let plan = |_: &mut NodeRun<'_>, _: &Selection| {
            let mut p = Plan::new(());
            p.corpus("script");
            p.archive("twice", |_| {});
            p
        };
        execute_with(&[], plan);
    }

    #[test]
    #[should_panic(expected = "\"a/b\" can't name a node of the run")]
    fn a_segment_has_no_slash() {
        Plan::new(()).corpus("a/b");
    }

    /// A plan whose work panics, as only a bug of hypercase's makes it, in
    /// two archives: in a, after a hypercase that panics, and in b, after a hypercase
    /// that passes, each before another hypercase, then the archive's write,
    /// which logs the hypercases of its archive that ran. Each hypercase pushes its
    /// name onto the state.
    fn step_panics(concurrent: bool) -> impl Fn(&mut NodeRun<'_>, &Selection) -> Plan<Order> {
        move |_, _| {
            let mut p = Plan::new(Order::default());
            if concurrent {
                p.concurrent_inputs();
            }
            p.corpus("script");
            for name in ["a", "b"] {
                p.archive(name, move |a| {
                    a.hypercase("echo", move |s: &Order, _| {
                        push(s, &format!("{name} echo"));
                        if name == "a" {
                            panic!("a echo panics");
                        }
                    });
                    a.work(move |_, _| panic!("{name}'s step panics"));
                    a.hypercase("again", move |s: &Order, _| {
                        push(s, &format!("{name} again"))
                    });
                    a.work(move |s: &Order, a| {
                        let mut ran = order(s);
                        ran.retain(|step| step.starts_with(name));
                        a.log(format_args!("writes after {ran:?}"));
                    });
                });
            }
            p.end();
            p
        }
    }

    /// Where a step of hypercase's own panics, as only a bug of
    /// hypercase's makes it, a plan of concurrent inputs and one of one
    /// archive at a time part, and this records how, until
    /// sdboyer/hypercase#268 decides what both should do. One at a time,
    /// a step that comes after a hypercase that panicked panics as the next test
    /// begins, before its hypercase runs, and that hypercase doesn't run: a/again
    /// fails with a's step's panic, and has no result. At once, the
    /// archive's thread runs the hypercase anyway, before a's write, though the
    /// run reports a/again as one at a time does. A step that comes after a
    /// hypercase that passed panics in that hypercase's test, which fails as it ends,
    /// though its result says it passed, and the next hypercase runs: there, as
    /// in b, the two plans agree.
    #[test]
    fn a_panic_in_hypercases_own_step_parts_the_two_plans() {
        use Status::*;
        let records = |a_ran: &str| {
            vec![
                res("script a echo", Fail),
                msg("script a", a_ran),
                res("script a", Fail),
                res("script b echo", Pass),
                res("script b again", Pass),
                msg("script b", r#"writes after ["b echo", "b again"]"#),
                res("script b", Pass),
                res("script", Fail),
                res("", Fail),
            ]
        };
        let one = execute_with(&["--test-threads", "2"], step_panics(false));
        let at_once = execute_with(&["--test-threads", "2"], step_panics(true));
        assert_eq!((one.code, at_once.code), (101, 101));
        assert_eq!(one.records, records(r#"writes after ["a echo"]"#));
        assert_eq!(
            at_once.records,
            records(r#"writes after ["a echo", "a again"]"#)
        );
        for ran in [&one, &at_once] {
            for (test, panic) in [
                ("script/a/echo", "a echo panics"),
                ("script/a/again", "a's step panics"),
                ("script/b/echo", "b's step panics"),
            ] {
                let failed = format!("---- {test} ----\ntest panicked: {panic}\n");
                assert!(ran.output.contains(&failed), "{}", ran.output);
            }
        }
    }

    /// An archive whose thread panics outside the archive's steps, as it
    /// adds them again, runs none of them: its first test gives the panic,
    /// and its other tests fail with its message. Every other archive's
    /// record is kept, so the run runs none of their steps again, and gives
    /// their messages as their threads recorded them.
    #[test]
    fn an_archive_whose_thread_panics_leaves_the_others_records() {
        let plan = |_: &mut NodeRun<'_>, _: &Selection| {
            let calls = AtomicUsize::new(0);
            let mut p = Plan::new(Order::default());
            p.concurrent_inputs();
            p.corpus("script");
            p.archive("a", move |a| {
                let test = match calls.fetch_add(1, Ordering::Relaxed) {
                    0 => "echo",
                    _ => "shout",
                };
                a.hypercase(test, |s: &Order, _| push(s, "a echo"));
                a.hypercase("again", |s: &Order, _| push(s, "a again"));
            });
            p.archive("b", |b| {
                b.hypercase("echo", |s: &Order, c| {
                    push(s, "b echo");
                    c.log(format_args!("b echo ran"));
                });
                b.work(|s: &Order, b| {
                    push(s, "b write");
                    b.log(format_args!("wrote b"));
                });
            });
            p.end();
            p.work(|s: &Order, root| root.log(format_args!("ran {:?}", order(s))));
            p
        };
        let ran = execute_with(&["--test-threads", "2"], plan);
        assert_eq!(ran.code, 101);
        use Status::*;
        assert_eq!(
            ran.records,
            [
                res("script a echo", Fail),
                res("script a again", Fail),
                res("script a", Fail),
                msg("script b echo", "b echo ran"),
                res("script b echo", Pass),
                msg("script b", "wrote b"),
                res("script b", Pass),
                res("script", Fail),
                msg("", r#"ran ["b echo", "b write"]"#),
                res("", Fail),
            ]
        );
        let panicked = "test panicked: the steps of an archive add script/a/shout again where its plan has script/a/echo";
        assert_eq!(ran.output.matches(panicked).count(), 2, "{}", ran.output);
    }

    /// Each archive's thread has the stack the main thread has on Linux and
    /// macOS, where a plan of one archive at a time runs its hypercases: a hypercase
    /// that needs 4 MiB of it, twice what Rust gives a thread by default,
    /// passes.
    #[test]
    fn an_archives_thread_has_the_main_threads_stack() {
        /// Uses `kib` KiB of the thread's stack, in frames of 64 KiB.
        fn deep(kib: usize) -> u8 {
            let mut frame = [0u8; 64 << 10];
            std::hint::black_box(&mut frame);
            if kib <= 64 {
                frame[0]
            } else {
                deep(kib - 64).wrapping_add(frame[1])
            }
        }
        let ran = execute_with(&["--test-threads", "2"], |_, _| {
            let mut p = Plan::new(());
            p.concurrent_inputs();
            p.corpus("script");
            p.archive("deep", |a| {
                a.hypercase("echo", |_, _| {
                    std::hint::black_box(deep(4 << 10));
                })
            });
            p.end();
            p
        });
        assert_eq!(ran.code, 0, "{}", ran.output);
    }

    /// Each archive's thread is named after the archive.
    #[test]
    fn an_archives_thread_is_named_after_it() {
        let ran = execute_with(&["--test-threads", "2"], |_, _| {
            let mut p = Plan::new(());
            p.concurrent_inputs();
            p.corpus("script");
            for name in ["a", "b"] {
                p.archive(name, |a| {
                    a.hypercase("echo", |_, c| {
                        let thread = std::thread::current();
                        c.log(format_args!("on {}", thread.name().unwrap_or("<unnamed>")));
                    })
                });
            }
            p.end();
            p
        });
        assert_eq!(ran.code, 0, "{}", ran.output);
        for name in ["a", "b"] {
            let want = msg(&format!("script {name} echo"), &format!("on script/{name}"));
            assert!(ran.records.contains(&want), "{:?}", ran.records);
        }
    }

    /// The variable that has a process of this test binary run
    /// [`printing_plan`], one archive at a time where it is `one`, and at
    /// once where it is `at-once`: see [`the_printing_plan`].
    const PRINTING: &str = "HYPERCASE_HARNESS_PRINTING";

    /// A plan over one corpus of two archives: a, whose hypercase and work log
    /// messages, which the harness prints, and whose hypercase catches a panic,
    /// as hypercase catches the package's code's, which prints nothing; and
    /// b and c, whose hypercases panic, as only a bug of hypercase's does, which
    /// the panic hook prints.
    fn printing_plan(_: &mut NodeRun<'_>, _: &Selection) -> Plan<()> {
        let mut p = Plan::new(());
        p.corpus("script");
        p.archive("a", |a| {
            a.hypercase("echo", |_, c| {
                crate::run::call(|_| panic!("a echo's panic, caught"));
                c.log(format_args!("a echo ran"))
            });
            a.work(|_, a| a.log(format_args!("wrote a")));
        });
        p.archive("b", |b| {
            b.hypercase("echo", |_, _| panic!("b echo panics"));
            b.work(|_, b| b.log(format_args!("wrote b")));
        });
        p.archive("c", |c| c.hypercase("echo", |_, _| panic!("c echo panics")));
        p.end();
        p
    }

    /// Runs [`printing_plan`] in a process [`printed`] runs, as
    /// [`PRINTING`] asks, printing to the process's stdout and stderr.
    /// Anywhere else, it does nothing.
    #[test]
    fn the_printing_plan() {
        let Some(how) = std::env::var_os(PRINTING) else {
            return;
        };
        // The hook that catches the package's code's panics is installed
        // before the run's, as where hypercase calls the package's code
        // before it runs an archive.
        crate::run::call(|_| {});
        let args = ["corpus", "--color", "never", "--test-threads", "2"];
        execute(Arguments::from_iter(args), Stream::none(), |root, sel| {
            let mut p = printing_plan(root, sel);
            if how == "at-once" {
                p.concurrent_inputs();
            }
            p
        });
    }

    /// The note on backtraces that std's panic hook gives a process's first
    /// panic, where RUST_BACKTRACE is unset or 0.
    const NOTE: &str =
        "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace";

    /// The note that follows a backtrace in std's short form.
    const OMITTED: &str =
        "note: Some details are omitted, run with `RUST_BACKTRACE=full` for a verbose backtrace.";

    /// The form of a line of a backtrace that names a frame: `frame` in
    /// std's short form, `full frame` in its full form, which gives each
    /// frame's address.
    fn frame(line: &str) -> Option<&'static str> {
        let t = line.trim_start();
        let (n, rest) = t.split_once(": ")?;
        if t.len() == line.len() || n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let rest = rest.trim_start();
        Some(if rest.starts_with("0x") && rest.contains(" - ") {
            "full frame"
        } else {
            "frame"
        })
    }

    /// What [`the_printing_plan`] printed, run in a process of this test
    /// binary as `how` asks, with RUST_BACKTRACE set to `backtrace`, or
    /// unset: its stdout and stderr in the order it wrote them, and that
    /// text with each line that names the thread a panic struck on, or says
    /// how long a run took, cut to what the two plans share, and each run of
    /// a backtrace's lines cut to the form of its frames, since a backtrace
    /// captured in a panic hook has other frames than std's.
    fn printed(how: &str, backtrace: Option<&str>) -> (String, String) {
        let test = format!(
            "{}::the_printing_plan",
            module_path!().split_once("::").expect("a crate's module").1
        );
        let (mut out, w) = std::io::pipe().expect("a pipe");
        let mut cmd = std::process::Command::new(std::env::current_exe().expect("the test binary"));
        cmd.args([test.as_str(), "--exact", "--test-threads=1", "--nocapture"])
            .env(PRINTING, how)
            .env_remove("RUST_BACKTRACE")
            .stdin(std::process::Stdio::null())
            .stdout(w.try_clone().expect("the pipe"))
            .stderr(w);
        if let Some(b) = backtrace {
            cmd.env("RUST_BACKTRACE", b);
        }
        let mut child = cmd.spawn().expect("run the test binary");
        // The command keeps its copies of the pipe's writing end, and the
        // read ends only once every copy is closed.
        drop(cmd);
        let mut text = String::new();
        std::io::Read::read_to_string(&mut out, &mut text).expect("what the process printed");
        assert!(child.wait().expect("the process").success(), "{text}");
        let mut cut: Vec<String> = Vec::new();
        for l in text.lines() {
            let t = l.trim_start();
            if t.len() < l.len() && (t.starts_with("at ") || t.starts_with("[... omitted")) {
                continue;
            }
            let l = match (frame(l), l.find("; finished in "), l.find("' panicked at ")) {
                (Some(form), _, _) if cut.last().is_some_and(|last| last == form) => continue,
                (Some(form), _, _) => form.to_owned(),
                (_, Some(i), _) => l[..i].to_owned(),
                (_, _, Some(i)) if l.starts_with("thread '") => format!("thread{}", &l[i + 1..]),
                _ => l.to_owned(),
            };
            cut.push(l);
        }
        (text, cut.join("\n"))
    }

    /// A panic on an archive's thread that nothing catches prints where the
    /// harness reports the step it struck in, as it does where the archives
    /// run one at a time: among the harness's lines, not as it strikes. It
    /// names the archive's thread, and has the form std's hook gives it, as
    /// RUST_BACKTRACE asks: unset or 0, the note on backtraces after the
    /// first; full, a backtrace in std's full form after each; 1, one in its
    /// short form, and the note on what that leaves out. One that hypercase
    /// catches prints nothing.
    #[test]
    fn a_panic_on_an_archives_thread_prints_where_its_step_reports() {
        let short = format!("stack backtrace:\nframe\n{OMITTED}");
        let forms = [
            (None, NOTE, ["stack backtrace:", OMITTED]),
            (Some("0"), NOTE, ["stack backtrace:", OMITTED]),
            (Some("1"), short.as_str(), [NOTE, "full frame"]),
            (
                Some("full"),
                "stack backtrace:\nfull frame\n",
                [NOTE, OMITTED],
            ),
        ];
        for (backtrace, form, not) in forms {
            let (_, one) = printed("one", backtrace);
            let (at_once_text, at_once) = printed("at-once", backtrace);
            assert!(
                one.contains("b echo panics") && one.contains("c echo panics"),
                "{one}"
            );
            assert!(
                one.contains(form) && !not.iter().any(|n| one.contains(n)),
                "RUST_BACKTRACE={backtrace:?}:\n{one}"
            );
            assert!(!one.contains("caught"), "{one}");
            assert_eq!(at_once, one, "RUST_BACKTRACE={backtrace:?}");
            assert!(
                at_once_text.contains("\nthread 'script/b' panicked at "),
                "{at_once_text}"
            );
        }
    }

    /// An archive's steps, added again on the thread that runs it, are
    /// those its plan has, or the test the run reaches them in panics.
    #[test]
    fn an_archives_steps_are_added_again_alike() {
        let plan = |_: &mut NodeRun<'_>, _: &Selection| {
            let calls = AtomicUsize::new(0);
            let mut p = Plan::new(());
            p.concurrent_inputs();
            p.corpus("script");
            p.archive("twice", move |a| {
                let test = match calls.fetch_add(1, Ordering::Relaxed) {
                    0 => "echo",
                    _ => "shout",
                };
                a.hypercase(test, |_, _| {});
            });
            p.end();
            p
        };
        let ran = execute_with(&[], plan);
        assert_eq!(ran.code, 101);
        assert!(
            ran.output.contains(
                "test panicked: the steps of an archive add script/twice/shout again where its plan has script/twice/echo"
            ),
            "{}",
            ran.output
        );
    }
}
