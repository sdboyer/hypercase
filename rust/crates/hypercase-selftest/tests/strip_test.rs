// Ported from github.com/sdboyer/hypercase/strip_test.go (14b8f25f).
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
use hypercase::internal::root::{CorpusRoot, parse_corpus_root, parse_pkg};
use hypercase::toolchain::LANG;
use hypercase_selftest::closings::rust_test;
use hypercase_selftest::sandbox::{drop_sections, insert, r#move, set};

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

/// Leaves files that no update removes: a removed test's sections, a
/// dropped perturbation's, a dropped file converter's, an output the run no
/// longer produces, and a findings file no check writes. Go: stale.
fn stale(s: &mut Sandbox) {
    s.edit(PRICES, "a removed test's sections", |a| {
        set("out/nutrition/rust/outcome", "passed\n")(a);
        set("variant/doubled/out/nutrition/rust/outcome", "passed\n")(a);
    });
    s.edit(
        PRICES,
        "a dropped perturbation's sections",
        set("perturbation/gone/rust/in/import/out/quote/A1", "3\n"),
    );
    s.edit(
        PRICES,
        "a dropped file converter's product",
        set("via/gone/rust/quote/A1", "3\n"),
    );
    s.edit(
        PRICES,
        "an output list no longer produces",
        set("out/list/rust/old.txt", "stale\n"),
    );
    s.write(
        "b/testdata/checks/old.txt",
        b"export/prices old\n",
        "a findings file no check writes",
    );
}

/// The sections [`stale`] leaves. Go: staleSections.
const STALE_SECTIONS: &[(&str, &str)] = &[
    ("out/nutrition/rust/outcome", "passed\n"),
    ("variant/doubled/out/nutrition/rust/outcome", "passed\n"),
    ("perturbation/gone/rust/in/import/out/quote/A1", "3\n"),
    ("via/gone/rust/quote/A1", "3\n"),
    ("out/list/rust/old.txt", "stale\n"),
];

/// Runs the hypercase strip command with `args`, given as owned strings,
/// as [`printed_strip`] gives them.
fn strip_args(s: &mut Sandbox, args: &[String]) -> Run {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    s.strip(&args)
}

/// Strip, then the workspace's update until it changes nothing, reaches
/// what the update reaches from the archives' hand-written sections alone,
/// the fixture as committed: every archive, registry and findings file is
/// byte for byte the same. The stale files a person left, which the update
/// alone leaves in place, are gone.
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
        alone.has_sections(PRICES, STALE_SECTIONS, &[]);
        if !alone.exists("b/testdata/checks/old.txt") {
            alone.error("the update removed b/testdata/checks/old.txt");
        }

        let mut s = sandbox("TestStripRegenerates", "strip");
        s.note("two other copies of the fixture: one updated as it is committed, the fresh copy, and one left stale like this one and updated alone, which keeps the stale files");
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

/// Once the perturbation louder is dropped, the root-package check's message
/// for its sections names hypercase strip --perturbation louder, then the
/// update. Running them leaves the check passing.
#[test]
fn test_strip_root_check() {
    run("TestStripRootCheck", || {
        let mut s = sandbox("TestStripRootCheck", "strip");
        s.settle(&STRIP_MODULE);
        let plain = [child("", "strip-a-plain"), child("b", "strip-b-plain")];
        s.note("louder is dropped from the export type");
        s.settle(&plain);
        let r = s.normal("strip-a-plain", &[]);
        s.fails(
            &r,
            &[
                "testdata/export/prices.txtar: no registry claims perturbation/louder/rust/in/import/out/evaluate/out/values.txt, ",
                ": no corpus type of testdata/export/ in a rust registry lists a perturbation named louder.\nIf a perturbation should make the variant, list it in its corpus type's Perturbations. If not, run hypercase strip --root . --perturbation louder/rust at the workspace root.",
            ],
        );
        let args = s.printed_strip(
            &r,
            &[
                "--perturbation",
                &InputId::perturbation("louder", LANG.rust).name_and_lang(),
            ],
        );
        let r = strip_args(&mut s, &args);
        s.passes(&r);
        s.settle(&plain);
        s.has_sections(PRICES, &[], &["perturbation/louder/rust/"]);
        let r = s.normal("strip-a-plain", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b-plain", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// via/ sections no file converter claims, as in TestChainRootCheck:
/// via/nobody/…, of no test, and via/parse/…, of parse, a converter whose
/// product is a stage, whose case a gap marks. The root-package
/// check's messages name hypercase strip --test nobody and --test parse,
/// then the update. Running them leaves the check passing: via/parse/… is
/// part of no case, so strip removes it, and leaves the out/parse/… of
/// parse's known gap.
#[test]
fn test_strip_root_check_via() {
    run("TestStripRootCheckVia", || {
        let mut s = sandbox("TestStripRootCheckVia", "strip");
        s.edit(
            PRICES,
            "a known gap in parse's case, whose test fails on prices and its louder variant",
            |a| mark_parse(a, false),
        );
        s.settle(&STRIP_MODULE);
        s.edit(PRICES, "products no file converter makes", |a| {
            insert("via/nobody/rust/quote/A1", "3\n", "out/")(a);
            insert("via/parse/rust/quote/A1", "3\n", "out/")(a);
            insert(
                "variant/doubled/via/nobody/rust/quote/A1",
                "3\n",
                "variant/doubled/out/",
            )(a);
        });
        let update = " at the workspace root. It removes ";
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[
                &format!("testdata/export/prices.txtar: no registry claims via/nobody/rust/quote/A1 and variant/doubled/via/nobody/rust/quote/A1: no rust file converter named nobody runs over the corpus export.\nIf a file converter should write them, register it. If not, run hypercase strip --root . --test nobody/rust{update}nobody/rust's sections"),
                &format!("testdata/export/prices.txtar: no registry claims via/parse/rust/quote/A1: no rust file converter named parse runs over the corpus export.\nIf a file converter should write them, register it. If not, run hypercase strip --root . --test parse/rust{update}parse/rust's sections"),
            ],
        );
        let parse = s.printed_strip(&r, &["--test", &rust_test("parse").to_string()]);
        let nobody = s.printed_strip(&r, &["--test", &rust_test("nobody").to_string()]);
        let r = strip_args(&mut s, &nobody);
        s.passes(&r);
        let r = strip_args(&mut s, &parse);
        s.passes(&r);
        s.contains(
            &r,
            &["testdata/export/prices.txtar: left the case parse/rust, which the gap on line 1 of gaps marks; hypercase strip --test parse/rust --gaps strips it, and parse/rust's other marked cases\n"],
        );
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        s.has_sections(
            PRICES,
            &[],
            &[
                "via/nobody/rust/",
                "via/parse/rust/",
                "variant/doubled/via/nobody/rust/",
            ],
        );
        if archive::parse(&s.read(PRICES))
            .section("out/parse/rust/outcome")
            .is_none()
        {
            let text = String::from_utf8_lossy(&s.read(PRICES)).into_owned();
            s.error(format!("strip removed parse's known gap:\n{text}"));
        }
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// Sets up TestStripRootCheckViaFileDisagree and
/// TestStripRootCheckViaUntested: a via/parse/… in parse's case, which a
/// gap marks, as in TestStripRootCheckVia, and a registry at `reg`, a
/// copy of ./b's that records its own package as its harness's directory,
/// and parse, which ./b uses, as a file converter, where the root package,
/// its owner, records none. One registry that says parse is a file
/// converter is enough for strip to read the via/ as part of the marked
/// case, and leave it. Go: viaDisputed.
fn via_disputed(test: &str, reg: &str, variant: bool) -> Sandbox {
    let mut s = sandbox(test, "strip");
    s.edit(
        PRICES,
        "a known gap in parse's case, whose test fails on prices and its louder variant",
        |a| mark_parse(a, variant),
    );
    s.settle(&STRIP_MODULE);
    let b = "b/testdata/hypercase.json";
    let mut g = registry::parse(&s.read(b)).unwrap_or_else(|e| panic!("{e}"));
    let i = g.converters.iter().position(|l| l.name == "parse");
    let Some(i) = i.filter(|&i| !g.converters[i].owned && !g.converters[i].file) else {
        panic!(
            "{b} records no parse that b uses and that is no file converter:\n{}",
            String::from_utf8_lossy(&s.read(b))
        );
    };
    g.converters[i].file = true;
    let dir = jenny::fs::dir(&jenny::fs::dir(reg));
    g.harness = parse_pkg(&dir).unwrap_or_else(|e| panic!("{e}"));
    s.write(
        reg,
        &g.marshal(),
        "a copy of b's registry, recording its own package and parse as a file converter",
    );
    s.edit(
        PRICES,
        "a product parse doesn't make, in parse's case, which a gap marks",
        insert("via/parse/rust/quote/A1", "3\n", "out/"),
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

/// Strip's line for parse's known gap, which it leaves, with its via/
/// while a registry says parse is a file converter. Go: viaLeft.
const VIA_LEFT: &str = "testdata/export/prices.txtar: left the case parse/rust, which the gap on line 1 of gaps marks; hypercase strip --test parse/rust --gaps strips it, and parse/rust's other marked cases\n";

/// ./b's registry records parse as a file converter ([`via_disputed`]), and
/// the root package's records it as none. The registries disagree, which
/// fails the normal run, and the run says to run the update; it says
/// nothing of via/parse/…, since no check can tell yet whether the gap that
/// marks parse's case keeps strip from it. Strip, run then, refuses the
/// registries too, and removes nothing. The update ends the disagreement,
/// and then the message for via/parse/… says to strip, and no gap keeps
/// strip from the section, since parse is no file converter. Strip removes
/// it and leaves parse's known gap, gap and all, and the update then leaves
/// the check passing.
#[test]
fn test_strip_root_check_via_file_disagree() {
    run("TestStripRootCheckViaFileDisagree", || {
        let mut s = via_disputed(
            "TestStripRootCheckViaFileDisagree",
            "b/testdata/hypercase.json",
            false,
        );
        let claims = "testdata/export/prices.txtar: no registry claims via/parse/rust/quote/A1: no rust file converter named parse runs over the corpus export.\nIf a file converter should write them, register it. If not, ";
        let disagree = "the registries of the workspace-root corpus disagree: the registries that own or use the converter parse/rust differ in file:\n  file:\n    .: false\n    ./b: true\n";
        let r = s.normal("strip-a", &[]);
        s.fails(&r, &[disagree]);
        s.lacks(&r, &["no registry claims", "remove the gap"]);
        let before = s.snapshot();
        let r = s.strip(&["--test", &rust_test("parse").to_string()]);
        s.fails(
            &r,
            &[
                &format!("hypercase strip: {disagree}"),
                "Nothing was removed. End each disagreement as it says, then run hypercase strip --test parse/rust again.",
            ],
        );
        s.unchanged(&before);

        s.note("run the update, as the disagreement says");
        s.settle(&STRIP_MODULE);
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[&format!(
                "{claims}run hypercase strip --root . --test parse/rust at the workspace root."
            )],
        );
        s.lacks(&r, &["differ in file", "remove the gap"]);
        let args = s.printed_strip(&r, &["--test", &rust_test("parse").to_string()]);
        let r = strip_args(&mut s, &args);
        s.passes(&r);
        s.contains(&r, &[VIA_LEFT]);
        let gaps = via_gaps();
        s.has_sections(PRICES, &[("gaps", gaps.as_str())], &["via/parse/rust/"]);
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        s.has_sections(PRICES, &[("gaps", gaps.as_str())], &["via/parse/rust/"]);
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// c, a package with no tests, holds a registry that records parse as a
/// file converter ([`via_disputed`]), and the hand-written variant doubled
/// holds a via/parse/… too, in its parse case, which its own gap marks. The
/// run refuses c's registry, saying to delete it, and the root-package
/// check, which would report the via/ sections, doesn't run. Strip reads
/// every registry, refuses c's too, and removes nothing. With c's registry
/// deleted, the check's message says to strip, and no gap keeps strip from
/// the sections. Strip removes them and leaves both known gaps and their
/// entries in gaps, and the update then leaves the check passing.
#[test]
fn test_strip_root_check_via_untested() {
    run("TestStripRootCheckViaUntested", || {
        let mut s = via_disputed(
            "TestStripRootCheckViaUntested",
            "c/testdata/hypercase.json",
            true,
        );
        s.edit(
            PRICES,
            "a product parse doesn't make, in the variant's parse case, which its gap marks",
            insert(
                "variant/doubled/via/parse/rust/quote/A1",
                "6\n",
                "variant/doubled/out/",
            ),
        );
        let claims = "testdata/export/prices.txtar: no registry claims via/parse/rust/quote/A1 and variant/doubled/via/parse/rust/quote/A1: no rust file converter named parse runs over the corpus export.\nIf a file converter should write them, register it. If not, ";
        let variant_left = "testdata/export/prices.txtar: left the case variant/doubled/parse/rust, which the gap on line 1 of variant/doubled/gaps marks; hypercase strip --test parse/rust --gaps strips it, and parse/rust's other marked cases\n";
        let root_gaps = via_gaps();
        let gaps = [
            ("gaps", root_gaps.as_str()),
            ("variant/doubled/gaps", VIA_GAP),
        ];
        let r = s.normal("strip-a", &[]);
        s.fails(&r, &[&untested_refusal("c/testdata/hypercase.json")]);
        s.lacks(
            &r,
            &["no registry claims", "differ in file", "remove the gap"],
        );
        let r = s.strip(&["--test", &rust_test("parse").to_string()]);
        s.fails(
            &r,
            &[&format!(
                "c/testdata/hypercase.json is a registry, and {UNTESTED_WHY}. Nothing was removed."
            )],
        );
        s.has_sections(
            PRICES,
            &[
                ("via/parse/rust/quote/A1", "3\n"),
                ("variant/doubled/via/parse/rust/quote/A1", "6\n"),
            ],
            &[],
        );

        s.remove(
            "c/testdata/hypercase.json",
            "delete c's registry, as its failure says",
        );
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[&format!(
                "{claims}run hypercase strip --root . --test parse/rust at the workspace root."
            )],
        );
        s.lacks(&r, &["remove the gap"]);
        let args = s.printed_strip(&r, &["--test", &rust_test("parse").to_string()]);
        let r = strip_args(&mut s, &args);
        s.passes(&r);
        s.contains(&r, &[VIA_LEFT, variant_left]);
        s.has_sections(
            PRICES,
            &gaps,
            &["via/parse/rust/", "variant/doubled/via/parse/rust/"],
        );
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        s.has_sections(
            PRICES,
            &gaps,
            &["via/parse/rust/", "variant/doubled/via/parse/rust/"],
        );
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// The workspace root's registry is stale, and records another corpus
/// root, step09, whose archive holds the same out/nobody/… as the
/// workspace-root corpus's. A strip at the workspace root with no -root
/// reads that registry, and strips step09. So the root-package check's
/// strip command names the workspace-root corpus with -root: run as
/// printed, it strips that corpus's sections, and leaves step09's.
#[test]
fn test_strip_root_check_names_root() {
    run("TestStripRootCheckNamesRoot", || {
        let mut s = sandbox("TestStripRootCheckNamesRoot", "strip");
        s.settle(&STRIP_MODULE);
        let reg = "testdata/hypercase.json";
        let step09 = format!("step09/{PRICES}");
        let section = "out/nobody/rust/outcome";
        let mut g = registry::parse(&s.read(reg)).unwrap_or_else(|e| panic!("{e}"));
        g.corpus_root = must_root("step09");
        s.write(
            reg,
            &g.marshal(),
            "the workspace root's registry, recording another corpus root, step09",
        );
        let data = s.read(PRICES);
        s.write(&step09, &data, "a copy of prices under step09");
        for p in [PRICES, step09.as_str()] {
            s.edit(
                p,
                "a removed test's outcome",
                insert(section, "passed\n", "out/parse/rust/"),
            );
        }
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &["testdata/export/prices.txtar: no registry claims out/nobody/rust/outcome: no rust test named nobody runs over the corpus export.\nIf a test should write them, register the test. If not, run hypercase strip "],
        );
        let args = s.printed_strip(&r, &["--test", &rust_test("nobody").to_string()]);
        let r = strip_args(&mut s, &args);
        s.passes(&r);
        if archive::parse(&s.read(PRICES)).section(section).is_some() {
            let text = String::from_utf8_lossy(&s.read(PRICES)).into_owned();
            s.error(format!(
                "the printed strip left {section} in {PRICES}:\n{text}"
            ));
        }
        if archive::parse(&s.read(&step09)).section(section).is_none() {
            let text = String::from_utf8_lossy(&s.read(&step09)).into_owned();
            s.error(format!("the printed strip removed {section} from {step09}, under the corpus root the registry records:\n{text}"));
        }
        s.done();
    });
}

/// Sections of tests whose names break the naming rule, out/Old/…,
/// out/my test/… and a product, via/Old/…, and of tests with the reserved
/// names, out/variant/… and a product, via/perturbation/…, which an
/// archive may hold and no test can have. hypercase strip refuses them as
/// --test, and the update leaves them. So the root-package check's messages
/// for them say to delete them by hand, or to run strip with no flags,
/// which removes every section an update writes. Either way, they leave the
/// check passing. Go: TestStripRootCheckRefusedName, whose subtests are
/// by-hand and strip.
fn strip_root_check_refused_name(how: &str) {
    let test = format!("TestStripRootCheckRefusedName/{how}");
    let mut s = sandbox(&test, "strip");
    s.settle(&STRIP_MODULE);
    s.edit(
        PRICES,
        "outcomes and products of tests whose names break the naming rule, or are reserved",
        |a| {
            insert("via/Old/rust/quote/A1", "3\n", "via/")(a);
            insert("via/perturbation/rust/quote/A1", "3\n", "via/")(a);
            insert("out/Old/rust/outcome", "passed\n", "out/")(a);
            insert("out/my test/rust/outcome", "passed\n", "out/parse/rust/")(a);
            insert("out/variant/rust/outcome", "passed\n", "out/parse/rust/")(a);
            *a = a.place();
        },
    );
    let none = ", and none can, since the name breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter.\n";
    let reserved = |name: &str| {
        format!(
            ", and none can, since the name {name} is reserved: an input's subtests name its variants {}/<name> and {}/<name>/<lang>.\n",
            archive::VARIANT,
            archive::PERTURBATION
        )
    };
    let advice = "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace leaves them in place. Delete them by hand, or run hypercase strip --root . at the workspace root: with no flags, it removes every section an update writes but those of cases a gap marks, from every archive under the workspace-root corpus, and the registries and findings files of the root, and lists what it leaves. Then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace until it changes nothing, and read what it reports.";
    let r = s.normal("strip-a", &[]);
    s.fails(
        &r,
        &[
            &format!("testdata/export/prices.txtar: no registry claims out/Old/rust/outcome: no rust test named Old runs over the corpus export{none}{advice}"),
            &format!("testdata/export/prices.txtar: no registry claims out/my test/rust/outcome: no rust test named my test runs over the corpus export{none}{advice}"),
            &format!("testdata/export/prices.txtar: no registry claims via/Old/rust/quote/A1: no rust file converter named Old runs over the corpus export{none}{advice}"),
            &format!(
                "testdata/export/prices.txtar: no registry claims out/variant/rust/outcome: no rust test named variant runs over the corpus export{}{advice}",
                reserved(archive::VARIANT)
            ),
            &format!(
                "testdata/export/prices.txtar: no registry claims via/perturbation/rust/quote/A1: no rust file converter named perturbation runs over the corpus export{}{advice}",
                reserved(archive::PERTURBATION)
            ),
        ],
    );
    s.lacks(
        &r,
        &[
            "--test Old",
            "--test my test",
            "--test variant",
            "--test perturbation",
            "register",
        ],
    );
    for name in ["Old", "my test", archive::VARIANT, archive::PERTURBATION] {
        let test = rust_test(name).to_string();
        let got = s.strip(&["--root", ".", "--test", &test]);
        if got.code != 2 {
            s.error(format!(
                "hypercase strip --test {test:?} exited {}, not 2, for a name no test can have:\n{}",
                got.code, got.output
            ));
        }
    }
    s.settle(&STRIP_MODULE);
    s.has_sections(
        PRICES,
        &[
            ("out/Old/rust/outcome", "passed\n"),
            ("out/my test/rust/outcome", "passed\n"),
            ("via/Old/rust/quote/A1", "3\n"),
            ("out/variant/rust/outcome", "passed\n"),
            ("via/perturbation/rust/quote/A1", "3\n"),
        ],
        &[],
    );

    if how == "by-hand" {
        s.edit(PRICES, "delete them by hand, as the messages say", |a| {
            drop_sections("via/Old/rust/")(a);
            drop_sections("via/perturbation/rust/")(a);
            drop_sections("out/Old/rust/")(a);
            drop_sections("out/my test/rust/")(a);
            drop_sections("out/variant/rust/")(a);
        });
    } else {
        let r = s.normal("strip-a", &[]);
        let args = s.printed_strip(&r, &[]);
        let r = strip_args(&mut s, &args);
        s.passes(&r);
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        for sec in [
            "via/Old/rust/quote/A1",
            "via/perturbation/rust/quote/A1",
            "out/Old/rust/outcome",
            "out/my test/rust/outcome",
            "out/variant/rust/outcome",
        ] {
            if archive::parse(&s.read(PRICES)).section(sec).is_some() {
                s.error(format!(
                    "the strip with no flags, then the update, left {sec} in {PRICES}"
                ));
            }
        }
    }
    let r = s.normal("strip-a", &[]);
    s.passes(&r);
    let r = s.run("b", "strip-b", false, &[]);
    s.passes(&r);
    s.done();
}

#[test]
fn test_strip_root_check_refused_name_by_hand() {
    run("TestStripRootCheckRefusedName/by-hand", || {
        strip_root_check_refused_name("by-hand")
    });
}

#[test]
fn test_strip_root_check_refused_name_strip() {
    run("TestStripRootCheckRefusedName/strip", || {
        strip_root_check_refused_name("strip")
    });
}

/// An archive whose name breaks the naming rule, Bad.txtar, fails the run
/// before any case runs, and hypercase strip refuses it in the same words,
/// and removes nothing. The run names no strip for a section no registry
/// claims in it. Renamed, it is an archive, and the root-package check
/// names the strip that removes the section.
#[test]
fn test_strip_root_check_refused_archive() {
    run("TestStripRootCheckRefusedArchive", || {
        let mut s = sandbox("TestStripRootCheckRefusedArchive", "strip");
        s.settle(&STRIP_MODULE);
        let (bad, renamed) = ("testdata/export/Bad.txtar", "testdata/export/copy.txtar");
        let data = s.read(PRICES);
        s.write(
            bad,
            &data,
            "a copy of prices, under a name that breaks the naming rule",
        );
        s.edit(
            bad,
            "a removed test's outcome",
            insert("out/nobody/rust/outcome", "passed\n", "out/parse/rust/"),
        );
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &["testdata/export/Bad.txtar is no archive a run reads: the archive's name, \"Bad\", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, so none of its cases run, and no update writes it.\nRename the archive."],
        );
        s.lacks(&r, &["no registry claims", "hypercase strip"]);
        let before = s.read(bad);
        let got = s.strip(&["--root", ".", "--test", &rust_test("nobody").to_string()]);
        if got.code != 1 {
            s.error(format!(
                "hypercase strip --test nobody/rust exited {}, not 1, where a corpus has an archive it refuses:\n{}",
                got.code, got.output
            ));
        }
        s.same(bad, &before);

        let data = s.read(bad);
        s.write(renamed, &data, "the archive renamed, as the message says");
        s.remove(bad, "");
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &["testdata/export/copy.txtar: no registry claims out/nobody/rust/outcome: no rust test named nobody runs over the corpus export."],
        );
        let args = s.printed_strip(&r, &["--test", &rust_test("nobody").to_string()]);
        let r = strip_args(&mut s, &args);
        s.passes(&r);
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        s.has_sections(renamed, &[], &["out/nobody/rust/"]);
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// import's jenny now fails on prices, an error on an export that states no
/// flaw import reads, so import's test fails the case, and the case
/// still holds the files it wrote when its test passed. No update writes a
/// case whose test fails, so the update leaves them. hypercase strip
/// --test import/rust removes them, and the update then writes nothing for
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
        let a = archive::parse(&s.read(PRICES));
        for name in ["out/import/rust/outcome", "via/import/rust/quote/A1"] {
            if a.section(name).is_some() {
                let text = String::from_utf8_lossy(&s.read(PRICES)).into_owned();
                s.error(format!(
                    "the update wrote {name} for import's failing case:\n{text}"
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
            &["out/parse/rust/outcome differs (-golden +got):\n- passed\n+ stopped import\n"],
        );
        let r = s.run("b", "strip-b", false, &[]);
        s.fails(
            &r,
            &[
                "out/evaluate/rust/outcome differs (-golden +got):\n- passed\n+ stopped import\n",
                "out/list/rust/outcome differs (-golden +got):\n- passed\n+ stopped import\n",
                "converting stopped at import, on list's path, where the converter has no committed outcome, out/import/rust/outcome, which a normal run reads.",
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
/// a corpus's directory, an archive, testdata/checks/, nothing, itself, or
/// testdata/ itself, naming a directory, nothing, itself or a file. It
/// fails once for several links, naming them all. Strip refuses to run,
/// with the same reason, and removes nothing. With the links replaced, the
/// check passes.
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
            one(&[("testdata/checks", "")]),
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
            s.contains(
                &r,
                &[&format!(
                    "hypercase strip: {why} Nothing was removed.\n{fix}, then run hypercase strip again."
                )],
            );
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
/// the sandbox held. Go: TestUpdateLinks's file.
#[derive(Clone)]
struct File {
    data: Vec<u8>,
    why: &'static str,
}

/// Writes `f` at `rel`, noting why, unless the sandbox holds it already.
fn put(s: &mut Sandbox, rel: &str, f: &File) {
    if s.read(rel) != f.data {
        s.write(rel, &f.data, f.why);
    }
}

/// An update writes nothing when its walk finds a symbolic link under the
/// corpus root's testdata/. Every write there would go through it, outside
/// the corpus root or in the link's place, and the root-package check runs
/// in normal runs alone. So the update refuses at its start, the root
/// package's and another's alike, whatever the link names and whatever the
/// update has to write: an archive, the root package's registry, or
/// nothing. It fails with the check's reason, and leaves the corpus root
/// and the link's target as they were, with no lock file in either. With
/// the link replaced, each update writes what it has to.
#[test]
fn test_update_links() {
    run("TestUpdateLinks", || {
        let mut s = sandbox("TestUpdateLinks", "strip");
        s.settle(&STRIP_MODULE);
        let reg = "testdata/hypercase.json";
        let (settled, settled_reg) = (s.read(PRICES), s.read(reg));
        let (mut stale_a, mut stale_b) = (archive::parse(&settled), archive::parse(&settled));
        r#move("out/parse/rust/outcome", "out/import/rust/")(&mut stale_a);
        set("out/evaluate/rust/values.txt", "a1 0\nb1 0\n")(&mut stale_b);
        let archive_a = File {
            data: stale_a.format(),
            why: "parse's outcome, out of its place, where the root package's update puts it back",
        };
        let archive_b = File {
            data: stale_b.format(),
            why: "evaluate's values, wrong, which ./b's update writes again",
        };
        let archive_ok = File {
            data: settled.clone(),
            why: "the archive as the updates leave it",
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
        s.remove(
            "testdata/.hypercase.lock",
            "the lock, which the update takes to write an archive",
        );
        let fix = ", so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again.";
        let export = "testdata/ holds no symbolic links: testdata/export is one";
        let prices = format!("testdata/ holds no symbolic links: {PRICES} is one");
        let td = "testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none";
        // Each link: where it is, what it names, the update, prices as the
        // update reads it, the root package's registry, and the reason.
        for (rel, target, update, archive, registry, why) in [
            ("testdata/export", "", a, &archive_a, &reg_ok, export),
            (PRICES, "", a, &archive_a, &reg_ok, prices.as_str()),
            ("testdata", "", a, &archive_a, &reg_ok, td),
            ("testdata/export", "", a, &archive_ok, &reg_ok, export),
            (
                "testdata/export",
                "../shared/missing",
                a,
                &archive_a,
                &reg_ok,
                export,
            ),
            ("testdata", "", a, &archive_ok, &reg_stale, td),
            ("testdata/export", "", b, &archive_b, &reg_ok, export),
        ] {
            put(&mut s, PRICES, archive);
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
        put(&mut s, PRICES, &archive_a);
        put(&mut s, reg, &reg_stale);
        let r = s.update("strip-a", &[]);
        s.passes(&r);
        s.same(PRICES, &settled);
        s.same(reg, &settled_reg);
        put(&mut s, PRICES, &archive_b);
        let r = s.run(b.pkg, b.registration, true, &[]);
        s.passes(&r);
        s.same(PRICES, &settled);
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A registry in a package with no tests, c, records another corpus root,
/// testdata/export, a corpus's directory of the workspace-root corpus. The
/// root-package check leaves that directory to that root's check, which no
/// package runs, but a run refuses a symbolic link in a corpus's directory
/// it reads, so a normal run fails on one in place of an archive there.
/// The update's walk skips no other corpus root, so the update refuses the
/// link too and writes nothing, where it would write the archive in the
/// link's place.
#[test]
fn test_update_link_other_root() {
    run("TestUpdateLinkOtherRoot", || {
        let mut s = sandbox("TestUpdateLinkOtherRoot", "strip");
        s.settle(&STRIP_MODULE);
        let other = registry::Registry {
            lang: LANG.rust.to_owned(),
            corpus_root: must_root("testdata/export"),
            ..registry::Registry::default()
        };
        s.write(
            "c/testdata/hypercase.json",
            &other.marshal(),
            "a registry of another corpus root, testdata/export, in a package with no tests",
        );
        s.edit(
            PRICES,
            "parse's outcome, out of its place, where the update puts it back",
            r#move("out/parse/rust/outcome", "out/import/rust/"),
        );
        s.remove(
            "testdata/.hypercase.lock",
            "the lock, which the update takes to write an archive",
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

/// The update's walk skips no other corpus root, so it refuses a symbolic
/// link inside a nested corpus root's directory, outside that root's own
/// testdata/, where no normal run reports one: the workspace-root corpus's
/// check leaves the directory to that root's check, which reads only its
/// testdata/. That is strict on purpose. The walk can't tell a corpus root
/// a package checks from one a stray registry records, where it would miss
/// a link a write goes through (TestUpdateLinkOtherRoot), so it skips
/// neither. The nested root's own update walks only its testdata/, and
/// passes.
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
        s.edit(
            PRICES,
            "parse's outcome, out of its place, where the update puts it back",
            r#move("out/parse/rust/outcome", "out/import/rust/"),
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

/// The corpus root `s`, which the test states. Go: mustRoot.
fn must_root(s: &str) -> CorpusRoot {
    parse_corpus_root(s).expect("the test states a corpus root")
}
