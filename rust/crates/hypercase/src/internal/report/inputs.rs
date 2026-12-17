// Ported from github.com/sdboyer/hypercase/internal/report/inputs.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use super::FileChange;
use super::html::lines;
use super::load::{ArchiveKey, CaseAt, CaseKey, InputKey, Kind, Snapshot, case_map_of, cut};
use crate::archive::{self, IN, InputKind, VIA};
use crate::internal::{diff, registry, revmap};

#[cfg(test)]
mod inputs_test;

/// The lines of one range the page shows: its first MAX_RANGE_LINES, then a
/// line that says how many more it leaves out. Go: MaxRangeLines.
pub const MAX_RANGE_LINES: usize = 20;

/// The input lines the page shows beside one changed file, over all its
/// sections and both revisions: past them, a note says how many more lines
/// its ranges hold, of how many sections. Go: MaxFileLines.
pub const MAX_FILE_LINES: usize = 4 * MAX_RANGE_LINES;

/// The input lines a changed file comes from, as its revisions' reverse
/// maps give them: B's map of a file at B, A's of a file only at A, and both
/// where both revisions map the file, differently.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inputs {
    /// What the shown maps state, A's then B's, each `None` where the page
    /// shows none of that revision's.
    pub maps: [Option<Map>; 2],
    /// The lines the shown maps' ranges point at, by section, and a
    /// section's at A before its at B where the two are apart, up to
    /// [`MAX_FILE_LINES`] of them.
    pub excerpts: Vec<Excerpt>,
    /// What [`MAX_FILE_LINES`] leaves out, or `None`.
    pub cut: Option<Cut>,
}

/// What [`MAX_FILE_LINES`] leaves out of a file's input lines: how many
/// lines its ranges hold past them, of how many sections, and the diffs of
/// how many of those sections that changed, which no file of the change
/// shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cut {
    pub lines: usize,
    pub sections: usize,
    pub diffs: usize,
    /// The sections left out whose diffs the file would show, from which
    /// the count of diffs is made. Go: the unexported diffs.
    pub(crate) diff_sections: Vec<String>,
}

/// What one revision's reverse map of a changed file states.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map {
    /// The revision's name.
    pub at: String,
    /// The file depends on all of its case's inputs.
    pub all: bool,
    /// The file comes from some ranges. A file with neither `all` nor
    /// `ranges` comes from no input lines.
    pub ranges: bool,
    /// Why the map may not be what the case's run gives, or empty.
    pub note: String,
}

/// Lines of one archive section that a changed file's ranges point at: at
/// one revision, or at both where both shown maps name the section, its
/// bytes are the same at each, and so is its note.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Excerpt {
    pub section: String,
    /// The names of the revisions whose ranges point here.
    pub at: Vec<String>,
    /// The lines the ranges hold, in order, each numbered as the section
    /// numbers it at its revision, with a line that stands for those left
    /// out between two lines apart.
    pub lines: Vec<ExcerptLine>,
    /// The section's line diff from A to B, as a changed file's is, where
    /// both revisions hold the section with other bytes. Only the section's
    /// last excerpt has it, and only the first file of a change that shows
    /// the section.
    pub diff: Vec<diff::Line>,
    pub added: usize,
    pub removed: usize,
    pub unaligned: bool,
    /// The path of the file of the change that shows the section's diff,
    /// where an earlier file does, or empty.
    pub diff_at: String,
    /// Why the lines may not be the ones the case read, or empty.
    pub note: String,
}

/// One line of an excerpt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExcerptLine {
    /// The line's number, counted from 1, or 0 for a line that stands for
    /// those left out between two others, or after the last.
    pub n: usize,
    /// In a line that stands for others, how many of them a range holds
    /// past its first [`MAX_RANGE_LINES`].
    pub cut: usize,
    /// The line as a diff shows it.
    pub text: String,
    /// The line is its section's last, and has no final newline.
    pub no_newline: bool,
    /// Whose ranges hold the line in an excerpt at both revisions: `-` for
    /// A's alone, `+` for B's alone, and a space for both. It is empty in
    /// an excerpt at one revision.
    pub mark: String,
}

/// The input lines a changed file of a case comes from, or `None` where the
/// page shows none: where no revision it shows maps the file, or each range
/// it maps names lines the archive doesn't have, which the problems list.
/// `at` says whether the file is at A and at B, and `cases` are the case at
/// each, `None` where it isn't. Go: inputsOf.
pub(super) fn inputs_of(
    snaps: [&Snapshot; 2],
    cases: [Option<&CaseAt>; 2],
    k: &CaseKey,
    fc: &FileChange,
    at: [bool; 2],
) -> Option<Inputs> {
    let shown = [!at[1] || !fc.ranges.is_empty(), at[1]];
    let mut inp = Inputs::default();
    let mut ranges: [BTreeMap<&[u8], Vec<&revmap::Range>>; 2] = Default::default(); // by section
    for i in 0..2 {
        let m = if shown[i] {
            case_map_of(cases[i], &fc.path)
        } else {
            None
        };
        let Some(m) = m else {
            continue;
        };
        let c = cases[i].expect("a case that maps the file");
        inp.maps[i] = Some(Map {
            at: snaps[i].rev.name.clone(),
            all: m.all,
            ranges: !m.ranges.is_empty(),
            note: snaps[i].kept(k, c),
        });
        for r in &m.ranges {
            ranges[i].entry(&r.section).or_default().push(r);
        }
    }
    if inp.maps.iter().all(Option::is_none) {
        return None;
    }
    let ak = ArchiveKey {
        corpus: k.c.corpus.clone(),
        archive: k.c.archive.clone(),
    };
    let mut sections: BTreeSet<&[u8]> = BTreeSet::new();
    for r in &ranges {
        sections.extend(r.keys());
    }
    for sec in sections {
        let mut data: [&[u8]; 2] = [b"", b""];
        let mut has = [false; 2];
        let mut notes = [String::new(), String::new()];
        let held: [Option<&Vec<&revmap::Range>>; 2] = [ranges[0].get(sec), ranges[1].get(sec)];
        for i in 0..2 {
            if let Some(d) = snaps[i].sections.get(&ak).and_then(|s| s.get(sec)) {
                data[i] = d;
                has[i] = true;
            }
            if held[i].is_some() {
                notes[i] = snaps[i].note(&k.c, sec);
            }
        }
        let start = inp.excerpts.len();
        let mut add = |e: Excerpt| {
            if !e.lines.is_empty() {
                inp.excerpts.push(e);
            }
        };
        // A section a revision holds is named by an archive's section
        // name, which is UTF-8.
        let name = || String::from_utf8(sec.to_vec()).expect("an archive's section name is UTF-8");
        if let (Some(ra), Some(rb)) = (held[0], held[1])
            && has[0]
            && has[1]
            && data[0] == data[1]
            && notes[0] == notes[1]
        {
            add(Excerpt {
                section: name(),
                at: vec![snaps[0].rev.name.clone(), snaps[1].rev.name.clone()],
                lines: excerpt_lines(data[0], [ra, rb], true),
                note: notes[0].clone(),
                ..Excerpt::default()
            });
        } else {
            for i in 0..2 {
                let Some(r) = held[i] else {
                    continue;
                };
                if !has[i] {
                    continue;
                }
                let none = Vec::new();
                let mut both = [&none, &none];
                both[i] = r;
                add(Excerpt {
                    section: name(),
                    at: vec![snaps[i].rev.name.clone()],
                    lines: excerpt_lines(data[i], both, false),
                    note: notes[i].clone(),
                    ..Excerpt::default()
                });
            }
        }
        if inp.excerpts.len() > start && has[0] && has[1] && data[0] != data[1] {
            let e = inp.excerpts.last_mut().expect("an excerpt added");
            (e.diff, e.added, e.removed, e.unaligned) = line_diff(data[0], data[1]);
        }
    }
    if inp.excerpts.is_empty()
        && !inp
            .maps
            .iter()
            .any(|m| m.as_ref().is_some_and(|m| !m.ranges || !m.note.is_empty()))
    {
        return None;
    }
    inp.cap_lines();
    Some(inp)
}

impl Inputs {
    /// Cuts the excerpts after their first [`MAX_FILE_LINES`] lines, and
    /// records what that leaves out. Go: Inputs.capLines.
    fn cap_lines(&mut self) {
        let mut shown = 0;
        for i in 0..self.excerpts.len() {
            for j in 0..self.excerpts[i].lines.len() {
                if self.excerpts[i].lines[j].n == 0 {
                    continue;
                }
                if shown < MAX_FILE_LINES {
                    shown += 1;
                    continue;
                }
                let mut c = Cut::default();
                let mut sections = BTreeSet::new();
                let mut leave = |c: &mut Cut, e: &Excerpt, lines: &[ExcerptLine]| {
                    for l in lines {
                        if l.n > 0 {
                            c.lines += 1;
                        }
                        c.lines += l.cut;
                    }
                    sections.insert(e.section.clone());
                };
                let e = &mut self.excerpts[i];
                leave(&mut c, e, &e.lines[j..]);
                e.lines.truncate(j);
                if let Some(last) = e.lines.last()
                    && last.n == 0
                {
                    c.lines += last.cut;
                    e.lines.pop();
                }
                let mut kept = i + 1;
                if e.lines.is_empty() {
                    // The excerpt's first line is past the cap.
                    kept = i;
                    if !e.diff.is_empty() {
                        c.diff_sections.push(e.section.clone());
                    }
                }
                for d in &self.excerpts[i + 1..] {
                    leave(&mut c, d, &d.lines);
                    if !d.diff.is_empty() {
                        c.diff_sections.push(d.section.clone());
                    }
                }
                self.excerpts.truncate(kept);
                c.sections = sections.len();
                self.cut = Some(c);
                return;
            }
        }
    }
}

/// Leaves each section's diff on the first file of a change whose input
/// lines show it, and points the others' excerpts there. A file whose cap
/// leaves out a section's diff that another file shows doesn't count it
/// among those it leaves out. Go: onceDiffs.
pub(super) fn once_diffs(files: &mut [FileChange]) {
    let mut at: BTreeMap<String, String> = BTreeMap::new(); // section → the path of the file that shows its diff
    for f in files.iter_mut() {
        let Some(inp) = f.inputs.as_mut() else {
            continue;
        };
        for e in &mut inp.excerpts {
            if e.diff.is_empty() {
                continue;
            }
            if let Some(p) = at.get(&e.section) {
                e.diff = Vec::new();
                e.added = 0;
                e.removed = 0;
                e.unaligned = false;
                e.diff_at = p.clone();
                continue;
            }
            at.insert(e.section.clone(), f.path.clone());
        }
    }
    for f in files.iter_mut() {
        let Some(c) = f.inputs.as_mut().and_then(|inp| inp.cut.as_mut()) else {
            continue;
        };
        c.diffs = c
            .diff_sections
            .iter()
            .filter(|sec| !at.contains_key(*sec))
            .count();
    }
}

/// The lines of a section that ranges hold, A's and B's, numbered, each
/// range's first [`MAX_RANGE_LINES`] of them, with a line that stands for
/// those left out between two lines apart, or after the last, and each
/// marked by whose ranges hold it when `marks` says to. A range past the
/// section's last line holds none. Go: excerptLines.
pub(super) fn excerpt_lines(
    data: &[u8],
    ranges: [&Vec<&revmap::Range>; 2],
    marks: bool,
) -> Vec<ExcerptLine> {
    let lines = section_lines(data);
    let mut held = [vec![false; lines.len() + 1], vec![false; lines.len() + 1]];
    let mut shown = vec![false; lines.len() + 1];
    for i in 0..2 {
        for r in ranges[i] {
            let (mut first, mut last) = (r.start, r.end);
            if first == 0 && last == 0 {
                (first, last) = (1, lines.len());
            }
            if last > lines.len() {
                continue;
            }
            for n in first..=last {
                held[i][n] = true;
                shown[n] = shown[n] || n < first + MAX_RANGE_LINES;
            }
        }
    }
    let mut out = Vec::new();
    let (mut prev, mut cut) = (0, 0);
    for n in 1..=lines.len() {
        let (a, b) = (held[0][n], held[1][n]);
        if !shown[n] {
            if a || b {
                cut += 1;
            }
            continue;
        }
        if prev > 0 && n > prev + 1 {
            out.push(ExcerptLine {
                cut,
                ..ExcerptLine::default()
            });
        }
        (prev, cut) = (n, 0);
        let mut l = ExcerptLine {
            n,
            text: diff::display_bytes(lines[n - 1]),
            no_newline: !lines[n - 1].ends_with(b"\n"),
            ..ExcerptLine::default()
        };
        if marks {
            l.mark = match (a, b) {
                (true, false) => "-",
                (false, true) => "+",
                (true, true) => " ",
                (false, false) => "",
            }
            .to_owned();
        }
        out.push(l);
    }
    if cut > 0 {
        out.push(ExcerptLine {
            cut,
            ..ExcerptLine::default()
        });
    }
    out
}

impl Snapshot {
    /// Why lines of a section that a case's ranges point at may not be the
    /// ones the case read, where the report can tell from the revision's
    /// files, or empty: past a file converter whose case a gaps line marks
    /// while it has committed files, whose product stays as committed while
    /// the cases past it run on what the converter makes now; and in the
    /// own inputs of a perturbation's variant that no registry owns, which
    /// no update writes. `c` is the case's input. The section is named by
    /// its bytes, which are read as UTF-8: a section that isn't is no
    /// archive's, and its note is shown nowhere. Go: snapshot.note.
    pub(super) fn note(&self, c: &InputKey, section: &[u8]) -> String {
        let section = String::from_utf8_lossy(section);
        let (input, rest) = archive::split_input(&section);
        let (top, below) = cut(rest, "/");
        if top == VIA {
            let (converter, _) = cut(below, "/");
            let mut k = InputKey {
                corpus: c.corpus.clone(),
                archive: c.archive.clone(),
                kind: Kind::Base,
                name: String::new(),
            };
            match input {
                Some((InputKind::Variant, name)) => {
                    (k.kind, k.name) = (Kind::Variant, name.to_owned())
                }
                Some((InputKind::Perturbation, name)) => {
                    (k.kind, k.name) = (Kind::Perturbation, name.to_owned())
                }
                None => {}
            }
            let ck = CaseKey {
                c: k,
                test: converter.to_owned(),
            };
            if self.gaps.contains_key(&ck) && self.cases.contains_key(&ck) {
                return format!(
                    "The case of {converter} that makes these lines has committed files, and a gaps line marks it, so they stay as committed while the cases past it run on what {converter} makes now, and they may not be the lines this case read."
                );
            }
        } else if let Some((InputKind::Perturbation, name)) = input
            && top == IN
            && !self
                .owned
                .get(&c.corpus)
                .and_then(|o| o.get(name))
                .copied()
                .unwrap_or(false)
        {
            return format!(
                "No registry owns the perturbation {name}, so no update writes its variant's own inputs, and these may not be the lines the case read."
            );
        }
        String::new()
    }

    /// Why a case's committed inputs file may not be the map its run gives,
    /// where its test's declarations tell, or empty: a file of the case,
    /// its product's among them, is of a declaration that states no source
    /// of ranges, or that takes its ranges from Positions where the project
    /// doesn't supply Positions. Such a declaration fails the run, and the
    /// update leaves the case's inputs file as it is. A file that more than
    /// one declaration matches can't be judged, so no declaration decides
    /// it. Go: snapshot.kept.
    pub(super) fn kept(&self, k: &CaseKey, c: &CaseAt) -> String {
        let Some(test) = self.test(&k.c.corpus, &k.test) else {
            return String::new();
        };
        let mut files: Vec<String> = c.files.keys().cloned().collect();
        for f in c.product.keys() {
            files.push(format!("{VIA}/{}/{f}", k.test));
        }
        let patterns: Vec<&str> = test.outputs.iter().map(|o| o.pattern.as_str()).collect();
        for f in &files {
            let Some(i) = registry::one_match(&patterns, f) else {
                continue;
            };
            let why = if test.outputs[i].inputs == registry::INPUTS_NONE {
                format!("{f}'s declaration states no source of ranges")
            } else if test.outputs[i].inputs == registry::INPUTS_POSITIONS && !test.positions {
                format!("{f} takes its ranges from Positions, which the project doesn't supply")
            } else {
                continue;
            };
            return why
                + ", so no update writes the case's inputs file, and its ranges may not be what the case read.";
        }
        String::new()
    }
}

/// What keeps a range from naming lines of an archive's sections, or
/// empty: a section the archive doesn't hold, or lines past the section's
/// last. Go: badRange.
pub(super) fn bad_range(r: &revmap::Range, sections: &BTreeMap<Vec<u8>, Vec<u8>>) -> String {
    match sections.get(&r.section) {
        None => format!(
            "the archive holds no section {}",
            String::from_utf8_lossy(&r.section)
        ),
        Some(data) if r.end > line_count(data) => format!(
            "{} has {}",
            String::from_utf8_lossy(&r.section),
            lines(line_count(data))
        ),
        Some(_) => String::new(),
    }
}

/// A section's lines, each with its newline, but the last where the
/// section doesn't end with one. Go: sectionLines.
fn section_lines(data: &[u8]) -> Vec<&[u8]> {
    data.split_inclusive(|&c| c == b'\n').collect()
}

/// How many lines a section has, as [`section_lines`] counts them. Go:
/// lineCount.
fn line_count(data: &[u8]) -> usize {
    let mut n = data.iter().filter(|&&c| c == b'\n').count();
    if data.last().is_some_and(|&c| c != b'\n') {
        n += 1;
    }
    n
}

/// The line diff from `a` to `b`, how many of its lines are only at B and
/// only at A, and whether it left out a stretch it can't align, whose lines
/// those don't count. Go: lineDiff.
pub(super) fn line_diff(a: &[u8], b: &[u8]) -> (Vec<diff::Line>, usize, usize, bool) {
    let (lines, _) = diff::diff(a, b);
    let (mut added, mut removed, mut unaligned) = (0, 0, false);
    for l in &lines {
        match l.kind {
            b'+' => added += 1,
            b'-' => removed += 1,
            diff::UNALIGNED => unaligned = true,
            _ => {}
        }
    }
    (lines, added, removed, unaligned)
}
