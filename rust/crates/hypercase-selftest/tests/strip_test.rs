// Ported from github.com/sdboyer/hypercase/strip_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Strip's tests run hypercase strip as a person does, from the hypercase
//! command, over the fixture strip: a workspace of two packages over one
//! corpus root ([`hypercase_selftest::fixtures::strip`]). The command is
//! hypercase-cli's binary, which the sandbox builds once per test process,
//! in the target directory, where Go's tests build ./cmd/hypercase once,
//! into a temp dir their TestMain removes.
//!
//! A test whose Go form skips, as when a symbolic link can't be made or a
//! directory with no permissions is still readable, ends there and passes:
//! libtest has no skip a test can take once it runs.

mod common;

use common::*;
use hypercase::archive::{self, InputId};
use hypercase::internal::registry;
use hypercase::internal::root::top_dir;
use hypercase::toolchain::{LANG, TEST_FILES};
use hypercase_selftest::closings::rust_test;
use hypercase_selftest::sandbox::{insert, rust_harness, rust_registry, set};

const PRICES: &str = "testdata/export/prices.txtar";

const fn child(pkg: &'static str, registration: &'static str) -> ChildRun<'static> {
    ChildRun {
        pkg,
        registration,
        update: true,
    }
}

/// The update over the whole fixture strip, as cargo test --workspace runs
/// it: both packages at once. Go: stripModule.
const STRIP_MODULE: [ChildRun<'static>; 2] = [child("", "strip-a"), child("b", "strip-b")];

/// What a normal run says of a stale entry, after naming it: the update
/// that deletes it.
const DELETE_IT: &str = "\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to delete it.";

/// Files [`stale`] leaves that an update deletes, since they are stale
/// entries: a removed test's outcome, in the base and in a hand-written
/// variant, a dropped perturbation's input, a dropped file converter's
/// product and a corpus check's findings, in their paths' order. Go:
/// staleFiles.
const STALE_FILES: &[(&str, &str)] = &[
    ("testdata/hypercase/rust/b/checks/old.txt", "export/prices old\n"),
    (
        "testdata/hypercase/rust/b/export/prices/out/nutrition/outcome",
        "passed\n",
    ),
    (
        "testdata/hypercase/rust/b/export/prices/perturbation/gone/in/import/out/quote/A1",
        "3\n",
    ),
    (
        "testdata/hypercase/rust/b/export/prices/variant/doubled/out/nutrition/outcome",
        "passed\n",
    ),
    (
        "testdata/hypercase/rust/~/export/prices/via/gone/quote/A1",
        "3\n",
    ),
];

/// Files [`stale`] leaves that no update deletes, in their paths' order,
/// and what the normal run of the package whose harness directory has each
/// says of it: an output list no longer produces, and three files the
/// layout of a harness directory has no place for, one of them a
/// .DS_Store, which a file manager leaves in a directory it shows. A
/// harness directory skips no name that starts with a dot, since a case's
/// output may have one. Go: leftFiles.
const LEFT_FILES: &[(&str, &str, &str)] = &[
    (
        "testdata/hypercase/rust/b/export/prices/notes.txt",
        "Notes on prices.\n",
        "testdata/hypercase/rust/b/export/prices/notes.txt is a file a harness directory has no place for",
    ),
    (
        "testdata/hypercase/rust/b/export/prices/out/list/old.txt",
        "stale\n",
        "out/list/old.txt is an output the run no longer produces",
    ),
    (
        "testdata/hypercase/rust/~/export/prices/.DS_Store",
        "Bud1\n",
        "testdata/hypercase/rust/~/export/prices/.DS_Store is a file a harness directory has no place for",
    ),
    (
        "testdata/hypercase/rust/~/notes.txt",
        "Notes.\n",
        "testdata/hypercase/rust/~/notes.txt is a file a harness directory has no place for",
    ),
];

/// Leaves the files of [`STALE_FILES`] and [`LEFT_FILES`]. Go: stale.
fn stale(s: &mut Sandbox) {
    for (p, data) in STALE_FILES {
        s.write(p, data.as_bytes(), "a file a person left");
    }
    for (p, data, _) in LEFT_FILES {
        s.write(p, data.as_bytes(), "a file a person left");
    }
}

/// Strip, then the workspace's update until it changes nothing, reaches
/// what the update reaches from the archives alone, the fixture as
/// committed: every file is byte for byte the same. The update alone
/// deletes the stale entries a person left, but leaves an output no test
/// produces and the files a harness directory has no place for, on which
/// the normal runs fail, until strip, or a person, removes them.
#[test]
fn test_strip_regenerates() {
    run("TestStripRegenerates", || {
        let mut fresh = sandbox("TestStripRegenerates", "strip");
        for r in fresh.settle(&STRIP_MODULE) {
            fresh.passes(&r);
        }
        let want = fresh.snapshot();

        let mut alone = sandbox("TestStripRegenerates", "strip");
        alone.settle(&STRIP_MODULE);
        stale(&mut alone);
        alone.settle(&STRIP_MODULE);
        for (p, _) in STALE_FILES {
            if alone.exists(p) {
                alone.error(format!("the update left {p}"));
            }
        }
        let runs = [
            (rust_harness("."), alone.normal("strip-a", &[])),
            (rust_harness("b"), alone.run("b", "strip-b", false, &[])),
        ];
        for (p, _, says) in LEFT_FILES {
            if !alone.exists(p) {
                alone.error(format!("the update removed {p}"));
            }
            for (dir, r) in &runs {
                if p.starts_with(dir.as_str()) {
                    alone.fails(r, &[says]);
                }
            }
        }

        let mut s = sandbox("TestStripRegenerates", "strip");
        s.note("two other copies of the fixture: one updated as it is committed, the fresh copy, and one left stale like this one and updated alone, which keeps the files no update deletes");
        s.settle(&STRIP_MODULE);
        stale(&mut s);
        let r = s.strip(&[]);
        s.passes(&r);
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        s.unchanged(&want);
        fresh.finish();
        alone.finish();
        s.done();
    });
}

/// list's test fails on prices, where a gap marks its case, which the update
/// writes as a known gap. A known gap whose committed files differ from what
/// the code now produces keeps them through strip and the update, and fails as
/// a known gap. With --gaps, strip removes them, and the update writes what the
/// code produces, as in the fresh copy. The gap stays, and the case it still
/// marks, whose test still fails, is a known gap again, with files that match.
#[test]
fn test_strip_gaps() {
    run("TestStripGaps", || {
        let mut s = sandbox("TestStripGaps", "strip");
        s.edit(
            PRICES,
            "a known gap marks list's case, whose test fails on prices, and only on prices",
            |a| {
                insert(
                    "gaps",
                    "list/rust Lists one file too few. Waits on sheets#1.\n",
                    "variant/",
                )(a);
                // list fails where another file of its view contains a1 3,
                // as evaluate/out/values.txt does in prices and in doubled,
                // which deletes the instruction, and not in louder's
                // variant, which uppercases it.
                insert(
                    "in/import/out/list/fail-on",
                    "a1 3\n",
                    "in/import/out/quote/",
                )(a);
                insert(
                    "variant/doubled/delete",
                    "import/out/list/fail-on\n",
                    "variant/doubled/in/",
                )(a);
            },
        );
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        s.has_sections(
            PRICES,
            &[
                ("out/list/rust/outcome", "failed\n"),
                (
                    "out/list/rust/failure",
                    "evaluate/out/values.txt contains a1 3\n",
                ),
            ],
            &[],
        );
        let fresh = s.snapshot();
        s.edit(
            PRICES,
            "the committed files of list's known gap record an older behavior",
            set("out/list/rust/files.txt", "2 files\n"),
        );
        let known = "gaps, line 1, marks the case: \"list/rust Lists one file too few. Waits on sheets#1.\"";
        let r = s.run("b", "strip-b", false, &[]);
        s.fails(&r, &[known]);

        let r = s.strip(&[]);
        s.passes(&r);
        s.contains(
            &r,
            &["testdata/export/prices.txtar: left the case list/rust, which the gap on line 1 of gaps marks; hypercase strip --test list/rust --gaps strips it, and list/rust's other marked cases\n"],
        );
        s.settle(&STRIP_MODULE);
        s.has_sections(PRICES, &[("out/list/rust/files.txt", "2 files\n")], &[]);
        let r = s.run("b", "strip-b", false, &[]);
        s.fails(&r, &[known]);

        let r = s.strip(&["--gaps"]);
        s.passes(&r);
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.unchanged(&fresh);
        s.done();
    });
}

/// Files under via/ no file converter makes in the root package's harness
/// directory: via/nobody/…, of no test, and via/parse/…, of parse, a
/// converter whose product is a stage, whose case a gap marks. Each is a
/// stale entry, which a normal run fails on, naming the update, and which
/// the update deletes. The gap keeps parse's case's files, its outcome
/// among them, and not the via/, which is part of no case. Go:
/// TestStaleViaKnownGap.
#[test]
fn test_stale_via_known_gap() {
    run("TestStaleViaKnownGap", || {
        let mut s = sandbox("TestStaleViaKnownGap", "strip");
        s.edit(
            PRICES,
            "a known gap in parse's case, whose test fails on prices and its louder variant",
            |a| mark_parse(a, false),
        );
        s.settle(&STRIP_MODULE);
        let dir = format!("{}export/prices/", rust_harness("."));
        s.write(
            &format!("{dir}via/nobody/quote/A1"),
            b"3\n",
            "a product of no test",
        );
        s.write(
            &format!("{dir}via/parse/quote/A1"),
            b"3\n",
            "a product parse, which is no file converter, doesn't make",
        );
        s.write(
            &format!("{dir}variant/doubled/via/nobody/quote/A1"),
            b"3\n",
            "a product of no test, in the variant doubled",
        );
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[
                &format!("{dir}via/nobody/ is left by an update, and no update of the package writes it any longer: the package owns no file converter nobody over testdata/export/.{DELETE_IT}"),
                &format!("{dir}via/parse/ is left by an update, and no update of the package writes it any longer: the package owns no file converter parse over testdata/export/.{DELETE_IT}"),
                &format!("{dir}variant/doubled/via/nobody/ is left by an update, and no update of the package writes it any longer: the package owns no file converter nobody over testdata/export/.{DELETE_IT}"),
            ],
        );
        s.settle(&STRIP_MODULE);
        let gaps = via_gaps();
        s.has_sections(
            PRICES,
            &[("gaps", gaps.as_str()), ("out/parse/rust/outcome", "failed\n")],
            &[
                "via/nobody/rust/",
                "via/parse/rust/",
                "variant/doubled/via/nobody/rust/",
            ],
        );
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// Sets up TestStripDisagree and TestStripUntestedRegistry: a via/parse/…
/// in the root package's harness directory, in parse's case, which a gap
/// marks, as in TestStaleViaKnownGap, and a registry at `reg`, a copy of
/// ./b's, the registry of the package its harness directory's name gives,
/// that records parse, which ./b uses, as a file converter, where the root
/// package, its owner, records none. Go: viaDisputed.
fn via_disputed(test: &str, reg: &str, variant: bool) -> Sandbox {
    let mut s = sandbox(test, "strip");
    s.edit(
        PRICES,
        "a known gap in parse's case, whose test fails on prices and its louder variant",
        |a| mark_parse(a, variant),
    );
    s.settle(&STRIP_MODULE);
    let b = rust_registry("b");
    let mut g = registry::parse(&s.read(&b)).unwrap_or_else(|e| panic!("{e}"));
    let i = g.converters.iter().position(|l| l.name == "parse");
    let Some(i) = i.filter(|&i| !g.converters[i].owned && !g.converters[i].file) else {
        panic!(
            "{b} records no parse that b uses and that is no file converter:\n{}",
            String::from_utf8_lossy(&s.read(&b))
        );
    };
    g.converters[i].file = true;
    s.write(
        reg,
        &g.marshal(),
        "a copy of b's registry, recording parse as a file converter",
    );
    s.write(
        &format!("{}export/prices/via/parse/quote/A1", rust_harness(".")),
        b"3\n",
        "a product parse doesn't make, in parse's case, which a gap marks",
    );
    s
}

/// Makes parse's test fail on prices and on louder's variant of it, through
/// the parse/errorf of import's product, and marks both cases with a known
/// gap. With `variant`, it marks the hand-written variant doubled's case
/// too, which inherits the instruction; without, doubled deletes it. Go:
/// markParse.
fn mark_parse(a: &mut archive::Archive, variant: bool) {
    insert("gaps", &via_gaps(), "variant/")(a);
    insert(
        "in/import/out/parse/errorf",
        "parse misses a quote\n",
        "in/import/out/quote/",
    )(a);
    if variant {
        insert("variant/doubled/gaps", VIA_GAP, "variant/doubled/in/")(a);
    } else {
        insert(
            "variant/doubled/delete",
            "import/out/parse/errorf\n",
            "variant/doubled/in/",
        )(a);
    }
}

/// The gap that marks parse's case. Go: viaGap.
const VIA_GAP: &str = "parse/rust Parses every quote. Waits on sheets#2.\n";

/// The base's gaps section [`mark_parse`] writes: [`VIA_GAP`], and its line
/// for louder's variant. Go: viaGaps.
fn via_gaps() -> String {
    format!(
        "{VIA_GAP}{} {VIA_GAP}",
        InputId::perturbation("louder", LANG.rust)
    )
}

/// ./b's registry records parse as a file converter ([`via_disputed`]), and
/// the root package's records it as none. The registries disagree, which
/// fails the normal run, and the run says to run the update. Strip, run
/// then, refuses the registries too, and removes nothing. The update ends
/// the disagreement, and the root package's update deletes the
/// via/parse/…, a stale entry, since the package owns no file converter
/// parse, and leaves parse's known gap and its entry in gaps; the normal
/// runs then pass. Go: TestStripDisagree.
#[test]
fn test_strip_disagree() {
    run("TestStripDisagree", || {
        let mut s = via_disputed("TestStripDisagree", &rust_registry("b"), false);
        let disagree = "disagree: the registries that own or use the converter parse/rust differ in file:\n  file:\n    .: false\n    ./b: true\n";
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[&format!(
                "the registries of the workspace-root corpus {disagree}"
            )],
        );
        let before = s.snapshot();
        let r = s.strip(&["--test", &rust_test("parse").to_string()]);
        s.fails(
            &r,
            &[
                &format!("hypercase strip: the registries of the corpus root . {disagree}"),
                "Nothing was removed. End each disagreement as it says, then run hypercase strip --test parse/rust again.",
            ],
        );
        s.unchanged(&before);

        s.note("run the update, as the disagreement says");
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        let gaps = via_gaps();
        s.has_sections(
            PRICES,
            &[("gaps", gaps.as_str()), ("out/parse/rust/outcome", "failed\n")],
            &["via/parse/rust/"],
        );
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// The root package's registry gives the flaw circular another description
/// than ./b's, so the registries disagree, and ./b's run finds no package
/// that owns import, the file converter the root package owns, and reads
/// its own harness directory alone. Its update passes, and says the
/// disagreement, which another package's update may yet end. It runs import
/// itself, as every update does, and writes no file of import's in its own
/// directory, nor any other: it changes nothing. It skips the corpus check.
/// The normal run fails on the disagreement, and once the root package's
/// update writes its registry, both normal runs pass. Go:
/// TestUpdateDisagreeingRegistries.
#[test]
fn test_update_disagreeing_registries() {
    run("TestUpdateDisagreeingRegistries", || {
        let mut s = sandbox("TestUpdateDisagreeingRegistries", "strip");
        s.settle(&STRIP_MODULE);
        let reg = rust_registry(".");
        let settled = s.read(&reg);
        let re = regex::bytes::Regex::new(r#""name": "circular",\s*"description": "([^"]*)""#)
            .expect("the pattern");
        let Some(m) = re.captures(&settled).and_then(|c| c.get(1)) else {
            panic!("{reg} has no description of circular to change");
        };
        let was = String::from_utf8_lossy(m.as_bytes()).into_owned();
        let changed = [
            &settled[..m.start()],
            b"A formula refers back to itself.",
            &settled[m.end()..],
        ]
        .concat();
        s.write(
            &reg,
            &changed,
            "the root package's registry, with another description of circular",
        );
        let before = s.snapshot();
        let r = s.run("b", "strip-b", true, &[]);
        s.passes(&r);
        s.contains(
            &r,
            &[
                &format!("The update fails on none of the disagreements of the registries of the workspace-root corpus:\n      the flaw circular has two different entries:\n        . in rust: \"A formula refers back to itself.\"\n        ./b in rust: \"{was}\""),
                "import ran",
            ],
        );
        s.result(&r, "checks/products", Status::Skip);
        s.unchanged(&before);
        let r = s.run("b", "strip-b", false, &[]);
        s.fails(&r, &["the flaw circular has two different entries"]);
        let r = s.update("strip-a", &[]);
        s.passes(&r);
        s.same(&reg, &settled);
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// c, a package with no tests, has a harness directory whose registry
/// records parse as a file converter ([`via_disputed`]), and the
/// hand-written variant doubled has a via/parse/… too, in its parse case,
/// which its own gap marks. Every run refuses c's registry, saying to
/// delete it, and strip, which reads every registry, refuses it too, and
/// removes nothing. With c's harness directory deleted, the via/parse/…
/// files are stale entries, which the normal run fails on and the update
/// deletes, and the update leaves both known gaps and their entries in
/// gaps. Go: TestStripUntestedRegistry.
#[test]
fn test_strip_untested_registry() {
    run("TestStripUntestedRegistry", || {
        let c = rust_registry("c");
        let mut s = via_disputed("TestStripUntestedRegistry", &c, true);
        let dir = format!("{}export/prices/", rust_harness("."));
        s.write(
            &format!("{dir}variant/doubled/via/parse/quote/A1"),
            b"6\n",
            "a product parse doesn't make, in the variant's parse case, which its gap marks",
        );
        let r = s.normal("strip-a", &[]);
        s.fails(&r, &[&untested_refusal(&c)]);
        let before = s.snapshot();
        let r = s.strip(&["--test", &rust_test("parse").to_string()]);
        s.fails(
            &r,
            &[&format!(
                "{c} is a registry, and {UNTESTED_WHY}. Nothing was removed."
            )],
        );
        s.unchanged(&before);

        std::fs::remove_dir_all(s.path(&rust_harness("c")))
            .unwrap_or_else(|e| panic!("removing c's harness directory: {e}"));
        s.note("delete c's harness directory, with its registry, as its failure says");
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[
                &format!("{dir}via/parse/ is left by an update"),
                &format!("{dir}variant/doubled/via/parse/ is left by an update"),
            ],
        );
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        let gaps = via_gaps();
        s.has_sections(
            PRICES,
            &[("gaps", gaps.as_str()), ("variant/doubled/gaps", VIA_GAP)],
            &["via/parse/rust/", "variant/doubled/via/parse/rust/"],
        );
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// Files of tests whose names break the naming rule, out/Old/…, out/my
/// test/… and a product, via/Old/…, and of tests with the reserved names,
/// out/variant/… and a product, via/perturbation/…, in the root package's
/// harness directory. No test can have such a name, so no update of the
/// package writes them: each is a stale entry, which a normal run fails on
/// and the update deletes. hypercase strip refuses each name as --test.
/// Go: TestStaleRefusedNames.
#[test]
fn test_stale_refused_names() {
    run("TestStaleRefusedNames", || {
        let mut s = sandbox("TestStaleRefusedNames", "strip");
        s.settle(&STRIP_MODULE);
        let dir = format!("{}export/prices/", rust_harness("."));
        let files = [
            "via/Old/quote/A1",
            "via/perturbation/quote/A1",
            "out/Old/outcome",
            "out/my test/outcome",
            "out/variant/outcome",
        ];
        for f in files {
            s.write(
                &format!("{dir}{f}"),
                b"3\n",
                "a file of a test whose name breaks the naming rule, or is reserved",
            );
        }
        let stale: Vec<String> = files
            .iter()
            .map(|f| {
                let parts: Vec<&str> = f.splitn(3, '/').collect();
                format!("{dir}{}/{}/ is left by an update", parts[0], parts[1])
            })
            .collect();
        let r = s.normal("strip-a", &[]);
        let stale: Vec<&str> = stale.iter().map(String::as_str).collect();
        s.fails(&r, &stale);
        for name in ["Old", "my test", archive::VARIANT, archive::PERTURBATION] {
            let test = rust_test(name).to_string();
            let got = s.strip(&["--test", &test]);
            if got.code != 2 {
                s.error(format!(
                    "hypercase strip --test {test:?} exited {}, not 2, for a name no test can have:\n{}",
                    got.code, got.output
                ));
            }
        }
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        for f in files {
            let p = format!("{dir}{f}");
            if s.exists(&p) {
                s.error(format!("the update left {p}"));
            }
        }
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// A file of the root package's harness directory, in import's product,
/// whose name a checkout can't keep, which no update writes, fails the root
/// package's runs, normal and update, on a problem that names it and says
/// to delete it. No run reads it: not the root package's, and not b's,
/// which reads import's product from the root package's harness directory.
/// hypercase strip removes it. Go: TestUnportableHarnessFile.
#[test]
fn test_unportable_harness_file() {
    run("TestUnportableHarnessFile", || {
        let mut s = sandbox("TestUnportableHarnessFile", "strip");
        s.settle(&STRIP_MODULE);
        let p = format!("{}export/prices/via/import/quote/con.txt", rust_harness("."));
        s.write(
            &p,
            b"3\n",
            "a file in import's product whose name Windows reserves",
        );
        let says = format!("{p} is a file whose name a checkout can't keep, so no update wrote it, and no run reads it: a Go module can't have a file of that name: Windows reserves the name con.\nDelete it, or run hypercase strip, which removes it.");
        let r = s.normal("strip-a", &[]);
        s.fails(&r, &[&says]);
        s.lacks(&r, &["con.txt is a file of import's committed product"]);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        let r = s.update("strip-a", &[]);
        s.fails(&r, &[&says]);
        if !s.exists(&p) {
            s.error(format!("the update removed {p}"));
        }
        let r = s.strip(&[]);
        s.passes(&r);
        if s.exists(&p) {
            s.error(format!("hypercase strip left {p}"));
        }
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        s.done();
    });
}

/// An archive whose name breaks the naming rule, Bad.txtar, fails the run
/// before any case runs, and hypercase strip refuses it in the same words,
/// and removes nothing. Renamed, it is an archive, whose cases the update
/// writes. Go: TestStripRefusedArchive.
#[test]
fn test_strip_refused_archive() {
    run("TestStripRefusedArchive", || {
        let mut s = sandbox("TestStripRefusedArchive", "strip");
        s.settle(&STRIP_MODULE);
        let (bad, renamed) = ("testdata/export/Bad.txtar", "testdata/export/copy.txtar");
        let data = s.read(PRICES);
        s.write(
            bad,
            &data,
            "a copy of prices, under a name that breaks the naming rule",
        );
        let refused = "testdata/export/Bad.txtar is no archive a run reads: the archive's name, \"Bad\", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter";
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[&format!(
                "{refused}, so none of its cases run, and no update writes its files.\nRename the archive."
            )],
        );
        s.lacks(&r, &["hypercase strip"]);
        let before = s.snapshot();
        let r = s.strip(&[]);
        if r.code != 1 {
            s.error(format!(
                "hypercase strip exited {}, not 1, where a corpus has an archive it refuses:\n{}",
                r.code, r.output
            ));
        }
        s.contains(
            &r,
            &[&format!("hypercase strip: {refused}, so none of its cases run, and no update writes its files. Nothing was removed.\nRename the archive, then run hypercase strip again.")],
        );
        s.unchanged(&before);

        let data = s.read(bad);
        s.write(renamed, &data, "the archive renamed, as the message says");
        s.remove(bad, "");
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        let outcome = format!("{}export/copy/out/parse/outcome", rust_harness("."));
        if !s.exists(&outcome) {
            s.error(format!(
                "the update wrote no outcome of parse's case of {renamed}"
            ));
        }
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// import's jenny now fails on prices, an error on an export that states no
/// flaw import reads, so import's test fails the case, and the case still
/// has the files it wrote when its test passed. No update writes a case
/// whose test fails, so the update leaves them. hypercase strip --test
/// import/rust removes them, and the update then writes nothing for
/// import's case: its outcome and product are gone. The cases past it, whose
/// committed outcomes the strip left, fail: parse's in the update, which
/// writes nothing for them either, and evaluate's and list's in ./b; a
/// normal run finds no committed outcome of import's. This is regeneration
/// as it should be, a case, not a known gap: what an update writes depends
/// only on the inputs and the code, and the code fails.
#[test]
fn test_strip_failing_converter() {
    run("TestStripFailingConverter", || {
        let mut s = sandbox("TestStripFailingConverter", "strip");
        s.settle(&STRIP_MODULE);
        s.edit(
            PRICES,
            "import's jenny now fails on the export, which states no flaw import reads",
            insert("in/import/fail", "the generator's error\n", "variant/"),
        );
        let stale = [
            ("out/import/rust/outcome", "passed\n"),
            ("via/import/rust/quote/A1", "3\n"),
        ];
        s.settle(&STRIP_MODULE);
        s.has_sections(PRICES, &stale, &[]);

        let r = s.strip(&["--test", &rust_test("import").to_string()]);
        s.passes(&r);
        let rs = s.settle(&STRIP_MODULE);
        let a = s.merged(PRICES);
        for name in ["out/import/rust/outcome", "via/import/rust/quote/A1"] {
            if a.section(name).is_some() {
                s.error(format!(
                    "the update wrote {name} for import's failing case:\n{}",
                    String::from_utf8_lossy(&a.format())
                ));
            }
        }
        s.fails(
            &rs[0],
            &[
                "import failed:\n  an error, and the input states none of unterminated: import: the generator's error\n",
                "The case of the converter import, on parse's path, has a problem, which that case reports, in the package that owns it.",
            ],
        );
        s.fails(
            &rs[1],
            &[
                "The case of the converter import, on evaluate's path, has a problem",
                "The case of the converter import, on list's path, has a problem",
            ],
        );
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &["out/parse/outcome differs (-golden +got):\n- passed\n+ stopped import\n"],
        );
        let r = s.run("b", "strip-b", false, &[]);
        s.fails(
            &r,
            &[
                "out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\n",
                "out/list/outcome differs (-golden +got):\n- passed\n+ stopped import\n",
                "converting stopped at import, on list's path, where the converter has no committed outcome, out/import/outcome, which a normal run reads.",
            ],
        );
        s.done();
    });
}

/// Whether the file at `rel` is a symbolic link.
fn is_link(s: &Sandbox, rel: &str) -> Result<bool, std::io::Error> {
    std::fs::symlink_metadata(s.path(rel)).map(|m| m.file_type().is_symlink())
}

/// Nothing under a corpus root's testdata/ is a symbolic link. A normal run
/// reads archives through one, where hypercase strip and the root-package
/// check follow none, and the report reads none from git. So the check
/// fails on the links, naming each, whatever it names and wherever it sits:
/// a corpus's directory, an archive, nothing, itself, or testdata/ itself,
/// naming a directory, nothing, itself or a file. It fails once for several
/// links, naming them all. Strip refuses to run, with the same reason, and
/// removes nothing; where testdata/ itself is the link, the repository's
/// registries are under it, which no reader reads through a link, so strip
/// fails reading them. With the links replaced, the check passes.
#[test]
fn test_root_check_links() {
    run("TestRootCheckLinks", || {
        let mut s = sandbox("TestRootCheckLinks", "strip");
        s.settle(&STRIP_MODULE);
        // A target of "" names what the link replaces. For more than one
        // link: the reason, and the word for them.
        struct Case {
            links: &'static [(&'static str, &'static str)],
            why: &'static str,
            it: &'static str,
        }
        let one = |links| Case {
            links,
            why: "",
            it: "",
        };
        for tt in [
            one(&[("testdata/export", "")]),
            one(&[(PRICES, "")]),
            one(&[("testdata/script", "../shared/missing")]),
            one(&[("testdata/script", "script")]),
            one(&[("testdata", "")]),
            one(&[("testdata", "shared/missing")]),
            one(&[("testdata", "testdata")]),
            one(&[("testdata", "shared/testdata.d/hypercase.json")]),
            Case {
                links: &[("testdata/export", ""), ("testdata/script", "")],
                why: "testdata/ holds no symbolic links: testdata/export and testdata/script are links.",
                it: "each",
            },
        ] {
            let (why, it) = match tt.links {
                [("testdata", _)] => (
                    "testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.".to_owned(),
                    "it",
                ),
                [(rel, _)] => (
                    format!("testdata/ holds no symbolic links: {rel} is one."),
                    "it",
                ),
                _ => (tt.why.to_owned(), tt.it),
            };
            let fix = format!(
                "Remove {it}, or replace it with a copy of what it names, if it names anything"
            );
            let before = s.snapshot();
            for (rel, target) in tt.links {
                if !s.link(rel, target) {
                    return;
                }
            }
            let r = s.normal("strip-a", &[]);
            s.fails(&r, &[&format!("{why}\n{fix}.")]);
            let r = s.strip(&[]);
            if r.code != 1 {
                s.error(format!(
                    "hypercase strip exited {}, not 1, with {:?} links:\n{}",
                    r.code, tt.links, r.output
                ));
            }
            if tt.links[0].0 == "testdata" {
                s.contains(
                    &r,
                    &["hypercase strip: reading the repository's registries failed: testdata is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it. Nothing was removed.\nFix what failed, then run hypercase strip again."],
                );
            } else {
                s.contains(
                    &r,
                    &[&format!(
                        "hypercase strip: {why} Nothing was removed.\n{fix}, then run hypercase strip again."
                    )],
                );
            }
            for (rel, _) in tt.links {
                s.unlink(rel);
            }
            s.unchanged(&before);
            let r = s.normal("strip-a", &[]);
            s.passes(&r);
        }
        s.done();
    });
}

/// A file of the sandbox as a test puts it, and why it differs from what
/// the sandbox has. Go: TestUpdateLinks's file.
#[derive(Clone)]
struct File {
    data: Vec<u8>,
    why: &'static str,
}

/// Writes `f` at `rel`, noting why, unless the sandbox has it already.
fn put(s: &mut Sandbox, rel: &str, f: &File) {
    if s.read(rel) != f.data {
        s.write(rel, &f.data, f.why);
    }
}

/// parse's outcome in the root package's harness directory, which its
/// update writes.
const OUTCOME: &str = "testdata/hypercase/rust/~/export/prices/out/parse/outcome";

/// An update writes nothing when its walk finds a symbolic link under the
/// corpus root's testdata/, or in its package's harness directory, or in
/// place of a directory on the way to it. The root-package check runs in
/// normal runs alone, and a write in the harness directory would go
/// through such a link, outside it or in the link's place. So the update
/// refuses at its start, the root package's and another's alike, whatever
/// the link names and whatever the update has to write: a case's file, the
/// package's registry, or nothing. It fails with the check's reason, and
/// leaves the tree and the link's target as they were. A link in another
/// package's harness directory is in no place the update writes, but a run
/// that reads that package's files refuses it there, as every reader does.
/// With the link replaced, each update writes what it has to.
#[test]
fn test_update_links() {
    run("TestUpdateLinks", || {
        let mut s = sandbox("TestUpdateLinks", "strip");
        s.settle(&STRIP_MODULE);
        let reg = "testdata/hypercase/rust/~/registry.json";
        let values = "testdata/hypercase/rust/b/export/prices/out/evaluate/values.txt";
        let (settled_reg, settled_outcome, settled_values) =
            (s.read(reg), s.read(OUTCOME), s.read(values));
        let outcome_stale = File {
            data: b"failed\n".to_vec(),
            why: "parse's outcome, wrong, which the root package's update writes again",
        };
        let outcome_ok = File {
            data: settled_outcome.clone(),
            why: "parse's outcome as the root package's update leaves it",
        };
        let values_stale = File {
            data: b"a1 0\nb1 0\n".to_vec(),
            why: "evaluate's values, wrong, which ./b's update writes again",
        };
        let values_ok = File {
            data: settled_values.clone(),
            why: "evaluate's values as ./b's update leaves them",
        };
        let reg_stale = File {
            data: [settled_reg.as_slice(), b"\n"].concat(),
            why: "the root package's registry, with a blank line its update removes",
        };
        let reg_ok = File {
            data: settled_reg.clone(),
            why: "the root package's registry as its update leaves it",
        };
        let (a, b) = (child("", "strip-a"), child("b", "strip-b"));
        let fix = ", so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again.";
        let one = |rel: &str| format!("testdata/ holds no symbolic links: {rel} is one");
        let td = "testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none".to_owned();
        // Each link: where it is, what it names, the update, parse's
        // outcome, which the root package writes, evaluate's values, which
        // ./b writes, the root package's registry, and the reason.
        for (rel, target, update, outcome, vals, registry, why) in [
            ("testdata/export", "", a, &outcome_stale, &values_ok, &reg_ok, one("testdata/export")),
            (PRICES, "", a, &outcome_stale, &values_ok, &reg_ok, one(PRICES)),
            ("testdata", "", a, &outcome_stale, &values_ok, &reg_ok, td.clone()),
            ("testdata/export", "", a, &outcome_ok, &values_ok, &reg_ok, one("testdata/export")),
            ("testdata/export", "../shared/missing", a, &outcome_stale, &values_ok, &reg_ok, one("testdata/export")),
            ("testdata", "", a, &outcome_ok, &values_ok, &reg_stale, td.clone()),
            ("testdata/hypercase", "", a, &outcome_stale, &values_ok, &reg_ok, one("testdata/hypercase")),
            ("testdata/hypercase/rust/~", "", a, &outcome_stale, &values_ok, &reg_ok, one("testdata/hypercase/rust/~")),
            (OUTCOME, "", a, &outcome_ok, &values_ok, &reg_stale, one(OUTCOME)),
            ("testdata/export", "", b, &outcome_ok, &values_stale, &reg_ok, one("testdata/export")),
            (values, "", b, &outcome_ok, &values_stale, &reg_ok, one(values)),
        ] {
            put(&mut s, OUTCOME, outcome);
            put(&mut s, values, vals);
            put(&mut s, reg, registry);
            let before = s.snapshot();
            if !s.link(rel, target) {
                return;
            }
            let r = s.run(update.pkg, update.registration, true, &[]);
            s.fails(&r, &[&format!("{why}{fix}")]);
            if !is_link(&s, rel).unwrap_or(false) {
                s.error(format!(
                    "{rel} is no symbolic link after the update, which wrote in its place"
                ));
            }
            s.unlink(rel);
            s.unchanged(&before);
        }
        // A link in ./b's harness directory is in no place the root
        // package's update writes, so its walk passes over it, but the run
        // reads ./b's files of prices, and refuses the link there as every
        // reader does, since a revision's tree has no file under it.
        put(&mut s, OUTCOME, &outcome_ok);
        put(&mut s, values, &values_ok);
        put(&mut s, reg, &reg_ok);
        let before = s.snapshot();
        if !s.link(values, "") {
            return;
        }
        let r = s.update("strip-a", &[]);
        s.fails(
            &r,
            &[&format!("reading the files of {PRICES}: {values} is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to")],
        );
        s.unlink(values);
        s.unchanged(&before);
        put(&mut s, OUTCOME, &outcome_stale);
        put(&mut s, reg, &reg_stale);
        let r = s.update("strip-a", &[]);
        s.passes(&r);
        s.same(OUTCOME, &settled_outcome);
        s.same(reg, &settled_reg);
        put(&mut s, values, &values_stale);
        let r = s.run(b.pkg, b.registration, true, &[]);
        s.passes(&r);
        s.same(values, &settled_values);
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// testdata/export, a corpus's directory of the workspace-root corpus, is
/// a corpus root too, with a testdata/hypercase/ of its own. The
/// root-package check leaves that directory to that root's check, which no
/// package runs, but a run refuses a symbolic link in a corpus's directory
/// it reads, so a normal run fails on one in place of an archive there.
/// The update's walk passes over no other corpus root, so the update
/// refuses the link too, as the normal run does, and writes nothing, where
/// it has parse's outcome to write.
#[test]
fn test_update_link_other_root() {
    run("TestUpdateLinkOtherRoot", || {
        let mut s = sandbox("TestUpdateLinkOtherRoot", "strip");
        s.settle(&STRIP_MODULE);
        let other = registry::Registry {
            corpus_root: top_dir(),
            test_files: TEST_FILES.rust.iter().map(|p| p.to_string()).collect(),
            ..registry::Registry::default()
        };
        s.write(
            "testdata/export/testdata/hypercase/rust/~/registry.json",
            &other.marshal(),
            "a registry of the package at testdata/export, which has no tests, in testdata/export's own testdata/hypercase/, so testdata/export is the top of a repository's copy",
        );
        s.write(
            OUTCOME,
            b"failed\n",
            "parse's outcome, wrong, which the root package's update writes again",
        );
        let before = s.snapshot();
        if !s.link(PRICES, "") {
            return;
        }
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[&format!("testdata/ holds no symbolic links: {PRICES} is one.\nRemove it, or replace it with a copy of what it names, if it names anything.")],
        );
        let r = s.update("strip-a", &[]);
        s.fails(
            &r,
            &[&format!("testdata/ holds no symbolic links: {PRICES} is one, so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again.")],
        );
        if !is_link(&s, PRICES).unwrap_or(false) {
            s.error(format!(
                "{PRICES} is no symbolic link after the update, which wrote in its place"
            ));
        }
        s.unlink(PRICES);
        s.unchanged(&before);
        s.done();
    });
}

/// The update's walk passes over no other corpus root, so it refuses a
/// symbolic link inside a nested corpus root's directory, outside that
/// root's own testdata/, where no normal run reports one: the
/// workspace-root corpus's check leaves the directory to that root's
/// check, which reads only its testdata/. That is strict on purpose. The
/// walk doesn't tell a corpus root a package checks from a corpus's
/// directory that is a corpus root too, where it would miss a link a write
/// goes through (TestUpdateLinkOtherRoot), so it passes over neither. The
/// nested root's own update walks only its testdata/, and passes.
#[test]
fn test_update_link_inner_root() {
    run("TestUpdateLinkInnerRoot", || {
        let mut s = sandbox("TestUpdateLinkInnerRoot", "strip");
        let inner = ChildRun {
            pkg: "inner",
            registration: "strip-inner",
            update: true,
        };
        s.write_package_tests(
            "inner",
            "a package, inner, whose corpus root is testdata/inner",
        );
        s.write(
            "testdata/inner/testdata/script/twice.txtar",
            b"A1 is twice B1, which inner prints with echo.\n-- in/do/out/values.txt --\nA1 6\n",
            "an archive of the corpus root testdata/inner",
        );
        s.write(
            "testdata/inner/README.txt",
            b"Notes on the corpus root testdata/inner.\n",
            "a file in the corpus root testdata/inner, outside its testdata/",
        );
        s.settle(&[STRIP_MODULE[0], STRIP_MODULE[1], inner]);
        let before = s.snapshot();
        if !s.link("testdata/inner/README.txt", "") {
            return;
        }
        let fix = "testdata/ holds no symbolic links: testdata/inner/README.txt is one, so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again.";
        let r = s.update("strip-a", &[]);
        s.fails(&r, &[fix]);
        let r = s.run("b", "strip-b", true, &[]);
        s.fails(&r, &[fix]);
        let r = s.run(inner.pkg, inner.registration, true, &[]);
        s.passes(&r);
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        let r = s.run(inner.pkg, inner.registration, false, &[]);
        s.passes(&r);
        s.unlink("testdata/inner/README.txt");
        s.unchanged(&before);
        s.done();
    });
}

/// ./b's normal run runs no root-package check, which reports any symbolic
/// link under testdata/. So its reads of its harness directory refuse one:
/// a link in place of prices's directory there, of its corpus's directory,
/// or of the harness directory itself fails the run, naming the link,
/// though what it links to is a copy of what it replaces. With the link
/// replaced, the run passes.
#[test]
fn test_read_linked_harness_dirs() {
    run("TestReadLinkedHarnessDirs", || {
        let mut s = sandbox("TestReadLinkedHarnessDirs", "strip");
        s.settle(&STRIP_MODULE);
        for rel in [
            "testdata/hypercase/rust/b/export/prices",
            "testdata/hypercase/rust/b/export",
            "testdata/hypercase/rust/b",
        ] {
            let before = s.snapshot();
            if !s.link(rel, "") {
                return;
            }
            let r = s.run("b", "strip-b", false, &[]);
            s.fails(
                &r,
                &[&format!("reading the files of {PRICES}: {rel} is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to")],
            );
            s.unlink(rel);
            s.unchanged(&before);
        }
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// Restores a directory's permissions when dropped, so the sandbox can
/// remove it: Go's t.Cleanup of os.Chmod.
struct Restore(std::path::PathBuf);

impl Drop for Restore {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

/// When the walk for symbolic links can't read a directory under the
/// corpus root's testdata/, the update can't tell whether a link is there,
/// and writes nothing, as for a link.
#[test]
fn test_update_unread_testdata() {
    use std::os::unix::fs::DirBuilderExt;
    run("TestUpdateUnreadTestdata", || {
        let mut s = sandbox("TestUpdateUnreadTestdata", "strip");
        s.settle(&STRIP_MODULE);
        s.write(
            OUTCOME,
            b"failed\n",
            "parse's outcome, wrong, which the root package's update writes again",
        );
        let before = s.snapshot();
        let locked = s.path("testdata/export/old");
        std::fs::DirBuilder::new()
            .mode(0o0)
            .create(&locked)
            .unwrap_or_else(|e| panic!("making {}: {e}", locked.display()));
        let _restore = Restore(locked.clone());
        if std::fs::read_dir(&locked).is_ok() {
            eprintln!("a directory with no permissions is still readable here");
            s.finish();
            return;
        }
        s.note("testdata/export/old is a directory that can't be read");
        let r = s.update("strip-a", &[]);
        s.fails(
            &r,
            &["reading testdata: open $SANDBOX/testdata/export/old: permission denied, so the update wrote nothing.\nFix what failed, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again."],
        );
        std::fs::remove_dir(&locked)
            .unwrap_or_else(|e| panic!("removing {}: {e}", locked.display()));
        s.unchanged(&before);
        s.done();
    });
}

/// A Cargo.toml with a workspace table in a corpus's directory makes the
/// directory a nested workspace's root to the walk the root-package check,
/// hypercase strip and the update share, which skips it. It is no archive,
/// so a run fails on it before any case runs, a normal run and an update,
/// which writes nothing, and the check and strip refuse it as the run does.
/// Go: TestGoModInCorpusDir, whose go.mod makes a nested module.
#[test]
fn test_go_mod_in_corpus_dir() {
    run("TestGoModInCorpusDir", || {
        let mut s = sandbox("TestGoModInCorpusDir", "strip");
        s.settle(&STRIP_MODULE);
        s.write(
            "testdata/export/Cargo.toml",
            b"[workspace]\n",
            "a Cargo.toml in a corpus's directory",
        );
        let want = "testdata/export/Cargo.toml is no archive a run reads: an archive's file name ends in .txtar, and Cargo.toml doesn't.\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it.";
        let r = s.normal("strip-a", &[]);
        s.fails(&r, &[want]);
        let before = s.snapshot();
        let r = s.update("strip-a", &[]);
        s.fails(&r, &[want]);
        s.unchanged(&before);
        let r = s.strip(&[]);
        if r.code != 1 {
            s.error(format!(
                "hypercase strip exited {}, not 1, with a Cargo.toml in a corpus's directory:\n{}",
                r.code, r.output
            ));
        }
        s.contains(
            &r,
            &["hypercase strip: testdata/export/Cargo.toml is no archive a run reads: an archive's file name ends in .txtar, and Cargo.toml doesn't. Nothing was removed."],
        );
        s.unchanged(&before);
        s.done();
    });
}
