// Ported from github.com/sdboyer/hypercase/strip/strip_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::{Selection, archive, plan, remove, without};
use crate::archive::{Archive, InputId, Section, TestId, parse};
use crate::internal::testutil::{TempDir, write};
use crate::toolchain::LANG;

/// An archive built to trick a strip that reads names loosely: a tree named
/// out, a path through a directory named via, hand-written variants named
/// out, perturbation and via, and a perturbation named in, beside ordinary
/// update-written sections at every level.
const TRICKY: &str = "A1 is twice B1, with names that read like an update's.
-- in/out/A1 --
=B1*2
-- in/sheet/via/B1 --
3
-- flaws --
circular
-- out/evaluate/go/outcome --
accepted
-- out/evaluate/go/values.txt --
A1 6
-- variant/out/about --
A variant named out, whose A1 is three times B1.
-- variant/out/in/out/A1 --
=B1*3
-- variant/out/out/evaluate/go/outcome --
accepted
-- variant/perturbation/about --
A variant named perturbation, with no A1.
-- variant/perturbation/delete --
out/A1
-- variant/perturbation/out/evaluate/go/outcome --
accepted
-- variant/via/about --
A variant named via, whose B1 is four.
-- variant/via/flaws --
circular
-- variant/via/in/sheet/via/B1 --
4
-- variant/via/via/import/go/sheet/A1 --
4
-- variant/via/out/import/go/outcome --
accepted
-- perturbation/in/go/in/sheet/A1 --
=A1
-- perturbation/in/go/delete --
out/A1
-- perturbation/in/go/via/import/go/sheet/A1 --
=A1
-- perturbation/in/go/out/evaluate/go/outcome --
stopped resolve
";

/// TRICKY's update-written sections, listed by hand, so the test doesn't
/// read them as strip does.
const TRICKY_UPDATE_WRITTEN: &[&str] = &[
    "out/evaluate/go/outcome",
    "out/evaluate/go/values.txt",
    "variant/out/out/evaluate/go/outcome",
    "variant/perturbation/out/evaluate/go/outcome",
    "variant/via/via/import/go/sheet/A1",
    "variant/via/out/import/go/outcome",
    "perturbation/in/go/in/sheet/A1",
    "perturbation/in/go/delete",
    "perturbation/in/go/via/import/go/sheet/A1",
    "perturbation/in/go/out/evaluate/go/outcome",
];

/// The names, owned.
fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|&n| n.to_owned()).collect()
}

/// How `after` differs from `before` less exactly the named sections:
/// every other section byte for byte, in its order, and the comment. Go:
/// stripped.
fn stripped(before: &Archive, after: &Archive, removed: &[&str]) -> Result<(), String> {
    if before.comment != after.comment {
        return Err(format!(
            "the comment changed: {:?}, then {:?}",
            String::from_utf8_lossy(&before.comment),
            String::from_utf8_lossy(&after.comment)
        ));
    }
    let want: Vec<Section> = before
        .sections
        .iter()
        .filter(|s| !removed.contains(&s.name.as_str()))
        .cloned()
        .collect();
    if want != after.sections {
        return Err(format!(
            "the sections are {}, not {}",
            names(&after.sections),
            names(&want)
        ));
    }
    Ok(())
}

/// Go: names.
fn names(ss: &[Section]) -> String {
    let ns: Vec<&str> = ss.iter().map(|s| s.name.as_str()).collect();
    format!("[{}]", ns.join(" "))
}

/// Writes the archives, by path under testdata/, in a temp dir, and
/// returns it. Go: corpusRoot.
pub(super) fn corpus_root(archives: &[(&str, &str)]) -> TempDir {
    let root = TempDir::new();
    for &(p, data) in archives {
        write(&root.join(&format!("testdata/{p}")), data.as_bytes());
    }
    root
}

/// Go: read.
#[track_caller]
pub(super) fn read(p: &str) -> Archive {
    parse(&std::fs::read(p).unwrap_or_else(|err| panic!("read {p}: {err}")))
}

/// Go: os.ReadFile, whose error the tests drop.
pub(super) fn read_file(p: &str) -> Vec<u8> {
    std::fs::read(p).unwrap_or_default()
}

/// strip removes exactly the update-written sections of an archive built
/// to trick it, by name alone, and leaves every other section byte for
/// byte, in its order. A strip that reads /out/ anywhere in a name as an
/// output fails the same comparison. Go: TestRecognition.
#[test]
fn test_recognition() {
    let before = parse(TRICKY.as_bytes());
    if let Err(ps) = before.check() {
        panic!("the tricky archive has problems of form: {ps:?}");
    }
    let root = corpus_root(&[("sheet/tricky.txtar", TRICKY)]);
    let p = root.join("testdata/sheet/tricky.txtar");
    let r = archive(root.path(), &p, &Selection::default()).unwrap_or_else(|err| panic!("{err}"));
    let mut problems = Vec::new();
    if r.removed != TRICKY_UPDATE_WRITTEN {
        problems.push(format!(
            "archive removed {:?}, not {TRICKY_UPDATE_WRITTEN:?}",
            r.removed
        ));
    }
    if !r.gaps.is_empty() {
        problems.push(format!(
            "archive left cases as marked, and no gap marks one: {:?}",
            r.gaps
        ));
    }
    if let Err(err) = stripped(&before, &read(&p), TRICKY_UPDATE_WRITTEN) {
        problems.push(err);
    }

    // The same comparison fails a strip that matches out/, via/ and
    // perturbation/ anywhere in a name.
    let loose: Vec<String> = before
        .sections
        .iter()
        .filter(|s| {
            let n = format!("/{}", s.name);
            n.contains("/out/") || n.contains("/via/") || n.contains("/perturbation/")
        })
        .map(|s| s.name.clone())
        .collect();
    if stripped(&before, &without(&before, &loose), TRICKY_UPDATE_WRITTEN).is_ok() {
        problems.push(format!(
            "a strip that matches /out/ anywhere in a name passes the comparison, removing {loose:?}"
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A perturbation's declined section is update-written, so strip removes it
/// with no selection and with its perturbation's, and leaves it for a
/// test's. Go: TestDeclined.
#[test]
fn test_declined() {
    const DATA: &str = "A1 refers to B1048576, on the sheet's last row.
-- in/sheet/A1 --
=B1048576
-- out/evaluate/go/outcome --
passed
-- perturbation/looped/go/declined --
the base states dangling, which looped neither gives nor keeps
-- perturbation/renamed/go/declined --
A1: B1048576 is on the last row, so it can't move down
";
    let cases: [(Selection, &[&str]); 3] = [
        (
            Selection::default(),
            &[
                "out/evaluate/go/outcome",
                "perturbation/looped/go/declined",
                "perturbation/renamed/go/declined",
            ],
        ),
        (
            Selection {
                perturbation: InputId::perturbation("looped", LANG.go),
                ..Selection::default()
            },
            &["perturbation/looped/go/declined"],
        ),
        (
            Selection {
                test: go_test("evaluate"),
                ..Selection::default()
            },
            &["out/evaluate/go/outcome"],
        ),
    ];
    let mut problems = Vec::new();
    for (sel, want) in &cases {
        let root = corpus_root(&[("sheet/last-row-ref.txtar", DATA)]);
        let p = root.join("testdata/sheet/last-row-ref.txtar");
        let r = archive(root.path(), &p, sel).unwrap_or_else(|err| panic!("{err}"));
        if r.removed != *want {
            problems.push(format!(
                "archive with {sel:?} removed {:?}, not {want:?}",
                r.removed
            ));
        }
        if let Err(err) = stripped(&parse(DATA.as_bytes()), &read(&p), want) {
            problems.push(format!("archive with {sel:?}: {err}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// An archive whose last section has no final newline reads as though it
/// had one, as txtar reads every archive. Stripping it leaves that
/// section's bytes as they read, and writes the archive in txtar's form,
/// which has the newline, as an update writes it. Go: TestFinalNewline.
#[test]
fn test_final_newline() {
    const UNENDED: &str = "A1 is 3.\n-- out/evaluate/go/outcome --\naccepted\n-- in/sheet/A1 --\n3";
    let root = corpus_root(&[("sheet/unended.txtar", UNENDED)]);
    let p = root.join("testdata/sheet/unended.txtar");
    let a = parse(UNENDED.as_bytes());
    let data = a.section("in/sheet/A1");
    assert!(
        data == Some(b"3\n".as_slice()),
        "in/sheet/A1 reads as {:?}, not {:?}",
        data.map(String::from_utf8_lossy),
        "3\n"
    );
    archive(root.path(), &p, &Selection::default()).unwrap_or_else(|err| panic!("{err}"));
    let got = read_file(&p);
    assert!(
        got == b"A1 is 3.\n-- in/sheet/A1 --\n3\n",
        "strip left:\n{:?}",
        String::from_utf8_lossy(&got)
    );
}

/// plan says what archive removes, and an archive with nothing to remove
/// gives an empty StripResult. Go: TestPlanWritesNothing, whose Plan takes
/// the archive unchecked.
#[test]
fn test_plan_writes_nothing() {
    let a = parse(TRICKY.as_bytes());
    let checked = a.check().unwrap_or_else(|ps| panic!("{ps:?}"));
    let mut problems = Vec::new();
    let r = plan(&checked, &Selection::default());
    if r.removed != TRICKY_UPDATE_WRITTEN {
        problems.push(format!(
            "plan removes {:?}, not {TRICKY_UPDATE_WRITTEN:?}",
            r.removed
        ));
    }
    let got = checked.archive().format();
    if got != TRICKY.as_bytes() {
        problems.push(format!(
            "plan changed the archive:\n{}",
            String::from_utf8_lossy(&got)
        ));
    }
    let hand = without(&a, &owned(TRICKY_UPDATE_WRITTEN));
    let hand = hand.check().unwrap_or_else(|ps| panic!("{ps:?}"));
    let r = plan(&hand, &Selection::default());
    if !r.removed.is_empty() || !r.gaps.is_empty() {
        problems.push(format!(
            "plan of an archive with only hand-written sections = {r:?}"
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A variant/* line of the base's gaps leaves a hand-written variant's
/// case whose failure is the base's, as the base's own line leaves the
/// base's, and removes one whose failure differs. Go: TestPlanShared.
#[test]
fn test_plan_shared() {
    let a = parse(
        br#"A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
parse/go A negative number is valid. Waits on sheets#3.
variant/* parse/go A negative number is valid. Waits on sheets#3.
-- out/parse/go/failure --
A1: unexpected "-"
-- out/parse/go/outcome --
failed
-- variant/doubled/about --
B1 doubles A1.
-- variant/doubled/in/sheet/B1 --
=A1*2
-- variant/doubled/out/parse/go/failure --
A1: unexpected "-"
-- variant/doubled/out/parse/go/outcome --
failed
-- variant/moved/about --
The number is in B1.
-- variant/moved/delete --
sheet/A1
-- variant/moved/in/sheet/B1 --
-3
-- variant/moved/out/parse/go/failure --
B1: unexpected "-"
-- variant/moved/out/parse/go/outcome --
failed
"#,
    );
    let checked = a.check().unwrap_or_else(|ps| panic!("{ps:?}"));
    let r = plan(&checked, &Selection::default());
    let want = vec![
        super::Gap {
            input: InputId::BASE,
            test: go_test("parse"),
            gaps: "gaps".to_owned(),
            line: 1,
            sections: owned(&["out/parse/go/failure", "out/parse/go/outcome"]),
        },
        super::Gap {
            input: InputId::variant("doubled"),
            test: go_test("parse"),
            gaps: "gaps".to_owned(),
            line: 2,
            sections: owned(&[
                "variant/doubled/out/parse/go/failure",
                "variant/doubled/out/parse/go/outcome",
            ]),
        },
    ];
    let mut problems = Vec::new();
    if r.gaps != want {
        problems.push(format!("plan leaves {:?}, want {want:?}", r.gaps));
    }
    let removed = [
        "variant/moved/out/parse/go/failure",
        "variant/moved/out/parse/go/outcome",
    ];
    if r.removed != removed {
        problems.push(format!("plan removes {:?}, want {removed:?}", r.removed));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
/// byte as it was. It refuses a hand-written name, one the archive lacks,
/// and one named twice, naming each, and writes nothing. Go: TestRemove.
#[test]
fn test_remove() {
    let root = corpus_root(&[("sheet/tricky.txtar", TRICKY)]);
    let p = root.join("testdata/sheet/tricky.txtar");
    let ns = owned(&[
        "variant/out/out/evaluate/go/outcome",
        "perturbation/in/go/in/sheet/A1",
    ]);
    remove(root.path(), &p, &ns).unwrap_or_else(|err| panic!("{err}"));
    let data = std::fs::read(&p).unwrap_or_else(|err| panic!("{err}"));
    let want = TRICKY
        .replace("-- variant/out/out/evaluate/go/outcome --\naccepted\n", "")
        .replace("-- perturbation/in/go/in/sheet/A1 --\n=A1\n", "");
    let mut problems = Vec::new();
    if data != want.as_bytes() {
        problems.push(format!(
            "remove left:\n{}\nwant:\n{want}",
            String::from_utf8_lossy(&data)
        ));
    }

    let cases: [(&[&str], &str); 5] = [
        (
            &["variant/out/in/out/A1"],
            "variant/out/in/out/A1 is hand-written, and only update-written sections are removed",
        ),
        (
            &["in/sheet/via/B1", "flaws"],
            "in/sheet/via/B1 is hand-written, and only update-written sections are removed; flaws is hand-written",
        ),
        (
            &["out/evaluate/go/stdout.txt"],
            "the archive has no section out/evaluate/go/stdout.txt",
        ),
        (
            &["out/evaluate/go/outcome", "out/evaluate/go/outcome"],
            "out/evaluate/go/outcome is named twice",
        ),
        (
            &[
                "out/evaluate/go/outcome",
                "variant/out/about",
                "perturbation/in/go/out/gone/go",
            ],
            "variant/out/about is hand-written, and only update-written sections are removed; the archive has no section perturbation/in/go/out/gone/go. Nothing was removed",
        ),
    ];
    for (ns, want) in cases {
        let r = remove(root.path(), &p, &owned(ns));
        if !r.as_ref().is_err_and(|err| err.to_string().contains(want)) {
            problems.push(format!(
                "remove({ns:?}) = {r:?}, want it refused with {want:?}"
            ));
        }
        let got = read_file(&p);
        if got != data {
            problems.push(format!(
                "a refused remove({ns:?}) wrote the archive:\n{}",
                String::from_utf8_lossy(&got)
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// archive and remove refuse an archive with problems of form, and a path
/// that is no archive of the corpus root, naming why, and write nothing. A
/// selection that names no test or perturbation by the naming rule is
/// refused too. Go: TestRefusals.
#[test]
fn test_refusals() {
    const NOTES: &str = "A1 is twice B1.\n-- in/sheet/A1 --\n=B1*2\n-- out/evaluate/go/outcome --\naccepted\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/notes --\nA note.\n";
    const TWICE: &str = "A1 is twice B1.\n-- in/sheet/A1 --\n=B1*2\n-- out/evaluate/go/outcome --\naccepted\n-- out/evaluate/go/outcome --\naccepted\n";
    let archives: BTreeMap<&str, &str> = [
        ("sheet/notes.txtar", NOTES),
        ("sheet/twice.txtar", TWICE),
        ("x.txtar", NOTES),
        ("sheet/old/y.txtar", NOTES),
        ("checks/z.txtar", NOTES),
        ("Sheet/a.txtar", NOTES),
        ("sheet/Bad.txtar", NOTES),
        ("sheet/notes.golden", NOTES),
    ]
    .into_iter()
    .collect();
    let root = corpus_root(&archives.iter().map(|(&p, &d)| (p, d)).collect::<Vec<_>>());
    let mut problems = Vec::new();
    for (path, want) in [
        (
            "sheet/notes.txtar",
            "the archive has problems of form, so no update writes it: variant/cycle/notes: notes is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, differences, via and out. Fix the archive by hand",
        ),
        (
            "sheet/twice.txtar",
            "the archive has problems of form, so no update writes it: out/evaluate/go/outcome: the section appears twice.",
        ),
        (
            "x.txtar",
            "an archive belongs in a corpus's directory, testdata/<corpus>/, and this one is directly in testdata/. Move it into one, or delete it",
        ),
        (
            "sheet/old/y.txtar",
            "an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/sheet/, so it is no input.",
        ),
        (
            "checks/z.txtar",
            "testdata/checks/ is reserved for corpus checks' findings, so no corpus has the directory.",
        ),
        (
            "Sheet/a.txtar",
            r#"the directory's name, "Sheet", breaks the naming rule"#,
        ),
        (
            "sheet/Bad.txtar",
            r#"the archive's name, "Bad", breaks the naming rule"#,
        ),
        (
            "sheet/notes.golden",
            "an archive's file name ends in .txtar, and notes.golden doesn't.",
        ),
    ] {
        let p = root.join(&format!("testdata/{path}"));
        let r = archive(root.path(), &p, &Selection::default());
        if !r.as_ref().is_err_and(|err| err.to_string().contains(want)) {
            problems.push(format!(
                "archive({path}) = {r:?}, want it refused with {want:?}"
            ));
        }
        let r = remove(root.path(), &p, &owned(&["out/evaluate/go/outcome"]));
        if !r.as_ref().is_err_and(|err| err.to_string().contains(want)) {
            problems.push(format!(
                "remove({path}) = {r:?}, want it refused with {want:?}"
            ));
        }
        let got = read_file(&p);
        if got != archives[path].as_bytes() {
            problems.push(format!(
                "a refused strip of {path} wrote it:\n{}",
                String::from_utf8_lossy(&got)
            ));
        }
    }
    let elsewhere = TempDir::new();
    let outside = elsewhere.join("testdata/sheet/x.txtar");
    let r = archive(root.path(), &outside, &Selection::default());
    if !r.as_ref().is_err_and(|err| {
        err.to_string()
            .contains("it is not under the corpus root's testdata/")
    }) {
        problems.push(format!("archive of a path outside the corpus root = {r:?}"));
    }
    let p = root.join("testdata/sheet/notes.txtar");
    for (sel, want) in [
        (
            Selection {
                test: TestId::new("out/evaluate", LANG.go),
                ..Selection::default()
            },
            r#"the test "out/evaluate/go" is no test, which is a test's name and the language"#,
        ),
        (
            Selection {
                test: TestId::new("variant", LANG.go),
                ..Selection::default()
            },
            r#"the test "variant/go" is no test, which is a test's name and the language"#,
        ),
        (
            Selection {
                test: TestId::new("evaluate", "Go"),
                ..Selection::default()
            },
            r#"the test "evaluate/Go" is no test, which is a test's name and the language"#,
        ),
        (
            Selection {
                perturbation: InputId::perturbation("Looped", LANG.go),
                ..Selection::default()
            },
            r#"the input "perturbation/Looped/go" is no perturbation's variant, which is the perturbation's name and the language"#,
        ),
        (
            Selection {
                perturbation: InputId::perturbation("looped", ""),
                ..Selection::default()
            },
            r#"the input "perturbation/looped/" is no perturbation's variant"#,
        ),
        (
            Selection {
                perturbation: InputId::variant("cycle"),
                ..Selection::default()
            },
            r#"the input "variant/cycle" is no perturbation's variant"#,
        ),
    ] {
        let r = archive(root.path(), &p, &sel);
        if !r.as_ref().is_err_and(|err| err.to_string().contains(want)) {
            problems.push(format!(
                "archive with {sel:?} = {r:?}, want it refused with {want:?}"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The test named `name` that Go's hypercase runs. Go: goTest.
fn go_test(name: &str) -> TestId {
    TestId::new(name, LANG.go)
}

/// The file converters, by Go's test, from pairs.
fn converters(ls: &[(&str, bool)]) -> Option<BTreeMap<TestId, bool>> {
    Some(ls.iter().map(|&(c, b)| (go_test(c), b)).collect())
}

/// A case of test_gap_via.
struct ViaCase {
    name: &'static str,
    converters: Option<BTreeMap<TestId, bool>>,
    /// The sections plan removes.
    removed: &'static [&'static str],
    /// The sections of resolve's marked case.
    resolve: &'static [&'static str],
}

/// A via/<test>/<lang>/… section is part of a marked case when
/// file_converters says the test is a file converter, or doesn't know the
/// test, and of no case when file_converters says it is no file converter:
/// then the section is removed, and the case's out/<test>/<lang>/… is
/// left. Go: TestGapVia, whose cases are subtests, named here in each
/// failure.
#[test]
fn test_gap_via() {
    let a = parse(
        b"A CSV that import makes a sheet of, with a via/ for resolve too.
-- in/csv/prices.csv --
A1,3
-- gaps --
import/go Keeps the price's currency. Waits on sheets#7.
resolve/go Names the cycle's cells. Waits on sheets#5.
-- via/import/go/sheet/A1 --
3
-- via/resolve/go/sheet/A1 --
3
-- out/import/go/outcome --
accepted
-- out/resolve/go/outcome --
accepted
",
    );
    let a = a
        .check()
        .unwrap_or_else(|ps| panic!("the archive has problems of form: {ps:?}"));
    let import_case = owned(&["via/import/go/sheet/A1", "out/import/go/outcome"]);
    let cases = [
        ViaCase {
            name: "known",
            converters: converters(&[("import", true), ("resolve", false)]),
            removed: &["via/resolve/go/sheet/A1"],
            resolve: &["out/resolve/go/outcome"],
        },
        ViaCase {
            name: "unknown",
            converters: None,
            removed: &[],
            resolve: &["via/resolve/go/sheet/A1", "out/resolve/go/outcome"],
        },
        ViaCase {
            name: "import alone",
            converters: converters(&[("import", true)]),
            removed: &[],
            resolve: &["via/resolve/go/sheet/A1", "out/resolve/go/outcome"],
        },
    ];
    let mut problems = Vec::new();
    for ViaCase {
        name,
        converters,
        removed,
        resolve,
    } in cases
    {
        for sel in [
            Selection {
                file_converters: converters.clone(),
                ..Selection::default()
            },
            Selection {
                test: go_test("resolve"),
                file_converters: converters.clone(),
                ..Selection::default()
            },
        ] {
            let r = plan(&a, &sel);
            if r.removed != removed {
                problems.push(format!(
                    "{name}: plan({sel:?}) removes {:?}, not {removed:?}",
                    r.removed
                ));
            }
            let gaps: BTreeMap<String, Vec<String>> = r
                .gaps
                .iter()
                .map(|g| (g.test.name().to_owned(), g.sections.clone()))
                .collect();
            let got = gaps.get("resolve").cloned().unwrap_or_default();
            if got != resolve {
                problems.push(format!(
                    "{name}: plan({sel:?}) leaves resolve's marked case {got:?}, not {resolve:?}"
                ));
            }
            if !sel.test.is_zero() {
                if gaps.contains_key("import") {
                    problems.push(format!(
                        "{name}: plan({sel:?}) leaves import's case, which the selection doesn't select"
                    ));
                }
            } else {
                let got = gaps.get("import").cloned().unwrap_or_default();
                if got != import_case {
                    problems.push(format!(
                        "{name}: plan({sel:?}) leaves import's marked case {got:?}, not {import_case:?}"
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A case's inputs file is one of its update-written sections: a marked case
/// keeps it with its other sections, and lists it among them, and a selection
/// that strips marked cases removes it, as one of a case no gap marks is
/// removed. Go: TestGapInputs.
#[test]
fn test_gap_inputs() {
    let a = parse(
        b"A sheet whose evaluate case a gap marks.
-- in/sheet/A1 --
3
-- gaps --
evaluate/go Prints A1 wrongly. Waits on sheets#3.
-- out/evaluate/go/inputs --
values.txt
  in/sheet/A1
-- out/evaluate/go/outcome --
accepted
-- out/evaluate/go/values.txt --
A1 3
-- out/list/go/files.txt --
1 file
-- out/list/go/inputs --
files.txt
  all inputs
-- out/list/go/outcome --
accepted
",
    );
    let a = a
        .check()
        .unwrap_or_else(|ps| panic!("the archive has problems of form: {ps:?}"));
    let evaluate = owned(&[
        "out/evaluate/go/inputs",
        "out/evaluate/go/outcome",
        "out/evaluate/go/values.txt",
    ]);
    let list = owned(&[
        "out/list/go/files.txt",
        "out/list/go/inputs",
        "out/list/go/outcome",
    ]);
    let both: Vec<String> = evaluate.iter().chain(&list).cloned().collect();
    let cases: [(Selection, &[String], &[String]); 4] = [
        (Selection::default(), &list, &evaluate),
        (
            Selection {
                test: go_test("evaluate"),
                ..Selection::default()
            },
            &[],
            &evaluate,
        ),
        (
            Selection {
                test: go_test("evaluate"),
                gaps: true,
                ..Selection::default()
            },
            &evaluate,
            &[],
        ),
        (
            Selection {
                gaps: true,
                ..Selection::default()
            },
            &both,
            &[],
        ),
    ];
    let mut problems = Vec::new();
    for (sel, removed, gaps) in &cases {
        let r = plan(&a, sel);
        if r.removed != *removed {
            problems.push(format!(
                "plan({sel:?}) removes {:?}, not {removed:?}",
                r.removed
            ));
        }
        let got: Vec<String> = r.gaps.iter().flat_map(|g| g.sections.clone()).collect();
        if got != *gaps {
            problems.push(format!(
                "plan({sel:?}) leaves the marked cases' sections {got:?}, not {gaps:?}"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
