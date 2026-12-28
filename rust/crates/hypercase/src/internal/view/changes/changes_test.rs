// Ported from github.com/sdboyer/hypercase/internal/view/changes_test.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::super::hypercase::hypercase_test::{
    DIVIDE_A, EMPTY_A, LOOP_A, PRICES_A, WIDE_A, corpus, go_case, go_id, go_name, go_names,
    go_test, hypercase, in_rust, input, kase, path, ranked, raw_views, row, section, sheets, strs,
    text, type_node, unlisted,
};
use super::super::{
    Archive, BASE, Case, CaseChange, Changes, HAND_VARIANT, InputOrder, KIND_APPEARED, KIND_BYTES,
    KIND_DISAPPEARED, KIND_GAP, KIND_OUTCOME, KIND_RANGES, KIND_STANDING, KindCount, MARK_FAILED,
    MARK_GAP, MARK_PASSED, Map, MarkCount, MemberChange, Model, PERTURBATION_VARIANT, RowOrder,
    STAND_NO_OUTCOME, STAND_STOPPED, SUITE, Stated, Test, TestGroupOrder, TestLang, TestLangOrder,
    TestOrder, Text, Unchanged, Unreached, compare, new_matrix, plain_text,
};
use crate::archive::TestId;
use crate::internal::json;
use crate::toolchain::LANG;

/// A hypercase's change of one variant, or `None`. Go: memberOf.
pub(crate) fn member_of<'a>(
    ch: &'a Changes,
    archive: &str,
    test: &str,
    variant: &str,
) -> Option<&'a MemberChange> {
    ch.hypercases
        .iter()
        .filter(|h| h.archive == archive && h.test == test)
        .flat_map(|h| &h.members)
        .find(|m| m.input == variant)
}

/// A case change test: the base and the head, each the sheets model as
/// `base` and `head` change it, the report's changes, and the member of
/// a hypercase, by archive, test and variant, with the mark and kinds it
/// should have.
struct MarkCase {
    name: &'static str,
    base: fn(&mut Model),
    head: fn(&mut Model),
    changes: Vec<CaseChange>,
    archive: &'static str,
    test: &'static str,
    cases: &'static str,
    mark: &'static str,
    kinds: &'static [&'static str],
}

/// Gives the sheet corpus's row's case a gap of the text, a known
/// gap where the case is present, or none for no text. Go:
/// TestCompareMarks' gap.
fn gap(m: &mut Model, row: usize, kase: usize, line: &str) {
    let c = &mut m.corpora[2].rows[row].cases[kase];
    (c.gap, c.known_gap) = (Text::default(), false);
    if !line.is_empty() {
        (c.gap, c.known_gap) = (text(line), c.present);
    }
}

/// Go: TestCompareMarks. A change is failed where the run fails its case at
/// the head, its test having failed or panicked on it, and no gap marks it;
/// gap where a gap marks its case at one revision and not the other, on a
/// case that exists or one that doesn't, or marks it and the change is more
/// than the gap's words, as for a known gap; and passed otherwise, as for a
/// case that failed at the base and passes at the head, and one that failed
/// and is gone.
#[test]
fn test_compare_marks() {
    fn same(_: &mut Model) {}
    let tcs = [
        MarkCase {
            name: "failed",
            base: same,
            head: same,
            changes: ranked(KIND_BYTES, "sheet/loop", &["calc"]),
            archive: LOOP_A,
            test: "calc/go",
            cases: "sheet/loop",
            mark: MARK_FAILED,
            kinds: &[KIND_BYTES],
        },
        MarkCase {
            name: "panicked",
            base: same,
            head: same,
            changes: ranked(KIND_BYTES, "sheet/loop", &["format"]),
            archive: LOOP_A,
            test: "format/go",
            cases: "sheet/loop",
            mark: MARK_FAILED,
            kinds: &[KIND_BYTES],
        },
        MarkCase {
            name: "failed and a known gap",
            base: same,
            head: |m| {
                let c = &mut m.corpora[2].rows[2].cases[1];
                (c.outcome, c.state) = ("failed".to_owned(), "failed".to_owned());
            },
            changes: ranked(
                KIND_BYTES,
                "sheet/divide/perturbation/looped/go",
                &["resolve"],
            ),
            archive: DIVIDE_A,
            test: "resolve/go",
            cases: "sheet/divide/perturbation/looped/go",
            mark: MARK_GAP,
            kinds: &[KIND_BYTES],
        },
        MarkCase {
            name: "a known gap at both, the case changed",
            base: same,
            head: same,
            changes: ranked(
                KIND_OUTCOME,
                "sheet/divide/perturbation/looped/go",
                &["resolve"],
            ),
            archive: DIVIDE_A,
            test: "resolve/go",
            cases: "sheet/divide/perturbation/looped/go",
            mark: MARK_GAP,
            kinds: &[KIND_OUTCOME],
        },
        MarkCase {
            name: "a gap reworded alone",
            base: same,
            head: |m| gap(m, 2, 1, "resolve misses the cycle (#10)"),
            changes: Vec::new(),
            archive: DIVIDE_A,
            test: "resolve/go",
            cases: "sheet/divide/perturbation/looped/go",
            mark: MARK_PASSED,
            kinds: &[KIND_GAP],
        },
        MarkCase {
            name: "a gap added",
            base: same,
            head: |m| gap(m, 0, 0, "parse is slow (#11)"),
            changes: Vec::new(),
            archive: DIVIDE_A,
            test: "parse/go",
            cases: "sheet/divide",
            mark: MARK_GAP,
            kinds: &[KIND_GAP],
        },
        MarkCase {
            name: "a gap removed",
            base: same,
            head: |m| gap(m, 2, 1, ""),
            changes: Vec::new(),
            archive: DIVIDE_A,
            test: "resolve/go",
            cases: "sheet/divide/perturbation/looped/go",
            mark: MARK_GAP,
            kinds: &[KIND_GAP],
        },
        MarkCase {
            name: "a gap on no case removed",
            base: same,
            head: |m| m.corpora[1].rows[0].cases[2].gap = Text::default(),
            changes: Vec::new(),
            archive: WIDE_A,
            test: "evaluate/go",
            cases: "grid/wide",
            mark: MARK_GAP,
            kinds: &[KIND_GAP],
        },
        MarkCase {
            name: "passed",
            base: same,
            head: same,
            changes: ranked(KIND_BYTES, "csv/prices", &["calc"]),
            archive: PRICES_A,
            test: "calc/go",
            cases: "csv/prices",
            mark: MARK_PASSED,
            kinds: &[KIND_BYTES],
        },
        MarkCase {
            name: "failed at the base alone",
            base: |m| {
                let c = &mut m.corpora[0].rows[0].cases[2];
                (c.outcome, c.state, c.fails) = ("failed".to_owned(), "failed".to_owned(), true);
            },
            head: same,
            changes: ranked(KIND_BYTES, "csv/prices", &["calc"]),
            archive: PRICES_A,
            test: "calc/go",
            cases: "csv/prices",
            mark: MARK_PASSED,
            kinds: &[KIND_BYTES],
        },
        MarkCase {
            name: "failed and gone",
            base: same,
            head: |m| {
                m.corpora[2].rows.remove(3);
            },
            changes: ranked(KIND_DISAPPEARED, "sheet/loop", &["calc"]),
            archive: LOOP_A,
            test: "calc/go",
            cases: "sheet/loop",
            mark: MARK_PASSED,
            kinds: &[KIND_DISAPPEARED],
        },
    ];
    for tc in tcs {
        let (mut base, mut head) = (sheets(), sheets());
        (tc.base)(&mut base);
        (tc.head)(&mut head);
        let ch = compare(&base, &head, &tc.changes);
        let m = member_of(&ch, tc.archive, tc.test, tc.cases);
        assert!(
            m.is_some_and(|m| m.mark == tc.mark && m.kinds == strs(tc.kinds)),
            "{}: {} under {}: {m:?}, want marked {}, of kinds {:?}",
            tc.name,
            tc.cases,
            tc.test,
            tc.mark,
            tc.kinds
        );
    }
}

/// Go: TestCompareKinds. A member's kinds are the report's rank of its
/// case, then the kinds the report ranks no case on, in KINDS' order; a
/// standing that changed is a kind only where the report ranks no case of
/// it.
#[test]
fn test_compare_kinds() {
    let mut head = sheets();
    let c = &mut head.corpora[2].rows[3].cases[2]; // loop × calc
    (c.gap, c.known_gap, c.fails) = (text("calc misses the cycle (#12)"), true, false);
    let ch = compare(
        &sheets(),
        &head,
        &ranked(KIND_RANGES, "sheet/loop", &["calc"]),
    );
    let m = member_of(&ch, LOOP_A, "calc/go", "sheet/loop");
    let want = strs(&[KIND_RANGES, KIND_GAP]);
    assert!(
        m.is_some_and(|m| m.kinds == want),
        "loop under calc: {m:?}, want kinds {want:?}"
    );
    // looped declined loop at the base, and runs on it at the head.
    let mut head = sheets();
    head.corpora[2].rows.push(row(
        "sheet/loop/perturbation/looped/go",
        LOOP_A,
        "perturbation/looped/go/",
        PERTURBATION_VARIANT,
        "looped",
        vec![],
        vec![kase("calc", "passed", "")],
    ));
    head.archives[1].sections.truncate(1);
    let ch = compare(&sheets(), &head, &[]);
    let m = member_of(&ch, LOOP_A, "calc/go", "sheet/loop/perturbation/looped/go");
    assert!(
        m.is_some_and(|m| m.kinds == strs(&[KIND_STANDING])),
        "looped under calc, ranked by no case: {m:?}, want standing changed"
    );
    let ch = compare(
        &sheets(),
        &head,
        &ranked(
            KIND_APPEARED,
            "sheet/loop/perturbation/looped/go",
            &["calc"],
        ),
    );
    let m = member_of(&ch, LOOP_A, "calc/go", "sheet/loop/perturbation/looped/go");
    assert!(
        m.is_some_and(|m| m.kinds == strs(&[KIND_APPEARED])),
        "looped under calc, its case appeared: {m:?}, want appeared alone"
    );
}

/// Changes of each mark and of more than one kind: failed in loop × calc,
/// gap in divide × resolve, and met in divide × parse, prices × calc and
/// divide × calc, the last two of one kind. Go: orderChanges.
fn order_changes() -> Vec<CaseChange> {
    [
        ranked(KIND_BYTES, "csv/prices", &["calc"]),
        ranked(KIND_OUTCOME, "sheet/divide", &["parse"]),
        ranked(KIND_BYTES, "sheet/divide", &["calc"]),
        ranked(KIND_BYTES, "sheet/loop", &["calc"]),
        ranked(
            KIND_OUTCOME,
            "sheet/divide/perturbation/looped/go",
            &["resolve"],
        ),
    ]
    .concat()
}

/// Go: TestCompareOrder. Hypercases are by mark, failed first, then by
/// kind, in KINDS' order, ties in the head's order; a hypercase's mark and
/// kind are its most significant member's.
#[test]
fn test_compare_order() {
    let ch = compare(&sheets(), &sheets(), &order_changes());
    let got: Vec<[&str; 4]> = ch
        .hypercases
        .iter()
        .map(|h| [h.archive.as_str(), &h.test, &h.mark, &h.kind])
        .collect();
    let want = vec![
        [LOOP_A, "calc/go", MARK_FAILED, KIND_BYTES],
        [DIVIDE_A, "resolve/go", MARK_GAP, KIND_OUTCOME],
        [DIVIDE_A, "parse/go", MARK_PASSED, KIND_OUTCOME],
        [PRICES_A, "calc/go", MARK_PASSED, KIND_BYTES],
        [DIVIDE_A, "calc/go", MARK_PASSED, KIND_BYTES],
    ];
    assert_eq!(got, want, "hypercases");
    // divide × calc's most significant member is its new known gap.
    let changes = [
        ranked(KIND_BYTES, "sheet/divide", &["calc"]),
        ranked(KIND_BYTES, "sheet/divide/perturbation/looped/go", &["calc"]),
    ]
    .concat();
    let mut head = sheets();
    head.corpora[2].rows[2].cases[2].gap = text("calc misses the cycle (#13)");
    head.corpora[2].rows[2].cases[2].known_gap = true;
    for h in compare(&sheets(), &head, &changes).hypercases {
        if h.archive == DIVIDE_A && h.test == "calc/go" {
            assert!(
                h.mark == MARK_GAP && h.kind == KIND_BYTES,
                "divide × calc marked {}, of kind {}, want {MARK_GAP}, {KIND_BYTES}",
                h.mark,
                h.kind
            );
        }
    }
}

/// A kind and its count.
fn kind_count(kind: &str, n: usize) -> KindCount {
    KindCount {
        kind: kind.to_owned(),
        n,
    }
}

/// Go: TestCompareSummary. A hypercase counts its members of each kind, in
/// KINDS' order, and those that are a case at the head alone, at the base
/// alone, at both and at neither.
#[test]
fn test_compare_summary() {
    let (mut base, mut head) = (sheets(), sheets());
    // divide's broken goes, and wide comes, in its place; at the head,
    // converting stops at parse on divide's base; looped declined divide at
    // the base, and runs on it at the head.
    head.corpora[2].rows[1] = row(
        "sheet/divide/variant/wide",
        DIVIDE_A,
        "variant/wide/",
        HAND_VARIANT,
        "wide",
        vec![],
        vec![kase("resolve", "passed", "")],
    );
    head.corpora[2].rows[0].cases[1] = kase("resolve", "stopped", "parse");
    base.corpora[2].rows.remove(2);
    base.archives[0].sections.push(section(
        "perturbation/looped/go/declined",
        "A1 already refers to itself\n",
    ));
    let changes = [
        ranked(KIND_OUTCOME, "sheet/divide", &["resolve"]),
        ranked(KIND_APPEARED, "sheet/divide/variant/wide", &["resolve"]),
        ranked(
            KIND_DISAPPEARED,
            "sheet/divide/variant/broken",
            &["resolve"],
        ),
        ranked(
            KIND_APPEARED,
            "sheet/divide/perturbation/looped/go",
            &["resolve"],
        ),
    ]
    .concat();
    let ch = compare(&base, &head, &changes);
    let h = ch
        .hypercases
        .iter()
        .find(|h| h.archive == DIVIDE_A && h.test == "resolve/go")
        .expect("divide × resolve has a change");
    // looped's gap, which marks its case at the head, is new.
    let want = vec![
        kind_count(KIND_OUTCOME, 1),
        kind_count(KIND_DISAPPEARED, 1),
        kind_count(KIND_APPEARED, 2),
        kind_count(KIND_GAP, 1),
    ];
    assert_eq!(h.kinds, want, "divide × resolve's kinds");
    // divide's base is a case at the base alone, wide and looped at the
    // head alone, and broken, stopped at the base, at neither.
    assert_eq!(
        [h.added, h.removed, h.changed, h.other],
        [2, 1, 0, 1],
        "divide × resolve's added, removed, changed and other"
    );
}

/// Go: TestCompareCounts. The changes count the hypercases of each mark,
/// and the variants of each kind, each once over every hypercase, each in
/// its order, a mark or a kind with none left out.
#[test]
fn test_compare_counts() {
    let changes = [
        order_changes(),
        ranked(KIND_BYTES, "sheet/divide/perturbation/looped/go", &["calc"]),
        ranked(KIND_BYTES, "csv/prices", &["parse"]),
    ]
    .concat();
    let ch = compare(&sheets(), &sheets(), &changes);
    let mark_count = |mark: &str, n| MarkCount {
        mark: mark.to_owned(),
        n,
    };
    let want = vec![
        mark_count(MARK_FAILED, 1),
        mark_count(MARK_GAP, 1),
        mark_count(MARK_PASSED, 4),
    ];
    assert_eq!(ch.marks, want, "marks");
    // divide × calc has two members of bytes changed, divide's base and
    // looped; prices' bytes changed under calc and parse, and it counts
    // once.
    let want = vec![kind_count(KIND_OUTCOME, 2), kind_count(KIND_BYTES, 4)];
    assert_eq!(ch.kinds, want, "kinds");
    // Go checks that neither list is nil, which encoding/json writes as
    // null; a Vec is never nil, so its JSON is checked to be a list.
    let ch = compare(&sheets(), &sheets(), &[]);
    let lists = (
        json::marshal(&ch.marks).expect("marks encode"),
        json::marshal(&ch.kinds).expect("kinds encode"),
    );
    assert_eq!(
        lists,
        (b"[]".to_vec(), b"[]".to_vec()),
        "with no change, marks {:?} and kinds {:?}, want both empty",
        ch.marks,
        ch.kinds
    );
}

/// Go: TestCompareChanged. A member that is a case at both revisions counts
/// as changed.
#[test]
fn test_compare_changed() {
    let ch = compare(
        &sheets(),
        &sheets(),
        &ranked(KIND_BYTES, "sheet/divide", &["calc"]),
    );
    for h in &ch.hypercases {
        assert_eq!(
            [h.added, h.removed, h.changed, h.other],
            [0, 0, 1, 0],
            "divide × calc's added, removed, changed and other"
        );
    }
}

/// The row groups and the groups of tests of a layout, each as its type,
/// its mark and its members, by archive or by name, each with its mark.
/// Go: layoutOf.
fn layout_of(ch: &Changes) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    let rows = ch
        .rows
        .iter()
        .map(|g| {
            let mut r = vec![g.r#type.clone(), g.mark.clone()];
            r.extend(g.inputs.iter().map(|i| format!("{} {}", i.archive, i.mark)));
            r
        })
        .collect();
    let tests = ch
        .test_groups
        .iter()
        .map(|g| {
            let mut c = vec![g.r#type.clone(), g.mark.clone()];
            c.extend(g.tests.iter().map(|t| format!("{} {}", t.name, t.mark)));
            c
        })
        .collect();
    (rows, tests)
}

/// Each list of words as strings.
fn lists(l: &[&[&str]]) -> Vec<Vec<String>> {
    l.iter().map(|w| strs(w)).collect()
}

/// The variants with a change of divide's input in a layout, or none.
fn divide_variants(ch: &Changes) -> Vec<String> {
    ch.rows
        .iter()
        .flat_map(|g| &g.inputs)
        .find(|i| i.archive == DIVIDE_A)
        .map(|i| i.variants.clone())
        .unwrap_or_default()
}

/// Go: TestCompareLayout. Row groups and groups of tests, and in each its
/// inputs or its tests, are those with a change first, by their most
/// significant change, then the rest, in the head's order; each counts its
/// members with a change, the inputs and tests with none are counted,
/// unchanged or unreached, and each input lists its variants with a change,
/// by their most significant change, and counts the rest.
#[test]
fn test_compare_layout() {
    let ch = compare(&sheets(), &sheets(), &order_changes());
    let (rows, tests) = layout_of(&ch);
    let (loop_failed, divide_gap, empty_none, prices_passed, wide_none) = (
        format!("{LOOP_A} {MARK_FAILED}"),
        format!("{DIVIDE_A} {MARK_GAP}"),
        format!("{EMPTY_A} "),
        format!("{PRICES_A} {MARK_PASSED}"),
        format!("{WIDE_A} "),
    );
    let want = lists(&[
        &["Sheet", MARK_FAILED, &loop_failed, &divide_gap, &empty_none],
        &["CSV", MARK_PASSED, &prices_passed],
        &["Grid", "", &wide_none],
    ]);
    assert_eq!(rows, want, "rows");
    let (calc, parse, resolve) = (
        format!("calc {MARK_FAILED}"),
        format!("parse {MARK_PASSED}"),
        format!("resolve {MARK_GAP}"),
    );
    let want = lists(&[
        &["Sheet", MARK_FAILED, &calc, &parse],
        &["Parsed", MARK_GAP, &resolve, "format "],
        &["CSV", "", "import "],
        &["raw:grid", "", "count "],
        &["Grid", "", "gridparse "],
        &["Graph", "", "evaluate "],
    ]);
    assert_eq!(tests, want, "groups of tests");
    assert_eq!(
        [ch.rows[0].changed, ch.test_groups[1].changed],
        [2, 1],
        "the Sheet row group's and the Parsed group of tests' changed"
    );
    // wide, of grid, and count and gridparse, over grid alone, are what no
    // change reaches (test_compare_unreached).
    assert_eq!(
        ch.unchanged,
        Unchanged {
            inputs: 1,
            tests: 3
        },
        "unchanged"
    );
    assert_eq!(
        ch.unreached,
        Unreached {
            inputs: 1,
            tests: 2
        },
        "unreached"
    );
    // divide's looped, a known gap under resolve, comes before its base, met
    // under parse and calc.
    let divide = &ch.rows[0].inputs[1];
    let want = strs(&["sheet/divide/perturbation/looped/go", "sheet/divide"]);
    let rest = input(&new_matrix(&sheets()), DIVIDE_A).variants.len() - 2;
    assert!(
        divide.variants == want && divide.unchanged == rest,
        "divide's variants {:?}, {} unchanged, want {want:?}, and the rest unchanged",
        divide.variants,
        divide.unchanged
    );
    assert!(
        ch.rows[0].group == 1 && ch.rows[1].group == 0 && ch.test_groups[0].group == 1,
        "groups {}, {} and {}, want the head's matrix's 1, 0 and 1",
        ch.rows[0].group,
        ch.rows[1].group,
        ch.test_groups[0].group
    );
    // Of two variants whose changes are equally significant, the input's
    // first comes first.
    let tie = compare(
        &sheets(),
        &sheets(),
        &[
            ranked(KIND_BYTES, "sheet/divide/perturbation/looped/go", &["calc"]),
            ranked(KIND_BYTES, "sheet/divide", &["parse"]),
        ]
        .concat(),
    );
    assert_eq!(
        divide_variants(&tie),
        strs(&["sheet/divide", "sheet/divide/perturbation/looped/go"]),
        "divide's variants of one kind and mark"
    );
    // A variant ranks by its most significant change, though it is a less
    // significant member of a more significant hypercase: looped, met under
    // calc, whose broken failed, and a known gap under resolve, comes before
    // the base, met under calc.
    let mut head = sheets();
    head.corpora[2].rows[1].cases[2].fails = true;
    let most = compare(
        &sheets(),
        &head,
        &[
            ranked(KIND_BYTES, "sheet/divide/variant/broken", &["calc"]),
            ranked(
                KIND_RANGES,
                "sheet/divide/perturbation/looped/go",
                &["calc"],
            ),
            ranked(KIND_BYTES, "sheet/divide", &["calc"]),
            ranked(
                KIND_OUTCOME,
                "sheet/divide/perturbation/looped/go",
                &["resolve"],
            ),
        ]
        .concat(),
    );
    assert_eq!(
        divide_variants(&most),
        strs(&[
            "sheet/divide/variant/broken",
            "sheet/divide/perturbation/looped/go",
            "sheet/divide"
        ]),
        "divide's variants"
    );
}

/// Go: TestCompareUnreached. An input or a test at both revisions with no
/// change is unreached where the change doesn't reach it: an input that no
/// test with a change reaches, and a test that reaches no input with a
/// change. Any other is unchanged, and where no hypercase changed, every
/// one is. A change to prices under import, in the csv corpus alone,
/// reaches calc and parse, which run over csv too, and no sheet or grid
/// input, nor resolve, format, evaluate, count or gridparse, which don't.
/// order_changes's changes, of csv and sheet inputs, reach empty, format,
/// import and evaluate, and not grid's wide, nor count or gridparse, which
/// run over grid alone; a change to wide under count reaches those too.
#[test]
fn test_compare_unreached() {
    let counts = |ui, ut, ri, rt| {
        (
            Unchanged {
                inputs: ui,
                tests: ut,
            },
            Unreached {
                inputs: ri,
                tests: rt,
            },
        )
    };
    for (name, changes, (unchanged, unreached)) in [
        (
            "csv alone",
            ranked(KIND_BYTES, "csv/prices", &["import"]),
            counts(0, 2, 4, 5),
        ),
        ("csv and sheet", order_changes(), counts(1, 3, 1, 2)),
        (
            "csv, sheet and grid",
            [order_changes(), ranked(KIND_BYTES, "grid/wide", &["count"])].concat(),
            counts(1, 4, 0, 0),
        ),
        ("no change", Vec::new(), counts(5, 8, 0, 0)),
    ] {
        let ch = compare(&sheets(), &sheets(), &changes);
        assert!(
            ch.unchanged == unchanged && ch.unreached == unreached,
            "{name}: unchanged {:?} and unreached {:?}, want {unchanged:?} and {unreached:?}",
            ch.unchanged,
            ch.unreached
        );
    }
}

/// The sheets model with the sheet corpus reaching no test. Go:
/// TestCompareUnreachedVariants' alone.
fn alone(mut m: Model) -> Model {
    m.corpora[2].tests = Vec::new();
    m
}

/// The sheets model without renamed. Go: TestCompareUnreachedVariants'
/// without.
fn without(mut m: Model) -> Model {
    m.corpora[2].perturbations.retain(|tr| tr.name != "renamed");
    m.archives[0]
        .sections
        .retain(|s| s.name != "perturbation/renamed/go/declined");
    m
}

/// Go: TestCompareUnreachedVariants. An input's variant with no change is
/// unreached where no test with a change reaches its input at a revision
/// that has the variant, and unchanged otherwise. Where the sheet corpus
/// reaches no test at one revision, divide's spill, missing at both, is
/// reached at the other, and so is renamed, which declined divide at both
/// or only at the other; renamed, declining divide only where the corpus
/// reaches no test, is unreached.
#[test]
fn test_compare_unreached_variants() {
    for (name, base, head, unchanged, unreached) in [
        (
            "reached at the base",
            sheets(),
            alone(without(sheets())),
            2,
            0,
        ),
        (
            "reached at the head",
            alone(without(sheets())),
            sheets(),
            2,
            0,
        ),
        (
            "renamed only where nothing is reached",
            without(sheets()),
            alone(sheets()),
            1,
            1,
        ),
    ] {
        let ch = compare(&base, &head, &[]);
        let (io, _) = laid_out(&ch, DIVIDE_A, "");
        assert!(
            io.is_some_and(|io| io.variants.len() == 3
                && io.unchanged == unchanged
                && io.unreached == unreached),
            "{name}: divide {io:?}, want its base, broken and looped changed, {unchanged} unchanged and {unreached} unreached"
        );
    }
}

/// Go: TestCompareVariantRows. An input's variants with no change fold by
/// the row a page draws them in, and the fold counts the variants it
/// folds. Here divide's perturbation looped made a variant in Rust too.
/// Where calc's change in Go is divide's alone, looped's row folds, beside
/// broken, renamed and spill, and counts its two variants: Go's unchanged,
/// as the change reaches it, and Rust's unreached, as a perturbation's
/// variant runs only its language's tests. Where Go's looped changed under
/// calc too, looped's row shows, Rust's variant with it, and the fold
/// counts the other three alone.
#[test]
fn test_compare_variant_rows() {
    let model = || {
        let mut m = sheets();
        let cp = m
            .corpora
            .iter_mut()
            .find(|c| c.name == "sheet")
            .expect("sheets has a sheet corpus");
        cp.rows.push(row(
            "sheet/divide/perturbation/looped/rust",
            DIVIDE_A,
            "perturbation/looped/rust/",
            PERTURBATION_VARIANT,
            "looped",
            vec![Stated {
                name: "circular".to_owned(),
                how: "given".to_owned(),
            }],
            vec![],
        ));
        m
    };
    let divide = ranked(KIND_BYTES, "sheet/divide", &["calc"]);
    let looped = ranked(KIND_BYTES, "sheet/divide/perturbation/looped/go", &["calc"]);
    for (name, cases, variants, unchanged, unreached) in [
        ("divide alone", divide.clone(), vec!["sheet/divide"], 4, 1),
        (
            "divide and Go's looped",
            [divide, looped].concat(),
            vec!["sheet/divide", "sheet/divide/perturbation/looped/go"],
            3,
            0,
        ),
    ] {
        let ch = compare(&model(), &model(), &cases);
        let (io, _) = laid_out(&ch, DIVIDE_A, "");
        let io = io.unwrap_or_else(|| panic!("{name}: the layout has no input of {DIVIDE_A}"));
        assert_eq!(
            (io.variants.clone(), io.unchanged, io.unreached),
            (strs(&variants), unchanged, unreached),
            "{name}: divide's variants that changed, with those unchanged and unreached in its folded rows"
        );
    }
}

/// Go: TestCompareLayoutGone. An input only the base has sits in the head's
/// row group of its type, or in one of its own after the head's where the
/// head has none, and so does a test only the base has, in a group of
/// tests; a variant only the base has is among its input's variants with a
/// change. The type nodes only the base has, which name those groups, are
/// the changes' types, by ID.
#[test]
fn test_compare_layout_gone() {
    let mut head = sheets();
    head.corpora[2].rows.truncate(4); // empty goes
    head.corpora = vec![head.corpora[0].clone(), head.corpora[2].clone()];
    head.types.retain(|t| t.id != "Grid" && t.id != "raw:grid");
    head.corpora[1].rows.remove(1); // and divide's broken
    head.tests
        .retain(|c| c.id != go_id("count") && c.id != go_id("gridparse"));
    let all = ["parse", "resolve", "calc", "format", "evaluate"];
    let changes = [
        ranked(KIND_DISAPPEARED, "sheet/divide/variant/broken", &all),
        ranked(KIND_DISAPPEARED, "sheet/empty", &all),
        ranked(KIND_DISAPPEARED, "grid/wide", &["gridparse", "count"]),
    ]
    .concat();
    let ch = compare(&sheets(), &head, &changes);
    let group = |t: &str| -> Option<&RowOrder> { ch.rows.iter().rfind(|g| g.r#type == t) };
    let grid = group("Grid");
    assert!(
        grid.is_some_and(|g| g.group == -1
            && g.inputs.len() == 1
            && g.inputs[0].gone
            && g.inputs[0].archive == WIDE_A),
        "the Grid row group {grid:?}, want one of its own, of wide, gone"
    );
    let sheet = group("Sheet");
    assert!(
        sheet.is_some_and(|g| g.inputs.iter().any(|i| i.archive == EMPTY_A && i.gone)),
        "the Sheet row group {sheet:?}, want empty among its inputs, gone"
    );
    for i in sheet.into_iter().flat_map(|g| &g.inputs) {
        if i.archive == DIVIDE_A {
            assert_eq!(
                i.variants,
                strs(&["sheet/divide/variant/broken"]),
                "divide's variants with a change, want its gone broken"
            );
        }
    }
    let count: Option<&TestGroupOrder> = ch.test_groups.iter().rfind(|g| g.r#type == "raw:grid");
    let want = TestOrder {
        name: "count".to_owned(),
        langs: vec![TestLangOrder {
            test_lang: TestLang {
                lang: LANG.go.to_owned(),
                test: go_name("count"),
            },
            gone: true,
            ..TestLangOrder::default()
        }],
        gone: true,
        mark: MARK_PASSED.to_owned(),
        kind: KIND_DISAPPEARED.to_owned(),
        ..TestOrder::default()
    };
    assert!(
        count.is_some_and(|g| g.group == -1 && g.tests.len() == 1 && g.tests[0] == want),
        "the raw:grid group of tests {count:?}, want one of its own, of count, gone"
    );
    let last = ch.rows.last().expect("a row group");
    assert!(
        last.mark.is_empty(),
        "the last row group {last:?}, want one with no change"
    );
    let gone: Vec<&str> = ch.types.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(
        gone,
        ["Grid", "raw:grid"],
        "the type nodes only the base has"
    );
}

/// The archive of the notes corpus's one input. Go: todoA.
const TODO_A: &str = "testdata/notes/todo.txtar";

/// The sheets model with a notes corpus that runs no test and a drafts
/// corpus, whose lint runs over it, that has no input: an input and a test
/// with no hypercase. Go: quiet.
fn quiet() -> Model {
    let mut m = sheets();
    m.types.extend([
        type_node("Notes", "notes", false),
        type_node("Drafts", "drafts", false),
    ]);
    let at = m
        .tests
        .iter()
        .position(|c| c.id == go_id("parse"))
        .expect("a test parse");
    m.tests.insert(
        at,
        go_test(Test {
            name: "lint".to_owned(),
            kind: SUITE.to_owned(),
            consumes: "Drafts".to_owned(),
            corpora: strs(&["drafts"]),
            paths: Some(vec![path("drafts", &[])]),
            ..Test::default()
        }),
    );
    m.corpora.extend([
        corpus(
            "notes",
            "Notes",
            &[],
            vec![row("notes/todo", TODO_A, "", BASE, "", vec![], vec![])],
        ),
        corpus("drafts", "Drafts", &["lint"], vec![]),
    ]);
    m.archives.push(Archive {
        path: TODO_A.to_owned(),
        ..Archive::default()
    });
    m
}

/// The input and the test a layout lays out by archive and by the test's
/// name, as `evaluate`, or `None`, the last of each where it has more. Go:
/// laidOut.
pub(crate) fn laid_out<'a>(
    ch: &'a Changes,
    archive: &str,
    test: &str,
) -> (Option<&'a InputOrder>, Option<&'a TestOrder>) {
    let io = ch
        .rows
        .iter()
        .flat_map(|g| &g.inputs)
        .rfind(|i| i.archive == archive);
    let to = ch
        .test_groups
        .iter()
        .flat_map(|g| &g.tests)
        .rfind(|t| t.name == test);
    (io, to)
}

/// Go: TestCompareGoneQuiet. An input only the base has with no hypercase
/// that changed, and a test only the base has likewise, are gone, never
/// unchanged: each keeps its place in the layout, and neither counts among
/// the inputs and the tests with no change.
#[test]
fn test_compare_gone_quiet() {
    let ch = compare(&quiet(), &sheets(), &[]);
    assert!(
        ch.hypercases.is_empty(),
        "hypercases {:?}, want none: neither todo nor lint has one",
        ch.hypercases
    );
    let want = compare(&sheets(), &sheets(), &[]).unchanged;
    assert_eq!(ch.unchanged, want, "unchanged, want the head's alone");
    let (todo, lint) = laid_out(&ch, TODO_A, "lint");
    assert!(
        todo.is_some_and(|i| i.gone && !i.new && i.mark.is_empty()),
        "todo {todo:?}, want it laid out, gone, with no change"
    );
    assert!(
        lint.is_some_and(|t| t.gone && !t.new && t.mark.is_empty()),
        "lint {lint:?}, want it laid out, gone, with no change"
    );
}

/// Go: TestCompareNewQuiet. An input only the head has with no hypercase
/// that changed, and a test only the head has likewise, are new, never
/// unchanged: each is marked new in the layout, and neither counts among
/// the inputs and the tests with no change.
#[test]
fn test_compare_new_quiet() {
    let ch = compare(&sheets(), &quiet(), &[]);
    assert!(
        ch.hypercases.is_empty(),
        "hypercases {:?}, want none: neither todo nor lint has one",
        ch.hypercases
    );
    let want = compare(&sheets(), &sheets(), &[]).unchanged;
    assert_eq!(ch.unchanged, want, "unchanged, want the base's alone");
    assert!(
        ch.new_inputs == strs(&[TODO_A]) && ch.new_tests == strs(&["lint/go"]),
        "new inputs {:?} and tests {:?}, want [{TODO_A}] and [lint]",
        ch.new_inputs,
        ch.new_tests
    );
    let (todo, lint) = laid_out(&ch, TODO_A, "lint");
    assert!(
        todo.is_some_and(|i| i.new && !i.gone && i.mark.is_empty()),
        "todo {todo:?}, want it laid out, new, with no change"
    );
    assert!(
        lint.is_some_and(|t| t.new && !t.gone && t.mark.is_empty()),
        "lint {lint:?}, want it laid out, new, with no change"
    );
    // What both revisions have is new to neither.
    for io in ch.rows.iter().flat_map(|g| &g.inputs) {
        assert_eq!(io.new, io.archive == TODO_A, "input {} new", io.archive);
    }
    for to in ch.test_groups.iter().flat_map(|g| &g.tests) {
        assert_eq!(to.new, to.name == "lint", "test {} new", to.name);
    }
}

/// Go: TestCompareTestsByName. The tests only the base has, and those only
/// the head has, are each in the order of their names, then their
/// languages, as the matrix's are: lint before lint-x, though lint/go sorts
/// after lint-x/go as a string.
#[test]
fn test_compare_tests_by_name() {
    let mut lints = quiet();
    let at = lints
        .tests
        .iter()
        .position(|c| c.id == go_id("lint"))
        .expect("a test lint");
    lints.tests.insert(
        at + 1,
        go_test(Test {
            name: "lint-x".to_owned(),
            kind: SUITE.to_owned(),
            consumes: "Drafts".to_owned(),
            corpora: strs(&["drafts"]),
            paths: Some(vec![path("drafts", &[])]),
            ..Test::default()
        }),
    );
    lints.corpora.last_mut().expect("a corpus drafts").tests = go_names(&["lint", "lint-x"]);
    let want = go_names(&["lint", "lint-x"]);
    let gone: Vec<String> = compare(&lints, &sheets(), &[])
        .tests
        .into_iter()
        .map(|g| g.name)
        .collect();
    assert_eq!(gone, want, "tests only the base has");
    assert_eq!(
        compare(&sheets(), &lints, &[]).new_tests,
        want,
        "tests only the head has"
    );
}

/// Go: TestCompareReportOnly. What a case records changes only as the
/// report ranks it: an outcome and an inputs file that differ between the
/// revisions are no change where the report ranks none, though the view
/// sees them differ.
#[test]
fn test_compare_report_only() {
    let mut base = sheets();
    let r = &mut base.corpora[2].rows[0]; // sheet/divide
    (r.cases[2].outcome, r.cases[2].codes) = ("passed\ncodes P1".to_owned(), strs(&["P1"])); // calc
    r.cases[0].inputs = Some(vec![Map {
        path: "graph.txt".to_owned(),
        all: true,
        ranges: Vec::new(),
    }]); // parse
    let ch = compare(&base, &sheets(), &[]);
    for test in ["calc/go", "parse/go"] {
        let m = member_of(&ch, DIVIDE_A, test, "sheet/divide");
        assert!(
            m.is_none(),
            "divide × {test}: {m:?}, want no change, as the report ranks none"
        );
    }
    let ch = compare(
        &base,
        &sheets(),
        &ranked(KIND_OUTCOME, "sheet/divide", &["calc"]),
    );
    let m = member_of(&ch, DIVIDE_A, "calc/go", "sheet/divide");
    assert!(
        m.is_some_and(|m| m.kinds == strs(&[KIND_OUTCOME])),
        "divide × calc, ranked: {m:?}, want outcome changed"
    );
}

/// Go: TestCompareMarkNotRun. A case that ran nothing is never failed, as a
/// hypercase's mark counts its cases alone. A gap added to a case
/// where converting stopped is misplaced, a problem with the archive and no
/// known gap, so it is neither failed nor gap, but passed, and the change
/// says it is misplaced; and a case whose converting now stops, with a file
/// left beside it, which the run fails, is passed.
#[test]
fn test_compare_mark_not_run() {
    let mut head = sheets();
    let c = &mut head.corpora[2].rows[1].cases[1]; // sheet/divide/variant/broken × resolve, stopped at parse
    (c.gap, c.misplaced) = (text("resolve should run on broken (#12)"), true);
    let ch = compare(&sheets(), &head, &[]);
    let m = member_of(&ch, DIVIDE_A, "resolve/go", "sheet/divide/variant/broken");
    assert!(
        m.is_some_and(|m| m.mark == MARK_PASSED
            && m.kinds == strs(&[KIND_GAP])
            && m.to_misplaced
            && !m.from_misplaced),
        "broken × resolve: {m:?}, want passed, its gap changed, and misplaced at the head"
    );
    let mut head = sheets();
    let c = &mut head.corpora[2].rows[0].cases[1]; // sheet/divide × resolve, passed at the base
    (c.outcome, c.state, c.detail, c.files) = (
        "stopped parse".to_owned(),
        "stopped".to_owned(),
        "parse".to_owned(),
        strs(&["stdout.txt"]),
    );
    let ch = compare(
        &sheets(),
        &head,
        &ranked(KIND_OUTCOME, "sheet/divide", &["resolve"]),
    );
    let m = member_of(&ch, DIVIDE_A, "resolve/go", "sheet/divide");
    assert!(
        m.is_some_and(|m| m.mark == MARK_PASSED && m.to == STAND_STOPPED),
        "divide × resolve: {m:?}, want passed, stopped"
    );
}

/// Go: TestCompareGapBesideDecline. A perturbation with a row is one that
/// made a variant, whatever its declined section says, so a gap on
/// its row's case is read at either revision: a gap still in the
/// archive never reads as removed. One that made no variant has no row, and
/// no case a gap can mark.
#[test]
fn test_compare_gap_beside_decline() {
    let mut head = sheets();
    for a in &mut head.archives {
        if a.path == DIVIDE_A {
            a.sections.push(section(
                "perturbation/looped/go/declined",
                "the sheet divides\n",
            ));
        }
    }
    let r = &mut head.corpora[2].rows[2]; // sheet/divide/perturbation/looped
    r.cases = vec![go_case(super::super::Case {
        test: "resolve".to_owned(),
        gap: text("resolve misses the cycle (#9)"),
        ..super::super::Case::default()
    })];
    let ch = compare(
        &sheets(),
        &head,
        &ranked(
            KIND_DISAPPEARED,
            "sheet/divide/perturbation/looped/go",
            &["resolve"],
        ),
    );
    let m = member_of(
        &ch,
        DIVIDE_A,
        "resolve/go",
        "sheet/divide/perturbation/looped/go",
    );
    assert!(
        m.is_some_and(|m| m.to == STAND_NO_OUTCOME
            && !m.kinds.iter().any(|k| k == KIND_GAP)
            && plain_text(&m.to_gap) == "resolve misses the cycle (#9)"),
        "looped × resolve: {m:?}, want no outcome, its gap the same"
    );
}

/// Go: TestCompareMarkUndeclared. Under a test no registry alone declares,
/// a change is marked by its case's verdict, as under any other: the
/// outcome is the test's own, whoever declares it.
#[test]
fn test_compare_mark_undeclared() {
    let mut head = sheets();
    for c in &mut head.tests {
        if c.id == go_id("calc") {
            c.kind = String::new();
        }
    }
    let h = hypercase(&new_matrix(&head), DIVIDE_A, "calc/go");
    assert_eq!(
        h.mark, MARK_PASSED,
        "divide × calc with calc declared by no registry: mark"
    );
    let ch = compare(
        &sheets(),
        &head,
        &ranked(KIND_BYTES, "sheet/divide", &["calc"]),
    );
    let m = member_of(&ch, DIVIDE_A, "calc/go", "sheet/divide");
    assert!(
        m.is_some_and(|m| m.mark == MARK_PASSED),
        "divide × calc: {m:?}, want passed"
    );
    let c = &mut head.corpora[2].rows[0].cases[2];
    (c.outcome, c.state, c.fails) = ("failed".to_owned(), "failed".to_owned(), true);
    let h = hypercase(&new_matrix(&head), DIVIDE_A, "calc/go");
    assert_eq!(
        h.mark, MARK_FAILED,
        "divide × calc failed, with calc declared by no registry: mark"
    );
}

/// Go: TestCompareUnplaced. A change of a case in no hypercase, of a case
/// neither revision has or under a test its corpus doesn't reach, is
/// unplaced.
#[test]
fn test_compare_unplaced() {
    let changes = [
        ranked(KIND_BYTES, "sheet/ghost", &["calc"]),
        ranked(KIND_BYTES, "csv/prices", &["resolve"]),
        ranked(KIND_BYTES, "csv/prices", &["calc"]),
    ]
    .concat();
    let ch = compare(&sheets(), &sheets(), &changes);
    assert_eq!(ch.unplaced, changes[..2], "unplaced");
}

/// Go: TestCompareNoVariantAlone. A perturbation that made no variant at
/// one revision, of an input the other doesn't have, is no case at either,
/// and is no change, whether it declined the input or its variant is
/// missing; the input's base, which appeared, is.
#[test]
fn test_compare_no_variant_alone() {
    let mut base = sheets();
    base.corpora[2].rows.retain(|r| r.archive != LOOP_A);
    base.archives.retain(|a| a.path != LOOP_A);
    let all = ["parse", "resolve", "calc", "format", "evaluate"];
    for (b, h, rank) in [
        (base.clone(), sheets(), KIND_APPEARED),
        (sheets(), base.clone(), KIND_DISAPPEARED),
    ] {
        let ch = compare(&b, &h, &ranked(rank, "sheet/loop", &all));
        for v in [
            "sheet/loop/perturbation/looped/go",
            "sheet/loop/perturbation/spill/go",
        ] {
            let m = member_of(&ch, LOOP_A, "calc/go", v);
            assert!(
                m.is_none(),
                "{v}, of loop, which only one revision has: {m:?}, want no change"
            );
        }
        let m = member_of(&ch, LOOP_A, "calc/go", "sheet/loop");
        assert!(
            m.is_some_and(|m| m.kinds == strs(&[rank])),
            "loop's base: {m:?}, want {rank}"
        );
    }
}

/// Go: TestCompareNoVariantUnreached. A perturbation that made no variant
/// at one revision, in a hypercase of a test that doesn't reach the input
/// from its corpus at the other, is no case at either, and is no change;
/// the input's base, which appeared, is.
#[test]
fn test_compare_no_variant_unreached() {
    // At base, evaluate runs over grid alone.
    let mut base = sheets();
    let ev = base
        .tests
        .iter_mut()
        .find(|c| c.id == go_id("evaluate"))
        .expect("a test evaluate");
    ev.corpora = strs(&["grid"]);
    ev.paths.as_mut().expect("evaluate's paths").truncate(1);
    let sheet = &mut base.corpora[2];
    sheet.tests.retain(|c| *c != go_name("evaluate"));
    for r in &mut sheet.rows {
        r.cases.retain(|c| c.test_id != go_id("evaluate"));
    }
    let mx = new_matrix(&base);
    let h = mx
        .rows
        .iter()
        .flat_map(|g| &g.inputs)
        .filter(|i| i.archive == LOOP_A)
        .flat_map(|i| &i.hypercases)
        .rfind(|h| h.test == "evaluate/go");
    assert!(
        h.is_some_and(|h| !h.unreached.is_empty()),
        "loop × evaluate at base: {h:?}, want unreached"
    );
    for (b, hd, rank) in [
        (base.clone(), sheets(), KIND_APPEARED),
        (sheets(), base.clone(), KIND_DISAPPEARED),
    ] {
        let ch = compare(&b, &hd, &ranked(rank, "sheet/loop", &["evaluate"]));
        for v in [
            "sheet/loop/perturbation/looped/go",
            "sheet/loop/perturbation/spill/go",
        ] {
            let m = member_of(&ch, LOOP_A, "evaluate/go", v);
            assert!(
                m.is_none(),
                "{v}, under evaluate, which reaches loop at only one revision: {m:?}, want no change"
            );
        }
        let m = member_of(&ch, LOOP_A, "evaluate/go", "sheet/loop");
        assert!(
            m.is_some_and(|m| m.kinds == strs(&[rank])),
            "loop's base: {m:?}, want {rank}"
        );
    }
}

/// Go: TestCompareLanguagesReach. An input a test reaches in one of its
/// languages is reached by a test with a change wherever the test changed
/// in any language, so it folds as unchanged, not unreached. Here calc runs
/// over csv and sheet in Go, and over sheet alone in Rust, and only Rust's
/// calc changed, on divide: csv's inputs are unchanged, as calc reaches
/// them in Go, and grid's, which no language of calc reaches, unreached.
#[test]
fn test_compare_languages_reach() {
    let (mut base, mut head) = (sheets(), sheets());
    in_rust(&mut base, &["calc"]);
    in_rust(&mut head, &["calc"]);
    let changes = vec![CaseChange {
        input: "sheet/divide".to_owned(),
        test: TestId::new("calc", LANG.rust).to_string(),
        rank: KIND_BYTES.to_owned(),
        ..CaseChange::default()
    }];
    let ch = compare(&base, &head, &changes);
    let inputs = |name: &str| {
        head.corpora
            .iter()
            .find(|c| c.name == name)
            .map_or(0, |c| c.rows.iter().filter(|r| r.kind == BASE).count())
    };
    let (csv, grid) = (inputs("csv"), inputs("grid"));
    assert!(
        csv > 0 && grid > 0,
        "csv has {csv} inputs and grid {grid}, want some of each"
    );
    // sheet's inputs but divide are unchanged too: calc reaches them in
    // both languages.
    let sheet = inputs("sheet") - 1;
    assert_eq!(
        ch.unchanged.inputs,
        csv + sheet,
        "unchanged inputs: csv's {csv} and sheet's {sheet} but divide"
    );
    assert_eq!(ch.unreached.inputs, grid, "unreached inputs, grid's");
}

/// Go: TestCompareLanguagesRegrouped. Given a base, a language's test only
/// the base has is a language of the head's test of its name, in whichever
/// group the head has it, and counts as one test with it. Here the base has
/// lint/rust, which no registry lists, so no language's registry gives lint
/// a type and it is in the group with no type, and the head has no
/// lint/rust, but lint/go, which Go's registry lists as a suite of Sheet, as
/// calc is. Each copies calc's cases on the sheet corpus's inputs.
#[test]
fn test_compare_languages_regrouped() {
    let (mut base, mut head) = (sheets(), sheets());
    let lint = |m: &mut Model, id: TestId, listed: bool| {
        let mut c = m
            .tests
            .iter()
            .find(|c| c.id == go_id("calc"))
            .expect("a test calc")
            .clone();
        c.id = id.clone();
        c.name = id.to_string();
        if !listed {
            c.kind.clear();
            c.consumes.clear();
            c.from.clear();
            c.to.clear();
            c.paths = None;
        }
        let cp = m
            .corpora
            .iter_mut()
            .find(|c| c.name == "sheet")
            .expect("a corpus sheet");
        cp.tests.push(c.name.clone());
        for r in &mut cp.rows {
            if r.kind == PERTURBATION_VARIANT && id.lang() == LANG.rust {
                continue;
            }
            let mut k = r
                .cases
                .iter()
                .find(|k| k.test_id == go_id("calc"))
                .expect("a case of calc")
                .clone();
            k.test = c.name.clone();
            k.test_id = c.id.clone();
            r.cases.push(k);
        }
        m.tests.push(c);
    };
    lint(&mut base, TestId::new("lint", LANG.rust), false);
    lint(&mut head, go_id("lint"), true);
    let ch = compare(&base, &head, &[]);
    let lints: Vec<(&str, &TestOrder)> = ch
        .test_groups
        .iter()
        .flat_map(|g| {
            g.tests
                .iter()
                .filter(|to| to.name == "lint")
                .map(|to| (g.r#type.as_str(), to))
        })
        .collect();
    assert!(!lints.is_empty(), "the layout has no test named lint");
    let want = TestOrder {
        name: "lint".to_owned(),
        langs: vec![
            TestLangOrder {
                test_lang: TestLang {
                    lang: "go".to_owned(),
                    test: "lint/go".to_owned(),
                },
                new: true,
                ..TestLangOrder::default()
            },
            TestLangOrder {
                test_lang: TestLang {
                    lang: "rust".to_owned(),
                    test: "lint/rust".to_owned(),
                },
                gone: true,
                ..TestLangOrder::default()
            },
        ],
        mark: lints[0].1.mark.clone(),
        kind: lints[0].1.kind.clone(),
        ..TestOrder::default()
    };
    assert_eq!(
        lints,
        vec![("Sheet", &want)],
        "the layout's tests named lint"
    );
    let archives: std::collections::BTreeSet<&str> =
        ch.hypercases.iter().map(|h| h.archive.as_str()).collect();
    let n: usize = ch.marks.iter().map(|m| m.n).sum();
    assert!(
        n == archives.len() && n > 0,
        "the marks count {n} hypercases, want one for each of the {} inputs whose lint changed",
        archives.len()
    );
}

/// Go: TestCompareLanguages. Given a base, a test of one name is one test
/// of the layout, with its test in each language either revision has; a
/// language the head alone has is new, and one the base alone has gone, and
/// the test itself is neither while another language is at both. Its
/// change is its most significant in any language, and the marks count an
/// input's hypercase of it once, whichever of its languages changed: here
/// divide × parse changed in Go and in Rust, and counts once.
#[test]
fn test_compare_languages() {
    let (mut base, mut head) = (sheets(), sheets());
    in_rust(&mut base, &["format", "parse", "resolve"]);
    in_rust(&mut head, &["calc", "format", "parse"]);
    let rust_ranked = |rank: &str, c: &str, test: &str| CaseChange {
        input: c.to_owned(),
        test: TestId::new(test, LANG.rust).to_string(),
        rank: rank.to_owned(),
        ..CaseChange::default()
    };
    let mut changes = ranked(KIND_BYTES, "sheet/divide", &["parse"]);
    changes.push(rust_ranked(KIND_BYTES, "sheet/divide", "parse"));
    changes.push(rust_ranked(KIND_BYTES, "sheet/loop", "format"));
    let ch = compare(&base, &head, &changes);
    let lane = |l: &str, test: &str, gone: bool, new: bool| TestLangOrder {
        test_lang: TestLang {
            lang: l.to_owned(),
            test: test.to_owned(),
        },
        gone,
        new,
    };
    let order = |name: &str, langs: Vec<TestLangOrder>, mark: &str, kind: &str| TestOrder {
        name: name.to_owned(),
        langs,
        mark: mark.to_owned(),
        kind: kind.to_owned(),
        ..TestOrder::default()
    };
    let want = [
        (
            "Parsed",
            vec![
                order(
                    "format",
                    vec![
                        lane("go", "format/go", false, false),
                        lane("rust", "format/rust", false, false),
                    ],
                    MARK_FAILED,
                    KIND_BYTES,
                ),
                order(
                    "resolve",
                    vec![
                        lane("go", "resolve/go", false, false),
                        lane("rust", "resolve/rust", true, false),
                    ],
                    MARK_PASSED,
                    KIND_STANDING,
                ),
            ],
        ),
        (
            "Sheet",
            vec![
                order(
                    "calc",
                    vec![
                        lane("go", "calc/go", false, false),
                        lane("rust", "calc/rust", false, true),
                    ],
                    MARK_FAILED,
                    KIND_STANDING,
                ),
                order(
                    "parse",
                    vec![
                        lane("go", "parse/go", false, false),
                        lane("rust", "parse/rust", false, false),
                    ],
                    MARK_PASSED,
                    KIND_BYTES,
                ),
            ],
        ),
    ];
    for (typ, w) in want {
        let g = ch
            .test_groups
            .iter()
            .find(|g| g.r#type == typ)
            .unwrap_or_else(|| panic!("no group of {typ}"));
        assert_eq!(g.tests, w, "the {typ} group's tests");
    }
    let gone: Vec<(String, String)> = ch
        .tests
        .iter()
        .map(|g| (g.name.clone(), g.r#type.clone()))
        .collect();
    assert_eq!(
        (gone, ch.new_tests.clone()),
        (
            vec![("resolve/rust".to_owned(), "Parsed".to_owned())],
            strs(&["calc/rust"])
        ),
        "gone tests and new tests, want resolve/rust gone and calc/rust new"
    );
    // loop × format and loop × calc failed; divide × parse, divide × calc,
    // empty × calc, and resolve's three hypercases passed.
    assert_eq!(
        ch.marks,
        vec![
            MarkCount {
                mark: MARK_FAILED.to_owned(),
                n: 2
            },
            MarkCount {
                mark: MARK_PASSED.to_owned(),
                n: 6
            },
        ],
        "marks"
    );
}

/// Each test of a layout named count, by its group's type, with its languages,
/// each marked gone or new where it is, and whether it has a change. Go:
/// countsOf.
fn counts_of(ch: &Changes) -> Vec<String> {
    let mut out = Vec::new();
    for g in &ch.test_groups {
        for to in g.tests.iter().filter(|to| to.name == "count") {
            let mut s = format!("{}:", g.r#type);
            for l in &to.langs {
                s += &format!(" {}", l.test_lang.lang);
                if l.gone {
                    s += " gone";
                }
                if l.new {
                    s += " new";
                }
            }
            if !to.mark.is_empty() {
                s += " changed";
            }
            out.push(s);
        }
    }
    out
}

/// Go: TestCompareRawViews. Given a base, a test of the layout is a test of the
/// head's matrix, by its group and its name, as the page's is, though another
/// group has a test of its name. Here Go's count is over the raw input view of
/// the grid corpus and Rust's over that of the grid and sheet corpora, in two
/// groups, as test_new_matrix_raw_views shows. Where both changed on wide, each
/// is a hypercase of its own, and each test of count has its change. Where only
/// Go's changed, the sheet corpus's inputs, which of the two only Rust's
/// reaches, are unreached. A language's test only the base has is a language of
/// the head's test of its name in the base's group of it, where the head has
/// one there, as zig's count over the raw input view of the grid corpus is Go's
/// count's; one whose group the head has no test of its name in, while it has
/// one in two groups, is a test of its own, in the base's group, as zig's count
/// no registry lists, in the last group, is.
#[test]
fn test_compare_raw_views() {
    let model = |languages: &[&str]| {
        let mut m = sheets();
        raw_views(&mut m, languages);
        m
    };
    let rust_count = CaseChange {
        input: "grid/wide".to_owned(),
        test: TestId::new("count", LANG.rust).to_string(),
        rank: KIND_BYTES.to_owned(),
        ..CaseChange::default()
    };
    let mut changes = ranked(KIND_BYTES, "grid/wide", &["count"]);
    changes.push(rust_count);
    let ch = compare(&model(&["rust"]), &model(&["rust"]), &changes);
    assert_eq!(
        counts_of(&ch),
        strs(&["raw:grid: go changed", "raw: rust changed"]),
        "where Go's and Rust's count changed on wide, the layout's tests named count"
    );
    let n: usize = ch.marks.iter().map(|m| m.n).sum();
    assert_eq!(
        n, 2,
        "where Go's and Rust's count changed on wide, the hypercases the marks count"
    );

    let ch = compare(
        &model(&["rust"]),
        &model(&["rust"]),
        &ranked(KIND_BYTES, "grid/wide", &["count"]),
    );
    assert_eq!(
        (ch.unchanged.inputs, ch.unreached.inputs),
        (0, 4),
        "where Go's count alone changed on wide, the inputs unchanged and unreached"
    );

    let mut listed_zig = model(&["rust"]);
    let mut zig = listed_zig
        .tests
        .iter()
        .find(|c| c.id == go_id("count"))
        .expect("Go's count")
        .clone();
    zig.id = TestId::new("count", "zig");
    zig.name = zig.id.to_string();
    let grid = listed_zig
        .corpora
        .iter_mut()
        .find(|c| c.name == "grid")
        .expect("a corpus grid");
    grid.tests.push(zig.name.clone());
    grid.rows[0].cases.push(Case {
        test: zig.name.clone(),
        test_id: zig.id.clone(),
        present: true,
        outcome: "passed".to_owned(),
        state: "passed".to_owned(),
        ..Case::default()
    });
    listed_zig.tests.push(zig);
    let mut unlisted_zig = model(&["rust", "zig"]);
    unlisted(&mut unlisted_zig, "count", "zig");
    for (what, base, want) in [
        (
            "zig's count over the raw input view of the grid corpus",
            listed_zig,
            strs(&["raw:grid: go zig gone changed", "raw: rust"]),
        ),
        (
            "zig's count no registry lists",
            unlisted_zig,
            strs(&[": zig gone changed", "raw:grid: go", "raw: rust"]),
        ),
    ] {
        assert_eq!(
            counts_of(&compare(&base, &model(&["rust"]), &[])),
            want,
            "where the base alone has {what}, the layout's tests named count"
        );
    }
}

/// Go: TestCompareOtherLanguagesVariants. Given a base, an input's variant
/// counts unchanged only where a test with a change runs on it, and a test runs
/// on a perturbation's variant only in the perturbation's language. Here only
/// Rust runs audit, which changed on divide alone, and divide has Go's
/// perturbations' variants: its hand-written variant is unchanged, and the
/// variants Go's looped, renamed and spill make or would make unreached.
#[test]
fn test_compare_other_languages_variants() {
    let model = || {
        let mut m = sheets();
        let mut audit = m
            .tests
            .iter()
            .find(|c| c.id == go_id("calc"))
            .expect("Go's calc")
            .clone();
        audit.id = TestId::new("audit", LANG.rust);
        audit.name = audit.id.to_string();
        audit.corpora = strs(&["sheet"]);
        audit.paths = Some(vec![path("sheet", &[])]);
        let cp = m
            .corpora
            .iter_mut()
            .find(|c| c.name == "sheet")
            .expect("a corpus sheet");
        cp.tests.push(audit.name.clone());
        for r in cp
            .rows
            .iter_mut()
            .filter(|r| r.kind != PERTURBATION_VARIANT)
        {
            let mut k = r
                .cases
                .iter()
                .find(|k| k.test_id == go_id("calc"))
                .expect("calc's case")
                .clone();
            k.test = audit.name.clone();
            k.test_id = audit.id.clone();
            r.cases.push(k);
        }
        m.tests.push(audit);
        m
    };
    let changes = vec![CaseChange {
        input: "sheet/divide".to_owned(),
        test: TestId::new("audit", LANG.rust).to_string(),
        rank: KIND_BYTES.to_owned(),
        ..CaseChange::default()
    }];
    let ch = compare(&model(), &model(), &changes);
    let io = laid_out(&ch, DIVIDE_A, "audit")
        .0
        .unwrap_or_else(|| panic!("the layout has no input of {DIVIDE_A}"));
    assert_eq!(
        (io.variants.clone(), io.unchanged, io.unreached),
        (strs(&["sheet/divide"]), 1, 3),
        "divide's variants that changed, and how many are unchanged and unreached"
    );
}
