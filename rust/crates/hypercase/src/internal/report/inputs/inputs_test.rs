// Ported from github.com/sdboyer/hypercase/internal/report/inputs_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{ExcerptLine, MAX_RANGE_LINES, excerpt_lines};
use crate::internal::diff;
use crate::internal::revmap::Range;

fn range(start: usize, end: usize) -> Range {
    Range {
        section: b"s".to_vec(),
        start,
        end,
    }
}

/// Go: TestExcerptLinesGenerated. Over pairs of sets of at most two
/// ranges, an excerpt holds each line that a range of either set holds
/// among the range's first MAX_RANGE_LINES, in order, numbered from 1 and
/// quoted as a diff quotes it. One line stands for those left out between
/// two lines apart, and after the last where a range holds lines past its
/// first MAX_RANGE_LINES, and counts those; no other line does. Where marks
/// says to, each line is marked by whose ranges hold it. A range past the
/// section's last line holds none. Each section is tried with and without
/// its final newline.
///
/// The ranges are drawn from the whole section and every run of lines of
/// sections of up to four lines and one line past them, every pair of
/// sets; and from the whole section and runs about MAX_RANGE_LINES long,
/// from starts about it, of a section of three times as many lines, each
/// set paired with no set and with each single range.
#[test]
fn test_excerpt_lines_generated() {
    struct Family {
        sizes: Vec<usize>,
        ranges: Vec<Range>,
        /// Pairs each set with no set and the single ranges alone.
        pair_one: bool,
    }
    let mut small = Family {
        sizes: vec![0, 1, 2, 3, 4],
        ranges: vec![range(0, 0)],
        pair_one: false,
    };
    for start in 1..=5 {
        for end in start..=5 {
            small.ranges.push(range(start, end));
        }
    }
    const M: usize = MAX_RANGE_LINES;
    let mut long = Family {
        sizes: vec![3 * M],
        ranges: vec![range(0, 0)],
        pair_one: true,
    };
    for start in [1, 2, M, 2 * M] {
        for n in [1, M - 1, M, M + 1, 2 * M] {
            let end = start + n - 1;
            if end <= 3 * M + 1 {
                long.ranges.push(range(start, end));
            }
        }
    }
    // Whether a range holds line i of a section of n lines, and whether the
    // excerpt shows it.
    let holds = |r: &Range, i: usize, n: usize| -> (bool, bool) {
        let (mut first, mut last) = (r.start, r.end);
        if first == 0 && last == 0 {
            (first, last) = (1, n);
        }
        let holds = last <= n && first <= i && i <= last;
        (holds, holds && i < first + MAX_RANGE_LINES)
    };
    for f in [small, long] {
        let mut sets: Vec<Vec<&Range>> = vec![Vec::new()];
        for i in 0..f.ranges.len() {
            sets.push(vec![&f.ranges[i]]);
            for j in i + 1..f.ranges.len() {
                sets.push(vec![&f.ranges[i], &f.ranges[j]]);
            }
        }
        let mut others = sets.clone();
        if f.pair_one {
            others = vec![Vec::new()];
            for r in &f.ranges {
                others.push(vec![r]);
            }
        }
        for &n in &f.sizes {
            let mut text: Vec<String> = (1..=n).map(|i| format!("line {i}")).collect();
            if n >= 3 {
                text[2] = "a\x01b".to_owned(); // quoted
            }
            for fin in [true, false] {
                let mut data = text.join("\n");
                if fin && n > 0 {
                    data.push('\n');
                }
                for a in &sets {
                    for (bi, b) in others.iter().enumerate() {
                        for marks in [true, false] {
                            // Go skips a non-nil b without marks: every
                            // set but the first, which is nil.
                            if !marks && bi != 0 {
                                continue;
                            }
                            let mut want = Vec::new();
                            let (mut last, mut cut) = (0, 0);
                            for i in 1..=n {
                                let mut held = [false; 2];
                                let mut shown = false;
                                for (s, set) in [a, b].into_iter().enumerate() {
                                    for r in set {
                                        let (h, sh) = holds(r, i, n);
                                        held[s] = held[s] || h;
                                        shown = shown || sh;
                                    }
                                }
                                if !shown {
                                    if held[0] || held[1] {
                                        cut += 1;
                                    }
                                    continue;
                                }
                                if last > 0 && i > last + 1 {
                                    want.push(ExcerptLine {
                                        cut,
                                        ..ExcerptLine::default()
                                    });
                                }
                                (last, cut) = (i, 0);
                                let mut l = ExcerptLine {
                                    n: i,
                                    text: diff::display(&text[i - 1]),
                                    no_newline: i == n && !fin,
                                    ..ExcerptLine::default()
                                };
                                l.mark = if !marks {
                                    ""
                                } else if held[0] && held[1] {
                                    " "
                                } else if held[0] {
                                    "-"
                                } else {
                                    "+"
                                }
                                .to_owned();
                                want.push(l);
                            }
                            if cut > 0 {
                                want.push(ExcerptLine {
                                    cut,
                                    ..ExcerptLine::default()
                                });
                            }
                            let got = excerpt_lines(data.as_bytes(), [a, b], marks);
                            assert_eq!(
                                got, want,
                                "over {data:?}, with A's ranges {a:?} and B's {b:?}, marks {marks}"
                            );
                        }
                    }
                }
            }
        }
    }
}
