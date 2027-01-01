// Ported from github.com/sdboyer/hypercase/t.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::panic;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};

use crate::archive::Name;
use crate::decl::{Error, Flaw};

/// What a test receives for one hypercase: the ways it reports its verdict on
/// the input, writes the hypercase's files and reads its input's flaws.
///
/// A test fails through [`T::error`], [`T::fail`], [`T::fatal`] or
/// [`T::fail_now`], and the framework decides what a failure means: a hypercase
/// whose test fails is a failed hypercase, which fails its Rust test unless a gap marks
/// it, and on a known gap is recorded and compared with what the hypercase commits.
/// Each message given to `error` or `fatal` is the failure's text, in order.
/// `fail_now`, and so `fatal`, ends the test's run: it unwinds to the framework
/// with a payload of its own, which no panic hook sees.
///
/// A test may call T's methods from threads it starts, which it scopes to
/// its run, since T is borrowed for the run alone. Failures and writes from
/// several threads are recorded in the order they come, so on a known
/// gap, whose failure and files are compared, the test orders them.
/// `fail_now` and `fatal` end the run only from the thread that runs it:
/// elsewhere, each ends only its own thread. On the run's thread, code
/// under test that catches the unwind doesn't stop the end, as Go's
/// recover doesn't stop runtime.Goexit: the run ended through `fail_now`,
/// so a morphism's run has no product, whatever it returns.
///
/// Go's T embeds the hypercase's testing.TB, and so has its methods: hypercase
/// models no Go testing package, so this one has T's own, and none of the
/// TB's. A probe decides which inputs are for a suite, and a morphism has
/// no probe, so a test has no way to skip its hypercase, which Go's T refuses at
/// run time, "The test skipped its hypercase":
///
/// ```compile_fail,E0599
/// fn run(t: &hypercase::T) {
///     t.skip("not today");
/// }
/// ```
///
/// hypercase expands inputs and tests itself, and decides which hypercases run
/// at once, so a hypercase runs no subtests and can't ask to run in parallel,
/// which Go's T refuses at run time, "The test called T.Run", "The test
/// called T.Parallel":
///
/// ```compile_fail,E0599
/// fn run(t: &hypercase::T) {
///     t.run("sub", |_| {});
/// }
/// ```
///
/// ```compile_fail,E0599
/// fn run(t: &hypercase::T) {
///     t.parallel();
/// }
/// ```
///
/// A package runs its inputs at once with
/// [`concurrent_inputs`](crate::concurrent_inputs).
///
/// A test sets no environment variable and no working directory for its
/// hypercase, which Go's T can, through the Setenv and Chdir of the testing.TB
/// it embeds, and which panic there under ConcurrentInputs:
///
/// ```compile_fail,E0599
/// fn run(t: &hypercase::T) {
///     t.setenv("HOME", "/");
/// }
/// ```
///
/// ```compile_fail,E0599
/// fn run(t: &hypercase::T) {
///     t.chdir("/");
/// }
/// ```
///
/// A test writes an error the code under test returned, never no error,
/// which Go's T refuses at run time, "The test called WriteError with a
/// nil error":
///
/// ```compile_fail,E0277
/// fn run(t: &hypercase::T) {
///     t.write_error(None::<hypercase::Error>);
/// }
/// ```
///
/// T is borrowed for the run, so no thread of the test's outlives it, as
/// Go's goroutine may, whose call then panics, "came on the T of … after
/// its run returned". A suite's cleanups run inside the run; a morphism's
/// run when its input's run ends, after the morphism's verdict, and a call
/// of theirs that writes panics so.
pub struct T {
    archive: String,
    /// The test's name.
    test: String,
    /// A morphism's test.
    is_morphism: bool,
    stated: Vec<String>,
    /// The flaws the package registers, which [`T::has`] looks a
    /// flaw up in by name; `None` for a morphism another package owns. Go:
    /// flaw, a func that is nil for such a morphism.
    flaws: Option<Vec<Flaw>>,
    st: Mutex<TState>,
}

/// What the run's threads may change of a T. Go: the fields of T that its
/// mu guards.
#[derive(Default)]
pub(crate) struct TState {
    /// The run returned, so T takes no more.
    returned: bool,
    /// T ended the run through `fail_now`. Go: ended, whose endedSkip has
    /// no counterpart: a test can't skip its hypercase.
    pub(crate) ended: bool,
    /// The thread that runs the test's run, once it runs.
    pub(crate) run_thread: Option<ThreadId>,
    /// `fail_now` was called on the run's thread, so the run ended through
    /// it, whether or not the code under test caught its unwind. Go's
    /// runtime.Goexit can't be recovered, so Go's run always ends there.
    pub(crate) ended_run: bool,
    pub(crate) files: Vec<Wrote>,
    cleanups: Vec<Cleanup>,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) err: Option<Error>,
    wrote_err: bool,
    pub(crate) failed: bool,
    pub(crate) failures: Vec<String>,
    reads: BTreeSet<Name>,
    /// How many calls of a jenny pipeline the test recorded. Go: calls,
    /// the calls themselves, of which the framework reads how many there
    /// are.
    pub(crate) calls: usize,
    pub(crate) faults: Vec<TFault>,
}

/// A function a test registers to run when its run ends. Go: a func().
pub(crate) type Cleanup = Box<dyn FnOnce(&T) + Send>;

/// A misuse of T: what was wrong, and what to do. Go: tFault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TFault {
    pub(crate) body: String,
    pub(crate) advice: String,
}

/// One file a hypercase's test wrote: its path under the test's directory,
/// `out/<test>/<lang>/`, and its bytes. Go: wrote.
pub(crate) struct Wrote {
    pub(crate) path: String,
    pub(crate) data: Vec<u8>,
}

/// What `fail_now` unwinds with: the end of the test's run that T makes,
/// which the framework tells from a panic. Go: runtime.Goexit.
pub(crate) struct Goexit;

impl T {
    /// The T of one run of a test on an input: `stated` is the flaws the
    /// input states, and `flaws` those the package registers, or `None` for
    /// a morphism another package owns. Go: newT, whose testing.TB has no
    /// counterpart.
    pub(crate) fn new(
        archive: &str,
        test: &str,
        is_morphism: bool,
        stated: Vec<String>,
        flaws: Option<Vec<Flaw>>,
    ) -> T {
        T {
            archive: archive.to_owned(),
            test: test.to_owned(),
            is_morphism,
            stated,
            flaws,
            st: Mutex::new(TState::default()),
        }
    }

    /// Locks T for what writes, a call from the run's thread or one it
    /// started. Once the run has returned, its hypercase's files and verdict are
    /// made, so what comes then panics. Go: lock.
    fn lock(&self, what: &str) -> MutexGuard<'_, TState> {
        let st = self.st();
        if st.returned {
            drop(st);
            let mut msg = format!(
                "hypercase: {what} came on the T of {} on {} after its run returned. Wait for the goroutines the run starts before it returns.",
                self.test, self.archive
            );
            if self.is_morphism {
                msg.push_str(" A morphism's cleanups run when its input's run ends, after the morphism's verdict, so they call nothing of T's that writes.");
            }
            panic!("{msg}");
        }
        st
    }

    /// T's state, locked, whether or not the run has returned: the
    /// framework's reads of what the run left.
    pub(crate) fn st(&self) -> MutexGuard<'_, TState> {
        self.st.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes a file of the hypercase, at a slash path under the test's
    /// directory, `out/<test>/` in the archive's packed file in the
    /// package's harness directory. The test's outputs declare it, and an
    /// update writes it as the hypercase's golden. A morphism writes its files
    /// as a suite's test does, a rendering of its product among them: they
    /// are its own hypercase's, and never part of its product, which is what its
    /// run returns. Go: WriteFile.
    pub fn write_file(&self, path: &str, data: impl AsRef<[u8]>) {
        let mut st = self.lock("a call of WriteFile");
        st.files.push(Wrote {
            path: path.to_owned(),
            data: data.as_ref().to_vec(),
        });
    }

    /// Writes the error the code under test returned, as the hypercase's
    /// error.txt: through the project's render_error, with the ranges of its
    /// inputs file from the project's positions, where error.txt's declaration
    /// states [`Inputs::FromPositions`](crate::decl::Inputs), and the codes of
    /// its outcome from the project's codes. Writing an error doesn't fail the
    /// test. A test writes at most one error. A morphism's error is the one its
    /// run returns, so a morphism calls none. An error that says the input
    /// can't be judged at all is a
    /// [`decl::InputFault`](crate::decl::InputFault), which fails the
    /// hypercase. Go: WriteError.
    pub fn write_error(&self, err: impl Into<Error>) {
        let mut st = self.lock("a call of WriteError");
        if self.is_morphism {
            st.fault(
                format!(
                    "The morphism {} called WriteError, and a morphism's error is the one its Run returns.",
                    self.test
                ),
                "Fix the morphism.",
            );
        } else if st.wrote_err {
            st.fault(
                "The test called WriteError twice, and a hypercase has one error.txt.".to_owned(),
                "Fix the test: write the error the code under test returned, once.",
            );
        } else {
            st.err = Some(err.into());
            st.wrote_err = true;
        }
    }

    /// The writer of the hypercase's stdout.txt. A morphism writes no
    /// stdout.txt. Go: Stdout.
    pub fn stdout(&self) -> impl io::Write + '_ {
        let mut st = self.lock("a call of Stdout");
        if self.is_morphism {
            st.fault(
                format!(
                    "The morphism {} called Stdout, and a morphism writes no stdout.txt.",
                    self.test
                ),
                "Fix the morphism: what it writes to Stderr is its stderr.txt.",
            );
            return TWriter {
                t: self,
                to: Stream::Discard,
            };
        }
        TWriter {
            t: self,
            to: Stream::Stdout,
        }
    }

    /// The writer of the hypercase's stderr.txt. Go: Stderr.
    pub fn stderr(&self) -> impl io::Write + '_ {
        TWriter {
            t: self,
            to: Stream::Stderr,
        }
    }

    /// The name of the hypercase's archive. Go: Archive.
    pub fn archive(&self) -> &str {
        &self.archive
    }

    /// Whether the input states any of the flaws given, and records that
    /// the test read each: the hypercase's outcome lists those of the flaws its
    /// test read that the input states. Each is a flaw the package
    /// registers, as it registers it. A package that uses a morphism
    /// another package owns needn't register what the morphism reads: the
    /// owner's run checks it. Registration can't see what a test reads, so
    /// a call of has is checked as it runs: one that no input's run reaches
    /// is never checked. Go: Has.
    pub fn has(&self, flaws: &[Flaw]) -> bool {
        let mut st = self.lock("a call of Has");
        if flaws.is_empty() {
            st.fault(
                "The test called Has with no flaw.".to_owned(),
                "Fix the test: give Has the flaws it reads.",
            );
            return false;
        }
        let mut has = false;
        for p in flaws {
            match self.lookup(p) {
                None => {
                    st.fault(
                        format!(
                            "The test called Has with the flaw {}, and the package registers no flaw of that name.",
                            p.name
                        ),
                        "Register the flaw, or fix the test.",
                    );
                    continue;
                }
                Some(q) if q != *p => {
                    st.fault(
                        format!(
                            "The test called Has with a flaw named {}, which the package registers with another description.",
                            p.name
                        ),
                        &format!(
                            "Keep one declaration of {}, with one description: register it, and give it to Has.",
                            p.name
                        ),
                    );
                    continue;
                }
                Some(_) => {}
            }
            st.reads.insert(p.name.clone());
            has = has || self.stated.iter().any(|s| s == p.name.as_str());
        }
        has
    }

    /// The flaws the input states that the test read, by name, which the
    /// hypercase's outcome lists, from `st`, this T's state. Has reports absent
    /// each flaw the input doesn't state, so the outcome leaves out the
    /// test's reading one, and doesn't change when the test starts or
    /// stops reading it. Go: read, which sorts them.
    pub(crate) fn read(&self, st: &TState) -> BTreeSet<Name> {
        st.reads
            .iter()
            .filter(|n| self.stated.iter().any(|s| s == n.as_str()))
            .cloned()
            .collect()
    }

    /// Records one call a jenny made, as
    /// [`Jenny::generate_with`](jenny::Jenny::generate_with) reports it: a
    /// file morphism's run passes it to generate_with, as the observer of
    /// the pipeline that makes its product. A call of kind
    /// [`Kind::Check`](jenny::Kind::Check), a check of jenny's own that
    /// failed, fails the hypercase whether or not a gap marks it. A test
    /// that observes one call itself wraps calls:
    ///
    /// ```
    /// # fn run(t: &hypercase::T, j: &jenny::Jenny<'static, String>, input: &String) {
    /// let files = j.generate_with(
    ///     |c| {
    ///         let name = c.name.clone();
    ///         t.calls(c);
    ///         eprintln!("{name}");
    ///     },
    ///     std::slice::from_ref(input),
    /// );
    /// # }
    /// ```
    ///
    /// Go: Calls.
    pub fn calls(&self, c: jenny::Call<'_>) {
        let mut st = self.lock("a call of Calls");
        st.calls += 1;
        if c.kind == jenny::Kind::Check {
            let err = match &c.err {
                Some(err) => err.to_string(),
                None => "<nil>".to_owned(),
            };
            st.fault(
                format!(
                    "jenny's own check {} failed on the input:\n  {}",
                    c.name,
                    err.replace('\n', "\n  ")
                ),
                "Fix the jenny pipeline.",
            );
        }
    }

    /// Records a failure of the test, with the text msg gives, less one
    /// final newline. Go: Error and Errorf; Go's Error words its arguments
    /// as fmt.Sprintln does, which Rust's formatting has no counterpart of.
    pub fn error(&self, msg: impl fmt::Display) {
        let msg = msg.to_string();
        let mut st = self.lock("a failure");
        st.failed = true;
        st.failures
            .push(msg.strip_suffix('\n').unwrap_or(&msg).to_owned());
    }

    /// Records a failure of the test, with no text. Go: Fail.
    pub fn fail(&self) {
        self.lock("a call of Fail").failed = true;
    }

    /// Records a failure of the test, with no text, and ends its run. Go:
    /// FailNow.
    pub fn fail_now(&self) -> ! {
        let mut st = self.lock("a call of FailNow");
        st.failed = true;
        st.ended = true;
        if st.run_thread == Some(thread::current().id()) {
            st.ended_run = true;
        }
        drop(st);
        panic::resume_unwind(Box::new(Goexit))
    }

    /// [`T::error`], then [`T::fail_now`]. Go: Fatal and Fatalf.
    pub fn fatal(&self, msg: impl fmt::Display) -> ! {
        self.error(msg);
        self.fail_now()
    }

    /// Registers a function to call when the test's run ends, however it
    /// ends, last registered first. It receives the T. A suite's cleanup
    /// runs before the hypercase's files and verdict are made, so it may fail
    /// the hypercase. Its `fail_now` ends only that cleanup, and the rest run.
    ///
    /// A morphism's cleanups run when its input's run ends, after every
    /// hypercase of the input, since the hypercases past the morphism read its
    /// product. A base input's run ends after its archive's variants. They
    /// come after the morphism's verdict, so they call nothing of T's that
    /// writes: such a call panics. A panic in one, that one or any other,
    /// fails the input's archive, which reports it, and the rest run. Go:
    /// Cleanup, whose functions take no T.
    pub fn cleanup(&self, f: impl FnOnce(&T) + Send + 'static) {
        self.lock("a call of Cleanup").cleanups.push(Box::new(f));
    }

    /// Whether the test failed on the input. Go: Failed.
    pub fn failed(&self) -> bool {
        self.st().failed
    }

    /// The test's name.
    pub(crate) fn test(&self) -> &str {
        &self.test
    }

    /// Whether the T is a morphism's.
    pub(crate) fn is_morphism(&self) -> bool {
        self.is_morphism
    }

    /// Takes the cleanups registered so far, last registered last.
    pub(crate) fn take_cleanups(&self) -> Vec<Cleanup> {
        std::mem::take(&mut self.st().cleanups)
    }

    /// Takes the last cleanup registered, or marks the run returned when
    /// none is left, so T takes no more.
    pub(crate) fn pop_cleanup(&self) -> Option<Cleanup> {
        let mut st = self.st();
        let f = st.cleanups.pop();
        if f.is_none() {
            st.returned = true;
        }
        f
    }

    /// Marks the run returned, so T takes no more.
    pub(crate) fn set_returned(&self) {
        self.st().returned = true;
    }

    /// Records a misuse of T, which fails the hypercase whether or not a gap marks
    /// it. Go: fault, for a caller that hasn't locked T.
    pub(crate) fn add_fault(&self, body: String, advice: &str) {
        self.st().fault(body, advice);
    }

    /// The flaw the package registers of p's name; p itself, for a
    /// morphism another package owns. Go: lookup.
    fn lookup(&self, p: &Flaw) -> Option<Flaw> {
        match &self.flaws {
            None => Some(p.clone()),
            Some(ps) => ps.iter().find(|q| q.name == p.name).cloned(),
        }
    }
}

impl TState {
    /// Records a misuse of T, which fails the hypercase whether or not a gap marks
    /// it: the hypercase has no outcome, and an update writes nothing for it. Each
    /// fault is recorded once. Go: fault.
    fn fault(&mut self, body: String, advice: &str) {
        let f = TFault {
            body,
            advice: advice.to_owned(),
        };
        if !self.faults.contains(&f) {
            self.faults.push(f);
        }
    }

    /// The text of the test's failure, its failure file: each message,
    /// ending with a newline. Go: failure.
    pub(crate) fn failure(&self) -> Vec<u8> {
        let mut b = Vec::new();
        for m in &self.failures {
            b.extend_from_slice(m.as_bytes());
            b.push(b'\n');
        }
        b
    }

    /// Whether the test read any flaw.
    pub(crate) fn read_any(&self) -> bool {
        !self.reads.is_empty()
    }
}

/// Which of T's buffers a [`TWriter`] writes to.
#[derive(Clone, Copy)]
enum Stream {
    Stdout,
    Stderr,
    /// Neither: a morphism's stdout, which it has none of. Go: io.Discard.
    Discard,
}

/// A writer to one of T's buffers, under its lock. Go: tWriter.
struct TWriter<'t> {
    t: &'t T,
    to: Stream,
}

impl io::Write for TWriter<'_> {
    fn write(&mut self, p: &[u8]) -> io::Result<usize> {
        match self.to {
            Stream::Stdout => self.t.lock("a write to Stdout").stdout.extend_from_slice(p),
            Stream::Stderr => self.t.lock("a write to Stderr").stderr.extend_from_slice(p),
            Stream::Discard => {}
        }
        Ok(p.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
