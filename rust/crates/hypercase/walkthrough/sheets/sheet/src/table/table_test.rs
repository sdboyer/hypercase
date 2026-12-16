// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/table_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::{Fs, MapFs};
use jenny::quote::{quote, quote_bytes};

use super::{format_raw_table, replace_crlf, trim_space};
use crate::{eval_cells_fs, eval_table, eval_table_fs, loop_table, loopable_table, parse_table_fs};

/// The text of a table, without the newline it starts with. Go:
/// strings.TrimPrefix of a raw string literal.
fn trim_lead(s: &str) -> &str {
    s.strip_prefix('\n').unwrap_or(s)
}

/// A file system whose sheet/table.txt is `table`. Go: an fstest.MapFS
/// literal of that one file.
fn table_fs(table: &str) -> MapFs {
    [("sheet/table.txt".to_owned(), table.as_bytes().to_vec())]
        .into_iter()
        .collect()
}

fn read(fsys: &dyn Fs, name: &str) -> String {
    let data = fsys
        .read_file(name)
        .unwrap_or_else(|err| panic!("{name}: {err}"));
    String::from_utf8(data).expect("UTF-8")
}

/// Go: TestEvalTable.
#[test]
fn test_eval_table() {
    let input = "
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
";
    let want = trim_lead(
        "
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |
",
    );
    let got = eval_table(input).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(got, want);
}

/// Go: TestParseAndEvalCellsFS.
#[test]
fn test_parse_and_eval_cells_fs() {
    let table = trim_lead(
        "
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | =A1+B1  |         |
",
    );
    let cells = parse_table_fs(&table_fs(table)).unwrap_or_else(|err| panic!("{err}"));
    for (name, want) in [
        ("cells/A1", "4\n"),
        ("cells/B1", "6\n"),
        ("cells/A2", "=A1+B1\n"),
    ] {
        assert_eq!(read(cells.as_ref(), name), want, "{name}");
    }
    let got = eval_cells_fs(cells.as_ref()).unwrap_or_else(|err| panic!("{err}"));
    let want = trim_lead(
        "
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | 10      |         |
",
    );
    assert_eq!(String::from_utf8(got).expect("UTF-8"), want);
}

/// Go: TestLoopTable.
#[test]
fn test_loop_table() {
    let table = trim_lead(
        "
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
",
    );
    let src = table_fs(table);
    let (why, ok) = loopable_table(&src);
    assert!(ok, "LoopableTable declined: {why}");
    let looped = loop_table(&src).unwrap_or_else(|err| panic!("{err}"));
    let want = trim_lead(
        "
  |    A    |    B    |
--+---------+---------+
1 | =A1     | 3       |
2 |         |         |
",
    );
    assert_eq!(read(looped.as_ref(), "sheet/table.txt"), want);
    let (why, ok) = loopable_table(looped.as_ref());
    assert!(
        !ok && why == "A1 already refers to itself",
        "LoopableTable(looped) = ({}, {ok}), want declined",
        quote(&why)
    );
}

/// Go: TestEmptyTableRoundTrip.
#[test]
fn test_empty_table_round_trip() {
    let empty = trim_lead(
        "
  |    A    |    B    |
--+---------+---------+
1 |         |         |
2 |         |         |
",
    );
    let src = table_fs(empty);
    let got = eval_table_fs(&src).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(
        String::from_utf8(got).expect("UTF-8"),
        empty,
        "EvalTableFS(empty)"
    );
    let cells = parse_table_fs(&src).unwrap_or_else(|err| panic!("{err}"));
    let got = eval_cells_fs(cells.as_ref()).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(
        String::from_utf8(got).expect("UTF-8"),
        empty,
        "EvalCellsFS(empty)"
    );
}

/// Go: TestTableErrors.
#[test]
fn test_table_errors() {
    for (name, table) in [
        ("too short", "  | A | B |\n--+---+---+\n"),
        (
            "missing separator",
            "  | A | B |\n1 | 1 | 2 |\n2 |   |   |\n",
        ),
        (
            "duplicate column",
            "  | A | A |\n--+---+---+\n1 | 1 | 2 |\n",
        ),
        (
            "duplicate row",
            "  | A | B |\n--+---+---+\n1 | 1 | 2 |\n1 | 3 | 4 |\n",
        ),
        ("wrong column count", "  | A | B |\n--+---+---+\n1 | 1 |\n"),
    ] {
        assert!(
            eval_table(table).is_err(),
            "EvalTable({name}) succeeded, want error"
        );
    }
    // Trailing whitespace and CRLF are accepted.
    let crlf = "  |    A    |    B    |  \r\n--+---------+---------+\r\n1 | 3       | =A1*2   | \r\n2 |         |         |\r\n";
    let got = eval_table(crlf).unwrap_or_else(|err| panic!("CRLF table failed: {err}"));
    assert!(
        got.contains("1 | 3       | 6       |"),
        "unexpected CRLF output:\n{got}"
    );
}

/// The helpers that stand for Go's strings and fmt give what Go gives,
/// as a Go program printed it: strings.TrimSpace trims Unicode's white
/// space and stops at a byte that isn't part of UTF-8, fmt's width counts
/// such a byte as one rune, and strings.ReplaceAll replaces each CRLF once,
/// left to right. Go has no test of its own of these, which are its
/// standard library's.
#[test]
fn test_go_text() {
    for (s, want) in [
        (&b"\xc2\xa0 x\xe3\x80\x80\t"[..], &b"x"[..]),
        (b"\xff x ", b"\xff x"),
        (b" x \xff", b"x \xff"),
        (b"\xe2\x80\xa8\xe2\x82 ", b"\xe2\x82"),
        (b" \xc2\x85A1\xc2\xa0", b"A1"),
    ] {
        assert_eq!(trim_space(s), want, "TrimSpace({})", quote_bytes(s));
    }
    // Each value, and the seven runes it takes, as Go pads it.
    for (val, padded) in [
        (&b"\xc3\xa9"[..], &b"\xc3\xa9      "[..]),
        (b"\xe2\x82A", b"\xe2\x82A    "),
        (b"\xff", b"\xff      "),
    ] {
        let got = format_raw_table(&[("A1".to_owned(), val.to_vec())].into_iter().collect());
        let line = got
            .split(|&c| c == b'\n')
            .nth(2)
            .expect("the table's row 1");
        assert!(
            line.starts_with(&[b"1 | ", padded, b" |"].concat()),
            "a cell of {}: row 1 is {}",
            quote_bytes(val),
            quote_bytes(line)
        );
    }
    assert_eq!(replace_crlf(b"a\r\r\nb\r\n\r\n"), b"a\r\nb\n\n");
}
