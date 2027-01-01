// Ported from github.com/sdboyer/hypercase/closings_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The closings' self-test, and the check that each field of a closing's
//! claims has a check ([`hypercase_selftest::closings`]).

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use common::{CHILD, run};
use hypercase::testkit::Claims;
use hypercase_selftest::claim_checks::CLAIM_CHECKS;
use hypercase_selftest::closings::topology::topology_grids;
use hypercase_selftest::closings::{
    ClosingPair, Job, Reach, claim_fields, closing_grids, closing_pairs, run_parallel,
};

/// TestClosings: every closing a run gives says what the update then does.
/// Each grid takes a fixture whose archive one update has written, and runs
/// scenarios on it: an edit of what a morphism or the hypercase makes now (the
/// code's side, F) crossed with an edit of what the archive commits for a
/// file morphism, a perturbation's variant or a hypercase (the committed side,
/// C). The hand-picked grids each take one fixture's chain of morphisms
/// and its packages; the topology grids take every chain of up to four
/// morphisms, with each assignment of its morphisms and its suite to two
/// packages that the topologies keep, and every way the hand-picked grids
/// make one morphism on the chain fail, crossed with each edit of what the
/// archive commits that they make; and, in the perturbation grid, one chain
/// with a perturbation's variant, on which the perturbation makes the stage
/// before the file morphism fail.
///
/// Each scenario runs a normal run, then an update, of each of the grid's
/// packages, as `cargo test --workspace` runs them, in children that
/// record each hypercase's fate and files and whether its test failed, each run
/// of a morphism's function, and each note's closing and what it claims, in
/// both runs. A packed grid's scenarios, every topology grid's but the
/// perturbation grid's, are variants of one archive, which each run reads at
/// once. Where a note is of a known gap with hypercases past it, or its
/// closing claims what normal runs after the update do, the scenario runs
/// one. Then every note's closing must hold:
///
/// - In a normal run, a default closing, the note's own, only where the
///   update does with the hypercase what the normal run does: its fate, its
///   files and its product are the normal run's, and it writes them or
///   doesn't alike.
/// - In a normal run, a staged closing, which says what the update does,
///   only where the update does otherwise, with the fate the update then
///   has, in words that name it: it runs the hypercase, on another value than
///   the normal run's or not, stops the input before it at the morphism
///   that fails, writes nothing for it past a morphism whose hypercase it
///   writes nothing for, skips it for the probe's reason, or fails it with
///   the probe's fault.
/// - In a normal run, a closing that says the package can't tell only in a
///   package that doesn't own a file morphism on the hypercase's path, where
///   every closing of such a hypercase says so.
/// - Each of its claims, which give every sentence it says of the update,
///   holds of what the update did (the claim checks): the outcome it
///   writes, a file it writes, removes or leaves in place, nothing for the
///   hypercase, the morphism it reruns, the hypercases past a known gap's morphism
///   that then fail, a variant's inputs it writes, rewrites or removes. An
///   update's own notes close on their defaults, and each claim one of them
///   makes is checked as a normal run's is.
/// - A note of a variant about no one hypercase closes on its default.
/// - No note's body mentions the update, which is its closing's to name:
///   not the update command, its variable, or the word "update", in any
///   input. This reads only the bodies the grids' fixtures give, which are
///   made for the grids, and it would fail a body that quotes what a corpus
///   holds where that holds the word: hypercase's own source checks check
///   the constants that make every body.
///
/// In each run, a hypercase's test fails just where the run gives notes of the
/// hypercase. What each update record says it wrote is checked against the
/// archive after the update, and what it didn't write is unchanged. The
/// grids together must reach every pair of a note's kind and the form of
/// its closing that a note can give (closing pairs), every field of a
/// closing's claims, set in some note and unset in another, and a closing
/// in which the update stages a perturbation's variant on what the
/// perturbation makes and the input stops at a morphism before every file
/// morphism on the hypercase's path, where the closing names no file morphism.
#[test]
fn test_closings() {
    run("TestClosings", || {
        let (pairs, mut errors) = closing_pairs();
        let fields: Vec<&str> = claim_fields(&Claims::default())
            .iter()
            .map(|(f, _)| *f)
            .collect();
        let mut grids = closing_grids();
        grids.extend(topology_grids());
        let grids: Vec<Arc<_>> = grids.into_iter().map(Arc::new).collect();
        let total: usize = grids.iter().map(|g| g.scenarios.len()).sum();

        // Each grid's clean fixture, then each scenario, or each packed grid's
        // scenarios at once, all in parallel, as Go's subtests run.
        let cleans = run_parallel(
            grids
                .iter()
                .map(|g| -> Job<'_, BTreeMap<String, Vec<u8>>> {
                    let g = g.clone();
                    Box::new(move || g.clean(CHILD))
                })
                .collect(),
        );
        type Got = (Vec<(String, Reach)>, Vec<String>);
        let mut jobs: Vec<Job<'_, Got>> = Vec::new();
        for (g, clean) in grids.iter().zip(cleans) {
            let clean = match clean {
                Ok(clean) => Arc::new(clean),
                Err(msg) => {
                    errors.push(format!("grid/{}: {msg}", g.name));
                    continue;
                }
            };
            if g.packed {
                let (g, clean) = (g.clone(), clean.clone());
                jobs.push(Box::new(move || {
                    let (got, errs) = g.run_packed(CHILD, &clean);
                    let got = got
                        .into_iter()
                        .map(|(name, r)| (format!("{}/{name}", g.name), r))
                        .collect();
                    let errs = errs
                        .into_iter()
                        .map(|e| format!("grid/{}/{e}", g.name))
                        .collect();
                    (got, errs)
                }));
                continue;
            }
            for i in 0..g.scenarios.len() {
                let (g, clean) = (g.clone(), clean.clone());
                jobs.push(Box::new(move || {
                    let sc = &g.scenarios[i];
                    let name = format!("{}/{}", g.name, sc.name);
                    let (got, errs) = g.run(CHILD, &clean, sc);
                    let errs = errs
                        .into_iter()
                        .map(|e| format!("grid/{name}: {e}"))
                        .collect();
                    (vec![(name, got)], errs)
                }));
            }
        }

        // Each pair, and the scenario first by name that reached it, and how
        // many notes give each.
        let mut reached: BTreeMap<ClosingPair, String> = BTreeMap::new();
        let mut count: BTreeMap<ClosingPair, usize> = BTreeMap::new();
        let (mut set, mut unset): (BTreeMap<&str, String>, BTreeMap<&str, String>) =
            (BTreeMap::new(), BTreeMap::new());
        // The scenario first by name whose notes reach restaged.
        let mut restaged = String::new();
        let mut ran = 0;
        let first = |m: &mut BTreeMap<&'static str, String>, k: &'static str, name: &str| {
            if m.get(k).is_none_or(|was| name < was.as_str()) {
                m.insert(k, name.to_owned());
            }
        };
        for r in run_parallel(jobs) {
            let (got, errs) = match r {
                Ok(got) => got,
                Err(msg) => {
                    errors.push(msg);
                    continue;
                }
            };
            errors.extend(errs);
            for (name, got) in got {
                ran += 1;
                for p in got.pairs {
                    *count.entry(p.clone()).or_default() += 1;
                    if reached.get(&p).is_none_or(|f| name < *f) {
                        reached.insert(p, name.clone());
                    }
                }
                for f in got.set {
                    first(&mut set, f, &name);
                }
                for f in got.unset {
                    first(&mut unset, f, &name);
                }
                if got.restaged && (restaged.is_empty() || name < restaged) {
                    restaged = name.clone();
                }
            }
        }
        let mut b = String::new();
        for (p, n) in &count {
            b.push_str(&format!(
                "\n{} {}: {n}, first in {}",
                p.kind, p.form, reached[p]
            ));
        }
        println!("the notes the {ran} scenarios give, by kind and closing:{b}");
        let mut b = String::new();
        for f in &fields {
            b.push_str(&format!(
                "\n{f}: first set in {}",
                set.get(f).map_or("", String::as_str)
            ));
        }
        println!("the fields of the claims their closings make:{b}");
        if ran < total {
            println!(
                "{ran} of the grids' {total} scenarios ran, so the pairs and the claims they reach aren't checked."
            );
            report(errors);
            return;
        }
        for p in &pairs {
            if !reached.contains_key(p) {
                errors.push(format!("no scenario gives a note of kind {} a closing of the form {}.\nAdd a scenario that does to a grid in closing_grids, or, if no note can, exclude the pair in closing_pairs, saying why.", p.kind, p.form));
            }
        }
        for (p, name) in &reached {
            if !pairs.contains(p) {
                errors.push(format!(
                    "{name} gives a note of kind {} a closing of the form {}, which closing_pairs says no note can.",
                    p.kind, p.form
                ));
            }
        }
        for f in &fields {
            if !set.contains_key(f) {
                errors.push(format!("no scenario gives a note whose closing claims {f}, so no check of it runs.\nAdd a scenario that does to a grid in closing_grids."));
            }
            if !unset.contains_key(f) {
                errors.push(format!("every note the scenarios give claims {f}, so none shows a closing without it.\nAdd a scenario whose note doesn't to a grid in closing_grids."));
            }
        }
        if restaged.is_empty() {
            errors.push("no scenario gives a closing in which the update stages a perturbation's variant on what the perturbation makes, and the input stops at a morphism before every file morphism on the hypercase's path.\nAdd a scenario that does to the perturbation grid.".to_owned());
        } else {
            println!(
                "the update stages a perturbation's variant, and the input stops at a morphism before every file morphism on a hypercase's path, first in {restaged}"
            );
        }
        report(errors);
    });
}

/// Fails the test with every error, if there is one.
fn report(errors: Vec<String>) {
    if !errors.is_empty() {
        panic!("{} errors:\n\n{}", errors.len(), errors.join("\n\n"));
    }
}

/// TestClaimChecks: the claim checks check each field of a closing's
/// claims, and name no other, in the order the judge runs them, Go's
/// sorted order of their names. A check observes what the runs did through
/// its second argument alone, as Go's test checks by reading each check's
/// source: here the [`Check`](hypercase_selftest::closings::observe::Check)
/// type makes it so, as only that argument gives the verdict a check
/// returns, and the module's compile_fail doctests show a check can't give
/// one otherwise.
#[test]
fn test_claim_checks() {
    let mut errors = Vec::new();
    let fields: Vec<&str> = claim_fields(&Claims::default())
        .iter()
        .map(|(f, _)| *f)
        .collect();
    let names: Vec<&str> = CLAIM_CHECKS.iter().map(|(n, _)| *n).collect();
    for f in &fields {
        if !names.contains(f) {
            errors.push(format!("a closing's claims hold {f}, and the claim checks have no check of it.\nGive CLAIM_CHECKS a check of {f} against what the update does, so that the closings' self-test checks every claim a closing makes."));
        }
    }
    for n in &names {
        if !fields.contains(n) {
            errors.push(format!(
                "the claim checks check {n}, which no field of a closing's claims is"
            ));
        }
    }
    let sorted: BTreeSet<&str> = names.iter().copied().collect();
    if sorted.iter().copied().ne(names.iter().copied()) {
        errors.push(format!(
            "the claim checks are in the order {names:?}, and the judge runs them sorted by name: {sorted:?}"
        ));
    }
    report(errors);
}
