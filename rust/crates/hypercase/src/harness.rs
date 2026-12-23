// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The harness: a run of [`main`](crate::main) as libtest-mimic's tests,
//! one per case and one per corpus check, and the record stream of what it
//! did ([`records`](crate::records)). It ports no Go file: Go's hypercase
//! runs its inputs and cases as subtests of a `testing.T`.
//!
//! The runner plans the whole run before any of it runs, since libtest-mimic
//! takes its tests whole. A [`Plan`] is a tree of nodes: the run itself, its
//! corpora, their archives, the archives' variants and the corpus checks,
//! whose leaves are the tests, the cases and the checks. The work of a node
//! that is no test, such as an archive's writes in an update, has its place
//! among the tests. libtest-mimic runs the tests in order, on the main
//! thread, and each test, once its case has run, runs the work that comes
//! before the next test the harness runs. So the run does what it would do
//! node by node, whichever tests the harness's filter leaves out.
//!
//! A node reports through its handle, a [`CaseRun`] for a case and a
//! [`NodeRun`] for any other: it logs a message, fails, or skips. A case
//! fails only with a [`CaseFailure`], which only `report` makes. A test
//! fails, skips or passes as its node does, and carries its node's
//! messages; another node's messages print as the run gives them. A failed
//! node fails the run, so the process exits as libtest-mimic's does when a
//! test fails.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};

use libtest_mimic::{Arguments, Completion, Failed, Trial};

use crate::archive::{self, InputId};
use crate::closing::CaseFailure;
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
    /// A case, by its test's name. Go: runCases' t.Run(test.name)
    /// (run.go:777).
    Case,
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
        matches!(self, Kind::Case | Kind::Check)
    }

    /// The kinds of node a node of this kind may be below.
    fn parents(self) -> &'static [Kind] {
        match self {
            Kind::Root => &[],
            Kind::Corpus | Kind::Checks => &[Kind::Root],
            Kind::Archive => &[Kind::Corpus],
            Kind::Variant => &[Kind::Archive],
            Kind::Case => &[Kind::Archive, Kind::Variant],
            Kind::Check => &[Kind::Checks],
        }
    }
}

/// A node of a plan.
struct Info {
    kind: Kind,
    parent: Option<usize>,
    /// The node's path: its segments from the run's root.
    path: Vec<String>,
}

/// What runs on a node that is no case: its work, or a corpus check.
type NodeFn<S> = Box<dyn FnOnce(&mut S, &mut NodeRun<'_>)>;

/// What runs as a case.
type CaseFn<S> = Box<dyn FnOnce(&mut S, &mut CaseRun<'_>)>;

/// One step of a run, in the order the run takes them.
enum Entry<S> {
    /// Work on a node that is no test.
    Work(usize, NodeFn<S>),
    /// A case's test.
    Case(usize, CaseFn<S>),
    /// A corpus check's test.
    Check(usize, NodeFn<S>),
    /// The end of a node that is no test, which gives its result.
    End(usize),
}

/// The plan of a run: its tree of nodes, the tests and the work of the
/// other nodes in the order the run takes them, and `S`, the state they
/// share. The plan is built in that order, entering each node, adding what
/// runs in it, and ending it; the run itself, the root, is the node a new
/// plan is in, and ends with the run.
pub(crate) struct Plan<S> {
    state: S,
    nodes: Vec<Info>,
    entries: Vec<Entry<S>>,
    /// The node entered last and not ended yet.
    current: usize,
    /// The paths of the plan's nodes, to refuse two of one name.
    seen: HashSet<Vec<String>>,
}

impl<S: 'static> Plan<S> {
    /// A plan with nothing in its run but the root, and the state its work
    /// and its tests share.
    pub(crate) fn new(state: S) -> Plan<S> {
        Plan {
            state,
            nodes: vec![Info {
                kind: Kind::Root,
                parent: None,
                path: Vec::new(),
            }],
            entries: Vec::new(),
            current: 0,
            seen: HashSet::new(),
        }
    }

    /// The state the plan's work and its tests share, as it is while the
    /// run is planned.
    pub(crate) fn state(&self) -> &S {
        &self.state
    }

    /// Enters the corpus of the directory `testdata/<dir>/`.
    pub(crate) fn corpus(&mut self, dir: &str) {
        self.current = self.node(Kind::Corpus, segment(dir));
    }

    /// Enters the archive `name`, less .txtar, of the current corpus.
    pub(crate) fn archive(&mut self, name: &str) {
        self.current = self.node(Kind::Archive, segment(name));
    }

    /// Enters a variant of the current archive, by its input: the
    /// hand-written variant `variant/<name>`, or the variant
    /// `perturbation/<name>/<lang>` of the perturbation `name` of the
    /// hypercase of the language `lang`.
    pub(crate) fn variant(&mut self, id: &InputId) {
        assert!(!id.is_base(), "a variant's input, not the base");
        self.current = self.node(Kind::Variant, id.to_string());
    }

    /// Enters the corpus checks, `checks`.
    pub(crate) fn checks(&mut self) {
        self.current = self.node(Kind::Checks, archive::CHECKS_DIR.to_string());
    }

    /// Ends the node entered last. Its result comes once what runs in it
    /// has run.
    pub(crate) fn end(&mut self) {
        let id = self.current;
        let parent = self.nodes[id]
            .parent
            .unwrap_or_else(|| panic!("the plan ends its root"));
        self.entries.push(Entry::End(id));
        self.current = parent;
    }

    /// Adds work on the node entered last, the run's root if none is: what
    /// it does at this place in the run, when the run reaches the node.
    pub(crate) fn work(&mut self, f: impl FnOnce(&mut S, &mut NodeRun<'_>) + 'static) {
        self.entries.push(Entry::Work(self.current, Box::new(f)));
    }

    /// Adds the case of the test `test` of the input entered last, an
    /// archive's base or a variant, as a test.
    pub(crate) fn case(&mut self, test: &str, f: impl FnOnce(&mut S, &mut CaseRun<'_>) + 'static) {
        let id = self.node(Kind::Case, segment(test));
        self.entries.push(Entry::Case(id, Box::new(f)));
    }

    /// Adds the corpus check `name`, in the corpus checks, as a test.
    pub(crate) fn check(&mut self, name: &str, f: impl FnOnce(&mut S, &mut NodeRun<'_>) + 'static) {
        let id = self.node(Kind::Check, segment(name));
        self.entries.push(Entry::Check(id, Box::new(f)));
    }

    /// Adds a node of `kind`, named `seg`, below the current node.
    fn node(&mut self, kind: Kind, seg: String) -> usize {
        let parent = self.current;
        let mut path = self.nodes[parent].path.clone();
        path.push(seg);
        assert!(
            kind.parents().contains(&self.nodes[parent].kind),
            "the plan puts the {kind:?} {} in a {:?}",
            path.join("/"),
            self.nodes[parent].kind
        );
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

/// A name as a segment of a path: not empty, and with no slash in it.
fn segment(name: &str) -> String {
    assert!(
        !name.is_empty() && !name.contains('/'),
        "{name:?} can't name a node of the run"
    );
    name.to_string()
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

impl RunState {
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
}

/// The handle through which a node that is no case reports: the run
/// itself, a corpus, an archive, a variant, the corpus checks, or a corpus
/// check. Go: the node's testing.T, of which it has the methods that write
/// a message, fail or skip, and Failed.
pub(crate) struct NodeRun<'a> {
    run: &'a mut RunState,
    id: usize,
}

impl NodeRun<'_> {
    /// Logs a message about the node. Go: t.Logf.
    pub(crate) fn log(&mut self, msg: fmt::Arguments<'_>) {
        self.run.message(self.id, msg.to_string());
    }

    /// Fails the node with a message, which is no case's note: an error
    /// of the run, an archive's or a check's. Go: t.Errorf.
    pub(crate) fn error(&mut self, msg: fmt::Arguments<'_>) {
        self.run.message(self.id, msg.to_string());
        self.run.fail(self.id);
    }

    /// Fails the node with notes that [`report`](crate::closing::report)
    /// words, as a variant's are. Go: report, through the node's t.Errorf.
    pub(crate) fn fail(&mut self, f: CaseFailure) {
        self.run.message(self.id, f.text().to_string());
        self.run.fail(self.id);
    }

    /// Skips the node, saying why. What does the skipping returns at once.
    /// Go: t.Skipf.
    pub(crate) fn skip(&mut self, reason: fmt::Arguments<'_>) {
        self.run.message(self.id, reason.to_string());
        self.run.nodes[self.id].skipped = true;
    }

    /// Whether the node, or one below it, failed. Go: t.Failed.
    pub(crate) fn failed(&self) -> bool {
        self.run.nodes[self.id].failed
    }
}

/// The handle through which a case reports. Its one way to fail is a
/// [`CaseFailure`], so a case fails only with notes that
/// [`report`](crate::closing::report) words. Go: the case's testing.T, of
/// which it has report's t.Errorf, t.Logf, t.Skipf and t.Failed.
pub(crate) struct CaseRun<'a> {
    run: &'a mut RunState,
    id: usize,
}

impl CaseRun<'_> {
    /// Fails the case with notes that report words. Go: report, through the
    /// case's t.Errorf.
    pub(crate) fn fail(&mut self, f: CaseFailure) {
        self.run.message(self.id, f.text().to_string());
        self.run.fail(self.id);
    }

    /// Logs a message about the case. Go: t.Logf.
    pub(crate) fn log(&mut self, msg: fmt::Arguments<'_>) {
        self.run.message(self.id, msg.to_string());
    }

    /// Skips the case, saying why. What does the skipping returns at once.
    /// Go: t.Skipf.
    pub(crate) fn skip(&mut self, reason: fmt::Arguments<'_>) {
        self.run.message(self.id, reason.to_string());
        self.run.nodes[self.id].skipped = true;
    }

    /// Whether the case failed. Go: t.Failed.
    pub(crate) fn failed(&self) -> bool {
        self.run.nodes[self.id].failed
    }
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

impl<S: 'static> Session<S> {
    /// The session of a plan, whose root's state so far is `root`, and its
    /// tests for libtest-mimic. The harness runs a test the selection
    /// selects, every node above one, a node with no test below it that
    /// the selection selects as it would a test of the node's path, and
    /// the run's root.
    fn new(
        plan: Plan<S>,
        root: NodeState,
        stream: Stream,
        sel: &Selection,
    ) -> (Session<S>, Vec<Trial>) {
        let Plan {
            state,
            nodes,
            mut entries,
            current,
            ..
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
            if let Entry::Case(id, _) | Entry::Check(id, _) = e {
                let k = tests.len();
                tests.push(i);
                trials.push(Trial::ignorable_test(
                    states[*id].path.join("/"),
                    move || drive(k),
                ));
            }
        }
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
                    Some(Entry::Case(id, _) | Entry::Check(id, _)) => *id,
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
            let e = self.entries[self.cursor].take();
            self.cursor += 1;
            match e {
                Some(Entry::Work(id, f)) if self.run.nodes[id].selected => {
                    f(
                        &mut self.state,
                        &mut NodeRun {
                            run: &mut self.run,
                            id,
                        },
                    );
                }
                Some(Entry::End(id)) if self.run.nodes[id].selected => {
                    self.run.end(id);
                }
                _ => {}
            }
        }
    }
}

impl<S: 'static> Driver for Session<S> {
    /// Runs the `k`th test: first what the run reaches before it, then its
    /// case or check, and then, unless it panicked, what comes before the
    /// next test the harness runs.
    fn test(&mut self, k: usize) -> Result<Completion, Failed> {
        let e = self.tests[k];
        self.run_until(e);
        self.cursor = e + 1;
        let entry = self.entries[e].take().expect("a test runs once");
        let id = match &entry {
            Entry::Case(id, _) | Entry::Check(id, _) => *id,
            _ => unreachable!("a test's entry is a case's or a check's"),
        };
        self.run.test = Some((id, Vec::new()));
        let (state, run) = (&mut self.state, &mut self.run);
        let ran = panic::catch_unwind(AssertUnwindSafe(|| match entry {
            Entry::Case(id, f) => f(state, &mut CaseRun { run, id }),
            Entry::Check(id, f) => f(state, &mut NodeRun { run, id }),
            _ => unreachable!(),
        }));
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
/// [`NodeRun`] it is given, what it finds before any case runs, and returns
/// the plan of the rest.
pub(crate) fn main<S: 'static>(plan: impl FnOnce(&mut NodeRun<'_>, &Selection) -> Plan<S>) -> ! {
    let code = execute(Arguments::from_args(), Stream::from_env(), plan);
    std::process::exit(code)
}

/// Runs a corpus test target's harness as [`main`] does, with `args` in
/// place of the process's arguments, the first naming the program, and
/// returns the status [`main`] exits the process with.
#[cfg(feature = "testkit")]
pub(crate) fn run<S: 'static>(
    args: &[&str],
    plan: impl FnOnce(&mut NodeRun<'_>, &Selection) -> Plan<S>,
) -> i32 {
    execute(Arguments::from_iter(args), Stream::from_env(), plan)
}

/// Runs the harness, as [`main`] does, with `args` and `stream`, and
/// returns the status the process exits with: 101, as libtest-mimic's, when
/// a test or another node failed, and 0 when none did, or the harness only
/// lists its tests.
fn execute<S: 'static>(
    mut args: Arguments,
    stream: Stream,
    plan: impl FnOnce(&mut NodeRun<'_>, &Selection) -> Plan<S>,
) -> i32 {
    // The tests run in order, on this thread, where the run's state is.
    args.test_threads = Some(1);
    let sel = Selection { args: args.clone() };
    let mut run = RunState {
        nodes: vec![NodeState {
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
    let (mut session, trials) = Session::new(plan, root, stream, &sel);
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
    struct Ran {
        code: i32,
        records: Vec<Record>,
        output: String,
    }

    fn execute_with<S: 'static>(
        args: &[&str],
        plan: impl FnOnce(&mut NodeRun<'_>, &Selection) -> Plan<S>,
    ) -> Ran {
        let log = Log::new();
        let path = log.0.to_str().unwrap().to_string();
        let mut argv = vec!["corpus", "--logfile", &path, "--color", "never"];
        argv.extend_from_slice(args);
        let mem = Memory::default();
        let stream = Stream::to("memory", Box::new(mem.clone()));
        let code = execute(Arguments::from_iter(argv), stream, plan);
        Ran {
            code,
            records: mem.records(),
            output: log.text(),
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
    type Steps = Vec<String>;

    /// A plan over two corpora: script, whose archive twice has a case per
    /// test, echo and shout, and a variant with an echo case, and whose
    /// archive blank has none; and grid, whose archive sheet has one case.
    /// Then the corpus check coverage. Each step pushes its name onto the
    /// state, and the cases act as their names say.
    fn matrix(_: &mut NodeRun<'_>, _: &Selection) -> Plan<Steps> {
        let mut p = Plan::new(Vec::new());
        p.work(|s: &mut Steps, root| {
            s.push("plan script".into());
            root.log(format_args!("planned script"));
        });
        p.corpus("script");
        p.archive("twice");
        p.case("echo", |s: &mut Steps, c| {
            s.push("echo".into());
            c.log(format_args!("echo ran"));
        });
        p.case("shout", |s: &mut Steps, c| {
            s.push("shout".into());
            c.fail(CaseFailure::of_text("script/twice: shout fails"));
            c.log(format_args!("stack of the panic:\nat shout"));
        });
        p.variant(&InputId::variant("cycle"));
        p.work(|s: &mut Steps, v| {
            s.push("cycle before".into());
            assert!(!v.failed());
        });
        p.case("echo", |s: &mut Steps, c| {
            s.push("cycle echo".into());
            c.skip(format_args!(
                "script/twice/variant/cycle: echo's probe says the input isn't for it: no"
            ));
        });
        p.work(|s: &mut Steps, v| {
            s.push("cycle after".into());
            assert!(!v.failed(), "a skipped case fails no variant");
        });
        p.end();
        p.work(|s: &mut Steps, a| {
            s.push("twice write".into());
            a.log(format_args!("wrote twice"));
        });
        p.end();
        p.archive("blank");
        p.work(|s: &mut Steps, _| s.push("blank write".into()));
        p.end();
        p.end();
        p.work(|s: &mut Steps, root| {
            s.push("plan grid".into());
            root.log(format_args!("planned grid"));
        });
        p.corpus("grid");
        p.archive("sheet");
        p.case("echo", |s: &mut Steps, _| s.push("grid echo".into()));
        p.end();
        p.end();
        p.work(|s: &mut Steps, root| {
            s.push("applies".into());
            root.log(format_args!("ran {}", s.len()));
        });
        p.checks();
        p.check("coverage", |s: &mut Steps, c| {
            s.push("coverage".into());
            c.error(format_args!("the corpus check coverage fails: no"));
        });
        p.end();
        p.work(|s: &mut Steps, _| s.push("done".into()));
        p
    }

    /// The plan's cases and checks are tests named by their paths, as Go
    /// names its subtests below TestCorpus, and in the order of the run.
    #[test]
    fn tests_are_named_by_their_paths() {
        let ran = execute_with(&["--list"], matrix);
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
        let order = Rc::new(RefCell::new(Vec::new()));
        let o = order.clone();
        let plan = move |root: &mut NodeRun<'_>, sel: &Selection| {
            root.log(format_args!("found before planning"));
            let mut p = matrix(root, sel);
            p.work(move |s: &mut Steps, _| *o.borrow_mut() = s.clone());
            p.work(|_, root| root.log(format_args!("what ran, in order:\n  x")));
            p
        };
        let ran = execute_with(&[], plan);
        assert_eq!(ran.code, 101);
        assert_eq!(
            *order.borrow(),
            [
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
            ]
        );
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

    /// A node that is no test fails the run, though every test passes.
    #[test]
    fn a_failed_node_fails_the_run() {
        let plan = |_: &mut NodeRun<'_>, _: &Selection| {
            let mut p = Plan::new(());
            p.corpus("script");
            p.archive("twice");
            p.case("echo", |_, _| {});
            p.work(|_, a| {
                a.error(format_args!(
                    "writing testdata/script/twice.txtar: the disk is full"
                ))
            });
            p.end();
            p.end();
            p
        };
        let ran = execute_with(&[], plan);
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
    /// planning finds the run fails before any case.
    #[test]
    fn a_run_without_tests_runs_its_work() {
        let plan = |root: &mut NodeRun<'_>, _: &Selection| {
            root.error(format_args!(
                "the package registered no decl.Project.\nRegister the project."
            ));
            Plan::new(())
        };
        let ran = execute_with(&[], plan);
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
        let ran = execute_with(&[], plan);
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
        let o = order.clone();
        let plan = move |root: &mut NodeRun<'_>, sel: &Selection| {
            assert!(sel.selects("script/twice/variant/cycle/echo"));
            assert!(!sel.selects("script/twice/echo"));
            let mut p = matrix(root, sel);
            p.work(move |s: &mut Steps, _| *o.borrow_mut() = s.clone());
            p
        };
        let ran = execute_with(&["variant/"], plan);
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
        let o = order.clone();
        let plan = move |root: &mut NodeRun<'_>, sel: &Selection| {
            let mut p = matrix(root, sel);
            p.work(move |s: &mut Steps, _| *o.borrow_mut() = s.clone());
            p
        };
        let ran = execute_with(&["--exact", "grid/sheet/echo"], plan);
        assert_eq!(ran.code, 0);
        assert_eq!(
            *order.borrow(),
            ["plan script", "plan grid", "grid echo", "applies", "done"]
        );

        let o = order.clone();
        let plan = move |root: &mut NodeRun<'_>, sel: &Selection| {
            let mut p = matrix(root, sel);
            p.work(move |s: &mut Steps, _| *o.borrow_mut() = s.clone());
            p
        };
        let ran = execute_with(&["--skip", "twice", "--skip", "checks"], plan);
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

        let o = order.clone();
        let plan = move |root: &mut NodeRun<'_>, sel: &Selection| {
            let mut p = matrix(root, sel);
            p.work(move |s: &mut Steps, _| *o.borrow_mut() = s.clone());
            p
        };
        execute_with(&["script/blank"], plan);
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
            p.archive("twice");
            p.case("echo", |_, _| panic!("a listing runs no test"));
            p.end();
            p.end();
            p.work(|_, _| panic!("a listing runs nothing after"));
            p
        };
        let ran = execute_with(&["--list"], plan);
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
            p.archive("a");
            p.case("echo", |_, c| {
                c.log(format_args!("before the panic"));
                panic!("not yet implemented");
            });
            p.work(|_, a| a.log(format_args!("a's work")));
            p.end();
            p.archive("b");
            p.case("echo", |_, _| panic!("again"));
            p.work(|_, b| b.log(format_args!("b's work")));
            p.end();
            p.end();
            p
        };
        let ran = execute_with(&[], plan);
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

    #[test]
    #[should_panic(expected = "the plan puts the Case script/echo in a Corpus")]
    fn a_case_belongs_to_an_input() {
        let mut p = Plan::new(());
        p.corpus("script");
        p.case("echo", |_, _| {});
    }

    #[test]
    #[should_panic(expected = "the plan names two nodes script/twice/echo")]
    fn a_plan_names_each_node_once() {
        let mut p = Plan::new(());
        p.corpus("script");
        p.archive("twice");
        p.case("echo", |_, _| {});
        p.case("echo", |_, _| {});
    }

    #[test]
    #[should_panic(expected = "the plan ends its root")]
    fn a_plan_never_ends_its_root() {
        Plan::new(()).end();
    }

    #[test]
    #[should_panic(expected = "the plan leaves script/twice open")]
    fn a_plan_ends_what_it_enters() {
        let plan = |_: &mut NodeRun<'_>, _: &Selection| {
            let mut p = Plan::new(());
            p.corpus("script");
            p.archive("twice");
            p
        };
        execute_with(&[], plan);
    }

    #[test]
    #[should_panic(expected = "\"a/b\" can't name a node of the run")]
    fn a_segment_has_no_slash() {
        Plan::new(()).corpus("a/b");
    }
}
