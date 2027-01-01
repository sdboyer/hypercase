// Ported from github.com/sdboyer/hypercase/internal/strip/strip_test.go (12761b75).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::{File, Gap, Selection, plan};
use crate::archive::{Archive, InputId, TestId, parse, parse_member};
use crate::toolchain::LANG;

/// An archive built to trick a selection that reads names loosely: a tree
/// named out, a path through a directory named via, hand-written variants
/// named out, perturbation and via, and a perturbation named in, beside
/// ordinary update-written sections at every level, as a reader merges them
/// with the archive.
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
-- perturbation/in/go/declined --
the base states dangling, which in neither gives nor keeps
-- perturbation/in/go/via/import/go/sheet/A1 --
=A1
-- perturbation/in/go/out/evaluate/go/outcome --
stopped resolve
";

/// The directory of the fixtures' archive in a harness directory.
const DIR: &str = "testdata/hypercase/go/_top/sheet/tricky/";

/// The files of `a`'s update-written sections, as a harness directory of Go
/// keeps them, each read or not as `read` says. Go: filesOf.
fn files_of(a: &Archive, read: bool) -> Vec<File> {
    let mut fs = Vec::new();
    for s in &a.sections {
        if let Ok(m) = parse_member(&s.name)
            && !m.hand_written()
        {
            fs.push(File {
                path: format!("{DIR}{}", m.harness_path()),
                member: m,
                read,
            });
        }
    }
    fs
}

/// Each name, an update-written member's, as the path of its file in the
/// fixtures' harness directory. Go: paths.
fn paths(names: &[&str]) -> Vec<String> {
    names
        .iter()
        .map(|n| {
            let m = parse_member(n).unwrap_or_else(|err| panic!("{n}: {err}"));
            format!("{DIR}{}", m.harness_path())
        })
        .collect()
}

/// The archive, checked as a merged one is, or the test fails.
fn merged(text: &str) -> Archive {
    let a = parse(text.as_bytes());
    if let Err(ps) = a.check_with_written() {
        panic!("the archive has problems of form: {ps:?}");
    }
    a
}

/// The test named `name` that Go's hypercase runs. Go: goTest.
fn go_test(name: &str) -> TestId {
    TestId::new(name, LANG.go)
}

/// A selection selects exactly the update-written members within its
/// limits, by their parts, of an archive built to trick it, and no
/// hand-written member: every one with no limit, a test's out/ and via/ at
/// every level with a test, everything under a perturbation's variant, its
/// in/, delete and declined among them, with a perturbation, and the test's
/// under that variant with both. Go: TestSelects.
#[test]
fn test_selects() {
    let a = merged(TRICKY);
    let input = InputId::perturbation("in", LANG.go);
    let cases: Vec<(Selection, Vec<&str>)> = vec![
        (
            Selection::default(),
            vec![
                "out/evaluate/go/outcome",
                "out/evaluate/go/values.txt",
                "variant/out/out/evaluate/go/outcome",
                "variant/perturbation/out/evaluate/go/outcome",
                "variant/via/via/import/go/sheet/A1",
                "variant/via/out/import/go/outcome",
                "perturbation/in/go/in/sheet/A1",
                "perturbation/in/go/delete",
                "perturbation/in/go/declined",
                "perturbation/in/go/via/import/go/sheet/A1",
                "perturbation/in/go/out/evaluate/go/outcome",
            ],
        ),
        (
            Selection {
                test: go_test("evaluate"),
                ..Selection::default()
            },
            vec![
                "out/evaluate/go/outcome",
                "out/evaluate/go/values.txt",
                "variant/out/out/evaluate/go/outcome",
                "variant/perturbation/out/evaluate/go/outcome",
                "perturbation/in/go/out/evaluate/go/outcome",
            ],
        ),
        (
            Selection {
                test: go_test("import"),
                ..Selection::default()
            },
            vec![
                "variant/via/via/import/go/sheet/A1",
                "variant/via/out/import/go/outcome",
                "perturbation/in/go/via/import/go/sheet/A1",
            ],
        ),
        (
            Selection {
                perturbation: input.clone(),
                ..Selection::default()
            },
            vec![
                "perturbation/in/go/in/sheet/A1",
                "perturbation/in/go/delete",
                "perturbation/in/go/declined",
                "perturbation/in/go/via/import/go/sheet/A1",
                "perturbation/in/go/out/evaluate/go/outcome",
            ],
        ),
        (
            Selection {
                test: go_test("evaluate"),
                perturbation: input.clone(),
                ..Selection::default()
            },
            vec!["perturbation/in/go/out/evaluate/go/outcome"],
        ),
        (
            Selection {
                perturbation: InputId::perturbation("in", "rust"),
                ..Selection::default()
            },
            vec![],
        ),
        (
            Selection {
                test: TestId::new("evaluate", "rust"),
                ..Selection::default()
            },
            vec![],
        ),
    ];
    for (sel, want) in cases {
        let got: Vec<&str> = a
            .sections
            .iter()
            .filter(|s| parse_member(&s.name).is_ok_and(|m| sel.selects(&m)))
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(got, want, "{sel:?} selects {got:?}, not {want:?}");
        let r = plan(&a, &files_of(&a, true), &sel);
        assert!(
            r.removed == paths(&want) && r.gaps.is_empty(),
            "plan with {sel:?} = {r:?}, want it to remove {:?} and leave no hypercase",
            paths(&want)
        );
    }
    let r = plan(&a, &[], &Selection::default());
    assert!(
        r.removed.is_empty() && r.gaps.is_empty(),
        "plan of no files = {r:?}"
    );
}

/// A hand-written variant's hypercase that a variant/* line of the base's marks,
/// as its committed failure is the base's, is marked, and plan leaves its
/// files, naming the base's line. One whose failure differs isn't. Go:
/// TestPlanShared.
#[test]
fn test_plan_shared() {
    let a = merged(
        "A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
parse/go A negative number is valid. Waits on sheets#3.
variant/* parse/go A negative number is valid. Waits on sheets#3.
-- out/parse/go/failure --
A1: unexpected \"-\"
-- out/parse/go/outcome --
failed
-- variant/doubled/about --
B1 doubles A1.
-- variant/doubled/in/sheet/B1 --
=A1*2
-- variant/doubled/out/parse/go/failure --
A1: unexpected \"-\"
-- variant/doubled/out/parse/go/outcome --
failed
-- variant/moved/about --
The number is in B1.
-- variant/moved/delete --
sheet/A1
-- variant/moved/in/sheet/B1 --
-3
-- variant/moved/out/parse/go/failure --
B1: unexpected \"-\"
-- variant/moved/out/parse/go/outcome --
failed
",
    );
    let r = plan(&a, &files_of(&a, true), &Selection::default());
    let want = vec![
        Gap {
            input: InputId::BASE,
            test: go_test("parse"),
            gaps: "gaps".to_owned(),
            line: 1,
            files: paths(&["out/parse/go/failure", "out/parse/go/outcome"]),
        },
        Gap {
            input: InputId::variant("doubled"),
            test: go_test("parse"),
            gaps: "gaps".to_owned(),
            line: 2,
            files: paths(&[
                "variant/doubled/out/parse/go/failure",
                "variant/doubled/out/parse/go/outcome",
            ]),
        },
    ];
    assert_eq!(r.gaps, want, "plan leaves {:?}, want {want:?}", r.gaps);
    let want = paths(&[
        "variant/moved/out/parse/go/failure",
        "variant/moved/out/parse/go/outcome",
    ]);
    assert_eq!(
        r.removed, want,
        "plan removes {:?}, want {want:?}",
        r.removed
    );
}

/// A file no reader reads is part of no hypercase, so plan removes it though a
/// gap marks the hypercase its name gives, and leaves the hypercase's files that are
/// read: a via/<test>/… of a test that is no file morphism, which no
/// update writes, goes, and the hypercase's out/<test>/… stays. With no file
/// read, every one goes. Go: TestPlanUnread.
#[test]
fn test_plan_unread() {
    let a = merged(
        "A CSV that import makes a sheet of, with a via/ for resolve too.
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
    let mut files = files_of(&a, true);
    let unread = paths(&["via/resolve/go/sheet/A1"]).remove(0);
    for f in &mut files {
        f.read = f.path != unread;
    }
    for sel in [
        Selection::default(),
        Selection {
            test: go_test("resolve"),
            ..Selection::default()
        },
    ] {
        let r = plan(&a, &files, &sel);
        assert_eq!(
            r.removed,
            vec![unread.clone()],
            "plan({sel:?}) removes {:?}, not [{unread:?}]",
            r.removed
        );
        let gaps: BTreeMap<&str, &Vec<String>> =
            r.gaps.iter().map(|g| (g.test.name(), &g.files)).collect();
        let want = paths(&["out/resolve/go/outcome"]);
        assert_eq!(
            gaps.get("resolve").copied(),
            Some(&want),
            "plan({sel:?}) leaves resolve's marked hypercase {:?}, not {want:?}",
            gaps.get("resolve")
        );
        let want = paths(&["via/import/go/sheet/A1", "out/import/go/outcome"]);
        if sel.test.is_zero() {
            assert_eq!(
                gaps.get("import").copied(),
                Some(&want),
                "plan({sel:?}) leaves import's marked hypercase {:?}, not {want:?}",
                gaps.get("import")
            );
        }
    }
    let r = plan(&a, &files_of(&a, false), &Selection::default());
    assert!(
        r.gaps.is_empty() && r.removed.len() == 4,
        "plan of files none of which is read = {r:?}, want it to remove all 4"
    );
}

/// A hypercase's inputs file is one of its files: a marked hypercase keeps it with
/// its other files, and lists it among them, and a selection that removes
/// marked hypercases removes it, as one of a hypercase no gap marks is removed. Go:
/// TestGapInputs.
#[test]
fn test_gap_inputs() {
    let a = merged(
        "A sheet whose evaluate hypercase a gap marks.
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
    let evaluate = paths(&[
        "out/evaluate/go/inputs",
        "out/evaluate/go/outcome",
        "out/evaluate/go/values.txt",
    ]);
    let list = paths(&[
        "out/list/go/files.txt",
        "out/list/go/inputs",
        "out/list/go/outcome",
    ]);
    let both: Vec<String> = evaluate.iter().chain(&list).cloned().collect();
    let cases: Vec<(Selection, Vec<String>, Vec<String>)> = vec![
        (Selection::default(), list.clone(), evaluate.clone()),
        (
            Selection {
                test: go_test("evaluate"),
                ..Selection::default()
            },
            vec![],
            evaluate.clone(),
        ),
        (
            Selection {
                test: go_test("evaluate"),
                gaps: true,
                ..Selection::default()
            },
            evaluate.clone(),
            vec![],
        ),
        (
            Selection {
                gaps: true,
                ..Selection::default()
            },
            both,
            vec![],
        ),
    ];
    for (sel, removed, left) in cases {
        let r = plan(&a, &files_of(&a, true), &sel);
        assert_eq!(
            r.removed, removed,
            "plan({sel:?}) removes {:?}, not {removed:?}",
            r.removed
        );
        let got: Vec<String> = r.gaps.iter().flat_map(|g| g.files.clone()).collect();
        assert_eq!(
            got, left,
            "plan({sel:?}) leaves the marked hypercases' files {got:?}, not {left:?}"
        );
    }
}
