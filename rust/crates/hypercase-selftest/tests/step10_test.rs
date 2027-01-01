// Ported from github.com/sdboyer/hypercase/step10_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 10: chaining, over the fixtures of fixtures/chain.rs. The file
//! morphism import makes a Script of each export, committed under
//! via/import/rust/.

mod common;

use common::*;
use hypercase::archive::{Archive, InputId};
use hypercase::internal::{diff, registry};
use hypercase::toolchain::LANG;
use hypercase_selftest::closings::rust_test;
use hypercase_selftest::fixtures::chain::{EXPORT_SPELLING, EXPORT_TYPE};
use hypercase_selftest::fixtures::morphisms::{
    GRID_SPELLING, GRID_TYPE, PARSED_SPELLING, PARSED_TYPE,
};
use hypercase_selftest::fixtures::{SCRIPT_SPELLING, SCRIPT_TYPE};
use hypercase_selftest::sandbox::{PACKAGE_TEST_PATH, drop_sections, insert, rust_harness, set};

const PRICES: &str = "testdata/export/prices.txtar";
const NAMES: &str = "testdata/export/names.txtar";

/// A file morphism's product is committed under via/<morphism>/<lang>/, which
/// has nothing else, at every level of an input, and the morphism's own files
/// stay under out/<morphism>/<lang>/. An input on which it errs has no
/// via/<morphism>/<lang>/. A product may use any names, a hypercase's own files'
/// included, and an empty one is committed as no section. The tests past the
/// morphism run on the exports, suites over Script and Graph alike, and those
/// over Script and Graph run on the scripts too.
#[test]
fn test_chain() {
    run("TestChain", || {
        let mut s = sandbox("TestChain", "chain");
        let u = s.update("chain", &[]);
        s.passes(&u);
        for hc in [
            "export/prices/import",
            "export/prices/evaluate",
            "export/prices/list",
            "script/plain/evaluate",
            "script/plain/list",
            "export/prices/variant/unclosed/import",
        ] {
            s.result(&u, hc, Status::Pass);
        }
        s.contains(
            &u,
            &["export/prices/variant/unclosed: the input stopped at import, on evaluate's path, where the morphism returned an error, so it has no product for the input."],
        );
        s.cat_input(PRICES);
        s.cat_input(NAMES);
        s.cat_input("testdata/export/empty.txtar");
        s.cat("testdata/hypercase/rust/_top/registry.json");

        let (got, want) = (
            s.under(PRICES, "via/"),
            [
                "via/import/rust/evaluate/out/values.txt",
                "via/import/rust/quote/A1",
                "via/import/rust/quote/B1",
            ],
        );
        if got != want {
            s.error(format!(
                "the base's via/ sections are {got:?}, want {want:?}"
            ));
        }
        s.has_sections(
            PRICES,
            &[
                ("via/import/rust/evaluate/out/values.txt", "a1 3\nb1 6\n"),
                ("via/import/rust/quote/B1", "=A1*2\n"),
                ("out/import/rust/outcome", "passed\n"),
                (
                    "out/import/rust/inputs",
                    "via/import/evaluate/out/values.txt\n  in/import/out/evaluate/out/values.txt\nvia/import/quote/A1\n  in/import/out/quote/A1\nvia/import/quote/B1\n  in/import/out/quote/B1\n",
                ),
                ("out/evaluate/rust/values.txt", "a1 3\nb1 6\n"),
                (
                    "variant/unclosed/out/import/rust/error.txt",
                    "import: line 1: unclosed quote\n",
                ),
                (
                    "variant/unclosed/out/import/rust/outcome",
                    "passed\nreads unterminated\n",
                ),
                ("variant/unclosed/out/evaluate/rust/outcome", "stopped import\n"),
                ("variant/unclosed/out/list/rust/outcome", "stopped import\n"),
            ],
            &[
                "variant/unclosed/via/",
                "out/import/rust/",
                "via/import/rust/outcome",
                "via/import/rust/error.txt",
            ],
        );
        // A hand-written variant's product is whole: the files equal to the
        // base's are there too, and its hypercases read it.
        let (got, want) = (
            s.under(PRICES, "variant/doubled/via/"),
            [
                "variant/doubled/via/import/rust/evaluate/out/values.txt",
                "variant/doubled/via/import/rust/quote/A1",
                "variant/doubled/via/import/rust/quote/B1",
            ],
        );
        if got != want {
            s.error(format!(
                "doubled's via/ sections are {got:?}, want {want:?}"
            ));
        }
        s.has_sections(
            PRICES,
            &[
                (
                    "variant/doubled/via/import/rust/evaluate/out/values.txt",
                    "a1 6\nb1 12\n",
                ),
                ("variant/doubled/via/import/rust/quote/A1", "3\n"),
                (
                    "variant/doubled/out/evaluate/rust/values.txt",
                    "a1 6\nb1 12\n",
                ),
                (
                    "perturbation/louder/rust/via/import/rust/evaluate/out/values.txt",
                    "A1 3\nB1 6\n",
                ),
                ("perturbation/louder/rust/via/import/rust/quote/A1", "3\n"),
                (
                    "perturbation/louder/rust/out/evaluate/rust/values.txt",
                    "A1 3\nB1 6\n",
                ),
            ],
            &[],
        );
        s.has_sections(
            NAMES,
            &[
                ("via/import/rust/inputs/x", "a tree named inputs\n"),
                ("via/import/rust/names/error.txt", "not an error\n"),
                ("via/import/rust/names/outcome", "not an outcome\n"),
                (
                    "out/list/rust/files.txt",
                    "3 files\ninputs/x \"a tree named inputs\\n\"\nnames/error.txt \"not an error\\n\"\nnames/outcome \"not an outcome\\n\"\n",
                ),
                // A product tree named inputs is no hypercase's inputs file, which
                // maps it.
                (
                    "out/import/rust/inputs",
                    "via/import/inputs/x\n  in/import/out/inputs/x\nvia/import/names/error.txt\n  in/import/out/names/error.txt\nvia/import/names/outcome\n  in/import/out/names/outcome\n",
                ),
                (
                    "out/list/rust/inputs",
                    "files.txt\n  via/import/inputs/x\n  via/import/names/error.txt\n  via/import/names/outcome\n",
                ),
            ],
            &[],
        );
        s.has_sections(
            "testdata/export/empty.txtar",
            &[
                ("out/import/rust/outcome", "passed\n"),
                ("out/list/rust/files.txt", "0 files\n"),
            ],
            &["via/"],
        );
        s.has_sections("testdata/hypercase/rust/_top/registry.json", &[], &[]);
        let reg = String::from_utf8_lossy(&s.read("testdata/hypercase/rust/_top/registry.json")).into_owned();
        for want in [
            format!("\"format\": {},", registry::FORMAT),
            format!(
                "\"name\": \"import\",\n      \"description\": \"Imports the export as a script, as its import/ tree says.\",\n      \"input\": {{\n        \"spelling\": \"{EXPORT_SPELLING}\",\n        \"path\": \"{EXPORT_TYPE}\"\n      }},\n      \"product\": {{\n        \"spelling\": \"{SCRIPT_SPELLING}\",\n        \"path\": \"{SCRIPT_TYPE}\"\n      }},\n      \"owned\": true,\n      \"file\": true,"
            ),
            "\"productFiles\": [\n        {\n          \"pattern\": \"evaluate/*\",".to_owned(),
            format!(
                "\"name\": \"parse\",\n      \"description\": \"Parses the script, as its parse/ tree says.\",\n      \"input\": {{\n        \"spelling\": \"{SCRIPT_SPELLING}\",\n        \"path\": \"{SCRIPT_TYPE}\"\n      }},\n      \"product\": {{\n        \"spelling\": \"{PARSED_SPELLING}\",\n        \"path\": \"{PARSED_TYPE}\"\n      }},\n      \"owned\": true,\n      \"file\": false,"
            ),
        ] {
            if !reg.contains(&want) {
                s.error(format!("the registry lacks {want:?}:\n{reg}"));
            }
        }
        let r = s.normal("chain", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A file morphism writes files with t.write_file as a value morphism does,
/// under out/<morphism>/<lang>/, as its outputs declare them. They are its
/// hypercase's own files, never part of its product: via/<morphism>/<lang>/ has
/// only what its run returns, and the tests past it read only that.
#[test]
fn test_file_morphism_write_file() {
    run("TestFileMorphismWriteFile", || {
        let mut s = sandbox("TestFileMorphismWriteFile", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.edit(
            PRICES,
            "import writes a rendering",
            insert("in/import/write/render/trail", "imported\n", "via/"),
        );
        let r = s.update("chain-writes", &[]);
        s.passes(&r);
        s.has_sections(
            PRICES,
            &[
                ("out/import/rust/render/trail", "imported\n"),
                (
                    "out/list/rust/files.txt",
                    "3 files\nevaluate/out/values.txt \"a1 3\\nb1 6\\n\"\nquote/A1 \"3\\n\"\nquote/B1 \"=A1*2\\n\"\n",
                ),
            ],
            &[],
        );
        let (got, want) = (
            s.under(PRICES, "via/"),
            [
                "via/import/rust/evaluate/out/values.txt",
                "via/import/rust/quote/A1",
                "via/import/rust/quote/B1",
            ],
        );
        if got != want {
            s.error(format!(
                "the base's via/ sections are {got:?}, want {want:?}"
            ));
        }
        let inputs = s.merged(PRICES)
            .section("out/import/rust/inputs")
            .unwrap_or_default()
            .to_vec();
        if !holds(&inputs, "render/trail\n  in/import/write/render/trail\n") {
            s.error(format!(
                "import's inputs file doesn't map render/trail to in/import/write/render/trail:\n{}",
                String::from_utf8_lossy(&inputs)
            ));
        }
        let r = s.normal("chain-writes", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A file morphism that writes a file under via/, as a pattern that
/// matches paths there and elsewhere lets it, at the name an inputs file
/// gives a file of its product, via/import/quote/A1, fails its hypercase on that
/// file, before the hypercase's inputs are mapped. The update writes nothing for
/// the hypercase. Go: TestFileMorphismWriteUnderVia.
#[test]
fn test_file_morphism_write_under_via() {
    run("TestFileMorphismWriteUnderVia", || {
        let mut s = sandbox("TestFileMorphismWriteUnderVia", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.edit(
            PRICES,
            "import writes a file at the name of one of its product's",
            insert("in/import/write/via/import/quote/A1", "3\n", "via/"),
        );
        let before = s.files_of(PRICES);
        const WROTE: &str = "The test wrote a file at via/import/quote/A1, under via/, where an inputs file names a file morphism's product.";
        let r = s.normal("chain-via-writes", &[]);
        s.fails(&r, &[WROTE]);
        let r = s.update("chain-via-writes", &[]);
        s.fails(&r, &[WROTE]);
        s.same_files(PRICES, &before);
        s.done();
    });
}

/// A file morphism's test judges the morphism's error through its t, as a
/// suite's test judges its code's, and the tests an input reaches through
/// the morphism read its flaws, as any other test does. A morphism whose
/// run judges nothing passes whether it errs or not. A hypercase before which
/// the input stopped runs nothing, so it has no verdict.
#[test]
fn test_chain_expected_errors() {
    run("TestChainExpectedErrors", || {
        let mut s = sandbox("TestChainExpectedErrors", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let clean = s.files_of(PRICES);

        s.edit(
            PRICES,
            "unclosed states nothing",
            drop_sections("variant/unclosed/flaws"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &["export/prices/variant/unclosed: An unclosed quote, on which the importer errs.\nimport: Imports the export as a script, as its import/ tree says.\nimport failed:\n  an error, and the input states none of unterminated: import: line 1: unclosed quote\nFix the code or the test. An update writes nothing for this hypercase."],
        );
        // chain-unjudged's import reads no flaw, and fails on no error.
        let r = s.update("chain-unjudged", &[]);
        s.passes(&r);
        let got = s.merged(PRICES)
            .section("variant/unclosed/out/import/rust/outcome")
            .unwrap_or_default()
            .to_vec();
        if got != b"passed\n" {
            s.error(format!(
                "chain-unjudged's update writes unclosed's import outcome {:?}, want \"passed\\n\"",
                String::from_utf8_lossy(&got)
            ));
        }
        s.restore(PRICES, &clean, "restore it");
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &clean);

        s.edit(
            PRICES,
            "the base states unterminated, and imports",
            insert("flaws", "unterminated\n", "via/"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &["export/prices: One export of prices: import makes a script whose evaluate prints a1 and b1.\nimport: Imports the export as a script, as its import/ tree says.\nimport failed:\n  no error, and the input states one of unterminated\nFix the code or the test. An update writes nothing for this hypercase."],
        );
        s.restore(PRICES, &clean, "restore it");

        // looped's product has a cycle, which looped states: import doesn't
        // err, and resolve does, as its test expects.
        let n = s.normal("chain", &[]);
        s.passes(&n);
        s.result(&n, "export/looped/import", Status::Pass);
        s.result(&n, "export/looped/resolve", Status::Pass);
        s.has_sections(
            "testdata/export/looped.txtar",
            &[
                ("out/resolve/rust/error.txt", "A1 -> A1: cycle\n"),
                ("out/import/rust/outcome", "passed\n"),
            ],
            &[],
        );
        s.edit(
            "testdata/export/looped.txtar",
            "looped states nothing",
            drop_sections("flaws"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &["export/looped: import makes a script with a cycle, on which resolve errs, and the export states.\nresolve: Resolves the parsed script, as its resolve/ tree says.\nresolve failed:\n  an error, and the input states none of circular, dangling: A1 -> A1: cycle"],
        );

        // The input stops before unclosed's evaluate, so its hypercase runs
        // nothing: a gap that marks it marks a hypercase with no verdict.
        s.edit(
            PRICES,
            "a gap marks unclosed's evaluate",
            insert(
                "variant/unclosed/gaps",
                "evaluate/rust The importer reads a quote to the line's end. Waits on sheets#9.\n",
                "variant/unclosed/in/",
            ),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &["variant/unclosed/gaps, line 1, marks the hypercase, and the input stopped at import, on evaluate's path, where the morphism has a committed error, variant/unclosed/out/import/error.txt, which a normal run reads, so the hypercase runs nothing.\nRemove the line, or fix the morphism or the input."],
        );
        s.done();
    });
}

/// In a normal run, the tests past a file morphism read its committed
/// product, as its committed outcome and error decide, so a change in what
/// the morphism makes fails its own test alone. A hypercase before which
/// the input stops at the committed outcome or error, or at a morphism
/// that fails on the committed product, may run in the update, and its
/// committed files are then no orphans.
#[test]
fn test_chain_reads_committed() {
    run("TestChainReadsCommitted", || {
        let mut s = sandbox("TestChainReadsCommitted", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let clean = s.files_of(PRICES);

        s.edit(
            PRICES,
            "import makes other values",
            set("in/import/out/evaluate/out/values.txt", "a1 4\nb1 8\n"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &["via/import/evaluate/out/values.txt differs (-golden +got):\n- a1 3\n- b1 6\n+ a1 4\n+ b1 8\nIf the change is intended, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace and read the diff before committing."],
        );
        s.result(&r, "export/prices/import", Status::Fail);
        s.result(&r, "export/prices/evaluate", Status::Pass);
        s.result(&r, "export/prices/list", Status::Pass);
        s.restore(PRICES, &clean, "restore it");

        // A committed error stops the input at the morphism, as the error
        // it records would, and so does a committed outcome that is neither
        // passed nor failed. import passes on prices now, so the update
        // runs the hypercases past it, and their committed files are no orphans:
        // the advice keeps them.
        let keep = update_runs("evaluate", "import");
        s.edit(
            PRICES,
            "import's hypercase has an error committed",
            insert(
                "out/import/rust/error.txt",
                "a stale error\n",
                "out/import/rust/inputs",
            ),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "out/import/error.txt records an error, but the run has none.",
                "out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import",
                &format!("out/evaluate/values.txt is recorded, and the input stopped at import, on evaluate's path, where the morphism has a committed error, out/import/error.txt, which a normal run reads.{keep}"),
            ],
        );
        s.restore(PRICES, &clean, "restore it");
        for outcome in ["panicked", "skipped by hand"] {
            s.edit(
                PRICES,
                &format!("import's committed outcome is {outcome}"),
                set("out/import/rust/outcome", &format!("{outcome}\n")),
            );
            let r = s.normal("chain", &[]);
            s.fails(
                &r,
                &[
                    &format!("out/import/outcome differs (-golden +got):\n- {outcome}\n+ passed\nIf the change is intended"),
                    "out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import",
                    &format!("out/evaluate/values.txt is recorded, and the input stopped at import, on evaluate's path, where the morphism has the committed outcome \"{outcome}\", in out/import/outcome.{keep}"),
                ],
            );
            s.restore(PRICES, &clean, "restore it");
        }
        s.edit(
            PRICES,
            "import's hypercase has no committed outcome",
            drop_sections("out/import/rust/outcome"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "out/import/outcome has no golden.",
                "out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import",
                &format!("out/evaluate/values.txt is recorded, and the input stopped at import, on evaluate's path, where the morphism has no committed outcome, out/import/outcome, which a normal run reads.{keep}"),
            ],
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &clean);

        // parse errs on the committed product, which import no longer
        // makes, and the update runs evaluate on what import makes now: the
        // committed files of evaluate's hypercase, where the input stops at
        // parse, are no orphans either.
        s.edit(
            PRICES,
            "the committed product has parse err",
            insert(
                "via/import/rust/parse/error",
                "a stale error\n",
                "via/import/rust/quote/",
            ),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "via/import/parse/error is a file of import's committed product, which this run of import doesn't make.",
                "parse failed:\n  an error, and the input states none of malformed: a stale error\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs parse on another value than this run: it reruns import, whose committed outcome and product a normal run reads. Run it, fix what it reports, and read the diff before committing.",
                &format!("out/evaluate/values.txt is recorded, and the input stopped at parse, on evaluate's path, where the morphism has no product for it.{keep}"),
            ],
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &clean);
        s.done();
    });
}

/// The input stops at a morphism that errs, before a file morphism past
/// it and every hypercase past the file morphism, in an update and as the
/// archive commits it.
#[test]
fn test_chain_past_a_failing_morphism() {
    run("TestChainPastAFailingMorphism", || {
        let mut s = sandbox("TestChainPastAFailingMorphism", "chain-past");
        let r = s.update("chain-past", &[]);
        s.passes(&r);
        s.cat_input("testdata/export/stuck.txtar");
        s.has_sections(
            "testdata/export/stuck.txtar",
            &[
                ("out/unpack/rust/error.txt", "line 1: unclosed quote\n"),
                ("out/unpack/rust/outcome", "passed\nreads unterminated\n"),
                ("out/repack/rust/outcome", "stopped unpack\n"),
                ("out/parse/rust/outcome", "stopped unpack\n"),
                ("out/resolve/rust/outcome", "stopped unpack\n"),
                ("out/evaluate/rust/outcome", "stopped unpack\n"),
                ("out/list/rust/outcome", "stopped unpack\n"),
            ],
            &["via/", "out/repack/rust/", "out/list/rust/"],
        );
        s.has_sections(
            "testdata/export/packed.txtar",
            &[
                ("via/repack/rust/evaluate/out/values.txt", "a1 3\n"),
                ("out/evaluate/rust/values.txt", "a1 3\n"),
            ],
            &[],
        );
        let n = s.normal("chain-past", &[]);
        s.passes(&n);
        s.contains(
            &n,
            &[
                "export/stuck: the input stopped at unpack, on repack's path, where the morphism returned an error, so it has no product for the input, and testdata/export/stuck.txtar, out/unpack/error.txt, records the error.",
                "export/stuck: the morphism repack, on evaluate's path, has the committed outcome \"stopped unpack\", in testdata/export/stuck.txtar, out/repack/outcome, which records that the input stopped at unpack.",
            ],
        );

        // A file morphism before which the input newly stops has no
        // product: its committed one fails its test, and the update removes
        // it.
        let packed = "testdata/export/packed.txtar";
        s.edit(packed, "unpack now errs on packed, which says so", |a| {
            insert("flaws", "unterminated\n", "in/")(a);
            insert("in/unpack/error", "line 1: unclosed quote\n", "via/")(a);
        });
        let stopped = "via/repack/evaluate/out/values.txt is recorded, and the input stopped at unpack, on repack's path, where the morphism has no product for it, so repack has no product in this run.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which removes it, and read the diff before committing.";
        let r = s.normal("chain-past", &[]);
        s.fails(&r, &[stopped]);
        let r = s.update("chain-past", &[]);
        s.fails(
            &r,
            &["out/evaluate/values.txt is recorded, and the input stopped at unpack, on evaluate's path, where the morphism has no product for it."],
        );
        s.has_sections(
            packed,
            &[
                ("out/repack/rust/outcome", "stopped unpack\n"),
                ("out/evaluate/rust/values.txt", "a1 3\n"),
            ],
            &["via/"],
        );
        s.done();
    });
}

/// An update's hypercases past a file morphism read the product it makes, so
/// one update moves the product and what is past it together, the normal
/// run after it passes, and a second changes nothing.
#[test]
fn test_chain_update() {
    run("TestChainUpdate", || {
        let mut s = sandbox("TestChainUpdate", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.edit(
            PRICES,
            "import makes other values",
            set("in/import/out/evaluate/out/values.txt", "a1 4\nb1 8\n"),
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.has_sections(
            PRICES,
            &[
                ("via/import/rust/evaluate/out/values.txt", "a1 4\nb1 8\n"),
                ("out/evaluate/rust/values.txt", "a1 4\nb1 8\n"),
            ],
            &[],
        );
        let r = s.normal("chain", &[]);
        s.passes(&r);
        let before = s.snapshot();
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.unchanged(&before);
        s.done();
    });
}

const SHEET: &str = "testdata/grid/sheet.txtar";

/// Has export err on the grid, which says so.
fn export_errs(a: &mut Archive) {
    insert("flaws", "unterminated\n", "in/")(a);
    insert(
        "in/export/error",
        "line 1: unclosed quote\n",
        "in/export/out/",
    )(a);
}

/// Has export make a product of the grid again.
fn export_makes_a_product(a: &mut Archive) {
    drop_sections("flaws")(a);
    drop_sections("in/export/error")(a);
}

/// A grid reaches Script through two file morphisms, export then import,
/// each with its product under its via/. In a normal run, a committed
/// outcome or error of export or import that stops the input before a hypercase
/// past it may not be what the update does: the normal run runs export and
/// import as the update does, so when export makes a product of the grid,
/// the committed files of import's hypercase and list's are their own, which the
/// update keeps, however many morphisms back the committed outcome stops
/// the input before them; when export errs on it, the update removes
/// import's product.
#[test]
fn test_chain_twice() {
    run("TestChainTwice", || {
        let mut s = sandbox("TestChainTwice", "chain-twice");
        let r = s.update("chain-twice", &[]);
        s.passes(&r);
        s.cat_input(SHEET);
        s.has_sections(
            SHEET,
            &[
                ("via/export/rust/import/out/quote/A1", "3\n"),
                ("via/import/rust/quote/A1", "3\n"),
                ("out/export/rust/outcome", "passed\n"),
                ("out/import/rust/outcome", "passed\n"),
            ],
            &[],
        );
        let r = s.normal("chain-twice", &[]);
        s.passes(&r);
        let clean = s.files_of(SHEET);

        s.edit(
            SHEET,
            "export's hypercase has no committed outcome",
            drop_sections("out/export/rust/outcome"),
        );
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[
                "out/export/outcome has no golden.",
                "out/import/outcome differs (-golden +got):\n- passed\n+ stopped export",
                &format!(
                    "via/import/quote/A1 is recorded, and the input stopped at export, on import's path, where the morphism has no committed outcome, out/export/outcome, which a normal run reads, so import has no product in this run.{}",
                    update_runs("import", "export")
                ),
            ],
        );
        let r = s.update("chain-twice", &[]);
        s.passes(&r);
        s.same_files(SHEET, &clean);

        s.edit(
            SHEET,
            "export now errs on the grid, which says so",
            export_errs,
        );
        let r = s.update("chain-twice", &[]);
        s.fails(
            &r,
            &["out/list/files.txt is recorded, and the input stopped at export, on list's path, where the morphism has no product for it."],
        );
        s.has_sections(
            SHEET,
            &[
                (
                    "out/export/rust/error.txt",
                    "export: line 1: unclosed quote\n",
                ),
                ("out/export/rust/outcome", "passed\n"),
                ("out/import/rust/outcome", "stopped export\n"),
                ("out/list/rust/files.txt", "1 files\nquote/A1 \"3\\n\"\n"),
            ],
            &["via/"],
        );
        s.edit(
            SHEET,
            "import's product back by hand",
            insert("via/import/rust/quote/A1", "3\n", "out/"),
        );
        let stops_import = "via/import/quote/A1 is recorded, and the input stopped at export, on import's path, where the morphism has a committed error, out/export/error.txt, which a normal run reads, so import has no product in this run.";
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[&format!("{stops_import}\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which removes it, and read the diff before committing.")],
        );

        // export makes a product of the grid again. The input stops before
        // import at export's committed error, and before list at import's
        // committed outcome, which records it stopped at export, and the
        // update runs both.
        s.edit(
            SHEET,
            "export makes a product of the grid again",
            export_makes_a_product,
        );
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[
                "out/export/error.txt records an error, but the run has none.",
                &format!("{stops_import}{}", update_runs("import", "export")),
                &format!(
                    "out/list/files.txt is recorded, and the morphism import, on list's path, has the committed outcome \"stopped export\", in out/import/outcome, which records that the input stopped at export.{}",
                    update_runs("list", "import")
                ),
            ],
        );
        s.edit(
            SHEET,
            "export's error deleted by hand, as its message says",
            drop_sections("out/export/rust/error.txt"),
        );
        let r = s.update("chain-twice", &[]);
        s.passes(&r);
        s.same_files(SHEET, &clean);

        // import's committed outcome is edited to name foo, which is no
        // morphism. The input stops before list at import, whose
        // committed outcome the run reads, and list's outcome and messages
        // name foo, as that outcome records: nothing checks the morphism
        // it names against the path (#100). The update reruns import.
        s.edit(
            SHEET,
            "import's committed outcome names no morphism, by hand",
            set("out/import/rust/outcome", "stopped foo\n"),
        );
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[
                "out/import/outcome differs (-golden +got):\n- stopped foo\n+ passed\nIf the change is intended",
                "out/list/outcome differs (-golden +got):\n- passed\n+ stopped foo",
                &format!(
                    "out/list/files.txt is recorded, and the morphism import, on list's path, has the committed outcome \"stopped foo\", in out/import/outcome, which records that the input stopped at foo.{}",
                    update_runs("list", "import")
                ),
            ],
        );
        let r = s.update("chain-twice", &[]);
        s.passes(&r);
        s.same_files(SHEET, &clean);

        // import's committed outcome says blocked, which is no outcome's
        // state. It doesn't parse, so the input stops before list at
        // import itself, as list's outcome says, and the message quotes the
        // committed outcome. The update reruns import.
        s.edit(
            SHEET,
            "import's committed outcome says blocked, by hand",
            set("out/import/rust/outcome", "blocked export\n"),
        );
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[
                "out/import/outcome differs (-golden +got):\n- blocked export\n+ passed\nIf the change is intended",
                "out/list/outcome differs (-golden +got):\n- passed\n+ stopped import",
                &format!(
                    "out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has the committed outcome \"blocked export\", in out/import/outcome.{}",
                    update_runs("list", "import")
                ),
            ],
        );
        let r = s.update("chain-twice", &[]);
        s.passes(&r);
        s.same_files(SHEET, &clean);
        s.done();
    });
}

/// The advice a normal run gives on the committed files of a hypercase before
/// which it finds the input stopped, past a file morphism, when the
/// update runs it. Go: updateRuns.
fn update_runs(test: &str, morphism: &str) -> String {
    format!(
        "\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs {test}: it reruns {morphism}, whose committed outcome and product a normal run reads. Delete nothing by hand before it has run."
    )
}

/// The update of chain-twice's two packages: `.` owns export, and ./b owns
/// import and list, and uses export.
const CHAIN_TWICE_SHARED: [ChildRun<'static>; 2] =
    [child("", "chain-twice-a"), child("b", "chain-twice-b")];

/// A package that owns import but only uses export doesn't run export in a
/// normal run, so it can't tell whether the update runs the hypercases past
/// import before which the input stops at a committed outcome, and says to
/// run the update before deleting their files. The update runs them.
#[test]
fn test_chain_twice_shared() {
    run("TestChainTwiceShared", || {
        let mut s = sandbox("TestChainTwiceShared", "chain-twice");
        s.write_package_tests("b", "./b, which owns import and list, and uses export");
        // Until the root package's update runs, its registry owns import
        // and list, as ./b's does, so the first update runs it first. Run
        // at once, ./b's update would log the disagreement or not by which
        // of them reads or writes the registry first.
        let r = s.update("chain-twice-a", &[]);
        s.passes(&r);
        let r = s.run("b", "chain-twice-b", true, &[]);
        s.passes(&r);
        let r = s.normal("chain-twice-a", &[]);
        s.passes(&r);
        let r = s.run("b", "chain-twice-b", false, &[]);
        s.passes(&r);
        let clean = s.files_of(SHEET);

        s.edit(
            SHEET,
            "export now errs on the grid, which says so",
            export_errs,
        );
        let r = s.update("chain-twice-a", &[]);
        s.passes(&r);
        let r = s.run("b", "chain-twice-b", true, &[]);
        s.fails(
            &r,
            &["out/list/files.txt is recorded, and the input stopped at export, on list's path, where the morphism has no product for it.\nIf the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place."],
        );
        s.has_sections(
            SHEET,
            &[
                (
                    "out/export/rust/error.txt",
                    "export: line 1: unclosed quote\n",
                ),
                ("out/export/rust/outcome", "passed\n"),
                ("out/import/rust/outcome", "stopped export\n"),
                ("out/list/rust/files.txt", "1 files\nquote/A1 \"3\\n\"\n"),
            ],
            &["via/"],
        );

        s.edit(
            SHEET,
            "export makes a product of the grid again",
            export_makes_a_product,
        );
        let b = s.run("b", "chain-twice-b", false, &[]);
        s.fails(
            &b,
            &["out/list/files.txt is recorded, and the morphism import, on list's path, has the committed outcome \"stopped export\", in out/import/outcome, which records that the input stopped at export.\nOnly the package that owns export runs it in a normal run, so this one can't tell what FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace does with list: a normal run reads export's committed outcome and product. Delete nothing by hand before it has run."],
        );
        s.lacks(&b, &["export ran"]);
        s.edit(
            SHEET,
            "export's error deleted by hand",
            drop_sections("out/export/rust/error.txt"),
        );
        all_pass(&mut s, &CHAIN_TWICE_SHARED);
        s.same_files(SHEET, &clean);
        s.done();
    });
}

/// In a normal run, import runs on export's committed product, which may be
/// stale, where the update reruns export and runs import on what it makes.
/// So what the normal run finds wrong with import's hypercase may not be what
/// the update finds: it says what the update does with import's hypercase, past
/// export, of import's product, its files, its outcome and its error. Here
/// export's committed product lacks the import/out/quote/A1 that export
/// makes, so import makes no quote/A1; or has an import/error export
/// doesn't make, so import errs on the grid. Each time the update reruns
/// export, runs import as before, and changes nothing. When the input
/// stops before import in the update, where export now errs on the grid, it
/// removes import's product; when it writes nothing for export's hypercase,
/// where export's test now fails, it writes nothing for import's either,
/// and leaves the product.
#[test]
fn test_chain_twice_stale_product() {
    run("TestChainTwiceStaleProduct", || {
        let mut s = sandbox("TestChainTwiceStaleProduct", "chain-twice");
        let r = s.update("chain-twice", &[]);
        s.passes(&r);
        let clean = s.files_of(SHEET);
        let reruns =
            "it reruns export, whose committed outcome and product a normal run reads";
        let another = format!(
            "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs import on another value than this run: {reruns}."
        );

        s.edit(
            SHEET,
            "export's committed product lacks the import/out/quote/A1 export makes",
            drop_sections("via/export/rust/import/out/quote/A1"),
        );
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[
                "via/export/import/out/quote/A1 has no golden.",
                &format!("via/import/quote/A1 is a file of import's committed product, which this run of import doesn't make.\n{another} Its run may still make the file: delete nothing by hand before it has run."),
            ],
        );
        s.lacks(&r, &["fix import's jenny"]);
        let r = s.update("chain-twice", &[]);
        s.passes(&r);
        s.same_files(SHEET, &clean);

        s.edit(
            SHEET,
            "export's committed product has an import/error export doesn't make",
            insert(
                "via/export/rust/import/error",
                "stale\n",
                "via/export/rust/import/out/",
            ),
        );
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[
                "via/export/import/error is a file of export's committed product, which this run of export doesn't make.\nIf it should, fix export's jenny.",
                &format!("import failed:\n  an error, and the input states none of unterminated: import: stale\n{another} Run it, fix what it reports, and read the diff before committing."),
                &format!("via/import/quote/A1 is recorded, and import has no product for the input in this run.\n{another} Its run may still make the file: delete nothing by hand before it has run."),
            ],
        );
        s.lacks(
            &r,
            &[
                "Fix the code or the test",
                "fix import or the input",
                "If the change is intended",
            ],
        );
        let r = s.update("chain-twice", &[]);
        s.passes(&r);
        s.same_files(SHEET, &clean);

        s.edit(
            SHEET,
            "export now errs on the grid, which says so, and import's committed product has a quote/Z9",
            |a| {
                export_errs(a);
                insert("via/import/rust/quote/Z9", "9\n", "out/")(a);
            },
        );
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[
                &format!("import failed:\n  no error, and the input states one of unterminated\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace doesn't run import: {reruns}, and the input stopped at export, on import's path, where the morphism has no product for it. Run it, fix what it reports, and read the diff before committing."),
                &format!("via/import/quote/Z9 is a file of import's committed product, which this run of import doesn't make.\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace doesn't run import: {reruns}, and the input stopped at export, on import's path, where the morphism has no product for it. It removes the file: read the diff before committing."),
                &format!("out/list/files.txt differs (-golden +got):\n- 1 files\n+ 2 files\n  quote/A1 \"3\\n\"\n+ quote/Z9 \"9\\n\"\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace doesn't run list: {reruns}, and the input stopped at export, on list's path, where the morphism has no product for it. Run it, fix what it reports, and read the diff before committing."),
            ],
        );
        s.lacks(&r, &["Fix the code or the test"]);
        let r = s.update("chain-twice", &[]);
        s.fails(
            &r,
            &["out/list/files.txt is recorded, and the input stopped at export, on list's path, where the morphism has no product for it."],
        );
        s.has_sections(
            SHEET,
            &[("out/import/rust/outcome", "stopped export\n")],
            &["via/"],
        );
        s.restore(SHEET, &clean, "restore it");

        s.edit(
            SHEET,
            "export's test now fails on the grid, and import's committed product has a quote/Z9",
            |a| {
                insert(
                    "in/export/fail",
                    "the generator's error\n",
                    "in/export/out/",
                )(a);
                insert("via/import/rust/quote/Z9", "9\n", "out/")(a);
            },
        );
        let r = s.normal("chain-twice", &[]);
        s.fails(
            &r,
            &[&format!("via/import/quote/Z9 is a file of import's committed product, which this run of import doesn't make.\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace writes nothing for import: {reruns}, and it writes nothing for the hypercase of the morphism export, on import's path. Fix what export's hypercase reports, and delete nothing by hand before FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace has run.")],
        );
        s.lacks(&r, &["which removes it"]);
        let before = s.snapshot();
        let r = s.update("chain-twice", &[]);
        s.fails(&r, &["The hypercase of the morphism export, on import's path"]);
        s.unchanged(&before);
        s.done();
    });
}

/// A normal run tells whether the update runs a hypercase before which it finds
/// the input stopped, on a perturbation's variant, by staging the variant
/// as the update does, on what the perturbation makes, where the normal run
/// reads the committed inputs. Here louder's committed inputs differ from
/// what it makes, each way: they have an import/error louder doesn't make,
/// so the update runs list, before which the input stops at the committed
/// error; or a stale delete hides the import/error louder makes, so
/// the input stops before list in the update too, which writes the
/// import/error.txt for which the normal run, on the committed inputs,
/// finds no error.
#[test]
fn test_chain_variant_as_update() {
    run("TestChainVariantAsUpdate", || {
        let mut s = sandbox("TestChainVariantAsUpdate", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let clean = s.files_of(PRICES);

        s.edit(
            PRICES,
            "louder's committed inputs have an import/error louder doesn't make, and import's error is committed",
            |a| {
                insert(
                    "perturbation/louder/rust/in/import/error",
                    "line 1: unclosed quote\n",
                    "perturbation/louder/rust/in/import/out/",
                )(a);
                insert(
                    "perturbation/louder/rust/out/import/rust/error.txt",
                    "import: line 1: unclosed quote\n",
                    "perturbation/louder/rust/out/import/rust/inputs",
                )(a);
            },
        );
        let runs = "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs list: it runs the variant on what louder makes now, where a normal run reads the variant's committed inputs, and it reruns import, whose committed outcome and product a normal run reads.";
        // import runs on the committed inputs, and errs on them, where the
        // update runs it on what louder makes.
        let runs_import = "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs import on another value than this run: it runs the variant on what louder makes now, where a normal run reads the variant's committed inputs.";
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "louder's variant of the base differs from its committed inputs:\nperturbation/louder/in/import/error is no longer made",
                &format!("import failed:\n  an error, and the input states none of unterminated: import: line 1: unclosed quote\nThe variant states what louder gives, and each flaw it keeps that the base states. Here, that is nothing.\n{runs_import} Run it, fix what it reports, and read the diff before committing."),
                &format!("perturbation/louder/via/import/quote/A1 is recorded, and import has no product for the input in this run.\n{runs_import} Its run may still make the file: delete nothing by hand before it has run."),
                &format!("perturbation/louder/out/list/outcome differs (-golden +got):\n- passed\n+ stopped import\n{runs} What it writes for the hypercase, if anything, is its run's."),
                &format!("perturbation/louder/out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has a committed error, perturbation/louder/out/import/error.txt, which a normal run reads.\n{runs} Delete nothing by hand before it has run."),
            ],
        );
        s.edit(
            PRICES,
            "import's error deleted by hand",
            drop_sections("perturbation/louder/rust/out/import/rust/error.txt"),
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &clean);

        s.edit(
            PRICES,
            "import now errs on the base, which says so, and so louder's variant",
            |a| {
                insert("flaws", "unterminated\n", "in/")(a);
                insert(
                    "in/import/error",
                    "line 2: unclosed quote\n",
                    "in/import/out/",
                )(a);
                insert(
                    "variant/doubled/flaws",
                    "unterminated\n",
                    "variant/doubled/in/",
                )(a);
            },
        );
        let orphan = "perturbation/louder/out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism ";
        let delete_by_hand = "\nIf the hypercase should run, fix the morphism or louder's jenny, which makes the variant. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.";
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &[&format!("{orphan}has no product for it.{delete_by_hand}")],
        );
        s.has_sections(
            PRICES,
            &[
                (
                    "perturbation/louder/rust/out/import/rust/error.txt",
                    "import: line 2: unclosed quote\n",
                ),
                (
                    "perturbation/louder/rust/out/import/rust/outcome",
                    "passed\n",
                ),
                (
                    "perturbation/louder/rust/out/list/rust/outcome",
                    "stopped import\n",
                ),
            ],
            &[
                "perturbation/louder/rust/delete",
                "perturbation/louder/rust/in/import/error",
            ],
        );
        s.edit(
            PRICES,
            "a stale delete hides the import/error louder makes",
            insert(
                "perturbation/louder/rust/delete",
                "import/error\n",
                "perturbation/louder/rust/out/",
            ),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "louder's variant of the base differs from its committed inputs:\nperturbation/louder/delete is no longer made",
                &format!("{orphan}has a committed error, perturbation/louder/out/import/error.txt, which a normal run reads.{delete_by_hand}"),
                &format!("import failed:\n  no error, and the input states one of unterminated\nThe variant states what louder gives, and each flaw it keeps that the base states. Here, that is unterminated.\n{runs_import}"),
                &format!("perturbation/louder/out/import/error.txt records an error, but the run has none.\n{runs_import} Its run may still write the file: delete nothing by hand before it has run."),
            ],
        );
        s.lacks(&r, &["runs list"]);
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &[&format!("{orphan}has no product for it.{delete_by_hand}")],
        );
        s.has_sections(
            PRICES,
            &[(
                "perturbation/louder/rust/out/import/rust/error.txt",
                "import: line 2: unclosed quote\n",
            )],
            &["perturbation/louder/rust/delete"],
        );
        s.done();
    });
}

/// A normal run tells what the update does with a hypercase past a file
/// morphism, before which it finds the input stopped or which it skips,
/// by the test's probe too, on the value the update stages, and says it of
/// the hypercase's outcome and its files. Here import's committed outcome or
/// product is stale. import now makes evaluate/probe, so the update skips
/// evaluate, and writes that outcome; or evaluate/probe-panic, so the
/// update fails evaluate, whose probe panics, and writes nothing for it; or
/// an evaluate/probe that gives no reason, or a reason of more than one
/// line, so the update fails evaluate, and writes nothing for it. A stale
/// evaluate/probe in the committed product skips evaluate in the normal
/// run, or fails its probe there, and the update runs it; or, where import
/// makes one too, it gives another reason than import's, and the update
/// skips evaluate for import's, and writes that outcome.
#[test]
fn test_chain_probe_as_update() {
    run("TestChainProbeAsUpdate", || {
        let mut s = sandbox("TestChainProbeAsUpdate", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let clean = s.files_of(PRICES);
        let reruns =
            "it reruns import, whose committed outcome and product a normal run reads";

        s.edit(
            PRICES,
            "import's committed outcome is stale, and import now makes evaluate/probe",
            |a| {
                set("out/import/rust/outcome", "panicked\n")(a);
                insert(
                    "in/import/out/evaluate/probe",
                    "the script says evaluate is not for it\n",
                    "in/import/out/quote/",
                )(a);
            },
        );
        let stopped = "the input stopped at import, on evaluate's path, where the morphism has the committed outcome \"panicked\", in out/import/outcome.";
        let skips = format!(
            "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace skips evaluate: {reruns}, and evaluate's probe says the input isn't for it: the script says evaluate is not for it"
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                &format!("out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\n{skips}\nIt writes the outcome \"skipped the script says evaluate is not for it\", not this one."),
                &format!("out/evaluate/values.txt is recorded, and {stopped}\n{skips}\nIf the suite should run on the input, fix the probe. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place."),
                &format!(
                    "out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has the committed outcome \"panicked\", in out/import/outcome.{}",
                    update_runs("list", "import")
                ),
            ],
        );
        s.lacks(&r, &["runs evaluate"]);
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &["out/evaluate/values.txt is recorded, and evaluate's probe says the input isn't for it: the script says evaluate is not for it\nIf the suite should run on the input, fix the probe. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place."],
        );
        s.has_sections(
            PRICES,
            &[
                (
                    "out/evaluate/rust/outcome",
                    "skipped the script says evaluate is not for it\n",
                ),
                ("out/evaluate/rust/values.txt", "a1 3\nb1 6\n"),
            ],
            &[],
        );
        s.restore(PRICES, &clean, "restore it");

        s.edit(
            PRICES,
            "import's committed outcome is stale, and import now makes evaluate/probe-panic",
            |a| {
                set("out/import/rust/outcome", "panicked\n")(a);
                insert(
                    "in/import/out/evaluate/probe-panic",
                    "the probe gives up\n",
                    "in/import/out/quote/",
                )(a);
            },
        );
        let fails = format!(
            "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace fails evaluate: {reruns}, and evaluate's probe panics: the probe gives up. Fix the probe."
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                &format!("out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\n{fails} It writes nothing for the hypercase."),
                &format!("out/evaluate/values.txt is recorded, and {stopped}\n{fails}"),
            ],
        );
        s.lacks(&r, &["runs evaluate"]);
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &["evaluate's probe panicked: the probe gives up\nFix the probe."],
        );
        s.has_sections(
            PRICES,
            &[
                ("out/evaluate/rust/outcome", "passed\n"),
                ("out/evaluate/rust/values.txt", "a1 3\nb1 6\n"),
            ],
            &["out/evaluate/rust/error.txt"],
        );
        s.restore(PRICES, &clean, "restore it");

        // A probe that says no with no reason, or with one an outcome can't
        // hold, fails its hypercase, and the update writes nothing for it.
        for (what, probe, fault) in [
            (
                "no reason",
                "\n",
                "evaluate's probe says the input isn't for it, and gives no reason",
            ),
            (
                "a reason an outcome can't hold",
                "one\ntwo\n",
                "evaluate's probe says the input isn't for it, with a reason an outcome can't hold: \"one\\ntwo\" can't be held in an outcome: it is one line, not empty, with no space at either end",
            ),
        ] {
            s.edit(
                PRICES,
                &format!(
                    "import's committed outcome is stale, and import now makes an evaluate/probe that gives {what}"
                ),
                |a| {
                    set("out/import/rust/outcome", "panicked\n")(a);
                    insert("in/import/out/evaluate/probe", probe, "in/import/out/quote/")(a);
                },
            );
            let fails = format!(
                "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace fails evaluate: {reruns}, and {fault}. Fix the probe."
            );
            let r = s.normal("chain", &[]);
            s.fails(
                &r,
                &[
                    &format!("out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\n{fails} It writes nothing for the hypercase."),
                    &format!("out/evaluate/values.txt is recorded, and {stopped}\n{fails}"),
                ],
            );
            s.lacks(&r, &["runs evaluate"]);
            let r = s.update("chain", &[]);
            s.fails(&r, &["evaluate's probe said the input isn't for it"]);
            s.has_sections(
                PRICES,
                &[
                    ("out/evaluate/rust/outcome", "passed\n"),
                    ("out/evaluate/rust/values.txt", "a1 3\nb1 6\n"),
                ],
                &["out/evaluate/rust/error.txt"],
            );
            s.restore(PRICES, &clean, "restore it");
        }

        // A stale evaluate/probe in the committed product fails evaluate's
        // probe in the normal run, and the update runs evaluate.
        let bad_reason = "evaluate's probe said the input isn't for it, with a reason an outcome can't hold: \"one\\ntwo\" can't be held in an outcome: it is one line, not empty, with no space at either end.";
        s.edit(
            PRICES,
            "import's committed product holds an evaluate/probe, which import doesn't make, with a reason an outcome can't hold",
            insert("via/import/rust/evaluate/probe", "one\ntwo\n", "via/import/rust/quote/"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                &format!("{bad_reason}\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate: {reruns}. What it writes for the hypercase, if anything, is its run's."),
                &format!("out/evaluate/values.txt is recorded, and evaluate's probe says the input isn't for it, with a reason an outcome can't hold: \"one\\ntwo\" can't be held in an outcome: it is one line, not empty, with no space at either end.\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate: {reruns}. Delete nothing by hand before it has run."),
            ],
        );
        s.lacks(&r, &["An update writes nothing for this hypercase"]);
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &clean);
        s.edit(
            PRICES,
            "import's committed product holds an empty evaluate/probe, which import doesn't make, and evaluate's hypercase has no values.txt",
            |a| {
                insert("via/import/rust/evaluate/probe", "\n", "via/import/rust/quote/")(a);
                drop_sections("out/evaluate/rust/values.txt")(a);
            },
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[&format!("evaluate's probe said the input isn't for it, and gave no reason.\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate: {reruns}. What it writes for the hypercase, if anything, is its run's.")],
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &clean);
        // Where the update's probe fails the same way, it writes nothing for
        // the hypercase, as the normal run says.
        s.edit(
            PRICES,
            "import makes the evaluate/probe its committed product holds, with a reason an outcome can't hold",
            |a| {
                insert("in/import/out/evaluate/probe", "one\ntwo\n", "in/import/out/quote/")(a);
                insert("via/import/rust/evaluate/probe", "one\ntwo\n", "via/import/rust/quote/")(a);
            },
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[&format!(
                "{bad_reason}\nFix the probe. An update writes nothing for this hypercase."
            )],
        );
        s.lacks(&r, &["runs evaluate"]);
        s.restore(PRICES, &clean, "restore it");

        s.edit(
            PRICES,
            "import's committed product holds an evaluate/probe import doesn't make",
            insert(
                "via/import/rust/evaluate/probe",
                "a stale reason\n",
                "via/import/rust/quote/",
            ),
        );
        let runs =
            format!("FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate: {reruns}.");
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "via/import/evaluate/probe is a file of import's committed product, which this run of import doesn't make.",
                &format!("out/evaluate/outcome differs (-golden +got):\n- passed\n+ skipped a stale reason\n{runs} What it writes for the hypercase, if anything, is its run's."),
                &format!("out/evaluate/values.txt is recorded, and evaluate's probe says the input isn't for it: a stale reason\n{runs} Delete nothing by hand before it has run."),
            ],
        );
        s.lacks(&r, &["delete the file by hand"]);
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &clean);

        s.edit(
            PRICES,
            "import now makes evaluate/probe, and evaluate's hypercases have no values.txt or inputs",
            |a| {
                insert(
                    "in/import/out/evaluate/probe",
                    "the new reason\n",
                    "in/import/out/quote/",
                )(a);
                for tree in ["", "variant/doubled/", "perturbation/louder/rust/"] {
                    drop_sections(&format!("{tree}out/evaluate/rust/values.txt"))(a);
                    drop_sections(&format!("{tree}out/evaluate/rust/inputs"))(a);
                }
            },
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.has_sections(
            PRICES,
            &[
                ("out/evaluate/rust/outcome", "skipped the new reason\n"),
                ("via/import/rust/evaluate/probe", "the new reason\n"),
            ],
            &[],
        );
        let probed = s.files_of(PRICES);
        s.edit(
            PRICES,
            "import's committed product gives evaluate/probe another reason",
            set("via/import/rust/evaluate/probe", "a stale reason\n"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[&format!("out/evaluate/outcome differs (-golden +got):\n- skipped the new reason\n+ skipped a stale reason\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace skips evaluate: {reruns}, and evaluate's probe says the input isn't for it: the new reason\nIt writes the outcome \"skipped the new reason\", not this one.")],
        );
        s.lacks(&r, &["+ skipped a stale reason\nIf the change is intended"]);
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &probed);
        s.done();
    });
}

/// When a normal run finds the input stopped before a hypercase past a file
/// morphism, and in the update it stops at another morphism, the normal
/// run says what outcome the update writes. When the update runs the hypercase,
/// it says that what the update writes is the run's, which may be nothing.
/// Here import's committed outcome is stale, and import now makes a script
/// on which resolve errs; or import's test now fails, so the update writes
/// nothing for import's hypercase, nor for list's past it; or import makes a
/// script on which evaluate's test fails, so the update writes nothing for
/// evaluate's hypercase.
#[test]
fn test_chain_outcome_as_update() {
    run("TestChainOutcomeAsUpdate", || {
        let mut s = sandbox("TestChainOutcomeAsUpdate", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let reruns =
            "it reruns import, whose committed outcome and product a normal run reads";
        let clean = s.files_of(NAMES);

        s.edit(
            NAMES,
            "import's committed outcome is stale, import now makes a script with a cycle, which the export states, and evaluate's inputs, which its stopped hypercase won't have, is deleted",
            |a| {
                set("out/import/rust/outcome", "panicked\n")(a);
                drop_sections("out/evaluate/rust/inputs")(a);
                insert("flaws", "circular\n", "in/")(a);
                insert("in/import/out/resolve/error", "A1 -> A1: cycle\n", "out/")(a);
            },
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[&format!("out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace doesn't run evaluate: {reruns}, and the input stopped at resolve, on evaluate's path, where the morphism has no product for it. It writes the outcome \"stopped resolve\", not this one.")],
        );
        s.lacks(&r, &["runs evaluate"]);
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.has_sections(
            NAMES,
            &[
                ("out/evaluate/rust/outcome", "stopped resolve\n"),
                ("out/resolve/rust/outcome", "passed\n"),
            ],
            &[],
        );
        s.restore(NAMES, &clean, "restore it");

        s.edit(
            NAMES,
            "import's committed outcome is stale, and import's test now fails on names",
            |a| {
                set("out/import/rust/outcome", "panicked\n")(a);
                insert("in/import/fail", "the generator's error\n", "via/")(a);
            },
        );
        let nothing = format!(
            "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace writes nothing for list: {reruns}, and it writes nothing for the hypercase of the morphism import, on list's path."
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                &format!("out/list/outcome differs (-golden +got):\n- passed\n+ stopped import\n{nothing} Fix what import's hypercase reports."),
                &format!("out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has the committed outcome \"panicked\", in out/import/outcome.\n{nothing} Fix what import's hypercase reports, and delete nothing by hand before FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace has run."),
            ],
        );
        s.lacks(&r, &["runs list"]);
        let before = s.snapshot();
        let r = s.update("chain", &[]);
        s.fails(&r, &[LIST_HELD_BACK]);
        s.unchanged(&before);
        s.restore(NAMES, &clean, "restore it");

        s.edit(
            PRICES,
            "import's committed outcome is stale, and import now makes a script on which evaluate's test fails",
            |a| {
                set("out/import/rust/outcome", "panicked\n")(a);
                insert(
                    "in/import/out/evaluate/fatal",
                    "evaluate gives up\n",
                    "in/import/out/quote/",
                )(a);
            },
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[&format!("out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate: {reruns}. What it writes for the hypercase, if anything, is its run's.")],
        );
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &["evaluate failed:\n  evaluate gives up\nFix the code or the test. An update writes nothing for this hypercase."],
        );
        s.has_sections(
            PRICES,
            &[
                ("out/import/rust/outcome", "passed\n"),
                ("out/evaluate/rust/outcome", "passed\n"),
                ("out/evaluate/rust/values.txt", "a1 3\nb1 6\n"),
            ],
            &[],
        );
        s.done();
    });
}

/// A hypercase past a file morphism that runs on a stale committed product, and
/// no longer produces a file it commits, may write it in the update, which
/// runs the hypercase on what the morphism makes: the normal run says to delete
/// nothing by hand. When the committed product is what the morphism makes,
/// the update's run is this run, and the file is an orphan.
#[test]
fn test_chain_orphan_as_update() {
    run("TestChainOrphanAsUpdate", || {
        let mut s = sandbox("TestChainOrphanAsUpdate", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let clean = s.files_of(PRICES);

        s.edit(
            PRICES,
            "import's committed product lacks evaluate/out/values.txt, which import makes",
            drop_sections("via/import/rust/evaluate/out/values.txt"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "via/import/evaluate/out/values.txt has no golden.",
                "out/evaluate/values.txt is an output the run no longer produces.\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace runs evaluate on another value than this run: it reruns import, whose committed outcome and product a normal run reads. Its run may still write the file: delete nothing by hand before it has run.",
            ],
        );
        s.lacks(&r, &["delete the file by hand"]);
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(PRICES, &clean);

        s.edit(
            PRICES,
            "evaluate's hypercase commits a file evaluate doesn't make",
            insert(
                "out/evaluate/rust/stray.txt",
                "a stray\n",
                "out/evaluate/rust/values.txt",
            ),
        );
        let orphan = "out/evaluate/stray.txt is an output the run no longer produces.\nIf the run should still write it, fix the code. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.";
        let r = s.normal("chain", &[]);
        s.fails(&r, &[orphan]);
        s.lacks(&r, &["runs evaluate on another value"]);
        let r = s.update("chain", &[]);
        s.fails(&r, &[orphan]);
        s.has_sections(PRICES, &[("out/evaluate/rust/stray.txt", "a stray\n")], &[]);
        s.done();
    });
}

/// An update removes the product of a morphism that now errs, where
/// the input stops before the hypercases past it, their committed files orphans
/// that it leaves. A committed product beside an error fails the
/// morphism's test.
#[test]
fn test_chain_morphism_now_errs() {
    run("TestChainMorphismNowErrs", || {
        let mut s = sandbox("TestChainMorphismNowErrs", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.edit(NAMES, "import now errs on names, which says so", |a| {
            insert("flaws", "unterminated\n", "in/")(a);
            insert(
                "in/import/error",
                "line 2: unclosed quote\n",
                "in/import/out/",
            )(a);
        });
        let orphan = "out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism ";
        let u = s.update("chain", &[]);
        s.fails(
            &u,
            &[&format!("{orphan}has no product for it.\nIf the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.")],
        );
        s.cat_input(NAMES);
        s.has_sections(
            NAMES,
            &[
                (
                    "out/import/rust/error.txt",
                    "import: line 2: unclosed quote\n",
                ),
                ("out/list/rust/outcome", "stopped import\n"),
                ("out/list/rust/files.txt", "3 files\n"),
            ],
            &["via/"],
        );
        // The committed error is what import does now, so the files of the
        // hypercases past it are orphans, in a normal run as in the update.
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[&format!("{orphan}has a committed error, out/import/error.txt, which a normal run reads.\nIf the hypercase should run, fix the morphism or the input. If not, delete the file by hand; FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves it in place.")],
        );

        s.edit(
            NAMES,
            "a product beside the error",
            insert("via/import/rust/inputs/x", "a tree named inputs\n", "out/"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "via/import/inputs/x is recorded, and import has no product for the input in this run.\nIf it should make one, fix import or the input. If not, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which removes it, and read the diff before committing.",
                orphan,
            ],
        );
        let r = s.update("chain", &[]);
        s.fails(&r, &[orphan]);
        s.has_sections(NAMES, &[], &["via/"]);
        s.done();
    });
}

/// A file morphism that returns a decl::InputFault fails its hypercase with the
/// note that the input can't be judged, as a suite's test that writes one does,
/// and the update writes nothing for it: no outcome and no product. The
/// hypercases past it are those past any morphism whose hypercase the update
/// doesn't write: a normal run says the update writes nothing for them, and the
/// update runs none of them. An export whose committed product and outcome are
/// from before the fault keeps them, and a normal run runs the hypercases past
/// the morphism on them. A fault joined with another error is the input's fault
/// as a whole: the note quotes both, and the other error is judged by no flaw.
#[test]
fn test_chain_input_fault() {
    run("TestChainInputFault", || {
        let mut s = sandbox("TestChainInputFault", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let unread = "testdata/export/unread.txtar";
        let about =
            "export/unread: import finds no sheet/ tree in the export, which no flaw states.\n";
        let fault = "import: Imports the export as a script, as its import/ tree says.\nimport says the input can't be judged: import: the export has no sheet/ tree\nFix the input. An update writes nothing for this hypercase.";
        let list = "list: Lists the files of the script's input view, with their bytes.\n";
        let unknown = "out/list/outcome has no golden.\nFIXTURE_UPDATE_GOLDEN=1 cargo test --workspace writes nothing for list: it reruns import, whose committed outcome and product a normal run reads, and it writes nothing for the hypercase of the morphism import, on list's path. Fix what import's hypercase reports.";
        let held_back = "The hypercase of the morphism import, on list's path, has a problem, which that hypercase reports, in the package that owns it. A normal run reads the committed product and outcome of import, so this hypercase runs nothing.\nFix what import's hypercase reports. An update writes nothing for the hypercase of the morphism import, on list's path, nor for this hypercase.";
        s.write(
            unread,
            b"import finds no sheet/ tree in the export, which no flaw states.\n-- in/import/input-fault --\nthe export has no sheet/ tree\n",
            "an export import can't judge",
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                &format!("{about}{fault}"),
                &format!("{about}{list}{unknown}"),
            ],
        );
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &[
                &format!("{about}{fault}"),
                &format!("{about}{list}{held_back}"),
            ],
        );
        s.cat_input(unread);
        let written: Vec<String> = s
            .merged(unread)
            .sections
            .iter()
            .filter(|sec| sec.name.starts_with("out/") || sec.name.starts_with("via/"))
            .map(|sec| sec.name.clone())
            .collect();
        for name in written {
            s.error(format!(
                "{unread} holds {name}, which the update should not write"
            ));
        }

        let joined = "testdata/export/joined.txtar";
        let about_joined = "import finds an unclosed quote and no sheet/ tree in the export, and returns both errors, joined, which no flaw states.\n";
        s.write(
            joined,
            format!("{about_joined}-- in/import/error --\nthe export holds an unclosed quote\n-- in/import/input-fault --\nthe export has no sheet/ tree\n").as_bytes(),
            "an export import errs on and can't judge",
        );
        let joined_fault = format!("export/joined: {about_joined}import: Imports the export as a script, as its import/ tree says.\nimport says the input can't be judged: import: the export holds an unclosed quote\n  the export has no sheet/ tree\nFix the input. An update writes nothing for this hypercase.");
        let r = s.normal("chain", &[]);
        s.fails(&r, &[&joined_fault]);
        let r = s.update("chain", &[]);
        s.fails(&r, &[&joined_fault]);
        s.cat_input(joined);
        let written: Vec<String> = s
            .merged(joined)
            .sections
            .iter()
            .filter(|sec| sec.name.starts_with("out/") || sec.name.starts_with("via/"))
            .map(|sec| sec.name.clone())
            .collect();
        for name in written {
            s.error(format!(
                "{joined} holds {name}, which the update should not write"
            ));
        }

        let about_empty = "export/empty: import makes no file of this export, so its product is empty, and list reads an empty view.\n";
        s.edit(
            EMPTY,
            "import now can't judge empty",
            insert(
                "in/import/input-fault",
                "the export has no sheet/ tree\n",
                "",
            ),
        );
        let before = s.snapshot();
        let r = s.normal("chain", &[]);
        s.fails(&r, &[&format!("{about_empty}{fault}")]);
        s.result(&r, "export/empty/list", Status::Pass);
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &[
                &format!("{about_empty}{fault}"),
                &format!("{about_empty}{list}{held_back}"),
            ],
        );
        s.unchanged(&before);
        s.done();
    });
}

/// A package that uses a file morphism it doesn't own judges the
/// morphism's hypercase under a bare Project, whose verdict an input's fault
/// leaves unwritable, as the owner's is, so its update writes none of the
/// hypercases past the morphism, as the owner's doesn't, even where the input
/// states the flaw the morphism reads.
#[test]
fn test_chain_shared_input_fault() {
    run("TestChainSharedInputFault", || {
        let mut s = sandbox("TestChainSharedInputFault", "chain-shared");
        all_pass(&mut s, &CHAIN_SHARED);
        let about = "export/unread: import finds no sheet/ tree in the export, which states unterminated, the flaw import reads.\n";
        s.write(
            "testdata/export/unread.txtar",
            b"import finds no sheet/ tree in the export, which states unterminated, the flaw import reads.\n-- flaws --\nunterminated\n-- in/import/input-fault --\nthe export has no sheet/ tree\n",
            "an export import can't judge",
        );
        s.write(
            "testdata/hypercase/rust/b/export/unread.hypercase/perturbation/louder/declined",
            b"the export makes no output of evaluate\n",
            "louder declines it",
        );
        let before = s.snapshot();
        let r = s.run("b", "chain-b", true, &[]);
        s.fails(
            &r,
            &[&format!("{about}list: Lists the files of the script's input view, with their bytes.\nThe hypercase of the morphism import, on list's path, has a problem, which that hypercase reports, in the package that owns it.")],
        );
        let r = s.update("chain-a", &[]);
        s.fails(
            &r,
            &[&format!("{about}import: Imports the export as a script, as its import/ tree says.\nimport says the input can't be judged: import: the export has no sheet/ tree")],
        );
        s.unchanged(&before);
        s.done();
    });
}

/// A perturbation that now declines a base has no variant, so import's
/// owner's update removes the variant's product, which a normal run fails,
/// as louder's owner's does its inputs.
#[test]
fn test_chain_declined() {
    run("TestChainDeclined", || {
        let mut s = sandbox("TestChainDeclined", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.edit(
            PRICES,
            "the base makes no output of evaluate, so louder declines it",
            drop_sections("in/import/out/evaluate/"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &["perturbation/louder/via/import/quote/A1 is recorded, and louder declines the base: the export makes no output of evaluate\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which removes it, and read the diff before committing."],
        );
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &["perturbation/louder/out/evaluate/values.txt is recorded, and louder declines the base: the export makes no output of evaluate"],
        );
        s.has_sections(
            PRICES,
            &[(
                "perturbation/louder/rust/out/evaluate/rust/values.txt",
                "A1 3\nB1 6\n",
            )],
            &[
                "perturbation/louder/rust/via/",
                "perturbation/louder/rust/in/",
            ],
        );
        s.done();
    });
}

/// A gap that marks a file morphism's hypercase marks its product with
/// its files. No update writes either; one whose product changed writes the
/// hypercases past it from the new product, which then fail in normal runs until
/// the known gap is resolved. Here import's test fails on names, which has
/// no variant, where a file of the product contains "not an error".
#[test]
fn test_chain_known_gap() {
    run("TestChainKnownGap", || {
        let mut s = sandbox("TestChainKnownGap", "chain");
        let gap_text = "import/rust The importer names a file error.txt. Waits on sheets#9.";
        s.edit(
            NAMES,
            "a gap marks import's hypercase, whose test fails on names",
            |a| {
                insert("gaps", &format!("{gap_text}\n"), "in/")(a);
                insert("in/import/fail-on", "not an error\n", "in/import/out/")(a);
            },
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.has_sections(
            NAMES,
            &[
                (
                    "out/import/rust/failure",
                    "names/error.txt contains not an error\n",
                ),
                ("out/import/rust/outcome", "failed\n"),
            ],
            &[],
        );
        let r = s.normal("chain", &[]);
        s.passes(&r);
        let marked = s.files_of(NAMES);
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.same_files(NAMES, &marked);

        s.edit(
            NAMES,
            "import makes other bytes",
            set("in/import/out/inputs/x", "another tree named inputs\n"),
        );
        let changed = format!(
            "gaps, line 1, marks the hypercase: \"{gap_text}\"\nIts committed files record today's behavior, and the run now produces different ones:\nvia/import/inputs/x differs (-committed +got):\n- a tree named inputs\n+ another tree named inputs\nThe hypercases past import fail in normal runs until the known gap is resolved: an update writes them from what import makes now, and leaves the hypercase's committed outcome and product in place, which a normal run reads.\nIf the gap is closed, remove the line. If the wrong behavior changed shape, delete the hypercase's files and its product, under out/import/ and via/import/."
        );
        let n = s.normal("chain", &[]);
        s.fails(&n, &[&changed]);
        s.result(&n, "export/names/list", Status::Pass);
        let r = s.update("chain", &[]);
        s.fails(&r, &[&changed]);
        s.has_sections(
            NAMES,
            &[
                ("via/import/rust/inputs/x", "a tree named inputs\n"),
                (
                    "out/list/rust/files.txt",
                    "3 files\ninputs/x \"another tree named inputs\\n\"\n",
                ),
            ],
            &[],
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                &changed,
                "out/list/files.txt differs (-golden +got):\n  3 files\n- inputs/x \"another tree named inputs\\n\"\n+ inputs/x \"a tree named inputs\\n\"",
            ],
        );
        s.result(&r, "export/names/list", Status::Fail);

        s.edit(NAMES, "the gap is closed", |a| {
            drop_sections("gaps")(a);
            drop_sections("in/import/fail-on")(a);
        });
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.has_sections(
            NAMES,
            &[
                ("via/import/rust/inputs/x", "another tree named inputs\n"),
                (
                    "out/list/rust/files.txt",
                    "3 files\ninputs/x \"another tree named inputs\\n\"\n",
                ),
                ("out/import/rust/outcome", "passed\n"),
            ],
            &["out/import/rust/failure"],
        );
        let r = s.normal("chain", &[]);
        s.passes(&r);
        s.done();
    });
}

const EMPTY: &str = "testdata/export/empty.txtar";
const GAP_NOTE: &str = "The hypercases past import fail in normal runs until the known gap is resolved: an update writes them from what import makes now, and leaves the hypercase's committed outcome and product in place, which a normal run reads.";

/// Has a gap mark import's hypercase, whose test fails on empty, through
/// its import/errorf.
fn mark_gap(a: &mut Archive) {
    insert(
        "gaps",
        "import/rust The importer misreads quoted fields. Waits on sheets#9.\n",
        "in/",
    )(a);
    insert(
        "in/import/errorf",
        "the importer misreads quoted fields\n",
        "in/import/note",
    )(a);
}

/// Has import err on empty, which says so.
fn import_errs_on_empty(a: &mut Archive) {
    insert("flaws", "unterminated\n", "in/")(a);
    insert(
        "in/import/error",
        "line 1: unclosed quote\n",
        "in/import/errorf",
    )(a);
}

/// The hypercases past a file morphism's known gap part from normal runs
/// whenever the morphism newly has a product or newly has none, as they do
/// when its product changes: an update writes them from what the morphism
/// does now, and a normal run reads what the hypercase commits. empty's product
/// is empty, so only the morphism's error tells the two apart, in either
/// direction. import's test fails on empty either way, through its
/// import/errorf. Go: TestChainKnownGapOutcome, its subtest a product to an
/// error.
#[test]
fn test_chain_known_gap_outcome_a_product_to_an_error() {
    run("TestChainKnownGapOutcome/a_product_to_an_error", || {
        let mut s = sandbox("TestChainKnownGapOutcome/a_product_to_an_error", "chain");
        s.edit(
            EMPTY,
            "a gap marks import's hypercase, whose test fails on empty",
            mark_gap,
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.has_sections(
            EMPTY,
            &[
                (
                    "out/import/rust/failure",
                    "the importer misreads quoted fields\n",
                ),
                ("out/import/rust/outcome", "failed\n"),
                ("out/list/rust/outcome", "passed\n"),
            ],
            &[],
        );
        let r = s.normal("chain", &[]);
        s.passes(&r);
        s.edit(
            EMPTY,
            "import now errs on empty, which says so",
            import_errs_on_empty,
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "out/import/error.txt is new\nout/import/inputs differs (-committed +got):\n+ error.txt",
                GAP_NOTE,
            ],
        );
        let r = s.update("chain", &[]);
        s.fails(&r, &[GAP_NOTE]);
        s.has_sections(
            EMPTY,
            &[
                ("out/import/rust/outcome", "failed\n"),
                ("out/list/rust/outcome", "stopped import\n"),
            ],
            &["out/import/rust/error.txt"],
        );
        let r = s.normal("chain", &[]);
        s.fails(&r, &[GAP_NOTE]);
        s.result(&r, "export/empty/list", Status::Fail);
        s.done();
    });
}

/// TestChainKnownGapOutcome's other direction. Go: TestChainKnownGapOutcome,
/// its subtest an error to a product.
#[test]
fn test_chain_known_gap_outcome_an_error_to_a_product() {
    run("TestChainKnownGapOutcome/an_error_to_a_product", || {
        let mut s = sandbox("TestChainKnownGapOutcome/an_error_to_a_product", "chain");
        s.edit(
            EMPTY,
            "a gap marks import's hypercase, whose test fails on empty, on which import errs, as it says",
            |a| {
                mark_gap(a);
                import_errs_on_empty(a);
            },
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.has_sections(
            EMPTY,
            &[
                (
                    "out/import/rust/error.txt",
                    "import: line 1: unclosed quote\n",
                ),
                ("out/import/rust/outcome", "failed\n"),
                ("out/list/rust/outcome", "stopped import\n"),
            ],
            &[],
        );
        let r = s.normal("chain", &[]);
        s.passes(&r);
        s.edit(
            EMPTY,
            "import makes an empty product of empty again, which says nothing",
            |a| {
                drop_sections("flaws")(a);
                a.sections.retain(|sec| sec.name != "in/import/error");
            },
        );
        let r = s.normal("chain", &[]);
        s.fails(&r, &[GAP_NOTE]);
        let r = s.update("chain", &[]);
        s.fails(&r, &[GAP_NOTE]);
        s.has_sections(
            EMPTY,
            &[
                (
                    "out/import/rust/error.txt",
                    "import: line 1: unclosed quote\n",
                ),
                ("out/import/rust/outcome", "failed\n"),
                ("out/list/rust/outcome", "passed\n"),
            ],
            &[],
        );
        let r = s.normal("chain", &[]);
        s.fails(&r, &[GAP_NOTE]);
        s.result(&r, "export/empty/list", Status::Fail);
        s.done();
    });
}

const QUOTED: &str = "testdata/export/quoted.txtar";

/// Past a file morphism, RenderError receives the morphism's product as
/// the view: the one it makes in an update, and the one committed in a
/// normal run.
#[test]
fn test_chain_render_error() {
    run("TestChainRenderError", || {
        let mut s = sandbox("TestChainRenderError", "chain-render");
        let r = s.update("chain-render", &[]);
        s.passes(&r);
        s.has_sections(
            QUOTED,
            &[(
                "out/resolve/rust/error.txt",
                "rendered: A1 -> A1: cycle\n  quote: the product's text\n",
            )],
            &[],
        );
        let r = s.normal("chain-render", &[]);
        s.passes(&r);
        s.edit(
            QUOTED,
            "the committed product's text differs",
            set("via/import/rust/quote/text", "the committed text\n"),
        );
        let r = s.normal("chain-render", &[]);
        s.fails(
            &r,
            &["out/resolve/error.txt differs (-golden +got):\nrendered: A1 -> A1: cycle\n-   quote: the product's text\n+   quote: the committed text"],
        );
        s.done();
    });
}

/// An update writes the hypercases past a file morphism only when it writes the
/// morphism's hypercase, since a normal run reads what that hypercase commits. Here
/// import now errs on quoted, and the renderer panics on its error, so no
/// update writes import's hypercase, and its committed product and outcome stay:
/// the hypercases past it run nothing, and the update writes nothing for them.
#[test]
fn test_chain_held_back() {
    run("TestChainHeldBack", || {
        let mut s = sandbox("TestChainHeldBack", "chain-render");
        let r = s.update("chain-render", &[]);
        s.passes(&r);
        s.edit(
            QUOTED,
            "import now errs on quoted, which says so, and the renderer panics on its error",
            |a| {
                set("flaws", "circular\nunterminated\n")(a);
                insert("in/import/error", "line 1: unclosed quote\n", "in/quote/")(a);
                insert("in/render/panic", "the renderer panicked\n", "via/")(a);
            },
        );
        let before = s.snapshot();
        let u = s.update("chain-render", &[]);
        s.fails(
            &u,
            &["The project's RenderError panicked on import's error: the renderer panicked\nFix RenderError. An update writes nothing for this hypercase."],
        );
        for test in ["evaluate", "parse", "resolve"] {
            s.fails(
                &u,
                &[&format!("The hypercase of the morphism import, on {test}'s path, has a problem, which that hypercase reports, in the package that owns it. A normal run reads the committed product and outcome of import, so this hypercase runs nothing.\nFix what import's hypercase reports.")],
            );
        }
        s.unchanged(&before);
        s.done();
    });
}

/// A file morphism's known gap whose run differs, and that an update
/// couldn't write even with no gap, keeps the update from writing the
/// hypercases past it, so it doesn't say an update writes them.
#[test]
fn test_chain_known_gap_unwritable() {
    run("TestChainKnownGapUnwritable", || {
        let mut s = sandbox("TestChainKnownGapUnwritable", "chain-render");
        let r = s.update("chain-render", &[]);
        s.passes(&r);
        s.edit(
            QUOTED,
            "a gap marks import's hypercase, import now errs on quoted, and the renderer panics on its error",
            |a| {
                insert(
                    "gaps",
                    "import/rust The importer reads quoted fields. Waits on sheets#9.\n",
                    "in/",
                )(a);
                insert("in/import/error", "line 1: unclosed quote\n", "in/quote/")(a);
                insert("in/render/panic", "the renderer panicked\n", "via/")(a);
            },
        );
        let before = s.snapshot();
        let u = s.update("chain-render", &[]);
        s.fails(
            &u,
            &[
                "via/import/resolve/error is no longer produced\nFix the problems above. An update writes nothing for this hypercase, as a gap marks it while it has committed files.",
                "The hypercase of the morphism import, on parse's path",
            ],
        );
        s.lacks(&u, &["The hypercases past import fail in normal runs"]);
        s.unchanged(&before);
        s.done();
    });
}

/// From a corpus type, a path through a file morphism counts, so a second
/// path to a type a test consumes fails the run before any hypercase runs.
#[test]
fn test_chain_two_paths() {
    run("TestChainTwoPaths", || {
        let mut s = sandbox("TestChainTwoPaths", "chain");
        let r = s.normal("chain-two-paths", &[]);
        s.fails(
            &r,
            &[
                &format!("from the corpus type {EXPORT_TYPE}, of testdata/export/, {PARSED_TYPE}, which the suite format consumes, is reached by 2 paths:\n  {EXPORT_TYPE} → import → {SCRIPT_TYPE} → parse → {PARSED_TYPE}\n  {EXPORT_TYPE} → import-parse → {PARSED_TYPE}"),
                "No test runs until each type a test consumes is reached by one path.",
            ],
        );
        s.none_below(&r, "", Status::Pass);
        s.none_below(&r, "export", Status::Fail);
        s.done();
    });
}

/// A product no harness directory can keep fails the morphism's hypercase,
/// naming the file. A normal run's hypercases past the morphism read the
/// committed product still; an update writes nothing for the morphism, nor
/// for the hypercases past it, which fail.
#[test]
fn test_chain_product_problems() {
    run("TestChainProductProblems", || {
        let mut s = sandbox("TestChainProductProblems", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let clean = s.files_of(NAMES);
        for (why, section, want) in [
            (
                "an undeclared file",
                "in/import/out/stray/x",
                "via/import/stray/x is not declared.\nDeclare it in import's Product, with a description, or fix import's jenny. An update writes nothing for this hypercase.",
            ),
            (
                "a file in the tree params",
                "in/import/out/params/x",
                "via/import/params/x: the tree name params is reserved in every input view, a product's included.\nFix import's jenny: what it makes is its product's input view, with the trees as its top-level directories. An update writes nothing for this hypercase.",
            ),
            (
                "a file outside any tree",
                "in/import/out/x",
                "via/import/x: a product's file belongs in a tree, as via/import/<tree>/<file>.\nFix import's jenny",
            ),
            (
                "a file below a file",
                "in/import/nest/quote/x",
                "via/import/quote/x: it is also the directory of via/import/quote/x/below.\nFix import's jenny",
            ),
        ] {
            s.edit(
                NAMES,
                &format!("import makes {why}"),
                insert(section, "x\n", "via/"),
            );
            let n = s.normal("chain", &[]);
            s.fails(&n, &[want]);
            s.result(&n, "export/names/import", Status::Fail);
            s.result(&n, "export/names/list", Status::Pass);
            let before = s.snapshot();
            let r = s.update("chain", &[]);
            s.fails(&r, &[want, LIST_HELD_BACK]);
            s.unchanged(&before);
            s.restore(NAMES, &clean, "restore it");
        }
        s.done();
    });
}

/// An update writes a product file whose name ends in a space, and a
/// normal run passes then. It refuses one with a newline in its name, which
/// no packed file can have as a member's name, naming the file quoted, and
/// writes nothing for import's hypercase, nor for the hypercases past it.
#[test]
fn test_chain_product_odd_names() {
    run("TestChainProductOddNames", || {
        let mut s = sandbox("TestChainProductOddNames", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let clean = s.files_of(NAMES);
        s.edit(
            NAMES,
            "import makes a name with a space after it",
            insert("in/import/space/quote/x", "x\n", "via/"),
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.bytes_are(
            &format!("{}export/names.hypercase/via/import/quote/x ", rust_harness(".")),
            "x\n",
        );
        let r = s.normal("chain", &[]);
        s.passes(&r);
        s.restore(NAMES, &clean, "restore it");
        s.edit(
            NAMES,
            "import makes a name with a newline",
            insert("in/import/newline/quote/x", "x\n", "via/"),
        );
        let before = s.snapshot();
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &[
                r#""via/import/quote/x\nx": a packed file can't have a member of that name: it has a newline, which would end the member's header.
Fix import's jenny"#,
                LIST_HELD_BACK,
            ],
        );
        s.unchanged(&before);
        s.done();
    });
}

/// How an update fails names' list, which it holds back when it writes
/// nothing for import's hypercase. Go: listHeldBack.
const LIST_HELD_BACK: &str = "export/names: import makes files named as a hypercase's own files are, which list reads.\nlist: Lists the files of the script's input view, with their bytes.\nThe hypercase of the morphism import, on list's path, has a problem, which that hypercase reports, in the package that owns it. A normal run reads the committed product and outcome of import, so this hypercase runs nothing.\nFix what import's hypercase reports.";

/// A file morphism's jenny faults where its own check fails, as on two
/// files at one path, or at paths that differ only by case, and where the
/// Run returns files jenny refuses, as a tree that fails to render. A fault
/// fails the morphism's hypercase whatever its test decides, and an update
/// writes nothing for the hypercase, nor for the hypercases past it. An error the
/// generator returns is no fault: it means only that the input has no
/// product, and the test judges it.
#[test]
fn test_chain_jenny_faults() {
    run("TestChainJennyFaults", || {
        let mut s = sandbox("TestChainJennyFaults", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let clean = s.files_of(NAMES);
        let check = "jenny's own check import failed on the input:\n  multiple files at path quote/x from jennies: 'import', 'import'\nFix the jenny pipeline. An update writes nothing for this hypercase.";
        // errs: jenny returns an error, which names states.
        for (why, section, errs, want) in [
            (
                "two files at one path",
                "in/import/dup/quote/x",
                true,
                check,
            ),
            (
                "two files whose paths differ only by case",
                "in/import/case/quote/x",
                true,
                check,
            ),
            (
                "a tree that fails to render",
                "in/import/render/quote/x",
                false,
                "import's Run returned files that jenny refuses:\n  rendering quote/x from \"import\" failed: the tree won't render\nFix import's jenny pipeline. An update writes nothing for this hypercase.",
            ),
        ] {
            s.edit(NAMES, &format!("import makes {why}"), |a| {
                if errs {
                    insert("flaws", "unterminated\n", "in/")(a);
                }
                insert(section, "the generator's error\n", "via/")(a);
            });
            let n = s.normal("chain", &[]);
            s.fails(&n, &[want]);
            s.result(&n, "export/names/import", Status::Fail);
            s.lacks(&n, &["import failed:"]);
            s.result(&n, "export/names/list", Status::Pass);
            let before = s.snapshot();
            let r = s.update("chain", &[]);
            s.fails(&r, &[want, LIST_HELD_BACK]);
            s.unchanged(&before);
            s.restore(NAMES, &clean, "restore it");
        }
        // Errors the generator returns, joined, are the input's having no
        // product, which import's test expects where the input states
        // unterminated.
        s.edit(
            NAMES,
            "names states unterminated, and import errs on it with two errors, joined",
            |a| {
                insert("flaws", "unterminated\n", "in/")(a);
                insert("in/import/error", "line 2: unclosed quote\n", "via/")(a);
                insert("in/import/fail", "the generator's error\n", "via/")(a);
            },
        );
        let r = s.update("chain", &[]);
        s.fails(
            &r,
            &["out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has no product for it."],
        );
        s.has_sections(
            NAMES,
            &[
                (
                    "out/import/rust/error.txt",
                    "import: line 2: unclosed quote\nthe generator's error\n",
                ),
                ("out/import/rust/outcome", "passed\n"),
            ],
            &["via/"],
        );
        s.done();
    });
}

/// A file morphism's error is the one its generator returned, through the
/// jenny's own wrapping, so the project's Codes finds it, as Go's errors.As
/// does.
#[test]
fn test_chain_codes_through_jenny() {
    run("TestChainCodesThroughJenny", || {
        let mut s = sandbox("TestChainCodesThroughJenny", "chain");
        let coded = "testdata/export/coded.txtar";
        s.write(
            coded,
            b"import errs on the export with an error that has a code.\n-- flaws --\nunterminated\n-- in/import/coded --\nC101\n",
            "an export import errs on with a *codedError",
        );
        let r = s.update("chain-codes", &[]);
        s.passes(&r);
        s.cat_input(coded);
        s.has_sections(
            coded,
            &[
                ("out/import/rust/outcome", "passed\ncodes C101\n"),
                (
                    "out/import/rust/error.txt",
                    "import: an error with the code C101\n",
                ),
            ],
            &["via/"],
        );
        let r = s.normal("chain-codes", &[]);
        s.passes(&r);

        // Errors joined are one error, and Codes reaches the code through the
        // join.
        let joined = "testdata/export/joined.txtar";
        s.write(
            joined,
            b"import errs on the export with two errors, joined, one with a code.\n-- flaws --\nunterminated\n-- in/import/coded --\nC101\n-- in/import/error --\nline 1: unclosed quote\n",
            "an export import errs on with two errors, joined",
        );
        let r = s.update("chain-codes", &[]);
        s.passes(&r);
        s.has_sections(
            joined,
            &[
                ("out/import/rust/outcome", "passed\ncodes C101\n"),
                (
                    "out/import/rust/error.txt",
                    "import: line 1: unclosed quote\nan error with the code C101\n",
                ),
            ],
            &["via/"],
        );
        let r = s.normal("chain-codes", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A corpus check's Hypercase holds a file morphism's committed product, which
/// it reads when the morphism now makes another.
#[test]
fn test_chain_check() {
    run("TestChainCheck", || {
        let mut s = sandbox("TestChainCheck", "chain");
        let r = s.update("chain-check", &[]);
        s.passes(&r);
        let findings = "testdata/hypercase/rust/_top/checks/products.txt";
        s.cat(findings);
        let committed = s.read(findings);
        let text = String::from_utf8_lossy(&committed).into_owned();
        let import = rust_test("import");
        for want in [
            format!("export/prices {import} evaluate/out/values.txt \"a1 3\\nb1 6\\n\"\n"),
            format!(
                "export/prices/variant/doubled {import} evaluate/out/values.txt \"a1 6\\nb1 12\\n\"\n"
            ),
            format!(
                "export/prices/{} {import} quote/B1 \"=A1*2\\n\"\n",
                InputId::perturbation("louder", LANG.rust)
            ),
            format!("export/names {import} names/outcome \"not an outcome\\n\"\n"),
        ] {
            if !text.contains(&want) {
                s.error(format!("the findings lack {want:?}:\n{text}"));
            }
        }
        if text.contains(&format!(" {} ", rust_test("list")))
            || text.contains(&format!(" {} ", rust_test("parse")))
        {
            s.error(format!(
                "a test that isn't a file morphism has a product:\n{text}"
            ));
        }
        s.edit(
            PRICES,
            "import makes other values",
            set("in/import/out/evaluate/out/values.txt", "a1 4\nb1 8\n"),
        );
        let r = s.normal("chain-check", &[]);
        s.fails(&r, &[]);
        s.result(&r, "export/prices/import", Status::Fail);
        s.result(&r, "checks/products", Status::Pass);
        s.same(findings, &committed);
        s.done();
    });
}

/// A path: the corpus it runs from, and the morphisms on it, nearest
/// first.
fn path(corpus: &str, morphisms: &[&str]) -> registry::Path {
    registry::Path {
        corpus: corpus.to_owned(),
        morphisms: morphisms.iter().map(|l| l.to_string()).collect(),
    }
}

/// A hypercase's path runs through a file morphism whose product is another
/// corpus type, on to the hypercase's own corpus type: an export's hypercase of
/// evaluate is built through resolve, parse and import, and a script's, of
/// the type import makes, through resolve and parse. Past two file
/// morphisms, the path runs through both. The registry records each path,
/// and a check reads it there. Go: TestChainCheckPaths, one subtest.
fn chain_check_paths(
    name: &str,
    fixture: &str,
    registration: &str,
    findings: &str,
    paths: &[(&str, Vec<registry::Path>)],
) {
    let mut s = sandbox(&format!("TestChainCheckPaths/{name}"), fixture);
    let r = s.update(registration, &[]);
    s.passes(&r);
    let r = s.normal(registration, &[]);
    s.passes(&r);
    let file = "testdata/hypercase/rust/_top/checks/paths.txt";
    s.cat(file);
    let got = String::from_utf8_lossy(&s.read(file)).into_owned();
    if got != findings {
        s.error(format!("the hypercases' paths are\n{got}\nwant\n{findings}"));
    }
    s.want_paths("testdata/hypercase/rust/_top/registry.json", paths);
    s.done();
}

#[test]
fn test_chain_check_paths_through_import() {
    run("TestChainCheckPaths/through_import", || {
        chain_check_paths(
            "through_import",
            "chain",
            "chain-paths",
            "export evaluate/rust: through resolve/rust, parse/rust, import/rust\nexport import/rust: through no morphism\nexport list/rust: through import/rust\nexport parse/rust: through import/rust\nexport resolve/rust: through parse/rust, import/rust\nscript evaluate/rust: through resolve/rust, parse/rust\nscript list/rust: through no morphism\nscript parse/rust: through no morphism\nscript resolve/rust: through parse/rust\n",
            &[
                (
                    "suite evaluate",
                    vec![
                        path("export", &["resolve", "parse", "import"]),
                        path("script", &["resolve", "parse"]),
                    ],
                ),
                (
                    "suite list",
                    vec![path("export", &["import"]), path("script", &[])],
                ),
                ("morphism import", vec![path("export", &[])]),
                (
                    "morphism resolve",
                    vec![
                        path("export", &["parse", "import"]),
                        path("script", &["parse"]),
                    ],
                ),
            ],
        );
    });
}

#[test]
fn test_chain_check_paths_through_export_and_import() {
    run("TestChainCheckPaths/through_export_and_import", || {
        chain_check_paths(
            "through_export_and_import",
            "chain-twice",
            "chain-twice-paths",
            "grid export/rust: through no morphism\ngrid import/rust: through export/rust\ngrid list/rust: through import/rust, export/rust\n",
            &[
                (
                    "suite list",
                    vec![
                        path("export", &["import"]),
                        path("grid", &["import", "export"]),
                        path("script", &[]),
                    ],
                ),
                (
                    "morphism import",
                    vec![path("export", &[]), path("grid", &["export"])],
                ),
            ],
        );
    });
}

/// A child run of the update, as a ChildRun.
const fn child(pkg: &'static str, registration: &'static str) -> ChildRun<'static> {
    ChildRun {
        pkg,
        registration,
        update: true,
    }
}

/// Checks each run passes.
fn all_pass(s: &mut Sandbox, runs: &[ChildRun<'_>]) {
    for r in s.parallel(runs) {
        s.passes(&r);
    }
}

/// Writes the registry at `reg`, parsed from `clean` and changed, as JSON
/// in the order the change leaves, as an edit by hand. Go:
/// TestChainSharedCheckPaths's edit, whose json.MarshalIndent is
/// [`registry::Registry::marshal_indent`].
fn edit_by_hand(
    s: &mut Sandbox,
    reg: &str,
    clean: &[u8],
    why: &str,
    change: impl FnOnce(&mut registry::Registry),
) {
    let mut g = registry::parse(clean).unwrap_or_else(|e| panic!("{e}"));
    change(&mut g);
    let mut data = g.marshal_indent();
    data.push(b'\n');
    s.write(reg, &data, why);
}

/// The suite evaluate of a registry.
fn evaluate_of(g: &mut registry::Registry) -> &mut registry::Suite {
    g.suites
        .iter_mut()
        .find(|c| c.name == "evaluate")
        .expect("the registry records evaluate")
}

/// The morphism of a registry by its name.
fn morphism_of<'g>(g: &'g mut registry::Registry, name: &str) -> &'g mut registry::Morphism {
    g.morphisms
        .iter_mut()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("the registry records no morphism {name}"))
}

/// A check reads the path of each test over the corpus root from the
/// registry of the package that owns it, so a hypercase of a test that another
/// package runs through morphisms it only uses carries the path that
/// package's registry records. A registry entry that doesn't give one path
/// from each corpus its test runs over, in the order of its corpora, can't
/// be read, and so can't one whose path names a morphism the registry
/// doesn't list, or the test itself, whether the test is the package's or a
/// morphism it uses, and so can't one whose inputs, for an output, name no
/// statement of Inputs, or one registration refuses there, or one that
/// lists a corpus check twice, or gives no list of them: a normal run
/// refuses the registry, so no check reads hypercases, and the root-package
/// check doesn't run. An update fails on the registry not at all: it logs
/// it, and the check skips, and writes no findings. Each hand edit is
/// written as the JSON it makes, not by marshal, which would sort the
/// paths.
#[test]
fn test_chain_shared_check_paths() {
    run("TestChainSharedCheckPaths", || {
        let mut s = sandbox("TestChainSharedCheckPaths", "chain-shared");
        let r = s.update("chain-a-paths", &[]);
        s.passes(&r);
        let r = s.run("b", "chain-b", true, &[]);
        s.passes(&r);
        let r = s.normal("chain-a-paths", &[]);
        s.passes(&r);
        let r = s.run("b", "chain-b", false, &[]);
        s.passes(&r);
        let (findings, reg) = (
            "testdata/hypercase/rust/_top/checks/paths.txt",
            "testdata/hypercase/rust/b/registry.json",
        );
        s.cat(findings);
        let want = "export evaluate/rust: through resolve/rust, parse/rust, import/rust\nexport import/rust: through no morphism\nexport list/rust: through import/rust\nexport parse/rust: through import/rust\nexport resolve/rust: through parse/rust, import/rust\n";
        let got = String::from_utf8_lossy(&s.read(findings)).into_owned();
        if got != want {
            s.error(format!("the hypercases' paths are\n{got}\nwant\n{want}"));
        }
        s.want_paths(
            reg,
            &[
                (
                    "suite evaluate",
                    vec![
                        path("export", &["resolve", "parse", "import"]),
                        path("script", &["resolve", "parse"]),
                    ],
                ),
                (
                    "morphism resolve",
                    vec![
                        path("export", &["parse", "import"]),
                        path("script", &["parse"]),
                    ],
                ),
            ],
        );

        let clean = s.read(reg);
        // refused checks that the root package's normal run refuses b's
        // registry, for why, so the corpus check reads no hypercases, and that the
        // findings stay as they were.
        let refused = |s: &mut Sandbox, why: &str| {
            let r = s.normal("chain-a-paths", &[]);
            s.fails(
                &r,
                &[
                    &format!("testdata/hypercase/rust/b/registry.json can't be read: {why}.\nRun the update of the rust package in b to write it."),
                    &refused_check("paths"),
                ],
            );
            s.same(findings, want.as_bytes());
        };
        let evaluate_runs = "the suite evaluate runs over testdata/export/ and testdata/script/, and has paths from ";
        let rule = ", where a registry gives each test one path from each corpus it runs over, in the same order";
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "drop evaluate's path from export from b's registry, by hand",
            |g| {
                evaluate_of(g).paths.remove(0);
            },
        );
        refused(&mut s, &format!("{evaluate_runs}testdata/script/{rule}"));
        let up = s.update("chain-a-paths", &[]);
        s.passes(&up);
        s.contains(
            &up,
            &[
                &update_refusal(&[&format!(
                    "testdata/hypercase/rust/b/registry.json: {evaluate_runs}testdata/script/{rule}"
                )]),
                &skipped_check("paths"),
            ],
        );
        s.same(findings, want.as_bytes());
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "give evaluate a second path from script in b's registry, by hand",
            |g| evaluate_of(g).paths[0].corpus = "script".to_owned(),
        );
        refused(
            &mut s,
            &format!("{evaluate_runs}testdata/script/ and testdata/script/{rule}"),
        );
        // Go's nil paths are written null, and these, a Vec's, are written []:
        // the registry reads either as no paths.
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "give evaluate no paths in b's registry, by hand",
            |g| evaluate_of(g).paths = Vec::new(),
        );
        refused(&mut s, &format!("{evaluate_runs}none{rule}"));
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "list evaluate's paths in the other order from its corpora in b's registry, by hand",
            |g| evaluate_of(g).paths.reverse(),
        );
        refused(
            &mut s,
            &format!("{evaluate_runs}testdata/script/ and testdata/export/{rule}"),
        );
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "give evaluate a third path, from script, after its two in b's registry, by hand",
            |g| {
                let c = evaluate_of(g);
                let second = c.paths[1].clone();
                c.paths.push(second);
            },
        );
        refused(
            &mut s,
            &format!(
                "{evaluate_runs}testdata/export/, testdata/script/ and testdata/script/{rule}"
            ),
        );
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "name a morphism b's registry doesn't list on evaluate's path from export, by hand",
            |g| evaluate_of(g).paths[0].morphisms = vec!["resolve".to_owned(), "nosuch".to_owned()],
        );
        refused(
            &mut s,
            "the suite evaluate's path from testdata/export/ names nosuch, and the registry lists no morphism of that name, where every morphism on a test's path is one its package registers",
        );
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "record evaluate's values.txt with inputs no declaration states in b's registry, by hand",
            |g| {
                let c = evaluate_of(g);
                let o = c
                    .outputs
                    .iter_mut()
                    .find(|o| o.pattern == "values.txt")
                    .expect("evaluate declares values.txt");
                o.inputs = "lines".to_owned();
            },
        );
        refused(
            &mut s,
            "the suite evaluate declares the output values.txt with inputs \"lines\", where a registry records \"func\", \"positions\", \"all\" or \"none\"",
        );
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "list the corpus check codes twice in b's registry, by hand",
            |g| {
                let codes = registry::Check {
                    name: "codes".to_owned(),
                    description: "Lists the codes.".to_owned(),
                    ..registry::Check::default()
                };
                g.checks
                    .get_or_insert_with(Vec::new)
                    .extend([codes.clone(), codes]);
            },
        );
        refused(
            &mut s,
            "the registry lists the corpus check codes twice, where each corpus check a package registers has a name of its own",
        );
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "give b's registry no list of corpus checks, by hand",
            |g| g.checks = None,
        );
        refused(
            &mut s,
            "the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none",
        );

        // The morphisms b uses are held to the same rules as its tests.
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "drop the paths from export of the morphisms b uses, parse and resolve, from b's registry, by hand",
            |g| {
                for l in &mut g.morphisms {
                    if l.name == "parse" || l.name == "resolve" {
                        l.paths.retain(|p| p.corpus != "export");
                    }
                }
            },
        );
        refused(
            &mut s,
            &format!(
                "the morphism parse runs over testdata/export/ and testdata/script/, and has paths from testdata/script/{rule}"
            ),
        );
        edit_by_hand(
            &mut s,
            reg,
            &clean,
            "name resolve on its own path from script in b's registry, by hand",
            |g| morphism_of(g, "resolve").paths[1].morphisms = vec!["resolve".to_owned()],
        );
        refused(
            &mut s,
            "the morphism resolve's path from testdata/script/ names the morphism itself, where a test's path names the morphisms before it",
        );
        s.same(findings, want.as_bytes());
        s.write(reg, &clean, "restore it");
        let r = s.normal("chain-a-paths", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A package that uses a morphism reaches it from each corpus by the path
/// the morphism's owner records. Here . owns parse and resolve over script
/// alone, and ./b, which uses them, reaches them from export too, through
/// import, which it owns. No package writes the hypercases of parse and resolve
/// that ./b's hypercases of export are built through, as the paths check finds,
/// and the root-package check fails once for each morphism. Applying the
/// first way each failure states, . running the morphism over export by
/// ./b's path, makes every run pass: . registers export's corpus type and
/// uses import. A registry edited by hand back to the conflict brings the
/// failures back, and the update, which they name where a registry is
/// stale, ends them.
#[test]
fn test_chain_root_check_used_path() {
    run("TestChainRootCheckUsedPath", || {
        let mut s = sandbox("TestChainRootCheckUsedPath", "chain-shared");
        let r = s.run("b", "used-fewer-b", true, &[]);
        s.passes(&r);
        let r = s.update("used-fewer-a", &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/checks/paths.txt");
        let failures = [
            "the morphism parse/rust is used by ./b on the path testdata/export/ → import → parse, and ., which owns it, doesn't run it over testdata/export/, so no package writes its hypercases of that corpus's inputs, which ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either . runs parse over testdata/export/ by that path, or ./b doesn't reach parse from testdata/export/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.",
            "the morphism resolve/rust is used by ./b on the path testdata/export/ → import → parse → resolve, and ., which owns it, doesn't run it over testdata/export/, so no package writes its hypercases of that corpus's inputs, which ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either . runs resolve over testdata/export/ by that path, or ./b doesn't reach resolve from testdata/export/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.",
        ];
        let r = s.normal("used-fewer-a", &[]);
        s.fails(&r, &failures);
        let n = r.count(" is used by ");
        if n != failures.len() {
            s.error(format!(
                "the root-package check fails {n} times on morphisms used otherwise than their owner reaches them, and should fail {} times",
                failures.len()
            ));
        }
        let r = s.run("b", "used-fewer-b", false, &[]);
        s.passes(&r);

        // . registers export and uses import, so it runs parse and resolve over
        // export by ./b's path.
        let r = s.update("used-fewer-a-fixed", &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/checks/paths.txt");
        let r = s.normal("used-fewer-a-fixed", &[]);
        s.passes(&r);
        let r = s.run("b", "used-fewer-b", false, &[]);
        s.passes(&r);

        // .'s registry, edited by hand so that . runs parse and resolve over
        // script alone, though it registers what it takes to reach them from
        // export as ./b does: the failures are back, and the update ends them.
        let clean = s.read("testdata/hypercase/rust/_top/registry.json");
        let mut g = registry::parse(&clean).unwrap_or_else(|e| panic!("{e}"));
        for l in &mut g.morphisms {
            if l.name == "parse" || l.name == "resolve" {
                l.corpora.retain(|c| c != "export");
                l.paths.retain(|p| p.corpus != "export");
            }
        }
        s.write(
            "testdata/hypercase/rust/_top/registry.json",
            &g.marshal(),
            "drop export from the corpora and paths of parse and resolve in .'s registry, by hand",
        );
        let r = s.normal("used-fewer-a-fixed", &[]);
        s.fails(&r, &failures);
        let r = s.update("used-fewer-a-fixed", &[]);
        s.passes(&r);
        s.same("testdata/hypercase/rust/_top/registry.json", &clean);
        let r = s.normal("used-fewer-a-fixed", &[]);
        s.passes(&r);
        let r = s.run("b", "used-fewer-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// ./b uses parse and resolve, which . owns over script alone, and reaches
/// them from export through import, which no package owns. The root-package
/// check fails over import, which no package owns, and over parse and
/// resolve, from export; import, with no owner, has no path to compare with
/// ./b's. Where . registers export and owns import, it runs parse and
/// resolve over export by ./b's path, which ends every failure.
#[test]
fn test_chain_root_check_used_unowned() {
    run("TestChainRootCheckUsedUnowned", || {
        let mut s = sandbox("TestChainRootCheckUsedUnowned", "chain-shared");
        let r = s.run("b", "used-unowned-b", true, &[]);
        s.passes(&r);
        let r = s.update("used-fewer-a", &[]);
        s.passes(&r);
        let r = s.normal("used-fewer-a", &[]);
        s.fails(
            &r,
            &[
                "the morphism import/rust is used by ./b, and no package owns it, so its error is recorded nowhere.",
                "the morphism parse/rust is used by ./b on the path testdata/export/ → import → parse, and ., which owns it, doesn't run it over testdata/export/, so no package writes its hypercases of that corpus's inputs, which ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either . runs parse over testdata/export/ by that path, or ./b doesn't reach parse from testdata/export/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.",
                "the morphism resolve/rust is used by ./b on the path testdata/export/ → import → parse → resolve, and ., which owns it, doesn't run it over testdata/export/, so no package writes its hypercases of that corpus's inputs, which ./b's hypercases past it are built through.\nA package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either . runs resolve over testdata/export/ by that path, or ./b doesn't reach resolve from testdata/export/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.",
            ],
        );
        let n = r.count(" is used by ");
        if n != 3 {
            s.error(format!("the root-package check fails {n} times on used morphisms, and should fail 3 times: once for import, and once for each of parse and resolve"));
        }

        // . registers export and owns import.
        let r = s.update("used-unowned-a-fixed", &[]);
        s.passes(&r);
        let r = s.run("b", "used-unowned-b", true, &[]);
        s.passes(&r);
        let r = s.normal("used-unowned-a-fixed", &[]);
        s.passes(&r);
        let r = s.run("b", "used-unowned-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// ./b's tests are removed, and its registry, edited by hand, gives its
/// morphisms no paths, so it can't be read. A normal run refuses it as a
/// registry in a package with no tests/*.rs file, which it tells before it
/// parses the registry, and says to delete it, and the root package's
/// corpus check reads no hypercases. An update fails on it not at all, twice:
/// it logs it, and the corpus check skips. Once the registry is deleted,
/// the run fails on ./b's harness directory, which has no registry then,
/// and once it is deleted too, every run passes. Where the package has
/// tests, the refusal gives the parse's failure and says to run the
/// update, as TestChainSharedCheckPaths shows.
#[test]
fn test_update_unreadable_untested() {
    run("TestUpdateUnreadableUntested", || {
        let mut s = sandbox("TestUpdateUnreadableUntested", "shared-ladder");
        let r = s.run("b", "ladder-b-shared-producer", true, &[]);
        s.passes(&r);
        let r = s.update("ladder-a-paths", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-paths", &[]);
        s.passes(&r);
        s.remove(
            &format!("b/{PACKAGE_TEST_PATH}"),
            "remove b's tests, and leave its registry",
        );
        let mut g = registry::parse(&s.read("testdata/hypercase/rust/b/registry.json"))
            .unwrap_or_else(|e| panic!("{e}"));
        for l in &mut g.morphisms {
            l.paths = Vec::new();
        }
        s.write(
            "testdata/hypercase/rust/b/registry.json",
            &g.marshal(),
            "drop the paths of b's morphisms, by hand",
        );
        let (refused, check) = (
            untested_refusal("testdata/hypercase/rust/b/registry.json"),
            refused_check("paths"),
        );
        let r = s.normal("ladder-a-paths", &[]);
        s.fails(&r, &[&refused, &check]);
        s.lacks(&r, &["has paths from none"]);
        for _ in 0..2 {
            let up = s.update("ladder-a-paths", &[]);
            s.passes(&up);
            s.contains(
                &up,
                &[
                    &update_refusal(&[&format!("testdata/hypercase/rust/b/registry.json: {UNTESTED_WHY}")]),
                    &skipped_check("paths"),
                ],
            );
        }
        s.remove_all(
            "testdata/hypercase/rust/b",
            "delete b's harness directory, as the message says",
        );
        let r = s.update("ladder-a-paths", &[]);
        s.passes(&r);
        let r = s.normal("ladder-a-paths", &[]);
        s.passes(&r);
        s.done();
    });
}

/// The update over the whole fixture strip, as cargo test --workspace runs
/// it: both packages at once. Go: strip_test.go's stripModule.
const STRIP_MODULE: [ChildRun<'static>; 2] = [child("", "strip-a"), child("b", "strip-b")];

/// Over the strip fixture, the registries of both packages give parse,
/// which . owns and ./b uses, no path from export, as edited by hand, so
/// neither can be read. The update walks for symbolic links before it
/// writes anything, the package's own registry included, and before a
/// corpus check reads a registry, so with a link in place of
/// testdata/export it refuses the link and leaves both registries as they
/// were. Without the link, the root package's update rewrites its own
/// registry, and logs ./b's, which only ./b's update rewrites, and passes,
/// as its corpus check hypercases skips. After ./b's update it passes too: the
/// root package's update passes whether ./b's runs before it or after, as
/// the workspace's update, which runs them one after another, may order
/// them. Then every run passes.
///
/// Go skips the test where a symbolic link can't be made; this one ends
/// there and passes, as libtest has no skip a test can take once it runs.
#[test]
fn test_update_malformed_paths() {
    run("TestUpdateMalformedPaths", || {
        let mut s = sandbox("TestUpdateMalformedPaths", "strip");
        s.settle(&STRIP_MODULE);
        let (reg_a, reg_b) = (
            "testdata/hypercase/rust/_top/registry.json",
            "testdata/hypercase/rust/b/registry.json",
        );
        let (clean_a, clean_b) = (s.read(reg_a), s.read(reg_b));
        for reg in [reg_a, reg_b] {
            let mut g = registry::parse(&s.read(reg)).unwrap_or_else(|e| panic!("{e}"));
            morphism_of(&mut g, "parse")
                .paths
                .retain(|p| p.corpus != "export");
            s.write(reg, &g.marshal(), "drop parse's path from export, by hand");
        }
        let why = "the morphism parse runs over testdata/export/ and testdata/script/, and has paths from testdata/script/, where a registry gives each test one path from each corpus it runs over, in the same order";
        s.remove(
            "testdata/.hypercase.lock",
            "the lock, which the update takes to write the files of an archive's hypercases",
        );
        let before = s.snapshot();
        if !s.link("testdata/export", "") {
            return;
        }
        let r = s.update("strip-a", &[]);
        s.fails(
            &r,
            &["testdata/ holds no symbolic links: testdata/export is one, so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again."],
        );
        s.unlink("testdata/export");
        s.unchanged(&before);

        let up = s.update("strip-a", &[]);
        s.passes(&up);
        s.contains(
            &up,
            &[
                &update_refusal(&[&format!("{reg_b}: {why}")]),
                &skipped_check("hypercases"),
            ],
        );
        s.same(reg_a, &clean_a);
        let r = s.run("b", "strip-b", true, &[]);
        s.passes(&r);
        s.same(reg_b, &clean_b);
        let r = s.update("strip-a", &[]);
        s.passes(&r);
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// In a package's harness directory, a product, via/<morphism>/, of no
/// file morphism the package owns over the corpus is a stale entry, which
/// the package's run reports by its path from the top, as it does a
/// variant's.
#[test]
fn test_chain_root_check() {
    run("TestChainRootCheck", || {
        let mut s = sandbox("TestChainRootCheck", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.edit(PRICES, "products no file morphism makes", |a| {
            insert("via/nobody/rust/quote/A1", "3\n", "out/")(a);
            insert("via/parse/rust/quote/A1", "3\n", "out/")(a);
            insert(
                "variant/doubled/via/nobody/rust/quote/A1",
                "3\n",
                "variant/doubled/out/",
            )(a);
        });
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/rust/_top/export/prices.hypercase/via/nobody/ is left by an update, and no update of the package writes it any longer: the package owns no file morphism nobody over testdata/export/.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to delete it.",
                "testdata/hypercase/rust/_top/export/prices.hypercase/variant/doubled/via/nobody/ is left by an update, and no update of the package writes it any longer: the package owns no file morphism nobody over testdata/export/.",
                "testdata/hypercase/rust/_top/export/prices.hypercase/via/parse/ is left by an update, and no update of the package writes it any longer: the package owns no file morphism parse over testdata/export/.",
            ],
        );
        s.result(&r, "export/prices/import", Status::Pass);
        s.done();
    });
}

/// In a package that doesn't own a perturbation, committed inputs that differ
/// from what the perturbation makes only in a delete line naming a path the
/// base lacks give the input view the perturbation makes, so a hypercase of the
/// variant that fails, fails for its own reason, and the run doesn't put
/// the failure down to the inputs. Here the root package, which doesn't own
/// louder, runs parse on louder's variant, whose committed outcome is
/// stale.
#[test]
fn test_same_view_unowned_perturbation() {
    run("TestSameViewUnownedPerturbation", || {
        let mut s = sandbox("TestSameViewUnownedPerturbation", "chain-shared");
        let r = s.update("chain-a", &[]);
        s.passes(&r);
        let r = s.run("b", "chain-b", true, &[]);
        s.passes(&r);
        s.edit(
            PRICES,
            "louder's committed inputs delete a path the base lacks, and parse's hypercase of louder's variant commits a stale outcome",
            |a| {
                insert(
                    "perturbation/louder/rust/delete",
                    "nothing/here\n",
                    "perturbation/louder/rust/via/",
                )(a);
                set("perturbation/louder/rust/out/parse/rust/outcome", "panicked\n")(a);
            },
        );
        let r = s.normal("chain-a", &[]);
        s.fails(
            &r,
            &["perturbation/louder/out/parse/outcome differs (-golden +got):\n- panicked\n+ passed\nIf the change is intended, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace and read the diff before committing."],
        );
        s.lacks(
            &r,
            &[
                "A hypercase of the variant failed, and the archive's inputs",
                "on another value",
            ],
        );
        s.done();
    });
}

/// The update of chain-shared's two packages, chain-a and chain-b.
const CHAIN_SHARED: [ChildRun<'static>; 2] = [child("", "chain-a"), child("b", "chain-b")];

/// Across packages. The root package owns import, parse and resolve; ./b
/// uses them, and owns evaluate, list and the perturbation louder. A
/// package that only uses a file morphism reads its committed product in a
/// normal run, and doesn't run it; its update runs it, and writes only its
/// own sections. import's owner writes its product in louder's variant, and
/// louder's owner the variant's inputs.
#[test]
fn test_chain_shared() {
    run("TestChainShared", || {
        let mut s = sandbox("TestChainShared", "chain-shared");
        let r = s.update("chain-a", &[]);
        s.passes(&r);
        s.has_sections(
            PRICES,
            &[
                ("via/import/rust/quote/B1", "=A1*2\n"),
                (
                    "perturbation/louder/rust/via/import/rust/evaluate/out/values.txt",
                    "A1 3\n",
                ),
            ],
            &[
                "perturbation/louder/rust/in/",
                "out/evaluate/rust/",
                "out/list/rust/",
                "perturbation/louder/rust/out/list/rust/",
            ],
        );
        let b = s.run("b", "chain-b", true, &[]);
        s.passes(&b);
        s.contains(&b, &["import ran"]);
        s.has_sections(
            PRICES,
            &[
                (
                    "perturbation/louder/rust/in/import/out/evaluate/out/values.txt",
                    "A1 3\n",
                ),
                (
                    "out/list/rust/files.txt",
                    "3 files\nevaluate/out/values.txt \"a1 3\\n\"\nquote/A1 \"3\\n\"\nquote/B1 \"=A1*2\\n\"\n",
                ),
            ],
            &[],
        );
        s.cat_input(PRICES);
        let r = s.normal("chain-a", &[]);
        s.passes(&r);
        let b = s.run("b", "chain-b", false, &[]);
        s.passes(&b);
        s.lacks(&b, &["import ran"]);
        let clean = s.files_of(PRICES);

        // Committed bytes that differ from what import makes fail its owner's
        // test, and b's hypercases read them.
        s.edit(
            PRICES,
            "the committed product differs",
            set("via/import/rust/quote/B1", "=A1*3\n"),
        );
        let r = s.normal("chain-a", &[]);
        s.fails(
            &r,
            &["via/import/quote/B1 differs (-golden +got):\n- =A1*3\n+ =A1*2"],
        );
        let b = s.run("b", "chain-b", false, &[]);
        s.fails(
            &b,
            &[
                "out/list/files.txt differs (-golden +got):",
                "- quote/B1 \"=A1*2\\n\"\n+ quote/B1 \"=A1*3\\n\"",
            ],
        );
        s.lacks(&b, &["import ran"]);
        s.restore(PRICES, &clean, "restore it");

        // b doesn't run import in a normal run, so it can't tell whether
        // import makes a product of prices now, and its advice keeps the
        // files of its hypercases before which the input stops at import's
        // missing outcome.
        s.edit(
            PRICES,
            "import's hypercase has no committed outcome",
            drop_sections("out/import/rust/outcome"),
        );
        let b = s.run("b", "chain-b", false, &[]);
        s.fails(
            &b,
            &["out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has no committed outcome, out/import/outcome, which a normal run reads.\nOnly the package that owns import runs it in a normal run, so this one can't tell what FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace does with list: a normal run reads import's committed outcome and product. Delete nothing by hand before it has run."],
        );
        s.lacks(&b, &["import ran"]);
        s.restore(PRICES, &clean, "restore it");

        // import stops making quote/B1. Its owner's test fails, naming the
        // file, and the workspace's update removes it.
        s.edit(
            PRICES,
            "import no longer makes quote/B1",
            drop_sections("in/import/out/quote/B1"),
        );
        let r = s.normal("chain-a", &[]);
        s.fails(
            &r,
            &["via/import/quote/B1 is a file of import's committed product, which this run of import doesn't make.\nIf it should, fix import's jenny. If not, run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which removes it, and read the diff before committing."],
        );
        let before = s.files_text(PRICES);
        all_pass(&mut s, &CHAIN_SHARED);
        let after = s.files_text(PRICES);
        s.note(&format!(
            "the update's diff:\n{}",
            diff::lines(&before, &after)
        ));
        s.has_sections(
            PRICES,
            &[],
            &[
                "via/import/rust/quote/B1",
                "perturbation/louder/rust/via/import/rust/quote/B1",
            ],
        );
        let r = s.normal("chain-a", &[]);
        s.passes(&r);
        let r = s.run("b", "chain-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// A package that uses a file morphism another package owns needn't
/// register the flaws the morphism reads: the owner checks them, and the
/// user's hypercases past the morphism run.
#[test]
fn test_chain_used_morphism_reads() {
    run("TestChainUsedMorphismReads", || {
        let mut s = sandbox("TestChainUsedMorphismReads", "chain-shared");
        // ./b's update runs first: the paths check of . reads ./b's registry,
        // which ./b's update rewrites.
        let r = s.run("b", "used-unregistered-b", true, &[]);
        s.passes(&r);
        let r = s.update("used-unowned-a-fixed", &[]);
        s.passes(&r);
        let r = s.normal("used-unowned-a-fixed", &[]);
        s.passes(&r);
        let r = s.run("b", "used-unregistered-b", false, &[]);
        s.passes(&r);
        s.result(&r, "export/prices/evaluate", Status::Pass);
        s.done();
    });
}

// TestChainSharedProjects: in an update, a package that only uses a file
// morphism keeps from writing the hypercases past it only on what keeps the
// morphism's hypercase unwritten under any Project: its own Project doesn't
// judge the morphism's hypercase, and the owner's may differ. So what the
// owner's Project alone does to the morphism's hypercase, the using package's
// update can't follow.

/// b's renderer panics on import's error, and import's owner's doesn't: the
/// update writes import's hypercase, and b's hypercases past it. Go:
/// TestChainSharedProjects, its subtest the renderer of the user panics.
#[test]
fn test_chain_shared_projects_the_renderer_of_the_user_panics() {
    run(
        "TestChainSharedProjects/the_renderer_of_the_user_panics",
        || {
            let mut s = sandbox(
                "TestChainSharedProjects/the_renderer_of_the_user_panics",
                "chain-shared",
            );
            s.write(
            QUOTED,
            b"import errs on the export, and projectRender panics on its error.\n-- flaws --\nunterminated\n-- in/import/error --\nline 1: unclosed quote\n-- in/render/panic --\nthe renderer panicked\n",
            "an export import errs on, on whose error projectRender panics",
        );
            all_pass(
                &mut s,
                &[child("", "chain-a"), child("b", "chain-b-render")],
            );
            s.has_sections(
                QUOTED,
                &[
                    ("out/import/rust/outcome", "passed\n"),
                    (
                        "out/import/rust/error.txt",
                        "import: line 1: unclosed quote\n",
                    ),
                    ("out/evaluate/rust/outcome", "stopped import\n"),
                    ("out/list/rust/outcome", "stopped import\n"),
                ],
                &[],
            );
            let r = s.normal("chain-a", &[]);
            s.passes(&r);
            let r = s.run("b", "chain-b-render", false, &[]);
            s.passes(&r);
            s.done();
        },
    );
}

/// import's owner's renderer panics on its error, and b's doesn't: no
/// update writes import's hypercase, which keeps its committed product and no
/// error, and b's update writes its hypercases past import as stopped at it,
/// which b's normal run then contradicts, reading the committed product. Go:
/// TestChainSharedProjects, its subtest the renderer of the owner panics.
#[test]
fn test_chain_shared_projects_the_renderer_of_the_owner_panics() {
    run(
        "TestChainSharedProjects/the_renderer_of_the_owner_panics",
        || {
            let mut s = sandbox(
                "TestChainSharedProjects/the_renderer_of_the_owner_panics",
                "chain-shared",
            );
            let both = [child("", "chain-a-render"), child("b", "chain-b")];
            all_pass(&mut s, &both);
            s.edit(
                PRICES,
                "import now errs on prices, which says so, and projectRender panics on its error",
                |a| {
                    insert("flaws", "unterminated\n", "in/")(a);
                    insert(
                        "in/import/error",
                        "line 1: unclosed quote\n",
                        "in/import/out/",
                    )(a);
                    insert("in/render/panic", "the renderer panicked\n", "via/")(a);
                },
            );
            let r = s.update("chain-a-render", &[]);
            s.fails(
            &r,
            &[
                "The project's RenderError panicked on import's error: the renderer panicked\nFix RenderError. An update writes nothing for this hypercase.",
                "The hypercase of the morphism import, on parse's path",
            ],
        );
            let r = s.run("b", "chain-b", true, &[]);
            s.fails(
            &r,
            &["out/list/files.txt is recorded, and the input stopped at import, on list's path, where the morphism has no product for it."],
        );
            s.has_sections(
                PRICES,
                &[
                    ("out/import/rust/outcome", "passed\n"),
                    ("out/evaluate/rust/outcome", "stopped import\n"),
                    ("out/list/rust/outcome", "stopped import\n"),
                ],
                &[],
            );
            let r = s.run("b", "chain-b", false, &[]);
            s.fails(
                &r,
                &["out/list/outcome differs (-golden +got):\n- stopped import\n+ passed"],
            );

            // Once the owner's update writes import's hypercase, b's normal run reads
            // its error, and passes.
            s.edit(
                PRICES,
                "projectRender no longer panics, and the hypercases' orphans are deleted by hand",
                |a| {
                    drop_sections("in/render/panic")(a);
                    for tree in ["", "perturbation/louder/rust/"] {
                        for f in [
                            "parse/rust/inputs",
                            "resolve/rust/inputs",
                            "evaluate/rust/values.txt",
                            "evaluate/rust/inputs",
                            "list/rust/files.txt",
                            "list/rust/inputs",
                        ] {
                            drop_sections(&format!("{tree}out/{f}"))(a);
                        }
                    }
                },
            );
            all_pass(&mut s, &both);
            s.has_sections(
                PRICES,
                &[
                    (
                        "out/import/rust/error.txt",
                        "rendered: import: line 1: unclosed quote\n",
                    ),
                    ("out/import/rust/outcome", "passed\n"),
                    ("out/list/rust/outcome", "stopped import\n"),
                ],
                &["via/import/rust/"],
            );
            let r = s.normal("chain-a-render", &[]);
            s.passes(&r);
            let r = s.run("b", "chain-b", false, &[]);
            s.passes(&r);
            s.done();
        },
    );
}

/// How an update holds back a hypercase past import, on a morphism whose hypercase
/// has a problem. Go: TestChainSharedProjects's heldBack.
fn held_back(name: &str, about: &str, test: &str, desc: &str) -> String {
    format!(
        "export/{name}: {about}\n{test}: {desc}\nThe hypercase of the morphism import, on {test}'s path, has a problem, which that hypercase reports, in the package that owns it."
    )
}

/// import's test fails on one export, and import makes a file its Product
/// doesn't declare of another: no Project's update writes import's hypercase on
/// either, so b's update writes none of the hypercases past it, as the owner's
/// doesn't. Go: TestChainSharedProjects, its subtest a failing test or an
/// undeclared product file.
#[test]
fn test_chain_shared_projects_a_failing_test_or_an_undeclared_product_file() {
    run(
        "TestChainSharedProjects/a_failing_test_or_an_undeclared_product_file",
        || {
            let mut s = sandbox(
                "TestChainSharedProjects/a_failing_test_or_an_undeclared_product_file",
                "chain-shared",
            );
            all_pass(&mut s, &CHAIN_SHARED);
            // louder declines both exports, which make no output of evaluate,
            // and b's harness directory records it, as b, louder's owner,
            // writes it.
            let declined = b"the export makes no output of evaluate\n";
            s.write(
                "testdata/export/faulty.txtar",
                b"import errs on the export, which states nothing, so its test fails.\n-- in/import/fail --\nthe generator's error\n",
                "an export on which import's test fails",
            );
            s.write(
                "testdata/hypercase/rust/b/export/faulty.hypercase/perturbation/louder/declined",
                declined,
                "louder declines it",
            );
            s.write(
                "testdata/export/stray.txtar",
                b"import makes a file its Product doesn't declare.\n-- in/import/out/stray/x --\nx\n",
                "an export of which import makes an undeclared file",
            );
            s.write(
                "testdata/hypercase/rust/b/export/stray.hypercase/perturbation/louder/declined",
                declined,
                "louder declines it",
            );
            let before = s.snapshot();
            let faulty_about =
                "import errs on the export, which states nothing, so its test fails.";
            let stray_about = "import makes a file its Product doesn't declare.";
            let list_desc = "Lists the files of the script's input view, with their bytes.";
            let r = s.run("b", "chain-b", true, &[]);
            s.fails(
                &r,
                &[
                    &held_back("faulty", faulty_about, "list", list_desc),
                    &held_back("stray", stray_about, "list", list_desc),
                ],
            );
            let r = s.update("chain-a", &[]);
            s.fails(
            &r,
            &[
                "import failed:\n  an error, and the input states none of unterminated: import: the generator's error",
                "via/import/stray/x is not declared.",
                "The hypercase of the morphism import, on parse's path",
            ],
        );
            s.unchanged(&before);
            s.done();
        },
    );
}

/// What a disagreement adds to the fix of two registries' entries that
/// differ. Go: step5_rootcheck_test.go's staleRegistry.
const STALE_REGISTRY: &str = " If they register one declaration already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.";

// TestChainMorphismEntries: the registries disagree when those that own
// or use a morphism record it differently, which fails the normal run once
// per morphism, naming the packages and each field that differs. A package
// that only uses a file morphism tells by its own declaration whether an
// update writes the morphism's hypercase, and so the hypercases past it, and one
// that uses any morphism stages the hypercases past it by its own declaration,
// so it must declare the morphism as the owner does. A registry in a
// package with no tests/*.rs file isn't compared.

/// How a normal run starts its failure over import's entries.
const BREAKAGE: &str = "the registries of the workspace-root corpus disagree: the registries that own or use the morphism import/rust differ in ";

/// How a normal run ends its failure over a file morphism's entries.
fn morphism_entries_fix() -> String {
    format!(
        "\nEvery package that owns or uses a morphism registers one declaration of it: a package that only uses a file morphism tells by its own declaration whether an update writes the morphism's hypercase, and so the hypercases past it. Declare the morphism once, in a package the others import, and register that declaration.{STALE_REGISTRY}"
    )
}

/// ./b uses a copy of import that declares no outputs, so its update writes
/// none of the hypercases past import, on an error.txt it doesn't declare, where
/// the owner's update writes import's hypercase. Go: TestChainMorphismEntries,
/// its subtest a copy with no outputs.
#[test]
fn test_chain_morphism_entries_a_copy_with_no_outputs() {
    run("TestChainMorphismEntries/a_copy_with_no_outputs", || {
        let mut s = sandbox(
            "TestChainMorphismEntries/a_copy_with_no_outputs",
            "chain-shared",
        );
        s.write(
            QUOTED,
            b"import errs on the export.\n-- flaws --\nunterminated\n-- in/import/error --\nline 1: unclosed quote\n",
            "an export import errs on",
        );
        // The owner's update runs first. Run at once, it would log the
        // disagreement or not by whether ./b's update had rewritten ./b's
        // registry when it read it.
        let r = s.update("chain-a", &[]);
        s.passes(&r);
        let r = s.run("b", "chain-b-nooutputs", true, &[]);
        s.fails(
            &r,
            &["The hypercase of the morphism import, on list's path, has a problem, which that hypercase reports, in the package that owns it."],
        );
        s.has_sections(
            QUOTED,
            &[("out/import/rust/outcome", "passed\n")],
            &["out/list/rust/", "out/evaluate/rust/"],
        );
        let r = s.normal("chain-a", &[]);
        s.fails(
            &r,
            &[&format!(
                "{BREAKAGE}outputs:\n  outputs:\n    .: error.txt \"Why the importer errs on the export.\" (inputs: positions)\n    ./b: none{}",
                morphism_entries_fix()
            )],
        );
        s.done();
    });
}

/// import's product declarations, the first, evaluate/*, stating `first`.
/// Go: TestChainMorphismEntries's products.
fn products(first: &str) -> String {
    format!(
        "evaluate/* \"What evaluate does, as a script's evaluate/ tree says.\" (inputs: {first}), evaluate/out/* \"An output evaluate returns.\" (inputs: func), inputs/* \"A tree named as a hypercase's inputs file is.\" (inputs: func), list/* \"What list does, as a script's list/ tree says.\" (inputs: func), names/* \"Files named as a hypercase's own files are.\" (inputs: func), parse/* \"What parse does, as a script's parse/ tree says.\" (inputs: func), quote/* \"What a renderer of errors quotes.\" (inputs: func), resolve/* \"What resolve does, as a script's resolve/ tree says.\" (inputs: func)"
    )
}

/// Writes b's registry, its clean bytes with the morphism changed, and
/// runs the root package. Go: TestChainMorphismEntries's edit.
fn edit_morphism(
    s: &mut Sandbox,
    clean: &[u8],
    morphism: &str,
    why: &str,
    change: impl FnOnce(&mut registry::Morphism),
) -> Run {
    let reg = "testdata/hypercase/rust/b/registry.json";
    let mut g = registry::parse(clean).unwrap_or_else(|e| panic!("{e}"));
    change(morphism_of(&mut g, morphism));
    s.write(reg, &g.marshal(), why);
    s.normal("chain-a", &[])
}

/// A change to a morphism's registry entry.
type MorphismChange = Box<dyn FnOnce(&mut registry::Morphism)>;

/// The workspace's update, one package after the other, ./b's first, so
/// the owner's reads the registry ./b's rewrites. Run at once, the owner's
/// update would log the disagreement or not by which of them reads or
/// writes the registry first. Go: TestChainMorphismEntries's update.
fn update_b_first(s: &mut Sandbox) {
    let r = s.run("b", "chain-b", true, &[]);
    s.passes(&r);
    let r = s.update("chain-a", &[]);
    s.passes(&r);
}

/// Each field of b's entry, changed in its registry by hand, outputs and
/// productFiles each by a declaration's description or presence and by what
/// one states in Inputs, then two at once, and an ordinary morphism's. The
/// workspace's update rewrites the stale registry. Go:
/// TestChainMorphismEntries, its subtest each field.
#[test]
fn test_chain_morphism_entries_each_field() {
    run("TestChainMorphismEntries/each_field", || {
        let mut s = sandbox("TestChainMorphismEntries/each_field", "chain-shared");
        update_b_first(&mut s);
        let r = s.normal("chain-a", &[]);
        s.passes(&r);
        let reg = "testdata/hypercase/rust/b/registry.json";
        let clean = s.read(reg);
        let fix = morphism_entries_fix();
        let description =
            |l: &mut registry::Morphism| l.description = "Imports the export.".to_owned();
        let cases: Vec<(&str, MorphismChange, String)> = vec![
            (
                "description",
                Box::new(description),
                "description:\n  .: \"Imports the export as a script, as its import/ tree says.\"\n  ./b: \"Imports the export.\"".to_owned(),
            ),
            (
                "input",
                Box::new(|l| {
                    l.input = registry::TypeName {
                        spelling: GRID_SPELLING.to_owned(),
                        path: GRID_TYPE.to_owned(),
                    }
                }),
                format!(
                    "input:\n  .: {EXPORT_SPELLING} ({EXPORT_TYPE})\n  ./b: {GRID_SPELLING} ({GRID_TYPE})"
                ),
            ),
            (
                "product",
                Box::new(|l| {
                    l.product = registry::TypeName {
                        spelling: PARSED_SPELLING.to_owned(),
                        path: PARSED_TYPE.to_owned(),
                    }
                }),
                format!(
                    "product:\n  .: {SCRIPT_SPELLING} ({SCRIPT_TYPE})\n  ./b: {PARSED_SPELLING} ({PARSED_TYPE})"
                ),
            ),
            (
                "file",
                Box::new(|l| l.file = false),
                "file:\n  .: true\n  ./b: false".to_owned(),
            ),
            (
                "outputs",
                Box::new(|l| l.outputs[0].description = "Why.".to_owned()),
                "outputs:\n  .: error.txt \"Why the importer errs on the export.\" (inputs: positions)\n  ./b: error.txt \"Why.\" (inputs: positions)".to_owned(),
            ),
            (
                "outputs",
                Box::new(|l| l.outputs[0].inputs = registry::INPUTS_ALL.to_owned()),
                "outputs:\n  .: error.txt \"Why the importer errs on the export.\" (inputs: positions)\n  ./b: error.txt \"Why the importer errs on the export.\" (inputs: all)".to_owned(),
            ),
            (
                "productFiles",
                Box::new(|l| l.product_files.truncate(1)),
                format!(
                    "productFiles:\n  .: {}\n  ./b: evaluate/* \"What evaluate does, as a script's evaluate/ tree says.\" (inputs: func)",
                    products("func")
                ),
            ),
            (
                "productFiles",
                Box::new(|l| l.product_files[0].inputs = registry::INPUTS_ALL.to_owned()),
                format!(
                    "productFiles:\n  .: {}\n  ./b: {}",
                    products("func"),
                    products("all")
                ),
            ),
        ];
        for (field, change, want) in cases {
            let r = edit_morphism(
                &mut s,
                &clean,
                "import",
                &format!("b's registry records another {field} for import"),
                change,
            );
            s.fails(&r, &[&format!("{BREAKAGE}{field}:\n{want}{fix}")]);
            let n = r.count(BREAKAGE);
            if n != 1 {
                s.error(format!(
                    "{field}: the check reports import {n} times, want once:\n{}",
                    r.output
                ));
            }
        }

        // Two fields that differ give one error, which names both.
        let r = edit_morphism(
            &mut s,
            &clean,
            "import",
            "b's registry records another description and other outputs for import",
            |l| {
                description(l);
                l.outputs[0].description = "Why.".to_owned();
            },
        );
        s.fails(
            &r,
            &[&format!("{BREAKAGE}description and outputs:\n  description:\n    .: \"Imports the export as a script, as its import/ tree says.\"\n    ./b: \"Imports the export.\"\n  outputs:\n    .: error.txt \"Why the importer errs on the export.\" (inputs: positions)\n    ./b: error.txt \"Why.\" (inputs: positions){fix}")],
        );
        let n = r.count(BREAKAGE);
        if n != 1 {
            s.error(format!(
                "two fields: the check reports import {n} times, want once:\n{}",
                r.output
            ));
        }

        // parse is an ordinary morphism: ./b stages the hypercases past it by
        // its own declaration.
        let r = edit_morphism(
            &mut s,
            &clean,
            "parse",
            "b's registry records another description for parse",
            |l| l.description = "Parses.".to_owned(),
        );
        s.fails(
            &r,
            &[&format!("the registries of the workspace-root corpus disagree: the registries that own or use the morphism parse/rust differ in description:\n  description:\n    .: \"Parses the script, as its parse/ tree says.\"\n    ./b: \"Parses.\"\nEvery package that owns or uses a morphism registers one declaration of it: a package that only uses a morphism runs its own declaration of it to stage the hypercases past it, and the morphism's hypercase, which the package that owns it writes, records what the owner's declaration does. Declare the morphism once, in a package the others import, and register that declaration.{STALE_REGISTRY}")],
        );

        // The packages register one declaration of each morphism, so the
        // registry is stale, and the workspace's update rewrites it.
        update_b_first(&mut s);
        s.same(reg, &clean);
        let r = s.normal("chain-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// ./b has no tests/*.rs file, so no test runs what its registry records:
/// the run refuses the registry, and doesn't compare its entry of import
/// with the owner's. Go: TestChainMorphismEntries, its subtest an untested
/// package.
#[test]
fn test_chain_morphism_entries_an_untested_package() {
    run("TestChainMorphismEntries/an_untested_package", || {
        let mut s = sandbox(
            "TestChainMorphismEntries/an_untested_package",
            "chain-shared",
        );
        all_pass(&mut s, &CHAIN_SHARED);
        let reg = "testdata/hypercase/rust/b/registry.json";
        let mut g = registry::parse(&s.read(reg)).unwrap_or_else(|e| panic!("{e}"));
        morphism_of(&mut g, "import").description = "Imports the export.".to_owned();
        s.write(
            reg,
            &g.marshal(),
            "b's registry records another description for import",
        );
        s.remove(
            &format!("b/{PACKAGE_TEST_PATH}"),
            "remove b's tests, and leave its registry",
        );
        let r = s.normal("chain-a", &[]);
        s.fails(&r, &[&untested_refusal("testdata/hypercase/rust/b/registry.json")]);
        s.lacks(&r, &["the registries that own or use the morphism"]);
        s.done();
    });
}

/// import's hypercase of the base: its outcome and its product.
fn import_hypercase(s: &Sandbox) -> std::collections::BTreeMap<String, Vec<u8>> {
    s.merged(PRICES)
        .sections
        .into_iter()
        .filter(|sec| sec.name.starts_with("out/import/") || sec.name.starts_with("via/import/"))
        .map(|sec| (sec.name, sec.data))
        .collect()
}

/// A file morphism whose Run returns its product with no call of its jenny
/// pipeline recorded, as one that calls generate rather than
/// generate_with(|c| t.calls(c), ...) does, fails its hypercase, which jenny's
/// own checks then can't watch, and so does one whose product is empty.
/// The update writes nothing for the hypercase.
#[test]
fn test_file_morphism_uncalled() {
    run("TestFileMorphismUncalled", || {
        let mut s = sandbox("TestFileMorphismUncalled", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        let before = import_hypercase(&s);
        let want = "import's Run returned its product, and recorded no call of the jenny pipeline that makes it.\nFix import's Run: call the pipeline with GenerateWith(t.Calls, in), so the hypercase records each call it makes. An update writes nothing for this hypercase.";
        let r = s.update("chain-uncalled", &[]);
        s.fails(&r, &[want]);
        s.result(&r, "export/prices/import", Status::Fail);
        let after = import_hypercase(&s);
        if after != before {
            s.error(format!(
                "the update rewrote import's hypercase:\n{after:?}\nwas:\n{before:?}"
            ));
        }
        let r = s.normal("chain-uncalled", &[]);
        s.fails(&r, &[want]);
        s.result(&r, "export/prices/import", Status::Fail);
        let r = s.normal("chain-uncalled-empty", &[]);
        s.fails(&r, &[want]);
        s.result(&r, "export/prices/import", Status::Fail);
        s.done();
    });
}

/// A file morphism has a Run, and declares its product's files, each in a
/// tree other than params. A value morphism's product isn't shaped as a
/// corpus type.
///
/// Go's file-no-run is a refusal of a misuse that doesn't compile here, as
/// hypercase's compile_fail doctest of FileMorphism shows, and a rule of
/// the rewrite table drops its run from the transcript.
#[test]
fn test_file_morphism_refusals() {
    run("TestFileMorphismRefusals", || {
        let mut s = sandbox("TestFileMorphismRefusals", "chain");
        for (reg, want) in [
            (
                "file-value-morphism",
                format!("hypercase: the morphism import is a hypercase.Morphism, and its product, {SCRIPT_TYPE}, is shaped as a corpus type, whose input view is files. Declare it as a hypercase.FileMorphism, whose Run makes the product's files, or make the product a stage, a type that isn't a named fs.FS wrapper."),
            ),
            (
                "file-no-product",
                "hypercase: the file morphism import declares no Product. Declare the product's files in Product, each with a pattern and a description, as a suite declares its outputs.".to_owned(),
            ),
            (
                "file-product-flat",
                "hypercase: the morphism import declares a product file with the pattern \"*\", which matches only files outside any tree. A product's file is in a tree, a top-level directory of its input view, as sheet/A1 is: fix the pattern.".to_owned(),
            ),
            (
                "file-product-params",
                "hypercase: the morphism import declares a product file with the pattern \"params/*\", in the tree params, which every input view reserves. Fix the pattern.".to_owned(),
            ),
            (
                "file-product-pattern",
                "hypercase: the morphism import declares a product file with the pattern \"parse/[\", which is not a pattern of slash paths in its product's input view, in the syntax of path.Match. Fix the pattern.".to_owned(),
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[&want]);
            s.no_results(&r);
        }
        let r = s.normal("file-unregistered", &[]);
        s.fails(
            &r,
            &[&format!("the file morphism import's product, {SCRIPT_TYPE}, is a corpus type the package doesn't register.\nRegister the corpus type, whose input view the morphism's product is.")],
        );
        let r = s.normal("file-product-nodesc", &[]);
        s.fails(
            &r,
            &["the morphism import declares the product file parse/* with no description.\nAdd one: it says what the files hold, in prose."],
        );
        s.done();
    });
}
