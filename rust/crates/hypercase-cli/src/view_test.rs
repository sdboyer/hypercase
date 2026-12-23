// Ported from github.com/sdboyer/hypercase/cmd/hypercase/view_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// Go's view_test.go tests hypercase view, which the port doesn't have yet
// (catch-up part C8), and, with TestReportSharedGap, the report of a gap
// that a variant/* line marks. This has that test alone.

use hypercase::internal::gittest::Repo;

use crate::fixture_test::SHEETS_LINK;
use crate::main_test::{module, ok};
use crate::strip_test::filtered;

/// A base whose gap under calc a `variant/*` line marks in its
/// hand-written variants: doubled commits the base's failure, and moved
/// another, with no line of its own. Go: sharedNegative.
const SHARED_NEGATIVE: &str = concat!(
    "A1 is a negative number.\n-- in/sheet/A1 --\n=-3\n",
    "-- gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\nvariant/* calc/go A negative number is valid. Waits on sheets#3.\n",
    "-- out/calc/go/failure --\ncalc failed: A1: unexpected \"-\"\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\nfailed\n",
    "-- variant/doubled/about --\nB1 doubles A1.\n-- variant/doubled/in/sheet/B1 --\n=A1*2\n",
    "-- variant/doubled/out/calc/go/failure --\ncalc failed: A1: unexpected \"-\"\n-- variant/doubled/out/calc/go/inputs --\n-- variant/doubled/out/calc/go/outcome --\nfailed\n",
    "-- variant/moved/about --\nThe number is in B1.\n-- variant/moved/in/sheet/B1 --\n=-3\n-- variant/moved/delete --\nsheet/A1\n",
    "-- variant/moved/out/calc/go/failure --\ncalc failed: B1: unexpected \"-\"\n-- variant/moved/out/calc/go/inputs --\n-- variant/moved/out/calc/go/outcome --\nfailed\n",
);

/// The page's text from the first match of `at`, or from its start where
/// none matches, up to `len` bytes, for a message.
fn excerpt<'a>(page: &'a str, at: &str, len: usize) -> &'a str {
    let i = page.find(at).unwrap_or(0);
    let end = page.len().min(i + len);
    // Go slices bytes; this backs off to a character's boundary.
    let end = (i..=end)
        .rev()
        .find(|&e| page.is_char_boundary(e))
        .unwrap_or(i);
    &page[i..end]
}

/// Go: TestReportSharedGap. The report shows a changed case of a
/// hand-written variant that a `variant/*` line of the base's marks as a
/// known gap, by the base's line, in Markdown and on its page, and the
/// gap's closing by the same line when the case passes; and, in Markdown's
/// list of failing cases, a case the line marks whose committed outcome
/// says passed.
#[test]
fn test_report_shared_gap() {
    let g = Repo::new();
    let moved_line = "-- variant/moved/gaps --\ncalc/go A negative number in B1 is valid. Waits on sheets#3.\n-- variant/doubled/about --";
    let without = filtered(
        &SHARED_NEGATIVE.replacen("-- variant/doubled/about --", moved_line, 1),
        "^variant/doubled/",
    );
    g.write(&module(&[("negative", &without)]));
    let a = g.commit("a");
    let marked = SHARED_NEGATIVE.replacen("-- variant/doubled/about --", moved_line, 1);
    g.write(&module(&[("negative", &marked)]));
    let b = g.commit("b");
    let md = ok(&g, "", &["report", "--format", "markdown", &a, &b]);
    let want = format!(
        "- `sheet/negative/variant/doubled` `calc/go`: `failed`, known gap (the base's `variant/*` line): A negative number is valid\\. Waits on [sheets\\#3](<{}>)\\.",
        SHEETS_LINK.replacen("$1", "3", 1)
    );
    assert!(
        md.contains(&want),
        "the Markdown report lacks {want:?}:\n{md}"
    );
    assert!(
        md.matches("(the base's `variant/*` line)").count() == 1,
        "the Markdown report labels other than doubled's case by the base's variant/* line:\n{md}"
    );
    let page = ok(&g, "", &["report", &a, &b]);
    assert!(
        page.contains(r#"<span class="badge">known gap</span> <span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid."#),
        "the report's page doesn't label doubled's known gap by the base's variant/* line:\n{}",
        excerpt(&page, r#"class="gap""#, 400)
    );
    // The matrix labels doubled's case alone: the base's case is marked by
    // its own line, and moved's by moved's.
    const MATRIX_GAP: &str = r#"<div class="gap"><span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid."#;
    assert!(
        page.matches(MATRIX_GAP).count() == 1,
        "the report's matrix labels other than doubled's case by the base's variant/* line, or not doubled's:\n{}",
        excerpt(&page, "<table", page.len())
    );

    // At c, doubled's case passes, so the base's line no longer marks it.
    let passes = filtered(&marked, "^variant/doubled/out/calc/").replacen(
        "-- variant/doubled/in/sheet/B1 --",
        "-- variant/doubled/out/calc/go/inputs --\n-- variant/doubled/out/calc/go/outcome --\npassed\n-- variant/doubled/in/sheet/B1 --",
        1,
    );
    g.write(&module(&[("negative", &passes)]));
    let c = g.commit("c");
    let md = ok(&g, "", &["report", "--format", "markdown", &b, &c]);
    for want in [
        "Known gap closed (the base's `variant/*` line): A negative number is valid\\.",
        "- `sheet/negative/variant/doubled` `calc/go`: the base's `variant/*` line: A negative number is valid\\.",
    ] {
        assert!(
            md.contains(want),
            "the Markdown report lacks {want:?}:\n{md}"
        );
    }
    let page = ok(&g, "", &["report", &b, &c]);
    const CLOSED: &str = r#"<span class="badge">known gap closed</span> <span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid."#;
    assert!(
        page.contains(CLOSED),
        "the report's page doesn't label the closed gap by the base's variant/* line:\n{}",
        excerpt(&page, "known gap closed", 400)
    );

    // At d, doubled's outcome says passed beside the base's failure, so the
    // line marks a case whose test passed, which fails.
    g.write(&module(&[(
        "negative",
        &marked.replacen(
            "-- variant/doubled/out/calc/go/outcome --\nfailed\n",
            "-- variant/doubled/out/calc/go/outcome --\npassed\n",
            1,
        ),
    )]));
    let d = g.commit("d");
    let md = ok(&g, "", &["report", "--format", "markdown", &b, &d]);
    const WANT: &str = "- `sheet/negative/variant/doubled` `calc/go`: `passed`, closed gap (the base's `variant/*` line): A negative number is valid\\.";
    assert!(
        md.contains(WANT),
        "the Markdown report lacks {WANT:?}:\n{md}"
    );
}
