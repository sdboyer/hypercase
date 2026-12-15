// Ported from github.com/sdboyer/hypercase/internal/cells/cells_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::{Cell, Mark, marks, of, part};
use crate::archive::{PERTURBATION, VARIANT, parse};

fn base(column: &str) -> Cell {
    Cell {
        column: column.to_owned(),
        ..Cell::default()
    }
}

fn cell(kind: &str, name: &str, column: &str) -> Cell {
    Cell {
        kind: kind.to_owned(),
        name: name.to_owned(),
        column: column.to_owned(),
    }
}

/// A column's out/ or via/ section gives its cell, in the base, a
/// hand-written variant and a perturbation's variant, and no other section
/// gives one. Go: TestOf.
#[test]
fn test_of() {
    for (section, want) in [
        ("out/evaluate/outcome", Some(base("evaluate"))),
        ("via/import/sheet/A1", Some(base("import"))),
        (
            "variant/cycle/out/resolve/error.txt",
            Some(cell(VARIANT, "cycle", "resolve")),
        ),
        (
            "perturbation/looped/via/import/sheet/A1",
            Some(cell(PERTURBATION, "looped", "import")),
        ),
        ("in/sheet/A1", None),
        ("gaps", None),
        ("perturbation/looped/in/sheet/A1", None),
        ("variant/cycle/about", None),
    ] {
        assert_eq!(of(section), want, "of({section:?})");
    }
}

/// An out/ section is part of its cell. A via/ section is, unless what is
/// known says its column is no bytes lift; a column nothing says may be
/// one. Go: TestPart, whose nil map is an empty one.
#[test]
fn test_part() {
    let known = BTreeMap::from([("import".to_owned(), true), ("resolve".to_owned(), false)]);
    let none = BTreeMap::new();
    for (section, lifts, want) in [
        ("out/resolve/outcome", &known, true),
        ("via/import/sheet/A1", &known, true),
        ("via/resolve/sheet/A1", &known, false),
        ("variant/cycle/via/resolve/sheet/A1", &known, false),
        ("via/nobody/A1", &known, true),
        ("via/resolve/sheet/A1", &none, true),
    ] {
        assert_eq!(part(section, lifts), want, "part({section:?}, {lifts:?})");
    }
}

/// The base's gaps mark the base's cells, and by a line that names a
/// perturbation, its variant's; a hand-written variant's gaps mark its own.
/// Each mark names its case, its section and its line. Go: TestMarks, of
/// the archive checked, as marks takes it.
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
    let mark = |case: &str, gaps: &str, line| Mark {
        case: case.to_owned(),
        gaps: gaps.to_owned(),
        line,
    };
    let want = BTreeMap::from([
        (base("evaluate"), mark("", "gaps", 1)),
        (
            cell(PERTURBATION, "looped", "resolve"),
            mark("perturbation/looped", "gaps", 2),
        ),
        (
            cell(VARIANT, "cycle", "resolve"),
            mark("variant/cycle", "variant/cycle/gaps", 1),
        ),
    ]);
    assert_eq!(marks(&a), want);
}
