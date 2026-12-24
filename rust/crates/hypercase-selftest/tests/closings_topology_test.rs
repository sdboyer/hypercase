// Ported from github.com/sdboyer/hypercase/closings_topology_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The self-tests of the topologies: the orders their grids give, the
//! signatures the third package's uses give, and the paths each package's
//! registry records, with the root-package check's failures over the
//! converters a package uses ([`hypercase_selftest::fixtures::topology`]).

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use hypercase_selftest::closings::topology::{
    ORDERS_PAST_MAX_CHAIN, PathTopology, chain_orders, failure_outside, messages, path_order,
    scenarios, used_failures,
};
use hypercase_selftest::closings::{Job, read_observed, run_parallel};
use hypercase_selftest::fixtures::topology::{
    MAX_CHAIN, Topology, UsedRefusal, branchings, refusal_lines, sort_refusals,
    third_package_candidates, third_package_topologies, topologies, used_path_topologies,
};
use hypercase_selftest::sandbox::{drop_sections, show};

/// Fails the test with every error, if there is one.
fn report(errors: Vec<String>) {
    if !errors.is_empty() {
        panic!("{} errors:\n\n{}", errors.len(), errors.join("\n\n"));
    }
}

/// TestTopologyOrders: the topology grids give each order, as path_order
/// words it, in which a chain of up to MAX_CHAIN converters stands the
/// converters a closing tells apart on a case's path, and the case: some
/// scenario of some topology gives a case whose path stands them so.
/// ORDERS_PAST_MAX_CHAIN lists the orders only a longer chain gives. An
/// order labels five converters, and a converter no label names can be
/// dropped from a chain with the order kept, so chains of six converters
/// give every order any chain gives: the sixth converter adds none, as the
/// test checks.
#[test]
fn test_topology_orders() {
    const LONGEST: usize = 6;
    let mut errors = Vec::new();
    let possible = chain_orders(LONGEST);
    // Each order, and the first scenario and case that gives it.
    let mut realized: BTreeMap<String, String> = BTreeMap::new();
    for tp in topologies() {
        let owners = tp.owners.as_bytes();
        for sc in scenarios(&tp) {
            for i in 0..owners.len() {
                let o = path_order(&tp.kinds, i + 1, sc.fail.at, sc.commit.at, |j| {
                    owners[j - 1] != owners[i]
                });
                realized.entry(o).or_insert_with(|| {
                    format!(
                        "{}, {}, the case of the test at {}",
                        tp.name(),
                        sc.name,
                        i + 1
                    )
                });
            }
        }
    }
    let mut past = Vec::new();
    for (o, ch) in &possible {
        let ok = realized.contains_key(o);
        let n = ch.kinds.len();
        if n == LONGEST {
            errors.push(format!("only a chain of {LONGEST} converters gives the order {o}, {ch:?}, so a longer one may give others: an order labels five converters"));
        } else if n > MAX_CHAIN {
            past.push(o.as_str());
            if ok {
                errors.push(format!(
                    "{} gives the order {o}, which only a chain of {n} converters gives",
                    realized[o]
                ));
            }
        } else if !ok {
            errors.push(format!("no scenario of the topology grids gives a case whose path stands the converters in the order {o}, which a chain of {n} converters gives: {ch:?}"));
        }
    }
    for (o, at) in &realized {
        if !possible.contains_key(o) {
            errors.push(format!("{at} gives the order {o}, which no chain gives"));
        }
    }
    if past != ORDERS_PAST_MAX_CHAIN {
        errors.push(format!("the orders only a chain of more than {MAX_CHAIN} converters gives are\n{past:?}\nand ORDERS_PAST_MAX_CHAIN lists\n{ORDERS_PAST_MAX_CHAIN:?}"));
    }
    println!(
        "the topology grids give {} of the {} orders any chain gives",
        realized.len(),
        possible.len()
    );
    report(errors);
}

/// TestThirdPackageSignatures: of the third package's candidates, those
/// that give c one signature, as used_signature words it, get the same
/// refusals for c from refusals, the oracle: the oracle reads no more of
/// c's uses than the signature holds. It runs no package, so it checks the
/// oracle against itself, and not the root-package check over the
/// candidates third_package_topologies drops.
#[test]
fn test_third_package_signatures() {
    let mut errors = Vec::new();
    let by_user = |tp: &Topology, user: &str| -> Vec<UsedRefusal> {
        tp.refusals()
            .into_iter()
            .filter(|r| r.user == user)
            .collect()
    };
    let mut first: BTreeMap<String, Topology> = BTreeMap::new();
    let candidates = third_package_candidates();
    for tp in &candidates {
        let sig = tp.used_signature(b'c');
        let Some(kept) = first.get(&sig) else {
            first.insert(sig, tp.clone());
            continue;
        };
        let (got, want) = (by_user(tp, "./c"), by_user(kept, "./c"));
        if got != want {
            errors.push(format!(
                "{} and {} give c the signature\n{sig}\nand refusals gives c\n{}\nand\n{}",
                tp.name(),
                kept.name(),
                refusal_lines(&got),
                refusal_lines(&want)
            ));
        }
    }
    println!(
        "{} candidates give {} signatures",
        candidates.len(),
        first.len()
    );
    report(errors);
}

/// TestTopologyPaths: over every topology, the perturbation grid's, the
/// used paths' topologies, the third package's and the branchings', the
/// registry of each package records each test's paths as the topology gives
/// them: one from the corpus type the package starts from, and one from the
/// product of each file converter past it before the test, each naming the
/// converters between, nearest the test first, with b's shadow for the
/// stage it replaces. And after the first update, the root-package check
/// fails exactly where refusals, worked out from the topology alone, says:
/// the failures name the users, owners, corpora, converters and paths it
/// gives, each once. Every other run of a topology it accepts passes. In
/// one it refuses, a package's run may fail in its cases too, each a case
/// of an input of a corpus refusals gives the package, past a converter
/// refusals gives it from that corpus, whose case of the input no package
/// writes: the run reads the converter's committed outcome. A run fails in
/// nothing else, but the root package's, where the root-package check fails
/// on used converters, and a package's run other than the root package's
/// that fails, fails in such a case.
#[test]
fn test_topology_paths() {
    let mut tps: Vec<Box<dyn PathTopology>> = Vec::new();
    // Each topology's family, by its name.
    let mut family: BTreeMap<String, String> = BTreeMap::new();
    let mut add = |name: &str, tp: Box<dyn PathTopology>| {
        family.insert(tp.name(), name.to_owned());
        tps.push(tp);
    };
    let mut first = topologies();
    first.push(Topology {
        perturbation: true,
        ..Topology::new("NB", "aaa")
    });
    for tp in first {
        add("topologies and perturbationGrid", Box::new(tp));
    }
    for tp in used_path_topologies() {
        add("usedPathTopologies", Box::new(tp));
    }
    let candidates = third_package_candidates().len();
    for tp in third_package_topologies() {
        add(
            &format!("thirdPackageTopologies, of {candidates} candidates"),
            Box::new(tp),
        );
    }
    for br in branchings() {
        add("branchings", Box::new(br));
    }
    // Each family's topologies, and how many the check refuses.
    let mut counts: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    for tp in &tps {
        let c = counts.entry(family[&tp.name()].as_str()).or_default();
        c[0] += 1;
        if !tp.refusals().is_empty() {
            c[1] += 1;
        }
    }
    for (f, c) in &counts {
        println!(
            "{f}: {} topologies, of which the root-package check refuses {}",
            c[0], c[1]
        );
    }
    let jobs: Vec<Job<'_, Vec<String>>> = tps
        .iter()
        .map(|tp| -> Job<'_, Vec<String>> { Box::new(move || topology_paths(tp.as_ref())) })
        .collect();
    let mut errors = Vec::new();
    for (tp, r) in tps.iter().zip(run_parallel(jobs)) {
        let errs = match r {
            Ok(errs) => errs,
            Err(msg) => vec![msg],
        };
        errors.extend(errs.into_iter().map(|e| format!("{}: {e}", tp.name())));
    }
    report(errors);
}

/// One topology's run of TestTopologyPaths, and what is wrong.
fn topology_paths(tp: &dyn PathTopology) -> Vec<String> {
    let mut errors = Vec::new();
    let (s, g) = tp.sandbox(CHILD, &format!("TestTopologyPaths/{}", tp.name()));
    let mut want = tp.refusals();
    sort_refusals(&mut want);
    let dir = s.temp_dir();
    for (i, r) in g
        .run_all(&s, false, Some(&dir.join("normal")))
        .iter()
        .enumerate()
    {
        let user = if g.pkgs[i].pkg.is_empty() {
            ".".to_owned()
        } else {
            format!("./{}", g.pkgs[i].pkg)
        };
        let shown = || s.sandboxed(&show(r));
        if want.is_empty() {
            if !r.ok() {
                errors.push(format!("the run of {user} failed:\n{}", shown()));
            }
            continue;
        }
        if i == 0 && r.ok() {
            errors.push(format!(
                "the root-package check accepts the topology, and should refuse\n{}",
                refusal_lines(&want)
            ));
        } else if i == 0 {
            let (got, errs) = used_failures(&messages(r));
            errors.extend(errs);
            if got != want {
                errors.push(format!(
                    "the root-package check refuses\n{}\nand should refuse\n{}\n{}",
                    refusal_lines(&got),
                    refusal_lines(&want),
                    shown()
                ));
            }
        }
        if r.ok() {
            continue;
        }
        let mut failed = BTreeSet::new();
        for o in read_observed(&dir.join(format!("normal-{i}.jsonl"))) {
            if o.record != "case" || !o.failed {
                continue;
            }
            failed.insert(format!("{}/{}", o.input, o.test));
            let corpus = o.input.split_once('/').map_or(o.input.as_str(), |(c, _)| c);
            if !want
                .iter()
                .any(|w| w.user == user && w.corpus == corpus && o.path.contains(&w.converter))
            {
                errors.push(format!("{user}'s case {} of {} failed, past the file converters {:?}, of which refusals gives it none from testdata/{corpus}/:\n{}", o.test, o.input, o.path, shown()));
            }
        }
        if i > 0 && failed.is_empty() {
            errors.push(format!(
                "the run of {user} failed in none of its cases:\n{}",
                shown()
            ));
        }
        if let Some((test, msg)) = failure_outside(r, &failed, i == 0) {
            errors.push(format!("the run of {user} fails in {test}, which is none of its failed cases, and not on a used converter: {msg}\n{}", shown()));
        }
    }
    errors.extend(tp.check_paths(&s));
    s.finish();
    errors
}

/// TestTopologyUsedPathLeft: in the topology BN, ./b owns the file
/// converter l1, and . the stage l2 and list, starting from Top1B, the
/// product of l1; ./c, which owns listc, starts from Top0, and so reaches
/// l2 from testdata/top0/ through l1, where . doesn't run l2. The
/// root-package check fails once, and applying the second way the failure
/// states ends it: ./c no longer reaches l2 from testdata/top0/, starting
/// from Top1B, and its cases of top0's base, which no package writes then,
/// are deleted. Every run passes then. TestChainRootCheckUsedPath applies
/// the first way, and TestRootCheckUsedPath both ways a failure over a path
/// other than the owner's states.
#[test]
fn test_topology_used_path_left() {
    run("TestTopologyUsedPathLeft", || {
        let tp = Topology {
            starts: [2, 1],
            third: 1,
            ..Topology::new("BN", "baa")
        };
        let want = vec![UsedRefusal {
            user: "./c".to_owned(),
            owner: ".".to_owned(),
            corpus: "top0".to_owned(),
            converter: "l2".to_owned(),
            mine: "testdata/top0/ → l1 → l2".to_owned(),
            theirs: String::new(),
        }];
        let got = tp.refusals();
        if got != want {
            panic!(
                "refusals gives\n{}\nwhere the test expects\n{}",
                refusal_lines(&got),
                refusal_lines(&want)
            );
        }
        let (mut s, _) = PathTopology::sandbox(&tp, CHILD, "TestTopologyUsedPathLeft");
        let r = s.normal(&tp.registration(b'a'), &[]);
        s.fails(&r, &["the converter l2/rust is used by ./c on the path testdata/top0/ → l1 → l2, and ., which owns it, doesn't run it over testdata/top0/, so no package writes its cases of that corpus's inputs, which ./c's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either . runs l2 over testdata/top0/ by that path, or ./c doesn't reach l2 from testdata/top0/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top."]);
        let n = messages(&r).matches(" is used by ").count();
        if n != 1 {
            s.error(format!(
                "the root-package check fails {n} times on used converters, and should fail once"
            ));
        }

        let mut left = tp.clone();
        left.third = 2;
        s.edit(
            "testdata/top0/base.txtar",
            "delete ./c's cases of top0's base, which no package writes now",
            drop_sections("out/listc/rust/"),
        );
        let r = s.run("c", &left.registration(b'c'), true, &[]);
        s.passes(&r);
        let r = s.normal(&left.registration(b'a'), &[]);
        s.passes(&r);
        let r = s.run("b", &left.registration(b'b'), false, &[]);
        s.passes(&r);
        let r = s.run("c", &left.registration(b'c'), false, &[]);
        s.passes(&r);
        let got = left.refusals();
        if !got.is_empty() {
            s.error(format!(
                "refusals gives\n{}\nwhere ./c starts from Top1B",
                refusal_lines(&got)
            ));
        }
        for e in left.check_paths(&|p| s.read(p)) {
            s.error(e);
        }
        s.done();
    });
}

/// TestUsedPathWayClosesCycle: over the cycle's registrations, . doesn't
/// run l3 over testdata/top1/, which ./b reaches it from through l2b, and
/// the root-package check fails once, saying so, and that making a way true
/// may need other registrations to change. Taking the first way alone, .
/// using l2b to run l3 over testdata/top1/ as ./b does, closes the cycle
/// l3, l1, l2b, which the update refuses. Giving up l1 too, and deleting
/// its cases, which no package writes then, makes every run pass.
#[test]
fn test_used_path_way_closes_cycle() {
    run("TestUsedPathWayClosesCycle", || {
        let mut s = sandbox("TestUsedPathWayClosesCycle", "");
        s.write_package_tests("b", "./b is a package with tests");
        s.write(
            "testdata/top0/base.txtar",
            b"An input for l2, l3 and l1.\n-- in/l1/out/data/A1 --\n1\n",
            "a base at Top0",
        );
        s.write(
            "testdata/top1/base.txtar",
            b"An input for l2b.\n-- in/data/A1 --\n1\n",
            "a base at Top1B",
        );
        let r = s.run("b", "cycle-b", true, &[]);
        s.passes(&r);
        let r = s.update("cycle-a", &[]);
        s.passes(&r);
        let r = s.normal("cycle-a", &[]);
        s.fails(&r, &["the converter l3/rust is used by ./b on the path testdata/top1/ → l2b → l3, and ., which owns it, doesn't run it over testdata/top1/, so no package writes its cases of that corpus's inputs, which ./b's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either . runs l3 over testdata/top1/ by that path, or ./b doesn't reach l3 from testdata/top1/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top."]);
        let n = messages(&r).matches(" is used by ").count();
        if n != 1 {
            s.error(format!(
                "the root-package check fails {n} times on used converters, and should fail once"
            ));
        }
        let r = s.update("cycle-a-l2b", &[]);
        s.fails(
            &r,
            &["which the converter l1 consumes, is reached through the cycle l3, l1, l2b, so by more than one path"],
        );
        s.edit(
            "testdata/top0/base.txtar",
            "delete l1's cases, which no package writes now",
            |a| {
                drop_sections("out/l1/rust/")(a);
                drop_sections("via/l1/rust/")(a);
            },
        );
        let r = s.update("cycle-a-l2b-no-l1", &[]);
        s.passes(&r);
        let r = s.normal("cycle-a-l2b-no-l1", &[]);
        s.passes(&r);
        let r = s.run("b", "cycle-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}
