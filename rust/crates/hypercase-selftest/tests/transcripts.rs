// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Every transcript of Go's self-tests parses, with the rewrite
//! table applied, into the steps and the runs' records that the self-tests
//! compare, and the tests of every run are named as hypercase's harness
//! names its nodes.

use std::fs;

use hypercase_selftest::go_tree;
use hypercase_selftest::rewrite::RULES;
use hypercase_selftest::transcript::{self, GoRun, Step, Transcript};

const DIR: &str = "testdata/transcripts";

/// Each of Go's transcripts, by its slash path under the Go tree, read and
/// parsed.
fn transcripts() -> Vec<(String, Transcript)> {
    let base = go_tree();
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
    assert!(!ts.is_empty(), "Go has no transcripts in {DIR}");
}

/// What a node of a Go run's tree is, by where it is and its name: the
/// nodes hypercase's harness names, and nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Root,
    Corpus,
    Archive,
    Variant,
    Case,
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
        Kind::Archive | Kind::Variant if plain => Some(Kind::Case),
        Kind::Checks if plain => Some(Kind::Check),
        _ => None,
    }
}

#[test]
#[ignore = "catch-up: C9"]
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
