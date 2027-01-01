// Ported from github.com/sdboyer/hypercase/internal/report/viewchanges.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::FileChange;
use super::findings::findings_changes;
use super::html::{cut_note, diff_line, excerpt_class, excerpt_text, range_class};
use super::links::Linker;
use super::load::Snapshot;
use super::report::{changes, product_prefix};
use super::view::view_text;
use crate::archive::{InputId, TestId};
use crate::internal::{diff, view};

#[cfg(test)]
mod viewchanges_test;

/// What changed from `bs`, the base's snapshot, to `hs`, the head's, as
/// the view's model has it: the hypercases' changes as the report ranks them,
/// each placed in its [`Case`](view::Case) by [`view::compare`], the corpus checks'
/// findings changes and the base's problems, as its model gives them. `bm`
/// and `hm` are the two snapshots' models. Go: viewChanges.
pub(super) fn view_changes(
    bs: &Snapshot,
    hs: &Snapshot,
    bm: &view::Model,
    hm: &mut view::Model,
    links: &Linker,
) -> view::Changes {
    // A flaw's description is the head's, or the base's where the head
    // lists no flaw of its name, as the report's is.
    let mut flaws = bs.flaws.clone();
    flaws.extend(hs.flaws.iter().map(|(k, v)| (k.clone(), v.clone())));
    let mut ins = BTreeMap::new();
    for s in [bs, hs] {
        for k in s.inputs.keys() {
            ins.insert(k.to_string(), k.input.clone());
        }
    }
    let base = InputId::BASE;
    let mut hypercases = Vec::new();
    for c in changes(bs, hs, &flaws, links) {
        let mut hc = view::HypercaseChange {
            input: c.input.clone(),
            test: c.test.clone(),
            rank: c.rank.to_string(),
            files: Vec::new(),
            inputs: c.inputs.clone(),
        };
        // Go: a missing input is the zero InputID, the base.
        let input = ins.get(&c.input).unwrap_or(&base);
        for f in &c.files {
            hc.files.push(view_file(f, input, &c.test_id));
        }
        hypercases.push(hc);
    }
    let mut ch = view::compare(bm, hm, &hypercases);
    hm.add_since(bm);
    for f in findings_changes(bs, hs, links) {
        ch.findings.push(view::FindingsChange {
            package: f.package,
            check: f.check,
            description: view_text(f.description).0,
            disappeared: f.disappeared,
            appeared: f.appeared,
        });
    }
    ch.problems.extend(bm.problems.iter().cloned());
    ch
}

/// A changed file of a hypercase of the input `input` as the model has it,
/// with the archive section that contains it: the input's
/// `out/<test>/<lang>/` member of it, or, for its product's, its
/// `via/<test>/<lang>/` member. A product's file's path is under
/// `via/<test>/`, as an inputs file maps it. Go: viewFile.
fn view_file(f: &FileChange, input: &InputId, test: &TestId) -> view::FileChange {
    let section = if f.product {
        let via = product_prefix(test);
        // Go: strings.TrimPrefix.
        let p = f.path.strip_prefix(&via).unwrap_or(&f.path);
        input.via(test, p).to_string()
    } else {
        input.out(test, &f.path).to_string()
    };
    let mut vf = view::FileChange {
        path: f.path.clone(),
        section,
        how: f.how.clone(),
        diff: view_diff(&f.diff),
        added: f.added,
        removed: f.removed,
        unaligned: f.unaligned,
        ranges: Vec::new(),
        inputs: None,
    };
    for r in &f.ranges {
        vf.ranges.push(view::Line {
            kind: range_class(r).to_owned(),
            text: format!("{} {}", char::from(r.kind), r.text),
        });
    }
    if let Some(inp) = &f.inputs {
        let mut vi = view::Inputs::default();
        for (i, m) in inp.maps.iter().enumerate() {
            if let Some(m) = m {
                vi.maps[i] = Some(view::InputsMap {
                    at: m.at.clone(),
                    all: m.all,
                    ranges: m.ranges,
                    note: m.note.clone(),
                });
            }
        }
        for e in &inp.excerpts {
            let mut ve = view::Excerpt {
                section: e.section.clone(),
                at: e.at.clone(),
                lines: Vec::new(),
                diff: view_diff(&e.diff),
                added: e.added,
                removed: e.removed,
                unaligned: e.unaligned,
                diff_at: e.diff_at.clone(),
                note: e.note.clone(),
            };
            for l in &e.lines {
                ve.lines.push(view::Line {
                    kind: excerpt_class(l).to_owned(),
                    text: excerpt_text(l),
                });
            }
            vi.excerpts.push(ve);
        }
        if let Some(c) = &inp.cut {
            vi.cut = cut_note(c);
        }
        vf.inputs = Some(vi);
    }
    vf
}

/// A line diff as the report's page shows it. Go: viewDiff.
fn view_diff(lines: &[diff::Line]) -> Vec<view::Line> {
    lines
        .iter()
        .map(|l| {
            let (class, text) = diff_line(l);
            view::Line {
                kind: class.to_owned(),
                text,
            }
        })
        .collect()
}
