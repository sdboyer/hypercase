// Ported from github.com/sdboyer/hypercase/archive/variants_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use jenny::fs::{Fs, Step, walk_dir};
use jenny::quote::quote;

use super::{CaseKind, DECLINED, DELETE, check_declined, split_case};
use crate::archive::{Archive, IN, Section, hand_written, parse, parse_gaps, placed};
use crate::internal::testutil::test_fs;

/// The walkthrough's twice.txtar at step 7, in place. Go:
/// twiceWithVariants.
const TWICE_WITH_VARIANTS: &str = "A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- gaps --
perturbation/renamed evaluate A2 prints as 6.0. Waits on sheets#9.
-- out/evaluate/values.txt --
A1 6
B1 3
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/properties --
circular
-- variant/cycle/in/sheet/B1 --
=A1
-- variant/cycle/out/resolve/error.txt --
A1 -> B1 -> A1: cycle
-- variant/missing/about --
B1 is gone, so A1 refers to a cell that doesn't exist.
-- variant/missing/properties --
dangling
-- variant/missing/delete --
sheet/B1
-- variant/missing/out/resolve/error.txt --
A1: B1 doesn't exist
-- perturbation/looped/in/sheet/A1 --
=A1
-- perturbation/looped/out/resolve/error.txt --
A1 -> A1: cycle
-- perturbation/renamed/in/sheet/A2 --
=B2*2
-- perturbation/renamed/in/sheet/B2 --
3
-- perturbation/renamed/delete --
sheet/A1
sheet/B1
-- perturbation/renamed/out/evaluate/values.txt --
A2 6
B2 3
";

/// Go: TestVariantsWellFormed.
#[test]
fn test_variants_well_formed() {
    let a = parse(TWICE_WITH_VARIANTS.as_bytes());
    let checked = match a.check() {
        Ok(checked) => checked,
        Err(ps) => panic!("a well-formed archive with variants has problems: {ps:?}"),
    };
    let ps = a.variant_descriptions();
    assert!(
        ps.is_empty(),
        "its variants' descriptions have problems: {ps:?}"
    );
    assert!(
        placed(TWICE_WITH_VARIANTS.as_bytes()),
        "it isn't placed; in place it is:\n{}",
        String::from_utf8_lossy(&a.place().format())
    );
    let vs = checked.variants();
    let cases: Vec<String> = vs.iter().map(|v| v.case()).collect();
    assert_eq!(
        cases,
        [
            "variant/cycle",
            "variant/missing",
            "perturbation/looped",
            "perturbation/renamed"
        ],
        "the variants"
    );
    assert_eq!(vs[0].properties, ["circular"], "variant/cycle's properties");
    let got = checked.properties();
    assert!(
        got.is_empty(),
        "the base states {got:?}: a variant's properties are its own"
    );
    let gaps = checked.gaps();
    assert!(
        gaps.len() == 1
            && gaps[0].perturbation == "renamed"
            && gaps[0].column == "evaluate"
            && gaps[0].text == b"A2 prints as 6.0. Waits on sheets#9.",
        "the base's gaps are {gaps:?}"
    );
    assert_eq!(
        gaps[0].cell(),
        "perturbation/renamed evaluate",
        "the gap's cell"
    );

    let views: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::from([
        (
            "variant/cycle",
            BTreeMap::from([("sheet/A1", "=B1*2\n"), ("sheet/B1", "=A1\n")]),
        ),
        ("variant/missing", BTreeMap::from([("sheet/A1", "=B1*2\n")])),
        (
            "perturbation/looped",
            BTreeMap::from([("sheet/A1", "=A1\n"), ("sheet/B1", "3\n")]),
        ),
        (
            "perturbation/renamed",
            BTreeMap::from([("sheet/A2", "=B2*2\n"), ("sheet/B2", "3\n")]),
        ),
    ]);
    let base = a.base();
    for v in &vs {
        let want = &views[v.case().as_str()];
        let view = base.variant_view(v);
        let paths: Vec<&str> = want.keys().copied().collect();
        if let Err(err) = test_fs(&view, &paths) {
            panic!("{}'s view: {err}", v.case());
        }
        let mut got = BTreeMap::new();
        let _ = walk_dir(&view, ".", &mut |p, d, err| {
            if err.is_none() && !d.expect("an entry").is_dir() {
                let data = view.read_file(p).expect("a file of the view");
                got.insert(p.to_owned(), String::from_utf8_lossy(&data).into_owned());
            }
            Ok(Step::Continue)
        });
        let want_owned: BTreeMap<String, String> = want
            .iter()
            .map(|(p, d)| ((*p).to_owned(), (*d).to_owned()))
            .collect();
        assert_eq!(got, want_owned, "{}'s view", v.case());
        // The sections that record the view are those the archive holds.
        let files: BTreeMap<String, Vec<u8>> = want
            .iter()
            .map(|(p, d)| ((*p).to_owned(), d.as_bytes().to_vec()))
            .collect();
        let mut names = Vec::new();
        for s in base.variant_sections(v.kind, &v.name, &files) {
            let held = a.section(&s.name);
            assert!(
                held == Some(s.data.as_slice()),
                "{}: variant_sections gives {} as {:?}, and the archive holds {held:?}",
                v.case(),
                s.name,
                String::from_utf8_lossy(&s.data)
            );
            names.push(s.name);
        }
        let held: Vec<String> = a
            .sections
            .iter()
            .filter(|s| {
                s.name.starts_with(&format!("{}{IN}/", v.prefix()))
                    || s.name == format!("{}{DELETE}", v.prefix())
            })
            .map(|s| s.name.clone())
            .collect();
        assert_eq!(
            names,
            held,
            "{}: variant_sections names, and the archive's inputs",
            v.case()
        );
    }
    let same = BTreeMap::from([
        ("sheet/A1".to_owned(), b"=B1*2\n".to_vec()),
        ("sheet/B1".to_owned(), b"3\n".to_vec()),
    ]);
    let got = base.variant_sections(CaseKind::Perturbation, "same", &same);
    assert!(
        got.is_empty(),
        "a view equal to the base's gives sections {got:?}"
    );
}

/// Go: TestSplitCase, whose kind "" is `None`.
#[test]
fn test_split_case() {
    for (section, case, rest) in [
        ("in/sheet/A1", None, "in/sheet/A1"),
        ("gaps", None, "gaps"),
        (
            "variant/cycle/in/sheet/B1",
            Some((CaseKind::Variant, "cycle")),
            "in/sheet/B1",
        ),
        (
            "variant/cycle/about",
            Some((CaseKind::Variant, "cycle")),
            "about",
        ),
        (
            "perturbation/looped/delete",
            Some((CaseKind::Perturbation, "looped")),
            "delete",
        ),
        (
            "perturbation/looped",
            Some((CaseKind::Perturbation, "looped")),
            "",
        ),
        ("variant", Some((CaseKind::Variant, "")), ""),
    ] {
        assert_eq!(split_case(section), (case, rest), "split_case({section:?})");
    }
}

/// Go: TestHandWritten.
#[test]
fn test_hand_written() {
    for (name, want) in [
        ("in/sheet/A1", true),
        ("properties", true),
        ("gaps", true),
        ("out/calc/values.txt", false),
        ("via/parse/sheet.json", false),
        ("variant/cycle/about", true),
        ("variant/cycle/in/sheet/B1", true),
        ("variant/cycle/delete", true),
        ("variant/cycle/properties", true),
        ("variant/cycle/gaps", true),
        ("variant/cycle/out/calc/x", false),
        ("variant/cycle/via/parse/x", false),
        ("perturbation/looped/in/sheet/A1", false),
        ("perturbation/looped/delete", false),
        ("perturbation/looped/declined", false),
        ("perturbation/looped/out/calc/x", false),
        ("perturbation/looped/via/parse/x", false),
        ("perturbation/looped/anything/odd", false),
    ] {
        assert_eq!(hand_written(name), want, "hand_written({name:?})");
    }
}

/// Each problem of a variant's form, named by its section. Go:
/// TestVariantProblems.
#[test]
fn test_variant_problems() {
    const BASE: &str = "A case.\n-- in/sheet/A1 --\n=B1*2\n-- in/sheet/B1 --\n3\n";
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "no name",
            "-- variant/about --\nx\n",
            &[
                "variant/about: a variant's section belongs under its name, as variant/<name>/<section>",
            ],
        ),
        (
            "bad name",
            "-- variant/Cycle/about --\nx\n",
            &[r#"variant/Cycle/about: the variant's name, "Cycle", breaks the naming rule"#],
        ),
        (
            "perturbation bad name",
            "-- perturbation/x_y/in/sheet/A1 --\n=A1\n",
            &[r#"perturbation/x_y/in/sheet/A1: the variant's name, "x_y", breaks the naming rule"#],
        ),
        (
            "unknown section",
            "-- variant/cycle/notes --\nx\n",
            &[
                "variant/cycle/notes: notes is not one of a hand-written variant's sections: about, in, delete, properties, gaps, via and out",
            ],
        ),
        (
            "unknown perturbation section",
            "-- perturbation/looped/about --\nx\n",
            &[
                "perturbation/looped/about: about is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written",
            ],
        ),
        // A perturbation's declined section says why it declines the base,
        // which the runs compare with what the perturbation says, and the
        // update of the package that owns it rewrites: what it holds, and
        // what else the variant holds beside it, are no problem of form.
        (
            "perturbation declined",
            "-- perturbation/looped/declined --\nthe first cell already refers to itself\n",
            &[],
        ),
        (
            "perturbation declined, two lines",
            "-- perturbation/looped/declined --\na\nb\n",
            &[],
        ),
        (
            "perturbation declined, empty",
            "-- perturbation/looped/declined --\n",
            &[],
        ),
        (
            "perturbation declined beside inputs",
            "-- perturbation/looped/in/sheet/A1 --\n=A1\n-- perturbation/looped/declined --\nx\n",
            &[],
        ),
        (
            "declined below",
            "-- perturbation/looped/declined/x --\nx\n",
            &["perturbation/looped/declined/x: declined is one section, with nothing below it"],
        ),
        (
            "delete below",
            "-- perturbation/looped/delete/x --\nx\n",
            &["perturbation/looped/delete/x: delete is one section, with nothing below it"],
        ),
        (
            "variant declined",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/declined --\nx\n",
            &["variant/cycle/declined: declined is not one of a hand-written variant's sections"],
        ),
        (
            "perturbation properties",
            "-- perturbation/looped/properties --\ncircular\n",
            &["perturbation/looped/properties: properties is not one of a perturbation's sections"],
        ),
        (
            "about below",
            "-- variant/cycle/about/x --\nx\n",
            &["variant/cycle/about/x: about is one section, with nothing below it"],
        ),
        // A product is a variant's whole, in its own section names, and
        // none of it is checked against the base's.
        (
            "via",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via/parse/sheet/x --\nx\n",
            &[],
        ),
        (
            "perturbation via",
            "-- perturbation/looped/via/parse/sheet/x --\nx\n",
            &[],
        ),
        (
            "via with no lift",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via/x --\nx\n",
            &[
                "variant/cycle/via/x: a product belongs under its lift, as variant/cycle/via/<lift>/<tree>/<file>",
            ],
        ),
        (
            "bare via",
            "-- via --\nx\n",
            &["via: a product belongs under its lift, as via/<lift>/<tree>/<file>"],
        ),
        (
            "variant's bare via",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via --\nx\n",
            &[
                "variant/cycle/via: a product belongs under its lift, as variant/cycle/via/<lift>/<tree>/<file>",
            ],
        ),
        (
            "via with no tree",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via/parse/x --\nx\n",
            &[
                "variant/cycle/via/parse/x: a product's file belongs in a tree, as variant/cycle/via/parse/<tree>/<file>",
            ],
        ),
        (
            "perturbation via with no tree",
            "-- perturbation/looped/via/parse/x --\nx\n",
            &[
                "perturbation/looped/via/parse/x: a product's file belongs in a tree, as perturbation/looped/via/parse/<tree>/<file>",
            ],
        ),
        (
            "via params",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via/parse/params/x --\nx\n",
            &[
                "variant/cycle/via/parse/params/x: the tree name params is reserved in every input view, a product's included",
            ],
        ),
        (
            "input with no tree",
            "-- variant/cycle/in/B1 --\n=A1\n",
            &["variant/cycle/in/B1: an input belongs in a tree, as variant/cycle/in/<tree>/<file>"],
        ),
        (
            "params",
            "-- variant/cycle/in/params/x --\n1\n",
            &["variant/cycle/in/params/x: the tree name params is reserved"],
        ),
        (
            "output with no column",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/out/x --\n1\n",
            &[
                "variant/cycle/out/x: an output belongs under its column, as variant/cycle/out/<column>/<file>",
            ],
        ),
        (
            "bad properties",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/properties --\nCircular\n",
            &[r#"variant/cycle/properties, line 1: "Circular" is not one property's name"#],
        ),
        (
            "empty properties",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/properties --\n",
            &["variant/cycle/properties: the section is empty"],
        ),
        (
            "perturbation line in a variant's gaps",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/gaps --\nperturbation/looped calc x. Waits on sheets#1.\n",
            &[
                "variant/cycle/gaps, line 1: the line starts with perturbation/looped, and a hand-written variant's gaps mark its own cells",
            ],
        ),
        (
            "delete a missing path",
            "-- variant/missing/delete --\nsheet/C1\n",
            &["variant/missing/delete, line 1: the base has no sheet/C1 to remove"],
        ),
        (
            "delete a bad path",
            "-- variant/missing/delete --\n/sheet/B1\n",
            &[r#"variant/missing/delete, line 1: "/sheet/B1" is not a path in the input view"#],
        ),
        (
            "delete twice",
            "-- variant/missing/delete --\nsheet/B1\nsheet/B1\n",
            &["variant/missing/delete, line 2: sheet/B1 is listed twice, on lines 1 and 2"],
        ),
        (
            "delete empty",
            "-- variant/missing/delete --\n",
            &["variant/missing/delete: the section is empty"],
        ),
        (
            "overlay and delete",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/delete --\nsheet/B1\n",
            &[
                "variant/cycle/delete, line 1: the variant both lays sheet/B1 over the base and removes it",
            ],
        ),
        (
            "equal view",
            "-- variant/same/about --\nThe same.\n-- variant/same/in/sheet/B1 --\n3\n",
            &["variant/same: the variant's input view equals the base's"],
        ),
        (
            "no inputs",
            "-- variant/bare/about --\nNothing changed.\n",
            &["variant/bare: the variant's input view equals the base's"],
        ),
        // A perturbation's in/ and delete are update-written, and how they
        // differ from the base is its owner's to judge: a base edited by
        // hand leaves none of these a problem of form.
        (
            "perturbation equal view",
            "-- perturbation/same/in/sheet/B1 --\n3\n",
            &[],
        ),
        (
            "perturbation delete a missing path",
            "-- perturbation/trim/in/sheet/A1 --\n1\n-- perturbation/trim/delete --\nsheet/C1\n",
            &[],
        ),
        (
            "perturbation delete twice",
            "-- perturbation/trim/delete --\nsheet/B1\nsheet/B1\n",
            &[],
        ),
        (
            "perturbation delete empty",
            "-- perturbation/trim/in/sheet/A1 --\n1\n-- perturbation/trim/delete --\n",
            &[],
        ),
        (
            "perturbation overlay and delete",
            "-- perturbation/trim/in/sheet/B1 --\n=A1\n-- perturbation/trim/delete --\nsheet/B1\n",
            &[],
        ),
        (
            "perturbation file below a base file",
            "-- perturbation/deep/in/sheet/B1/x --\n1\n",
            &[],
        ),
        (
            "file below a base file",
            "-- variant/deep/in/sheet/B1/x --\n1\n",
            &["variant/deep: the variant's input view holds sheet/B1, and sheet/B1/x below it"],
        ),
        (
            "base after a variant",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- properties --\ncircular\n",
            &["properties: the base's hand-written section sits after a variant's"],
        ),
        (
            "variant split",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/missing/delete --\nsheet/B1\n-- variant/cycle/properties --\ncircular\n",
            &[
                "variant/cycle/properties: the section sits apart from variant/cycle's other hand-written sections",
            ],
        ),
        // A perturbation's variant whose inputs an update removed leaves its
        // outputs, which are orphans, not a problem of form.
        (
            "perturbation leftovers",
            "-- perturbation/looped/out/calc/error.txt --\nx\n",
            &[],
        ),
        // Update-written sections between a case's hand-written ones don't
        // split it.
        (
            "variant around outputs",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/out/calc/x --\n1\n-- variant/cycle/properties --\ncircular\n",
            &[],
        ),
    ];
    for (name, sections, want) in cases {
        let a = parse(format!("{BASE}{sections}").as_bytes());
        let got: Vec<String> = a
            .check()
            .err()
            .unwrap_or_default()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            got.len(),
            want.len(),
            "{name}: problems:\n{}\nwant {}:\n{}",
            got.join("\n"),
            want.len(),
            want.join("\n")
        );
        for (i, w) in want.iter().enumerate() {
            assert!(
                got[i].starts_with(w),
                "{name}: problem {i} is {:?}, want it to start {w:?}",
                got[i]
            );
        }
    }
}

/// Go: TestBaseGapsWithPerturbations.
#[test]
fn test_base_gaps_with_perturbations() {
    let (gaps, ps) = parse_gaps(
        b"calc x. Waits on sheets#1.\nperturbation/looped calc y. Waits on sheets#2.\nperturbation/renamed calc z.\n",
    );
    assert!(ps.is_empty(), "{ps:?}");
    let cells: Vec<String> = gaps
        .iter()
        .map(|g| format!("{}: {}", g.cell(), String::from_utf8_lossy(&g.text)))
        .collect();
    assert_eq!(
        cells,
        [
            "calc: x. Waits on sheets#1.",
            "perturbation/looped calc: y. Waits on sheets#2.",
            "perturbation/renamed calc: z."
        ],
        "the cells"
    );
    for (data, want) in [
        (
            "perturbation/looped calc x.\nperturbation/looped calc y.\n",
            "gaps, line 2: lines 1 and 2 both mark the cell of perturbation/looped calc",
        ),
        (
            "perturbation/Looped calc x.\n",
            r#"gaps, line 1: the line starts with "perturbation/Looped", which is not perturbation/<name> for a perturbation's name"#,
        ),
        (
            "perturbation/looped Calc x.\n",
            r#"gaps, line 1: the line names perturbation/looped, then "Calc", which is not a column's name"#,
        ),
        (
            "perturbation/looped calc\n",
            "gaps, line 1: the line names perturbation/looped calc and has no text",
        ),
        (
            "perturbation/looped\n",
            r#"gaps, line 1: the line names perturbation/looped, then "", which is not a column's name"#,
        ),
    ] {
        let (_, ps) = parse_gaps(data.as_bytes());
        assert!(
            ps.len() == 1 && ps[0].to_string().starts_with(want),
            "parse_gaps({data:?}) = {ps:?}, want {want:?}"
        );
    }
    // The base's cells and a perturbation's are distinct.
    let (_, ps) = parse_gaps(b"calc x.\nperturbation/looped calc x.\n");
    assert!(
        ps.is_empty(),
        "a base line and a perturbation line for one column: {ps:?}"
    );
}

/// Go: TestVariantDescriptions.
#[test]
fn test_variant_descriptions() {
    let a = parse(
        b"A case.\n-- in/sheet/A1 --\n1\n\
-- variant/a/in/sheet/A1 --\n2\n\
-- variant/b/about --\n\n-- variant/b/in/sheet/A1 --\n3\n\
-- variant/c/about --\nnote: a key and a value.\n-- variant/c/in/sheet/A1 --\n4\n\
-- perturbation/t/in/sheet/A1 --\n5\n",
    );
    if let Err(ps) = a.check() {
        panic!("{ps:?}");
    }
    let got: Vec<String> = a
        .variant_descriptions()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        got,
        [
            "variant/a/about: the variant has no description: its about section is missing or empty",
            "variant/b/about: the variant has no description: its about section is missing or empty",
            r#"variant/c/about: line 1 of the about section is a key: value line, and a description is prose: "note: a key and a value.""#,
        ]
    );
}

/// place puts every update-written section of every case in its place,
/// and leaves the hand-written sections in the order written. Go:
/// TestPlaceVariants.
#[test]
fn test_place_variants() {
    let a = parse(TWICE_WITH_VARIANTS.as_bytes());
    // Reverse the update-written sections, and move them all to the end.
    let (hand, mut written): (Vec<Section>, Vec<Section>) = a
        .sections
        .iter()
        .cloned()
        .partition(|s| hand_written(&s.name));
    written.reverse();
    let scrambled = Archive {
        comment: a.comment.clone(),
        sections: [hand, written].concat(),
    };
    assert!(
        !placed(&scrambled.format()),
        "the scrambled archive is placed"
    );
    assert_eq!(
        String::from_utf8_lossy(&scrambled.place().format()),
        TWICE_WITH_VARIANTS,
        "in place, the scrambled archive"
    );
    // A hand-written variant with only outputs left goes after those with
    // hand-written sections, by name.
    let b = parse(b"A case.\n-- in/x/a --\n1\n-- variant/z/in/x/a --\n2\n-- variant/b/out/c/f --\n1\n-- variant/a/out/c/f --\n1\n-- out/c/f --\n0\n");
    let want = "A case.\n-- in/x/a --\n1\n-- out/c/f --\n0\n-- variant/z/in/x/a --\n2\n-- variant/a/out/c/f --\n1\n-- variant/b/out/c/f --\n1\n";
    assert_eq!(
        String::from_utf8_lossy(&b.place().format()),
        want,
        "in place"
    );
}

/// Each reason check_declined accepts, whatever byte it holds, is written
/// as one line that reads back as itself in a perturbation's declined
/// section. It refuses an empty reason, one with a space at either end or
/// a line break in it, and one that reads as a section marker. Go:
/// TestCheckDeclined.
#[test]
fn test_check_declined() {
    for b in 0..=u8::MAX {
        let reason = [b'a', b, b'z'];
        if check_declined(reason).is_err() {
            continue;
        }
        let name = format!("perturbation/looped/{DECLINED}");
        let line = [&reason[..], b"\n"].concat();
        let data = Archive {
            comment: b"A case.\n".to_vec(),
            sections: vec![Section {
                name: name.clone(),
                data: line.clone(),
            }],
        }
        .format();
        let got = parse(&data).section(&name).map(<[u8]>::to_vec);
        assert!(
            got.as_deref() == Some(line.as_slice()),
            "check_declined accepts {reason:?}, which reads back as {got:?}"
        );
    }
    for (reason, want) in [
        (
            "",
            "a reason is one line, not empty, with no space at either end",
        ),
        (
            " no cells",
            "a reason is one line, not empty, with no space at either end",
        ),
        (
            "no cells ",
            "a reason is one line, not empty, with no space at either end",
        ),
        (
            "no\ncells",
            "a reason is one line, not empty, with no space at either end",
        ),
        (
            "no\rcells",
            "a reason is one line, not empty, with no space at either end",
        ),
        (
            "-- no cells --",
            "its line 1 is shaped like a section marker",
        ),
    ] {
        match check_declined(reason) {
            Err(err)
                if err.to_string().contains(want)
                    && err.to_string().starts_with(&format!(
                        "{} can't be held in a declined section: ",
                        quote(reason)
                    )) => {}
            got => panic!("check_declined({reason:?}) = {got:?}, want an error holding {want:?}"),
        }
    }
    if let Err(err) = check_declined("the first cell already refers to itself") {
        panic!("check_declined of a reason a probe gives: {err}");
    }
}
