// Ported from github.com/sdboyer/hypercase/cmd/hypercase/page_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{IssueLink, Perturbation, Property, Registry, Type};
use regex::Regex;

use crate::fixture_test::{sheets, strings};
use crate::main_test::{cases, marshal, module, module_registry, ok, revisions};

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

/// The head of a case's row in a corpus's matrix, and its cells, one per
/// column. Go: matrixRow.
#[track_caller]
pub(crate) fn matrix_row<'p>(page: &'p str, corpus: &str, name: &str) -> (&'p str, Vec<&'p str>) {
    let m = section(
        page,
        &format!(r#"<section class="matrix" id="corpus-{corpus}">"#),
        "</section>",
    );
    let row = section(
        m,
        &format!(r#"<th scope="row"><span class="case">{name}</span>"#),
        "</tr>",
    );
    let mut parts = row.split("<td ");
    let head = parts.next().expect("a split's first part");
    (head, parts.collect())
}

/// A cell's entry in the ranked changes. Go: change.
#[track_caller]
pub(crate) fn change<'p>(page: &'p str, name: &str, column: &str) -> &'p str {
    let changes = section(page, r#"<section id="changes">"#, "</section>");
    let start = format!(r#"<span class="case">{name}</span> <span class="col">{column}</span>"#);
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

/// Go: TestPage. Without -text, the report is one HTML page on stdout,
/// which loads nothing.
#[test]
fn test_page() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    assert!(
        page.starts_with("<!doctype html>\n") && page.ends_with("</html>\n"),
        "the page is not one HTML document:\n{page}"
    );
    lacks(
        "the page",
        &page,
        &[
            "<script", "<link", "<img", "<iframe", "<object", "<embed", " src=", "@import", "url(",
        ],
    );
    let re = Regex::new(r#"href="([^"]*)""#).expect("a regexp");
    for m in re.captures_iter(&page) {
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
/// columns, its cases, and each cell's outcome, with the cells that changed
/// marked by how. A case only at a is not in it.
#[test]
fn test_page_matrix() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    let m = section(
        &page,
        r#"<section class="matrix" id="corpus-sheet">"#,
        "</section>",
    );
    let cols = groups(r#"<th scope="col"[^>]*>([^<]*)</th>"#, m);
    let want = ["case", "calc", "evaluate", "format", "parse", "resolve"];
    assert_eq!(cols, want, "the matrix's columns");
    let rows = groups(r#"<th scope="row"><span class="case">([^<]*)</span>"#, m);
    let want = [
        "sheet/div",
        "sheet/loop",
        "sheet/negative",
        "sheet/negative/variant/positive",
        "sheet/ratio",
        "sheet/twice",
        "sheet/twice/variant/cycle",
        "sheet/twice/perturbation/looped",
    ];
    assert_eq!(rows, want, "the matrix's rows");

    let (_, cells) = matrix_row(&page, "sheet", "sheet/loop");
    holds(
        "loop's calc",
        cells[0],
        &[
            r#"class="cell s-passed bytes-changed""#,
            "passed; codes S201",
        ],
    );
    holds(
        "loop's evaluate",
        cells[1],
        &[r#"class="cell s-stopped""#, "stopped resolve"],
    );
    let (_, cells) = matrix_row(&page, "sheet", "sheet/div");
    holds(
        "div's evaluate",
        cells[1],
        &[
            r#"class="cell s-passed outcome-changed""#,
            "passed div-zero",
        ],
    );
    holds("div's format", cells[2], &[r#"class="cell s-empty""#]);
    let (_, cells) = matrix_row(&page, "sheet", "sheet/ratio");
    holds(
        "ratio's parse",
        cells[3],
        &[r#"class="cell s-passed appeared""#],
    );
    let (_, cells) = matrix_row(&page, "sheet", "sheet/twice");
    lacks("twice's calc", cells[0], &["changed", "appeared"]);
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
        "the columns' descriptions",
        dl,
        &["<dt>parse</dt><dd>Parses every cell.<ul class=\"outputs\">"],
    );
}

/// Go: TestPageProperties. Each case's stated properties are shown beside
/// it, in the matrix and in the changes, each with its description. A
/// variant states its own.
#[test]
fn test_page_properties() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    const CIRCULAR: &str = r#"<span class="prop" title="Some cell&#39;s formula refers back to itself, directly or through other cells.">circular</span>"#;
    let (head, _) = matrix_row(&page, "sheet", "sheet/loop");
    holds("loop's row", head, &[CIRCULAR]);
    let (head, _) = matrix_row(&page, "sheet", "sheet/twice/variant/cycle");
    holds("twice/variant/cycle's row", head, &[CIRCULAR]);
    let (head, _) = matrix_row(&page, "sheet", "sheet/twice");
    lacks("twice's row", head, &[r#"class="prop""#]);
    holds(
        "loop calc's change",
        change(&page, "sheet/loop", "calc"),
        &[CIRCULAR],
    );
    lacks(
        "div calc's change",
        change(&page, "sheet/div", "calc"),
        &[r#"class="prop""#],
    );
}

/// A property of the registry, by name and description.
pub(crate) fn property(name: &str, description: &str) -> Property {
    Property {
        name: name.to_owned(),
        description: description.to_owned(),
    }
}

/// A perturbation the registry owns, by name and description, giving and
/// keeping the properties named.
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

/// A corpus type, by its directory, description and Go type, with its
/// perturbations.
pub(crate) fn corpus_type(
    dir: &str,
    description: &str,
    go_type: &str,
    perturbations: Vec<Perturbation>,
) -> Type {
    Type {
        dir: dir.to_owned(),
        description: description.to_owned(),
        go_type: go_type.to_owned(),
        perturbations,
    }
}

/// Go: TestPagePerturbationProperties. A perturbation's variant states what the
/// registries say its perturbation gives, and each property the perturbation
/// keeps that its base states, each marked as given or kept. A base states
/// its own properties and a hand-written variant its own, none of the
/// base's. A perturbation declines a base that states a property it neither
/// gives nor keeps, and the variant's sections left in the archive state
/// nothing.
#[test]
fn test_page_perturbation_properties() {
    const ARCHIVE: &str = concat!(
        "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- properties --\ndangling\n-- out/calc/outcome --\nfailed\n",
        "-- variant/v/about --\nA1 refers to itself instead.\n-- variant/v/in/sheet/A1 --\n=A1\n-- variant/v/properties --\ncircular\n-- variant/v/out/calc/outcome --\nfailed\n",
        "-- perturbation/t/in/sheet/A1 --\n=A1\n-- perturbation/t/in/sheet/B1 --\n=B9\n-- perturbation/t/out/calc/outcome --\nfailed\n",
    );
    const DANGLING: &str = r#"<span class="prop" title="A reference to nothing.">dangling</span>"#;
    const CIRCULAR: &str = r#"<span class="prop" title="A loop.">circular</span>"#;
    const GIVEN: &str = r#"<span class="prop given" title="A loop.">circular <span class="how">given</span></span>"#;
    const KEPT: &str = r#"<span class="prop kept" title="A reference to nothing.">dangling <span class="how">kept</span></span>"#;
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
            reg.properties.extend([
                property("dangling", "A reference to nothing."),
                property("orphan", "A cell nothing refers to."),
            ]);
            reg.types = vec![corpus_type(
                "sheet",
                "A sheet.",
                "example.com/m.Sheet",
                vec![perturbation(
                    "t",
                    "Makes A1 refer to itself.",
                    &["circular"],
                    keeps,
                )],
            )];
            let mut files = module(&[("x", ARCHIVE)]);
            files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
            let g = Repo::new();
            let c = revisions(&g, &[module(&[]), files]);
            let page = ok(&g, "", &["report", &c[0], &c[1]]);
            let (head, _) = matrix_row(&page, "sheet", "sheet/x");
            holds("x's row", head, &[DANGLING]);
            lacks("x's row", head, &["circular"]);
            let (head, _) = matrix_row(&page, "sheet", "sheet/x/variant/v");
            holds("x/variant/v's row", head, &[CIRCULAR]);
            lacks("x/variant/v's row", head, &["dangling"]);
            let (head, _) = matrix_row(&page, "sheet", "sheet/x/perturbation/t");
            holds("x/perturbation/t's row", head, want);
            lacks("x/perturbation/t's row", head, unwants);
            holds(
                "x/perturbation/t calc's change",
                change(&page, "sheet/x/perturbation/t", "calc"),
                want,
            );
        });
        (name.to_owned(), f)
    }));

    // A base that states nothing, and one a perturbation declines, whose
    // variant's sections are left in the archive, or which a gaps line
    // names.
    let mut reg = module_registry();
    reg.properties
        .push(property("dangling", "A reference to nothing."));
    reg.types = vec![corpus_type(
        "sheet",
        "A sheet.",
        "example.com/m.Sheet",
        vec![
            perturbation("looped", "Adds a cycle.", &["circular"], &[]),
            perturbation("kept", "Adds a number.", &[], &["dangling", "circular"]),
        ],
    )];
    let mut files = module(&[
        (
            "plain",
            "A number.\n-- in/sheet/A1 --\n1\n-- out/calc/outcome --\npassed\n-- perturbation/kept/in/sheet/B1 --\n1\n-- perturbation/kept/out/calc/outcome --\npassed\n-- perturbation/looped/in/sheet/A1 --\n=A1\n-- perturbation/looped/out/calc/outcome --\nfailed\n",
        ),
        // looped declines both bases: it neither gives nor keeps dangling.
        (
            "orphan",
            "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- properties --\ndangling\n-- out/calc/outcome --\nfailed\n-- perturbation/looped/out/calc/outcome --\nfailed\n",
        ),
        (
            "gap",
            "A dangling reference.\n-- in/sheet/A1 --\n=B9\n-- properties --\ndangling\n-- gaps --\nperturbation/looped calc Waits on sheets#5.\n-- out/calc/outcome --\nfailed\n",
        ),
    ]);
    files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let (head, _) = matrix_row(&page, "sheet", "sheet/plain/perturbation/looped");
    holds(
        "plain/perturbation/looped's row",
        head,
        &[
            r#"<span class="prop given" title="A loop.">circular <span class="how">given</span></span>"#,
        ],
    );
    let (head, _) = matrix_row(&page, "sheet", "sheet/plain/perturbation/kept");
    lacks("plain/perturbation/kept's row", head, &[r#"class="prop"#]);
    for c in [
        "sheet/orphan/perturbation/looped",
        "sheet/gap/perturbation/looped",
    ] {
        let (head, _) = matrix_row(&page, "sheet", c);
        lacks(&format!("{c}'s row"), head, &[r#"class="prop"#]);
    }
}

/// Go: TestPageGaps. Each gaps line is shown on the cell it marks, linked
/// to its issue, and marks a cell that exists frozen. A base's line marks
/// the base's cell, never a variant's, and a perturbation's line, in its
/// base's gaps, marks the perturbation's variant's cell.
#[test]
fn test_page_gaps() {
    let (g, a, b) = sheets();
    let page = ok(&g, "step09", &["report", &a, &b]);
    let (_, cells) = matrix_row(&page, "sheet", "sheet/negative");
    holds(
        "negative's evaluate",
        cells[1],
        &[
            "frozen",
            r#"<div class="gap">A negative number is valid, and evaluates to itself. Waits on <a href="https://example.com/sheets/issues/3">sheets#3</a>.</div>"#,
        ],
    );
    holds(
        "negative's calc",
        cells[0],
        &[
            r#"class="cell s-empty""#,
            r#"<div class="gap">A negative number is valid. Waits on <a href="https://example.com/sheets/issues/3">sheets#3</a>.</div>"#,
        ],
    );
    lacks("negative's calc", cells[0], &["frozen"]);
    lacks("negative's format", cells[2], &["gap"]);
    let (_, cells) = matrix_row(&page, "sheet", "sheet/negative/variant/positive");
    holds(
        "negative/variant/positive's evaluate",
        cells[1],
        &[r#"class="cell s-passed""#],
    );
    lacks(
        "negative/variant/positive's evaluate",
        cells[1],
        &["frozen", "gap"],
    );

    let (_, cells) = matrix_row(&page, "sheet", "sheet/twice/perturbation/looped");
    holds(
        "twice/perturbation/looped's format",
        cells[2],
        &[
            "frozen",
            r#"Waits on <a href="https://example.com/sheets/issues/7">sheets#7</a>."#,
        ],
    );
    let (_, cells) = matrix_row(&page, "sheet", "sheet/twice");
    lacks("twice's format", cells[2], &["frozen", "gap"]);
    let (_, cells) = matrix_row(&page, "sheet", "sheet/twice/variant/cycle");
    lacks("twice/variant/cycle's format", cells[2], &["frozen", "gap"]);
}

/// Go: TestPageGapWithoutCell. A gaps line is shown on the cell it marks
/// even where the cell, or its case, has no sections.
#[test]
fn test_page_gap_without_cell() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            module(&[(
                "x",
                "A case.\n-- in/sheet/A1 --\n1\n-- gaps --\nperturbation/doubled evaluate Waits on sheets#5.\n-- out/calc/outcome --\npassed\n",
            )]),
        ],
    );
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let (_, cells) = matrix_row(&page, "sheet", "sheet/x/perturbation/doubled");
    holds(
        "x/perturbation/doubled's evaluate",
        cells[1],
        &[
            r#"class="cell s-empty""#,
            r#"Waits on <a href="https://example.com/sheets/issues/5">sheets#5</a>."#,
        ],
    );
    lacks("x/perturbation/doubled's evaluate", cells[1], &["frozen"]);
}

/// Go: TestPageLinks. Text that matches a link pattern, in a gaps line or a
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

/// Go: TestPageTwoTrackers. With a pattern for each of two issue trackers,
/// text naming an issue in either links to it in its own tracker, in gaps
/// lines and descriptions alike, and text that matches neither pattern
/// links nowhere.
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
            "-- gaps --\ncalc Waits on calc-lib#4.\nevaluate Waits on sheets#5, not other#6.\n",
            "-- out/calc/outcome --\npassed\n-- out/evaluate/outcome --\npassed\n",
        ),
    )]);
    files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let (head, cells) = matrix_row(&page, "sheet", "sheet/x");
    holds(
        "x's description",
        head,
        &[
            r#"Waits on <a href="https://example.com/sheets/issues/1">sheets#1</a> and <a href="https://example.com/calc-lib/pull/2">calc-lib#2</a>, and not on other#3."#,
        ],
    );
    holds(
        "x's calc",
        cells[0],
        &[
            r#"<div class="gap">Waits on <a href="https://example.com/calc-lib/pull/4">calc-lib#4</a>.</div>"#,
        ],
    );
    holds(
        "x's evaluate",
        cells[1],
        &[
            r#"<div class="gap">Waits on <a href="https://example.com/sheets/issues/5">sheets#5</a>, not other#6.</div>"#,
        ],
    );
    holds(
        "calc's description",
        &page,
        &[
            r#"<dt>calc</dt><dd>Runs calc, which <a href="https://example.com/calc-lib/pull/2">calc-lib#2</a> changes.</dd>"#,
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
        update_var: "M_UPDATE_GOLDEN".to_owned(),
        corpus_root: ".".to_owned(),
        issue_links: reg.issue_links[1..].to_vec(),
        ..Registry::default()
    };
    let mut files = module(&[(
        "x",
        "Waits on sheets#1 and calc-lib#(2.\n-- in/sheet/A1 --\n1\n-- out/calc/outcome --\npassed\n",
    )]);
    files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
    files.insert("pkg/testdata/hypercase.json".to_owned(), marshal(&other));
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
        "A case.\n-- in/sheet/A1 --\n1\n-- out/calc/outcome --\npassed\n",
    )]);
    files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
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
