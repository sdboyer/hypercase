// Ported from github.com/sdboyer/hypercase/internal/cases/cases_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::{Case, Mark, marks, of, part};
use crate::archive::{InputId, Member, parse, parse_member};

fn base(test: &str) -> Case {
    Case {
        test: test.to_owned(),
        ..Case::default()
    }
}

fn case(input: InputId, test: &str) -> Case {
    Case {
        input,
        test: test.to_owned(),
    }
}

/// The member a section's name gives, of a name the grammar takes.
fn member(section: &str) -> Member {
    parse_member(section).unwrap_or_else(|err| panic!("{section}: {err}"))
}

/// A test's out/ or via/ section gives its case, in the base, a
/// hand-written variant and a perturbation's variant, and no other section
/// gives one. Go: TestOf.
#[test]
fn test_of() {
    for (section, want) in [
        ("out/evaluate/outcome", Some(base("evaluate"))),
        ("via/import/sheet/A1", Some(base("import"))),
        (
            "variant/cycle/out/resolve/error.txt",
            Some(case(InputId::variant("cycle"), "resolve")),
        ),
        (
            "perturbation/looped/via/import/sheet/A1",
            Some(case(InputId::perturbation("looped"), "import")),
        ),
        ("in/sheet/A1", None),
        ("gaps", None),
        ("perturbation/looped/in/sheet/A1", None),
        ("variant/cycle/about", None),
    ] {
        assert_eq!(of(&member(section)), want, "of({section:?})");
    }
}

/// An out/ section is part of its case. A via/ section is, unless what is
/// known says its test is no file converter; a test nothing says may be
/// one. Go: TestPart, whose nil map is an empty one.
#[test]
fn test_part() {
    let known = BTreeMap::from([("import".to_owned(), true), ("resolve".to_owned(), false)]);
    let none = BTreeMap::new();
    for (section, converters, want) in [
        ("out/resolve/outcome", &known, true),
        ("via/import/sheet/A1", &known, true),
        ("via/resolve/sheet/A1", &known, false),
        ("variant/cycle/via/resolve/sheet/A1", &known, false),
        ("via/nobody/sheet/A1", &known, true),
        ("via/resolve/sheet/A1", &none, true),
    ] {
        assert_eq!(
            part(&member(section), converters),
            want,
            "part({section:?}, {converters:?})"
        );
    }
}

/// The base's gaps mark the base's cases, and by a line that names a
/// perturbation, its variant's; a hand-written variant's gaps mark its own.
/// Each mark names its input, its section, its line and its text. Go:
/// TestMarks, of the archive checked, as marks takes it.
#[test]
fn test_marks() {
    let a = parse(
        b"A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- gaps --
evaluate Evaluates A1 to 6. Waits on sheets#4.
perturbation/looped resolve Names the cycle's cells. Waits on sheets#5.
-- variant/cycle/about --
B1 refers back to A1.
-- variant/cycle/gaps --
resolve Says which cell to break the cycle at. Waits on sheets#6.
-- variant/cycle/in/sheet/B1 --
=A1
",
    );
    let a = a.check().expect("an archive that passes check");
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
            case(InputId::perturbation("looped"), "resolve"),
            mark(
                InputId::perturbation("looped"),
                "gaps",
                2,
                "Names the cycle's cells. Waits on sheets#5.",
            ),
        ),
        (
            case(InputId::variant("cycle"), "resolve"),
            mark(
                InputId::variant("cycle"),
                "variant/cycle/gaps",
                1,
                "Says which cell to break the cycle at. Waits on sheets#6.",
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

/// A variant/* line of the base's marks each hand-written variant's case
/// of its test whose committed failure file is the base's, byte for byte,
/// and where the variant's own gaps don't mark it. It marks no case with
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
parse A negative number is valid. Waits on sheets#3.
variant/* parse A negative number is valid. Waits on sheets#3.
resolve Nothing to resolve. Waits on sheets#9.
variant/* resolve Nothing to resolve. Waits on sheets#9.
-- out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- out/parse/outcome --
failed
-- out/resolve/outcome --
stopped parse
-- variant/doubled/about --
B1 doubles A1.
-- variant/doubled/in/sheet/B1 --
=A1*2
-- variant/doubled/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/doubled/out/parse/outcome --
failed
-- variant/doubled/out/resolve/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/moved/about --
The number is in B1.
-- variant/moved/delete --
sheet/A1
-- variant/moved/in/sheet/B1 --
-3
-- variant/moved/out/parse/failure --
can't parse the sheet: B1: unexpected "-"
-- variant/moved/out/parse/outcome --
failed
-- variant/kept/about --
B1 is a number too.
-- variant/kept/gaps --
parse Its own line. Waits on sheets#8.
-- variant/kept/in/sheet/B1 --
4
-- variant/kept/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/kept/out/parse/outcome --
failed
-- variant/burst/about --
B1 doubles A1, and parse fails on A1, then panics.
-- variant/burst/in/sheet/B1 --
=A1*2
-- variant/burst/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- variant/burst/out/parse/outcome --
panicked
-- variant/fixed/about --
A1 is positive.
-- variant/fixed/in/sheet/A1 --
3
-- variant/fixed/out/parse/outcome --
passed
-- perturbation/renamed/in/sheet/A1 --
-3
-- perturbation/renamed/out/parse/failure --
can't parse the sheet: A1: unexpected "-"
"#,
    );
    let a = a.check().expect("an archive that passes check");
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
            case(InputId::variant("doubled"), "parse"),
            mark(
                InputId::variant("doubled"),
                "gaps",
                2,
                "A negative number is valid. Waits on sheets#3.",
            ),
        ),
        (
            case(InputId::variant("kept"), "parse"),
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
