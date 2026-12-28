// Ported from github.com/sdboyer/hypercase/archive/variants_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use jenny::fs::{Fs, Step, walk_dir};
use jenny::quote::quote;

use super::{DECLINED, InputId, check_declined, split_input};
use crate::archive::TestId;
use crate::archive::{
    Archive, Section, Statement, hand_written, parse, parse_gaps, parse_gaps_in, placed,
};
use crate::internal::testutil::test_fs;
use crate::toolchain::LANG;

/// The walkthrough's twice.txtar at step 7, in place. Go:
/// twiceWithVariants.
const TWICE_WITH_VARIANTS: &str = "A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- properties --
anti circular
-- gaps --
perturbation/renamed/go evaluate/go A2 prints as 6.0. Waits on sheets#9.
-- out/evaluate/go/values.txt --
A1 6
B1 3
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/properties --
circular
anti first-row-empty
-- variant/cycle/in/sheet/B1 --
=A1
-- variant/cycle/out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
-- variant/missing/about --
B1 is gone, so A1 refers to a cell that doesn't exist.
-- variant/missing/flaws --
dangling
-- variant/missing/delete --
sheet/B1
-- variant/missing/out/resolve/go/error.txt --
A1: B1 doesn't exist
-- perturbation/looped/go/in/sheet/A1 --
=A1
-- perturbation/looped/go/out/resolve/go/error.txt --
A1 -> A1: cycle
-- perturbation/renamed/go/in/sheet/A2 --
=B2*2
-- perturbation/renamed/go/in/sheet/B2 --
3
-- perturbation/renamed/go/delete --
sheet/A1
sheet/B1
-- perturbation/renamed/go/out/evaluate/go/values.txt --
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
    let inputs: Vec<String> = vs.iter().map(|v| v.id.to_string()).collect();
    assert_eq!(
        inputs,
        [
            "variant/cycle",
            "variant/missing",
            "perturbation/looped/go",
            "perturbation/renamed/go"
        ],
        "the variants"
    );
    assert_eq!(vs[0].flaws, ["circular"], "variant/cycle's flaws");
    let statement = |property: &str, anti| Statement {
        property: property.to_owned(),
        anti,
    };
    assert_eq!(
        vs[0].properties,
        [
            statement("circular", false),
            statement("first-row-empty", true)
        ],
        "variant/cycle's properties"
    );
    assert_eq!(
        checked.properties(),
        [statement("circular", true)],
        "the base's properties: a variant's statements are its own"
    );
    let got = checked.flaws();
    assert!(
        got.is_empty(),
        "the base states {got:?}: a variant's flaws are its own"
    );
    let gaps = checked.gaps();
    assert!(
        gaps.len() == 1
            && gaps[0].perturbation == InputId::perturbation("renamed", LANG.go)
            && gaps[0].test == TestId::new("evaluate", LANG.go)
            && gaps[0].text == b"A2 prints as 6.0. Waits on sheets#9.",
        "the base's gaps are {gaps:?}"
    );
    assert_eq!(
        gaps[0].case(),
        "perturbation/renamed/go evaluate/go",
        "the gap's case"
    );

    let views: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::from([
        (
            "variant/cycle",
            BTreeMap::from([("sheet/A1", "=B1*2\n"), ("sheet/B1", "=A1\n")]),
        ),
        ("variant/missing", BTreeMap::from([("sheet/A1", "=B1*2\n")])),
        (
            "perturbation/looped/go",
            BTreeMap::from([("sheet/A1", "=A1\n"), ("sheet/B1", "3\n")]),
        ),
        (
            "perturbation/renamed/go",
            BTreeMap::from([("sheet/A2", "=B2*2\n"), ("sheet/B2", "3\n")]),
        ),
    ]);
    let base = a.base();
    for v in &vs {
        let want = &views[v.id.to_string().as_str()];
        let view = base.variant_view(v);
        let paths: Vec<&str> = want.keys().copied().collect();
        if let Err(err) = test_fs(&view, &paths) {
            panic!("{}'s view: {err}", v.id);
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
        assert_eq!(got, want_owned, "{}'s view", v.id);
        // The sections that record the view are those the archive holds.
        let files: BTreeMap<String, Vec<u8>> = want
            .iter()
            .map(|(p, d)| ((*p).to_owned(), d.as_bytes().to_vec()))
            .collect();
        let mut names = Vec::new();
        for s in base.variant_sections(&v.id, &files) {
            let held = a.section(&s.name);
            assert!(
                held == Some(s.data.as_slice()),
                "{}: variant_sections gives {} as {:?}, and the archive holds {held:?}",
                v.id,
                s.name,
                String::from_utf8_lossy(&s.data)
            );
            names.push(s.name);
        }
        let held: Vec<String> = a
            .sections
            .iter()
            .filter(|s| {
                s.name.starts_with(&format!("{}/in/", v.id)) || s.name == format!("{}/delete", v.id)
            })
            .map(|s| s.name.clone())
            .collect();
        assert_eq!(
            names, held,
            "{}: variant_sections names, and the archive's inputs",
            v.id
        );
    }
    let same = BTreeMap::from([
        ("sheet/A1".to_owned(), b"=B1*2\n".to_vec()),
        ("sheet/B1".to_owned(), b"3\n".to_vec()),
    ]);
    let got = base.variant_sections(&InputId::perturbation("same", LANG.go), &same);
    assert!(
        got.is_empty(),
        "a view equal to the base's gives sections {got:?}"
    );
}

/// Go: TestSplitInput.
#[test]
fn test_split_input() {
    for (section, input, rest) in [
        ("in/sheet/A1", InputId::BASE, "in/sheet/A1"),
        ("gaps", InputId::BASE, "gaps"),
        (
            "variant/cycle/in/sheet/B1",
            InputId::variant("cycle"),
            "in/sheet/B1",
        ),
        ("variant/cycle/about", InputId::variant("cycle"), "about"),
        (
            "perturbation/looped/go/delete",
            InputId::perturbation("looped", LANG.go),
            "delete",
        ),
        (
            "perturbation/looped/go",
            InputId::perturbation("looped", LANG.go),
            "",
        ),
        ("variant", InputId::variant(""), ""),
    ] {
        assert_eq!(
            split_input(section),
            (input, rest),
            "split_input({section:?})"
        );
    }
}

/// Go: TestHandWritten.
#[test]
fn test_hand_written() {
    for (name, want) in [
        ("in/sheet/A1", true),
        ("flaws", true),
        ("properties", true),
        ("gaps", true),
        ("out/calc/go/values.txt", false),
        ("via/parse/go/sheet/sheet.json", false),
        ("variant/cycle/about", true),
        ("variant/cycle/in/sheet/B1", true),
        ("variant/cycle/delete", true),
        ("variant/cycle/flaws", true),
        ("variant/cycle/properties", true),
        ("variant/cycle/gaps", true),
        ("variant/cycle/out/calc/go/x", false),
        ("variant/cycle/via/parse/go/sheet/x", false),
        ("perturbation/looped/go/in/sheet/A1", false),
        ("perturbation/looped/go/delete", false),
        ("perturbation/looped/go/declined", false),
        ("perturbation/looped/go/out/calc/go/x", false),
        ("perturbation/looped/go/via/parse/go/s/x", false),
        // A name the grammar refuses is no section's of an archive the
        // check passes.
        ("perturbation/looped/go/anything/odd", false),
        ("via/parse/go/sheet.json", false),
        ("in/sheet.json", false),
    ] {
        assert_eq!(hand_written(name), want, "hand_written({name:?})");
    }
}

/// Each problem of a variant's form, named by its section. Go:
/// TestVariantProblems.
#[test]
fn test_variant_problems() {
    const BASE: &str = "An input.\n-- in/sheet/A1 --\n=B1*2\n-- in/sheet/B1 --\n3\n";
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
                "variant/cycle/notes: notes is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, differences, via and out",
            ],
        ),
        (
            "unknown perturbation section",
            "-- perturbation/looped/go/about --\nx\n",
            &[
                "perturbation/looped/go/about: about is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written",
            ],
        ),
        // A perturbation's declined section says why it declines the base,
        // which the runs compare with what the perturbation says, and the
        // update of the package that owns it rewrites: what it holds, and
        // what else the variant holds beside it, are no problem of form.
        (
            "perturbation declined",
            "-- perturbation/looped/go/declined --\nthe first cell already refers to itself\n",
            &[],
        ),
        (
            "perturbation declined, two lines",
            "-- perturbation/looped/go/declined --\na\nb\n",
            &[],
        ),
        (
            "perturbation declined, empty",
            "-- perturbation/looped/go/declined --\n",
            &[],
        ),
        (
            "perturbation declined beside inputs",
            "-- perturbation/looped/go/in/sheet/A1 --\n=A1\n-- perturbation/looped/go/declined --\nx\n",
            &[],
        ),
        (
            "declined below",
            "-- perturbation/looped/go/declined/x --\nx\n",
            &["perturbation/looped/go/declined/x: declined is one section, with nothing below it"],
        ),
        (
            "delete below",
            "-- perturbation/looped/go/delete/x --\nx\n",
            &["perturbation/looped/go/delete/x: delete is one section, with nothing below it"],
        ),
        (
            "variant declined",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/declined --\nx\n",
            &["variant/cycle/declined: declined is not one of a hand-written variant's sections"],
        ),
        (
            "perturbation flaws",
            "-- perturbation/looped/go/flaws --\ncircular\n",
            &["perturbation/looped/go/flaws: flaws is not one of a perturbation's sections"],
        ),
        // A perturbation gives its variant no properties, and states none
        // for it: the variant is classified by a hypothesis's predicate
        // alone.
        (
            "perturbation properties",
            "-- perturbation/looped/go/properties --\ncircular\n",
            &[
                "perturbation/looped/go/properties: properties is not one of a perturbation's sections",
            ],
        ),
        (
            "properties below",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/properties/x --\ncircular\n",
            &["variant/cycle/properties/x: properties is one section, with nothing below it"],
        ),
        (
            "bad properties",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/properties --\nnot circular\n",
            &[
                r#"variant/cycle/properties, line 1: "not circular" is neither a property's name, which states P, nor anti, one space and a property's name, which states anti-P"#,
            ],
        ),
        (
            "empty properties",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/properties --\n",
            &[
                "variant/cycle/properties: the section is empty; an input that states no property has no properties section",
            ],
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
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via/parse/go/sheet/x --\nx\n",
            &[],
        ),
        (
            "perturbation via",
            "-- perturbation/looped/go/via/parse/go/sheet/x --\nx\n",
            &[],
        ),
        (
            "via with no converter",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via/x --\nx\n",
            &[
                "variant/cycle/via/x: a product belongs under its converter and the language of the hypercase that ran it, as variant/cycle/via/<converter>/<lang>/<tree>/<file>",
            ],
        ),
        (
            "bare via",
            "-- via --\nx\n",
            &[
                "via: a product belongs under its converter and the language of the hypercase that ran it, as via/<converter>/<lang>/<tree>/<file>",
            ],
        ),
        (
            "variant's bare via",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via --\nx\n",
            &[
                "variant/cycle/via: a product belongs under its converter and the language of the hypercase that ran it, as variant/cycle/via/<converter>/<lang>/<tree>/<file>",
            ],
        ),
        (
            "via with no tree",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via/parse/go/x --\nx\n",
            &[
                "variant/cycle/via/parse/go/x: a product's file belongs in a tree, as variant/cycle/via/parse/go/<tree>/<file>",
            ],
        ),
        (
            "perturbation via with no tree",
            "-- perturbation/looped/go/via/parse/go/x --\nx\n",
            &[
                "perturbation/looped/go/via/parse/go/x: a product's file belongs in a tree, as perturbation/looped/go/via/parse/go/<tree>/<file>",
            ],
        ),
        (
            "via params",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/via/parse/go/params/x --\nx\n",
            &[
                "variant/cycle/via/parse/go/params/x: the tree name params is reserved in every input view, a product's included",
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
            "output with no test",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/out/x --\n1\n",
            &[
                "variant/cycle/out/x: an output belongs under its test and the language of the hypercase that ran it, as variant/cycle/out/<test>/<lang>/<file>",
            ],
        ),
        (
            "bad flaws",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/flaws --\nCircular\n",
            &[r#"variant/cycle/flaws, line 1: "Circular" is not one flaw's name"#],
        ),
        (
            "empty flaws",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/flaws --\n",
            &["variant/cycle/flaws: the section is empty"],
        ),
        (
            "perturbation line in a variant's gaps",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/gaps --\nperturbation/looped/go calc/go x. Waits on sheets#1.\n",
            &[
                "variant/cycle/gaps, line 1: the line starts with perturbation/looped/go, and a hand-written variant's gaps mark its own cases",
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
            "-- perturbation/same/go/in/sheet/B1 --\n3\n",
            &[],
        ),
        (
            "perturbation delete a missing path",
            "-- perturbation/trim/go/in/sheet/A1 --\n1\n-- perturbation/trim/go/delete --\nsheet/C1\n",
            &[],
        ),
        (
            "perturbation delete twice",
            "-- perturbation/trim/go/delete --\nsheet/B1\nsheet/B1\n",
            &[],
        ),
        (
            "perturbation delete empty",
            "-- perturbation/trim/go/in/sheet/A1 --\n1\n-- perturbation/trim/go/delete --\n",
            &[],
        ),
        (
            "perturbation overlay and delete",
            "-- perturbation/trim/go/in/sheet/B1 --\n=A1\n-- perturbation/trim/go/delete --\nsheet/B1\n",
            &[],
        ),
        (
            "perturbation file below a base file",
            "-- perturbation/deep/go/in/sheet/B1/x --\n1\n",
            &[],
        ),
        (
            "file below a base file",
            "-- variant/deep/in/sheet/B1/x --\n1\n",
            &["variant/deep: the variant's input view holds sheet/B1, and sheet/B1/x below it"],
        ),
        (
            "base after a variant",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- flaws --\ncircular\n",
            &["flaws: the base's hand-written section sits after a variant's"],
        ),
        (
            "variant split",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/missing/delete --\nsheet/B1\n-- variant/cycle/flaws --\ncircular\n",
            &[
                "variant/cycle/flaws: the section sits apart from variant/cycle's other hand-written sections",
            ],
        ),
        // A perturbation's variant whose inputs an update removed leaves its
        // outputs, which are orphans, not a problem of form.
        (
            "perturbation leftovers",
            "-- perturbation/looped/go/out/calc/go/error.txt --\nx\n",
            &[],
        ),
        // The hypercase that makes a perturbation's variant runs its cases,
        // so no test of another language has one there.
        (
            "perturbation output of another language",
            "-- perturbation/looped/go/out/calc/rust/error.txt --\nx\n",
            &[
                "perturbation/looped/go/out/calc/rust/error.txt: the hypercase that makes a perturbation's variant runs its cases, so a section under perturbation/looped/go/ belongs to a test of go, not of rust",
            ],
        ),
        // Update-written sections between an input's hand-written ones don't
        // split it.
        (
            "variant around outputs",
            "-- variant/cycle/in/sheet/B1 --\n=A1\n-- variant/cycle/out/calc/go/x --\n1\n-- variant/cycle/flaws --\ncircular\n",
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
        b"calc/go x. Waits on sheets#1.\nperturbation/looped/go calc/go y. Waits on sheets#2.\nperturbation/renamed/rust calc/rust z.\n",
    );
    assert!(ps.is_empty(), "{ps:?}");
    let cases: Vec<String> = gaps
        .iter()
        .map(|g| format!("{}: {}", g.case(), String::from_utf8_lossy(&g.text)))
        .collect();
    assert_eq!(
        cases,
        [
            "calc/go: x. Waits on sheets#1.",
            "perturbation/looped/go calc/go: y. Waits on sheets#2.",
            "perturbation/renamed/rust calc/rust: z."
        ],
        "the cases"
    );
    for (data, want) in [
        (
            "perturbation/looped/go calc/go x.\nperturbation/looped/go calc/go y.\n",
            "gaps, line 2: lines 1 and 2 both mark the case of perturbation/looped/go calc/go",
        ),
        (
            "perturbation/Looped/go calc/go x.\n",
            r#"gaps, line 1: the line starts with "perturbation/Looped/go", which is not perturbation/<name>/<lang> for a perturbation's name"#,
        ),
        (
            "perturbation/looped/ calc/go x.\n",
            r#"gaps, line 1: the line starts with "perturbation/looped/", which is not perturbation/<name>/<lang> for a perturbation's name"#,
        ),
        (
            "perturbation/looped calc/go x.\n",
            r#"gaps, line 1: the line starts with "perturbation/looped", which is not perturbation/<name>/<lang> for a perturbation's name"#,
        ),
        (
            "perturbation/looped/Go calc/go x.\n",
            r#"gaps, line 1: the line starts with "perturbation/looped/Go", which is not perturbation/<name>/<lang> for a perturbation's name"#,
        ),
        (
            "perturbation/looped/go Calc/go x.\n",
            r#"gaps, line 1: the line names perturbation/looped/go, then "Calc/go", which is not a test: one is written <name>/<lang>"#,
        ),
        (
            "perturbation/looped/go calc x.\n",
            r#"gaps, line 1: the line names perturbation/looped/go, then "calc", which is not a test: one is written <name>/<lang>"#,
        ),
        (
            "perturbation/looped/go calc/go\n",
            "gaps, line 1: the line names perturbation/looped/go calc/go and has no text",
        ),
        (
            "perturbation/looped/go\n",
            r#"gaps, line 1: the line names perturbation/looped/go, then "", which is not a test: one is written <name>/<lang>"#,
        ),
        (
            "perturbation/looped/rust calc/go x.\n",
            "gaps, line 1: the line names perturbation/looped/rust, then calc/go, a test of another language: the hypercase that makes a perturbation's variant runs its cases, so the test is calc/rust",
        ),
    ] {
        let (_, ps) = parse_gaps(data.as_bytes());
        assert!(
            ps.len() == 1 && ps[0].to_string().starts_with(want),
            "parse_gaps({data:?}) = {ps:?}, want {want:?}"
        );
    }
    // The base's cases and a perturbation's are distinct.
    let (_, ps) = parse_gaps(b"calc/go x.\nperturbation/looped/go calc/go x.\n");
    assert!(
        ps.is_empty(),
        "a base line and a perturbation line for one test: {ps:?}"
    );
}

/// A line of the base's gaps that names a perturbation's variant, then
/// `*`, marks the variant itself, whatever the test, in the language of the
/// hypercase that made it. A line whose next word is a test of the
/// variant's language marks that case on the variant, apart from the
/// variant's own line; one whose next word is neither, a test's name with a
/// typo among them, is a problem. Each line is its case, one space and its
/// text. Go: TestBaseGapsMarkVariants.
#[test]
fn test_base_gaps_mark_variants() {
    let (gaps, ps) = parse_gaps(
        b"perturbation/looped/go * looped declines the base. Waits on sheets#11.\nperturbation/looped/go calc/go y.\nperturbation/renamed/rust * calc/go is the wrong word. Waits on sheets#12.\n",
    );
    assert!(ps.is_empty(), "{ps:?}");
    let mut got = Vec::new();
    for g in &gaps {
        got.push(format!(
            "{} {} {}: {}",
            g.case(),
            g.marks_variant(),
            g.lang(),
            String::from_utf8_lossy(&g.text)
        ));
        let mut line = format!("{} ", g.case()).into_bytes();
        line.extend_from_slice(&g.text);
        assert_eq!(
            line,
            g.raw,
            "line {} is {:?}, and its case and text are {:?}",
            g.line,
            String::from_utf8_lossy(&g.raw),
            String::from_utf8_lossy(&line)
        );
    }
    assert_eq!(
        got,
        [
            "perturbation/looped/go * true go: looped declines the base. Waits on sheets#11.",
            "perturbation/looped/go calc/go false go: y.",
            "perturbation/renamed/rust * true rust: calc/go is the wrong word. Waits on sheets#12.",
        ],
        "the lines"
    );
    let g = &gaps[0];
    assert!(
        g.perturbation == InputId::perturbation("looped", "go") && g.test.is_zero() && !g.variants,
        "the variant's line is {g:?}, want perturbation/looped/go and no test"
    );
    for (data, want) in [
        (
            "perturbation/looped/go * x.\nperturbation/looped/go * y.\n",
            "gaps, line 2: lines 1 and 2 both mark the variant perturbation/looped/go",
        ),
        (
            "perturbation/looped/go *\n",
            "gaps, line 1: the line names perturbation/looped/go * and has no text: say what is right, and the issue it waits on",
        ),
        (
            "perturbation/looped/go * \n",
            "gaps, line 1: the line names perturbation/looped/go * and has no text: say what is right, and the issue it waits on",
        ),
        (
            "perturbation/looped/go *  x.\n",
            "gaps, line 1: the * is followed by more than one space",
        ),
        (
            "perturbation/looped/go calc z.\n",
            r#"gaps, line 1: the line names perturbation/looped/go, then "calc", which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/rust; or *, which marks the variant itself"#,
        ),
        (
            "perturbation/looped/go calc/rust x.\n",
            "gaps, line 1: the line names perturbation/looped/go, then calc/rust, a test of another language: the hypercase that makes a perturbation's variant runs its cases, so the test is calc/go",
        ),
        (
            "variant/* * x.\n",
            r#"gaps, line 1: the line names variant/*, then "*", which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/rust"#,
        ),
    ] {
        let (_, ps) = parse_gaps(data.as_bytes());
        assert!(
            ps.len() == 1 && ps[0].to_string() == want,
            "parse_gaps({data:?}) = {ps:?}, want {want:?}"
        );
    }
    // A hand-written variant's gaps mark its own cases, and no
    // perturbation's variant.
    let (_, ps) = parse_gaps_in("variant/cycle/gaps", b"perturbation/looped/go * x.\n");
    let want = "variant/cycle/gaps, line 1: the line starts with perturbation/looped/go, and a hand-written variant's gaps mark its own cases. A known gap in a perturbation's variant is a line of the base's gaps";
    assert!(
        ps.len() == 1 && ps[0].to_string() == want,
        "a variant's line for a perturbation's variant: {ps:?}, want {want:?}"
    );
}

/// A variant/* line of the base's gaps names a test, whose base's case a
/// line of its own must mark, wherever that line is. It reads apart from a
/// test's name and from a perturbation's line, and a hand-written
/// variant's gaps hold none. Go: TestBaseGapsWithVariants.
#[test]
fn test_base_gaps_with_variants() {
    let (gaps, ps) = parse_gaps(
        b"variant/* calc/go x. Waits on sheets#1.\ncalc/go x. Waits on sheets#1.\nperturbation/looped/go calc/go y.\n",
    );
    assert!(ps.is_empty(), "{ps:?}");
    let got: Vec<String> = gaps
        .iter()
        .map(|g| {
            format!(
                "{} {}: {}",
                g.case(),
                g.variants,
                String::from_utf8_lossy(&g.text)
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            "variant/* calc/go true: x. Waits on sheets#1.",
            "calc/go false: x. Waits on sheets#1.",
            "perturbation/looped/go calc/go false: y."
        ],
        "the cases"
    );
    for (data, want) in [
        (
            "variant/* calc/go x.\n",
            "gaps, line 1: the line marks the case of calc/go in each hand-written variant whose failure is the base's, and no line marks the base's case of calc/go. Add the base's line, or remove this one",
        ),
        (
            "perturbation/looped/go calc/go y.\nvariant/* calc/go x.\n",
            "gaps, line 2: the line marks the case of calc/go in each hand-written variant whose failure is the base's, and no line marks the base's case of calc/go",
        ),
        // The base's line is a test in one language, and marks no other
        // language's case.
        (
            "calc/rust x.\nvariant/* calc/go x.\n",
            "gaps, line 2: the line marks the case of calc/go in each hand-written variant whose failure is the base's, and no line marks the base's case of calc/go",
        ),
        (
            "calc/go x.\nvariant/* calc/go x.\nvariant/* calc/go y.\n",
            "gaps, line 3: lines 2 and 3 are both variant/* calc/go",
        ),
        (
            "calc/go x.\nvariant/cycle calc/go x.\n",
            r#"gaps, line 2: the line starts with "variant/cycle", which is not variant/*: a hand-written variant's own gaps mark its cases"#,
        ),
        (
            "calc/go x.\nvariant/* Calc/go x.\n",
            r#"gaps, line 2: the line names variant/*, then "Calc/go", which is not a test: one is written <name>/<lang>"#,
        ),
        (
            "calc/go x.\nvariant/* calc/go\n",
            "gaps, line 2: the line names variant/* calc/go and has no text",
        ),
        (
            "calc/go x.\nvariant/*  calc/go x.\n",
            r#"gaps, line 2: the line names variant/*, then "", which is not a test: one is written <name>/<lang>"#,
        ),
        // The base's line, with a problem of its own, is still the base's
        // line for the test.
        (
            "calc/go  x.\nvariant/* calc/go x.\n",
            "gaps, line 1: the test is followed by more than one space",
        ),
        (
            "calc/go\nvariant/* calc/go x.\n",
            "gaps, line 1: the line names calc/go and has no text",
        ),
    ] {
        let (_, ps) = parse_gaps(data.as_bytes());
        assert!(
            ps.len() == 1 && ps[0].to_string().starts_with(want),
            "parse_gaps({data:?}) = {ps:?}, want {want:?}"
        );
    }
    // Problems come in the order of their lines, the base's line's absence
    // among them.
    let (_, ps) = parse_gaps(b"variant/* calc/go x.\nnope\n");
    assert!(
        ps.len() == 2 && ps[0].line == 1 && ps[1].line == 2,
        "the problems are {ps:?}, want one on line 1, then one on line 2"
    );
    // A hand-written variant's gaps mark its own cases.
    let (_, ps) = parse_gaps_in("variant/cycle/gaps", b"variant/* calc/go x.\n");
    let want = "variant/cycle/gaps, line 1: the line starts with variant/*, and a hand-written variant's gaps mark its own cases. A gap the base's hand-written variants share is a line of the base's gaps";
    assert!(
        ps.len() == 1 && ps[0].to_string() == want,
        "a variant's variant/* line: {ps:?}, want {want:?}"
    );
}

/// Go: TestVariantDescriptions.
#[test]
fn test_variant_descriptions() {
    let a = parse(
        b"An input.\n-- in/sheet/A1 --\n1\n\
-- variant/a/in/sheet/A1 --\n2\n\
-- variant/b/about --\n\n-- variant/b/in/sheet/A1 --\n3\n\
-- variant/c/about --\nnote: a key and a value.\n-- variant/c/in/sheet/A1 --\n4\n\
-- perturbation/t/go/in/sheet/A1 --\n5\n",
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

/// place puts every update-written section of every input in its place,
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
    let b = parse(b"An input.\n-- in/x/a --\n1\n-- variant/z/in/x/a --\n2\n-- variant/b/out/c/go/f --\n1\n-- variant/a/out/c/go/f --\n1\n-- out/c/go/f --\n0\n");
    let want = "An input.\n-- in/x/a --\n1\n-- out/c/go/f --\n0\n-- variant/z/in/x/a --\n2\n-- variant/a/out/c/go/f --\n1\n-- variant/b/out/c/go/f --\n1\n";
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
        let name = format!("perturbation/looped/go/{DECLINED}");
        let line = [&reason[..], b"\n"].concat();
        let data = Archive {
            comment: b"An input.\n".to_vec(),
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

/// A perturbation's reason for declining a base is text. A reason that
/// isn't UTF-8 is unfit for a declined section, and an archive whose
/// declined section isn't UTF-8 has a problem of form, so no run reads its
/// bytes as a reason. Go: TestDeclinedUTF8.
#[test]
fn test_declined_utf8() {
    match check_declined(b"a \xff reason") {
        Err(err)
            if err.to_string()
                == r#""a \xff reason" can't be a declined section's reason: it isn't UTF-8"# => {}
        got => panic!("check_declined of a reason that isn't UTF-8 = {got:?}"),
    }
    let a = parse(
        b"A sheet.\n-- in/sheet/A1 --\n1\n-- perturbation/looped/go/declined --\na \xff reason\n",
    );
    match a.check() {
        Err(ps)
            if ps.len() == 1
                && ps[0].to_string()
                    == "perturbation/looped/go/declined: the section isn't UTF-8: a declined section is a reason, which is text" =>
            {}
        got => panic!("the problems of a declined section that isn't UTF-8 are {got:?}"),
    }
    if let Err(ps) =
        parse(b"A sheet.\n-- in/sheet/A1 --\n1\n-- perturbation/looped/go/declined --\na reason\n")
            .check()
    {
        panic!("a declined section that is UTF-8 has problems: {ps:?}");
    }
}
