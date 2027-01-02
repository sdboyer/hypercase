// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The rewrite table: the exact-string rules that turn the text of Go's
//! hypercase, as the Go tree's transcripts, fixtures and walkthrough
//! goldens hold it, into the text the Rust stack gives in its place. The
//! self-tests apply it when they copy a fixture into a sandbox and when
//! they compare a run with its transcript, and the walkthrough's toy
//! commits each golden of Go's toy as the table rewrites it, so Go's files
//! are never changed for Rust, and each difference between the two stacks
//! is one audited rule.
//!
//! A rule names the files of Go's it applies to, the exact text it
//! matches, what replaces each match, possibly nothing, why the Rust stack
//! says it otherwise, and how many times it fires over those files. The
//! rules apply in the table's order, each to the text the rules before it
//! left. [`check`] fails a rule that fires otherwise than it says, and so
//! one that never fires, so a rule can't outlive the text it was written
//! for, nor quietly match more than it was audited for.

use hypercase::toolchain::{self, Fact};

use crate::fixtures;

/// One rule of the rewrite table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// The files of Go's the rule applies to: those whose slash paths
    /// under the Go tree start with it, such as `testdata/transcripts/`.
    pub scope: &'static str,
    /// The exact text the rule matches. It is not empty.
    pub from: &'static str,
    /// What replaces each match: the Rust stack's text, or nothing, for a
    /// block of a case that can't arise in Rust.
    pub to: &'static str,
    /// Why the Rust stack's text differs from Go's.
    pub why: &'static str,
    /// How many matches the rule replaces over its scope, at least one.
    pub fires: usize,
}

impl Rule {
    /// The rule that rewrites a fact of Go's toolchain as what stands for
    /// it here, from [`hypercase::toolchain`], so the table and the code
    /// read the same fact.
    pub const fn fact(scope: &'static str, fact: Fact, why: &'static str, fires: usize) -> Rule {
        Rule {
            scope,
            from: fact.go,
            to: fact.rust,
            why,
            fires,
        }
    }
}

/// The bytes of `parts`, one after another, as an array of their length,
/// `N`, for [`between!`].
const fn join<const N: usize>(parts: [&str; 3]) -> [u8; N] {
    let mut out = [0; N];
    let (mut i, mut p) = (0, 0);
    while p < parts.len() {
        let bytes = parts[p].as_bytes();
        let mut j = 0;
        while j < bytes.len() {
            out[i] = bytes[j];
            i += 1;
            j += 1;
        }
        p += 1;
    }
    out
}

/// The text `$before`, then `$fact`, then `$after`, as one string, which
/// the table's compiling builds.
macro_rules! between {
    ($before:literal, $fact:expr, $after:literal) => {{
        const PARTS: [&str; 3] = [$before, $fact, $after];
        const BYTES: [u8; PARTS[0].len() + PARTS[1].len() + PARTS[2].len()] = join(PARTS);
        match std::str::from_utf8(&BYTES) {
            Ok(s) => s,
            Err(_) => panic!("the parts are text"),
        }
    }};
}

/// The bytes of `parts`, one after another, as an array of their length,
/// `N`, for [`joined!`].
const fn join_all<const N: usize>(parts: &[&str]) -> [u8; N] {
    let mut out = [0; N];
    let (mut i, mut p) = (0, 0);
    while p < parts.len() {
        let bytes = parts[p].as_bytes();
        let mut j = 0;
        while j < bytes.len() {
            out[i] = bytes[j];
            i += 1;
            j += 1;
        }
        p += 1;
    }
    out
}

/// The length of `parts`, one after another, for [`joined!`].
const fn joined_len(parts: &[&str]) -> usize {
    let (mut n, mut p) = (0, 0);
    while p < parts.len() {
        n += parts[p].len();
        p += 1;
    }
    n
}

/// The texts given, one after another, as one string, which the table's
/// compiling builds: [`between!`] of any number of parts, each a constant.
macro_rules! joined {
    ($($part:expr),+ $(,)?) => {{
        const PARTS: &[&str] = &[$($part),+];
        const BYTES: [u8; joined_len(PARTS)] = join_all(PARTS);
        match std::str::from_utf8(&BYTES) {
            Ok(s) => s,
            Err(_) => panic!("the parts are text"),
        }
    }};
}

/// [`toolchain::LANG`] between `$before` and `$after`, as a [`Fact`]: Go's
/// language in Go's text, and Rust's in Rust's.
macro_rules! lang {
    ($before:literal, $after:literal) => {
        Fact {
            go: between!($before, toolchain::LANG.go, $after),
            rust: between!($before, toolchain::LANG.rust, $after),
        }
    };
}

/// The rule that rewrites the spelling a registry records for a type, over
/// the files of `$scope`: Go's spelling, `$go`, as Rust's, `$rust`.
macro_rules! spelled {
    ($scope:expr, $go:literal, $rust:expr, $why:expr, $fires:literal) => {
        Rule {
            scope: $scope,
            from: concat!("\"spelling\": \"", $go, "\""),
            to: joined!("\"spelling\": \"", $rust, "\""),
            why: $why,
            fires: $fires,
        }
    };
}

/// The rewrite table.
pub const RULES: &[Rule] = &[
    // The rules of single transcripts, which match Go's text, as they
    // come before every other. TestRegistrationRefusals.
    Rule {
        scope: "testdata/transcripts/TestRegistrationRefusals.txt",
        from: "hypercase: the suite name \"Echo\" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the suite.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestRegistrationRefusals.txt",
        from: "$ go test  # no-run\npanic: hypercase: the suite echo has no Run. Give it the function that runs a hypercase.\n[stack]\n[exit 2]\n$ go test -run=^$  # no-run\npanic: hypercase: the suite echo has no Run. Give it the function that runs a hypercase.\n[stack]\n[exit 2]\n",
        to: "",
        why: "a suite's run is a field of Suite, which a suite can't leave out, as the compile_fail doctest of hypercase's Suite shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestRegistrationRefusals.txt",
        from: "$ go test  # unknown\npanic: hypercase: Register was given a int, which is nothing hypercase registers. Pass a decl.Project, a decl.Flaw, a decl.Property, a decl.Type, a hypercase.Suite, a hypercase.Check, a hypercase.Hypothesis, a hypercase.CrossCheck or an option, such as hypercase.Own or hypercase.Root.\n[stack]\n[exit 2]\n$ go test -run=^$  # unknown\npanic: hypercase: Register was given a int, which is nothing hypercase registers. Pass a decl.Project, a decl.Flaw, a decl.Property, a decl.Type, a hypercase.Suite, a hypercase.Check, a hypercase.Hypothesis, a hypercase.CrossCheck or an option, such as hypercase.Own or hypercase.Root.\n[stack]\n[exit 2]\n",
        to: "",
        why: "Registration::register takes Items, and nothing but what hypercase registers converts into one, as the compile_fail doctest of hypercase's Registration shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestRegistrationRefusals.txt",
        from: "$ go test  # late\n--- FAIL: TestCorpus\npanic: hypercase: Register was called after a test started. Register what the package declares from an init function, before any test runs. [recovered, repanicked]\n[stack]\n[exit 2]\n",
        to: "",
        why: "main builds the registration before any test runs, so nothing registers once one started",
        fires: 1,
    },
    // TestFlawRefusals.
    Rule {
        scope: "testdata/transcripts/TestFlawRefusals.txt",
        from: "hypercase: the flaw name \"Circular\" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the flaw.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    // TestSuiteRefusals.
    Rule {
        scope: "testdata/transcripts/TestSuiteRefusals.txt",
        from: "$ go test  # corpus-set\npanic: hypercase: the suite echo consumes hypercase_test.Script and names the Corpus \"script\". Only a suite over the raw input view, fs.FS, names a Corpus: the type a suite consumes says which archives it runs over. Remove Corpus.\n[stack]\n[exit 2]\n",
        to: "",
        why: "only a Suite of the raw input view makes a RawSuite, which names a corpus, as the compile_fail doctest of hypercase's RawSuite shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestSuiteRefusals.txt",
        from: "hypercase: the corpus type hypercase_test.Script declares the directory \"Script\", which breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the directory.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    // TestTAfterReturn, whose self-test can't pass.
    Rule {
        scope: "testdata/transcripts/TestTAfterReturn.txt",
        from: "hypercase: a failure came on the T of echo on straggler after its run returned. Wait for the goroutines the run starts before it returns.\n",
        to: "",
        why: "a test's threads are scoped to its run, which borrows T for it, so none calls T once the run has returned, and the Go test whose point that call is can't be written so that it passes: pending.txt lists its self-test, by the reason form, and the transcript parses once the panic's line, printed outside any test, is gone",
        fires: 1,
    },
    // TestTMisuse.
    Rule {
        scope: "testdata/transcripts/TestTMisuse.txt",
        from: "$ edit testdata/script/subtest.txtar  # a hypercase whose test misuses T, or fails with no message\n$ edit testdata/script/subtest-marked.txtar  # a hypercase whose test misuses T, or fails with no message\n$ edit testdata/script/parallel.txtar  # a hypercase whose test misuses T, or fails with no message\n",
        to: "",
        why: T_RUN_PARALLEL,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTMisuse.txt",
        from: "$ edit testdata/script/nil-error.txtar  # a hypercase whose test misuses T, or fails with no message\n",
        to: "",
        why: T_NIL_ERROR,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTMisuse.txt",
        from: "    script/nil-error: A test that misuses T: nil-error.\n        echo: Does what the input's do/ tree says.\n        The test called WriteError with a nil error.\n        Fix the test: write the error the code under test returned, when it returned one. An update writes nothing for this hypercase.\n",
        to: "",
        why: T_NIL_ERROR,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestTMisuse.txt",
        from: "    script/parallel: A test that misuses T: parallel.\n        echo: Does what the input's do/ tree says.\n        The test called T.Parallel, and hypercase decides which hypercases run at once: an input's hypercases run one after another, and a package runs its inputs at once with hypercase.ConcurrentInputs.\n        Fix the test. An update writes nothing for this hypercase.\n    script/subtest-marked: A test that misuses T: subtest-marked.\n        echo: Does what the input's do/ tree says.\n        The test called T.Run(\"sub\"), and a hypercase runs no subtests: hypercase expands inputs and tests itself.\n        Fix the test. An update writes nothing for this hypercase.\n    script/subtest: A test that misuses T: subtest.\n        echo: Does what the input's do/ tree says.\n        The test called T.Run(\"sub\"), and a hypercase runs no subtests: hypercase expands inputs and tests itself.\n        Fix the test. An update writes nothing for this hypercase.\n",
        to: "",
        why: T_RUN_PARALLEL,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestTMisuse.txt",
        from: "        --- FAIL: TestCorpus/script/nil-error\n            --- FAIL: TestCorpus/script/nil-error/echo\n",
        to: "",
        why: T_NIL_ERROR,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestTMisuse.txt",
        from: "        --- FAIL: TestCorpus/script/parallel\n            --- FAIL: TestCorpus/script/parallel/echo\n        --- FAIL: TestCorpus/script/subtest-marked\n            --- FAIL: TestCorpus/script/subtest-marked/echo\n        --- FAIL: TestCorpus/script/subtest\n            --- FAIL: TestCorpus/script/subtest/echo\n",
        to: "",
        why: T_RUN_PARALLEL,
        fires: 2,
    },
    // TestTCleanup.
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "$ edit testdata/script/timed.txtar  # a hypercase whose test has cleanups\n",
        to: "",
        why: T_CONTEXT,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "$ edit testdata/script/exitpanic.txtar  # a hypercase whose test has cleanups\n",
        to: "",
        why: T_GOEXIT,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "$ edit testdata/script/tbexit.txtar  # a hypercase whose test has cleanups\n",
        to: "",
        why: T_TB,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "$ edit testdata/script/misusepanic.txtar  # a hypercase whose test has cleanups\n$ edit testdata/script/misusexit.txtar  # a hypercase whose test has cleanups\n",
        to: "",
        why: T_RUN_PARALLEL,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "$ edit testdata/script/tbleak.txtar  # a hypercase whose test has cleanups\n$ edit testdata/script/tbskip.txtar  # a hypercase whose test has cleanups\n$ edit testdata/script/tbskipped.txtar  # a hypercase whose test has cleanups\n$ edit testdata/script/tbpanic.txtar  # a hypercase whose test has cleanups\n",
        to: "",
        why: T_TB,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "    script/misusepanic: A test whose cleanup panics after the test called T.Parallel.\n        echo: Does what the input's do/ tree says.\n        The test called T.Parallel, and hypercase decides which hypercases run at once: an input's hypercases run one after another, and a package runs its inputs at once with hypercase.ConcurrentInputs.\n        Fix the test. An update writes nothing for this hypercase.\n        echo panicked too: bang\n        Fix the code. An update writes nothing for this hypercase.\n    stack of the panic: [stack]\n    script/misusexit: A test whose cleanup panics after the test called T.Parallel, before another cleanup calls runtime.Goexit.\n        echo: Does what the input's do/ tree says.\n        The test called T.Parallel, and hypercase decides which hypercases run at once: an input's hypercases run one after another, and a package runs its inputs at once with hypercase.ConcurrentInputs.\n        Fix the test. An update writes nothing for this hypercase.\n        echo panicked too: crash\n        Fix the code. An update writes nothing for this hypercase.\n    stack of the panic: [stack]\n",
        to: "",
        why: T_RUN_PARALLEL,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "    A cleanup of echo's run panicked: boom\n    stack of the panic: [stack]\n    A cleanup of echo's run panicked: boom\n    stack of the panic: [stack]\n    echo failed:\n        stale handle\n    A cleanup of echo's run panicked: run broke\n    stack of the panic: [stack]\n    echo failed:\n        skipped too late\n",
        to: "",
        why: T_TB,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "        --- PASS: TestCorpus/script/exitpanic\n            --- PASS: TestCorpus/script/exitpanic/echo\n",
        to: "",
        why: T_GOEXIT,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "        --- FAIL: TestCorpus/script/misusepanic\n            --- FAIL: TestCorpus/script/misusepanic/echo\n        --- FAIL: TestCorpus/script/misusexit\n            --- FAIL: TestCorpus/script/misusexit/echo\n",
        to: "",
        why: T_RUN_PARALLEL,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "        --- FAIL: TestCorpus/script/tbexit\n            --- FAIL: TestCorpus/script/tbexit/echo\n        --- FAIL: TestCorpus/script/tbleak\n            --- FAIL: TestCorpus/script/tbleak/echo\n        --- FAIL: TestCorpus/script/tbpanic\n            --- FAIL: TestCorpus/script/tbpanic/echo\n        --- FAIL: TestCorpus/script/tbskip\n            --- FAIL: TestCorpus/script/tbskip/echo\n        --- PASS: TestCorpus/script/tbskipped\n            --- SKIP: TestCorpus/script/tbskipped/echo\n",
        to: "",
        why: T_TB,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "        --- PASS: TestCorpus/script/timed\n            --- PASS: TestCorpus/script/timed/echo\n",
        to: "",
        why: T_CONTEXT,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestTCleanup.txt",
        from: "$ edit testdata/script/exits.txtar  # a hypercase whose test's cleanup calls runtime.Goexit\n$ go test -run=TestCorpus/script/exits/  # echo\n--- FAIL: TestCorpus\n    --- FAIL: TestCorpus/script\n        --- FAIL: TestCorpus/script/exits\n            --- FAIL: TestCorpus/script/exits/echo\npanic: test executed panic(nil) or runtime.Goexit\n[stack]\n[exit 2]\n$ edit testdata/script/exitfailed.txtar  # a hypercase whose test fails, and whose cleanup calls runtime.Goexit\n$ go test -run=TestCorpus/script/exitfailed/  # echo\n    echo failed:\n        wrong value\n    echo misused T: The test called WriteError with a nil error.\n        Fix the test: write the error the code under test returned, when it returned one.\n    echo wrote to stderr:\n        a diagnostic\n--- FAIL: TestCorpus\n    --- FAIL: TestCorpus/script\n        --- FAIL: TestCorpus/script/exitfailed\n            --- FAIL: TestCorpus/script/exitfailed/echo\npanic: test executed panic(nil) or runtime.Goexit\n[stack]\n[exit 2]\n$ edit testdata/script/tbfailed.txtar  # a hypercase whose test fails through the testing.TB, and whose cleanups call runtime.Goexit and panic\n$ go test -run=TestCorpus/script/tbfailed/  # echo\n    failed around T\n    A cleanup of echo's run panicked: boom\n    stack of the panic: [stack]\n--- FAIL: TestCorpus\n    --- FAIL: TestCorpus/script\n        --- FAIL: TestCorpus/script/tbfailed\n            --- FAIL: TestCorpus/script/tbfailed/echo\npanic: test executed panic(nil) or runtime.Goexit\n[stack]\n[exit 2]\n$ edit testdata/script/exitfail.txtar  # a hypercase whose test fails with no message, and whose cleanup calls runtime.Goexit\n$ go test -run=TestCorpus/script/exitfail/  # echo\n    echo failed, with no message.\n--- FAIL: TestCorpus\n    --- FAIL: TestCorpus/script\n        --- FAIL: TestCorpus/script/exitfail\n            --- FAIL: TestCorpus/script/exitfail/echo\npanic: test executed panic(nil) or runtime.Goexit\n[stack]\n[exit 2]\n$ edit testdata/script/exitfatal.txtar  # a hypercase whose test's cleanup calls runtime.Goexit after the run ended\n$ go test -run=TestCorpus/script/exitfatal/  # echo\n    echo failed:\n        ended\n--- FAIL: TestCorpus\n    --- FAIL: TestCorpus/script\n        --- FAIL: TestCorpus/script/exitfatal\n            --- FAIL: TestCorpus/script/exitfatal/echo\npanic: test executed panic(nil) or runtime.Goexit\n[stack]\n[exit 2]\n$ edit testdata/script/exitskip.txtar  # a hypercase whose test's cleanup calls runtime.Goexit after the run ended\n$ go test -run=TestCorpus/script/exitskip/  # echo\n    echo misused T: The test skipped its hypercase: ended.\n        A test can't skip a hypercase: a probe decides which inputs are for a suite.\n--- FAIL: TestCorpus\n    --- FAIL: TestCorpus/script\n        --- FAIL: TestCorpus/script/exitskip\n            --- FAIL: TestCorpus/script/exitskip/echo\npanic: test executed panic(nil) or runtime.Goexit\n[stack]\n[exit 2]\n",
        to: "",
        why: T_GOEXIT,
        fires: 1,
    },
    // TestRootCheckRegistries.
    Rule {
        scope: "testdata/transcripts/TestRootCheckRegistries.txt",
        from: "$ edit b/_corpus_test.go  # a test file Go ignores, by its leading _\n$ edit b/.corpus_test.go  # a test file Go ignores, by its leading .\n$ go test  # pkg-a\n    testdata/hypercase/go/b/registry.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\n        Delete its harness directory, testdata/hypercase/go/b/, or restore its package's tests.\n--- FAIL: TestCorpus\n    --- PASS: TestCorpus/script\n        --- PASS: TestCorpus/script/twice\n            --- PASS: TestCorpus/script/twice/echo\nFAIL\n[exit 1]\n$ rm b/_corpus_test.go  # remove the file Go ignores\n$ rm b/.corpus_test.go  # remove the file Go ignores\n",
        to: "",
        why: "Cargo ignores no file of a package's tests/ by a leading _ or ., where Go ignores a _test.go file by either",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestRootCheckRegistries.txt",
        from: "b/x_test.go",
        to: "b/tests/x.rs",
        why: PACKAGE_TESTS,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestRootCheckRegistries.txt",
        from: "a test file a build constraint excludes",
        to: "a test file a cfg attribute excludes",
        why: "a cfg attribute on a test file's crate is what excludes it from a build, where a build constraint excludes a Go file",
        fires: 1,
    },
    // TestRawRefusals.
    Rule {
        scope: "testdata/transcripts/TestRawRefusals.txt",
        from: "hypercase: the suite echo names the corpus \"Script\", which breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the corpus's directory.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    // TestMorphismRefusals.
    Rule {
        scope: "testdata/transcripts/TestMorphismRefusals.txt",
        from: "$ go test  # morphism-no-run\npanic: hypercase: the morphism parse has no Run. Give it the function that makes its product.\n[stack]\n[exit 2]\n",
        to: "",
        why: "a morphism's run is a field of Morphism, which a morphism can't leave out, as the compile_fail doctest of hypercase's Morphism shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestMorphismRefusals.txt",
        from: "hypercase: the morphism name \"Parse\" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the morphism.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestMorphismRefusals.txt",
        from: "$ go test  # bare-morphism\npanic: hypercase: Register was given the morphism parse. Pass it to hypercase.Own, in the package that owns its test, or to hypercase.Use, in a package that only reads its product.\n[stack]\n[exit 2]\n",
        to: "",
        why: "Registration::register takes Items, and a morphism converts into none, as the compile_fail doctest of hypercase's Registration shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestMorphismRefusals.txt",
        from: "$ go test  # use-suite\npanic: hypercase: hypercase.Use was given the suite calc. It takes morphisms only: a package runs only its own suites. Register the suite, or give it to hypercase.Own, in the package that runs it.\n[stack]\n[exit 2]\n",
        to: "",
        why: "r#use takes morphisms only, and a suite converts into no Used, as the compile_fail doctest of hypercase's Used shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestMorphismRefusals.txt",
        from: "$ go test  # own-other\npanic: hypercase: hypercase.Own was given a decl.Flaw. It takes the tests the package owns, hypercase.Suite, hypercase.Morphism and hypercase.FileMorphism values, the perturbations it owns, decl.Perturbation values, and the corpus checks, hypotheses and cross-checks it owns, hypercase.Check, hypercase.Hypothesis and hypercase.CrossCheck values.\n[stack]\n[exit 2]\n",
        to: "",
        why: "own takes tests, perturbations and checks, and nothing else converts into an Owned, as a compile_fail doctest of hypercase's shapes shows",
        fires: 1,
    },
    // TestMorphismFatal.
    Rule {
        scope: "testdata/transcripts/TestMorphismFatal.txt",
        from: "$ edit testdata/script/fine.txtar  # parse calls runtime.Goexit\n$ go test  # ladder\n    script/both: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/both.txtar, out/parse/error.txt, records the error.\n    script/both: the input stopped at parse, on format's path, where the morphism returned an error, so it has no product for the input, and testdata/script/both.txtar, out/parse/error.txt, records the error.\n    script/both: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input, and testdata/script/both.txtar, out/parse/error.txt, records the error.\n    script/fine: A script every test reads, on which no morphism errs.\n        evaluate: Does what the input's evaluate/ tree says, from the stage it consumes.\n        out/evaluate/archive.txt is recorded, and the input stopped at parse, on evaluate's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n        out/evaluate/inputs is recorded, and the input stopped at parse, on evaluate's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n        out/evaluate/values.txt is recorded, and the input stopped at parse, on evaluate's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n    script/fine: A script every test reads, on which no morphism errs.\n        format: Does what the input's format/ tree says, from the stage it consumes.\n        out/format/inputs is recorded, and the input stopped at parse, on format's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n        out/format/trail.txt is recorded, and the input stopped at parse, on format's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n        out/format/values.txt is recorded, and the input stopped at parse, on format's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n    script/fine: A script every test reads, on which no morphism errs.\n        parse: Parses the script, as its parse/ tree says.\n        parse ended its run through a runtime.Goexit that T didn't make, as t.TB.FailNow and t.TB.SkipNow make, so it returned no product and no error.\n        Fix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase.\n    script/fine: A script every test reads, on which no morphism errs.\n        resolve: Resolves the parsed script, as its resolve/ tree says.\n        out/resolve/inputs is recorded, and the input stopped at parse, on resolve's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n    script/loop: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/loop.txtar, out/resolve/error.txt, records the error.\n    script/stray: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/error.txt, records the error.\n    script/stray: the input stopped at parse, on format's path, where the morphism returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/error.txt, records the error.\n    script/stray: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/error.txt, records the error.\n    what ran, in order:\n        calc ran on both\n        parse ran on both\n        calc ran on fine\n        parse ran on fine\n        calc ran on loop\n        parse ran on loop\n        resolve ran on loop\n        format's probe ran\n        format ran on loop\n        calc ran on noisy\n        parse ran on noisy\n        resolve ran on noisy\n        evaluate's probe ran\n        evaluate ran on noisy\n        format's probe ran\n        format ran on noisy\n        calc ran on stray\n        parse ran on stray\n--- FAIL: TestCorpus\n    --- FAIL: TestCorpus/script\n        --- PASS: TestCorpus/script/both\n            --- PASS: TestCorpus/script/both/calc\n            --- SKIP: TestCorpus/script/both/evaluate\n            --- SKIP: TestCorpus/script/both/format\n            --- PASS: TestCorpus/script/both/parse\n            --- SKIP: TestCorpus/script/both/resolve\n        --- FAIL: TestCorpus/script/fine\n            --- PASS: TestCorpus/script/fine/calc\n            --- FAIL: TestCorpus/script/fine/evaluate\n            --- FAIL: TestCorpus/script/fine/format\n            --- FAIL: TestCorpus/script/fine/parse\n            --- FAIL: TestCorpus/script/fine/resolve\n        --- PASS: TestCorpus/script/loop\n            --- PASS: TestCorpus/script/loop/calc\n            --- SKIP: TestCorpus/script/loop/evaluate\n            --- PASS: TestCorpus/script/loop/format\n            --- PASS: TestCorpus/script/loop/parse\n            --- PASS: TestCorpus/script/loop/resolve\n        --- PASS: TestCorpus/script/noisy\n            --- PASS: TestCorpus/script/noisy/calc\n            --- PASS: TestCorpus/script/noisy/evaluate\n            --- PASS: TestCorpus/script/noisy/format\n            --- PASS: TestCorpus/script/noisy/parse\n            --- PASS: TestCorpus/script/noisy/resolve\n        --- PASS: TestCorpus/script/stray\n            --- PASS: TestCorpus/script/stray/calc\n            --- SKIP: TestCorpus/script/stray/evaluate\n            --- SKIP: TestCorpus/script/stray/format\n            --- PASS: TestCorpus/script/stray/parse\n            --- SKIP: TestCorpus/script/stray/resolve\nFAIL\n[exit 1]\n$ edit testdata/script/fine.txtar  # parse fails with no message, then calls runtime.Goexit\n$ go test  # ladder\n    script/both: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/both.txtar, out/parse/error.txt, records the error.\n    script/both: the input stopped at parse, on format's path, where the morphism returned an error, so it has no product for the input, and testdata/script/both.txtar, out/parse/error.txt, records the error.\n    script/both: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input, and testdata/script/both.txtar, out/parse/error.txt, records the error.\n    script/fine: A script every test reads, on which no morphism errs.\n        evaluate: Does what the input's evaluate/ tree says, from the stage it consumes.\n        out/evaluate/archive.txt is recorded, and the input stopped at parse, on evaluate's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n        out/evaluate/inputs is recorded, and the input stopped at parse, on evaluate's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n        out/evaluate/values.txt is recorded, and the input stopped at parse, on evaluate's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n    script/fine: A script every test reads, on which no morphism errs.\n        format: Does what the input's format/ tree says, from the stage it consumes.\n        out/format/inputs is recorded, and the input stopped at parse, on format's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n        out/format/trail.txt is recorded, and the input stopped at parse, on format's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n        out/format/values.txt is recorded, and the input stopped at parse, on format's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n    script/fine: A script every test reads, on which no morphism errs.\n        parse: Parses the script, as its parse/ tree says.\n        parse ended its run through a runtime.Goexit that T didn't make, as t.TB.FailNow and t.TB.SkipNow make, so it returned no product and no error. It failed, with no message.\n        Fix the morphism: it returns its product, or an error that says why the input has none. An update writes nothing for this hypercase.\n    script/fine: A script every test reads, on which no morphism errs.\n        resolve: Resolves the parsed script, as its resolve/ tree says.\n        out/resolve/inputs is recorded, and the input stopped at parse, on resolve's path, where the morphism has no product for it.\n        If the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 go test ./... leaves it in place.\n    script/loop: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/loop.txtar, out/resolve/error.txt, records the error.\n    script/stray: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/error.txt, records the error.\n    script/stray: the input stopped at parse, on format's path, where the morphism returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/error.txt, records the error.\n    script/stray: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input, and testdata/script/stray.txtar, out/parse/error.txt, records the error.\n    what ran, in order:\n        calc ran on both\n        parse ran on both\n        calc ran on fine\n        parse ran on fine\n        calc ran on loop\n        parse ran on loop\n        resolve ran on loop\n        format's probe ran\n        format ran on loop\n        calc ran on noisy\n        parse ran on noisy\n        resolve ran on noisy\n        evaluate's probe ran\n        evaluate ran on noisy\n        format's probe ran\n        format ran on noisy\n        calc ran on stray\n        parse ran on stray\n--- FAIL: TestCorpus\n    --- FAIL: TestCorpus/script\n        --- PASS: TestCorpus/script/both\n            --- PASS: TestCorpus/script/both/calc\n            --- SKIP: TestCorpus/script/both/evaluate\n            --- SKIP: TestCorpus/script/both/format\n            --- PASS: TestCorpus/script/both/parse\n            --- SKIP: TestCorpus/script/both/resolve\n        --- FAIL: TestCorpus/script/fine\n            --- PASS: TestCorpus/script/fine/calc\n            --- FAIL: TestCorpus/script/fine/evaluate\n            --- FAIL: TestCorpus/script/fine/format\n            --- FAIL: TestCorpus/script/fine/parse\n            --- FAIL: TestCorpus/script/fine/resolve\n        --- PASS: TestCorpus/script/loop\n            --- PASS: TestCorpus/script/loop/calc\n            --- SKIP: TestCorpus/script/loop/evaluate\n            --- PASS: TestCorpus/script/loop/format\n            --- PASS: TestCorpus/script/loop/parse\n            --- PASS: TestCorpus/script/loop/resolve\n        --- PASS: TestCorpus/script/noisy\n            --- PASS: TestCorpus/script/noisy/calc\n            --- PASS: TestCorpus/script/noisy/evaluate\n            --- PASS: TestCorpus/script/noisy/format\n            --- PASS: TestCorpus/script/noisy/parse\n            --- PASS: TestCorpus/script/noisy/resolve\n        --- PASS: TestCorpus/script/stray\n            --- PASS: TestCorpus/script/stray/calc\n            --- SKIP: TestCorpus/script/stray/evaluate\n            --- SKIP: TestCorpus/script/stray/format\n            --- PASS: TestCorpus/script/stray/parse\n            --- SKIP: TestCorpus/script/stray/resolve\nFAIL\n[exit 1]\n",
        to: "",
        why: "hypercase's T models no Go testing package, so no code ends a morphism's run through an unwind T didn't make, as Go's runtime.Goexit does",
        fires: 1,
    },
    // TestMorphismCleanup.
    Rule {
        scope: "testdata/transcripts/TestMorphismCleanup.txt",
        from: "        parse's context in its run on fine: <nil>\n",
        to: "",
        why: "hypercase's T has no Context, so the fixture's morphism logs none in its run",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestMorphismCleanup.txt",
        from: "        parse's cleanup ran on fine, its context: context canceled\n",
        to: "        parse's cleanup ran on fine\n",
        why: "hypercase's T has no Context, so the fixture's cleanup logs none",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestMorphismCleanup.txt",
        from: "input's Go test ends",
        to: "input's run ends",
        why: "an input's hypercases run in the harness as tests of their own, with no test for the input, where Go's are subtests of the input's Go test; a morphism's cleanups run when the input's run ends, after its hypercases, and a base input's after its archive's variants, as Go's run when that Go test ends",
        fires: 1,
    },
    // TestPerturbationRefusals.
    Rule {
        scope: "testdata/transcripts/TestPerturbationRefusals.txt",
        from: "$ go test  # tr-bare\npanic: hypercase: Register was given the perturbation looped. List it in its corpus type's Perturbations, and pass it to hypercase.Own in the package that owns it.\n[stack]\n[exit 2]\n",
        to: "",
        why: "Registration::register takes Items, and a perturbation converts into none, as a compile_fail doctest of hypercase's shapes shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestPerturbationRefusals.txt",
        from: "hypercase: the corpus type hypercase_test.Script lists a perturbation named \"Looped\", which breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the perturbation.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestPerturbationRefusals.txt",
        from: "$ go test  # tr-use\npanic: hypercase: hypercase.Use was given the perturbation looped. It takes morphisms only: every package that runs a corpus type runs its perturbations, from the type's declaration. Pass the perturbation to hypercase.Own in the package that owns it.\n[stack]\n[exit 2]\n",
        to: "",
        why: "r#use takes morphisms only, and a perturbation converts into no Used, as a compile_fail doctest of hypercase's shapes shows",
        fires: 1,
    },
    // TestClassifierRefusals.
    Rule {
        scope: "testdata/transcripts/TestClassifierRefusals.txt",
        from: "hypercase: the suite echo's classifier name \"Steered\" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the classifier.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestClassifierRefusals.txt",
        from: "$ go test  # cl-no-classify\npanic: hypercase: the suite echo's classifier steered has no Classify. Give it the function that gives a hypercase's detail.\n[stack]\n[exit 2]\n",
        to: "",
        why: "a classifier's classify is a field of Classifier, which a classifier can't leave out, as the compile_fail doctest of hypercase's Classifier shows",
        fires: 1,
    },
    // TestCheckRefusals.
    Rule {
        scope: "testdata/transcripts/TestCheckRefusals.txt",
        from: "hypercase: the corpus check name \"Hypercases\" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the check.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestCheckRefusals.txt",
        from: "$ go test  # check-no-run\npanic: hypercase: the corpus check idle has no Run. Give it the function that reads the hypercases and gives its findings.\n[stack]\n[exit 2]\n",
        to: "",
        why: "a corpus check's run is a field of Check, which a check can't leave out, as a compile_fail doctest of hypercase's shapes shows",
        fires: 1,
    },
    // TestFileMorphismRefusals.
    Rule {
        scope: "testdata/transcripts/TestFileMorphismRefusals.txt",
        from: "$ go test  # file-no-run\npanic: hypercase: the file morphism import has no Run. Give it the function that makes its product's files.\n[stack]\n[exit 2]\n",
        to: "",
        why: "a file morphism's run is a field of FileMorphism, which a file morphism can't leave out, as the compile_fail doctest of hypercase's FileMorphism shows",
        fires: 1,
    },
    // TestInputsRefusals.
    Rule {
        scope: "testdata/transcripts/TestInputsRefusals.txt",
        from: "$ go test  # inputs-other\npanic: hypercase: the suite echo declares the output \"values.txt\" with an Inputs that is none of decl.InputsFunc, decl.AllInputs and decl.FromPositions. State one of them.\n[stack]\n[exit 2]\n",
        to: "",
        why: INPUTS_SHAPE,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestInputsRefusals.txt",
        from: "$ go test  # inputs-product-other\npanic: hypercase: the morphism import declares the product file \"parse/*\" with an Inputs that is none of decl.InputsFunc, decl.AllInputs and decl.FromPositions. State a decl.InputsFunc or decl.AllInputs.\n[stack]\n[exit 2]\n",
        to: "",
        why: INPUTS_SHAPE,
        fires: 1,
    },
    // TestArchiveNameRule: the archive whose name breaks the naming rule.
    Rule {
        scope: "testdata/transcripts/TestArchiveNameRule.txt",
        from: "Twice",
        to: "Thrice",
        why: "a file system that ignores case, as macOS's does by default, takes Twice.txtar for the basic fixture's twice.txtar, and Go's test fails there, so the self-test names the archive Thrice.txtar, whose name breaks the rule alike and is no other archive's in any case",
        fires: 5,
    },
    // TestGoModInCorpusDir: the manifest that makes a corpus's directory a
    // nested root.
    Rule::fact(
        "testdata/transcripts/TestGoModInCorpusDir.txt",
        toolchain::MANIFEST,
        "a nested workspace's root has a Cargo.toml with a workspace table, where a nested Go module's has a go.mod",
        8,
    ),
    // TestUsedPathWayClosesCycle: the topologies' types, as the cycle's
    // refusal names them, its stages by pointer in Go's.
    Rule {
        scope: "testdata/transcripts/TestUsedPathWayClosesCycle.txt",
        from: "*hypercase_test.Top2N",
        to: fixtures::topology::TOP2N_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 7,
    },
    Rule {
        scope: "testdata/transcripts/TestUsedPathWayClosesCycle.txt",
        from: "*hypercase_test.Top3N",
        to: fixtures::topology::TOP3N_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 5,
    },
    Rule {
        scope: "testdata/transcripts/TestUsedPathWayClosesCycle.txt",
        from: "hypercase_test.Top0",
        to: fixtures::topology::TOP0_TYPE,
        why: TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/transcripts/TestUsedPathWayClosesCycle.txt",
        from: "hypercase_test.Top1B",
        to: fixtures::topology::TOP1B_TYPE,
        why: TYPE_NAME,
        fires: 9,
    },
    Rule::fact(
        "testdata/transcripts/",
        toolchain::TEST_COMMAND,
        "cargo test --workspace runs every test of a workspace, as go test ./... runs every package's of a module",
        2077,
    ),
    Rule::fact(
        "testdata/transcripts/",
        toolchain::ROOT_MODIFIER,
        "the root a test runs under is a Cargo workspace's, not a Go module's",
        773,
    ),
    Rule::fact(
        "testdata/transcripts/",
        toolchain::ROOT,
        "the root a test runs under is a Cargo workspace's, not a Go module's",
        4,
    ),
    Rule::fact(
        "testdata/transcripts/",
        toolchain::ROOT_POSSESSIVE,
        "the root a test runs under is a Cargo workspace's, not a Go module's",
        106,
    ),
    Rule {
        scope: "testdata/transcripts/",
        from: STALE_PATTERNS.go,
        to: STALE_PATTERNS.rust,
        why: TEST_FILES_WHY,
        fires: 28,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: SANDBOX_TEST_FILES_JSON.go,
        to: SANDBOX_TEST_FILES_JSON.rust,
        why: SANDBOX_TEST_FILES_WHY,
        fires: 9,
    },
    Rule {
        scope: "testdata/transcripts/TestRootCheckRegistries.txt",
        from: TEST_FILES_DIFF_FIRST.go,
        to: TEST_FILES_DIFF_FIRST.rust,
        why: TEST_FILES_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: SANDBOX_TEST_FILES_JSON.go,
        to: SANDBOX_TEST_FILES_JSON.rust,
        why: SANDBOX_TEST_FILES_WHY,
        fires: 69,
    },
    // The command of the update each fixture's registry records.
    Rule::fact(
        "testdata/fixtures/",
        toolchain::TEST_COMMAND,
        "cargo test --workspace runs every test of a workspace, as go test ./... runs every package's of a module",
        69,
    ),
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step06/registry.json",
        from: EVALUATE_JSON.go,
        to: EVALUATE_JSON.rust,
        why: NAMED_TESTS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step07/registry.json",
        from: EVALUATE_JSON.go,
        to: EVALUATE_JSON.rust,
        why: NAMED_TESTS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step08/registry.json",
        from: EVALUATE_JSON.go,
        to: EVALUATE_JSON.rust,
        why: NAMED_TESTS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step09/registry.json",
        from: EVALUATE_REPORT_JSON.go,
        to: EVALUATE_REPORT_JSON.rust,
        why: NAMED_TESTS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step10/registry.json",
        from: EVALUATE_JSON.go,
        to: EVALUATE_JSON.rust,
        why: NAMED_TESTS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step11/registry.json",
        from: DIFFERS_EVALUATE_JSON.go,
        to: DIFFERS_EVALUATE_JSON.rust,
        why: NAMED_TESTS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~",
        from: TEST_FILES_JSON.go,
        to: TEST_FILES_JSON.rust,
        why: TEST_FILES_WHY,
        fires: 29,
    },
    // The test target each registry of the toy records, after its test
    // files: the toy's steps 3 and 4, and the tutorial's, before the rest.
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~",
        from: EVALUATE_TARGET.go,
        to: EVALUATE_TARGET.rust,
        why: TOY_TARGET_WHY,
        fires: 9,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step03",
        from: EVALUATE_TARGET.go,
        to: EVALUATE_TARGET.rust,
        why: TOY_TARGET_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step04",
        from: EVALUATE_TARGET.go,
        to: EVALUATE_TARGET.rust,
        why: TOY_TARGET_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step",
        from: CORPUS_TARGET.go,
        to: CORPUS_TARGET.rust,
        why: TOY_TARGET_WHY,
        fires: 24,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~",
        from: "\"corpusRoot\": \"walkthrough/sheets/",
        to: "\"corpusRoot\": \"rust/crates/hypercase/walkthrough/sheets/",
        why: TOY_ROOT_WHY,
        fires: 35,
    },
    // The update each registry of the toy records: the toy's, run in its
    // root.
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~",
        from: "\"dir\": \"walkthrough/sheets\",",
        to: "\"dir\": \"rust/crates/hypercase/walkthrough/sheets\",",
        why: TOY_UPDATE_WHY,
        fires: 35,
    },
    Rule::fact(
        "testdata/hypercase/go/walkthrough~sheets~",
        toolchain::TEST_COMMAND,
        "cargo test --workspace runs every test of a workspace, as go test ./... runs every package's of a module",
        35,
    ),
    Rule::fact(
        "testdata/transcripts/",
        toolchain::REGISTRATION_SITE,
        "a test target registers in the registration it passes to hypercase::main, not in an init function",
        1,
    ),
    Rule {
        scope: "testdata/transcripts/",
        from: "/corpus_test.go  # ",
        to: "/tests/corpus.rs  # ",
        why: PACKAGE_TESTS,
        fires: 51,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "$ rm corpus_test.go  # ",
        to: "$ rm tests/corpus.rs  # ",
        why: PACKAGE_TESTS,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestMergeConflictsSortByPath-markers.txt",
        from: "registry.json has git's conflict markers at byte 656.",
        to: "registry.json has git's conflict markers at byte 723.",
        why: "the Rust registry records its target and spells the fixtures' types as Rust names them, so the line the conflict starts at comes later in its bytes",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHarnessTouchesOnlyItsDirectory.txt",
        from: "#   b/corpus_test.go\n",
        to: "#   b/tests/corpus.rs\n",
        why: PACKAGE_TESTS,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestStaleEntries-",
        from: "--- PASS: TestCorpus\ntesting: warning: no tests to run\nPASS\n",
        to: "--- PASS: TestCorpus\nPASS\n",
        why: "Go's testing warns where -run selects no test below the one that runs; the Rust run's harness has no such warning, and its records are what a self-test compares",
        fires: 14,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "io/fs.FS",
        to: RAW_VIEW_PATH,
        why: RAW_INPUT_NAME,
        fires: 3,
    },
    // The fixtures' types as a registry spells them, and as a disagreement
    // names them, by its spelling and then its path, before the rules of
    // their paths.
    spelled!(
        "testdata/",
        "hypercase_test.Script",
        fixtures::SCRIPT_SPELLING,
        SPELLING,
        182
    ),
    spelled!(
        "testdata/",
        "hypercase_test.Other",
        fixtures::OTHER_SPELLING,
        SPELLING,
        2
    ),
    spelled!(
        "testdata/",
        "hypercase_test.Export",
        fixtures::chain::EXPORT_SPELLING,
        SPELLING,
        24
    ),
    spelled!(
        "testdata/",
        "*hypercase_test.Unpacked",
        fixtures::chain::UNPACKED_SPELLING,
        STAGE_SPELLING,
        2
    ),
    spelled!(
        "testdata/",
        "*hypercase_test.Parsed",
        fixtures::morphisms::PARSED_SPELLING,
        STAGE_SPELLING,
        47
    ),
    spelled!(
        "testdata/",
        "*hypercase_test.Graph",
        fixtures::morphisms::GRAPH_SPELLING,
        STAGE_SPELLING,
        30
    ),
    spelled!(
        "testdata/",
        "hypercase_test.Grid",
        fixtures::morphisms::GRID_SPELLING,
        SPELLING,
        6
    ),
    spelled!(
        "testdata/",
        "hypercase_test.Picked",
        fixtures::morphisms::PICKED_SPELLING,
        SPELLING,
        3
    ),
    Rule {
        scope: "testdata/transcripts/",
        from: "hypercase_test.Script (github.com/sdboyer/hypercase_test.Script)",
        to: joined!(fixtures::SCRIPT_SPELLING, " (", fixtures::SCRIPT_TYPE, ")"),
        why: SPELLING,
        fires: 13,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "hypercase_test.Export (github.com/sdboyer/hypercase_test.Export)",
        to: joined!(
            fixtures::chain::EXPORT_SPELLING,
            " (",
            fixtures::chain::EXPORT_TYPE,
            ")"
        ),
        why: SPELLING,
        fires: 11,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "hypercase_test.Grid (github.com/sdboyer/hypercase_test.Grid)",
        to: joined!(
            fixtures::morphisms::GRID_SPELLING,
            " (",
            fixtures::morphisms::GRID_TYPE,
            ")"
        ),
        why: SPELLING,
        fires: 3,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "*hypercase_test.Parsed (*github.com/sdboyer/hypercase_test.Parsed)",
        to: joined!(
            fixtures::morphisms::PARSED_SPELLING,
            " (",
            fixtures::morphisms::PARSED_TYPE,
            ")"
        ),
        why: STAGE_SPELLING,
        fires: 1,
    },
    // The fixtures' types' paths, as a registry records them, by Go's
    // goTypePath, and as a message names them, by reflect.Type's String.
    Rule {
        scope: "testdata/fixtures/",
        from: "github.com/sdboyer/hypercase_test.Script",
        to: fixtures::SCRIPT_TYPE,
        why: TYPE_NAME,
        fires: 148,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: "github.com/sdboyer/hypercase_test.Other",
        to: fixtures::OTHER_TYPE,
        why: TYPE_NAME,
        fires: 2,
    },
    // Step 6's stages, which Go's morphisms make by pointer and Rust's by
    // value, its second corpus type, the interface Go's pick makes, a
    // struct here, and step 10's corpus type and its stage.
    Rule {
        scope: "testdata/fixtures/",
        from: "*github.com/sdboyer/hypercase_test.Parsed",
        to: fixtures::morphisms::PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 36,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: "*github.com/sdboyer/hypercase_test.Graph",
        to: fixtures::morphisms::GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 22,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: "github.com/sdboyer/hypercase_test.Grid",
        to: fixtures::morphisms::GRID_TYPE,
        why: TYPE_NAME,
        fires: 4,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: "github.com/sdboyer/hypercase_test.Picked",
        to: fixtures::morphisms::PICKED_TYPE,
        why: TYPE_NAME,
        fires: 3,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: "github.com/sdboyer/hypercase_test.Export",
        to: fixtures::chain::EXPORT_TYPE,
        why: TYPE_NAME,
        fires: 17,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: "*github.com/sdboyer/hypercase_test.Unpacked",
        to: fixtures::chain::UNPACKED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 2,
    },
    // The functions the fixtures panic in, as a panicked hypercase's
    // error.txt names them: in the transcripts, and in the committed files
    // of a known gap, whose packed file gives each file's length.
    Rule {
        scope: "testdata/transcripts/",
        from: "github.com/sdboyer/hypercase_test.runSteered",
        to: "hypercase_selftest::fixtures::run_steered",
        why: PANIC_SITE,
        fires: 7,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "github.com/sdboyer/hypercase_test.steeredProbe",
        to: "hypercase_selftest::fixtures::steered_probe",
        why: PANIC_SITE,
        fires: 4,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "github.com/sdboyer/hypercase_test.panicDeeper",
        to: "hypercase_selftest::fixtures::panic_deeper",
        why: PANIC_SITE,
        fires: 2,
    },
    Rule {
        scope: "testdata/fixtures/morphism-errors/",
        from: "== out/parse/error.txt 63 ==\nparse: boom\nin github.com/sdboyer/hypercase_test.steerMorphism\n",
        to: "== out/parse/error.txt 71 ==\nparse: boom\nin hypercase_selftest::fixtures::morphisms::steer_morphism\n",
        why: PANIC_SITE,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "github.com/sdboyer/hypercase_test.Script",
        to: fixtures::SCRIPT_TYPE,
        why: TYPE_NAME,
        fires: 34,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "github.com/sdboyer/hypercase_test.Export",
        to: fixtures::chain::EXPORT_TYPE,
        why: TYPE_NAME,
        fires: 7,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "hypercase_test.Script",
        to: fixtures::SCRIPT_TYPE,
        why: TYPE_NAME,
        fires: 44,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "hypercase_test.Other",
        to: fixtures::OTHER_TYPE,
        why: TYPE_NAME,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "hypercase_test.Export",
        to: fixtures::chain::EXPORT_TYPE,
        why: TYPE_NAME,
        fires: 3,
    },
    // Step 6's stages and its second corpus type.
    Rule {
        scope: "testdata/transcripts/",
        from: "*github.com/sdboyer/hypercase_test.Parsed",
        to: fixtures::morphisms::PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 11,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "*github.com/sdboyer/hypercase_test.Graph",
        to: fixtures::morphisms::GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 8,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "github.com/sdboyer/hypercase_test.Grid",
        to: fixtures::morphisms::GRID_TYPE,
        why: TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "*hypercase_test.Parsed",
        to: fixtures::morphisms::PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 12,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "*hypercase_test.Graph",
        to: fixtures::morphisms::GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 9,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: "hypercase_test.Grid",
        to: fixtures::morphisms::GRID_TYPE,
        why: TYPE_NAME,
        fires: 3,
    },
    // The walkthrough toy's registries, which name its types. The raw
    // input view's, of steps 3 to 5, whose suites run over the raw trees,
    // and from step 6, each step's corpus type, Sheet, of the step's
    // package, and the sheet crate's stages. The toy is a workspace of its
    // own, whose types no test here can name; its corpus tests compare
    // each registry it commits with what it registers, as type_name names
    // it.
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step03",
        from: "io/fs.FS",
        to: RAW_VIEW_PATH,
        why: RAW_INPUT_NAME,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step04",
        from: "io/fs.FS",
        to: RAW_VIEW_PATH,
        why: RAW_INPUT_NAME,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step05",
        from: "io/fs.FS",
        to: RAW_VIEW_PATH,
        why: RAW_INPUT_NAME,
        fires: 3,
    },
    // The toy's types as its registries spell them, one way in every step,
    // before the rules of their paths.
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~",
        "sheetcorpus.Sheet",
        TOY_SHEET_SPELLING,
        SPELLING,
        51
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~",
        "sheetcorpus.CSV",
        TOY_CSV_SPELLING,
        CSV_SPELLING,
        18
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~",
        "*sheet.Parsed",
        SHEET_PARSED_SPELLING,
        STAGE_SPELLING,
        29
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~",
        "*sheet.Graph",
        SHEET_GRAPH_SPELLING,
        STAGE_SPELLING,
        14
    ),
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step06",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step06/sheetcorpus.Sheet",
        to: "step06::types::Sheet",
        why: TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step06",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Parsed",
        to: SHEET_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 4,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step06",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Graph",
        to: SHEET_GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step07",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step07/sheetcorpus.Sheet",
        to: "step07::types::Sheet",
        why: TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step07",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Parsed",
        to: SHEET_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 4,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step07",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Graph",
        to: SHEET_GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step08",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step08/sheetcorpus.Sheet",
        to: "step08::types::Sheet",
        why: TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step08",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Parsed",
        to: SHEET_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 4,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step08",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Graph",
        to: SHEET_GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step09",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step09/sheetcorpus.Sheet",
        to: "step09::types::Sheet",
        why: TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step09",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Parsed",
        to: SHEET_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 4,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step09",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Graph",
        to: SHEET_GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 2,
    },
    // The commits step 9's report names, its merge base, in full and
    // abbreviated, and HEAD, abbreviated, each by the name its report test
    // gives it, in order of appearance. A rule for a commit in full comes
    // before the rule for its abbreviation, which the full hash holds.
    Rule {
        scope: "walkthrough/sheets/step09/testdata/report.html",
        from: "9bbcd026e5b7bb84f5dfe8f0b7a3cce88abe9041",
        to: "[commit 1]",
        why: COMMIT_HASH,
        fires: 3,
    },
    Rule {
        scope: "walkthrough/sheets/step09/testdata/report.html",
        from: "9bbcd026e5b7",
        to: "[commit 1, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    Rule {
        scope: "walkthrough/sheets/step09/testdata/report.html",
        from: "f74890fcc346",
        to: "[commit 2, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    // The toy's steps 10 and 11. Their registries name each step's
    // corpus types, Sheet and CSV, of the step's package, and the sheet
    // crate's stages, as step 9's do.
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step10",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step10/sheetcorpus.Sheet",
        to: "step10::types::Sheet",
        why: TYPE_NAME,
        fires: 9,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step10",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step10/sheetcorpus.CSV",
        to: "step10::types::Csv",
        why: CSV_TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step10",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Parsed",
        to: SHEET_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 4,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step10",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Graph",
        to: SHEET_GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 2,
    },
    // The commits step 10's report names, as step 9's rules name them.
    Rule {
        scope: "walkthrough/sheets/step10/testdata/report.html",
        from: "0b7b930a128e57dfb9884c48a207784b51b5b872",
        to: "[commit 1]",
        why: COMMIT_HASH,
        fires: 3,
    },
    Rule {
        scope: "walkthrough/sheets/step10/testdata/report.html",
        from: "0b7b930a128e",
        to: "[commit 1, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    Rule {
        scope: "walkthrough/sheets/step10/testdata/report.html",
        from: "d10f51200241",
        to: "[commit 2, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step11",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step11/sheetcorpus.Sheet",
        to: "step11::types::Sheet",
        why: TYPE_NAME,
        fires: 9,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step11",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step11/sheetcorpus.CSV",
        to: "step11::types::Csv",
        why: CSV_TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step11",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Parsed",
        to: SHEET_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 4,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step11",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Graph",
        to: SHEET_GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 2,
    },
    // The commits step 11's report names, as step 9's rules name them.
    Rule {
        scope: "walkthrough/sheets/step11/testdata/report.html",
        from: "c7d1693be6a22766da408fd8cfc73a483a633446",
        to: "[commit 1]",
        why: COMMIT_HASH,
        fires: 15,
    },
    Rule {
        scope: "walkthrough/sheets/step11/testdata/report.html",
        from: "c7d1693be6a2",
        to: "[commit 1, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    Rule {
        scope: "walkthrough/sheets/step11/testdata/report.html",
        from: "9e0d69b18459",
        to: "[commit 2, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    // The toy's step 12. Its registries name its corpus types and the
    // sheet crate's stages as step 11's do, and its hypothesis's predicate
    // consumes the parsed sheet, which the root package's registry names
    // once more.
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step12",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step12/sheetcorpus.Sheet",
        to: "step12::types::Sheet",
        why: TYPE_NAME,
        fires: 9,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step12",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/step12/sheetcorpus.CSV",
        to: "step12::types::Csv",
        why: CSV_TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step12",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Parsed",
        to: SHEET_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 5,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~step12",
        from: "*github.com/sdboyer/hypercase/walkthrough/sheets/sheet.Graph",
        to: SHEET_GRAPH_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 2,
    },
    // The commits step 12's report names, as step 9's rules name them.
    Rule {
        scope: "walkthrough/sheets/step12/testdata/report.html",
        from: "79a2846d5ab67c686f8e71f995ff277195102a61",
        to: "[commit 1]",
        why: COMMIT_HASH,
        fires: 15,
    },
    Rule {
        scope: "walkthrough/sheets/step12/testdata/report.html",
        from: "79a2846d5ab6",
        to: "[commit 1, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    Rule {
        scope: "walkthrough/sheets/step12/testdata/report.html",
        from: "d90f7204f52d",
        to: "[commit 2, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    // Step 12's hypotheses, whose rules come after the rules every
    // transcript shares, so they match the text those leave.
    // TestHypothesisRefusals.
    Rule {
        scope: "testdata/transcripts/TestHypothesisRefusals.txt",
        from: "hypercase: the property name \"Circular\" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the property.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisRefusals.txt",
        from: "hypercase: the hypothesis name \"Circular\" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the hypothesis.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisRefusals.txt",
        from: "hypercase: the hypothesis circular has a prediction whose test, \"\", is no test's name, which is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Name the test.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisRefusals.txt",
        from: "$ go test  # hyp-no-property\npanic: hypercase: the hypothesis circular-stated names no property. Give it the decl.Property it classifies inputs by.\n[stack]\n[exit 2]\n",
        to: "",
        why: "a hypothesis's property is a field of Hypothesis, which a hypothesis can't leave out, as a compile_fail doctest of hypercase's shapes shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisRefusals.txt",
        from: "$ go test  # hyp-no-classify\npanic: hypercase: the hypothesis circular-stated's predicate has no Classify. Give it the function that gives an input's polarity.\n[stack]\n[exit 2]\n",
        to: "",
        why: "a predicate's classify is a field of Predicate, which a predicate can't leave out, as a compile_fail doctest of hypercase's shapes shows",
        fires: 1,
    },
    // TestHypothesisFailures: hyp-predicate-no-polarity's normal run and
    // update.
    Rule {
        scope: "testdata/transcripts/TestHypothesisFailures.txt",
        from: "$ go test  # hyp-predicate-no-polarity\n    testdata/hypercase/go/_top/registry.json differs from what the package registers (-committed +registered):\n                \"hypothesis\": {\n                  \"property\": \"circular\",\n                  \"predicate\": {\n        -           \"description\": \"Panics.\",\n        +           \"description\": \"Gives none.\",\n                    \"consumes\": {\n                      \"spelling\": \"*hypercase_test.hypParsed\",\n                      \"path\": \"*github.com/sdboyer/hypercase_test.hypParsed\"\n        Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read the diff before committing.\n    cells/interest: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/interest.txtar, out/resolve/error.txt, records the error.\n    cells/interest/perturbation/looped/go: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/interest.txtar, perturbation/looped/out/resolve/error.txt, records the error.\n    cells/loop: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/loop.txtar, out/resolve/error.txt, records the error.\n    cells/loop/perturbation/looped/go: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/loop.txtar, perturbation/looped/out/resolve/error.txt, records the error.\n    cells/missing: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/missing.txtar, out/resolve/error.txt, records the error.\n    cells/missing/perturbation/looped/go: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/missing.txtar, perturbation/looped/out/resolve/error.txt, records the error.\n    cells/negative: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/negative.txtar, out/parse/error.txt, records the error.\n    cells/negative: the input stopped at parse, on format's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/negative.txtar, out/parse/error.txt, records the error.\n    cells/negative: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/negative.txtar, out/parse/error.txt, records the error.\n    cells/negative/perturbation/looped/go: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/negative.txtar, perturbation/looped/out/parse/error.txt, records the error.\n    cells/negative/perturbation/looped/go: the input stopped at parse, on format's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/negative.txtar, perturbation/looped/out/parse/error.txt, records the error.\n    cells/negative/perturbation/looped/go: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/negative.txtar, perturbation/looped/out/parse/error.txt, records the error.\n    cells/twice/variant/cycle: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/twice.txtar, variant/cycle/out/resolve/error.txt, records the error.\n    cells/twice/perturbation/looped/go: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input, and testdata/cells/twice.txtar, perturbation/looped/out/resolve/error.txt, records the error.\n    the hypothesis circular fails: its predicate can't classify every input:\n          on cells/interest, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/interest/perturbation/looped/go, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/loop, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/loop/perturbation/looped/go, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/missing, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/missing/perturbation/looped/go, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/twice, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/twice/variant/cycle, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/twice/perturbation/looped/go, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither.\n        An update writes no findings.\n--- FAIL: TestCorpus\n    --- PASS: TestCorpus/cells\n        --- PASS: TestCorpus/cells/interest\n            --- SKIP: TestCorpus/cells/interest/evaluate\n            --- PASS: TestCorpus/cells/interest/format\n            --- PASS: TestCorpus/cells/interest/parse\n            --- PASS: TestCorpus/cells/interest/resolve\n            --- PASS: TestCorpus/cells/interest/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/interest/perturbation/looped/go/evaluate\n                --- PASS: TestCorpus/cells/interest/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/interest/perturbation/looped/go/parse\n                --- PASS: TestCorpus/cells/interest/perturbation/looped/go/resolve\n        --- PASS: TestCorpus/cells/loop\n            --- SKIP: TestCorpus/cells/loop/evaluate\n            --- PASS: TestCorpus/cells/loop/format\n            --- PASS: TestCorpus/cells/loop/parse\n            --- PASS: TestCorpus/cells/loop/resolve\n            --- PASS: TestCorpus/cells/loop/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/loop/perturbation/looped/go/evaluate\n                --- PASS: TestCorpus/cells/loop/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/loop/perturbation/looped/go/parse\n                --- PASS: TestCorpus/cells/loop/perturbation/looped/go/resolve\n        --- PASS: TestCorpus/cells/missing\n            --- SKIP: TestCorpus/cells/missing/evaluate\n            --- PASS: TestCorpus/cells/missing/format\n            --- PASS: TestCorpus/cells/missing/parse\n            --- PASS: TestCorpus/cells/missing/resolve\n            --- PASS: TestCorpus/cells/missing/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/missing/perturbation/looped/go/evaluate\n                --- PASS: TestCorpus/cells/missing/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/missing/perturbation/looped/go/parse\n                --- PASS: TestCorpus/cells/missing/perturbation/looped/go/resolve\n        --- PASS: TestCorpus/cells/negative\n            --- SKIP: TestCorpus/cells/negative/evaluate\n            --- SKIP: TestCorpus/cells/negative/format\n            --- PASS: TestCorpus/cells/negative/parse\n            --- SKIP: TestCorpus/cells/negative/resolve\n            --- PASS: TestCorpus/cells/negative/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/negative/perturbation/looped/go/evaluate\n                --- SKIP: TestCorpus/cells/negative/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/negative/perturbation/looped/go/parse\n                --- SKIP: TestCorpus/cells/negative/perturbation/looped/go/resolve\n        --- PASS: TestCorpus/cells/twice\n            --- PASS: TestCorpus/cells/twice/evaluate\n            --- PASS: TestCorpus/cells/twice/format\n            --- PASS: TestCorpus/cells/twice/parse\n            --- PASS: TestCorpus/cells/twice/resolve\n            --- PASS: TestCorpus/cells/twice/variant/cycle\n                --- SKIP: TestCorpus/cells/twice/variant/cycle/evaluate\n                --- PASS: TestCorpus/cells/twice/variant/cycle/format\n                --- PASS: TestCorpus/cells/twice/variant/cycle/parse\n                --- PASS: TestCorpus/cells/twice/variant/cycle/resolve\n            --- PASS: TestCorpus/cells/twice/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/twice/perturbation/looped/go/evaluate\n                --- PASS: TestCorpus/cells/twice/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/twice/perturbation/looped/go/parse\n                --- PASS: TestCorpus/cells/twice/perturbation/looped/go/resolve\n    --- FAIL: TestCorpus/checks\n        --- FAIL: TestCorpus/checks/circular\nFAIL\n[exit 1]\n$ FIXTURE_UPDATE_GOLDEN=1 go test  # hyp-predicate-no-polarity\n    The root-package check for the workspace-root corpus runs in normal runs, so it runs after the update: cargo test --workspace\n    cells/interest: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/interest/perturbation/looped/go: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/loop: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/loop/perturbation/looped/go: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/missing: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/missing/perturbation/looped/go: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/negative: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/negative: the input stopped at parse, on format's path, where the morphism returned an error, so it has no product for the input.\n    cells/negative: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input.\n    cells/negative/perturbation/looped/go: the input stopped at parse, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/negative/perturbation/looped/go: the input stopped at parse, on format's path, where the morphism returned an error, so it has no product for the input.\n    cells/negative/perturbation/looped/go: the input stopped at parse, on resolve's path, where the morphism returned an error, so it has no product for the input.\n    cells/twice/variant/cycle: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    cells/twice/perturbation/looped/go: the input stopped at resolve, on evaluate's path, where the morphism returned an error, so it has no product for the input.\n    the hypothesis circular fails: its predicate can't classify every input:\n          on cells/interest, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/interest/perturbation/looped/go, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/loop, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/loop/perturbation/looped/go, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/missing, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/missing/perturbation/looped/go, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/twice, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/twice/variant/cycle, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n          on cells/twice/perturbation/looped/go, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither.\n        An update writes no findings.\n--- FAIL: TestCorpus\n    --- PASS: TestCorpus/cells\n        --- PASS: TestCorpus/cells/interest\n            --- SKIP: TestCorpus/cells/interest/evaluate\n            --- PASS: TestCorpus/cells/interest/format\n            --- PASS: TestCorpus/cells/interest/parse\n            --- PASS: TestCorpus/cells/interest/resolve\n            --- PASS: TestCorpus/cells/interest/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/interest/perturbation/looped/go/evaluate\n                --- PASS: TestCorpus/cells/interest/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/interest/perturbation/looped/go/parse\n                --- PASS: TestCorpus/cells/interest/perturbation/looped/go/resolve\n        --- PASS: TestCorpus/cells/loop\n            --- SKIP: TestCorpus/cells/loop/evaluate\n            --- PASS: TestCorpus/cells/loop/format\n            --- PASS: TestCorpus/cells/loop/parse\n            --- PASS: TestCorpus/cells/loop/resolve\n            --- PASS: TestCorpus/cells/loop/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/loop/perturbation/looped/go/evaluate\n                --- PASS: TestCorpus/cells/loop/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/loop/perturbation/looped/go/parse\n                --- PASS: TestCorpus/cells/loop/perturbation/looped/go/resolve\n        --- PASS: TestCorpus/cells/missing\n            --- SKIP: TestCorpus/cells/missing/evaluate\n            --- PASS: TestCorpus/cells/missing/format\n            --- PASS: TestCorpus/cells/missing/parse\n            --- PASS: TestCorpus/cells/missing/resolve\n            --- PASS: TestCorpus/cells/missing/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/missing/perturbation/looped/go/evaluate\n                --- PASS: TestCorpus/cells/missing/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/missing/perturbation/looped/go/parse\n                --- PASS: TestCorpus/cells/missing/perturbation/looped/go/resolve\n        --- PASS: TestCorpus/cells/negative\n            --- SKIP: TestCorpus/cells/negative/evaluate\n            --- SKIP: TestCorpus/cells/negative/format\n            --- PASS: TestCorpus/cells/negative/parse\n            --- SKIP: TestCorpus/cells/negative/resolve\n            --- PASS: TestCorpus/cells/negative/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/negative/perturbation/looped/go/evaluate\n                --- SKIP: TestCorpus/cells/negative/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/negative/perturbation/looped/go/parse\n                --- SKIP: TestCorpus/cells/negative/perturbation/looped/go/resolve\n        --- PASS: TestCorpus/cells/twice\n            --- PASS: TestCorpus/cells/twice/evaluate\n            --- PASS: TestCorpus/cells/twice/format\n            --- PASS: TestCorpus/cells/twice/parse\n            --- PASS: TestCorpus/cells/twice/resolve\n            --- PASS: TestCorpus/cells/twice/variant/cycle\n                --- SKIP: TestCorpus/cells/twice/variant/cycle/evaluate\n                --- PASS: TestCorpus/cells/twice/variant/cycle/format\n                --- PASS: TestCorpus/cells/twice/variant/cycle/parse\n                --- PASS: TestCorpus/cells/twice/variant/cycle/resolve\n            --- PASS: TestCorpus/cells/twice/perturbation/looped/go\n                --- SKIP: TestCorpus/cells/twice/perturbation/looped/go/evaluate\n                --- PASS: TestCorpus/cells/twice/perturbation/looped/go/format\n                --- PASS: TestCorpus/cells/twice/perturbation/looped/go/parse\n                --- PASS: TestCorpus/cells/twice/perturbation/looped/go/resolve\n    --- FAIL: TestCorpus/checks\n        --- FAIL: TestCorpus/checks/circular\nFAIL\n[exit 1]\n",
        to: "",
        why: "a Polarity is one of the three variants of its enum, and no predicate gives a value that is none of them, as a compile_fail doctest of hypercase's shapes shows",
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisFailures.txt",
        from: "-           \"description\": \"Gives none.\",",
        to: "-           \"description\": \"Panics.\",",
        why: "the registry hyp-classifies-none's normal run compares is the one the last update wrote, hyp-predicate-panics', whose predicate panics, as the update of hyp-predicate-no-polarity, whose predicate gives no polarity, has no counterpart",
        fires: 1,
    },
    // Step 12's corpus type and stages, as the fixtures' registries and the
    // transcripts spell them and record their paths.
    spelled!(
        "testdata/",
        "hypercase_test.Cells",
        fixtures::hypotheses::CELLS_SPELLING,
        SPELLING,
        6
    ),
    spelled!(
        "testdata/",
        "*hypercase_test.hypParsed",
        fixtures::hypotheses::HYP_PARSED_SPELLING,
        STAGE_SPELLING,
        15
    ),
    spelled!(
        "testdata/",
        "*hypercase_test.hypResolved",
        fixtures::hypotheses::HYP_RESOLVED_SPELLING,
        STAGE_SPELLING,
        4
    ),
    Rule {
        scope: "testdata/fixtures/hypotheses",
        from: "github.com/sdboyer/hypercase_test.Cells",
        to: fixtures::hypotheses::CELLS_TYPE,
        why: TYPE_NAME,
        fires: 6,
    },
    Rule {
        scope: "testdata/fixtures/hypotheses",
        from: "*github.com/sdboyer/hypercase_test.hypParsed",
        to: fixtures::hypotheses::HYP_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 10,
    },
    Rule {
        scope: "testdata/fixtures/hypotheses",
        from: "*github.com/sdboyer/hypercase_test.hypResolved",
        to: fixtures::hypotheses::HYP_RESOLVED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 4,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesis",
        from: "*github.com/sdboyer/hypercase_test.hypParsed",
        to: fixtures::hypotheses::HYP_PARSED_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 5,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesis",
        from: "*hypercase_test.hypError",
        to: fixtures::hypotheses::HYP_ERROR_TYPE,
        why: STAGE_TYPE_NAME,
        fires: 1,
    },
    // How an update's packages run, which an update's skip of a hypothesis
    // a registry yet to be written may settle gives as its reason.
    Rule::fact(
        "testdata/transcripts/TestHypothesis",
        toolchain::UPDATE_ORDER,
        "cargo test --workspace runs the workspace's test targets one after another, where go test ./... runs packages at once, so the package whose registry settles a hypothesis is one whose update runs later",
        11,
    ),
    // Cross-checks, whose rules come after the rules every transcript
    // shares, so they match the text those leave. TestCrossCheckRefusals.
    Rule {
        scope: "testdata/transcripts/TestCrossCheckRefusals.txt",
        from: "hypercase: the cross-check name \"Same\" breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter. Rename the cross-check.",
        to: "hypercase: the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter",
        why: NAME_NEW,
        fires: 1,
    },
    // How an update's packages run, which an update's skip of a
    // cross-check over a test another package registers gives as its
    // reason.
    Rule::fact(
        "testdata/transcripts/TestCrossCheck",
        toolchain::UPDATE_ORDER,
        "cargo test --workspace runs the workspace's test targets one after another, where go test ./... runs packages at once, so the package that writes the files a cross-check compares is one whose update runs later",
        5,
    ),
    // How an update's packages run, which an update gives as the reason
    // it fails on none of the registries the run refuses, and a corpus
    // check's skip as the reason it can't read its hypercases yet. The rules of
    // the hypotheses and cross-checks come first, as they match the fuller
    // text.
    Rule::fact(
        "testdata/transcripts/",
        toolchain::UPDATE_RUNS,
        "cargo test --workspace runs the workspace's test targets one after another, where go test ./... runs packages at once, so a package whose update runs later may yet write a registry the run refuses",
        71,
    ),
    Rule::fact(
        "testdata/transcripts/",
        toolchain::LATER_UPDATES,
        "cargo test --workspace runs the workspace's test targets one after another, so only a package whose update runs later may yet write a registry the run refuses, where go test ./... runs packages at once and any other package's update may",
        71,
    ),
    // The tutorial's steps. Their registries name the raw
    // input view's type, in steps 3 to 5, whose suites run over the raw
    // trees, and from step 6 each step's corpus types, Sheet and Cells,
    // which the step's corpus test target declares in its module
    // parse_test, as Go's package declares them in parse_test.go.
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step03/registry.json",
        from: "io/fs.FS",
        to: RAW_VIEW_PATH,
        why: RAW_INPUT_NAME,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step04/registry.json",
        from: "io/fs.FS",
        to: RAW_VIEW_PATH,
        why: RAW_INPUT_NAME,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step05/registry.json",
        from: "io/fs.FS",
        to: RAW_VIEW_PATH,
        why: RAW_INPUT_NAME,
        fires: 1,
    },
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step06/registry.json",
        "step06.Sheet",
        TUTORIAL_SHEET_SPELLING,
        SPELLING,
        2
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step06/registry.json",
        "step06.Cells",
        TUTORIAL_CELLS_SPELLING,
        SPELLING,
        3
    ),
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step06/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step06.Sheet",
        to: TUTORIAL_SHEET_TYPE,
        why: TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step06/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step06.Cells",
        to: TUTORIAL_CELLS_TYPE,
        why: TYPE_NAME,
        fires: 3,
    },
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step07/registry.json",
        "step07.Sheet",
        TUTORIAL_SHEET_SPELLING,
        SPELLING,
        2
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step07/registry.json",
        "step07.Cells",
        TUTORIAL_CELLS_SPELLING,
        SPELLING,
        3
    ),
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step07/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step07.Sheet",
        to: TUTORIAL_SHEET_TYPE,
        why: TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step07/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step07.Cells",
        to: TUTORIAL_CELLS_TYPE,
        why: TYPE_NAME,
        fires: 3,
    },
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step08/registry.json",
        "step08.Sheet",
        TUTORIAL_SHEET_SPELLING,
        SPELLING,
        2
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step08/registry.json",
        "step08.Cells",
        TUTORIAL_CELLS_SPELLING,
        SPELLING,
        3
    ),
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step08/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step08.Sheet",
        to: TUTORIAL_SHEET_TYPE,
        why: TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step08/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step08.Cells",
        to: TUTORIAL_CELLS_TYPE,
        why: TYPE_NAME,
        fires: 3,
    },
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step09/registry.json",
        "step09.Sheet",
        TUTORIAL_SHEET_SPELLING,
        SPELLING,
        2
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step09/registry.json",
        "step09.Cells",
        TUTORIAL_CELLS_SPELLING,
        SPELLING,
        3
    ),
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step09/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step09.Sheet",
        to: TUTORIAL_SHEET_TYPE,
        why: TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step09/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step09.Cells",
        to: TUTORIAL_CELLS_TYPE,
        why: TYPE_NAME,
        fires: 3,
    },
    // The commits step 9's report names, as the toy's step 9's rules name
    // them.
    Rule {
        scope: "walkthrough/sheets/tutorial/step09/testdata/report.html",
        from: "a3efc333db99dac91ce6dd8d0b755f6fec9920dd",
        to: "[commit 1]",
        why: COMMIT_HASH,
        fires: 3,
    },
    Rule {
        scope: "walkthrough/sheets/tutorial/step09/testdata/report.html",
        from: "a3efc333db99",
        to: "[commit 1, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    Rule {
        scope: "walkthrough/sheets/tutorial/step09/testdata/report.html",
        from: "87704a3c8d61",
        to: "[commit 2, short]",
        why: COMMIT_HASH,
        fires: 1,
    },
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step10/registry.json",
        "step10.Sheet",
        TUTORIAL_SHEET_SPELLING,
        SPELLING,
        2
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step10/registry.json",
        "step10.Cells",
        TUTORIAL_CELLS_SPELLING,
        SPELLING,
        4
    ),
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step10/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step10.Sheet",
        to: TUTORIAL_SHEET_TYPE,
        why: TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step10/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step10.Cells",
        to: TUTORIAL_CELLS_TYPE,
        why: TYPE_NAME,
        fires: 4,
    },
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step11/registry.json",
        "step11.Sheet",
        TUTORIAL_SHEET_SPELLING,
        SPELLING,
        2
    ),
    spelled!(
        "testdata/hypercase/go/walkthrough~sheets~tutorial~step11/registry.json",
        "step11.Cells",
        TUTORIAL_CELLS_SPELLING,
        SPELLING,
        4
    ),
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step11/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step11.Sheet",
        to: TUTORIAL_SHEET_TYPE,
        why: TYPE_NAME,
        fires: 2,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~tutorial~step11/registry.json",
        from: "github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step11.Cells",
        to: TUTORIAL_CELLS_TYPE,
        why: TYPE_NAME,
        fires: 4,
    },
    // The notes of step 11's failing runs, which name the command of the
    // workspace's update.
    Rule::fact(
        "walkthrough/sheets/tutorial/step11/testdata/differs-",
        toolchain::TEST_COMMAND,
        "cargo test --workspace runs every test of a workspace, as go test ./... runs every package's of a module",
        3,
    ),
    // The language of the hypercase that runs a test, after a test's name
    // and a perturbation's, and in the messages that name a test or a
    // registry by it. These rules come after every other of their files,
    // whose texts are Go's as it names its own language, so that each
    // rule matches the text the others leave.
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_SLASH.go,
        to: LANG_SLASH.rust,
        why: LANG_WHY,
        fires: 5140,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_LINE.go,
        to: LANG_LINE.rust,
        why: LANG_WHY,
        fires: 2854,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_COLON.go,
        to: LANG_COLON.rust,
        why: LANG_WHY,
        fires: 2099,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_SPACE.go,
        to: LANG_SPACE.rust,
        why: LANG_WHY,
        fires: 408,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_COMMA.go,
        to: LANG_COMMA.rust,
        why: LANG_WHY,
        fires: 118,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_QUOTE.go,
        to: LANG_QUOTE.rust,
        why: LANG_WHY,
        fires: 3,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_DOUBLE_QUOTE.go,
        to: LANG_DOUBLE_QUOTE.rust,
        why: LANG_WHY,
        fires: 5,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_PAREN.go,
        to: LANG_PAREN.rust,
        why: LANG_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_NO_REGISTRY.go,
        to: LANG_NO_REGISTRY.rust,
        why: LANG_WHY,
        fires: 36,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_TEST_RUNS.go,
        to: LANG_TEST_RUNS.rust,
        why: LANG_WHY,
        fires: 15,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_NO_HYPERCASE.go,
        to: LANG_NO_HYPERCASE.rust,
        why: LANG_WHY,
        fires: 11,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_IN_REGISTRY.go,
        to: LANG_IN_REGISTRY.rust,
        why: LANG_WHY,
        fires: 3,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_IN_ONE_PACKAGE.go,
        to: LANG_IN_ONE_PACKAGE.rust,
        why: LANG_WHY,
        fires: 4,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_ENTRY.go,
        to: LANG_ENTRY.rust,
        why: LANG_WHY,
        fires: 47,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_UPDATE_OF.go,
        to: LANG_UPDATE_OF.rust,
        why: LANG_WHY,
        fires: 17,
    },
    Rule {
        scope: "testdata/transcripts/",
        from: LANG_REGISTRIES_RUN.go,
        to: LANG_REGISTRIES_RUN.rust,
        why: LANG_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: LANG_SLASH.go,
        to: LANG_SLASH.rust,
        why: LANG_WHY,
        fires: 2,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: LANG_SPACE.go,
        to: LANG_SPACE.rust,
        why: LANG_WHY,
        fires: 53,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: LANG_COLON.go,
        to: LANG_COLON.rust,
        why: LANG_WHY,
        fires: 36,
    },
    Rule {
        scope: "testdata/fixtures/",
        from: LANG_LINE.go,
        to: LANG_LINE.rust,
        why: LANG_WHY,
        fires: 2,
    },
    Rule {
        scope: "walkthrough/sheets/",
        from: LANG_SLASH.go,
        to: LANG_SLASH.rust,
        why: LANG_WHY,
        fires: 12,
    },
    Rule {
        scope: "walkthrough/sheets/",
        from: LANG_TAG.go,
        to: LANG_TAG.rust,
        why: LANG_WHY,
        fires: 221,
    },
    Rule {
        scope: "walkthrough/sheets/",
        from: LANG_COLON.go,
        to: LANG_COLON.rust,
        why: LANG_WHY,
        fires: 82,
    },
    Rule {
        scope: "walkthrough/sheets/",
        from: LANG_SPACE.go,
        to: LANG_SPACE.rust,
        why: LANG_WHY,
        fires: 64,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~",
        from: LANG_COLON.go,
        to: LANG_COLON.rust,
        why: LANG_WHY,
        fires: 11,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~",
        from: LANG_SPACE.go,
        to: LANG_SPACE.rust,
        why: LANG_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~",
        from: LANG_LINE.go,
        to: LANG_LINE.rust,
        why: LANG_WHY,
        fires: 18,
    },
    Rule {
        scope: "testdata/hypercase/go/walkthrough~sheets~",
        from: LANG_HASH.go,
        to: LANG_HASH.rust,
        why: LANG_WHY,
        fires: 8,
    },
    // TestOtherLanguageSections: the sections of the hypercase of the other
    // language, which Go's test gives as Rust's and Rust's as Go's. Once the
    // rules above have rewritten Go's own language, its text names Rust's
    // language for both, so these come after them, and each matches a
    // context in which the transcript names only the other language's.
    Rule {
        scope: OTHER_LANGUAGE,
        from: "files the Rust hypercase writes: echo's outputs, in the base and the hand-written variant, looped's variant, whose error differs from the Go one's, and gaps lines that name them",
        to: "files the Go hypercase writes: echo's outputs, in the base and the hand-written variant, looped's variant, whose error differs from the Rust one's, and gaps lines that name them",
        why: OTHER_LANGUAGE_WHY,
        fires: 6,
    },
    Rule {
        scope: OTHER_LANGUAGE,
        from: OTHER_LANGUAGE_HARNESS.rust,
        to: OTHER_LANGUAGE_HARNESS.go,
        why: OTHER_LANGUAGE_WHY,
        fires: 7,
    },
    Rule {
        scope: OTHER_LANGUAGE,
        from: "lines of Rust's echo",
        to: "lines of Go's echo",
        why: OTHER_LANGUAGE_WHY,
        fires: 1,
    },
    // The TestLangs tests: the harness of the other language, which Go's
    // tests give as Rust's and Rust's as Go's, its test files, its
    // registry's test file patterns and language, and its sections. Once
    // the rules above have rewritten Go's own, its text names Rust's for
    // both, so these come after them, and each matches a context in which
    // the transcript names only the other language's.
    Rule {
        scope: LANGS,
        from: "/tests/corpus.rs  # the test file of",
        to: "/corpus_test.go  # the test file of",
        why: LANGS_WHY,
        fires: 15,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsTestFiles.txt",
        from: "$ rm r/tests/corpus.rs  # ",
        to: "$ rm r/corpus_test.go  # ",
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsTestFiles.txt",
        from: "r/tests/more/main.rs  # ",
        to: "r/more_test.go  # ",
        why: LANGS_WHY,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsTestFiles.txt",
        from: "r/tests/.more.rs  # ",
        to: "r/.more_test.go  # ",
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsTestFiles.txt",
        from: "$ edit more_test.go  # ",
        to: "$ edit tests/more.rs  # ",
        why: PACKAGE_TESTS,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsTestFiles.txt",
        from: OTHER_STALE.rust,
        to: OTHER_STALE.go,
        why: LANGS_WHY,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsTestFiles.txt",
        from: OTHER_STALE_LISTED.rust,
        to: OTHER_STALE_LISTED.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: LANGS,
        from: LANGS_DIR_R.rust,
        to: LANGS_DIR_R.go,
        why: LANGS_WHY,
        fires: 3,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsTestFiles.txt",
        from: STALE_ORDER.go,
        to: STALE_ORDER.rust,
        why: STALE_ORDER_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsLinkedTestFiles.txt",
        from: "corpus_test.go moves to shared/, and a symbolic link to shared/corpus_test.go.d takes its place",
        to: "tests/corpus.rs moves to shared/, and a symbolic link to ../shared/corpus.rs.d takes its place",
        why: PACKAGE_TESTS,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsLinkedTestFiles.txt",
        from: "r/tests/corpus.rs moves to shared/, and a symbolic link to ../../shared/corpus.rs.d takes its place",
        to: "r/corpus_test.go moves to shared/, and a symbolic link to ../shared/corpus_test.go.d takes its place",
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsRootPackages.txt",
        from: LANGS_ROOT_PACKAGES.rust,
        to: LANGS_ROOT_PACKAGES.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsRootPackages.txt",
        from: LANGS_REGISTRY_Q.rust,
        to: LANGS_REGISTRY_Q.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsRootPackages.txt",
        from: LANGS_REMOVE_Q.rust,
        to: LANGS_REMOVE_Q.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsRootPackages.txt",
        from: LANGS_UNREGISTERED_R.rust,
        to: LANGS_UNREGISTERED_R.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsRootPackages.txt",
        from: LANGS_REMOVE_R.rust,
        to: LANGS_REMOVE_R.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: LANGS,
        from: LANGS_REGISTRY_R.rust,
        to: LANGS_REGISTRY_R.go,
        why: LANGS_WHY,
        fires: 12,
    },
    Rule {
        scope: LANGS,
        from: LANGS_SCRIPT_R.rust,
        to: LANGS_SCRIPT_R.go,
        why: LANGS_WHY,
        fires: 150,
    },
    Rule {
        scope: LANGS,
        from: LANGS_EXPORT_R.rust,
        to: LANGS_EXPORT_R.go,
        why: LANGS_WHY,
        fires: 94,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsNames.txt",
        from: LANGS_NESTED_R.rust,
        to: LANGS_NESTED_R.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsOneDirectory.txt",
        from: LANGS_DAMAGED_R.rust,
        to: LANGS_DAMAGED_R.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsOneDirectory.txt",
        from: LANGS_LATER_R.rust,
        to: LANGS_LATER_R.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsOneDirectory.txt",
        from: LANGS_UNREAD_R.rust,
        to: LANGS_UNREAD_R.go,
        why: LANGS_WHY,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsOneDirectory.txt",
        from: LANGS_UPDATE_R.rust,
        to: LANGS_UPDATE_R.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsOneDirectory.txt",
        from: LANGS_REFUSED_R.rust,
        to: LANGS_REFUSED_R.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsRootCheckRequired.txt",
        from: LANGS_UNCHECKED_A.rust,
        to: LANGS_UNCHECKED_A.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsRootCheckRequired.txt",
        from: LANGS_UNCHECKED_B.rust,
        to: LANGS_UNCHECKED_B.go,
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: LANGS_DESCRIBED_R.rust,
        to: LANGS_DESCRIBED_R.go,
        why: LANGS_WHY,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: "./r in rust: \"",
        to: "./r in go: \"",
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: " at the repository's top and FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.",
        to: " at the repository's top and FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top.",
        why: OTHER_UPDATE_WHY,
        fires: 1,
    },
    Rule {
        scope: LANGS,
        from: "/upper/go#echo/rust and script/twice/perturbation/upper/rust#echo/rust commit",
        to: "/upper/rust#echo/rust and script/twice/perturbation/upper/go#echo/go commit",
        why: COMPARED_WHY,
        fires: 2,
    },
    Rule {
        scope: LANGS,
        from: "#echo/rust commit different files.",
        to: "#echo/go commit different files.",
        why: COMPARED_WHY,
        fires: 5,
    },
    Rule {
        scope: LANGS,
        from: " and perturbation/upper/rust/out/echo/rust/values.txt differ (-go +rust):",
        to: " and perturbation/upper/go/out/echo/go/values.txt differ (-rust +go):",
        why: COMPARED_WHY,
        fires: 2,
    },
    Rule {
        scope: LANGS,
        from: "out/echo/rust/values.txt differ (-go +rust):",
        to: "out/echo/go/values.txt differ (-rust +go):",
        why: COMPARED_WHY,
        fires: 4,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: "/rust are different variants.",
        to: "/go are different variants.",
        why: COMPARED_WHY,
        fires: 3,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: " and perturbation/upper/rust/in/do/out/values.txt differ (-go +rust):",
        to: " and perturbation/upper/go/in/do/out/values.txt differ (-rust +go):",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: ", and perturbation/looped/rust/in/",
        to: ", and perturbation/looped/go/in/",
        why: COMPARED_WHY,
        fires: 4,
    },
    // The rule above has made each of the lines of this language's
    // variant, whose in/ tree went, as the lines of the other's variant,
    // which declined.
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: "are different variants.\n        perturbation/looped/rust/in/do/error is committed, and perturbation/looped/go/in/do/error isn't.\n        perturbation/looped/rust/in/resolve/error is committed, and perturbation/looped/go/in/resolve/error isn't.",
        to: "are different variants.\n        perturbation/looped/go/in/do/error is committed, and perturbation/looped/rust/in/do/error isn't.\n        perturbation/looped/go/in/resolve/error is committed, and perturbation/looped/rust/in/resolve/error isn't.",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: MARKED_OF_THREE,
        from: "/upper/rust script/errs/perturbation/upper/zig",
        to: "/upper/go script/errs/perturbation/upper/zig",
        why: COMPARED_WHY,
        fires: 3,
    },
    Rule {
        scope: MARKED_OF_THREE,
        from: "/looped/rust script/twice/perturbation/looped/zig",
        to: "/looped/go script/twice/perturbation/looped/zig",
        why: COMPARED_WHY,
        fires: 3,
    },
    Rule {
        scope: MARKED_OF_THREE,
        from: "/upper/rust script/twice/perturbation/upper/zig",
        to: "/upper/go script/twice/perturbation/upper/zig",
        why: COMPARED_WHY,
        fires: 3,
    },
    Rule {
        scope: MARKED_OF_THREE,
        from: " marked echo/rust",
        to: " marked echo/go",
        why: LANGS_WHY,
        fires: 2,
    },
    Rule {
        scope: MARKED_OF_THREE,
        from: " by its variant echo/rust",
        to: " by its variant echo/go",
        why: LANGS_WHY,
        fires: 1,
    },
    Rule {
        scope: MARKED_OF_THREE,
        from: "differ (-go +zig):",
        to: "differ (-rust +zig):",
        why: COMPARED_WHY,
        fires: 2,
    },
    Rule {
        scope: MARKED_OF_THREE,
        from: "update: go's is FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, and zig's is FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.",
        to: "update: rust's is FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, and zig's is FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top.",
        why: COMPARED_WHY,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: "perturbation/looped/rust/declined is committed",
        to: "perturbation/looped/go/declined is committed",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: "marks script/twice/perturbation/upper/rust, which is the same variant as",
        to: "marks script/twice/perturbation/upper/go, which is the same variant as",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsCompared.txt",
        from: "out/echo/rust/values.txt isn't.",
        to: "out/echo/go/values.txt isn't.",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsComparedProducts.txt",
        from: "#import/rust commit different files.",
        to: "#import/go commit different files.",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsComparedProducts.txt",
        from: "via/import/rust/quote/B1 differ (-go +rust):",
        to: "via/import/go/quote/B1 differ (-rust +go):",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: LANGS,
        from: "update: go's is FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, and rust's is FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.",
        to: "update: rust's is FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, and go's is FIXTURE_UPDATE_GOLDEN=1 go test ./... at the repository's top.",
        why: COMPARED_WHY,
        fires: 11,
    },
    Rule {
        scope: VIEWED,
        from: "/rust agrees",
        to: "/go agrees",
        why: COMPARED_WHY,
        fires: 13,
    },
    Rule {
        scope: VIEWED,
        from: "/rust differs values.txt",
        to: "/go differs values.txt",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: VIEWED,
        from: "/rust unpaired echo/rust",
        to: "/go unpaired echo/go",
        why: COMPARED_WHY,
        fires: 1,
    },
    Rule {
        scope: VIEWED,
        from: "script/twice script/twice exempt echo/rust",
        to: "script/twice script/twice exempt echo/go",
        why: LANGS_WHY,
        fires: 3,
    },
    // The TestHypothesisOtherLanguage tests: the harness of the other
    // language, which Go's tests give as Rust's and Rust's as Go's, its
    // test file and its registry. Each matches a context in which the
    // transcript names only the other language's.
    Rule {
        scope: OTHER_HYPOTHESES,
        from: "r/tests/corpus.rs  # the test file of",
        to: "r/corpus_test.go  # the test file of",
        why: OTHER_HYPOTHESES_WHY,
        fires: 3,
    },
    Rule {
        scope: OTHER_HYPOTHESES,
        from: OTHER_HYPOTHESES_HARNESS.rust,
        to: OTHER_HYPOTHESES_HARNESS.go,
        why: OTHER_HYPOTHESES_WHY,
        fires: 11,
    },
    // TestLangsApart, whose fixture has Go's harness in go/ and Rust's in
    // rust/, each named for its language: Rust's self-test runs the Rust
    // harness, and gives the corpus root Go's registry of the Go harness.
    Rule {
        scope: "testdata/fixtures/langs-apart/testdata/hypercase/go/go/registry.json",
        from: "\"dir\": \"go\",",
        to: "\"dir\": \"rust\",",
        why: APART_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "$ rm testdata/hypercase/rust/go/registry.json  # Go's registry, which its update writes",
        to: "$ rm testdata/hypercase/rust/rust/registry.json  # Rust's registry, which its update writes",
        why: APART_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "../testdata/hypercase/rust/rust",
        to: "../testdata/hypercase/go/go",
        why: APART_WHY,
        fires: 2,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "  # apart-go\n",
        to: "  # apart-rust\n",
        why: APART_WHY,
        fires: 5,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "$ edit testdata/hypercase/rust/rust/registry.json  # the registry the other language's update writes for its harness in rust/",
        to: "$ edit testdata/hypercase/go/go/registry.json  # the registry the other language's update writes for its harness in go/",
        why: APART_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "$ edit testdata/hypercase/rust/rust/registry.json  # the other language's registry, whose suite consumes the corpus type of script, where Go's suite reads its raw input views",
        to: "$ edit testdata/hypercase/go/go/registry.json  # the other language's registry, whose suite consumes the corpus type of script, where Rust's suite reads its raw input views",
        why: APART_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "$ edit testdata/hypercase/rust/rust/registry.json  # the other language's registry, whose harness runs echo too, over the raw input views of script and more, where Go's runs over script's alone",
        to: "$ edit testdata/hypercase/go/go/registry.json  # the other language's registry, whose harness runs echo too, over the raw input views of script and more, where Rust's runs over script's alone",
        why: APART_WHY,
        fires: 1,
    },
    // The rules above leave both lines of the disagreement named for
    // Rust's harness, the first of them Go's, whose lines are in the order
    // of the registries' packages, go's before rust's.
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "          ./rust in rust: the raw input view, raw, which a suite's Corpus names\n          ./rust in rust: script::Script (script::Script): \"Scripts.\"\n",
        to: "          ./go in go: hypercase_test.Script (github.com/sdboyer/hypercase_test.Script): \"Scripts.\"\n          ./rust in rust: the raw input view, raw, which a suite's Corpus names\n",
        why: APART_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "          ./rust in rust: testdata/script/\n          ./rust in rust: testdata/more/ and testdata/script/\n",
        to: "          ./go in go: testdata/more/ and testdata/script/\n          ./rust in rust: testdata/script/\n",
        why: APART_WHY,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestLangsApart.txt",
        from: "run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace in go and ",
        to: "run FIXTURE_UPDATE_GOLDEN=1 go test ./... in go and ",
        why: OTHER_UPDATE_WHY,
        fires: 2,
    },
    // The blob hashes git gives step 12's findings, in the transcripts'
    // diffs of them between two commits.
    Rule {
        scope: "testdata/transcripts/TestHypothesisPair.txt",
        from: "index 38028a9..4f46130",
        to: "index 0e1c48c..c3ceb8d",
        why: FINDINGS_HASH,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisProvenance.txt",
        from: "index 38028a9..c27ba57",
        to: "index 0e1c48c..93ea3a0",
        why: FINDINGS_HASH,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisVariantGap.txt",
        from: "index 38028a9..5e7240b",
        to: "index 0e1c48c..8c95270",
        why: FINDINGS_HASH,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisViolation.txt",
        from: "index 9315809..391964b",
        to: "index d46e988..d6eec09",
        why: FINDINGS_HASH,
        fires: 1,
    },
    Rule {
        scope: "testdata/transcripts/TestHypothesisViolation.txt",
        from: "index 38028a9..405614a",
        to: "index 0e1c48c..5be66d8",
        why: FINDINGS_HASH,
        fires: 1,
    },
];

/// Why a rule names a registry's test file patterns as Rust's run records
/// them.
const TEST_FILES_WHY: &str = "a registry records the patterns of its harness's test files, toolchain::TEST_FILES, which Rust's run writes as its package's tests directory's files and main.rs files, where Go's writes its _test.go files";

/// Why the toy's registries record the directories of their updates apart.
const TOY_UPDATE_WHY: &str = "a registry records the directory its update runs in by its path from the top of the repository, and the toy's update runs in the toy's root, walkthrough/sheets/ in the Go tree and rust/crates/hypercase/walkthrough/sheets/ in the Rust one";

/// Why the toy's registries record their corpus roots apart.
const TOY_ROOT_WHY: &str = "a registry is at the top of the repository and records its package's corpus root by its path from there, and the toy is walkthrough/sheets/ in the Go tree and rust/crates/hypercase/walkthrough/sheets/ in the Rust one, so each corpus root of the toy is a step of one or the other";

/// [`toolchain::TEST_FILES`] as the refusal of a stale registry lists them.
const STALE_PATTERNS: Fact = Fact {
    go: joined!(
        "its test file patterns, ",
        toolchain::TEST_FILES.go[0],
        ", match"
    ),
    rust: joined!(
        "its test file patterns, ",
        toolchain::TEST_FILES.rust[0],
        " and ",
        toolchain::TEST_FILES.rust[1],
        ", match"
    ),
};

/// [`toolchain::TEST_FILES`] as a registry's JSON lists them.
const TEST_FILES_JSON: Fact = Fact {
    go: joined!(
        "\"testFiles\": [\n    \"",
        toolchain::TEST_FILES.go[0],
        "\"\n  ]"
    ),
    rust: joined!(
        "\"testFiles\": [\n    \"",
        toolchain::TEST_FILES.rust[0],
        "\",\n    \"",
        toolchain::TEST_FILES.rust[1],
        "\"\n  ]"
    ),
};

/// The test target of each run in a self-test's sandbox: the child, the
/// self-test crate's binary hypercase-selftest-child.
const CHILD_TARGET: &str = "hypercase-selftest-child";

/// Why a rule names a registry's test file patterns, and the target after
/// them, as Rust's run in a self-test's sandbox records them.
const SANDBOX_TEST_FILES_WHY: &str = "a registry records the patterns of its harness's test files, toolchain::TEST_FILES, which Rust's run writes as its package's tests directory's files and main.rs files, where Go's writes its _test.go files, and Rust's run writes after them the test target that ran, which in a self-test's sandbox is the child, hypercase-selftest-child, where Go's writes no target";

/// [`TEST_FILES_JSON`] in a registry of a self-test's sandbox, followed in
/// Rust's by the target the child's run writes.
const SANDBOX_TEST_FILES_JSON: Fact = Fact {
    go: TEST_FILES_JSON.go,
    rust: joined!(
        TEST_FILES_JSON.rust,
        ",\n  \"target\": \"",
        CHILD_TARGET,
        "\""
    ),
};

/// Why a rule names the test target a registry of the toy records.
const TOY_TARGET_WHY: &str = "Rust's run writes in a registry, after its test files, the test target that ran, the one of its crate that calls hypercase::main, which for the toy's steps 3 and 4 and the tutorial's is evaluate_test, and for the toy's later steps corpus_test, where Go's writes no target";

/// The end of a registry's test files and the start of its update, as Go's
/// registry has them, and as Rust's has them with the target evaluate_test
/// between.
const EVALUATE_TARGET: Fact = Fact {
    go: "\n  ],\n  \"update\": {",
    rust: "\n  ],\n  \"target\": \"evaluate_test\",\n  \"update\": {",
};

/// [`EVALUATE_TARGET`], with the target corpus_test.
const CORPUS_TARGET: Fact = Fact {
    go: EVALUATE_TARGET.go,
    rust: "\n  ],\n  \"target\": \"corpus_test\",\n  \"update\": {",
};

/// Why a rule names a registry's test file patterns as the files of the
/// test targets a tutorial step's manifest names.
const NAMED_TESTS_WHY: &str = "the tutorial's steps from 6 on turn off the test targets of their tests directory, with autotests = false, and name their test targets in [[test]] tables with no path, so Rust's run records the files Cargo finds each at, by its name, where Go's records its _test.go files";

/// The test files of a tutorial step whose one test target is
/// evaluate_test, as its registry's JSON lists them.
const EVALUATE_JSON: Fact = Fact {
    go: TEST_FILES_JSON.go,
    rust: "\"testFiles\": [\n    \"tests/evaluate_test.rs\",\n    \"tests/evaluate_test/main.rs\"\n  ]",
};

/// The test files of a tutorial step whose test targets are evaluate_test
/// and report_test, as its registry's JSON lists them.
const EVALUATE_REPORT_JSON: Fact = Fact {
    go: TEST_FILES_JSON.go,
    rust: "\"testFiles\": [\n    \"tests/evaluate_test.rs\",\n    \"tests/evaluate_test/main.rs\",\n    \"tests/report_test.rs\",\n    \"tests/report_test/main.rs\"\n  ]",
};

/// The test files of a tutorial step whose test targets are differs_test
/// and evaluate_test, as its registry's JSON lists them.
const DIFFERS_EVALUATE_JSON: Fact = Fact {
    go: TEST_FILES_JSON.go,
    rust: "\"testFiles\": [\n    \"tests/differs_test.rs\",\n    \"tests/differs_test/main.rs\",\n    \"tests/evaluate_test.rs\",\n    \"tests/evaluate_test/main.rs\"\n  ]",
};

/// The first of [`toolchain::TEST_FILES`], as the last context line of a
/// diff of a registry's format shows it.
const TEST_FILES_DIFF_FIRST: Fact = Fact {
    go: joined!("\"", toolchain::TEST_FILES.go[0], "\"\n        Run "),
    rust: joined!("\"", toolchain::TEST_FILES.rust[0], "\",\n        Run "),
};

/// Why a rule names the language of the hypercase that runs a test as
/// Rust's.
const LANG_WHY: &str = "each hypercase writes its own language, toolchain::LANG, after a test's name and a perturbation's, in a hypercase's sections, its gaps lines and its addresses, and names it in its messages and its registries, so where Go's writes go, Rust's writes rust";

/// [`toolchain::LANG`] in the text around it in Go's files, each as Go's
/// text and as Rust's, which [`lang!`] builds from LANG as the table
/// compiles, so that no rule writes the language down.
const LANG_SLASH: Fact = lang!("/", "/");
const LANG_LINE: Fact = lang!("/", "\n");
const LANG_COLON: Fact = lang!("/", ":");
const LANG_SPACE: Fact = lang!("/", " ");
const LANG_COMMA: Fact = lang!("/", ",");
const LANG_QUOTE: Fact = lang!("/", "'");
const LANG_DOUBLE_QUOTE: Fact = lang!("/", "\"");
const LANG_PAREN: Fact = lang!("/", ")");
const LANG_TAG: Fact = lang!("/", "<");
const LANG_HASH: Fact = lang!("/", "#");
const LANG_NO_REGISTRY: Fact = lang!("no ", " registry");
const LANG_TEST_RUNS: Fact = lang!(" ", " test runs over");
const LANG_NO_HYPERCASE: Fact = lang!("no ", " hypercase under");
const LANG_IN_REGISTRY: Fact = lang!("in a ", " registry");
const LANG_IN_ONE_PACKAGE: Fact = lang!("in one ", " package");
const LANG_ENTRY: Fact = lang!(" in ", ": ");
const LANG_UPDATE_OF: Fact = lang!("the update of the ", " package in ");
const LANG_REGISTRIES_RUN: Fact = lang!("the ", " registries whose updates run ");

/// Why a rule names a findings file's blob hash as Rust's.
const FINDINGS_HASH: &str = "the findings name each variant of a perturbation, and each hypercase of a test that a polarity or a violation names, with the language of the hypercase that wrote them, rust where Go's name go, so git hashes the file Rust's update writes otherwise than Go's";

/// The transcript whose run has the sections of the other language's
/// hypercase.
const OTHER_LANGUAGE: &str = "testdata/transcripts/TestOtherLanguageSections.txt";

/// The root package's harness directory of the other language's hypercase,
/// in TestOtherLanguageSections, which names only that language's.
const OTHER_LANGUAGE_HARNESS: Fact = lang!("testdata/hypercase/", "/_top");

/// Why a rule names the other language's hypercase as Go's.
const OTHER_LANGUAGE_WHY: &str = "TestOtherLanguageSections gives an archive the sections of the hypercase of a language other than the one that runs it, Rust's in Go's test and Go's in Rust's";

/// The transcripts of the TestLangs tests, whose corpus root has the
/// harness of the other language's hypercase.
const LANGS: &str = "testdata/transcripts/TestLangs";

/// Why a rule of TestLangsApart names Rust's harness and Go's apart.
const APART_WHY: &str = "the fixture langs-apart has Go's harness in go/, which the registration apart-go registers, and Rust's in rust/, which apart-rust registers, so where Go's test runs Go's harness and gives the corpus root Rust's registry of rust, Rust's runs Rust's harness and gives the corpus root Go's registry of go";

/// Why a rule names the update the other language's registry records as
/// Go's.
const OTHER_UPDATE_WHY: &str = "the TestLangs tests give the corpus root a registry of the language other than the one that runs them, which records that language's update, Rust's in Go's tests and Go's in Rust's, and the rule of the test command has made Go's update in Go's text Rust's";

/// The transcripts of the TestHypothesisOtherLanguage tests, whose corpus
/// root has the harness of the other language's hypercase.
const OTHER_HYPOTHESES: &str = "testdata/transcripts/TestHypothesisOtherLanguage";

/// The harness directory of the other language's harness r, in the
/// TestHypothesisOtherLanguage tests.
const OTHER_HYPOTHESES_HARNESS: Fact = lang!("testdata/hypercase/", "/r/");

/// Why a rule of the TestHypothesisOtherLanguage tests names the other
/// language's harness as Go's.
const OTHER_HYPOTHESES_WHY: &str = "the TestHypothesisOtherLanguage tests give the corpus root a harness of the language other than the one that runs them, Rust's in Go's tests and Go's in Rust's, with its test file and its registry";

/// The transcript of TestLangsViewed, which notes the inputs of the
/// cross-check hypercase view shows built in.
const VIEWED: &str = "testdata/transcripts/TestLangsViewed.txt";

/// The transcript of TestLangsMarkedOfThree, whose third language, zig,
/// each language's test gives the other language's update.
const MARKED_OF_THREE: &str = "testdata/transcripts/TestLangsMarkedOfThree.txt";

/// Why a rule of the TestLangsCompared tests, or of TestLangsViewed, names
/// each language's hypercase or variant, its files and its update in the order
/// of the registries of their packages.
const COMPARED_WHY: &str = "the root-package check names the hypercases of a test, and the variants of a perturbation, that two languages run in the order of their registries, by their packages, as hypercase view's built-in cross-check lists them, and in the TestLangsCompared tests and TestLangsViewed the root package, ., is the language's that runs the test, and r the other language's, Rust's in Go's test and Go's in Rust's, so where Go's text names Go's hypercase or variant, its files and its update first and Rust's after, Rust's names Rust's first and Go's after";

/// Why a rule names the other language's harness as Go's.
const LANGS_WHY: &str = "the TestLangs tests give the corpus root a harness of the language other than the one that runs them, Rust's in Go's tests and Go's in Rust's, with its test files, its registry and its sections";

/// The refusal of the other language's stale registry, r's, by its path
/// and its test file patterns, each as Go's text and as Rust's: Rust's in
/// Go's, and Go's in Rust's. A rule rewrites each from its Rust text to its
/// Go text, once the rule of [`STALE_PATTERNS`] has rewritten Go's own.
const OTHER_STALE: Fact = Fact {
    go: joined!(
        "testdata/hypercase/",
        toolchain::LANG.go,
        "/r/registry.json is a registry, and ",
        STALE_PATTERNS.go
    ),
    rust: joined!(
        "testdata/hypercase/",
        toolchain::LANG.rust,
        "/r/registry.json is a registry, and ",
        STALE_PATTERNS.rust
    ),
};
const OTHER_STALE_LISTED: Fact = Fact {
    go: joined!(
        "testdata/hypercase/",
        toolchain::LANG.go,
        "/r/registry.json: ",
        STALE_PATTERNS.go
    ),
    rust: joined!(
        "testdata/hypercase/",
        toolchain::LANG.rust,
        "/r/registry.json: ",
        STALE_PATTERNS.rust
    ),
};

/// Why a rule gives the refusal of the other language's stale registry
/// before that of the test's own.
const STALE_ORDER_WHY: &str = "a run refuses stale registries in the order of their paths, and the corpus root's registries of Go's harnesses are in testdata/hypercase/go/, before Rust's in testdata/hypercase/rust/, so where Go's test refuses its own registry of b before the other language's of r, Rust's refuses the other language's of r, Go's, before its own of b";

/// What follows the test file patterns in the refusal of a stale registry,
/// to the path of the registry's harness directory, whose language and
/// package follow, then [`STALE_TAIL`].
const STALE_REST: &str = " no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\n        Delete its harness directory, testdata/hypercase/";

/// What follows the language and package of the stale registry's harness
/// directory, to the end of the refusal's message.
const STALE_TAIL: &str = "/, or restore its package's tests.\n";

/// The refusals of TestLangsTestFiles' two stale registries, b's of the
/// test's own language and r's of the other, once the rules of
/// [`STALE_PATTERNS`] and [`OTHER_STALE`] have rewritten them: b's first in
/// Go's text, and r's first in Rust's.
const STALE_ORDER: Fact = Fact {
    go: joined!(
        "    testdata/hypercase/",
        toolchain::LANG.rust,
        "/b/registry.json is a registry, and ",
        STALE_PATTERNS.rust,
        STALE_REST,
        toolchain::LANG.rust,
        "/b",
        STALE_TAIL,
        "    ",
        OTHER_STALE.go,
        STALE_REST,
        toolchain::LANG.go,
        "/r",
        STALE_TAIL
    ),
    rust: joined!(
        "    ",
        OTHER_STALE.go,
        STALE_REST,
        toolchain::LANG.go,
        "/r",
        STALE_TAIL,
        "    testdata/hypercase/",
        toolchain::LANG.rust,
        "/b/registry.json is a registry, and ",
        STALE_PATTERNS.rust,
        STALE_REST,
        toolchain::LANG.rust,
        "/b",
        STALE_TAIL
    ),
};
/// [`toolchain::LANG`] where the TestLangs transcripts name the other
/// language's hypercase: in the paths of its harness directories' files,
/// its registries among them, and in a second root package of it. A rule
/// rewrites each from its Rust text to its Go text. Each path's context is one in which the
/// transcript names the other language's registry, and not its own of the
/// same harness, as TestLangsOneDirectory's removal of r's registry does.
const LANGS_REGISTRY_R: Fact = lang!(
    "testdata/hypercase/",
    "/r/registry.json  # the registry the other language's update writes"
);
const LANGS_REGISTRY_Q: Fact = lang!("testdata/hypercase/", "/q/registry.json");
const LANGS_REMOVE_Q: Fact = lang!("testdata/hypercase/", "/q  # remove the second");
const LANGS_DESCRIBED_R: Fact = lang!(
    "testdata/hypercase/",
    "/r/registry.json  # the other language's echo, described"
);
const LANGS_REMOVE_R: Fact = lang!(
    "testdata/hypercase/",
    "/r/registry.json  # remove the first"
);
const LANGS_NESTED_R: Fact = lang!("n/testdata/hypercase/", "/r/registry.json");
const LANGS_DAMAGED_R: Fact = lang!("testdata/hypercase/", "/r/registry.json  # a damaged");
const LANGS_LATER_R: Fact = lang!(
    "testdata/hypercase/",
    "/r/registry.json  # a registry of the other"
);
const LANGS_UPDATE_R: Fact = lang!("the update of the ", " package in r ");
const LANGS_UNREAD_R: Fact = lang!("testdata/hypercase/", "/r/registry.json can't be read");
const LANGS_REFUSED_R: Fact = lang!(
    "testdata/hypercase/",
    "/r/registry.json: it is not a registry"
);
const LANGS_DIR_R: Fact = lang!("its harness directory, testdata/hypercase/", "/r/");
const LANGS_UNREGISTERED_R: Fact = lang!(
    "testdata/hypercase/",
    "/r can't be read: it has no registry.json"
);
const LANGS_SCRIPT_R: Fact = lang!("testdata/hypercase/", "/r/script/");
const LANGS_EXPORT_R: Fact = lang!("testdata/hypercase/", "/r/export/");
const LANGS_ROOT_PACKAGES: Fact = lang!("./q and ./r, each in a ", " registry");

/// The refusal of a language none of whose registries over the corpus
/// root records the root-package check, from the language it names
/// through the package it says to register the check in, as Go's text
/// and as Rust's.
const UNCHECKED: Fact = Fact {
    go: joined!(
        "no ",
        toolchain::LANG.go,
        " registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\n        Register the root-package check in one ",
        toolchain::LANG.go,
        " package"
    ),
    rust: joined!(
        "no ",
        toolchain::LANG.rust,
        " registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\n        Register the root-package check in one ",
        toolchain::LANG.rust,
        " package"
    ),
};

/// [`UNCHECKED`] where TestLangsRootCheckRequired's transcript gives it of
/// the other language: in the run of the root package, raw-pkg-a, and in
/// the run of b that follows it. A rule rewrites each from its Rust text
/// to its Go text, once the rules of the language have rewritten Go's own.
/// Each refusal's context is the run that gives it, since the transcript's
/// last run gives the refusal of its own language, whose text the rules of
/// the language leave the same.
const LANGS_UNCHECKED_A: Fact = Fact {
    go: joined!(
        "  # raw-pkg-a\n    for the ",
        toolchain::ROOT_MODIFIER.rust,
        " corpus, ",
        UNCHECKED.go
    ),
    rust: joined!(
        "  # raw-pkg-a\n    for the ",
        toolchain::ROOT_MODIFIER.rust,
        " corpus, ",
        UNCHECKED.rust
    ),
};
const LANGS_UNCHECKED_B: Fact = Fact {
    go: joined!(
        "[exit 1]\n$ go test ./b  # raw-pkg-b\n    for the ",
        toolchain::ROOT_MODIFIER.rust,
        " corpus, ",
        UNCHECKED.go
    ),
    rust: joined!(
        "[exit 1]\n$ go test ./b  # raw-pkg-b\n    for the ",
        toolchain::ROOT_MODIFIER.rust,
        " corpus, ",
        UNCHECKED.rust
    ),
};

/// What std::any::type_name names the tutorial's corpus types from step 6
/// on, as its registries name them: each step's are declared in the
/// module parse_test of its corpus test target, evaluate_test.
const TUTORIAL_SHEET_TYPE: &str = "evaluate_test::parse_test::Sheet";
const TUTORIAL_CELLS_TYPE: &str = "evaluate_test::parse_test::Cells";

/// How the tutorial's registries spell its corpus types, by their last
/// module and their names, where Go's spell them by the step's package, as
/// `step06.Sheet`. The tutorial's corpus tests, which compare each registry
/// it commits with what it registers, check them.
const TUTORIAL_SHEET_SPELLING: &str = "parse_test::Sheet";
const TUTORIAL_CELLS_SPELLING: &str = "parse_test::Cells";

/// How the toy's registries spell its corpus types, each step's module
/// types' Sheet and Csv, and the sheet crate's stages, by their last
/// modules and their names, where Go's spell them `sheetcorpus.Sheet`,
/// `sheetcorpus.CSV`, `*sheet.Parsed` and `*sheet.Graph`. The toy's corpus
/// tests, which compare each registry it commits with what it registers,
/// check them.
const TOY_SHEET_SPELLING: &str = "types::Sheet";
const TOY_CSV_SPELLING: &str = "types::Csv";
const SHEET_PARSED_SPELLING: &str = "sheet::Parsed";
const SHEET_GRAPH_SPELLING: &str = "resolve::Graph";

/// Why a rule names the toy's corpus type of a CSV export as Rust does.
const CSV_TYPE_NAME: &str = "a type is named as std::any::type_name names it, by its module path, where Go's registry names it by its package's import path, and Rust's naming conventions spell the acronym in a type's name as one word, Csv, where Go's spell it CSV";

/// Why a rule names a commit of a report test's scratch repository by its
/// order of appearance.
const COMMIT_HASH: &str = "a report test's scratch repository commits the toy's workspace manifest, Cargo.toml, where Go's commits go.mod, and the registries name Rust's types, so its commits' hashes differ from Go's, and the manifest names the crates outside the toy by absolute paths, so they differ from run to run too; the report test names each commit the report names by its order of appearance, [commit 1] in full and [commit 1, short] abbreviated, and compares and writes the report so";

/// What std::any::type_name names the walkthrough toy's stages, the
/// sheet crate's Parsed and Graph, as its registries name them, where Go's
/// name pointers to them by the sheet package's import path.
const SHEET_PARSED_TYPE: &str = "sheet::Parsed";
const SHEET_GRAPH_TYPE: &str = "sheet::resolve::Graph";

/// Why a rule names the raw input view's type as Rust does.
const RAW_INPUT_NAME: &str = "a registry spells the raw input view raw in every language, and records the path of its language's view type: Rust's records hypercase's View as std::any::type_name names it, where Go's records fs.FS by its import path";

/// What std::any::type_name names hypercase's View, the raw input view's
/// type, as a registry records its path. A test checks it is type_name's.
const RAW_VIEW_PATH: &str = "hypercase::archive::fs::View";

/// Why a rule names a panic's function as Rust does.
const PANIC_SITE: &str = "a panicked hypercase's error.txt names the function the panic came from as each language names a function: Go's by its package's import path and its name, Rust's by its module path";

/// Why a rule spells a type as Rust does.
const SPELLING: &str = "a registry records a type by its spelling, as its language writes it, and by its path, and a disagreement names it by both: Rust's spelling shortens each path in std::any::type_name's to its last module and the type's name, where Go's is reflect.Type's String, which names the type's package by its name";

/// Why a rule spells a stage as Rust does.
const STAGE_SPELLING: &str = joined!(
    SPELLING,
    "; a Rust morphism makes the stage's value, where Go's makes a pointer to it"
);

/// Why a rule spells the toy's corpus type of a CSV export as Rust does.
const CSV_SPELLING: &str = joined!(
    SPELLING,
    ", and Rust's naming conventions spell the acronym in a type's name as one word, Csv, where Go's spell it CSV"
);

/// Why a rule names a package's test file as a file of its tests/.
const PACKAGE_TESTS: &str = "a package's tests are the files of its tests/, beside its manifest, so a self-test writes and removes tests/<name>.rs where Go's writes and removes <name>_test.go";

/// Why a rule drops Go's refusal of an Inputs that is none of its three
/// values.
const INPUTS_SHAPE: &str = "an Inputs is one of the variants of its enum, and no arithmetic makes another, as a compile_fail doctest of hypercase's shapes shows";

/// Why a rule gives a refusal of a name as Name::new gives it.
const NAME_NEW: &str = "a declaration's name is an archive::Name, which Name::new refuses naming the rule, and neither the name nor what it names, where Go's Register refuses the declaration's string";

/// Why a rule drops a hypercase whose test calls T.Run or T.Parallel.
const T_RUN_PARALLEL: &str = "hypercase's T has no run and no parallel, since hypercase expands inputs and tests itself, as the compile_fail doctests of hypercase's T show, so no test calls either, and a hypercase whose test does has no counterpart";

/// Why a rule drops a hypercase whose test writes a nil error.
const T_NIL_ERROR: &str = "T's write_error takes an error, never none, as a compile_fail doctest of hypercase's T shows, so no test writes a nil error, and a hypercase whose test does has no counterpart";

/// Why a rule drops a hypercase whose test reads its Context.
const T_CONTEXT: &str = "hypercase's T has no context, which hypercase models no Go testing package's, so no cleanup reads one, and a hypercase whose cleanup does has no counterpart";

/// Why a rule drops a hypercase whose cleanup calls a runtime.Goexit T didn't
/// make.
const T_GOEXIT: &str = "Rust has no runtime.Goexit, and T's fail_now unwinds with a payload of its own, so no cleanup ends its thread but through T, and a hypercase whose cleanup calls a runtime.Goexit T didn't make has no counterpart";

/// Why a rule drops a hypercase whose test calls the testing.TB Go's T embeds.
const T_TB: &str = "hypercase's T embeds no testing.TB, which hypercase models no Go testing package's, so no test calls the TB's FailNow or SkipNow, and a hypercase whose test does has no counterpart";

/// Why a rule names a type as Rust does.
const TYPE_NAME: &str = "a type is named as std::any::type_name names it, by its module path, where Go's registry names it by its package's import path and Go's messages by its package's name";

/// Why a rule names a stage as Rust does: by type_name, and with no
/// pointer, since a morphism makes the stage's value and its readers get
/// it by reference, where Go's morphism returns a pointer to it.
const STAGE_TYPE_NAME: &str = "a stage is named as std::any::type_name names it, by its module path, where Go's registry names a pointer to it by its package's import path; a Rust morphism makes the stage's value, which its readers get by reference";

/// How a Go run's `-run` selects what Rust's test harness selects: Go's
/// pattern, as a transcript's command line gives it, and the arguments of
/// the Rust run's harness, libtest-mimic's, that stand for it, with why.
/// Go's pattern is a regular expression per level of the subtests' names,
/// each matched unanchored; the harness's filter matches a substring of a
/// test's whole name, and `--skip` leaves out each test whose name holds
/// its text. Each pattern here selects, among the names its fixture's
/// runs have, the tests the arguments do. Go's `-parallel`, which selects
/// how many tests run at once, has a selection too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Go's argument, `-run=<pattern>`, `-skip=<pattern>` or
    /// `-parallel=<n>`.
    pub go: &'static str,
    /// The Rust run's arguments.
    pub rust: &'static [&'static str],
    /// Why they select the same tests.
    pub why: &'static str,
}

/// The selections the self-tests' runs make.
pub const SELECTIONS: &[Selection] = &[
    Selection {
        go: "-run=^$",
        rust: &["--exact", ""],
        why: "no test is named \"\", so none runs, as no test matches ^$",
    },
    Selection {
        go: "-run=TestCorpus/script/calm/echo",
        rust: &["script/calm/echo"],
        why: "the hypercase of script/calm through the test echo",
    },
    Selection {
        go: "-run=TestCorpus/script/a/",
        rust: &["script/a/"],
        why: "the hypercases of the input script/a",
    },
    Selection {
        go: "-run=TestCorpus/script/yes$/",
        rust: &["script/yes/"],
        why: "the hypercases of the input script/yes",
    },
    Selection {
        go: "-run=TestCorpus/script/no$/",
        rust: &["script/no/"],
        why: "the hypercases of the input script/no",
    },
    Selection {
        go: "-run=TestCorpus/script/twice/shout",
        rust: &["script/twice/shout"],
        why: "the hypercase of script/twice through the test shout",
    },
    Selection {
        go: "-run=TestCorpus/script/negative/",
        rust: &["script/negative/"],
        why: "the hypercases of the input script/negative",
    },
    Selection {
        go: "-run=TestCorpus/script/div-zero/",
        rust: &["script/div-zero/"],
        why: "the hypercases of the input script/div-zero",
    },
    Selection {
        go: "-run=TestCorpus/script/fine/",
        rust: &["script/fine/"],
        why: "the hypercases of the input script/fine",
    },
    Selection {
        go: "-run=TestCorpus/script/gapped/",
        rust: &["gapped/"],
        why: "the hypercases of the inputs script/gapped and script/panics-gapped, whose names Go's pattern gapped matches, unanchored",
    },
    Selection {
        go: "-run=TestCorpus/script/twice/variant/cycle/echo",
        rust: &["script/twice/variant/cycle/echo"],
        why: "the hypercase of script/twice's variant cycle through the test echo",
    },
    Selection {
        go: "-run=TestCorpus/script/(negative|div-zero|missed-loop)/",
        rust: &[
            "script/",
            "--skip",
            "script/other-test/",
            "--skip",
            "script/out-of-place/",
            "--skip",
            "script/unwritten/",
        ],
        why: "the hypercases of three of the fixture gaps' six inputs, by leaving out the other three",
    },
    Selection {
        go: "-run=TestCorpus/(cells|checks)/(twice|circular)",
        rust: &[
            "--skip",
            "cells/interest",
            "--skip",
            "cells/loop",
            "--skip",
            "cells/missing",
            "--skip",
            "cells/negative",
        ],
        why: "the hypercases of the input cells/twice and the checks circular and circular-stated, by leaving out the fixture hypotheses' other four inputs, as its package has no other check",
    },
    Selection {
        go: "-skip=TestCorpus/cells/negative",
        rust: &["--skip", "cells/negative"],
        why: "every test but the hypercases of the input cells/negative",
    },
    Selection {
        go: "-run=TestCorpus/script/negative/variant/kept/",
        rust: &["script/negative/variant/kept/"],
        why: "the hypercases of script/negative's variant kept",
    },
    Selection {
        go: "-run=TestCorpus/script/negative/variant/doubled/echo",
        rust: &["script/negative/variant/doubled/echo"],
        why: "the hypercase of script/negative's variant doubled through the test echo",
    },
    Selection {
        go: "-run=TestCorpus/script/panics/",
        rust: &["script/panics/"],
        why: "the hypercases of the input script/panics, whose name is the only one of the fixture variants' that Go's pattern panics matches",
    },
    Selection {
        go: "-run=TestCorpus/script/shared/",
        rust: &["script/shared/"],
        why: "the hypercases of the input script/shared, whose name is the only one of the input-fault fixture's that Go's pattern shared matches",
    },
    Selection {
        go: "-run=TestCorpus/script/stalled/",
        rust: &["script/stalled/"],
        why: "the hypercases of the input script/stalled, whose name is the only one of the input-fault fixture's that Go's pattern stalled matches",
    },
    Selection {
        go: "-run=TestCorpus/script/boom/",
        rust: &["script/boom/"],
        why: "the hypercases of the input script/boom",
    },
    Selection {
        go: "-run=TestCorpus/script/mute/",
        rust: &["script/mute/"],
        why: "the hypercases of the input script/mute",
    },
    Selection {
        go: "-run=TestCorpus/script/probed/",
        rust: &["script/probed/"],
        why: "the hypercases of the input script/probed",
    },
    Selection {
        go: "-run=TestCorpus/script/probed/variant/",
        rust: &["script/probed/variant/"],
        why: "the hypercases of script/probed's hand-written variants",
    },
    Selection {
        go: "-run=TestCorpus/script/neg/",
        rust: &["script/neg/"],
        why: "the hypercases of the input script/neg, whose name is the only one of the fixture ladder's that Go's pattern neg matches",
    },
    Selection {
        go: "-run=TestCorpus/script/ghost/",
        rust: &["script/ghost/"],
        why: "the hypercases of the input script/ghost",
    },
    Selection {
        go: "-run=^TestCorpus$/^script$/^marker$",
        rust: &["script/marker/"],
        why: "the hypercases of the input script/marker, its perturbation's among them",
    },
    Selection {
        go: "-run=^TestCorpus$/^script$/^moved$",
        rust: &["script/moved/"],
        why: "the hypercases of the input script/moved, its perturbations' among them",
    },
    Selection {
        go: "-run=^TestCorpus$/^none$",
        rust: &["none"],
        why: "no hypercase or check of the fixture strip has none in its name, so none runs, as no corpus is named none",
    },
    Selection {
        go: "-parallel=2",
        rust: &["--test-threads=2"],
        why: "two inputs at once, in a package that runs its inputs at once: Go's -parallel bounds how many tests that call t.Parallel run at once, and the harness's --test-threads how many threads hypercase runs inputs on",
    },
];

/// The Rust run's arguments that stand for a Go run's, by
/// [`SELECTIONS`], or why there are none.
pub fn selection(go: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for a in go {
        let Some(s) = SELECTIONS.iter().find(|s| s.go == a) else {
            return Err(format!("no selection stands for Go's argument {a}"));
        };
        out.extend(s.rust.iter().map(|s| s.to_string()));
    }
    Ok(out)
}

/// Applies `rules` to the text of Go's file at `path`, in order,
/// adding each rule's matches to its count in `fired`, which has one count
/// per rule.
pub fn apply(rules: &[Rule], path: &str, text: &str, fired: &mut [usize]) -> String {
    assert_eq!(rules.len(), fired.len(), "one count per rule");
    let mut text = text.to_string();
    for (rule, n) in rules.iter().zip(fired.iter_mut()) {
        if rule.from.is_empty() || !path.starts_with(rule.scope) {
            continue;
        }
        let hits = text.matches(rule.from).count();
        if hits > 0 {
            *n += hits;
            text = text.replace(rule.from, rule.to);
        }
    }
    text
}

/// What is wrong with `rules` over Go's files, each given by its slash
/// path under the Go tree and its text: a rule with no text to match, one
/// that expects to fire no times, one whose scope has no file, and one
/// that fires otherwise than it says, a rule that never fires among them.
/// No problem means the table is right for the files.
pub fn check<'a>(
    rules: &[Rule],
    files: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<String> {
    let mut fired = vec![0; rules.len()];
    let mut scoped = vec![false; rules.len()];
    for (path, text) in files {
        for (rule, s) in rules.iter().zip(scoped.iter_mut()) {
            *s |= path.starts_with(rule.scope);
        }
        apply(rules, path, text, &mut fired);
    }
    let mut problems = Vec::new();
    for (i, rule) in rules.iter().enumerate() {
        let at = format!("rule {} ({:?} in {})", i + 1, rule.from, rule.scope);
        if rule.from.is_empty() {
            problems.push(format!("{at} matches no text"));
        } else if rule.fires == 0 {
            problems.push(format!("{at} expects to fire no times"));
        } else if !scoped[i] {
            problems.push(format!("{at} applies to no file of Go's"));
        } else if fired[i] == 0 {
            problems.push(format!("{at} never fires, and expects {}", rule.fires));
        } else if fired[i] != rule.fires {
            problems.push(format!(
                "{at} fires {} times, and expects {}",
                fired[i], rule.fires
            ));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[(&str, &str)] = &[
        (
            "testdata/transcripts/A.txt",
            "go test ./...\nX=1 go test ./...\n",
        ),
        ("testdata/transcripts/B.txt", "a go.mod\n"),
        ("testdata/fixtures/f/x.txtar", "go test ./...\n"),
    ];

    const T: &str = "testdata/transcripts/";

    fn rule(from: &'static str, to: &'static str, fires: usize) -> Rule {
        Rule {
            scope: T,
            from,
            to,
            why: "a test's",
            fires,
        }
    }

    #[test]
    fn exact_counts_pass() {
        let rules = [
            rule("go test ./...", "cargo test", 2),
            rule("go.mod", "Cargo.toml", 1),
        ];
        assert_eq!(check(&rules, FILES.iter().copied()), Vec::<String>::new());
    }

    #[test]
    fn a_rule_that_never_fires_fails() {
        let rules = [rule("go vet", "cargo clippy", 1)];
        assert_eq!(
            check(&rules, FILES.iter().copied()),
            [r#"rule 1 ("go vet" in testdata/transcripts/) never fires, and expects 1"#]
        );
    }

    #[test]
    fn other_counts_fail() {
        let rules = [rule("go test ./...", "cargo test", 3)];
        assert_eq!(
            check(&rules, FILES.iter().copied()),
            [r#"rule 1 ("go test ./..." in testdata/transcripts/) fires 2 times, and expects 3"#]
        );
    }

    #[test]
    fn rules_apply_in_order_to_what_earlier_rules_left() {
        // The second rule's text is gone once the first has fired.
        let rules = [
            rule("X=1 go test", "X=1 cargo test", 1),
            rule("X=1 go", "Y", 1),
        ];
        assert_eq!(
            check(&rules, FILES.iter().copied()),
            [r#"rule 2 ("X=1 go" in testdata/transcripts/) never fires, and expects 1"#]
        );
        let mut fired = [0, 0];
        let got = apply(&rules, "testdata/transcripts/A.txt", FILES[0].1, &mut fired);
        assert_eq!(got, "go test ./...\nX=1 cargo test ./...\n");
        assert_eq!(fired, [1, 0]);
    }

    #[test]
    fn malformed_rules_fail() {
        let rules = [
            rule("", "x", 1),
            rule("go.mod", "Cargo.toml", 0),
            Rule {
                scope: "testdata/nowhere/",
                ..rule("go.mod", "Cargo.toml", 1)
            },
        ];
        assert_eq!(
            check(&rules, FILES.iter().copied()),
            [
                r#"rule 1 ("" in testdata/transcripts/) matches no text"#,
                r#"rule 2 ("go.mod" in testdata/transcripts/) expects to fire no times"#,
                r#"rule 3 ("go.mod" in testdata/nowhere/) applies to no file of Go's"#,
            ]
        );
    }

    #[test]
    fn the_raw_view_path_is_type_names() {
        assert_eq!(
            RAW_VIEW_PATH,
            std::any::type_name::<hypercase::archive::View>()
        );
    }

    #[test]
    fn a_fact_rule_reads_both_sides() {
        let r = Rule::fact(T, hypercase::toolchain::TEST_COMMAND, "a test's", 2);
        assert_eq!((r.from, r.to), ("go test ./...", "cargo test --workspace"));
        assert_eq!(check(&[r], FILES.iter().copied()), Vec::<String>::new());
    }
}
