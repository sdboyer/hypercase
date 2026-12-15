// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Every vendored transcript of Go's self-tests parses, with the rewrite
//! table applied, into the steps and the runs' records that the self-tests
//! compare, and the tests of every run are named as hypercase's harness
//! names its nodes.

use std::fs;
use std::path::Path;

use hypercase_selftest::rewrite::RULES;
use hypercase_selftest::transcript::{self, GoRun, Step, Transcript};

const DIR: &str = "testdata/transcripts";

/// Each vendored transcript, by its slash path under
/// third_party/hypercase/, read and parsed.
fn transcripts() -> Vec<(String, Transcript)> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/hypercase");
    let mut names: Vec<String> = fs::read_dir(base.join(DIR))
        .unwrap_or_else(|e| panic!("{DIR}: {e}"))
        .map(|e| e.unwrap().file_name().into_string().expect("a UTF-8 name"))
        .collect();
    names.sort();
    let mut fired = vec![0; RULES.len()];
    let mut errors = Vec::new();
    let mut out = Vec::new();
    for name in names {
        let path = format!("{DIR}/{name}");
        let raw = fs::read_to_string(base.join(&path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        match transcript::read(&path, &raw, RULES, &mut fired) {
            Ok(t) => out.push((path, t)),
            Err(e) => errors.push(format!("{path}: {e}")),
        }
    }
    assert!(
        errors.is_empty(),
        "transcripts that don't parse:\n{}",
        errors.join("\n")
    );
    out
}

fn runs(t: &Transcript) -> impl Iterator<Item = &GoRun> {
    t.steps.iter().filter_map(|s| match s {
        Step::Run(r) => Some(r),
        _ => None,
    })
}

#[test]
fn every_transcript_parses() {
    let ts = transcripts();
    assert_eq!(ts.len(), 227, "the vendored transcripts");
    // What the transcripts hold, counted from their text: a step that
    // parsed into another kind would change a count.
    let (mut runs_n, mut commands, mut edits, mut removes, mut cats, mut notes) =
        (0, 0, 0, 0, 0, 0);
    let (mut messages, mut results, mut refusals) = (0, 0, 0);
    for (_, t) in &ts {
        for s in &t.steps {
            match s {
                Step::Run(r) => {
                    runs_n += 1;
                    messages += r.records.messages.len();
                    results += r.records.results.len();
                    refusals += usize::from(r.records.refusal.is_some());
                }
                Step::Command { .. } => commands += 1,
                Step::Edit { .. } => edits += 1,
                Step::Remove { .. } => removes += 1,
                Step::Cat { .. } => cats += 1,
                Step::Note { .. } => notes += 1,
            }
        }
    }
    assert_eq!(
        (runs_n, commands, edits, removes, cats, notes),
        (1206, 35, 450, 58, 79, 110),
        "runs, commands, edits, removals, files and notes"
    );
    assert_eq!(
        (messages, results, refusals),
        (4366, 18556, 65),
        "the runs' messages, results and refusals"
    );
}

/// What a node of a Go run's tree is, by where it is and its name: the
/// nodes hypercase's harness names, and nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Root,
    Corpus,
    Archive,
    Variant,
    Cell,
    Checks,
    Check,
}

fn kind(parent: Kind, seg: &str) -> Option<Kind> {
    let plain = !seg.contains('/');
    let variant = seg.split_once('/').is_some_and(|(k, n)| {
        (k == "variant" || k == "perturbation") && !n.is_empty() && !n.contains('/')
    });
    match parent {
        Kind::Root if seg == "checks" => Some(Kind::Checks),
        Kind::Root if plain => Some(Kind::Corpus),
        Kind::Corpus if plain => Some(Kind::Archive),
        Kind::Archive if variant => Some(Kind::Variant),
        Kind::Archive | Kind::Variant if plain => Some(Kind::Cell),
        Kind::Checks if plain => Some(Kind::Check),
        _ => None,
    }
}

#[test]
fn every_run_names_its_tests_as_the_harness_does() {
    let mut bad = Vec::new();
    let mut seen = Vec::new();
    for (path, t) in transcripts() {
        for r in runs(&t) {
            if let Some(root) = &r.root
                && root != "TestCorpus"
            {
                bad.push(format!("{path}: a run's top test is {root}"));
            }
            let mut kinds: Vec<(Vec<String>, Kind)> = Vec::new();
            for res in &r.records.results {
                let k = match res.path.split_last() {
                    None => Some(Kind::Root),
                    Some((seg, parent)) => kinds
                        .iter()
                        .rev()
                        .find(|(p, _)| p.as_slice() == parent)
                        .and_then(|(_, pk)| kind(*pk, seg)),
                };
                match k {
                    Some(k) => {
                        if !seen.contains(&k) {
                            seen.push(k);
                        }
                        kinds.push((res.path.clone(), k));
                    }
                    None => bad.push(format!("{path}: {:?} is no node of a run", res.path)),
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // Every kind of node is among the runs', so the test tries each.
    assert_eq!(seen.len(), 7, "the kinds of node the runs hold: {seen:?}");
}
