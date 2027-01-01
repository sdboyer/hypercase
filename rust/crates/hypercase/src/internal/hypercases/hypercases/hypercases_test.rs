// Ported from github.com/sdboyer/hypercase/internal/cases/cases_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::{Hypercase, Mark, marks, of, part};
use crate::archive::{InputId, Member, TestId, parse, parse_member};
use crate::toolchain::LANG;

/// The test named `name` that Go's hypercase runs. Go: goTest.
fn go_test(name: &str) -> TestId {
    TestId::new(name, LANG.go)
}

/// The base's hypercase of Go's test named `test`.
fn base(test: &str) -> Hypercase {
    Hypercase {
        test: go_test(test),
        ..Hypercase::default()
    }
}

/// The hypercase of Go's test named `test` in `input`.
fn hypercase(input: InputId, test: &str) -> Hypercase {
    Hypercase {
        input,
        test: go_test(test),
    }
}

/// A perturbation's variant itself, as a hypercase with no test.
fn variant(input: InputId) -> Hypercase {
    Hypercase {
        input,
        test: TestId::ZERO,
    }
}

/// The member a section's name gives, of a name the grammar takes.
fn member(section: &str) -> Member {
    parse_member(section).unwrap_or_else(|err| panic!("{section}: {err}"))
}

/// A test's out/ or via/ section gives its hypercase, in the base, a
/// hand-written variant and a perturbation's variant; a perturbation's
/// variant's in/, delete or declined gives the variant itself, with no
/// test; and no other section gives one. Go: TestOf.
#[test]
fn test_of() {
    for (section, want) in [
        ("out/evaluate/go/outcome", Some(base("evaluate"))),
        ("via/import/go/sheet/A1", Some(base("import"))),
        (
            "variant/cycle/out/resolve/go/error.txt",
            Some(hypercase(InputId::variant("cycle"), "resolve")),
        ),
        (
            "perturbation/looped/go/via/import/go/sheet/A1",
            Some(hypercase(
                InputId::perturbation("looped", LANG.go),
                "import",
            )),
        ),
        ("in/sheet/A1", None),
        ("gaps", None),
        (
            "perturbation/looped/go/in/sheet/A1",
            Some(variant(InputId::perturbation("looped", LANG.go))),
        ),
        (
            "perturbation/looped/go/delete",
            Some(variant(InputId::perturbation("looped", LANG.go))),
        ),
        (
            "perturbation/looped/go/declined",
            Some(variant(InputId::perturbation("looped", LANG.go))),
        ),
        ("variant/cycle/in/sheet/A1", None),
        ("variant/cycle/delete", None),
        ("variant/cycle/about", None),
    ] {
        assert_eq!(of(&member(section)), want, "of({section:?})");
    }
}

/// An out/ section is part of its hypercase. A via/ section is, unless what is
/// known says its test is no file morphism; a test nothing says may be
/// one. Go: TestPart, whose nil map is an empty one.
#[test]
fn test_part() {
    let known = BTreeMap::from([(go_test("import"), true), (go_test("resolve"), false)]);
    let none = BTreeMap::new();
    for (section, morphisms, want) in [
        ("out/resolve/go/outcome", &known, true),
        ("via/import/go/sheet/A1", &known, true),
        ("via/resolve/go/sheet/A1", &known, false),
        ("variant/cycle/via/resolve/go/sheet/A1", &known, false),
        ("via/nobody/go/sheet/A1", &known, true),
        ("via/resolve/go/sheet/A1", &none, true),
    ] {
        assert_eq!(
            part(&member(section), morphisms),
            want,
            "part({section:?}, {morphisms:?})"
        );
    }
}

/// The base's gaps mark the base's hypercases, and by a line that names a
/// perturbation, its variant's, or, by one that names no test, the variant
/// itself; a hand-written variant's gaps mark its own.
/// Each mark names its input, its section, its line and its text. Go:
/// TestMarks, of the archive checked, as marks takes it.
#[test]
fn test_marks() {
    let a = parse(
        b"A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- gaps --
evaluate/go Evaluates A1 to 6. Waits on sheets#4.
perturbation/looped/go resolve/go Names the cycle's cells. Waits on sheets#5.
perturbation/renamed/rust * Renames the sheet as Go's renamed does. Waits on sheets#7.
-- variant/cycle/about --
B1 refers back to A1.
-- variant/cycle/gaps --
resolve/go Says which cell to break the cycle at. Waits on sheets#6.
-- variant/cycle/in/sheet/B1 --
=A1
",
    );
    let a = a
        .check_with_written()
        .expect("an archive that passes check_with_written");
    let want = BTreeMap::from([
        (
            base("evaluate"),
            mark(
                InputId::BASE,
                "gaps",
                1,
                "Evaluates A1 to 6. Waits on sheets#4.",
            ),
        ),
        (
            hypercase(InputId::perturbation("looped", LANG.go), "resolve"),
            mark(
                InputId::perturbation("looped", LANG.go),
                "gaps",
                2,
                "Names the cycle's cells. Waits on sheets#5.",
            ),
        ),
        (
            hypercase(InputId::variant("cycle"), "resolve"),
            mark(
                InputId::variant("cycle"),
                "variant/cycle/gaps",
                1,
                "Says which cell to break the cycle at. Waits on sheets#6.",
            ),
        ),
        (
            variant(InputId::perturbation("renamed", LANG.rust)),
            mark(
                InputId::perturbation("renamed", LANG.rust),
                "gaps",
                3,
                "Renames the sheet as Go's renamed does. Waits on sheets#7.",
            ),
        ),
    ]);
    assert_eq!(marks(&a), want);
}

fn mark(input: InputId, gaps: &str, line: usize, text: &str) -> Mark {
    Mark {
        input,
        gaps: gaps.to_owned(),
        line,
        text: text.as_bytes().to_vec(),
    }
}

/// A variant/* line of the base's marks each hand-written variant's hypercase
/// of its test whose committed failure file is the base's, byte for byte,
/// and where the variant's own gaps don't mark it. It marks no hypercase with
/// no failure file, or with another, or whose outcome says panicked, nor a
/// perturbation's variant's, and none where the base commits no failure.
/// Go: TestMarksShared.
#[test]
fn test_marks_shared() {
    let a = parse(
        br#"A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
parse/go A negative number is valid. Waits on sheets#3.
variant/* parse/go A negative number is valid. Waits on sheets#3.
resolve/go Nothing to resolve. Waits on sheets#9.
variant/* resolve/go Nothing to resolve. Waits on sheets#9.
-- out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
-- out/parse/go/outcome --
failed
-- out/resolve/go/outcome --
stopped parse
-- variant/doubled/about --
B1 doubles A1.
-- variant/doubled/in/sheet/B1 --
=A1*2
-- variant/doubled/out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/doubled/out/parse/go/outcome --
failed
-- variant/doubled/out/resolve/go/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/moved/about --
The number is in B1.
-- variant/moved/delete --
sheet/A1
-- variant/moved/in/sheet/B1 --
-3
-- variant/moved/out/parse/go/failure --
can't parse the sheet: B1: unexpected "-"
-- variant/moved/out/parse/go/outcome --
failed
-- variant/kept/about --
B1 is a number too.
-- variant/kept/gaps --
parse/go Its own line. Waits on sheets#8.
-- variant/kept/in/sheet/B1 --
4
-- variant/kept/out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/kept/out/parse/go/outcome --
failed
-- variant/burst/about --
B1 doubles A1, and parse fails on A1, then panics.
-- variant/burst/in/sheet/B1 --
=A1*2
-- variant/burst/out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/burst/out/parse/go/outcome --
panicked
-- variant/fixed/about --
A1 is positive.
-- variant/fixed/in/sheet/A1 --
3
-- variant/fixed/out/parse/go/outcome --
passed
-- perturbation/renamed/go/in/sheet/A1 --
-3
-- perturbation/renamed/go/out/parse/go/failure --
can't parse the sheet: A1: unexpected "-"
"#,
    );
    let a = a
        .check_with_written()
        .expect("an archive that passes check_with_written");
    let want = BTreeMap::from([
        (
            base("parse"),
            mark(
                InputId::BASE,
                "gaps",
                1,
                "A negative number is valid. Waits on sheets#3.",
            ),
        ),
        (
            base("resolve"),
            mark(
                InputId::BASE,
                "gaps",
                3,
                "Nothing to resolve. Waits on sheets#9.",
            ),
        ),
        (
            hypercase(InputId::variant("doubled"), "parse"),
            mark(
                InputId::variant("doubled"),
                "gaps",
                2,
                "A negative number is valid. Waits on sheets#3.",
            ),
        ),
        (
            hypercase(InputId::variant("kept"), "parse"),
            mark(
                InputId::variant("kept"),
                "variant/kept/gaps",
                1,
                "Its own line. Waits on sheets#8.",
            ),
        ),
    ]);
    assert_eq!(marks(&a), want);
}
