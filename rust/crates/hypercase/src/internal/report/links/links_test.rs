// Ported from github.com/sdboyer/hypercase/internal/report/links_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{Segment, Text, new_linker};
use crate::internal::registry::IssueLink;

fn link(pattern: &str, url: &str) -> IssueLink {
    IssueLink {
        pattern: pattern.to_owned(),
        url: url.to_owned(),
    }
}

/// A segment of the text, linked to the URL, or plain where it is empty.
fn seg(text: &str, url: &str) -> Segment {
    Segment {
        text: text.as_bytes().to_vec(),
        url: url.as_bytes().to_vec(),
    }
}

/// Go: TestLinks. Each match links to the URL its template makes. Where
/// matches overlap, the first to start wins, then the longer, then the
/// pattern that sorts first. A match of no text links nothing, and a
/// pattern given twice links once.
#[test]
fn test_links() {
    let (l, bad) = new_linker(&[
        link(r"sheets#(\d+)", "https://example.com/sheets/$1"),
        link(r"#(?P<n>\d+)", "https://example.com/any/${n}"),
        link(r"sheets#\d+", "https://example.com/plain"),
        link(r"sheets#(\d+)", "https://example.com/sheets/$1"),
        link("x*", "https://example.com/empty"),
    ]);
    assert!(bad.is_empty(), "{bad:?}");
    let got = l.text(b"See sheets#3, and #4.");
    let want = Text(vec![
        seg("See ", ""),
        seg("sheets#3", "https://example.com/sheets/3"),
        seg(", and ", ""),
        seg("#4", "https://example.com/any/4"),
        seg(".", ""),
    ]);
    assert_eq!(got, want);
    assert_eq!(
        l.text(b"nothing here"),
        Text(vec![seg("nothing here", "")]),
        "text with no match"
    );
    assert!(l.text(b"").is_empty(), "no text");
    // A pattern that isn't a regular expression is left out, and returned
    // once, however many times it is given; the others still link.
    let (l, bad) = new_linker(&[link("(", "u"), link("(", "v"), link(r"sheets#\d+", "w")]);
    assert!(
        bad.len() == 1 && bad[0].pattern == "(",
        "a pattern that doesn't compile: got {bad:?}"
    );
    assert_eq!(
        l.text(b"sheets#1 ("),
        Text(vec![seg("sheets#1", "w"), seg(" (", "")]),
        "with a bad pattern left out"
    );
}
