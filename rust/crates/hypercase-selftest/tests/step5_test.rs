// Ported from github.com/sdboyer/hypercase/step5_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 5: suites and the matrix.

mod common;

use common::*;
use hypercase_selftest::sandbox::rust_harness;

#[test]
fn test_two_tests() {
    run("TestTwoTests", || {
        let mut s = sandbox("TestTwoTests", "two-tests");
        let r = s.normal("echo-shout", &[]);
        s.passes(&r);
        // A change to what one test writes fails only its hypercase.
        let twice =
            String::from_utf8(s.read("testdata/script/twice.txtar")).expect("a UTF-8 archive");
        s.write(
            "testdata/script/twice.txtar",
            twice
                .replacen(
                    "-- in/shout/out/values.txt --\nA1 SIX\n",
                    "-- in/shout/out/values.txt --\nA1 SEVEN\n",
                    1,
                )
                .as_bytes(),
            "shout now prints SEVEN",
        );
        let r = s.normal("echo-shout", &[]);
        s.fails(&r, &["out/shout/values.txt differs"]);
        s.result(&r, "script/twice/echo", Status::Pass);
        s.result(&r, "script/twice/shout", Status::Fail);
        s.done();
    });
}

#[test]
fn test_gap_marks_one_hypercase() {
    run("TestGapMarksOneHypercase", || {
        let mut s = sandbox("TestGapMarksOneHypercase", "two-tests");
        let marked =
            String::from_utf8(s.read("testdata/script/gap.txtar")).expect("a UTF-8 archive");
        let marked = marked
            .replacen(
                "-- in/do/out/values.txt --\nA1 6\n",
                "-- in/do/out/values.txt --\nA1 7\n",
                1,
            )
            .replacen(
                "-- in/shout/out/values.txt --\nA1 SIX!\n",
                "-- in/shout/out/values.txt --\nA1 SEVEN!\n",
                1,
            );
        s.write(
            "testdata/script/gap.txtar",
            marked.as_bytes(),
            "both tests now print something else",
        );
        let gap = r#"gaps, line 1, marks the hypercase: "shout/rust A1 is SIX, not SIX!. Waits on sheets#11.""#;
        let r = s.normal("echo-shout", &[]);
        s.fails(&r, &["out/echo/values.txt differs (-golden +got):", gap]);
        s.result(&r, "script/gap/echo", Status::Fail);
        s.result(&r, "script/gap/shout", Status::Fail);
        // The update writes echo's hypercase, and leaves shout's as committed.
        let r = s.update("echo-shout", &[]);
        s.fails(&r, &[gap]);
        s.cat_input("testdata/script/gap.txtar");
        let h = rust_harness(".");
        s.bytes_are(&format!("{h}script/gap.hypercase/out/echo/values.txt"), "A1 7\n");
        s.bytes_are(&format!("{h}script/gap.hypercase/out/shout/values.txt"), "A1 SIX!\n");
        let r = s.normal("echo-shout", &[]);
        s.fails(&r, &[]);
        s.result(&r, "script/gap/echo", Status::Pass);
        s.result(&r, "script/gap/shout", Status::Fail);
        s.done();
    });
}

#[test]
fn test_input_names() {
    run("TestInputNames", || {
        let mut s = sandbox("TestInputNames", "two-corpora");
        // Two archives with one name in two corpora are two inputs.
        let r = s.normal("two-corpora", &[]);
        s.passes(&r);
        s.result(&r, "script/twice/echo", Status::Pass);
        s.result(&r, "other/twice/shout", Status::Pass);
        s.no_result(&r, "script/twice/shout");
        s.no_result(&r, "other/twice/echo");
        s.done();
    });
}

#[test]
fn test_probes() {
    run("TestProbes", || {
        let mut s = sandbox("TestProbes", "probes");
        let stale = s.read("testdata/script/stale.txtar");
        let no = s.read("testdata/script/no.txtar");
        let want = [
            "echo's probe says the input isn't for it: already serves 4",
            "echo's probe said the input isn't for it, and gave no reason.\nFix the probe: when it says no, it says why.",
            "out/echo/values.txt is recorded, and echo's probe says the input isn't for it: no formulas\nIf the suite should run on the input, fix the probe. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.",
            "gaps, line 1, marks the hypercase, and echo's probe says the input isn't for it: no formulas\nRemove the line, or fix the probe.",
            "echo's probe panicked: probe overflow\nFix the probe. An update writes nothing for this hypercase.",
        ];
        // A skipped hypercase isn't run, so its test can't fail: no states
        // circular, which echo's test reads, and echo didn't run to err.
        let hypercases = |s: &mut Sandbox, r: &Run| {
            s.result(r, "script/no/echo", Status::Skip);
            s.result(r, "script/noreason/echo", Status::Fail);
        };
        let panics = s.read("testdata/script/panics.txtar");
        let r = s.normal("probe", &[]);
        s.fails(&r, &want);
        s.result(&r, "script/yes/echo", Status::Pass);
        hypercases(&mut s, &r);
        let r = s.update("probe", &[]);
        s.fails(&r, &want);
        hypercases(&mut s, &r);
        s.same("testdata/script/stale.txtar", &stale);
        s.same("testdata/script/no.txtar", &no);
        s.same("testdata/script/panics.txtar", &panics);
        // Marked as a known gap, a panic in a probe is recorded like one in a
        // run, as error.txt.
        let mut marked = panics;
        marked.extend_from_slice(
            b"-- gaps --\necho/rust The probe reads every cell. Waits on sheets#13.\n",
        );
        s.write(
            "testdata/script/panics.txtar",
            &marked,
            "mark the hypercase as a known gap",
        );
        let r = s.update("probe", &[]);
        s.result(&r, "script/panics/echo", Status::Pass);
        s.cat_input("testdata/script/panics.txtar");
        s.bytes_are(
            &format!("{}script/panics.hypercase/out/echo/error.txt", rust_harness(".")),
            "probe overflow\nin hypercase_selftest::fixtures::steered_probe\n",
        );
        let r = s.normal("probe", &[]);
        s.result(&r, "script/panics/echo", Status::Pass);
        s.done();
    });
}

/// The registry records whether each suite has a probe, so dropping a
/// suite's probe changes what the package registers.
#[test]
fn test_probe_registry() {
    run("TestProbeRegistry", || {
        let mut s = sandbox("TestProbeRegistry", "probes");
        if !holds(
            &s.read("testdata/hypercase/rust/_top/registry.json"),
            "\n      \"probe\": true,\n",
        ) {
            s.error("the registry of a suite with a probe should record probe true");
        }
        let r = s.normal("probe-none", &["script/yes/"]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/rust/_top/registry.json differs from what the package registers (-committed +registered):",
                r#"-       "probe": true,"#,
                r#"+       "probe": false,"#,
            ],
        );
        let r = s.update("probe-none", &["script/yes/"]);
        s.passes(&r);
        if !holds(
            &s.read("testdata/hypercase/rust/_top/registry.json"),
            "\n      \"probe\": false,\n",
        ) {
            s.error("the update should record probe false for a suite without a probe");
        }
        let r = s.normal("probe-none", &["script/yes/"]);
        s.passes(&r);
        s.done();
    });
}

/// Without the probe, the test runs on the input the probe skipped, and fails
/// it for not erring.
#[test]
fn test_probe_skips_the_check() {
    run("TestProbeSkipsTheCheck", || {
        let mut s = sandbox("TestProbeSkipsTheCheck", "probes");
        let r = s.normal("probe-none", &["script/no/"]);
        s.fails(
            &r,
            &["echo failed:\n  no error, and the input states one of circular"],
        );
        s.result(&r, "script/no/echo", Status::Fail);
        s.done();
    });
}

#[test]
fn test_applies_to_no_input() {
    run("TestAppliesToNoInput", || {
        let mut s = sandbox("TestAppliesToNoInput", "no-input");
        let want = "the suite echo applies to no input: its probe says no to every input of script.\nA suite that applies to no input checks nothing. Add an input it applies to, or fix the probe.";
        let r = s.normal("probe", &[]);
        s.fails(&r, &[want]);
        s.result(&r, "script/a/echo", Status::Skip);
        s.result(&r, "script/b/echo", Status::Skip);
        let r = s.update("probe", &[]);
        s.fails(&r, &[want]);
        // With the harness's filter leaving a hypercase out, the verdict isn't
        // given.
        let r = s.normal("probe", &["script/a/"]);
        s.passes(&r);
        s.lacks(&r, &["applies to no input"]);

        let mut empty = sandbox("TestAppliesToNoInput", "empty-corpus");
        let r = empty.normal("echo", &[]);
        empty.fails(
            &r,
            &["the suite echo applies to no input: its corpus, testdata/script/, holds no archive whose hypercases run.\nA suite that applies to no input checks nothing. Add an input it applies to."],
        );
        s.take_steps(empty);
        s.done();
    });
}

#[test]
fn test_declared_outputs() {
    run("TestDeclaredOutputs", || {
        let mut s = sandbox("TestDeclaredOutputs", "outputs");
        let names = ["undeclared", "streams", "matched-twice"];
        let before: Vec<Vec<u8>> = names
            .iter()
            .map(|n| s.read(&format!("testdata/script/{n}.txtar")))
            .collect();
        let want = [
            "out/echo/notes.txt is not declared.\nDeclare it in echo's Outputs, with a description, or fix the code. An update writes nothing for this hypercase.",
            "out/echo/stdout.txt, which holds what the run wrote to stdout, is not declared.",
            "out/echo/stderr.txt, which holds what the run wrote to stderr, is not declared.",
            "out/echo/error.txt, which holds the error the test wrote, is not declared.",
            "out/echo/a.txt matches two of echo's output declarations, ?.txt and a.txt.\nChange the patterns so that one declaration matches each file. An update writes nothing for this hypercase.",
        ];
        let r = s.normal("narrow", &[]);
        s.fails(&r, &want);
        s.result(&r, "script/declared/echo", Status::Pass);
        // An undeclared file isn't compared, so it has no golden to miss.
        s.lacks(&r, &["has no golden"]);
        let r = s.update("narrow", &[]);
        s.fails(&r, &want);
        for (n, data) in names.iter().zip(&before) {
            s.same(&format!("testdata/script/{n}.txtar"), data);
        }
        s.done();
    });
}

#[test]
fn test_output_without_description() {
    run("TestOutputWithoutDescription", || {
        let mut s = sandbox("TestOutputWithoutDescription", "missing-golden");
        let want = "the suite echo declares the output values.txt with no description.\nAdd one: it says what the files hold, in prose.";
        let r = s.update("output-nodesc", &[]);
        s.fails(&r, &[want]);
        s.cat_input("testdata/script/twice.txtar");
        if !s.exists(&format!(
            "{}script/twice.hypercase/out/echo/values.txt",
            rust_harness(".")
        )) {
            s.error("the update didn't write outputs");
        }
        let r = s.normal("output-nodesc", &[]);
        s.fails(&r, &[want]);
        s.done();
    });
}

/// Go's corpus-set registers a suite over a corpus type that names a
/// corpus, which doesn't compile here, as the compile_fail doctest of
/// hypercase's RawSuite shows: the rewrite table drops its run. Go's
/// bad-dir names the corpus type and the directory in its refusal, where
/// Name::new's names neither.
#[test]
fn test_suite_refusals() {
    let mut s = sandbox("TestSuiteRefusals", "basic");
    for (reg, want) in [
        (
            "bad-pattern",
            r#"hypercase: the suite echo declares an output with the pattern "values[.txt", which is not a pattern of slash paths under out/echo/ in the syntax of path.Match."#,
        ),
        (
            "bad-pattern-path",
            r#"hypercase: the suite echo declares an output with the pattern "../values.txt", which is not a pattern"#,
        ),
        (
            "via-pattern",
            r#"hypercase: the suite echo declares an output with the pattern "via/echo/values.txt", under via/, where an inputs file names a file morphism's product. Declare the output outside via/."#,
        ),
        (
            "via-class",
            r#"hypercase: the suite echo declares an output with the pattern "[v]ia/echo/*", under via/, where an inputs file names a file morphism's product. Declare the output outside via/."#,
        ),
        ("bad-dir", "hypercase: the name breaks the naming rule"),
        (
            "two-roots",
            r#"hypercase: Register was given hypercase.Root a second time, with "b"."#,
        ),
        (
            "bad-root",
            r#"hypercase: hypercase.Root was given "/abs", which is not a clean slash path relative to the workspace root, such as walkthrough/step05, or .. for the directory above it. Pass the corpus root's path."#,
        ),
        (
            "two-root-packages",
            "hypercase: Register was given hypercase.RootPackage a second time.",
        ),
    ] {
        let r = s.normal(reg, &[]);
        s.fails(&r, &[want]);
        s.no_results(&r);
    }
    s.done();
}

#[test]
fn test_registry() {
    run("TestRegistry", || {
        let mut s = sandbox("TestRegistry", "basic");
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/registry.json");
        // A new suite changes what the package registers.
        let r = s.normal("echo-shout", &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/rust/_top/registry.json differs from what the package registers (-committed +registered):",
                r#"+       "name": "shout","#,
                "Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it, and read the diff before committing.",
            ],
        );
        let r = s.update("echo-shout", &[]);
        s.passes(&r);
        let r = s.normal("echo-shout", &[]);
        s.passes(&r);
        let full = s.read("testdata/hypercase/rust/_top/registry.json");

        s.remove(
            "testdata/hypercase/rust/_top/registry.json",
            "the registry is lost",
        );
        let lost = s.normal("echo-shout", &[]);
        s.fails(
            &lost,
            &["testdata/hypercase/rust/_top/registry.json is missing. It records what the package registers, for tools and for the root-package check.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it."],
        );
        s.lacks(&lost, &["testdata/hypercase/rust/_top can't be read"]);
        // The registry holds what was registered, whichever hypercases the
        // harness's filter selects.
        let r = s.update("echo-shout", &["script/twice/shout"]);
        s.passes(&r);
        s.same("testdata/hypercase/rust/_top/registry.json", &full);

        // A harness directory with no registry, such as one whose first
        // registry write was cut short, fails a normal run, where no write
        // runs. An update passes over it, since it may be another package's
        // write still running.
        s.write(
            "testdata/hypercase/rust/b/.hypercase-tmp-registry.json-99",
            b"{\n",
            "a write of b's registry, killed after b was removed",
        );
        let r = s.normal("echo-shout", &[]);
        s.fails(
            &r,
            &["testdata/hypercase/rust/b can't be read: it has no registry.json, the package's registry, only a temp file a write of it left, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its registry.json."],
        );
        let r = s.update("echo-shout", &[]);
        s.passes(&r);
        s.remove_all("testdata/hypercase/rust/b", "b's directory is deleted");
        // A temp file beside the package's own registry fails every run.
        s.write(
            "testdata/hypercase/rust/_top/.hypercase-tmp-registry.json-99",
            b"{\n",
            "a write of the registry was killed",
        );
        let want = "testdata/hypercase/rust/_top/.hypercase-tmp-registry.json-99 is a temp file left by a write that was cut short.\nDelete it.";
        let r = s.normal("echo-shout", &[]);
        s.fails(&r, &[want]);
        let r = s.update("echo-shout", &[]);
        s.fails(&r, &[want]);
        s.remove(
            "testdata/hypercase/rust/_top/.hypercase-tmp-registry.json-99",
            "the temp file is deleted",
        );

        // A corpus check changes what the package registers too: the registry
        // lists each by name, with its description, sorted by name.
        let r = s.normal("echo-shout-checks", &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/rust/_top/registry.json differs from what the package registers (-committed +registered):",
                "+       \"name\": \"hypercases\",\n        +       \"description\": \"Lists every hypercase,",
                "+       \"name\": \"none\",\n        +       \"description\": \"Gives the findings it was declared with.\"",
            ],
        );
        let r = s.update("echo-shout-checks", &[]);
        s.passes(&r);
        let r = s.normal("echo-shout-checks", &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/registry.json");
        s.done();
    });
}

/// The workspace-root corpus's check runs in the workspace's root package,
/// or in a package elsewhere that names the workspace root with
/// `hypercase::root(".")`. b, which registers the check and names no
/// corpus root, is refused. Once the root package registers no check, b
/// registers it, naming the workspace root, and its runs pass, and so does
/// the root package's. Go: TestModuleRootCheckPlace.
#[test]
fn test_module_root_check_place() {
    let mut s = sandbox("TestModuleRootCheckPlace", "shared");
    let r = s.run("b", "pkg-b-root", false, &[]);
    s.fails(
        &r,
        &["the package registers the root-package check for the workspace-root corpus, and is not the workspace's root package"],
    );
    let r = s.update("pkg-a-noroot", &[]);
    s.passes(&r);
    let r = s.run("b", "pkg-b-root-named", true, &[]);
    s.passes(&r);
    let r = s.run("b", "pkg-b-root-named", false, &[]);
    s.passes(&r);
    let r = s.normal("pkg-a-noroot", &[]);
    s.passes(&r);
    s.done();
}
