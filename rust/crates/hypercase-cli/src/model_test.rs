// Ported from github.com/sdboyer/hypercase/cmd/hypercase/model_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use hypercase::archive::{InputId, OUTCOME_FILE, TestId};
use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{
    Classifier, INPUTS_ALL, INPUTS_FUNC, Output, Property, Registry, Suite,
};
use hypercase::toolchain::{LANG, MANIFEST};

use crate::fixture_test::sheets;
use crate::main_test::{
    WORKSPACE_MANIFEST, fails, golden, mapped, marshal, module, module_registry, must_root, ok,
    revisions, suite, with_tests,
};
use crate::page_test::{
    change, corpus_type, flaw, groups, holds, lacks, matrix_row, perturbation, section,
};
use crate::ranks_test::{product_module, product_registry};

/// Go: TestPageStates. Each of an outcome's five states shows in the
/// matrix, with its detail, panicked among them, and the run fails each
/// case that failed or panicked, and the one skipped under a test with no
/// probe.
#[test]
fn test_page_states() {
    let mut reg = module_registry();
    for name in ["format", "parse", "resolve"] {
        reg.suites
            .push(suite(name, &format!("Runs {name}."), "sheet"));
    }
    let mut files = module(&[(
        "x",
        concat!(
            "An input.\n-- in/sheet/A1 --\n1\n",
            "-- out/calc/go/outcome --\npassed div-zero\n-- out/evaluate/go/outcome --\nstopped resolve\n-- out/format/go/outcome --\nskipped no formulas\n",
            "-- out/parse/go/error.txt --\nruntime error: index out of range\n-- out/parse/go/outcome --\npanicked\n-- out/resolve/go/outcome --\nfailed\ncodes S201 S202\n",
        ),
    )]);
    files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let (_, cases) = matrix_row(&page, "sheet", "sheet/x");
    for (i, want) in [
        "passed div-zero",
        "stopped resolve",
        "skipped no formulas",
        "panicked",
        "failed; codes S201 S202",
    ]
    .iter()
    .enumerate()
    {
        let state = want.split_once(' ').map_or(*want, |(s, _)| s);
        let state = state.strip_suffix(';').unwrap_or(state);
        let (class, badge) = if i >= 2 {
            (" fails", r#" <span class="badge fails">fails</span>"#)
        } else {
            ("", "")
        };
        holds(
            &format!("x's {state} case"),
            cases[i],
            &[&format!(
                r#"class="case s-{state} appeared{class}"><span class="outcome">{want}</span>{badge} <span class="badge">appeared</span>"#
            )],
        );
    }
}

/// The inputs of a corpus's matrix, in order. Go: rowNames.
#[track_caller]
fn row_names<'p>(page: &'p str, corpus: &str) -> Vec<&'p str> {
    let m = section(
        page,
        &format!(r#"<section class="matrix" id="corpus-{corpus}">"#),
        "</section>",
    );
    groups(r#"<th scope="row"><span class="input">([^<]*)</span>"#, m)
}

/// Go: TestPageRows. An archive's base comes first, then its hand-written
/// variants by name, then its perturbations' variants by perturbation name,
/// each named as a subtest is, and the next archive's inputs after them.
#[test]
fn test_page_rows() {
    let mut reg = module_registry();
    reg.types = vec![corpus_type(
        "sheet",
        "A sheet.",
        "example.com/m.Sheet",
        vec![
            perturbation("doubled", "Doubles each number.", &[], &[]),
            perturbation("blanked", "Empties each cell.", &[], &[]),
        ],
    )];
    let calc = TestId::new("calc", LANG.go);
    // The input's case of calc, which passed.
    let out = |input: &InputId| format!("-- {} --\npassed\n", input.out(&calc, OUTCOME_FILE));
    let x = format!(
        "An input.\n-- in/sheet/A1 --\n1\n{}-- perturbation/doubled/go/in/sheet/A1 --\n2\n{}-- perturbation/blanked/go/in/sheet/A1 --\n{}-- variant/two/about --\nA1 is 2.\n-- variant/two/in/sheet/A1 --\n2\n{}-- variant/one/about --\nA1 is 1 again.\n-- variant/one/in/sheet/B1 --\n1\n{}",
        out(&InputId::BASE),
        out(&InputId::perturbation("doubled", LANG.go)),
        out(&InputId::perturbation("blanked", LANG.go)),
        out(&InputId::variant("two")),
        out(&InputId::variant("one")),
    );
    let x_and = format!(
        "Another input.\n-- in/sheet/A1 --\n1\n{}",
        out(&InputId::BASE)
    );
    let mut files = module(&[("x", &x), ("x-and", &x_and)]);
    files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let want = [
        "sheet/x",
        "sheet/x/variant/one",
        "sheet/x/variant/two",
        "sheet/x/perturbation/blanked/go",
        "sheet/x/perturbation/doubled/go",
        "sheet/x-and",
    ];
    assert_eq!(row_names(&page, "sheet"), want, "the matrix's rows");
    let text = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let passed = format!(" {calc}: passed");
    let listed: Vec<&str> = text
        .trim()
        .split('\n')
        .skip(1)
        .map(|l| {
            let l = l.trim();
            l.strip_suffix(passed.as_str()).unwrap_or(l)
        })
        .collect();
    assert_eq!(listed, want, "the ranked changes list");
}

/// Go: TestTwoCorpora. Two archives of one name in different corpus types
/// are two archives, each in its own corpus's matrix, and two changes.
#[test]
fn test_two_corpora() {
    let mut reg = module_registry();
    reg.suites.push(suite("export", "Exports a CSV.", "csv"));
    let mut a = module(&[(
        "x",
        "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
    )]);
    a.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
    a.insert(
        "testdata/csv/x.txtar".to_owned(),
        mapped("A CSV.\n-- in/csv/x.csv --\n1\n-- out/export/go/outcome --\npassed\n"),
    );
    let mut b = module(&[(
        "x",
        "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\nfailed\n",
    )]);
    b.insert(
        "testdata/hypercase.json".to_owned(),
        a["testdata/hypercase.json"].clone(),
    );
    b.insert(
        "testdata/csv/x.txtar".to_owned(),
        mapped("A CSV.\n-- in/csv/x.csv --\n1\n-- out/export/go/outcome --\nfailed\n"),
    );
    let g = Repo::new();
    let c = revisions(&g, &[a, b]);
    let want = "outcome changed\n  csv/x export/go: passed -> failed\n  sheet/x calc/go: passed -> failed\n";
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    assert!(got == want, "got:\n{got}\nwant:\n{want}");
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    for (corpus, rows) in [("csv", ["csv/x"]), ("sheet", ["sheet/x"])] {
        assert_eq!(row_names(&page, corpus), rows, "the {corpus} matrix's rows");
    }
}

/// Go: TestTwoRoots. Two corpus roots in one workspace. Each root's report
/// merges only the registries that record it, and shows only its own
/// cases. --root names the second root, relative to the current directory.
#[test]
fn test_two_roots() {
    let root = |dir: &str, archive: &str, desc: &str| {
        let mut reg = module_registry();
        reg.corpus_root = must_root(dir);
        reg.suites = vec![suite("calc", desc, "sheet")];
        let mut files = BTreeMap::from([
            (format!("{dir}/testdata/hypercase.json"), marshal(&reg)),
            (
                format!("{dir}/testdata/sheet/{archive}"),
                mapped("An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n"),
            ),
        ]);
        with_tests(&mut files, dir);
        files
    };
    let manifest = BTreeMap::from([(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned())]);
    let mut files = manifest.clone();
    for r in [
        root("one", "first.txtar", "Runs calc in one."),
        root("two", "second.txtar", "Runs calc in two."),
    ] {
        files.extend(r);
    }
    let g = Repo::new();
    let c = revisions(&g, &[manifest, files]);
    for (dir, root, want, desc, other) in [
        (
            "one",
            "",
            "appeared\n  sheet/first calc/go: passed\n",
            "Runs calc in one.",
            "two",
        ),
        (
            "two",
            "",
            "appeared\n  sheet/second calc/go: passed\n",
            "Runs calc in two.",
            "one",
        ),
        (
            "one",
            "../two",
            "appeared\n  sheet/second calc/go: passed\n",
            "Runs calc in two.",
            "one",
        ),
        (
            "",
            "two",
            "appeared\n  sheet/second calc/go: passed\n",
            "Runs calc in two.",
            "one",
        ),
    ] {
        let mut args = vec!["report"];
        if !root.is_empty() {
            args.extend(["--root", root]);
        }
        let mut text = args.clone();
        text.extend(["--format", "text", &c[0], &c[1]]);
        let got = ok(&g, dir, &text);
        assert!(
            got == want,
            "in {dir:?} with --root {root:?}, the report is:\n{got}\nwant:\n{want}"
        );
        args.extend([c[0].as_str(), &c[1]]);
        let page = ok(&g, dir, &args);
        holds(
            "the page",
            &page,
            &[&format!("<dt>calc/go</dt><dd>{desc}</dd>")],
        );
        lacks(
            "the page",
            &page,
            &[
                &format!("Runs calc in {other}."),
                r#"<section id="problems">"#,
            ],
        );
    }
}

/// Go: TestCorpusMissing. A revision before the corpus root's registries,
/// at a, makes every case at b appear, in the plain text and on the page.
/// At b, the root is wrong, and the report fails, saying so.
#[test]
fn test_corpus_missing() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            BTreeMap::from([("README".to_owned(), "Before hypercase.\n".to_owned())]),
            module(&[(
                "x",
                "An input.\n-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\nfailed\n",
            )]),
        ],
    );
    let want = "appeared\n  sheet/x calc/go: passed\n  sheet/x evaluate/go: failed\n";
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    assert!(
        got == want,
        "from a revision with no corpus, the report is:\n{got}\nwant:\n{want}"
    );
    holds(
        "the page",
        &ok(&g, "", &["report", &c[0], &c[1]]),
        &[r#"<h3 class="rank appeared">appeared <span class="count">2</span></h3>"#],
    );
    fails(
        &g,
        "",
        1,
        &["report", &c[1], &c[0]],
        &[&format!(
            "hypercase report: no registry records the corpus root . at {}, though some do at {}, and the report shows the corpus at its second revision.\n",
            c[0], c[1]
        )],
    );
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            BTreeMap::from([(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned())]),
        ],
    );
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: no registry records the corpus root . at {}, though some do at {},",
            c[1], c[0]
        )],
    );
}

/// Go: TestProblems. What the report can't show as it is, it lists as a
/// problem at its revision, and doesn't pick: a stated name no registry
/// lists; a gap naming a test or a perturbation no registry has; a
/// test two registries claim; a committed test no registry claims; a
/// section it can't place, such as via/ before a later step teaches it; a
/// case with files and no outcome; and a perturbation's variant no corpus
/// type lists.
#[test]
fn test_problems() {
    let mut reg = module_registry();
    reg.types = vec![corpus_type(
        "sheet",
        "A sheet.",
        "example.com/m.Sheet",
        Vec::new(),
    )];
    reg.properties = vec![Property {
        name: "circular".to_owned(),
        description: "Some cell refers back to itself.".to_owned(),
    }];
    let other = Registry {
        lang: LANG.go.to_owned(),
        update_var: "M_UPDATE_GOLDEN".to_owned(),
        corpus_root: must_root("."),
        types: reg.types.clone(),
        suites: vec![suite(
            "evaluate",
            "Evaluates, as another package says.",
            "sheet",
        )],
        ..Registry::default()
    };
    let mut files = module(&[(
        "x",
        concat!(
            "An input.\n-- in/sheet/A1 --\n1\n-- flaws --\ncircular\nlooped\n-- properties --\ncircular\nanti nope\n",
            "-- gaps --\nnope/go Waits on sheets#1.\nperturbation/gone/go calc/go Waits on sheets#2.\n",
            "-- out/calc/go/outcome --\npassed\n-- out/old/go/outcome --\npassed\n-- out/format/go/stdout.txt --\n1\n",
            "-- via/calc/go/sheet/A1 --\n1\n-- delete --\nsheet/A1\n-- out/outcome --\npassed\n",
            "-- variant//out/calc/outcome --\npassed\n-- variant/v/in/sheet/A1 --\n2\n-- variant/v/flaws --\nmissing\n-- variant/v/properties --\nmissing\n",
            "-- perturbation/t/go/in/sheet/A1 --\n2\n-- perturbation/t/go/out/calc/go/outcome --\npassed\n-- perturbation/t/go/about --\nNo.\n",
        ),
    )]);
    files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
    with_tests(&mut files, "pkg");
    files.insert("pkg/testdata/hypercase.json".to_owned(), marshal(&other));
    let g = Repo::new();
    let mut c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let ps = section(&page, r#"<section id="problems">"#, "</section>");
    const X: &str = "<code>testdata/sheet/x.txtar";
    let want = [
        r#"<h2>Problems <span class="count">15</span></h2>"#.to_owned(),
        format!(r#"<h3>At <span class="rev">{}</span></h3>"#, c[1]),
        "<li>testdata/hypercase.json and pkg/testdata/hypercase.json each claim the test evaluate/go, and a test is unique per language per corpus root, so the report shows neither one&#39;s description of it.</li>".to_owned(),
        format!("{X}, flaws, line 2</code>: the input states looped, and no registry lists a flaw of that name.</li>"),
        format!("{X}, properties, line 2</code>: the input states anti nope, and no registry lists a property of that name.</li>"),
        format!("{X}, gaps, line 1</code>: the line names the test nope/go, and no go registry claims a test named nope over testdata/sheet/.</li>"),
        format!("{X}, gaps, line 2</code>: the line names perturbation/gone/go, and no corpus type of testdata/sheet/ in a go registry lists a perturbation named gone.</li>"),
        format!("{X}, via/calc/go/sheet/A1</code>: the section is a product of calc/go, and no go registry declares a file converter named calc over testdata/sheet/, so the report leaves it out, and doesn&#39;t compare its case&#39;s product.</li>"),
        format!("{X}, delete</code>: the report can&#39;t place the section"),
        format!("{X}, out/outcome</code>: the report can&#39;t place the section"),
        format!("{X}, variant//out/calc/outcome</code>: the report can&#39;t place the section"),
        format!("{X}, variant/v/flaws, line 1</code>: the input states missing, and no registry lists a flaw of that name.</li>"),
        format!("{X}, variant/v/properties, line 1</code>: the input states missing, and no registry lists a property of that name.</li>"),
        format!("{X}, perturbation/t/go/about</code>: the report can&#39;t place the section"),
        format!("{X}, out/format/go/</code>: the case has files and no outcome file. A case exists where its outcome file does, so the report shows no case here.</li>"),
        format!("{X}, perturbation/t/go/</code>: no corpus type of testdata/sheet/ in a go registry lists the perturbation t, so the report can&#39;t say what its variant states.</li>"),
        "<code>testdata/sheet/</code>: the directory holds 1 case of the test old/go, and no go registry claims a test named old over it.</li>".to_owned(),
    ];
    let want: Vec<&str> = want.iter().map(String::as_str).collect();
    holds("the problems", ps, &want);
    let n = ps.matches("<li>").count();
    assert!(n == 15, "the page lists {n} problems, want 15:\n{ps}");
    // The report doesn't pick a description for evaluate, and shows what
    // it placed.
    holds(
        "evaluate's description",
        &page,
        &["<dt>evaluate/go</dt><dd></dd>"],
    );
    let (_, cases) = matrix_row(&page, "sheet", "sheet/x");
    let m = section(
        &page,
        r#"<section class="matrix" id="corpus-sheet">"#,
        "</section>",
    );
    let tests = groups(r#"<th scope="col"[^>]*>([^<]*)</th>"#, m);
    assert_eq!(
        tests,
        ["input", "calc/go", "evaluate/go", "nope/go", "old/go"],
        "the matrix's header"
    );
    holds("x's old", cases[3], &[r#"class="case s-passed appeared""#]);
    holds("x's nope", cases[2], &[r#"<div class="gap">Waits on"#]);
    assert_eq!(
        row_names(&page, "sheet"),
        [
            "sheet/x",
            "sheet/x/variant/v",
            "sheet/x/perturbation/gone/go",
            "sheet/x/perturbation/t/go"
        ],
        "the matrix's rows"
    );

    // Problems at both revisions are listed at b, then at a.
    let later = module(&[(
        "x",
        "An input.\n-- flaws --\nlater\n-- out/calc/go/outcome --\npassed\n",
    )]);
    c.extend(revisions(&g, &[later]));
    let page = ok(&g, "", &["report", &c[1], &c[2]]);
    let both = section(&page, r#"<section id="problems">"#, "</section>");
    let at_b = format!(r#"<h3>At <span class="rev">{}</span></h3>"#, c[2]);
    let at_a = format!(r#"<h3>At <span class="rev">{}</span></h3>"#, c[1]);
    holds(
        "the problems at both",
        both,
        &[
            r#"<h2>Problems <span class="count">16</span></h2>"#,
            &at_b,
            &at_a,
            "the input states later",
        ],
    );
    let index = |s: &str| both.find(s).map_or(-1, |i| i as i64);
    assert!(
        index(&at_b) <= index(&at_a),
        "the problems at a come before b's:\n{both}"
    );
    assert!(
        index("the input states later") <= index(&at_a),
        "b's problem is listed at a:\n{both}"
    );
}

/// Go: TestPageDiffs. Each file of a changed case that changed shows its
/// line diff, with how many lines it adds and removes: an added file as all
/// added, a removed one as all removed.
#[test]
fn test_page_diffs() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    holds(
        "loop calc's change",
        change(&page, "sheet/loop", "calc"),
        &[concat!(
            r#"<li class="changed"><details><summary><code>error.txt</code> changed <span class="stat"><span class="add">+1</span> <span class="del">-1</span></span></summary>"#,
            "\n",
            r#"<pre class="diff"><span class="del">- A1 -&gt; B1 -&gt; A1: cycle</span><span class="add">&#43; cycle: A1 -&gt; B1 -&gt; A1</span><span class="ctx">    sheet/A1:1: =B1</span><span class="ctx">    sheet/B1:1: =A1</span></pre></details>"#,
            "\n"
        )],
    );
    holds(
        "div calc's change",
        change(&page, "sheet/div", "calc"),
        &[
            concat!(
                r#"<code>error.txt</code> added <span class="stat"><span class="add">+1</span> <span class="del">-0</span></span></summary>"#,
                "\n",
                r#"<pre class="diff"><span class="add">&#43; C1: division by zero</span></pre>"#
            ),
            concat!(
                r#"<code>stdout.txt</code> removed <span class="stat"><span class="add">+0</span> <span class="del">-1</span></span></summary>"#,
                "\n",
                r#"<pre class="diff"><span class="del">- 1,0,#DIV/0!</span></pre>"#
            ),
        ],
    );
}

/// Go: TestPageLargeDiff. A 100,000-line output with six lines changed far
/// apart shows exactly those lines and their context, counted, so the page
/// grows with the change, not with the file. A stretch the diff can't align
/// is left out, marked, and its file shows no counts, which wouldn't count
/// its change.
#[test]
fn test_page_large_diff() {
    let big = |change: &[usize]| {
        let mut b = String::new();
        for i in 0..100_000 {
            if change.contains(&i) {
                let _ = writeln!(b, "line {i}, changed");
                continue;
            }
            let _ = writeln!(b, "line {i}");
        }
        b
    };
    // Ten thousand lines of a and b, in an order no edit script within the
    // diff's budget aligns, and no line either holds once.
    let unaligned = |first: &str, mul: usize, modulus: usize, below: usize| {
        let mut b = format!("{first}\n");
        for i in 0..9998 {
            if i * mul % modulus < below {
                b.push_str("a\n");
            } else {
                b.push_str("b\n");
            }
        }
        b.push_str(&format!("{first} again\n"));
        b
    };
    const HEAD: &str =
        "An input.\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n";
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[
                ("x", &format!("{HEAD}{}", big(&[]))),
                (
                    "y",
                    &format!("{HEAD}{}", unaligned("first of a", 7919, 13, 6)),
                ),
            ]),
            module(&[
                (
                    "x",
                    &format!(
                        "{HEAD}{}",
                        big(&[3, 17_000, 33_333, 50_001, 81_234, 99_990])
                    ),
                ),
                (
                    "y",
                    &format!("{HEAD}{}", unaligned("first of b", 104_729, 17, 8)),
                ),
            ]),
        ],
    );
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let x = change(&page, "sheet/x", "calc");
    holds(
        "x calc's change",
        x,
        &[
            r#"<code>stdout.txt</code> changed <span class="stat"><span class="add">+6</span> <span class="del">-6</span></span>"#,
            r#"<span class="ctx">  line 2</span><span class="del">- line 3</span><span class="add">&#43; line 3, changed</span><span class="ctx">  line 4</span>"#,
        ],
    );
    let n = x.matches(r#"<span class="skip">"#).count();
    assert!(
        n == 5,
        "x calc's diff has {n} skips between its hunks, want 5"
    );
    let y = change(&page, "sheet/y", "calc");
    holds(
        "y calc's change",
        y,
        &[
            r#"<code>stdout.txt</code> changed <span class="stat">partly unaligned</span>"#,
            r#"<pre class="diff"><span class="unaligned">  ... left out: 10000 lines before and 10000 lines after, which the diff can&#39;t align</span></pre>"#,
        ],
    );
    assert!(
        x.len() <= 4 << 10 && y.len() <= 1 << 10 && page.len() <= 24 << 10,
        "the page is {} bytes, x calc's change {} and y calc's {}, want at most 24 KiB, 4 KiB and 1 KiB",
        page.len(),
        x.len(),
        y.len()
    );
}

/// A report of the sheets fixture, as a page or as Markdown, with the
/// commits Go's goldens name in place of this run's. The fixture's
/// registries are this port's, and its manifest Cargo's, so its trees and
/// commits differ from Go's: the goldens' revisions are named by Go's
/// commits, which the page shows whole and in short, and the Markdown in
/// short.
pub(crate) fn normalized(page: &str, a: &str, b: &str) -> String {
    const GO_A: &str = "0998bdde81c0b00670ec3d1147ae5868ef639a56";
    const GO_B: &str = "d09313d32b7193359489d8a9109ac176b8bde79e";
    page.replace(a, GO_A)
        .replace(b, GO_B)
        .replace(&a[..12], &GO_A[..12])
        .replace(&b[..12], &GO_B[..12])
}

/// Go: TestPageGolden. The page of the sheets fixture is the same on every
/// run, and the golden records it, with Go's commits (see [`normalized`]).
#[test]
fn test_page_golden() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    let again = ok(&g, "step09", &["report", &a, &b]);
    assert!(
        again == page,
        "two runs over the same revisions wrote different pages"
    );
    golden("sheets.html", &normalized(&page, &a, &b));
}

/// Go: TestPageEscapes. What an archive holds is escaped on the page, so a
/// </script> in a file, a description or a gap is text, never markup.
#[test]
fn test_page_escapes() {
    const EVIL: &str = "</script><script>alert(1)</script>";
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[(
                "x",
                "An input.\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\nfine\n",
            )]),
            module(&[(
                "x",
                &format!(
                    "An input {EVIL}.\n-- gaps --\ncalc/go Waits on {EVIL}.\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n{EVIL}\n"
                ),
            )]),
        ],
    );
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    lacks("the page", &page, &["<script", "</script"]);
    const ESCAPED: &str = "&lt;/script&gt;&lt;script&gt;alert(1)&lt;/script&gt;";
    let (head, cases) = matrix_row(&page, "sheet", "sheet/x");
    holds("x's row", head, &[&format!("An input {ESCAPED}.")]);
    holds("x's calc", cases[0], &[&format!("Waits on {ESCAPED}.")]);
    holds(
        "x calc's change",
        change(&page, "sheet/x", "calc"),
        &[&format!(r#"<span class="add">&#43; {ESCAPED}</span>"#)],
    );
}

/// An output declaration, by pattern, description and inputs statement.
fn output(pattern: &str, description: &str, inputs: &str) -> Output {
    Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: inputs.to_owned(),
    }
}

/// A classifier, by name and description.
fn classifier(name: &str, description: &str) -> Option<Classifier> {
    Some(Classifier {
        name: name.to_owned(),
        description: description.to_owned(),
    })
}

/// Go: TestPageDescriptions. The page describes each corpus type, test,
/// output declaration, with its statement, classifier, perturbation and
/// flaw, from b, or from a for what b lacks, which it marks; and each
/// archive and hand-written variant only at a, from a.
#[test]
fn test_page_descriptions() {
    let reg = |version: &str| {
        let mut r = module_registry();
        r.flaws.push(flaw(
            "dangling",
            &format!("A reference to nothing, {version}."),
        ));
        r.types = vec![corpus_type(
            "sheet",
            &format!("A sheet, {version}."),
            "example.com/m.Sheet",
            vec![perturbation(
                "looped",
                &format!("Loops, {version}."),
                &["circular"],
                &[],
            )],
        )];
        r.suites[0].description = format!("Runs calc, {version}.");
        r.suites[0].outputs = vec![output(
            "stdout.txt",
            &format!("What calc prints, {version}."),
            INPUTS_ALL,
        )];
        r.suites[1].classifier = classifier("div-zero", &format!("Adds div-zero, {version}."));
        r
    };
    let (mut ra, mut rb) = (reg("at a"), reg("at b"));
    // b drops calc's stdout.txt and evaluate's classifier; a's describe
    // them. calc's classifier is at both, and b's describes it.
    ra.suites[0]
        .outputs
        .push(output("stderr.txt", "What calc warns, at a.", INPUTS_ALL));
    rb.suites[0].outputs = vec![output("stderr.txt", "What calc warns, at b.", INPUTS_FUNC)];
    ra.suites[0].classifier = classifier("slow", "Adds slow, at a.");
    rb.suites[0].classifier = classifier("slow", "Adds slow, at b.");
    rb.suites[1].classifier = None;
    ra.suites.push(Suite {
        outputs: vec![output("old.txt", "What old wrote.", INPUTS_ALL)],
        ..suite("old", "A test only a has.", "sheet")
    });
    ra.types[0].perturbations.push(perturbation(
        "doubled",
        "A perturbation only a has.",
        &[],
        &["dangling"],
    ));
    ra.flaws.push(flaw("retired", "A flaw only a lists."));
    rb.types.push(corpus_type(
        "csv",
        "A CSV, only at b.",
        "example.com/m.CSV",
        Vec::new(),
    ));
    ra.types.push(corpus_type(
        "tsv",
        "A TSV, only at a.",
        "example.com/m.TSV",
        Vec::new(),
    ));

    let kept = |rev: &str| {
        format!(
            "An input both have.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- variant/v/about --\nA variant both have, at {rev}.\n-- variant/v/in/sheet/A1 --\n2\n-- variant/v/out/calc/go/outcome --\npassed\n"
        )
    };
    let mut a = module(&[
        ("kept", &kept("a")),
        (
            "gone",
            concat!(
                "An input only a has.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
                "-- variant/w/about --\nA variant only a has.\n-- variant/w/in/sheet/A1 --\n2\n-- variant/w/out/calc/go/outcome --\npassed\n",
            ),
        ),
    ]);
    a.insert("testdata/hypercase.json".to_owned(), marshal(&ra));
    let mut b = module(&[("kept", &kept("b"))]);
    b.insert("testdata/hypercase.json".to_owned(), marshal(&rb));
    let g = Repo::new();
    let c = revisions(&g, &[a, b]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let only = format!(r#" <span class="badge">only at {}</span>"#, c[0]);
    let d = section(
        &page,
        r#"<section class="corpus" id="describe-sheet">"#,
        "</section>",
    );
    holds(
        "the sheet corpus's descriptions",
        d,
        &[
            "<h3>sheet</h3>\n<p>A sheet, at b.</p>",
            &format!(
                "<dt>calc/go</dt><dd>Runs calc, at b.<ul class=\"outputs\"><li><code>stderr.txt</code>: What calc warns, at b. <span class=\"statement\">Its ranges come from a function.</span></li><li><code>stdout.txt</code>{only}: What calc prints, at a. <span class=\"statement\">It depends on all inputs.</span></li></ul><p class=\"classifier\">Its classifier, <code>slow</code>: Adds slow, at b.</p></dd>"
            ),
            &format!(
                "<dt>evaluate/go</dt><dd>Evaluates.<p class=\"classifier\">Its classifier, <code>div-zero</code>{only}: Adds div-zero, at a.</p></dd>"
            ),
            &format!(
                "<dt>old/go{only}</dt><dd>A test only a has.<ul class=\"outputs\"><li><code>old.txt</code>: What old wrote. <span class=\"statement\">It depends on all inputs.</span></li></ul></dd>"
            ),
            &format!(
                "<dt>doubled/go{only}</dt><dd>A perturbation only a has.<p>Keeps <span class=\"flaw\">dangling</span>.</p></dd>"
            ),
            "<dt>looped/go</dt><dd>Loops, at b.<p>Gives <span class=\"flaw\">circular</span>.</p></dd>",
            r#"<dt><span class="input">sheet/gone</span></dt><dd>An input only a has.</dd>"#,
            r#"<dt><span class="input">sheet/gone/variant/w</span></dt><dd>A variant only a has.</dd>"#,
        ],
    );
    lacks(
        "the sheet corpus's descriptions",
        d,
        &[
            "A sheet, at a.",
            "Runs calc, at a.",
            "What calc warns, at a.",
            "Adds slow, at a.",
            "Loops, at a.",
            "sheet/kept",
        ],
    );
    holds(
        "the csv corpus's description",
        section(
            &page,
            r#"<section class="corpus" id="describe-csv">"#,
            "</section>",
        ),
        &["<h3>csv</h3>\n<p>A CSV, only at b.</p>"],
    );
    holds(
        "the tsv corpus's description",
        section(
            &page,
            r#"<section class="corpus" id="describe-tsv">"#,
            "</section>",
        ),
        &[&format!("<h3>tsv{only}</h3>\n<p>A TSV, only at a.</p>")],
    );
    holds(
        "the flaws' descriptions",
        section(&page, r#"<section class="flaws" id="flaws">"#, "</section>"),
        &[
            "<dt>dangling</dt><dd>A reference to nothing, at b.</dd>",
            &format!("<dt>retired{only}</dt><dd>A flaw only a lists.</dd>"),
        ],
    );
    let (head, _) = matrix_row(&page, "sheet", "sheet/kept/variant/v");
    holds(
        "kept/variant/v's row",
        head,
        &[r#"<div class="desc">A variant both have, at b.</div>"#],
    );
}

/// Go: TestPageDescribeConflict. A test two registries claim at b has no
/// declarations there, and the page takes none of a's for it, whose outputs
/// and classifier b doesn't lack but declares twice: it shows neither
/// description, and none of a's declarations marked only at a.
#[test]
fn test_page_describe_conflict() {
    let mut ra = module_registry();
    ra.suites[0].outputs = vec![output("stdout.txt", "What calc prints, at a.", INPUTS_ALL)];
    ra.suites[0].classifier = classifier("slow", "Adds slow, at a.");
    let other = Registry {
        lang: LANG.go.to_owned(),
        update_var: "M_UPDATE_GOLDEN".to_owned(),
        corpus_root: must_root("."),
        suites: vec![suite(
            "calc",
            "Runs calc, as another package says.",
            "sheet",
        )],
        ..Registry::default()
    };
    const X: &str = "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n";
    let mut a = module(&[("x", X)]);
    a.insert("testdata/hypercase.json".to_owned(), marshal(&ra));
    let mut b = module(&[("x", X)]);
    with_tests(&mut b, "pkg");
    b.insert("pkg/testdata/hypercase.json".to_owned(), marshal(&other));
    let g = Repo::new();
    let c = revisions(&g, &[a, b]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let d = section(
        &page,
        r#"<section class="corpus" id="describe-sheet">"#,
        "</section>",
    );
    holds(
        "the sheet corpus's descriptions",
        d,
        &["<dt>calc/go</dt><dd></dd>"],
    );
    lacks("the sheet corpus's descriptions", d, &["at a.", "only at"]);
    holds(
        "the problems",
        section(&page, r#"<section id="problems">"#, "</section>"),
        &["each claim the test calc/go, and a test is unique per language per corpus root"],
    );
}

/// Go: TestPageProducts. The page shows a change to a file converter's
/// product in the converter's case, with its line diff, and describes the
/// converter's product declarations with its outputs, each as
/// via/<converter>/<lang>/<pattern>. A via/<converter>/<lang>/ section of a
/// test the
/// registries declare over its corpus as no file converter, a suite, is a
/// problem, which the report leaves out. One of a test no registry declares
/// over its corpus, a file converter's over another corpus, may be a file
/// converter's product, as hypercase strip and the root-package check have
/// it, so it is part of that test's case, which here has no outcome file.
#[test]
fn test_page_products() {
    const X: &str = concat!(
        "A CSV.\n-- in/csv/x.csv --\n4\n-- via/import/go/sheet/A1 --\nV\n-- via/calc/go/sheet/A1 --\nV\n",
        "-- out/calc/go/outcome --\npassed\n-- out/import/go/outcome --\npassed\n",
    );
    let mut ra = product_registry();
    ra.converters[0]
        .product_files
        .push(output("notes/*", "A note, only at a.", INPUTS_FUNC));
    let mut a = product_module(&[("x", &X.replace('V', "4"))]);
    a.insert("testdata/hypercase.json".to_owned(), marshal(&ra));
    let mut b = product_module(&[("x", &X.replace('V', "5"))]);
    b.insert(
        "testdata/sheet/y.txtar".to_owned(),
        mapped(
            "A sheet.\n-- in/sheet/A1 --\n1\n-- via/import/go/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
        ),
    );
    let g = Repo::new();
    let c = revisions(&g, &[a, b]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);

    let imp = TestId::new("import", LANG.go);
    holds(
        "x import's change",
        change(&page, "csv/x", "import"),
        &[&format!(
            concat!(
                r#"<li class="changed"><details><summary><code>{}</code> changed <span class="stat"><span class="add">+1</span> <span class="del">-1</span></span></summary>"#,
                "\n",
                r#"<pre class="diff"><span class="del">- 4</span><span class="add">&#43; 5</span></pre></details>"#,
                "\n"
            ),
            InputId::BASE.via(&imp, "sheet/A1")
        )],
    );
    lacks(
        "the changes",
        section(&page, r#"<section id="changes">"#, "</section>"),
        &[r#"<span class="input">csv/x</span> <span class="test">calc/go</span>"#],
    );

    let only = format!(r#" <span class="badge">only at {}</span>"#, c[0]);
    holds(
        "the csv corpus's descriptions",
        section(
            &page,
            r#"<section class="corpus" id="describe-csv">"#,
            "</section>",
        ),
        &[&format!(
            r#"<dt>{imp}</dt><dd>Imports the CSV as a sheet.<ul class="outputs"><li><code>error.txt</code>: Why the importer rejects the CSV. <span class="statement">It depends on all inputs.</span></li><li><code>{notes}</code>{only}: A note, only at a. <span class="statement">Its ranges come from a function.</span></li><li><code>{sheet}</code>: One file per cell, as a sheet&#39;s in/sheet/ holds them. <span class="statement">Its ranges come from a function.</span></li></ul></dd>"#,
            notes = InputId::BASE.via(&imp, "notes/*"),
            sheet = InputId::BASE.via(&imp, "sheet/*"),
        )],
    );

    holds(
        "the problems",
        section(&page, r#"<section id="problems">"#, "</section>"),
        &[
            "<code>testdata/csv/x.txtar, via/calc/go/sheet/A1</code>: the section is a product of calc/go, and no go registry declares a file converter named calc over testdata/csv/, so the report leaves it out, and doesn&#39;t compare its case&#39;s product.</li>",
            "<code>testdata/sheet/y.txtar, via/import/go/</code>: the case has its product and no outcome file. A case exists where its outcome file does, so the report shows no case here.</li>",
        ],
    );
}
