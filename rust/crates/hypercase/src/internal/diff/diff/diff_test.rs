// Ported from github.com/sdboyer/hypercase/internal/diff/diff_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::{
    Budget, Line, MAX_CELLS, MAX_LINES, MAX_UNALIGNED, MAX_WORK, Op, PER_LINE, Run, SKIP,
    UNALIGNED, changed, diff, edits, lines, number, split_lines,
};

/// A line of a diff of the kind and the text.
fn line(kind: u8, text: &str) -> Line {
    Line {
        kind,
        text: text.to_owned(),
        ..Line::default()
    }
}

/// Go: TestLines.
#[test]
fn test_lines() {
    for (name, a, b, want) in [
        ("equal", "a\nb\n", "a\nb\n", ""),
        (
            "changed line",
            "serves: 4\nflour: 200 g\nmilk: 300 ml\negg: 2\n",
            "serves: 4\nflour: 200.0 g\nmilk: 300 ml\negg: 2\n",
            "  serves: 4\n- flour: 200 g\n+ flour: 200.0 g\n  milk: 300 ml\n  egg: 2\n",
        ),
        ("added", "a\n", "a\nb\n", "  a\n+ b\n"),
        ("removed", "a\nb\n", "b\n", "- a\n  b\n"),
        ("from empty", "", "a\n", "+ a\n"),
        ("to empty", "a\n", "", "- a\n"),
        (
            "final newline",
            "a\n",
            "a",
            "- a\n+ a\n+ \\ no final newline\n",
        ),
        ("line ending", "a\n", "a\r\n", "- a\n+ \"a\\r\"\n"),
        (
            "hunks",
            "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n",
            "0\n2\n3\n4\n5\n6\n7\n8\n9\n11\n",
            "- 1\n+ 0\n  2\n  3\n  4\n  ...\n  7\n  8\n  9\n- 10\n+ 11\n",
        ),
        (
            "interleaved",
            "a\nb\nc\n",
            "a\nx\nc\ny\n",
            "  a\n- b\n+ x\n  c\n+ y\n",
        ),
    ] {
        let got = lines(a.as_bytes(), b.as_bytes());
        assert_eq!(got, want, "{name}: got:\n{got}\nwant:\n{want}");
    }
}

/// A line that isn't UTF-8 is quoted as Go quotes its bytes when it holds a
/// control character, and has U+FFFD in place of each invalid sequence
/// when it doesn't. Go keeps the bytes of the second.
#[test]
fn test_lines_not_utf8() {
    assert_eq!(lines(b"a\n", b"\xff\r\n"), "- a\n+ \"\\xff\\r\"\n");
    assert_eq!(lines(b"a\n", b"b\xffc\n"), "- a\n+ b\u{fffd}c\n");
}

/// The edit script is a shortest one, against an LCS computed directly, on
/// inputs small enough to enumerate. Go: TestLinesMinimal.
#[test]
fn test_lines_minimal() {
    let inputs = [
        "", "a", "b", "ab", "ba", "abc", "acb", "bca", "aab", "abab", "cabc", "bbca",
    ];
    for a in inputs {
        for b in inputs {
            let (x, y) = (chars(a), chars(b));
            let (nx, ny, text) = number(&slices(&x), &slices(&y));
            let mut ops = Vec::new();
            edits(
                &nx,
                &ny,
                &mut Budget {
                    spent: 0,
                    shared: MAX_WORK,
                },
                &mut ops,
            );
            let mut changes = 0;
            let (mut got_a, mut got_b) = (Vec::new(), Vec::new());
            for o in &ops {
                match o.kind {
                    b' ' => {
                        got_a.extend_from_slice(text[o.line]);
                        got_b.extend_from_slice(text[o.line]);
                    }
                    b'-' => {
                        got_a.extend_from_slice(text[o.line]);
                        changes += 1;
                    }
                    b'+' => {
                        got_b.extend_from_slice(text[o.line]);
                        changes += 1;
                    }
                    _ => {}
                }
            }
            assert!(
                got_a == x.concat() && got_b == y.concat(),
                "{a:?} -> {b:?}: the script doesn't rebuild both sides: {ops:?}"
            );
            let want = x.len() + y.len() - 2 * lcs(&x, &y);
            assert_eq!(changes, want, "{a:?} -> {b:?}: changes");
        }
    }
}

/// Each char of `s` as a line.
fn chars(s: &str) -> Vec<Vec<u8>> {
    s.chars().map(|r| format!("{r}\n").into_bytes()).collect()
}

fn slices(lines: &[Vec<u8>]) -> Vec<&[u8]> {
    lines.iter().map(Vec::as_slice).collect()
}

fn lcs(x: &[Vec<u8>], y: &[Vec<u8>]) -> usize {
    let mut t = vec![vec![0; y.len() + 1]; x.len() + 1];
    for i in (0..x.len()).rev() {
        for j in (0..y.len()).rev() {
            t[i][j] = if x[i] == y[j] {
                t[i + 1][j + 1] + 1
            } else {
                t[i + 1][j].max(t[i][j + 1])
            };
        }
    }
    t[0][0]
}

/// Go: TestLinesTruncated.
#[test]
fn test_lines_truncated() {
    let (a, b) = ("a\n".repeat(1000), "b\n".repeat(1000));
    let got = lines(a.as_bytes(), b.as_bytes());
    let ls: Vec<&str> = got.strip_suffix('\n').unwrap_or(&got).split('\n').collect();
    assert!(
        ls.len() == MAX_LINES + 1 && ls[ls.len() - 1] == "  ... (1800 more lines of diff)",
        "got {} lines, ending {:?}",
        ls.len(),
        ls[ls.len() - 1]
    );
}

/// diff gives the lines lines shows, uncapped, with each skip between
/// hunks and each missing final newline marked. Go: TestDiff.
#[test]
fn test_diff() {
    let (got, _) = diff(
        b"1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n",
        b"0\n2\n3\n4\n5\n6\n7\n8\n9\n10",
    );
    let want = vec![
        line(b'-', "1"),
        line(b'+', "0"),
        line(b' ', "2"),
        line(b' ', "3"),
        line(b' ', "4"),
        line(SKIP, ""),
        line(b' ', "7"),
        line(b' ', "8"),
        line(b' ', "9"),
        line(b'-', "10"),
        Line {
            no_newline: true,
            ..line(b'+', "10")
        },
    ];
    assert_eq!(got, want);
    let (a, b) = ("a\n".repeat(300), "b\n".repeat(300));
    let (got, _) = diff(a.as_bytes(), b.as_bytes());
    assert_eq!(
        got.len(),
        600,
        "a diff of 600 changed lines has other than every one"
    );
    let (got, work) = diff(b"a\n", b"a\n");
    assert!(
        got.is_empty() && work == 0,
        "equal files: got {got:?}, {work} work"
    );
}

/// n lines, each unique, with the lines at change changed. Go: scattered.
fn scattered(n: usize, change: &[usize]) -> Vec<u8> {
    let mut b = String::new();
    for i in 0..n {
        if change.contains(&i) {
            b += &format!("line {i}, changed\n");
            continue;
        }
        b += &format!("line {i}\n");
    }
    b.into_bytes()
}

/// A diff of two 100,000-line files does work, its cells of Myers' trace
/// included, that grows with their length and the size of the change, far
/// under the 10^10 of a table of every pair: with one line changed in the
/// middle, and with the first and last lines changed, which leave no
/// common prefix or suffix to trim. Go: TestDiffPairs.
#[test]
fn test_diff_pairs() {
    const N: usize = 100_000;
    for change in [&[N / 2][..], &[0, N - 1]] {
        let (got, work) = diff(&scattered(N, &[]), &scattered(N, change));
        assert!(
            work < 1_000_000,
            "changing lines {change:?} did {work} work, want less than 1,000,000"
        );
        let changed: Vec<String> = got
            .iter()
            .filter(|l| l.kind == b'-' || l.kind == b'+')
            .map(|l| format!("{} {}", l.kind as char, l.text))
            .collect();
        let want: Vec<String> = change
            .iter()
            .flat_map(|i| [format!("- line {i}"), format!("+ line {i}, changed")])
            .collect();
        assert_eq!(
            changed, want,
            "changing lines {change:?}: the changed lines"
        );
    }
}

/// How many lines of each kind a diff holds. Go: counts.
fn counts(lines: &[Line]) -> BTreeMap<u8, usize> {
    let mut n = BTreeMap::new();
    for l in lines {
        *n.entry(l.kind).or_default() += 1;
    }
    n
}

fn count(n: &BTreeMap<u8, usize>, kind: u8) -> usize {
    n.get(&kind).copied().unwrap_or(0)
}

/// Edits scattered over a long file come out exactly, so the diff holds
/// the changed lines and their context. Six edits in 100,000 lines are
/// within one attempt of Myers' algorithm, whose work grows with the
/// files' lengths. More edits than an attempt covers are aligned on the
/// lines each file holds once, for one failed attempt's work more. Go:
/// TestDiffAnchors.
#[test]
fn test_diff_anchors() {
    let every = |n: usize, step: usize| -> Vec<usize> { (1..n).step_by(step).collect() };
    let cells = MAX_CELLS as usize;
    for (n, change, most) in [
        (
            100_000,
            vec![3, 17_000, 33_333, 50_001, 81_234, 99_990],
            2 * 100_000,
        ),
        (3000, every(3000, 2), cells + 100 * 3000),
        (100_000, every(100_000, 40), cells + 100 * 100_000),
    ] {
        let (got, work) = diff(&scattered(n, &[]), &scattered(n, &change));
        let c = counts(&got);
        assert!(
            count(&c, b'-') == change.len()
                && count(&c, b'+') == change.len()
                && count(&c, UNALIGNED) == 0,
            "{n} lines, {} changed: the diff holds {} removed, {} added and {} unaligned, want {}, {} and 0",
            change.len(),
            count(&c, b'-'),
            count(&c, b'+'),
            count(&c, UNALIGNED),
            change.len(),
            change.len()
        );
        assert!(
            work <= most,
            "{n} lines, {} changed: the diff did {work} work, want at most {most}",
            change.len()
        );
    }
    // Each changed line is removed, then added, in place.
    let (got, _) = diff(&scattered(10, &[]), &scattered(10, &[4]));
    let want = vec![
        line(b' ', "line 1"),
        line(b' ', "line 2"),
        line(b' ', "line 3"),
        line(b'-', "line 4"),
        line(b'+', "line 4, changed"),
        line(b' ', "line 5"),
        line(b' ', "line 6"),
        line(b' ', "line 7"),
    ];
    assert_eq!(got, want);
}

/// A stretch past Myers' budget with no line that both files hold once is
/// one UNALIGNED line, which counts its lines of each file and holds none
/// of them. lines shows it removed, then added, each side's first lines
/// and how many more it leaves out. Go: TestDiffUnaligned.
#[test]
fn test_diff_unaligned() {
    const N: usize = 10_000;
    let file = |first: &str, mul: usize, modulus: usize, below: usize| -> Vec<u8> {
        let mut b = format!("{first}\n");
        for i in 0..N - 2 {
            b += if i * mul % modulus < below {
                "a\n"
            } else {
                "b\n"
            };
        }
        b += &format!("{first} again\n");
        b.into_bytes()
    };
    let (a, b) = (
        file("first of a", 7919, 13, 6),
        file("first of b", 104_729, 17, 8),
    );
    let (got, _) = diff(&a, &b);
    let want = vec![Line {
        old: N,
        new: N,
        ..line(UNALIGNED, "")
    }];
    assert_eq!(got, want);
    let msg = lines(&a, &b);
    let ls: Vec<&str> = msg.strip_suffix('\n').unwrap_or(&msg).split('\n').collect();
    assert!(
        ls.len() == 2 * MAX_UNALIGNED + 2
            && ls[0] == "- first of a"
            && ls[MAX_UNALIGNED + 1] == "+ first of b"
            && ls[MAX_UNALIGNED]
                == format!(
                    "  ... ({} more lines removed, which the diff can't align)",
                    N - MAX_UNALIGNED
                )
            && ls[2 * MAX_UNALIGNED + 1]
                == format!(
                    "  ... ({} more lines added, which the diff can't align)",
                    N - MAX_UNALIGNED
                ),
        "lines gives:\n{}",
        ls.join("\n")
    );
}

/// A stretch the diff can't align that ends both files, with no final
/// newline, says so of each side: diff's UNALIGNED line, and in lines the
/// note for each side that leaves the last line out. A note that leaves
/// out one line says "line". Go: TestDiffUnalignedEnds.
#[test]
fn test_diff_unaligned_ends() {
    // 51 lines of a and 5,000 of b, which share no line and which no
    // attempt of Myers' algorithm aligns.
    let a = format!("{}a", "a\n".repeat(MAX_UNALIGNED)).into_bytes();
    let b = format!("{}b", "b\n".repeat(4999)).into_bytes();
    let (got, _) = diff(&a, &b);
    let want = vec![Line {
        old: MAX_UNALIGNED + 1,
        new: 5000,
        old_no_newline: true,
        new_no_newline: true,
        ..line(UNALIGNED, "")
    }];
    assert_eq!(got, want);
    let msg = lines(&a, &b);
    let ls: Vec<&str> = msg.strip_suffix('\n').unwrap_or(&msg).split('\n').collect();
    assert!(
        ls.len() == 2 * MAX_UNALIGNED + 4
            && ls[MAX_UNALIGNED] == "  ... (1 more line removed, which the diff can't align)"
            && ls[MAX_UNALIGNED + 1] == r"- \ no final newline"
            && ls[MAX_UNALIGNED + 2] == "+ b"
            && ls[2 * MAX_UNALIGNED + 2]
                == format!(
                    "  ... ({} more lines added, which the diff can't align)",
                    5000 - MAX_UNALIGNED
                )
            && ls[2 * MAX_UNALIGNED + 3] == r"+ \ no final newline",
        "lines gives:\n{}",
        ls.join("\n")
    );
    // One line past the cap is "1 more line".
    let got = lines(
        "a\n".repeat(MAX_LINES / 2).as_bytes(),
        "b\n".repeat(MAX_LINES / 2 + 1).as_bytes(),
    );
    assert!(
        got.ends_with("\n+ b\n  ... (1 more line of diff)\n"),
        "lines of {} changed lines ends:\n{}",
        MAX_LINES + 1,
        &got[got.len().saturating_sub(100)..]
    );
}

/// A file of k marker lines, each after a filler line, where each marker
/// but the last appears again after the next: so the only line two such
/// files each hold once is the last marker, and only with it taken as an
/// anchor does the marker before it stand alone in the stretch before it,
/// and so on down the file, one marker per pass. Go: chain.
fn chain(k: usize, filler: &str, first: &str, last: &str) -> Vec<u8> {
    let mut b = format!("{first}\n");
    for i in 1..=k {
        b += &format!("{filler}\nm{i}\n");
        if i >= 2 {
            b += &format!("m{}\n", i - 1);
        }
    }
    b += &format!("{filler}\n{last}\n");
    b.into_bytes()
}

/// Two files that each pass for unique lines aligns one line of, at its
/// stretch's end, and that no attempt of Myers' algorithm covers, so each
/// pass leaves the next one nearly all of what it had. The whole diff's
/// work, each cell of Myers' trace included, stays within MAX_WORK plus
/// PER_LINE for each line of the files. What is still to align once the
/// work is spent is left unaligned, and lines shows the start of each side
/// of it under its cap. Go: TestDiffChain, which also bounds what the diff
/// allocates, by runtime.MemStats: a counting allocator is unsafe code,
/// which the workspace forbids.
#[test]
fn test_diff_chain() {
    const K: usize = 1500;
    let (a, b) = (
        chain(K, "a", "first of a", "end of a"),
        chain(K, "b", "first of b", "end of b"),
    );
    let na = a.iter().filter(|&&c| c == b'\n').count();
    let nb = b.iter().filter(|&&c| c == b'\n').count();
    let most = MAX_WORK as usize + PER_LINE as usize * (na + nb);
    let (got, work) = diff(&a, &b);
    assert!(
        work <= most,
        "the diff did {work} work, want at most {most}"
    );
    let n = counts(&got);
    let (mut old, mut new) = (0, 0);
    for l in &got {
        if l.kind == UNALIGNED {
            old += l.old;
            new += l.new;
        }
    }
    assert!(
        count(&n, UNALIGNED) == 1
            && count(&n, b' ') + count(&n, b'-') + old == na
            && count(&n, b' ') + count(&n, b'+') + new == nb,
        "the diff holds {n:?}, and leaves {old} lines of a and {new} of b unaligned, want one unaligned stretch and every line of a's {na} and b's {nb}"
    );
    let msg = lines(&a, &b);
    let ls = msg.matches('\n').count();
    assert!(
        msg.starts_with("- first of a\n")
            && ls <= MAX_LINES + 1
            && msg.contains(&format!(
                "\n  ... ({} more lines removed, which the diff can't align)\n+ first of b\n",
                old - MAX_UNALIGNED
            ))
            && msg.contains(&format!(
                "\n  ... ({} more lines added, which the diff can't align)\n",
                new - MAX_UNALIGNED
            )),
        "lines gives {ls} lines:\n{msg}"
    );
}

/// `regions` stretches of `size` lines, which each side writes its own way
/// and each follows a line both sides hold once, then `keys` pairs of a key
/// line and a blank line, with the key at `change` changed. Go: rewritten.
fn rewritten(
    side: &str,
    regions: usize,
    size: usize,
    keys: usize,
    change: Option<usize>,
) -> Vec<u8> {
    let mut b = String::new();
    for r in 0..regions {
        b += &format!("region {r}\n");
        for i in 0..size {
            b += &format!("{side} {r} {i}\n");
        }
    }
    for i in 0..keys {
        if Some(i) == change {
            b += &format!("key {i}, changed\n\n");
            continue;
        }
        b += &format!("key {i}\n\n");
    }
    b.into_bytes()
}

/// Rewritten stretches early in two files, which no attempt of Myers'
/// algorithm covers, spend MAX_WORK long before the diff reaches the rest.
/// The rest is still aligned exactly, on each stretch's own work: the lines
/// both files hold in the same place, and a line changed among them. So
/// the diff holds each rewritten stretch as one UNALIGNED line, and the
/// change as it is, and its work stays within MAX_WORK plus PER_LINE for
/// each line of the files. The keys split what follows the rewritten
/// stretches into 4,000 stretches of a line or two on each side, the last
/// holding the change, and those test that own work. The files hold 10,000
/// or 20,000 lines after the rewritten stretches, which checks only that
/// the budget the diff shares doesn't grow with the files' lengths: both
/// give the same diff. Go: TestDiffSpent.
#[test]
fn test_diff_spent() {
    const REGIONS: usize = 8;
    const SIZE: usize = 1100;
    let mut want = Vec::new();
    for r in 0..REGIONS {
        want.push(line(b' ', &format!("region {r}")));
        want.push(Line {
            old: SIZE,
            new: SIZE,
            ..line(UNALIGNED, "")
        });
    }
    want.extend([
        line(b' ', "key 0"),
        line(b' ', ""),
        line(b' ', "key 1"),
        line(SKIP, ""),
        line(b' ', ""),
        line(b' ', "key 3999"),
        line(b' ', ""),
        line(b'-', "key 4000"),
        line(b'+', "key 4000, changed"),
        line(b' ', ""),
        line(b' ', "key 4001"),
        line(b' ', ""),
    ]);
    for keys in [5000, 10_000] {
        let a = rewritten("a", REGIONS, SIZE, keys, None);
        let b = rewritten("b", REGIONS, SIZE, keys, Some(4000));
        let (got, work) = diff(&a, &b);
        if got != want {
            let n = counts(&got);
            panic!(
                "{keys} keys: the diff has {} lines, {} removed, {} added and {} unaligned, want:\n{want:?}",
                got.len(),
                count(&n, b'-'),
                count(&n, b'+'),
                count(&n, UNALIGNED)
            );
        }
        let most = MAX_WORK as usize + PER_LINE as usize * 2 * (REGIONS * (SIZE + 1) + 2 * keys);
        assert!(
            work <= most,
            "{keys} keys: the diff did {work} work, want at most {most}"
        );
    }
}

/// A short change after a long rewrite, with no line both files hold once
/// between them, is in the rewrite's stretch, and is left unaligned with
/// it, though the diff doesn't spend MAX_WORK. Each side writes 2,200 lines
/// its own way, then 10,000 lines of x, and b changes the 4,001st of those
/// to y. The trim takes the 5,999 lines of x after it. Go:
/// TestDiffRewriteThenChange.
#[test]
fn test_diff_rewrite_then_change() {
    let file = |side: &str, change: Option<usize>| -> Vec<u8> {
        let mut b = String::new();
        for i in 0..2200 {
            b += &format!("{side} {i}\n");
        }
        for i in 0..10_000 {
            b += if Some(i) == change { "y\n" } else { "x\n" };
        }
        b.into_bytes()
    };
    let (got, work) = diff(&file("a", None), &file("b", Some(4000)));
    let want = vec![
        Line {
            old: 2200 + 4001,
            new: 2200 + 4001,
            ..line(UNALIGNED, "")
        },
        line(b' ', "x"),
        line(b' ', "x"),
        line(b' ', "x"),
    ];
    assert_eq!(got, want);
    assert!(
        work < MAX_WORK as usize,
        "the diff did {work} work, want less than MAX_WORK, {MAX_WORK}"
    );
}

/// With MAX_WORK spent, a stretch aligns on its own work. It trims the
/// lines its sides start and end with, a comparison for each and one more
/// where each trim stops, and runs Myers' algorithm on the changed line
/// between them: 6 entries for the furthest point on each diagonal, and 1,
/// 3 and 5 cells for steps 0 to 2. The comparison that fails at step 0 is
/// counted in its cell. Go: TestEditsOwnWork.
#[test]
fn test_edits_own_work() {
    let (a, b) = (chars("abcxdef"), chars("abcydef"));
    let (x, y, text) = number(&slices(&a), &slices(&b));
    let mut w = Budget::default();
    let mut ops = Vec::new();
    edits(&x, &y, &mut w, &mut ops);
    let got: Vec<String> = ops
        .iter()
        .map(|o| {
            let t = text[o.line].strip_suffix(b"\n").unwrap_or(text[o.line]);
            format!("{}{}", o.kind as char, String::from_utf8_lossy(t))
        })
        .collect();
    assert_eq!(got, [" a", " b", " c", "-x", "+y", " d", " e", " f"]);
    assert_eq!(w.spent, 4 + 4 + 6 + 1 + 3 + 5, "the stretch's work");
    let (_, work) = diff(b"a\n", b"b\n");
    assert_eq!(work, 2 + 6 + 1 + 3 + 5, "diff(\"a\\n\", \"b\\n\")'s work");
}

/// A stretch whose attempt of Myers' algorithm spends the rest of MAX_WORK
/// and some of the stretch's own work is split no further, though what is
/// left of its own work would pay a pass for unique lines, and its sides
/// hold such a line every 100 lines. So every line is left unaligned, and
/// the work is at most what was left of MAX_WORK plus PER_LINE for each
/// line. The test gives the budget itself, so it doesn't depend on
/// MAX_WORK. Go: TestEditsSplitNoFurther.
#[test]
fn test_edits_split_no_further() {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for i in 0..3000 {
        if i % 100 == 50 {
            let both = format!("both {i}\n").into_bytes();
            a.push(both.clone());
            b.push(both);
        }
        a.push(format!("a {i}\n").into_bytes());
        b.push(format!("b {i}\n").into_bytes());
    }
    let (x, y, _) = number(&slices(&a), &slices(&b));
    let lines = (x.len() + y.len()) as isize;
    const SHARED: isize = MAX_CELLS - 10_000;
    let mut w = Budget {
        spent: 0,
        shared: SHARED,
    };
    let mut ops: Vec<Op> = Vec::new();
    edits(&x, &y, &mut w, &mut ops);
    let unaligned = ops.iter().filter(|o| o.unaligned).count() as isize;
    assert!(
        ops.len() as isize == lines && unaligned == lines,
        "the script has {} ops, {unaligned} of them unaligned, want {lines}, all unaligned",
        ops.len()
    );
    let most = SHARED + PER_LINE * lines;
    assert!(
        w.spent <= most,
        "the stretch did {} work, want at most {most}",
        w.spent
    );
    let own = w.spent - SHARED;
    assert!(
        w.shared == 0 && own > 0 && PER_LINE * lines - own >= lines,
        "the stretch did {} work, {own} of it its own, and left {} of MAX_WORK, want all of MAX_WORK spent and some of its own work, with at least {lines} of it left",
        w.spent,
        w.shared
    );
}

/// A run of the kind, at the lines of a and of b, of n lines.
fn run(kind: u8, a: usize, b: usize, n: usize) -> Run {
    Run { kind, a, b, n }
}

/// Go: TestChanged. The runs a diff removes and adds number each side's
/// lines from 1, each placed before the other side's line it comes before;
/// the lines each side keeps are the same, in order, and each run sits
/// where as many kept lines come before it on both sides.
#[test]
fn test_changed() {
    for (a, b, want) in [
        ("x\n", "x\n", vec![]),
        ("", "x\ny\n", vec![run(b'+', 1, 1, 2)]),
        ("x\ny\n", "", vec![run(b'-', 1, 1, 2)]),
        (
            "a\nb\nc\n",
            "a\nB\nc\n",
            vec![run(b'-', 2, 2, 1), run(b'+', 3, 2, 1)],
        ),
        (
            "a\nc\n",
            "a\nb\nc\nd\n",
            vec![run(b'+', 2, 2, 1), run(b'+', 3, 4, 1)],
        ),
        (
            "a\nb\nc\nd\n",
            "b\nd\n",
            vec![run(b'-', 1, 1, 1), run(b'-', 3, 2, 1)],
        ),
        (
            "a\nb",
            "a\nb\n",
            vec![run(b'-', 2, 2, 1), run(b'+', 3, 2, 1)],
        ),
    ] {
        let got = changed(a.as_bytes(), b.as_bytes());
        assert_eq!(got, want, "changed({a:?}, {b:?})");
        check_runs(a, b, &got);
    }
    // A long diff, with a stretch the diff can't align, is still one.
    let (mut a, mut b) = (String::new(), String::new());
    for i in 0..3000 {
        a += &format!("line {i}\n");
        b += &format!("line {}\n", (i * 7919) % 3001);
    }
    check_runs(&a, &b, &changed(a.as_bytes(), b.as_bytes()));
}

/// Fails the test unless the runs from a to b keep the same lines of each,
/// in order, and each sits after as many of them on both sides. Go:
/// checkRuns.
fn check_runs(a: &str, b: &str, runs: &[Run]) {
    let short = |s: &str| s.chars().take(40).collect::<String>();
    let gone = |lines: Vec<&[u8]>, kind: u8, at: fn(&Run) -> usize| -> Vec<Vec<u8>> {
        let mut drop = std::collections::BTreeSet::new();
        for r in runs.iter().filter(|r| r.kind == kind) {
            drop.extend(at(r)..at(r) + r.n);
        }
        lines
            .iter()
            .enumerate()
            .filter(|(i, _)| !drop.contains(&(i + 1)))
            .map(|(_, l)| l.to_vec())
            .collect()
    };
    let ka = gone(split_lines(a.as_bytes()), b'-', |r| r.a);
    let kb = gone(split_lines(b.as_bytes()), b'+', |r| r.b);
    assert!(
        ka == kb,
        "changed({:?}, {:?}): the lines a keeps differ from those b keeps",
        short(a),
        short(b)
    );
    // A side's kept lines before its line n.
    let kept_before = |kind: u8, n: usize, at: fn(&Run) -> usize| -> usize {
        let mut k = n - 1;
        for r in runs.iter().filter(|r| r.kind == kind && at(r) < n) {
            k -= r.n.min(n - at(r));
        }
        k
    };
    for r in runs {
        assert_eq!(
            kept_before(b'-', r.a, |r| r.a),
            kept_before(b'+', r.b, |r| r.b),
            "changed({:?}, {:?}): the run {r:?} sits after unlike lines",
            short(a),
            short(b)
        );
    }
}
