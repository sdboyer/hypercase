// Ported from github.com/sdboyer/hypercase/internal/diff/diff.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashMap;

use jenny::quote::quote_bytes;

const CONTEXT: usize = 3;
/// Caps how many diff lines a message prints.
const MAX_LINES: usize = 200;
/// Caps how many lines of each side of a stretch the diff can't align a
/// message prints, so that a long stretch's removed lines don't fill a
/// message alone: each side shows its first MAX_UNALIGNED lines and how
/// many more it leaves out. MAX_LINES still caps the whole message, so a
/// stretch that starts late in one is cut there, its notes with it.
const MAX_UNALIGNED: usize = MAX_LINES / 4;
/// Caps the work of one attempt of Myers' algorithm on a stretch of the
/// files. Past it, the stretch is aligned on its unique lines instead.
const MAX_CELLS: isize = 4 << 20;
/// Bounds the edits an attempt within MAX_CELLS can find: step d records
/// 2d+1 cells, so the steps before MAX_STEPS record MAX_STEPS^2, which is
/// MAX_CELLS.
const MAX_STEPS: isize = 2048;
/// The work a whole diff shares. Each stretch of the files it aligns draws
/// on it, and once it is spent, on the stretch's own work, PER_LINE for
/// each of the stretch's lines. A pass for unique lines draws on MAX_WORK
/// alone, so a stretch that spends any of its own work is split no
/// further, the stretches that do share no line, and a diff's work is at
/// most MAX_WORK plus PER_LINE for each line of its files.
const MAX_WORK: isize = 4 * MAX_CELLS;
/// A stretch's own work for each of its lines. It always covers trimming
/// the lines the stretch's two sides start and end with, so the sides of a
/// stretch left unaligned differ in their first lines and in their last.
/// It also covers an attempt of Myers' algorithm on what is between them,
/// when that is a few lines that all differ.
const PER_LINE: isize = 16;

/// A line diff from `a` to `b`. Each line is prefixed `"  "` (in both),
/// `"- "` (only in a) or `"+ "` (only in b), with up to three lines of
/// context around each change and `"  ..."` between hunks. A stretch the
/// diff can't align is shown as removed, then added, each side's first
/// lines and how many more it leaves out. A line holding a carriage return
/// or another control character is quoted, and a last line with no final
/// newline is followed by `\ no final newline`, as is the note for a side
/// that leaves such a line out. It is empty when `a` and `b` are equal.
pub fn lines(a: &[u8], b: &[u8]) -> String {
    let (lines, _) = diff_lines(a, b, false);
    let mut sb = String::new();
    let mut printed = 0;
    let mut i = 0;
    while i < lines.len() {
        let l = &lines[i];
        if printed >= MAX_LINES {
            let rest = lines[i..].iter().filter(|l| l.kind != SKIP).count();
            sb.push_str(&format!("  ... ({} of diff)\n", more(rest)));
            break;
        }
        if l.kind == SKIP {
            sb.push_str("  ...\n");
            i += 1;
            continue;
        }
        if l.unaligned {
            // The side's lines so far, l among them.
            let mut run = 1;
            while i >= run && lines[i - run].unaligned && lines[i - run].kind == l.kind {
                run += 1;
            }
            if run > MAX_UNALIGNED {
                let mut end = i;
                while end < lines.len() && lines[end].unaligned && lines[end].kind == l.kind {
                    end += 1;
                }
                let how = if l.kind == b'+' { "added" } else { "removed" };
                sb.push_str(&format!(
                    "  ... ({} {how}, which the diff can't align)\n",
                    more(end - i)
                ));
                if lines[end - 1].no_newline {
                    sb.push(l.kind as char);
                    sb.push_str(" \\ no final newline\n");
                }
                printed += 1;
                i = end;
                continue;
            }
        }
        sb.push(l.kind as char);
        sb.push(' ');
        sb.push_str(&l.text);
        sb.push('\n');
        if l.no_newline {
            sb.push(l.kind as char);
            sb.push_str(" \\ no final newline\n");
        }
        printed += 1;
        i += 1;
    }
    sb
}

/// How many more lines there are, in words.
fn more(n: usize) -> String {
    if n == 1 {
        return "1 more line".to_owned();
    }
    format!("{n} more lines")
}

/// The [`Line::kind`] of a line that stands for the lines left out between
/// two hunks. Go: Skip.
pub const SKIP: u8 = b'.';

/// The [`Line::kind`] of a line that stands for a stretch of a and one of b
/// that the diff can't align, which it leaves out: [`Line::old`] lines of a
/// and [`Line::new`] lines of b. Go: Unaligned.
pub const UNALIGNED: u8 = b'?';

/// One line of a diff, as [`lines`] shows it, or one that stands for
/// others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// `b' '` for a line in both, `b'-'` for one only in a, `b'+'` for one
    /// only in b, or [`SKIP`] or [`UNALIGNED`].
    pub kind: u8,
    /// The line without its newline, quoted when it holds a carriage
    /// return or another control character: empty for a [`SKIP`] or
    /// [`UNALIGNED`]. A line that isn't UTF-8 and isn't quoted has U+FFFD
    /// in place of each invalid sequence; Go keeps its bytes.
    pub text: String,
    /// The line is its file's last, and has no final newline.
    pub no_newline: bool,
    /// How many lines of a an [`UNALIGNED`] line stands for.
    pub old: usize,
    /// How many lines of b an [`UNALIGNED`] line stands for.
    pub new: usize,
    /// The last of the [`old`](Line::old) lines is a's last line, and has
    /// no final newline.
    pub old_no_newline: bool,
    /// The last of the [`new`](Line::new) lines is b's last line, and has
    /// no final newline.
    pub new_no_newline: bool,
    /// Marks a `-` or `+` line of a stretch the diff can't align, in the
    /// lines [`lines`] shows, which hold no [`UNALIGNED`] line.
    pub(crate) unaligned: bool,
}

/// The line diff from `a` to `b`, with no cap on how many lines, and the
/// work it did to find them: each pair of lines it compared, each line a
/// pass for unique lines looked up, and each entry of the arrays Myers'
/// algorithm keeps, its furthest point on each diagonal and each step's
/// record of them, the cells. A pair Myers' algorithm finds unequal ends
/// that step on that diagonal, so it is counted in the step's cell for the
/// diagonal, not again. Each stretch it can't align is one [`UNALIGNED`]
/// line, so the diff holds only lines it aligned, and its `+` and `-` lines
/// count them exactly. The work is at most a fixed budget plus a fixed
/// amount for each line of a and b. It numbers each distinct line before
/// it compares any, so comparing two lines costs the same whatever their
/// length, and its cost grows with the files' sizes plus that budget, never
/// with the product of their lengths. It returns no lines when `a` and `b`
/// are equal. Go: Diff.
pub fn diff(a: &[u8], b: &[u8]) -> (Vec<Line>, usize) {
    diff_lines(a, b, true)
}

/// The lines of a diff from a to b. With `collapse`, each unaligned stretch
/// is one [`UNALIGNED`] line; without, it is its lines of a removed, then
/// its lines of b added. Go: diff.
fn diff_lines(a: &[u8], b: &[u8], collapse: bool) -> (Vec<Line>, usize) {
    if a == b {
        return (Vec::new(), 0);
    }
    let (x, y, text) = number(&split(a), &split(b));
    let mut w = Budget {
        spent: 0,
        shared: MAX_WORK,
    };
    let mut ops = Vec::new();
    edits(&x, &y, &mut w, &mut ops);

    // Mark which ops to show: every change, and context around it.
    let mut show = vec![false; ops.len()];
    for (i, op) in ops.iter().enumerate() {
        if op.kind != b' ' {
            for s in &mut show[i.saturating_sub(CONTEXT)..=(ops.len() - 1).min(i + CONTEXT)] {
                *s = true;
            }
        }
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut skipped = false;
    for (i, op) in ops.iter().enumerate() {
        if !show[i] {
            skipped = true;
            continue;
        }
        if skipped && !lines.is_empty() {
            lines.push(Line {
                kind: SKIP,
                ..Line::default()
            });
        }
        skipped = false;
        let line = text[op.line];
        let no_newline = !line.ends_with(b"\n");
        if op.unaligned && collapse {
            if lines.last().is_none_or(|l| l.kind != UNALIGNED) || !ops[i - 1].unaligned {
                lines.push(Line {
                    kind: UNALIGNED,
                    ..Line::default()
                });
            }
            let l = lines.last_mut().expect("an unaligned line");
            if op.kind == b'-' {
                l.old += 1;
                l.old_no_newline = no_newline;
            } else {
                l.new += 1;
                l.new_no_newline = no_newline;
            }
            continue;
        }
        lines.push(Line {
            kind: op.kind,
            text: display_bytes(line),
            no_newline,
            unaligned: op.unaligned,
            ..Line::default()
        });
    }
    (lines, w.spent as usize)
}

/// A stretch of lines one side of a diff has and the other doesn't. Go:
/// Run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// `b'-'` for lines only in a, `b'+'` for lines only in b.
    pub kind: u8,
    /// Where the run is in a, as a line from 1. A run of a's lines is a's
    /// lines `a` through `a+n-1`; a run of b's lines comes just before a's
    /// line `a`, which is one past a's last at its end.
    pub a: usize,
    /// Where the run is in b, as a line from 1. A run of b's lines is b's
    /// lines `b` through `b+n-1`; a run of a's lines comes just before b's
    /// line `b`, which is one past b's last at its end.
    pub b: usize,
    /// How many lines the run has.
    pub n: usize,
}

/// The runs of lines a diff from `a` to `b` removes and adds, in the order
/// of the diff: the same edits as [`diff`]'s, with no context and nothing
/// left out, so a stretch the diff can't align is its lines of a removed,
/// then its lines of b added. A page that shows a file marks them on it by
/// their numbers. It returns none when `a` and `b` are equal. Go: Changed.
pub fn changed(a: &[u8], b: &[u8]) -> Vec<Run> {
    if a == b {
        return Vec::new();
    }
    let (x, y, _) = number(&split(a), &split(b));
    let mut ops = Vec::new();
    let mut w = Budget {
        spent: 0,
        shared: MAX_WORK,
    };
    edits(&x, &y, &mut w, &mut ops);
    let mut runs: Vec<Run> = Vec::new();
    // The next line of a and of b.
    let (mut i, mut j) = (1, 1);
    for o in ops {
        match o.kind {
            b'-' => {
                match runs.last_mut() {
                    Some(r) if r.kind == b'-' && r.a + r.n == i => r.n += 1,
                    _ => runs.push(Run {
                        kind: b'-',
                        a: i,
                        b: j,
                        n: 1,
                    }),
                }
                i += 1;
            }
            b'+' => {
                match runs.last_mut() {
                    Some(r) if r.kind == b'+' && r.b + r.n == j => r.n += 1,
                    _ => runs.push(Run {
                        kind: b'+',
                        a: i,
                        b: j,
                        n: 1,
                    }),
                }
                j += 1;
            }
            _ => (i, j) = (i + 1, j + 1),
        }
    }
    runs
}

/// A file's lines as a diff numbers them: each with its newline, but a
/// last line with none, which ends the file. Go: SplitLines, whose lines
/// are strings of the file's bytes.
pub fn split_lines(b: &[u8]) -> Vec<&[u8]> {
    split(b)
}

/// A file's lines, each with its newline, the last without one if the
/// file doesn't end with one. Go: split.
fn split(b: &[u8]) -> Vec<&[u8]> {
    b.split_inclusive(|&c| c == b'\n').collect()
}

/// The lines of a and of b as numbers, one for each distinct line, and the
/// lines by their numbers. It reads each line once, so that comparing two
/// lines after it costs the same whatever their length. Go: number.
fn number<'a>(a: &[&'a [u8]], b: &[&'a [u8]]) -> (Vec<usize>, Vec<usize>, Vec<&'a [u8]>) {
    let mut ids: HashMap<&[u8], usize> = HashMap::new();
    let mut text = Vec::new();
    let mut num = |lines: &[&'a [u8]]| -> Vec<usize> {
        lines
            .iter()
            .map(|&l| {
                *ids.entry(l).or_insert_with(|| {
                    text.push(l);
                    text.len() - 1
                })
            })
            .collect()
    };
    let x = num(a);
    let y = num(b);
    (x, y, text)
}

/// A line as a diff shows it: without its newline, and quoted when it
/// holds a carriage return or another control character, so that the line
/// reads the same wherever it is shown.
pub fn display(line: &str) -> String {
    display_bytes(line.as_bytes())
}

/// Go: Display, of a line's bytes. A control character is ASCII, and no
/// byte of a longer UTF-8 sequence is ASCII, so the bytes are read in
/// place of Go's runes. A line quoted is quoted as Go quotes its bytes; a
/// line that isn't has U+FFFD in place of each invalid sequence, where Go
/// keeps the bytes: a diff is a message's text, which reads invalid UTF-8
/// as U+FFFD.
pub(crate) fn display_bytes(line: &[u8]) -> String {
    let s = line.strip_suffix(b"\n").unwrap_or(line);
    if s.iter().any(|&c| c < b' ' && c != b'\t' || c == 0x7f) {
        return quote_bytes(s);
    }
    String::from_utf8_lossy(s).into_owned()
}

#[derive(Clone, Copy, Debug)]
struct Op {
    /// `b' '`, `b'-'` or `b'+'`.
    kind: u8,
    /// The line's number.
    line: usize,
    /// Marks a `-` or `+` of a stretch the diff couldn't align.
    unaligned: bool,
}

fn op(kind: u8, line: usize) -> Op {
    Op {
        kind,
        line,
        unaligned: false,
    }
}

/// Counts the work of a diff, and holds what is left of MAX_WORK.
#[derive(Debug, Default)]
struct Budget {
    spent: isize,
    shared: isize,
}

impl Budget {
    /// Records n units of work, as charge does, if what is left of MAX_WORK
    /// and `own` hold them, or what is left of MAX_WORK alone when `own` is
    /// `None`, and reports whether they do. When they don't, it records
    /// none.
    fn spend(&mut self, n: isize, own: Option<&mut isize>) -> bool {
        let left = own.as_deref().copied().unwrap_or(0);
        if n > self.shared + left {
            return false;
        }
        self.charge(n, own);
        true
    }

    /// Records n units of work done, drawn from what is left of MAX_WORK,
    /// then, once that is spent, from `own`, what is left of a stretch's
    /// own work.
    fn charge(&mut self, n: isize, own: Option<&mut isize>) {
        let from = n.min(self.shared);
        self.shared -= from;
        if let Some(own) = own {
            *own -= n - from;
        }
        self.spent += n;
    }
}

/// Counts the work of one attempt of Myers' algorithm, and refuses work
/// past its limit.
struct Attempt {
    spent: isize,
    limit: isize,
}

impl Attempt {
    /// Records n units of work, and reports whether the attempt holds them.
    /// When it doesn't, it records none.
    fn spend(&mut self, n: isize) -> bool {
        if self.spent + n > self.limit {
            return false;
        }
        self.spent += n;
        true
    }
}

/// Appends an edit script from x to y to `out`, spending from w and from
/// the stretch's own work, PER_LINE for each of its lines. It trims the
/// lines x and y start and end with, which most diffs are, and aligns what
/// is between them. Its own work always pays for the trim: every comparison
/// but two consumes a line of each side.
fn edits(x: &[usize], y: &[usize], w: &mut Budget, out: &mut Vec<Op>) {
    let mut own = PER_LINE * (x.len() + y.len()) as isize;
    let mut pre = 0;
    while pre < x.len() && pre < y.len() && w.spend(1, Some(&mut own)) && x[pre] == y[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < x.len() - pre
        && suf < y.len() - pre
        && w.spend(1, Some(&mut own))
        && x[x.len() - 1 - suf] == y[y.len() - 1 - suf]
    {
        suf += 1;
    }
    out.extend(x[..pre].iter().map(|&l| op(b' ', l)));
    align(
        &x[pre..x.len() - suf],
        &y[pre..y.len() - suf],
        w,
        &mut own,
        out,
    );
    out.extend(x[x.len() - suf..].iter().map(|&l| op(b' ', l)));
}

/// Appends an edit script from x to y to `out`, spending from w and `own`:
/// a shortest one, when Myers' algorithm finds it within MAX_CELLS.
/// Otherwise it anchors the script on the longest run, in order in both, of
/// lines that x and y each hold once, and aligns each stretch between two
/// anchors as edits does. A stretch with no such line, or whose pass to
/// look for one what is left of MAX_WORK can't pay, is left unaligned: its
/// lines of x removed, then its lines of y added, each marked.
fn align(x: &[usize], y: &[usize], w: &mut Budget, own: &mut isize, out: &mut Vec<Op>) {
    if x.is_empty() || y.is_empty() {
        out.extend(x.iter().map(|&l| op(b'-', l)));
        out.extend(y.iter().map(|&l| op(b'+', l)));
        return;
    }
    if myers(x, y, w, own, out) {
        return;
    }
    let mut anchors = Vec::new();
    if w.spend((x.len() + y.len()) as isize, None) {
        anchors = unique_anchors(x, y);
    }
    if anchors.is_empty() {
        let unaligned = |kind, line| Op {
            kind,
            line,
            unaligned: true,
        };
        out.extend(x.iter().map(|&l| unaligned(b'-', l)));
        out.extend(y.iter().map(|&l| unaligned(b'+', l)));
        return;
    }
    let (mut i, mut j) = (0, 0);
    for (ai, aj) in anchors {
        edits(&x[i..ai], &y[j..aj], w, out);
        out.push(op(b' ', x[ai]));
        (i, j) = (ai + 1, aj + 1);
    }
    edits(&x[i..], &y[j..], w, out);
}

/// The longest run of pairs (i, j), increasing in both, where x\[i\] and
/// y\[j\] are one line that x and y each hold once. It looks up each line
/// of x twice, and each line of y once. Go: uniqueAnchors.
fn unique_anchors(x: &[usize], y: &[usize]) -> Vec<(usize, usize)> {
    #[derive(Default)]
    struct Seen {
        nx: usize,
        ny: usize,
        i: usize,
        j: usize,
    }
    let mut lines: HashMap<usize, Seen> = HashMap::new();
    for (i, &l) in x.iter().enumerate() {
        let s = lines.entry(l).or_default();
        s.nx += 1;
        s.i = i;
    }
    for (j, &l) in y.iter().enumerate() {
        if let Some(s) = lines.get_mut(&l) {
            s.ny += 1;
            s.j = j;
        }
    }
    // In x's order.
    let mut cand = Vec::new();
    for l in x {
        let s = &lines[l];
        if s.nx == 1 && s.ny == 1 {
            cand.push((s.i, s.j));
        }
    }
    // The longest run increasing in j, by patience sorting: tails[k] is the
    // candidate ending the best run of length k+1 found so far.
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; cand.len()];
    for (c, p) in cand.iter().enumerate() {
        let k = tails.partition_point(|&t| cand[t].1 < p.1);
        prev[c] = k.checked_sub(1).map(|k| tails[k]);
        if k == tails.len() {
            tails.push(c);
        } else {
            tails[k] = c;
        }
    }
    let Some(&last) = tails.last() else {
        return Vec::new();
    };
    let mut run = vec![(0, 0); tails.len()];
    let mut c = Some(last);
    for k in (0..tails.len()).rev() {
        let at = c.expect("a run of the tails' length");
        run[k] = cand[at];
        c = prev[at];
    }
    run
}

/// Appends a shortest edit script from x to y to `out`, by Myers' O(ND)
/// algorithm, preferring deletions before insertions, and reports whether
/// it found one within MAX_CELLS of work, which it spends from w and `own`
/// whether or not it does. Step d records the furthest point reached on
/// each diagonal from -d to d, the 2d+1 cells that backtracking reads.
fn myers(x: &[usize], y: &[usize], w: &mut Budget, own: &mut isize, out: &mut Vec<Op>) -> bool {
    let mut at = Attempt {
        spent: 0,
        limit: MAX_CELLS.min(w.shared + *own),
    };
    let found = myers_attempt(x, y, &mut at, out);
    // Go: the deferred charge.
    w.charge(at.spent, Some(own));
    found
}

/// The attempt of [`myers`], which spends from `at`.
fn myers_attempt(x: &[usize], y: &[usize], at: &mut Attempt, out: &mut Vec<Op>) -> bool {
    let (n, m) = (x.len() as isize, y.len() as isize);
    let max_d = (n + m).min(MAX_STEPS);
    let off = max_d;
    if !at.spend(2 * max_d + 2) {
        return false;
    }
    let ix = |k: isize| (off + k) as usize;
    let mut v = vec![0isize; (2 * max_d + 2) as usize];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=max_d {
        if !at.spend(2 * d + 1) {
            return false;
        }
        trace.push(v[ix(-d)..=ix(d)].to_vec());
        let mut k = -d;
        while k <= d {
            let mut i = if k == -d || k != d && v[ix(k - 1)] < v[ix(k + 1)] {
                // Down: an insertion.
                v[ix(k + 1)]
            } else {
                // Right: a deletion.
                v[ix(k - 1)] + 1
            };
            let mut j = i - k;
            while i < n && j < m && x[i as usize] == y[j as usize] {
                if !at.spend(1) {
                    return false;
                }
                i += 1;
                j += 1;
            }
            v[ix(k)] = i;
            if i >= n && j >= m {
                out.extend(backtrack(x, y, &trace, d));
                return true;
            }
            k += 2;
        }
    }
    false
}

/// The edit script that ends at step d, from trace, where trace\[d\] holds
/// the furthest point on diagonal k at trace\[d\]\[k+d\], as the steps
/// before d left it.
fn backtrack(x: &[usize], y: &[usize], trace: &[Vec<isize>], mut d: isize) -> Vec<Op> {
    let mut rev = Vec::new();
    let (mut i, mut j) = (x.len() as isize, y.len() as isize);
    while d > 0 {
        let v = &trace[d as usize];
        let at = |k: isize| v[(k + d) as usize];
        let k = i - j;
        let pk = if k == -d || k != d && at(k - 1) < at(k + 1) {
            k + 1
        } else {
            k - 1
        };
        let pi = at(pk);
        let pj = pi - pk;
        while i > pi && j > pj {
            i -= 1;
            j -= 1;
            rev.push(op(b' ', x[i as usize]));
        }
        if pk == k + 1 {
            rev.push(op(b'+', y[pj as usize]));
        } else {
            rev.push(op(b'-', x[pi as usize]));
        }
        (i, j) = (pi, pj);
        d -= 1;
    }
    while i > 0 && j > 0 {
        i -= 1;
        j -= 1;
        rev.push(op(b' ', x[i as usize]));
    }
    rev.reverse();
    rev
}

#[cfg(test)]
mod diff_test;
