// Ported from github.com/sdboyer/hypercase/cmd/hypercase/page_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;

use hypercase::archive::TestId;
use hypercase::internal::brand::ICON_LINK;
use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{Flaw, IssueLink, Perturbation, Registry, Type, TypeName};
use hypercase::toolchain::LANG;
use regex::Regex;

use crate::fixture_test::{sheets, strings};
use crate::main_test::{
    cases, consuming, module, module_registry, must_root, ok, reg_at, revisions, tn, with_tests,
};

/// The part of a page from the first occurrence of `start` to the next
/// occurrence of `end` after it. Go: section.
#[track_caller]
pub(crate) fn section<'p>(page: &'p str, start: &str, end: &str) -> &'p str {
    let Some(i) = page.find(start) else {
        panic!("the page doesn't hold {start:?}");
    };
    let Some(j) = page[i..].find(end) else {
        panic!("the page doesn't hold {end:?} after {start:?}");
    };
    &page[i..i + j]
}

/// The head of an input's row in a corpus's matrix, and its cases, one per
/// test. Go: matrixRow.
#[track_caller]
pub(crate) fn matrix_row<'p>(page: &'p str, corpus: &str, name: &str) -> (&'p str, Vec<&'p str>) {
    let m = section(
        page,
        &format!(r#"<section class="matrix" id="corpus-{corpus}">"#),
        "</section>",
    );
    let row = section(
        m,
        &format!(r#"<th scope="row"><span class="input">{name}</span>"#),
        "</tr>",
    );
    let mut parts = row.split("<td ");
    let head = parts.next().expect("a split's first part");
    (head, parts.collect())
}

/// The entry in the ranked changes of a case of the Go test named `test`.
/// Go: change.
#[track_caller]
pub(crate) fn change<'p>(page: &'p str, name: &str, test: &str) -> &'p str {
    let changes = section(page, r#"<section id="changes">"#, "</section>");
    let start = format!(
        r#"<span class="input">{name}</span> <span class="test">{}</span>"#,
        TestId::new(test, LANG.go)
    );
    let Some(i) = changes.find(&start) else {
        panic!("the changes don't hold {start:?}");
    };
    let mut entry = &changes[i..];
    for end in ["\n<li class=\"change ", "\n<h3"] {
        if let Some(j) = entry.find(end) {
            entry = &entry[..j];
        }
    }
    entry
}

/// Fails the test unless `s` holds each of `want`. Go: holds.
#[track_caller]
pub(crate) fn holds(what: &str, s: &str, want: &[&str]) {
    for w in want {
        assert!(s.contains(w), "{what} doesn't hold {w:?}:\n{s}");
    }
}

/// Fails the test if `s` holds any of `unwanted`. Go: lacks.
#[track_caller]
pub(crate) fn lacks(what: &str, s: &str, unwanted: &[&str]) {
    for w in unwanted {
        assert!(!s.contains(w), "{what} holds {w:?}, and shouldn't:\n{s}");
    }
}

/// The first group of each match of the regular expression `re` in `s`.
/// Go: the loops over regexp.MustCompile(re).FindAllStringSubmatch(s, -1)
/// that collect m[1].
pub(crate) fn groups<'s>(re: &str, s: &'s str) -> Vec<&'s str> {
    Regex::new(re)
        .unwrap_or_else(|err| panic!("{re}: {err}"))
        .captures_iter(s)
        .map(|m| m.get(1).map_or("", |g| g.as_str()))
        .collect()
}

/// Go: TestPage. With no --format, the report is one HTML page on stdout,
/// which loads nothing: its one link is its icon, hypercase's mark as a data
/// URL.
#[test]
fn test_page() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    assert!(
        page.starts_with("<!doctype html>\n") && page.ends_with("</html>\n"),
        "the page is not one HTML document:\n{page}"
    );
    let n = page.matches(ICON_LINK.as_str()).count();
    assert!(n == 1, "the page has its icon link {n} times, want once");
    let rest = page.replacen(ICON_LINK.as_str(), "", 1);
    lacks(
        "the page",
        &rest,
        &[
            "<script", "<link", "<img", "<iframe", "<object", "<embed", " src=", "@import", "url(",
        ],
    );
    let re = Regex::new(r#"href="([^"]*)""#).expect("a regexp");
    for m in re.captures_iter(&rest) {
        assert!(
            m[1].starts_with("https://example.com/sheets/issues/"),
            "the page links to {}, which is no issue",
            &m[1]
        );
    }
    holds(
        "the page",
        &page,
        &[
            &format!("<code>{}</code>", &a[..12]),
            &format!("<code>{}</code>", &b[..12]),
            "<code>step09</code>",
        ],
    );
    // What the page shows is escaped.
    let (head, _) = matrix_row(&page, "sheet", "sheet/ratio");
    holds("ratio's row", head, &["a ratio &lt;1."]);
}

/// Go: TestPageMatrix. The page shows the matrix of each corpus at b: its
/// tests, its inputs, and each case's outcome, with the cases that changed
/// marked by how. An input only at a is not in it.
#[test]
fn test_page_matrix() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    let m = section(
        &page,
        r#"<section class="matrix" id="corpus-sheet">"#,
        "</section>",
    );
    let tests = groups(r#"<th scope="col"[^>]*>([^<]*)</th>"#, m);
    let want = [
        "input",
        "calc/go",
        "evaluate/go",
        "format/go",
        "parse/go",
        "resolve/go",
    ];
    assert_eq!(tests, want, "the matrix's header");
    let rows = groups(r#"<th scope="row"><span class="input">([^<]*)</span>"#, m);
    let want = [
        "sheet/div",
        "sheet/loop",
        "sheet/negative",
        "sheet/negative/variant/positive",
        "sheet/ratio",
        "sheet/twice",
        "sheet/twice/variant/cycle",
        "sheet/twice/perturbation/looped/go",
    ];
    assert_eq!(rows, want, "the matrix's rows");

    let (_, cases) = matrix_row(&page, "sheet", "sheet/loop");
    holds(
        "loop's calc",
        cases[0],
        &[
            r#"class="case s-passed bytes-changed""#,
            "passed; codes S201",
        ],
    );
    holds(
        "loop's evaluate",
        cases[1],
        &[r#"class="case s-stopped""#, "stopped resolve"],
    );
    let (_, cases) = matrix_row(&page, "sheet", "sheet/div");
    holds(
        "div's evaluate",
        cases[1],
        &[
            r#"class="case s-passed outcome-changed""#,
            "passed div-zero",
        ],
    );
    holds("div's format", cases[2], &[r#"class="case s-empty""#]);
    let (_, cases) = matrix_row(&page, "sheet", "sheet/ratio");
    holds(
        "ratio's parse",
        cases[3],
        &[r#"class="case s-passed appeared""#],
    );
    let (_, cases) = matrix_row(&page, "sheet", "sheet/twice");
    lacks("twice's calc", cases[0], &["changed", "appeared"]);
    lacks("the matrix", m, &["sheet/blank"]);
    holds(
        "the matrix",
        m,
        &[r#"<p class="desc">A sheet: one file per cell, under sheet/, named for the cell.</p>"#],
    );

    let dl = section(
        &page,
        r#"<section class="corpus" id="describe-sheet">"#,
        "</section>",
    );
    holds(
        "the tests' descriptions",
        dl,
        &["<dt>parse/go</dt><dd>Parses every cell.<ul class=\"outputs\">"],
    );
}

/// Go: TestPageFlaws. Each input's stated flaws are shown beside it, in the
/// matrix and in the changes, each with its description. A variant states
/// its own.
#[test]
fn test_page_flaws() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    const CIRCULAR: &str = r#"<span class="flaw" title="Some cell&#39;s formula refers back to itself, directly or through other cells.">circular</span>"#;
    let (head, _) = matrix_row(&page, "sheet", "sheet/loop");
    holds("loop's row", head, &[CIRCULAR]);
    let (head, _) = matrix_row(&page, "sheet", "sheet/twice/variant/cycle");
    holds("twice/variant/cycle's row", head, &[CIRCULAR]);
    let (head, _) = matrix_row(&page, "sheet", "sheet/twice");
    lacks("twice's row", head, &[r#"class="flaw""#]);
    holds(
        "loop calc's change",
        change(&page, "sheet/loop", "calc"),
        &[CIRCULAR],
    );
    lacks(
        "div calc's change",
        change(&page, "sheet/div", "calc"),
        &[r#"class="flaw""#],
    );

    // The wrapper of an input's flaws is styled apart from the section that
    // describes the flaws: it shares no class with the section or its list.
    let (head, _) = matrix_row(&page, "sheet", "sheet/loop");
    let wrapper = Regex::new(r#"<span class="([^"]+)"><span class="flaw[ "]"#)
        .expect("a regexp")
        .captures(head);
    let described =
        Regex::new(r#"<section class="([^"]+)" id="[^"]*">\n<h3>Flaws</h3>\n<dl class="([^"]+)">"#)
            .expect("a regexp")
            .captures(&page);
    let (Some(wrapper), Some(described)) = (wrapper, described) else {
        panic!("no wrapper of loop's flaws, or no section describing the flaws");
    };
    let theirs = format!("{} {}", &described[1], &described[2]);
    for c in wrapper[1].split_whitespace() {
        assert!(
            !theirs.split_whitespace().any(|d| d == c),
            "the wrapper of an input's flaws has the class {c}, which the section describing the flaws or its list has too"
        );
    }
}

/// Go: TestPageIDs. Every id on the page is unique, where a corpus's name
/// is one of the words the page uses for its own sections: the corpus flaws
/// beside the corpus sheet, whose input states a flaw, so the page has both
/// the corpus's section and the flaws section.
#[test]
fn test_page_ids() {
    let mut r = module_registry();
    r.types = vec![
        corpus_type(
            "sheet",
            "A sheet.",
            tn("Sheet", "example.com/m.Sheet"),
            Vec::new(),
        ),
        corpus_type(
            "flaws",
            "Flaws, as a corpus.",
            tn("Flaws", "example.com/m.Flaws"),
            Vec::new(),
        ),
    ];
    let r = consuming(r, &tn("Sheet", "example.com/m.Sheet"));
    let rev = |value: &str| {
        let mut m = module(&[(
            "x",
            &format!(
                "An input.\n-- in/sheet/A1 --\n{value}\n-- flaws --\ncircular\n-- out/calc/outcome --\npassed\n"
            ),
        )]);
        m.insert("testdata/hypercase.json".to_owned(), reg_at(".", &r));
        m
    };
    let g = Repo::new();
    let c = revisions(&g, &[rev("1"), rev("2")]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let mut seen = BTreeSet::new();
    for id in groups(r#" id="([^"]*)""#, &page) {
        assert!(
            seen.insert(id),
            "the page has two elements with the id {id}"
        );
    }
    assert!(
        seen.contains("describe-flaws"),
        "the page doesn't describe the corpus flaws, as describe-flaws"
    );
    assert!(
        seen.contains("flaws"),
        "the page has no flaws section, as flaws"
    );
}

/// A flaw of the registry, by name and description.
pub(crate) fn flaw(name: &str, description: &str) -> Flaw {
    Flaw {
        name: name.to_owned(),
        description: description.to_owned(),
    }
}

/// A perturbation the registry owns, by name and description, giving and
/// keeping the flaws named.
pub(crate) fn perturbation(
    name: &str,
    description: &str,
    gives: &[&str],
    keeps: &[&str],
) -> Perturbation {
    Perturbation {
        name: name.to_owned(),
        description: description.to_owned(),
        gives: strings(gives),
        keeps: strings(keeps),
        owned: true,
        ..Perturbation::default()
    }
}

/// A corpus type, by its directory, description and type, with its
/// perturbations.
pub(crate) fn corpus_type(
    dir: &str,
    description: &str,
    r#type: TypeName,
    perturbations: Vec<Perturbation>,
) -> Type {
    Type {
        dir: dir.to_owned(),
        description: description.to_owned(),
        r#type,
        perturbations,
    }
}

/// Go: TestPagePerturbationFlaws. A perturbation's variant states what the
/// registries say its perturbation gives, and each flaw the perturbation
/// keeps that its base states, each marked as given or kept. A base states
/// its own flaws and a hand-written variant its own, none of the base's. A
/// perturbation declines a base that states a flaw it neither gives nor
/// keeps, and the variant's sections left in the archive state nothing.
#[test]
fn test_page_perturbation_flaws() {
    const ARCHIVE: &str = concat!(
        "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- flaws --\ndangling\n-- out/calc/go/outcome --\nfailed\n",
        "-- variant/v/about --\nA1 refers to itself instead.\n-- variant/v/in/sheet/A1 --\n=A1\n-- variant/v/flaws --\ncircular\n-- variant/v/out/calc/go/outcome --\nfailed\n",
        "-- perturbation/t/go/in/sheet/A1 --\n=A1\n-- perturbation/t/go/in/sheet/B1 --\n=B9\n-- perturbation/t/go/out/calc/go/outcome --\nfailed\n",
    );
    const DANGLING: &str = r#"<span class="flaw" title="A reference to nothing.">dangling</span>"#;
    const CIRCULAR: &str = r#"<span class="flaw" title="A loop.">circular</span>"#;
    const GIVEN: &str = r#"<span class="flaw given" title="A loop.">circular <span class="how">given</span></span>"#;
    const KEPT: &str = r#"<span class="flaw kept" title="A reference to nothing.">dangling <span class="how">kept</span></span>"#;
    type Case = (
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
    );
    let table: &[Case] = &[
        ("keeps dangling", &["dangling"], &[GIVEN, KEPT], &[]),
        // With nothing kept, the perturbation declines a base that states
        // dangling, and its variant states nothing.
        ("keeps nothing", &[], &[], &["dangling", "circular"]),
        (
            "keeps what the base doesn't state",
            &["dangling", "orphan"],
            &[GIVEN, KEPT],
            &["orphan"],
        ),
    ];
    cases(table.iter().map(|&(name, keeps, want, unwants)| {
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let mut reg = module_registry();
            reg.flaws.extend([
                flaw("dangling", "A reference to nothing."),
                flaw("orphan", "A cell nothing refers to."),
            ]);
            reg.types = vec![corpus_type(
                "sheet",
                "A sheet.",
                tn("Sheet", "example.com/m.Sheet"),
                vec![perturbation(
                    "t",
                    "Makes A1 refer to itself.",
                    &["circular"],
                    keeps,
                )],
            )];
            let reg = consuming(reg, &tn("Sheet", "example.com/m.Sheet"));
            let mut files = module(&[("x", ARCHIVE)]);
            files.insert("testdata/hypercase.json".to_owned(), reg_at(".", &reg));
            let g = Repo::new();
            let c = revisions(&g, &[module(&[]), files]);
            let page = ok(&g, "", &["report", &c[0], &c[1]]);
            let (head, _) = matrix_row(&page, "sheet", "sheet/x");
            holds("x's row", head, &[DANGLING]);
            lacks("x's row", head, &["circular"]);
            let (head, _) = matrix_row(&page, "sheet", "sheet/x/variant/v");
            holds("x/variant/v's row", head, &[CIRCULAR]);
            lacks("x/variant/v's row", head, &["dangling"]);
            let (head, _) = matrix_row(&page, "sheet", "sheet/x/perturbation/t/go");
            holds("x/perturbation/t's row", head, want);
            lacks("x/perturbation/t's row", head, unwants);
            holds(
                "x/perturbation/t calc's change",
                change(&page, "sheet/x/perturbation/t/go", "calc"),
                want,
            );
        });
        (name.to_owned(), f)
    }));

    // A base that states nothing, and one a perturbation declines, whose
    // variant's sections are left in the archive, or which a gap
    // names.
    let mut reg = module_registry();
    reg.flaws.push(flaw("dangling", "A reference to nothing."));
    reg.types = vec![corpus_type(
        "sheet",
        "A sheet.",
        tn("Sheet", "example.com/m.Sheet"),
        vec![
            perturbation("looped", "Adds a cycle.", &["circular"], &[]),
            perturbation("kept", "Adds a number.", &[], &["dangling", "circular"]),
        ],
    )];
    let reg = consuming(reg, &tn("Sheet", "example.com/m.Sheet"));
    let mut files = module(&[
        (
            "plain",
            "A number.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- perturbation/kept/go/in/sheet/B1 --\n1\n-- perturbation/kept/go/out/calc/go/outcome --\npassed\n-- perturbation/looped/go/in/sheet/A1 --\n=A1\n-- perturbation/looped/go/out/calc/go/outcome --\nfailed\n",
        ),
        // looped declines both bases: it neither gives nor keeps dangling.
        (
            "orphan",
            "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- flaws --\ndangling\n-- out/calc/go/outcome --\nfailed\n-- perturbation/looped/go/out/calc/go/outcome --\nfailed\n",
        ),
        (
            "gap",
            "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- flaws --\ndangling\n-- gaps --\nperturbation/looped/go calc/go Waits on sheets#5.\n-- out/calc/go/outcome --\nfailed\n",
        ),
    ]);
    files.insert("testdata/hypercase.json".to_owned(), reg_at(".", &reg));
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let (head, _) = matrix_row(&page, "sheet", "sheet/plain/perturbation/looped/go");
    holds(
        "plain/perturbation/looped's row",
        head,
        &[
            r#"<span class="flaw given" title="A loop.">circular <span class="how">given</span></span>"#,
        ],
    );
    let (head, _) = matrix_row(&page, "sheet", "sheet/plain/perturbation/kept/go");
    lacks("plain/perturbation/kept's row", head, &[r#"class="flaw"#]);
    for c in [
        "sheet/orphan/perturbation/looped/go",
        "sheet/gap/perturbation/looped/go",
    ] {
        let (head, _) = matrix_row(&page, "sheet", c);
        lacks(&format!("{c}'s row"), head, &[r#"class="flaw"#]);
    }
}

/// Go: TestPageGaps. Each gap is shown on the case it marks, linked to its
/// issue, and marks as a known gap a case the run runs and judges failed,
/// but not one whose test passed, a gap that is closed, which the page
/// marks as one the run fails, as it marks one that panicked. A base's gap
/// marks the base's case, never a variant's, and a perturbation's gap, in
/// its base's gaps, marks the perturbation's variant's case.
#[test]
fn test_page_gaps() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    let (_, cases) = matrix_row(&page, "sheet", "sheet/negative");
    lacks("negative's evaluate", cases[1], &["fails"]);
    holds(
        "negative's evaluate",
        cases[1],
        &[
            "known gap",
            r#"<div class="gap">A negative number is valid, and evaluates to itself. Waits on <a href="https://example.com/sheets/issues/3">sheets#3</a>.</div>"#,
        ],
    );
    holds(
        "negative's calc",
        cases[0],
        &[
            r#"class="case s-empty""#,
            r#"<div class="gap">A negative number is valid. Waits on <a href="https://example.com/sheets/issues/3">sheets#3</a>.</div>"#,
        ],
    );
    lacks("negative's calc", cases[0], &["known gap"]);
    lacks("negative's format", cases[2], &["gap"]);
    let (_, cases) = matrix_row(&page, "sheet", "sheet/negative/variant/positive");
    holds(
        "negative/variant/positive's evaluate",
        cases[1],
        &[r#"class="case s-passed""#],
    );
    lacks(
        "negative/variant/positive's evaluate",
        cases[1],
        &["known gap", "gap", "fails"],
    );
    holds(
        "negative/variant/positive's calc",
        cases[0],
        &[
            r#"class="case s-panicked fails""#,
            r#"<span class="badge fails">fails</span>"#,
        ],
    );

    let (_, cases) = matrix_row(&page, "sheet", "sheet/twice/perturbation/looped/go");
    holds(
        "twice/perturbation/looped's format",
        cases[2],
        &[
            r#"class="case s-passed fails""#,
            r#"<span class="badge fails">fails</span>"#,
            r#"Waits on <a href="https://example.com/sheets/issues/7">sheets#7</a>."#,
        ],
    );
    lacks(
        "twice/perturbation/looped's format",
        cases[2],
        &["known gap"],
    );
    let (_, cases) = matrix_row(&page, "sheet", "sheet/twice");
    lacks("twice's format", cases[2], &["known gap", "gap"]);
    let (_, cases) = matrix_row(&page, "sheet", "sheet/twice/variant/cycle");
    lacks(
        "twice/variant/cycle's format",
        cases[2],
        &["known gap", "gap"],
    );
}

/// Go: TestPageGapWithoutCase. A gap is shown on the case it marks
/// even where the case, or its input, has no sections.
#[test]
fn test_page_gap_without_case() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            module(&[(
                "x",
                "An input.\n-- in/sheet/A1 --\n1\n-- gaps --\nperturbation/doubled/go evaluate/go Waits on sheets#5.\n-- out/calc/go/outcome --\npassed\n",
            )]),
        ],
    );
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let (_, cases) = matrix_row(&page, "sheet", "sheet/x/perturbation/doubled/go");
    holds(
        "x/perturbation/doubled's evaluate",
        cases[1],
        &[
            r#"class="case s-empty""#,
            r#"Waits on <a href="https://example.com/sheets/issues/5">sheets#5</a>."#,
        ],
    );
    lacks(
        "x/perturbation/doubled's evaluate",
        cases[1],
        &["known gap"],
    );
}

/// Go: TestPageLinks. Text that matches a link pattern, in a gap or a
/// description, links to the URL the pattern's template makes, through the
/// patterns the registries record at b.
#[test]
fn test_page_links() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    let (head, _) = matrix_row(&page, "sheet", "sheet/negative");
    holds(
        "negative's description",
        head,
        &[r#"which <a href="https://example.com/sheets/issues/3">sheets#3</a> is about."#],
    );
    holds(
        "calc's description",
        &page,
        &[
            r#"<dd>Runs the calc command on the sheet; see <a href="https://example.com/sheets/issues/12">sheets#12</a>.<ul class="outputs">"#,
            r#"title="Runs the calc command on the sheet; see sheets#12.""#,
        ],
    );
    // a's registries link to another URL.
    lacks("the page", &page, &["old.example.com"]);
    // The report from b to a links through a's.
    let back = ok(&g, "step09", &["report", &b, &a]);
    holds(
        "the page from b to a",
        &back,
        &[r#"<a href="https://old.example.com/3">sheets#3</a>"#],
    );
}

/// An issue link pattern, and the URL it makes.
fn issue_link(pattern: &str, url: &str) -> IssueLink {
    IssueLink {
        pattern: pattern.to_owned(),
        url: url.to_owned(),
    }
}

/// Go: TestPageTwoTrackers. With a pattern for each of two issue trackers, text
/// naming an issue in either links to it in its own tracker, in gaps and
/// descriptions alike, and text that matches neither pattern links nowhere.
#[test]
fn test_page_two_trackers() {
    let mut reg = module_registry();
    reg.issue_links = vec![
        issue_link(r"sheets#(\d+)", "https://example.com/sheets/issues/$1"),
        issue_link(r"calc-lib#(\d+)", "https://example.com/calc-lib/pull/$1"),
    ];
    reg.suites[0].description = "Runs calc, which calc-lib#2 changes.".to_owned();
    let mut files = module(&[(
        "x",
        concat!(
            "Waits on sheets#1 and calc-lib#2, and not on other#3.\n-- in/sheet/A1 --\n1\n",
            "-- gaps --\ncalc/go Waits on calc-lib#4.\nevaluate/go Waits on sheets#5, not other#6.\n",
            "-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\npassed\n",
        ),
    )]);
    files.insert("testdata/hypercase.json".to_owned(), reg_at(".", &reg));
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let (head, cases) = matrix_row(&page, "sheet", "sheet/x");
    holds(
        "x's description",
        head,
        &[
            r#"Waits on <a href="https://example.com/sheets/issues/1">sheets#1</a> and <a href="https://example.com/calc-lib/pull/2">calc-lib#2</a>, and not on other#3."#,
        ],
    );
    holds(
        "x's calc",
        cases[0],
        &[
            r#"<div class="gap">Waits on <a href="https://example.com/calc-lib/pull/4">calc-lib#4</a>.</div>"#,
        ],
    );
    holds(
        "x's evaluate",
        cases[1],
        &[
            r#"<div class="gap">Waits on <a href="https://example.com/sheets/issues/5">sheets#5</a>, not other#6.</div>"#,
        ],
    );
    holds(
        "calc's description",
        &page,
        &[
            r#"<dt>calc/go</dt><dd>Runs calc, which <a href="https://example.com/calc-lib/pull/2">calc-lib#2</a> changes.</dd>"#,
        ],
    );
    let re = Regex::new(r#"<a href="([^"]*)">([^<]*)</a>"#).expect("a regexp");
    for m in re.captures_iter(&page) {
        assert!(
            !m[2].starts_with("other#"),
            "{} links to {}, and matches no pattern",
            &m[2],
            &m[1]
        );
    }
}

/// Go: TestPageBadLink. A link pattern at b that isn't a regular expression
/// is one problem at b, naming every registry that gives it, each once, and
/// links nothing, while the report still links through the patterns that
/// are.
#[test]
fn test_page_bad_link() {
    let mut reg = module_registry();
    reg.issue_links = vec![
        issue_link(r"sheets#(\d+)", "https://example.com/sheets/issues/$1"),
        issue_link(r"calc-lib#(\d+", "https://example.com/calc-lib/pull/$1"),
    ];
    let other = Registry {
        lang: LANG.go.to_owned(),
        update_var: "M_UPDATE_GOLDEN".to_owned(),
        corpus_root: must_root("."),
        issue_links: reg.issue_links[1..].to_vec(),
        ..Registry::default()
    };
    let mut files = module(&[(
        "x",
        "Waits on sheets#1 and calc-lib#(2.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
    )]);
    files.insert("testdata/hypercase.json".to_owned(), reg_at(".", &reg));
    with_tests(&mut files, "pkg");
    files.insert(
        "pkg/testdata/hypercase.json".to_owned(),
        reg_at("pkg", &other),
    );
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let ps = section(&page, r#"<section id="problems">"#, "</section>");
    holds(
        "the problems",
        ps,
        &[
            r#"<h2>Problems <span class="count">1</span></h2>"#,
            &format!(r#"<h3>At <span class="rev">{}</span></h3>"#, c[1]),
            r"<li>testdata/hypercase.json and pkg/testdata/hypercase.json give the issue link pattern &#34;calc-lib#(\\d&#43;&#34;, which is not a regular expression (error parsing regexp: missing closing ): `calc-lib#(\d&#43;`), so the report links no text through it.</li>",
        ],
    );
    let (head, _) = matrix_row(&page, "sheet", "sheet/x");
    holds(
        "x's description",
        head,
        &[
            r#"Waits on <a href="https://example.com/sheets/issues/1">sheets#1</a> and calc-lib#(2."#,
        ],
    );
    let back = ok(&g, "", &["report", &c[1], &c[0]]);
    assert!(
        !back.contains(r#"<section id="problems">"#),
        "the report from b to a lists a problem, and a's registries give no pattern:\n{}",
        section(&back, r#"<section id="problems">"#, "</section>")
    );

    // One registry that gives the pattern twice, with two URLs, is named
    // once, in a problem of its own.
    reg.issue_links.push(issue_link(
        r"calc-lib#(\d+",
        "https://example.com/calc-lib/issues/$1",
    ));
    let mut files = module(&[(
        "x",
        "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
    )]);
    files.insert("testdata/hypercase.json".to_owned(), reg_at(".", &reg));
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let ps = section(&page, r#"<section id="problems">"#, "</section>");
    holds(
        "the problems",
        ps,
        &[
            r#"<h2>Problems <span class="count">1</span></h2>"#,
            r"<li>testdata/hypercase.json gives the issue link pattern &#34;calc-lib#(\\d&#43;&#34;, which is not a regular expression (error parsing regexp: missing closing ): `calc-lib#(\d&#43;`), so the report links no text through it.</li>",
        ],
    );
}
