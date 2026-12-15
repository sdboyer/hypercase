// Ported from github.com/sdboyer/hypercase/t.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::panic;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};

use crate::archive::Name;
use crate::decl::{Error, Property};

/// What a test receives for one case: the ways it reports its verdict on
/// the case, writes the case's files and reads its input's properties.
///
/// A test fails through [`T::error`], [`T::fail`], [`T::fatal`] or
/// [`T::fail_now`], and the framework decides what a failure means: a case
/// whose test fails is a failed case, which fails its cell unless a gaps
/// line marks it, and on a frozen case is recorded and compared with what
/// the case commits. Each message given to `error` or `fatal` is the
/// failure's text, in order. `fail_now`, and so `fatal`, ends the test's
/// run: it unwinds to the framework with a payload of its own, which no
/// panic hook sees.
///
/// A test may call T's methods from threads it starts, which it scopes to
/// its run, since T is borrowed for the run alone. Failures and writes from
/// several threads are recorded in the order they come, so on a frozen
/// case, whose failure and files are compared, the test orders them.
/// `fail_now` and `fatal` end the run only from the thread that runs it:
/// elsewhere, each ends only its own thread. On the run's thread, code
/// under test that catches the unwind doesn't stop the end, as Go's
/// recover doesn't stop runtime.Goexit: the run ended through `fail_now`,
/// so a lift's run has no product, whatever it returns.
///
/// Go's T embeds the case's testing.TB, and so has its methods: hypercase
/// models no Go testing package, so this one has T's own, and none of the
/// TB's. A probe decides which inputs are for a suite, and a lift has no
/// probe, so a test has no way to skip its case, which Go's T refuses at
/// run time, "The test skipped its case":
///
/// ```compile_fail,E0599
/// fn run(t: &hypercase::T) {
///     t.skip("not today");
/// }
/// ```
///
/// hypercase expands inputs and tests itself, so a case runs no subtests
/// and doesn't run in parallel, which Go's T refuses at run time, "The test
/// called T.Run", "The test called T.Parallel":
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
/// its run returned". A suite's cleanups run inside the run; a lift's run
/// once every case of its input has, after the lift's verdict, and a call
/// of theirs that writes panics so.
pub struct T {
    archive: String,
    /// The test's name.
    test: String,
    /// A lift's test.
    is_lift: bool,
    stated: Vec<String>,
    /// The properties the package registers, which [`T::has`] looks a
    /// property up in by name; `None` for a lift another package owns. Go:
    /// property, a func that is nil for such a lift.
    properties: Option<Vec<Property>>,
    st: Mutex<TState>,
}

/// What the run's threads may change of a T. Go: the fields of T that its
/// mu guards.
#[derive(Default)]
pub(crate) struct TState {
    /// The run returned, so T takes no more.
    returned: bool,
    /// T ended the run through `fail_now`. Go: ended, whose endedSkip has
    /// no counterpart: a test can't skip its case.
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

/// One file a case's test wrote: its path under the test's directory,
/// `out/<test>/`, and its bytes. Go: wrote.
pub(crate) struct Wrote {
    pub(crate) path: String,
    pub(crate) data: Vec<u8>,
}

/// What `fail_now` unwinds with: the end of the test's run that T makes,
/// which the framework tells from a panic. Go: runtime.Goexit.
pub(crate) struct Goexit;

impl T {
    /// The T of one run of a test on a case: `stated` is the properties the
    /// input states, and `properties` those the package registers, or
    /// `None` for a lift another package owns. Go: newT, whose testing.TB
    /// has no counterpart.
    pub(crate) fn new(
        archive: &str,
        test: &str,
        is_lift: bool,
        stated: Vec<String>,
        properties: Option<Vec<Property>>,
    ) -> T {
        T {
            archive: archive.to_owned(),
            test: test.to_owned(),
            is_lift,
            stated,
            properties,
            st: Mutex::new(TState::default()),
        }
    }

    /// Locks T for what writes, a call from the run's thread or one it
    /// started. Once the run has returned, its case's files and verdict are
    /// made, so what comes then panics. Go: lock.
    fn lock(&self, what: &str) -> MutexGuard<'_, TState> {
        let st = self.st();
        if st.returned {
            drop(st);
            let mut msg = format!(
                "hypercase: {what} came on the T of {} on {} after its run returned. Wait for the goroutines the run starts before it returns.",
                self.test, self.archive
            );
            if self.is_lift {
                msg.push_str(" A lift's cleanups run once every case of its input has run, after the lift's verdict, so they call nothing of T's that writes.");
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

    /// Writes a file of the case, at a slash path under the test's
    /// directory, `out/<test>/`. The test's outputs declare it, and an
    /// update writes it as the case's golden. A lift writes its files as a
    /// suite's test does, a rendering of its product among them: they are
    /// its own case's, and never part of its product, which is what its run
    /// returns. Go: WriteFile.
    pub fn write_file(&self, path: &str, data: impl AsRef<[u8]>) {
        let mut st = self.lock("a call of WriteFile");
        st.files.push(Wrote {
            path: path.to_owned(),
            data: data.as_ref().to_vec(),
        });
    }

    /// Writes the error the code under test returned, as the case's
    /// error.txt: through the project's render_error, with the ranges of its
    /// inputs file from the project's positions, where error.txt's
    /// declaration states [`Inputs::FromPositions`](crate::decl::Inputs),
    /// and the codes of its outcome from the project's codes. Writing an
    /// error doesn't fail the test. A test writes at most one error. A
    /// lift's error is the one its run returns, so a lift calls none. Go:
    /// WriteError.
    pub fn write_error(&self, err: impl Into<Error>) {
        let mut st = self.lock("a call of WriteError");
        if self.is_lift {
            st.fault(
                format!(
                    "The lift {} called WriteError, and a lift's error is the one its Run returns.",
                    self.test
                ),
                "Fix the lift.",
            );
        } else if st.wrote_err {
            st.fault(
                "The test called WriteError twice, and a case has one error.txt.".to_owned(),
                "Fix the test: write the error the code under test returned, once.",
            );
        } else {
            st.err = Some(err.into());
            st.wrote_err = true;
        }
    }

    /// The writer of the case's stdout.txt. A lift writes no stdout.txt. Go:
    /// Stdout.
    pub fn stdout(&self) -> impl io::Write + '_ {
        let mut st = self.lock("a call of Stdout");
        if self.is_lift {
            st.fault(
                format!(
                    "The lift {} called Stdout, and a lift writes no stdout.txt.",
                    self.test
                ),
                "Fix the lift: what it writes to Stderr is its stderr.txt.",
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

    /// The writer of the case's stderr.txt. Go: Stderr.
    pub fn stderr(&self) -> impl io::Write + '_ {
        TWriter {
            t: self,
            to: Stream::Stderr,
        }
    }

    /// The name of the case's archive. Go: Archive.
    pub fn archive(&self) -> &str {
        &self.archive
    }

    /// Whether the input states any of the properties given, and records
    /// that the test read each: the case's outcome lists the properties its
    /// test read. Each is a property the package registers, as it registers
    /// it. A package that uses a lift another package owns needn't register
    /// what the lift reads: the owner's run checks it. Registration can't
    /// see what a test reads, so a call of has is checked as it runs: one
    /// that no input's run reaches is never checked. Go: Has.
    pub fn has(&self, properties: &[Property]) -> bool {
        let mut st = self.lock("a call of Has");
        if properties.is_empty() {
            st.fault(
                "The test called Has with no property.".to_owned(),
                "Fix the test: give Has the properties it reads.",
            );
            return false;
        }
        let mut has = false;
        for p in properties {
            match self.lookup(p) {
                None => {
                    st.fault(
                        format!(
                            "The test called Has with the property {}, and the package registers no property of that name.",
                            p.name
                        ),
                        "Register the property, or fix the test.",
                    );
                    continue;
                }
                Some(q) if q != *p => {
                    st.fault(
                        format!(
                            "The test called Has with a property named {}, which the package registers with another description.",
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

    /// Records one call a jenny made, as
    /// [`Jenny::generate_with`](jenny::Jenny::generate_with) reports it: a
    /// file lift's run passes it to generate_with, as the observer of the
    /// pipeline that makes its product. A call of kind
    /// [`Kind::Check`](jenny::Kind::Check), a check of jenny's own that
    /// failed, fails the case whether or not a gaps line marks it. A test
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
                    "jenny's own check {} failed on the case:\n  {}",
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
    /// runs before the case's files and verdict are made, so it may fail
    /// the case. Its `fail_now` ends only that cleanup, and the rest run.
    ///
    /// A lift's cleanups run once every case of the input has run, since
    /// the cases past the lift read its product. They come after the lift's
    /// verdict, so they call nothing of T's that writes: such a call
    /// panics. A panic in one, that one or any other, fails the input's
    /// archive, which reports it, and the rest run. Go: Cleanup, whose
    /// functions take no T.
    pub fn cleanup(&self, f: impl FnOnce(&T) + Send + 'static) {
        self.lock("a call of Cleanup").cleanups.push(Box::new(f));
    }

    /// Whether the test failed on the case. Go: Failed.
    pub fn failed(&self) -> bool {
        self.st().failed
    }

    /// The test's name.
    pub(crate) fn test(&self) -> &str {
        &self.test
    }

    /// Whether the T is a lift's.
    pub(crate) fn is_lift(&self) -> bool {
        self.is_lift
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

    /// Records a misuse of T, which fails the case whether or not a gaps
    /// line marks it. Go: fault, for a caller that hasn't locked T.
    pub(crate) fn add_fault(&self, body: String, advice: &str) {
        self.st().fault(body, advice);
    }

    /// The property the package registers of p's name; p itself, for a
    /// lift another package owns. Go: lookup.
    fn lookup(&self, p: &Property) -> Option<Property> {
        match &self.properties {
            None => Some(p.clone()),
            Some(ps) => ps.iter().find(|q| q.name == p.name).cloned(),
        }
    }
}

impl TState {
    /// Records a misuse of T, which fails the case whether or not a gaps
    /// line marks it: the case has no outcome, and an update writes nothing
    /// for it. Each fault is recorded once. Go: fault.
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

    /// The properties the test read, by name. Go: read, which sorts them.
    pub(crate) fn read(&self) -> BTreeSet<Name> {
        self.reads.clone()
    }

    /// Whether the test read any property.
    pub(crate) fn read_any(&self) -> bool {
        !self.reads.is_empty()
    }
}

/// Which of T's buffers a [`TWriter`] writes to.
#[derive(Clone, Copy)]
enum Stream {
    Stdout,
    Stderr,
    /// Neither: a lift's stdout, which it has none of. Go: io.Discard.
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
