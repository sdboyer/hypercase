// Ported from github.com/sdboyer/hypercase/internal/view/todo_test.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use super::super::hypercase::hypercase_test::{
    EMPTY_A, LOOP_A, PRICES_A, address, go_case, go_name, ranked, sheets,
};
use super::super::stages::stages_test::{grid, layouts};
use super::super::{
    BASE, Case, CaseChange, FileChange, FindingsChange, KIND_APPEARED, KIND_BYTES,
    KIND_DISAPPEARED, KIND_OUTCOME, KIND_RANGES, KIND_STANDING, Model, PERTURBATION_VARIANT,
    Problem, Row, STAND_NONE, STAND_STOPPED, Segment, TODO_APPROVE, TODO_CLOSED, TODO_GAPS,
    TODO_GROUP_MISSING, TODO_MISPLACED, TODO_NO_OUTCOME, TODO_PROBLEMS, Text, Todo, TodoCase,
    compare, new_matrix,
};
use super::{Todoer, natural};

/// Strings, as a list.
fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| (*s).to_owned()).collect()
}

/// A model's to-do lists as lines a test compares: each list's kind and
/// count, then each group's kind or issue, then each item, by address, or
/// by input where it has none, with the tests a variant's change spans. Go:
/// outline.
fn outline(td: &Todo) -> Vec<String> {
    let mut out = Vec::new();
    for l in &td.lists {
        out.push(format!("{} {}", l.kind, l.n));
        for g in &l.groups {
            match &g.issue {
                Some(issue) => out.push(format!("  {}", issue.text)),
                None => out.push(format!("  {}", g.kind)),
            }
            for c in &g.cases {
                let mut id = c.address.clone();
                if id.is_empty() && !c.test.is_empty() {
                    id = format!("{}#{} (no address)", c.input, c.test);
                } else if id.is_empty() {
                    id = format!("{} (no address)", c.input);
                }
                if !c.tests.is_empty() {
                    id = format!("{id} under {}", c.tests.join(","));
                }
                out.push(format!("    {id}"));
            }
        }
        for p in &l.problems {
            out.push(format!("  {}", p.r#where));
        }
        for f in &l.findings {
            out.push(format!("  {} {}", f.package, f.check));
        }
        for c in &l.unplaced {
            out.push(format!("  {}#{} {}", c.input, c.test, c.rank));
        }
    }
    out
}

/// A model's to-do lists, once it has its matrix, its stages and its
/// neighbours, as the report gives it them. Go: todoOf.
fn todo_of(mut m: Model) -> Todo {
    if m.matrix.is_none() {
        m.matrix = Some(new_matrix(&m));
        m.add_stages();
    }
    m.navigate();
    m.add_todo();
    m.todo.expect("add_todo gives the model its to-do lists")
}

/// The to-do lists' case of an address, failing the test where they have
/// none. Go: todoCase.
fn todo_case<'t>(td: &'t Todo, address: &str) -> &'t TodoCase {
    let cases = td.lists.iter().flat_map(|l| &l.groups);
    cases
        .flat_map(|g| &g.cases)
        .find(|c| c.address == address)
        .unwrap_or_else(|| panic!("the to-do lists have no case {address}"))
}

/// The text of a gap that names an issue, linked.
fn link(words: &str, issue: &str) -> Text {
    let number = issue.strip_prefix('#').unwrap_or(issue);
    Text(vec![
        Segment {
            text: format!("{words} Waits on "),
            ..Segment::default()
        },
        Segment {
            text: issue.to_owned(),
            url: format!("https://example.com/{number}"),
        },
        Segment {
            text: ".".to_owned(),
            ..Segment::default()
        },
    ])
}

/// The sheets model with a case of each list: csv/prices's calc passed, and
/// a gap marks it, a closed gap; divide's broken variant's resolve,
/// where converting stopped, has a gap, which is misplaced; and known
/// gaps on divide's evaluate, of #12, on empty's calc, of #3, and, as the
/// model has it, on divide's looped variant's resolve, which links to no
/// issue. Two problems: the misplaced gap's, and one of no case. Go:
/// sheetsTodo.
fn sheets_todo() -> Model {
    let mut m = sheets();
    let prices = &mut m.corpora[0].rows[0].cases[2];
    prices.gap = link("calc should refuse the empty row.", "#2");
    (prices.fails, prices.closed) = (true, true);
    let broken = &mut m.corpora[2].rows[1].cases[1];
    broken.gap = link("resolve should see the broken cell.", "#5");
    broken.misplaced = true;
    let divide = &mut m.corpora[2].rows[0].cases[4];
    (divide.state, divide.outcome) = ("failed".to_owned(), "failed".to_owned());
    divide.known_gap = true;
    divide.gap = link("evaluate should divide.", "#12");
    let empty = &mut m.corpora[2].rows[4].cases[2];
    (empty.state, empty.outcome) = ("failed".to_owned(), "failed".to_owned());
    empty.known_gap = true;
    empty.gap = link("calc should sum nothing to 0.", "#3");
    m.problems = vec![
        Problem {
            r#where: "testdata/sheet/divide.txtar, gaps, line 1".to_owned(),
            msg: "the line marks a case that ran nothing".to_owned(),
            case: "sheet/divide/variant/broken#resolve/go".to_owned(),
        },
        Problem {
            r#where: "testdata/sheet/loop.txtar, out/calc/go/inputs".to_owned(),
            msg: "a range names a section the archive doesn't hold".to_owned(),
            ..Problem::default()
        },
    ];
    m
}

/// Go: TestTodoLists. Without a base, the lists are the cases the run fails,
/// grouped by state; the closed gaps; the misplaced gaps, each with where its
/// gap is; the cases with no outcome, then the perturbations whose variant is
/// missing, each once; the problems that aren't a misplaced gap's; and the
/// known gaps by issue, in natural order, those that link to none last. Each
/// list is in the matrix's order, and a list with nothing in it is left out. A
/// case with no outcome has no address, even where a gap marks it, as
/// grid/wide's evaluate, since a page opens no case its member doesn't.
#[test]
fn test_todo_lists() {
    let td = todo_of(sheets_todo());
    let want = strs(&[
        "failed 2",
        "  failed",
        "    sheet/loop#calc/go",
        "  panicked",
        "    sheet/loop#format/go",
        "closed 1",
        "  ",
        "    csv/prices#calc/go",
        "misplaced 1",
        "  ",
        "    sheet/divide/variant/broken#resolve/go",
        "nooutcome 5",
        "  nooutcome",
        "    grid/wide#evaluate/go (no address)",
        "  missing",
        "    sheet/divide/perturbation/spill/go (no address)",
        "    sheet/loop/perturbation/renamed/go (no address)",
        "    sheet/loop/perturbation/spill/go (no address)",
        "    sheet/empty/perturbation/spill/go (no address)",
        "problems 1",
        "  testdata/sheet/loop.txtar, out/calc/go/inputs",
        "gaps 3",
        "  #3",
        "    sheet/empty#calc/go",
        "  #12",
        "    sheet/divide#evaluate/go",
        "  ",
        "    sheet/divide/perturbation/looped/go#resolve/go",
    ]);
    assert_eq!(outline(&td), want, "the to-do lists");
    let c = todo_case(&td, "sheet/divide/variant/broken#resolve/go");
    assert!(
        c.r#where == "testdata/sheet/divide.txtar, gaps, line 1"
            && c.issue.as_ref().is_some_and(|i| i.text == "#5")
            && c.standing == STAND_STOPPED,
        "the misplaced gap's case {c:?}, want its gap's place, its issue #5 and its standing stopped"
    );
    let c = todo_case(&td, "csv/prices#calc/go");
    assert!(
        c.issue
            .as_ref()
            .is_some_and(|i| i.url == "https://example.com/2")
            && c.name == "csv/prices"
            && c.kind == BASE,
        "the closed gap's case {c:?}, want its issue #2, its input csv/prices and its base"
    );
}

/// Go: TestTodoVariantGaps. A gap that marks a perturbation's variant
/// itself is an item of its own, with no test and no address, in the
/// matrix's order: a known one with the known gaps, under the issue it
/// names, as divide's looped variant's, and a closed one with the closed
/// gaps, as loop's looped variant's, with its issue. One that marks a
/// variant the archive doesn't record, as empty's looped variant's, is in
/// neither.
#[test]
fn test_todo_variant_gaps() {
    let mut m = sheets_todo();
    let rows = &mut m.corpora[2].rows;
    let looped = rows
        .iter_mut()
        .find(|r| r.input == "sheet/divide/perturbation/looped/go")
        .expect("the sheets model has a row of divide's looped variant");
    looped.gap = link("looped should make a cycle of A1 alone.", "#12");
    let variant = |archive: &str, name: &str| {
        let input = format!("sheet/{name}/perturbation/looped/go");
        Row {
            id: address(&input),
            input,
            archive: archive.to_owned(),
            prefix: "perturbation/looped/go/".to_owned(),
            kind: PERTURBATION_VARIANT.to_owned(),
            name: "looped".to_owned(),
            ..Row::default()
        }
    };
    let (mut lp, mut empty) = (variant(LOOP_A, "loop"), variant(EMPTY_A, "empty"));
    (lp.gap, lp.gap_closed) = (link("looped differs in the other language.", "#7"), true);
    (empty.gap, empty.gap_unrecorded) = (link("looped should keep the empty sheet.", "#8"), true);
    rows.extend([lp, empty]);
    let td = todo_of(m);
    let mut lists = Vec::new();
    let mut taking = false;
    for line in outline(&td) {
        if !line.starts_with(' ') {
            taking = line.starts_with(&format!("{TODO_CLOSED} "))
                || line.starts_with(&format!("{TODO_GAPS} "));
        }
        if taking {
            lists.push(line);
        }
    }
    assert_eq!(
        lists,
        [
            "closed 2",
            "  ",
            "    csv/prices#calc/go",
            "    sheet/loop/perturbation/looped/go (no address)",
            "gaps 4",
            "  #3",
            "    sheet/empty#calc/go",
            "  #12",
            "    sheet/divide#evaluate/go",
            "    sheet/divide/perturbation/looped/go (no address)",
            "  ",
            "    sheet/divide/perturbation/looped/go#resolve/go",
        ],
        "the to-do lists"
    );
    for l in td.lists.iter().filter(|l| l.kind == TODO_CLOSED) {
        for c in l.groups.iter().flat_map(|g| &g.cases) {
            if c.input == "sheet/loop/perturbation/looped/go" {
                assert!(
                    c.issue.as_ref().is_some_and(|i| i.text == "#7")
                        && c.test.is_empty()
                        && c.standing == STAND_NONE,
                    "loop's looped variant's item is {c:?}, want its issue #7, no test and the standing none"
                );
            }
        }
    }
}

/// Go: TestTodoNothing. A revision whose run fails nothing, with no known
/// gap, no problem and nothing for an update to write, has no lists.
#[test]
fn test_todo_nothing() {
    let mut m = grid();
    for r in &mut m.corpora[0].rows {
        r.cases = ["a", "b", "c"]
            .iter()
            .map(|test| {
                go_case(Case {
                    test: (*test).to_owned(),
                    present: true,
                    outcome: "passed".to_owned(),
                    state: "passed".to_owned(),
                    ..Case::default()
                })
            })
            .collect();
    }
    let got = todo_of(m);
    assert!(
        got.lists.is_empty(),
        "the to-do lists {:?}, want none",
        outline(&got)
    );
}

/// Go: TestTodoNav. Each case a page opens has the cases before it and
/// after it, across every list, in the lists' order; one with no address,
/// as a missing variant or a case with no outcome, is passed over.
#[test]
fn test_todo_nav() {
    let td = todo_of(sheets_todo());
    let mut got = Vec::new();
    for c in td
        .lists
        .iter()
        .flat_map(|l| &l.groups)
        .flat_map(|g| &g.cases)
    {
        if !c.address.is_empty() {
            got.push([c.prev.as_str(), c.address.as_str(), c.next.as_str()]);
        } else {
            assert!(
                c.prev.is_empty() && c.next.is_empty(),
                "{}, which a page doesn't open, has {:?} before it and {:?} after it",
                c.input,
                c.prev,
                c.next
            );
        }
    }
    let want = [
        ["", "sheet/loop#calc/go", "sheet/loop#format/go"],
        [
            "sheet/loop#calc/go",
            "sheet/loop#format/go",
            "csv/prices#calc/go",
        ],
        [
            "sheet/loop#format/go",
            "csv/prices#calc/go",
            "sheet/divide/variant/broken#resolve/go",
        ],
        [
            "csv/prices#calc/go",
            "sheet/divide/variant/broken#resolve/go",
            "sheet/empty#calc/go",
        ],
        [
            "sheet/divide/variant/broken#resolve/go",
            "sheet/empty#calc/go",
            "sheet/divide#evaluate/go",
        ],
        [
            "sheet/empty#calc/go",
            "sheet/divide#evaluate/go",
            "sheet/divide/perturbation/looped/go#resolve/go",
        ],
        [
            "sheet/divide#evaluate/go",
            "sheet/divide/perturbation/looped/go#resolve/go",
            "",
        ],
    ];
    assert_eq!(got, want, "the cases before and after each");
}

/// Changed files, by path.
fn changed(paths: &[&str]) -> Vec<FileChange> {
    paths
        .iter()
        .map(|p| FileChange {
            path: (*p).to_owned(),
            ..FileChange::default()
        })
        .collect()
}

/// Go: TestTodoHandles. A case opens with its left handle on what its test
/// received, the stage just before the test's first, and its right on its
/// output, the test's last stage: a suite after a file converter, on the
/// converter's product and its own files; a value converter on the input,
/// or the variant; a file converter on the stage before its product and its
/// own files, or its product where the first of its files that changed is
/// the product's.
#[test]
fn test_todo_handles() {
    let mut m = layouts();
    m.matrix = Some(new_matrix(&m));
    m.add_stages();
    let tt = Todoer::new(&m);
    let cases = [
        (
            "sheet/divide",
            "render",
            changed(&[]),
            "via/layout/go",
            "out/render/go",
        ),
        ("sheet/divide", "parse", changed(&[]), "in", "out/parse/go"),
        (
            "sheet/divide/variant/wide",
            "parse",
            changed(&[]),
            "variant/wide",
            "out/parse/go",
        ),
        (
            "sheet/divide/variant/wide",
            "format",
            changed(&[]),
            "out/parse/go",
            "out/format/go",
        ),
        (
            "sheet/divide",
            "layout",
            changed(&[]),
            "out/parse/go",
            "out/layout/go",
        ),
        (
            "sheet/divide",
            "layout",
            changed(&["error.txt"]),
            "out/parse/go",
            "out/layout/go",
        ),
        (
            "sheet/divide",
            "layout",
            changed(&["via/layout/go/grid.txt"]),
            "out/parse/go",
            "via/layout/go",
        ),
        // The report gives a case's own files before its product's.
        (
            "sheet/divide",
            "layout",
            changed(&["error.txt", "via/layout/go/grid.txt"]),
            "out/parse/go",
            "out/layout/go",
        ),
        ("sheet/divide/variant/wide", "render", changed(&[]), "", ""), // no such case
    ];
    for (input, test, files, l, r) in cases {
        let tc = TodoCase {
            input: input.to_owned(),
            test: go_name(test),
            ..TodoCase::default()
        };
        let got = tt.judge(&tc, &files);
        assert_eq!(
            got,
            (l.to_owned(), r.to_owned()),
            "{input} × {test} with {files:?}: where it opens"
        );
    }
}

/// Go: TestTodoApprove. Given a base, the cases that changed are to
/// approve, grouped by their kind of change, the new cases first, each
/// group in the changes' order; a case that changed and that the run fails
/// is failing, not to approve; a perturbation's decline that changed is one
/// item, under every test it changed in, in the changes' order, which opens
/// no case; and the corpus checks whose findings changed are a list of
/// their own, after.
#[test]
fn test_todo_approve() {
    let (base, mut head) = (sheets(), sheets());
    // renamed declines divide for another reason.
    head.archives[0].sections[6].data = "the base's last row is full\n".to_owned();
    // Each case keeps its outcome; the report ranks some changed.
    let changes = [
        vec![CaseChange {
            input: "csv/prices".to_owned(),
            test: go_name("calc"),
            rank: KIND_BYTES.to_owned(),
            files: vec![FileChange {
                path: "stdout.txt".to_owned(),
                how: "changed".to_owned(),
                ..FileChange::default()
            }],
            ..CaseChange::default()
        }],
        ranked(KIND_OUTCOME, "sheet/loop", &["calc"]), // which the run fails
        ranked(KIND_APPEARED, "sheet/divide", &["parse"]),
        ranked(
            KIND_RANGES,
            "sheet/divide/perturbation/looped/go",
            &["format"],
        ),
    ]
    .concat();
    let mut ch = compare(&base, &head, &changes);
    ch.findings = vec![FindingsChange {
        package: "sheets".to_owned(),
        check: "codes".to_owned(),
        appeared: strs(&["S9"]),
        ..FindingsChange::default()
    }];
    head.changes = Some(ch);
    let td = todo_of(head);
    let got = outline(&td);
    let want = strs(&[
        "approve 4",
        "  appeared",
        "    sheet/divide#parse/go",
        "  bytes changed",
        "    csv/prices#calc/go",
        "  ranges changed",
        "    sheet/divide/perturbation/looped/go#format/go",
        "  declined changed",
        "    sheet/divide/perturbation/renamed/go (no address) under format/go,parse/go,calc/go,resolve/go,evaluate/go",
        "findings 1",
        "  sheets codes",
        "failed 2",
        "  failed",
        "    sheet/loop#calc/go",
        "  panicked",
        "    sheet/loop#format/go",
    ]);
    assert!(
        got.starts_with(&want),
        "the to-do lists given a base\n got {got:?}\nwant them to start {want:?}"
    );
    let c = todo_case(&td, "csv/prices#calc/go");
    assert_eq!(
        (c.l.as_str(), c.r.as_str()),
        ("out/import/go", "out/calc/go"),
        "csv/prices × calc: where it opens"
    );
}

/// The addresses of the cases a list of a kind has.
fn addresses_in(td: &Todo, kind: &str) -> BTreeSet<String> {
    let lists = td.lists.iter().filter(|l| l.kind == kind);
    let cases = lists.flat_map(|l| &l.groups).flat_map(|g| &g.cases);
    cases.map(|c| c.address.clone()).collect()
}

/// Go: TestTodoApproveTaken. Given a base, a case that changed and that a
/// list before approve takes is only in that list: a gap added to a
/// case that passed is a closed gap, and one added to a case that ran
/// nothing is misplaced.
#[test]
fn test_todo_approve_taken() {
    let (base, mut head) = (sheets(), sheets_todo());
    head.changes = Some(compare(&base, &head, &[]));
    let td = todo_of(head);
    let approve = addresses_in(&td, TODO_APPROVE);
    for (address, taker) in [
        ("csv/prices#calc/go", TODO_CLOSED),
        ("sheet/divide/variant/broken#resolve/go", TODO_MISPLACED),
    ] {
        assert!(
            !approve.contains(address),
            "{address} is to approve, and {taker} takes it"
        );
        todo_case(&td, address);
    }
}

/// Go: TestTodoUnplaced. Given a base, the report's changes of cases in no
/// hypercase are a list of their own, after the cases to approve, so a
/// change that only they have still leaves something to do.
#[test]
fn test_todo_unplaced() {
    let (base, mut head) = (sheets(), sheets());
    head.changes = Some(compare(
        &base,
        &head,
        &ranked(KIND_BYTES, "sheet/ghost", &["calc"]),
    ));
    let want = vec![
        "unplaced 1".to_owned(),
        format!("  sheet/ghost#calc/go {KIND_BYTES}"),
    ];
    let got = outline(&todo_of(head));
    assert!(
        got.starts_with(&want),
        "the to-do lists given a change in no hypercase\n got {got:?}\nwant them to start {want:?}"
    );
}

/// Go: TestTodoProblemsKept. The problems list leaves out only the problems
/// of the gaps the misplaced list takes: a problem that names a case
/// no list takes, as one in no hypercase, stays.
#[test]
fn test_todo_problems_kept() {
    let mut m = sheets_todo();
    let ghost = Problem {
        r#where: "testdata/sheet/ghost.txtar, gaps, line 1".to_owned(),
        msg: "the line marks a case that ran nothing".to_owned(),
        case: "sheet/ghost#calc/go".to_owned(),
    };
    m.problems.push(ghost.clone());
    let td = todo_of(m);
    let l = td
        .lists
        .iter()
        .find(|l| l.kind == TODO_PROBLEMS)
        .expect("the to-do lists have problems");
    let got: Vec<&str> = l.problems.iter().map(|p| p.r#where.as_str()).collect();
    let want = [
        "testdata/sheet/loop.txtar, out/calc/go/inputs",
        ghost.r#where.as_str(),
    ];
    assert_eq!(got, want, "the problems");
}

/// Go: TestTodoKeys. Every item has a key no other item has, its address
/// where it has one: two changes of one perturbation's variant in two
/// groups, which have no address, among them.
#[test]
fn test_todo_keys() {
    let (base, mut head) = (sheets(), sheets());
    head.archives[0].sections[6].data = "the base's last row is full\n".to_owned();
    let mut ch = compare(&base, &head, &[]);
    // renamed's change under evaluate is of another kind.
    for hc in &mut ch.hypercases {
        for mc in &mut hc.members {
            if hc.test == "evaluate/go" && mc.input == "sheet/divide/perturbation/renamed/go" {
                mc.kinds = strs(&[KIND_STANDING]);
            }
        }
    }
    head.changes = Some(ch);
    for (m, is_head) in [(sheets_todo(), false), (head, true)] {
        let td = todo_of(m);
        let mut keys = BTreeSet::new();
        let mut renamed = 0;
        for l in &td.lists {
            for c in l.groups.iter().flat_map(|g| &g.cases) {
                assert!(
                    !c.key.is_empty()
                        && !keys.contains(&c.key)
                        && (c.address.is_empty() || c.key == c.address),
                    "{}#{} in {} has the key {:?}, want one of its own, its address {:?} where it has one",
                    c.input,
                    c.test,
                    l.kind,
                    c.key,
                    c.address
                );
                keys.insert(c.key.clone());
                if c.input == "sheet/divide/perturbation/renamed/go" && l.kind == TODO_APPROVE {
                    renamed += 1;
                }
            }
        }
        if is_head {
            assert_eq!(
                renamed, 2,
                "renamed's change: its items, want one for each kind"
            );
        }
    }
}

/// Go: TestTodoMissingTakes. A perturbation whose variant is missing takes
/// every change of its variant, which is no case to approve. Its item, of
/// no case, is keyed by its list, its group and the variant's address.
#[test]
fn test_todo_missing_takes() {
    const SPILL: &str = "sheet/divide/perturbation/spill/go";
    let (base, mut head) = (sheets(), sheets_todo());
    head.changes = Some(compare(
        &base,
        &head,
        &ranked(KIND_DISAPPEARED, SPILL, &["calc", "parse"]),
    ));
    let td = todo_of(head);
    for l in &td.lists {
        for g in &l.groups {
            for c in &g.cases {
                if c.input != SPILL {
                    continue;
                }
                assert!(
                    l.kind == TODO_NO_OUTCOME && g.kind == TODO_GROUP_MISSING,
                    "spill's variant, missing, is in {} {} too, under {:?}",
                    l.kind,
                    g.kind,
                    c.test
                );
                let want = format!("{} {} {SPILL}", l.kind, g.kind);
                assert_eq!(
                    c.key, want,
                    "spill's variant, missing, has the key {:?}, want {:?}",
                    c.key, want
                );
            }
        }
    }
}

/// Go: TestTodoUnreached. A case of a hypercase whose corpus doesn't reach
/// its test is in no list, though it failed, as the matrix counts it in
/// none.
#[test]
fn test_todo_unreached() {
    let mut m = sheets_todo();
    assert!(
        m.corpora[1].rows[0].input == "grid/wide"
            && !m.corpora[1].tests.iter().any(|t| t == "calc/go"),
        "the test needs grid/wide, of a corpus that doesn't reach calc; the fixture has {}",
        m.corpora[1].rows[0].input
    );
    m.corpora[1].rows[0].cases.push(go_case(Case {
        test: "calc".to_owned(),
        present: true,
        outcome: "failed".to_owned(),
        state: "failed".to_owned(),
        fails: true,
        address: "grid/wide#calc/go".to_owned(),
        ..Case::default()
    }));
    let td = todo_of(m);
    for l in &td.lists {
        for c in l.groups.iter().flat_map(|g| &g.cases) {
            assert!(
                c.input != "grid/wide" || c.test != "calc/go",
                "grid/wide × calc, unreached, is in {}",
                l.kind
            );
        }
    }
}

/// Given a base, each change of a case of an input only the base has names
/// the input as the changes' gone inputs do: csv/prices, which the head
/// lacks, is csv/prices in each of its changes. Not in Go's tests.
#[test]
fn test_todo_gone_input_name() {
    let (base, mut head) = (sheets(), sheets());
    head.corpora[0].rows = Vec::new();
    head.archives.retain(|a| a.path != PRICES_A);
    head.changes = Some(compare(&base, &head, &[]));
    let td = todo_of(head);
    let cases = td.lists.iter().flat_map(|l| &l.groups);
    let got: Vec<(&str, &str)> = cases
        .flat_map(|g| &g.cases)
        .filter(|c| c.archive == PRICES_A)
        .map(|c| (c.address.as_str(), c.name.as_str()))
        .collect();
    let want = [
        ("csv/prices#import/go", "csv/prices"),
        ("csv/prices#calc/go", "csv/prices"),
        ("csv/prices#parse/go", "csv/prices"),
    ];
    assert_eq!(got, want, "csv/prices's changes, by address, and names");
}

/// A misplaced gap that no problem names has no place: broken ×
/// resolve, with the model's problems gone, is misplaced, with its issue
/// and no place. Not in Go's tests.
#[test]
fn test_todo_misplaced_no_problem() {
    let mut m = sheets_todo();
    m.problems = Vec::new();
    let td = todo_of(m);
    let c = todo_case(&td, "sheet/divide/variant/broken#resolve/go");
    assert!(
        c.r#where.is_empty() && c.issue.as_ref().is_some_and(|i| i.text == "#5"),
        "the misplaced gap's case {c:?}, want its issue #5 and no place"
    );
}

/// Known gaps whose lines name issues of the same text, linked to two URLs,
/// are two groups, by URL: empty's calc, of #3 at a/3, comes before
/// divide's evaluate, of #3 at b/3, though the matrix has divide first.
/// Not in Go's tests.
#[test]
fn test_todo_gaps_same_text() {
    let mut m = sheets_todo();
    let empty = &mut m.corpora[2].rows[4].cases[2];
    empty.gap = link("calc should sum nothing to 0.", "#3");
    empty.gap.0[1].url = "https://example.com/a/3".to_owned();
    let divide = &mut m.corpora[2].rows[0].cases[4];
    divide.gap = link("evaluate should divide.", "#3");
    divide.gap.0[1].url = "https://example.com/b/3".to_owned();
    let td = todo_of(m);
    let gaps = td
        .lists
        .iter()
        .find(|l| l.kind == TODO_GAPS)
        .expect("the to-do lists have known gaps");
    let got: Vec<(Option<&str>, Vec<&str>)> = gaps
        .groups
        .iter()
        .map(|g| {
            let url = g.issue.as_ref().map(|i| i.url.as_str());
            (url, g.cases.iter().map(|c| c.address.as_str()).collect())
        })
        .collect();
    let want = vec![
        (Some("https://example.com/a/3"), vec!["sheet/empty#calc/go"]),
        (
            Some("https://example.com/b/3"),
            vec!["sheet/divide#evaluate/go"],
        ),
        (None, vec!["sheet/divide/perturbation/looped/go#resolve/go"]),
    ];
    assert_eq!(got, want, "the known gaps' groups, by issue URL");
}

/// Go: TestNatural. Runs of digits compare by value, the rest as bytes.
#[test]
fn test_natural() {
    for (a, b, want) in [
        ("sheets#3", "sheets#12", Ordering::Less),
        ("sheets#12", "sheets#3", Ordering::Greater),
        ("sheets#3", "sheets#3", Ordering::Equal),
        ("a#3", "b#1", Ordering::Less),
        ("sheets#3", "sheets#3a", Ordering::Less),
        ("#007", "#7", Ordering::Less), // the same value, so by bytes
        (
            "#99999999999999999999",
            "#100000000000000000000",
            Ordering::Less,
        ), // past u64
        (
            "#100000000000000000000",
            "#99999999999999999999",
            Ordering::Greater,
        ),
        (
            "#0100000000000000000000",
            "#99999999999999999999",
            Ordering::Greater,
        ),
    ] {
        assert_eq!(natural(a, b), want, "natural({a:?}, {b:?})");
    }
}

/// Runs of digits whose values have the same number of digits compare by
/// value: #09 comes after #8, though its bytes come first. Not in Go's
/// tests.
#[test]
fn test_natural_same_length() {
    for (a, b, want) in [
        ("#09", "#8", Ordering::Greater),
        ("#8", "#09", Ordering::Less),
        ("sheets#3", "sheets#4", Ordering::Less),
    ] {
        assert_eq!(natural(a, b), want, "natural({a:?}, {b:?})");
    }
}
