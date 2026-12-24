// Ported from github.com/sdboyer/hypercase/cmd/hypercase/fixture_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{
    Check, Classifier, Converter, Flaw, INPUTS_ALL, INPUTS_FUNC, INPUTS_POSITIONS, IssueLink,
    Output, Path, Perturbation, Registry, Suite, Type, TypeName,
};
use hypercase::toolchain::{LANG, MANIFEST};

use crate::main_test::{mapped, must_root, reg_at, with_tests};

// The sheets fixture: a workspace whose corpus root is step09, with three
// packages over it, as the walkthrough's sheets toy has, and the change of
// the walkthrough's report: the archive ratio added, and a cycle worded
// cycle: A1 -> B1 -> A1. It adds what the walkthrough's sample leaves out:
// a case whose outcome changes alone, one whose outcome and files change
// together, an archive removed, and a hand-written variant whose cases
// panicked and were skipped, so the matrix shows every state; and the
// toy's corpus check codes, whose findings gain the code the changed
// division reaches. Its one source is an empty tests/*.rs file in each
// package with a registry, beside the package's manifest: the report reads
// registries, archives and findings files, and refuses a registry whose
// package has no tests.

pub(crate) const SHEETS_LINK: &str = "https://example.com/sheets/issues/$1";

pub(crate) fn strings(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| (*s).to_owned()).collect()
}

/// The fixture's manifest, registries and tests files, with `link` as its
/// issue link pattern's URL, and the findings of its corpus check codes.
/// Go: sheetsRegistries, whose module's go.mod is the workspace's
/// manifest.
fn sheets_registries(link: &str, codes: &str) -> BTreeMap<String, String> {
    let links = vec![IssueLink {
        pattern: r"sheets#(\d+)".to_owned(),
        url: link.to_owned(),
    }];
    let flaw = |name: &str, description: &str| Flaw {
        name: name.to_owned(),
        description: description.to_owned(),
    };
    let flaws = vec![
        flaw(
            "circular",
            "Some cell's formula refers back to itself, directly or through other cells.",
        ),
        flaw(
            "dangling",
            "Some formula refers to a cell the sheet doesn't have.",
        ),
        flaw(
            "malformed",
            "Some cell holds neither a number nor a formula.",
        ),
    ];
    let mut sheet = Type {
        dir: "sheet".to_owned(),
        description: "A sheet: one file per cell, under sheet/, named for the cell.".to_owned(),
        r#type: TypeName {
            name: "Sheet".to_owned(),
            path: "example.com/sheets/sheetcorpus.Sheet".to_owned(),
        },
        perturbations: Vec::new(),
    };
    let mut looped = Perturbation {
        name: "looped".to_owned(),
        description: "Makes A1 refer to itself, so the sheet has a cycle.".to_owned(),
        gives: strings(&["circular"]),
        ..Perturbation::default()
    };
    sheet.perturbations = vec![looped.clone()];
    let mut owner = sheet.clone();
    looped.owned = true;
    owner.perturbations = vec![looped];
    let parsed = TypeName {
        name: "Parsed".to_owned(),
        path: "*example.com/sheets/sheet.Parsed".to_owned(),
    };
    let graph = TypeName {
        name: "Graph".to_owned(),
        path: "*example.com/sheets/sheet.Graph".to_owned(),
    };
    let corpora = strings(&["sheet"]);
    // A test's path from the sheet, through converters.
    let path = |converters: &[&str]| {
        vec![Path {
            corpus: "sheet".to_owned(),
            converters: strings(converters),
        }]
    };
    let output = |pattern: &str, description: &str, inputs: &str| Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: inputs.to_owned(),
    };
    let error_txt = vec![output(
        "error.txt",
        "The error, and each line it points at.",
        INPUTS_POSITIONS,
    )];
    let parse = Converter {
        name: "parse".to_owned(),
        description: "Parses every cell.".to_owned(),
        input: sheet.r#type.clone(),
        product: parsed.clone(),
        owned: true,
        corpora: corpora.clone(),
        paths: path(&[]),
        outputs: error_txt.clone(),
        ..Converter::default()
    };
    let resolve = Converter {
        name: "resolve".to_owned(),
        description: "Orders the cells so that each comes after the cells it refers to.".to_owned(),
        input: parsed.clone(),
        product: graph.clone(),
        owned: true,
        corpora: corpora.clone(),
        paths: path(&["parse"]),
        outputs: error_txt,
        ..Converter::default()
    };
    let mut used = parse.clone();
    used.owned = false;
    let suite =
        |name: &str, desc: &str, consumes: &TypeName, paths: Vec<Path>, output: Output| Suite {
            name: name.to_owned(),
            description: desc.to_owned(),
            consumes: consumes.clone(),
            corpora: corpora.clone(),
            paths,
            probe: Some(false),
            outputs: vec![output],
            ..Suite::default()
        };
    let mut evaluate = suite(
        "evaluate",
        "Evaluates every cell of the sheet.",
        &graph,
        path(&["resolve", "parse"]),
        output(
            "values.txt",
            "Each cell's value, one per line, in cell order.",
            INPUTS_FUNC,
        ),
    );
    evaluate.classifier = Some(Classifier {
        name: "div-zero".to_owned(),
        description: "Adds div-zero when some cell divides by zero.".to_owned(),
    });
    // format has a probe, as the walkthrough's does, which skips the
    // fixture's sheets with no formulas.
    let mut format = suite(
        "format",
        "Prints each formula back in canonical form.",
        &parsed,
        path(&["parse"]),
        output(
            "formulas.txt",
            "Each formula, in canonical form, one per line.",
            INPUTS_FUNC,
        ),
    );
    format.probe = Some(true);
    let mut files = BTreeMap::from([
        (MANIFEST.rust.to_owned(), "[workspace]\n".to_owned()),
        (
            "step09/testdata/hypercase.json".to_owned(),
            reg_at(
                "step09",
                &Registry {
                    lang: LANG.go.to_owned(),
                    update_var: "SHEETS_UPDATE_GOLDEN".to_owned(),
                    corpus_root: must_root("step09"),
                    root_package: true,
                    codes: true,
                    positions: true,
                    issue_links: links.clone(),
                    flaws: flaws.clone(),
                    types: vec![owner],
                    converters: vec![parse, resolve],
                    suites: vec![evaluate],
                    checks: Some(vec![Check {
                    name: "codes".to_owned(),
                    description:
                        "Every code the formula evaluator defines is the code of some case's error."
                            .to_owned(),
                    ..Check::default()
                }]),
                    ..Registry::default()
                },
            ),
        ),
        (
            "step09/testdata/checks/codes.txt".to_owned(),
            codes.to_owned(),
        ),
        (
            "step09/format/testdata/hypercase.json".to_owned(),
            reg_at(
                "step09/format",
                &Registry {
                    lang: LANG.go.to_owned(),
                    update_var: "SHEETS_UPDATE_GOLDEN".to_owned(),
                    corpus_root: must_root("step09"),
                    codes: true,
                    positions: true,
                    issue_links: links.clone(),
                    flaws: flaws.clone(),
                    types: vec![sheet.clone()],
                    converters: vec![used],
                    suites: vec![format],
                    ..Registry::default()
                },
            ),
        ),
        (
            "step09/cli/testdata/hypercase.json".to_owned(),
            reg_at(
                "step09/cli",
                &Registry {
                    lang: LANG.go.to_owned(),
                    update_var: "SHEETS_UPDATE_GOLDEN".to_owned(),
                    corpus_root: must_root("step09"),
                    codes: true,
                    positions: true,
                    issue_links: links,
                    flaws,
                    types: vec![sheet.clone()],
                    suites: vec![suite(
                        "calc",
                        "Runs the calc command on the sheet; see sheets#12.",
                        &sheet.r#type,
                        path(&[]),
                        output(
                            "stdout.txt",
                            "What calc prints: each cell's value, as one CSV line.",
                            INPUTS_ALL,
                        ),
                    )],
                    ..Registry::default()
                },
            ),
        ),
    ]);
    for dir in ["step09", "step09/format", "step09/cli"] {
        with_tests(&mut files, dir);
    }
    files
}

pub(crate) const SHEET_DIR: &str = "step09/testdata/sheet/";

/// Makes the fixture, each archive with the inputs files of [`mapped`],
/// and returns the repository and its two commits. Go: sheets.
pub(crate) fn sheets() -> (Repo, String, String) {
    let g = Repo::new();
    let mut files = sheets_registries("https://old.example.com/$1", "S101\nS201\n");
    for (name, data) in [
        ("loop.txtar", LOOP_A.to_owned()),
        ("twice.txtar", twice_a()),
        ("negative.txtar", NEGATIVE.to_owned()),
        ("div.txtar", DIV_A.to_owned()),
        ("blank.txtar", BLANK.to_owned()),
    ] {
        files.insert(format!("{SHEET_DIR}{name}"), mapped(&data));
    }
    g.write(&files);
    let a = g.commit("a");

    let mut files = sheets_registries(SHEETS_LINK, "S101\nS201\nS202\n");
    for (name, data) in [
        ("loop.txtar", LOOP_B.to_owned()),
        ("twice.txtar", twice_b()),
        ("div.txtar", DIV_B.to_owned()),
        ("ratio.txtar", RATIO.to_owned()),
    ] {
        files.insert(format!("{SHEET_DIR}{name}"), mapped(&data));
    }
    g.write(&files);
    g.remove(&[&format!("{SHEET_DIR}blank.txtar")]);
    let b = g.commit("b");
    (g, a, b)
}

const LOOP_A: &str = r#"A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- out/calc/go/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/calc/go/outcome --
passed
codes S201
-- out/evaluate/go/outcome --
stopped resolve
-- out/format/go/formulas.txt --
A1 =B1
B1 =A1
-- out/format/go/outcome --
passed
-- out/parse/go/outcome --
passed
-- out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/resolve/go/outcome --
passed
codes S201
"#;

const LOOP_B: &str = r#"A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- out/calc/go/error.txt --
cycle: A1 -> B1 -> A1
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/calc/go/outcome --
passed
codes S201
-- out/evaluate/go/outcome --
stopped resolve
-- out/format/go/formulas.txt --
A1 =B1
B1 =A1
-- out/format/go/outcome --
passed
-- out/parse/go/outcome --
passed
-- out/resolve/go/error.txt --
cycle: A1 -> B1 -> A1
  sheet/A1:1: =B1
  sheet/B1:1: =A1
-- out/resolve/go/outcome --
passed
codes S201
"#;

const TWICE_HEAD: &str = r#"A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- gaps --
perturbation/looped/go format/go Prints the reference to itself as =A1. Waits on sheets#7.
-- out/calc/go/outcome --
passed
-- out/calc/go/stdout.txt --
6,3
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 6
B1 3
-- out/format/go/formulas.txt --
A1 =B1 * 2
-- out/format/go/outcome --
passed
-- out/parse/go/outcome --
passed
-- out/resolve/go/outcome --
passed
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
"#;

const TWICE_TAIL: &str = r#"-- variant/cycle/out/evaluate/go/outcome --
stopped resolve
-- variant/cycle/out/format/go/formulas.txt --
A1 =B1 * 2
B1 =A1
-- variant/cycle/out/format/go/outcome --
passed
-- variant/cycle/out/parse/go/outcome --
passed
-- perturbation/looped/go/in/sheet/A1 --
=A1
-- perturbation/looped/go/out/format/go/formulas.txt --
A1 = A1
-- perturbation/looped/go/out/format/go/outcome --
passed
-- perturbation/looped/go/out/resolve/go/outcome --
passed
codes S201
-- perturbation/looped/go/out/resolve/go/error.txt --
A1 -> A1: cycle
  sheet/A1:1: =A1
"#;

/// Go: twiceA.
fn twice_a() -> String {
    [
        TWICE_HEAD,
        r#"-- variant/cycle/out/calc/go/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/calc/go/outcome --
passed
codes S201
"#,
        TWICE_TAIL,
        r#"-- variant/cycle/out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/resolve/go/outcome --
passed
codes S201
"#,
    ]
    .concat()
}

/// Go: twiceB.
fn twice_b() -> String {
    [
        TWICE_HEAD,
        r#"-- variant/cycle/out/calc/go/error.txt --
cycle: A1 -> B1 -> A1
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/calc/go/outcome --
passed
codes S201
"#,
        TWICE_TAIL,
        r#"-- variant/cycle/out/resolve/go/error.txt --
cycle: A1 -> B1 -> A1
  sheet/A1:1: =B1*2
  sheet/B1:1: =A1
-- variant/cycle/out/resolve/go/outcome --
passed
codes S201
"#,
    ]
    .concat()
}

// negative's evaluate is a known gap; its calc gap marks a case
// with no files.
const NEGATIVE: &str = r#"A1 is a negative number, which sheets#3 is about.
-- in/sheet/A1 --
-3
-- gaps --
evaluate/go A negative number is valid, and evaluates to itself. Waits on sheets#3.
calc/go A negative number is valid. Waits on sheets#3.
-- out/evaluate/go/error.txt --
A1: unexpected "-"
-- out/evaluate/go/outcome --
failed
codes S101
-- variant/positive/about --
A1 is 3, which every test reads.
-- variant/positive/in/sheet/A1 --
3
-- variant/positive/out/calc/go/error.txt --
runtime error: index out of range [1] with length 1
-- variant/positive/out/calc/go/outcome --
panicked
-- variant/positive/out/evaluate/go/outcome --
passed
-- variant/positive/out/evaluate/go/values.txt --
A1 3
-- variant/positive/out/format/go/outcome --
skipped no formulas
"#;

const DIV_A: &str = r#"C1 divides A1 by B1, which is zero.
-- in/sheet/A1 --
1
-- in/sheet/B1 --
0
-- in/sheet/C1 --
=A1/B1
-- out/calc/go/outcome --
passed
-- out/calc/go/stdout.txt --
1,0,#DIV/0!
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 1
B1 0
C1 #DIV/0!
"#;

const DIV_B: &str = r#"C1 divides A1 by B1, which is zero.
-- in/sheet/A1 --
1
-- in/sheet/B1 --
0
-- in/sheet/C1 --
=A1/B1
-- out/calc/go/error.txt --
C1: division by zero
-- out/calc/go/outcome --
passed
codes S202
-- out/evaluate/go/outcome --
passed div-zero
-- out/evaluate/go/values.txt --
A1 1
B1 0
C1 #DIV/0!
"#;

const BLANK: &str = r#"A1 is empty.
-- in/sheet/A1 --
-- out/format/go/outcome --
skipped no formulas
-- out/parse/go/outcome --
passed
"#;

const RATIO: &str = r#"A1 over B1, a ratio <1.
-- in/sheet/A1 --
=B1/C1
-- in/sheet/B1 --
1
-- in/sheet/C1 --
4
-- out/calc/go/outcome --
passed
-- out/calc/go/stdout.txt --
0.25,1,4
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 0.25
B1 1
C1 4
-- out/format/go/formulas.txt --
A1 =B1 / C1
-- out/format/go/outcome --
passed
-- out/parse/go/outcome --
passed
-- out/resolve/go/outcome --
passed
"#;
