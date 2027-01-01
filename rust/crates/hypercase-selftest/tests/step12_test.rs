// Ported from github.com/sdboyer/hypercase/step12_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 12: hypotheses, over the fixtures of
//! [`hypercase_selftest::fixtures::hypotheses`].

mod common;

use std::any::type_name;

use common::*;
use hypercase::archive::{
    self, Archive, DECLINED, DELETE, IN, InputId, OUTCOME_FILE, Section, TestId, parse_member,
};
use hypercase::internal::registry;
use hypercase::internal::root::parse_package;
use hypercase::toolchain::{LANG, ROOT_POSSESSIVE, TEST_FILES, UPDATE_ORDER};
use hypercase::{Hypothesis, Prediction};
use hypercase_selftest::fixtures::hypotheses::{
    CELLS_SPELLING, CELLS_TYPE, HYP_PARSED_SPELLING, HYP_PARSED_TYPE,
};
use hypercase_selftest::sandbox::{drop_sections, insert, rust_registry, set};

const CIRCULAR_FINDINGS: &str = "testdata/hypercase/rust/_top/checks/circular.txt";
const STATED_FINDINGS: &str = "testdata/hypercase/rust/_top/checks/circular-stated.txt";
const TWICE_SHEET: &str = "testdata/cells/twice.txtar";
const INTEREST: &str = "testdata/cells/interest.txtar";

fn text(data: Vec<u8>) -> String {
    String::from_utf8(data).expect("UTF-8 text")
}

/// Checks a diff adds each line in `added` and removes each in `removed`,
/// and changes no other line. Go: diffHas.
fn diff_has(s: &mut Sandbox, d: &str, added: &[String], removed: &[String]) {
    let (mut got_added, mut got_removed) = (Vec::new(), Vec::new());
    for l in d.split('\n') {
        if l.starts_with("+++") || l.starts_with("---") {
        } else if let Some(l) = l.strip_prefix('+') {
            got_added.push(l.to_owned());
        } else if let Some(l) = l.strip_prefix('-') {
            got_removed.push(l.to_owned());
        }
    }
    let (mut added, mut removed) = (added.to_vec(), removed.to_vec());
    added.sort();
    removed.sort();
    got_added.sort();
    got_removed.sort();
    if got_added != added || got_removed != removed {
        s.error(format!(
            "the diff adds {got_added:?} and removes {got_removed:?}, and should add {added:?} and remove {removed:?}:\n{d}"
        ));
    }
}

/// Checks a run didn't skip the node at `path`, as Go's tests check that
/// the output lacks its `--- SKIP` line.
fn not_skipped(s: &mut Sandbox, r: &Run, path: &str) {
    if r.status(path) == Some(Status::Skip) {
        s.error(format!(
            "{path} is skipped, and shouldn't be:\n{}",
            r.output
        ));
    }
}

/// The closing of a hypothesis an update skips, since a registry yet to be
/// written may settle it, as the Rust run words it: Go's "The module's
/// update runs packages at once, so another package's update may yet
/// write", through the toolchain's facts.
fn later() -> String {
    format!(
        ".\nThe {} update {} the registry that settles it, and this update writes no findings for the hypothesis. An update evaluates it once the registries settle it, and until then a normal run fails on it.",
        ROOT_POSSESSIVE.rust, UPDATE_ORDER.rust
    )
}

/// An update evaluates each hypothesis as the test checks/<name>, once the
/// package's hypercases have run, and writes its findings: the polarity of every
/// input under the corpus root, with where it came from, and each hypercase
/// that breaks a prediction. circular classifies by statements and by its
/// predicate over parse's product, and each polarity the predicate gave
/// names parse; circular-stated classifies by statements alone. negative's
/// parse fails, a known gap, so the predicate classifies neither it nor
/// its looped variant, and its resolve is stopped at parse, which breaks
/// the prediction of an anti-P input's resolve: a violation whose line
/// names the gap. The registry records the property, each hypothesis's
/// predictions, and circular's predicate with its path. A normal run
/// passes.
#[test]
fn test_hypothesis() {
    run("TestHypothesis", || {
        let mut s = sandbox("TestHypothesis", "hypotheses");
        let u = s.update("hyp", &[]);
        s.passes(&u);
        s.result(&u, "checks/circular", Status::Pass);
        s.result(&u, "checks/circular-stated", Status::Pass);
        s.cat(CIRCULAR_FINDINGS);
        s.cat(STATED_FINDINGS);
        let want = r#"polarity cells/interest/perturbation/looped/rust: P, by the predicate through parse
polarity cells/interest: P, by the predicate through parse
polarity cells/loop/perturbation/looped/rust: P, by the predicate through parse
polarity cells/loop: P, stated and by the predicate through parse
polarity cells/missing/perturbation/looped/rust: P, by the predicate through parse
polarity cells/missing: neither, by the predicate through parse
polarity cells/negative/perturbation/looped/rust: unclassified; the input stopped at parse before the predicate (known gap: cells/negative/perturbation/looped/rust parse)
polarity cells/negative: anti-P, stated; the input stopped at parse before the predicate (known gap: cells/negative parse)
polarity cells/twice/perturbation/looped/rust: P, by the predicate through parse
polarity cells/twice/variant/cycle: P, stated and by the predicate through parse
polarity cells/twice: anti-P, stated and by the predicate through parse
violation cells/negative resolve: predicted "passed" for anti-P, stated; committed "stopped parse" (known gap: cells/negative parse)
"#;
        let got = text(s.read(CIRCULAR_FINDINGS));
        if got != want {
            s.error(format!("circular's findings are:\n{got}\nwant:\n{want}"));
        }
        let want = r#"polarity cells/interest/perturbation/looped/rust: unclassified
polarity cells/interest: unclassified
polarity cells/loop/perturbation/looped/rust: unclassified
polarity cells/loop: P, stated
polarity cells/missing/perturbation/looped/rust: unclassified
polarity cells/missing: unclassified
polarity cells/negative/perturbation/looped/rust: unclassified
polarity cells/negative: anti-P, stated
polarity cells/twice/perturbation/looped/rust: unclassified
polarity cells/twice/variant/cycle: P, stated
polarity cells/twice: anti-P, stated
violation cells/negative resolve: predicted "passed" for anti-P, stated; committed "stopped parse" (known gap: cells/negative parse)
"#;
        let got = text(s.read(STATED_FINDINGS));
        if got != want {
            s.error(format!(
                "circular-stated's findings are:\n{got}\nwant:\n{want}"
            ));
        }
        let reg = text(s.read("testdata/hypercase/rust/_top/registry.json"));
        for want in [
            "\"properties\": [\n    {\n      \"name\": \"circular\",\n      \"description\": \"Some cell refers back to itself, directly or through other cells.\"\n    }\n  ],".to_owned(),
            format!("\"hypothesis\": {{\n        \"property\": \"circular\",\n        \"predicate\": {{\n          \"description\": \"P where the parsed formulas make a cycle; neither where they make none and refer to a missing cell; anti-P otherwise.\",\n          \"consumes\": {{\n            \"spelling\": \"{HYP_PARSED_SPELLING}\",\n            \"path\": \"{HYP_PARSED_TYPE}\"\n          }},\n          \"corpora\": [\n            \"cells\"\n          ],\n          \"paths\": [\n            {{\n              \"corpus\": \"cells\",\n              \"morphisms\": [\n                \"parse\"\n              ]\n            }}\n          ]\n        }},"),
            "{\n            \"test\": \"resolve\",\n            \"p\": \"passed; codes S201\",\n            \"antiP\": \"passed\",\n            \"sameOutcome\": false\n          }".to_owned(),
            "{\n            \"test\": \"format\",\n            \"p\": \"\",\n            \"antiP\": \"\",\n            \"sameOutcome\": true\n          }".to_owned(),
            "\"hypothesis\": {\n        \"property\": \"circular\",\n        \"predicate\": null,".to_owned(),
        ] {
            if !reg.contains(&want) {
                s.error(format!("the registry lacks {want:?}:\n{reg}"));
            }
        }
        let r = s.normal("hyp", &[]);
        s.passes(&r);
        s.done();
    });
}

/// Removes, from an archive, each error resolve no longer gives once it
/// accepts a sheet with a cycle: every out/resolve/rust/error.txt but those of
/// a missing cell.
fn drop_cycle_errors(a: &mut Archive) {
    a.sections.retain(|sec| {
        !sec.name.ends_with("out/resolve/rust/error.txt")
            || String::from_utf8_lossy(&sec.data).contains("lacks")
    });
}

/// resolve accepts a sheet with a cycle, a break no test's own check sees
/// once an update has written its outcomes. The update fails only over
/// the errors it no longer writes, which it leaves for a person to delete;
/// once they are, it passes, and so does the normal run after it. Between
/// the commit before the break and the commit after it, each findings file
/// gains a violation of resolve's and of evaluate's predictions for each
/// input with a cycle that each classifies P, and nothing else moves: each
/// line names the input, the test, the outcome predicted, the polarity it
/// was predicted for and where that came from, and the outcome committed.
#[test]
fn test_hypothesis_violation() {
    run("TestHypothesisViolation", || {
        let mut s = sandbox("TestHypothesisViolation", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        s.commit("the corpus, with resolve refusing a sheet with a cycle");
        let r = s.update("hyp-resolve-accepts", &[]);
        s.fails(
            &r,
            &["out/resolve/error.txt records an error, but the run has none."],
        );
        for f in ["loop", "interest", "missing", "twice"] {
            s.edit(
                &format!("testdata/cells/{f}.txtar"),
                "delete the errors resolve no longer gives",
                drop_cycle_errors,
            );
        }
        let r = s.update("hyp-resolve-accepts", &[]);
        s.passes(&r);
        let r = s.normal("hyp-resolve-accepts", &[]);
        s.passes(&r);
        s.commit("resolve accepts a sheet with a cycle");
        let mut added = Vec::new();
        for (input, sources) in [
            ("cells/interest", "by the predicate through parse"),
            (
                "cells/interest/perturbation/looped/rust",
                "by the predicate through parse",
            ),
            ("cells/loop", "stated and by the predicate through parse"),
            (
                "cells/loop/perturbation/looped/rust",
                "by the predicate through parse",
            ),
            (
                "cells/missing/perturbation/looped/rust",
                "by the predicate through parse",
            ),
            (
                "cells/twice/perturbation/looped/rust",
                "by the predicate through parse",
            ),
            (
                "cells/twice/variant/cycle",
                "stated and by the predicate through parse",
            ),
        ] {
            added.push(format!(
                "violation {input} evaluate: predicted \"stopped resolve\" for P, {sources}; committed \"passed\""
            ));
            added.push(format!(
                "violation {input} resolve: predicted \"passed; codes S201\" for P, {sources}; committed \"passed\""
            ));
        }
        for input in ["cells/loop", "cells/twice/variant/cycle"] {
            added.push(format!(
                "violation {input} evaluate: predicted \"stopped resolve\" for P, stated; committed \"passed\""
            ));
            added.push(format!(
                "violation {input} resolve: predicted \"passed; codes S201\" for P, stated; committed \"passed\""
            ));
        }
        let d = s.findings_diff();
        diff_has(&mut s, &d, &added, &[]);
        s.done();
    });
}

/// format's probe says no to a sheet whose first formula refers only to
/// its own cell, which looped makes of each base with a formula. Over the
/// pair of twice, anti-P, and its looped variant, P, format's outcome is
/// no longer the same, which breaks circular's SameOutcome; over loop's,
/// both P, it predicts nothing. The violation's line gives both
/// polarities, where each came from, and both committed outcomes.
#[test]
fn test_hypothesis_pair() {
    run("TestHypothesisPair", || {
        let mut s = sandbox("TestHypothesisPair", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        s.commit("the corpus, with format running on every sheet with a formula");
        let r = s.update("hyp-format-skips", &[]);
        s.fails(
            &r,
            &["perturbation/looped/out/format/formulas.txt is recorded, and format's probe says the input isn't for it: a cell refers to itself"],
        );
        for f in ["loop", "interest", "missing", "twice"] {
            s.edit(
                &format!("testdata/cells/{f}.txtar"),
                "delete what format no longer writes",
                drop_sections("perturbation/looped/rust/out/format/rust/"),
            );
        }
        let r = s.update("hyp-format-skips", &[]);
        s.passes(&r);
        s.commit("format skips a sheet whose first formula refers to itself");
        let d = s.findings_diff();
        diff_has(
            &mut s,
            &d,
            &["violation cells/twice/perturbation/looped/rust format: predicted the base's outcome over a pair, the base anti-P, stated and by the predicate through parse, and this input P, by the predicate through parse; the base committed \"passed\", and this input \"skipped a cell refers to itself\"".to_owned()],
            &[],
        );
        s.done();
    });
}

/// A hypercase on a perturbation's variant that a gap marks is a known gap to a
/// hypothesis, whose line names the variant. Here a gap marks twice's
/// looped variant, and format's probe says no to it, as in
/// TestHypothesisPair, so the violation of circular's SameOutcome names the
/// gap. Go: TestHypothesisVariantGap.
#[test]
fn test_hypothesis_variant_gap() {
    run("TestHypothesisVariantGap", || {
        let mut s = sandbox("TestHypothesisVariantGap", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        s.edit(
            "testdata/cells/twice.txtar",
            "a gap marks twice's looped variant",
            insert(
                "gaps",
                "perturbation/looped/rust * looped makes a cycle of one formula, which no sheet of twice's has. Waits on sheets#14.\n",
                "out/",
            ),
        );
        let r = s.normal("hyp", &[]);
        s.passes(&r);
        s.commit("the corpus, with a gap that marks twice's looped variant");
        let r = s.update("hyp-format-skips", &[]);
        s.fails(
            &r,
            &["perturbation/looped/out/format/formulas.txt is recorded, and format's probe says the input isn't for it: a cell refers to itself"],
        );
        for f in ["loop", "interest", "missing", "twice"] {
            s.edit(
                &format!("testdata/cells/{f}.txtar"),
                "delete what format no longer writes",
                drop_sections("perturbation/looped/rust/out/format/rust/"),
            );
        }
        let r = s.update("hyp-format-skips", &[]);
        s.passes(&r);
        s.commit("format skips a sheet whose first formula refers to itself");
        let d = s.findings_diff();
        diff_has(
            &mut s,
            &d,
            &["violation cells/twice/perturbation/looped/rust format: predicted the base's outcome over a pair, the base anti-P, stated and by the predicate through parse, and this input P, by the predicate through parse; the base committed \"passed\", and this input \"skipped a cell refers to itself\" (known gap: cells/twice/perturbation/looped/rust)".to_owned()],
            &[],
        );
        s.done();
    });
}

/// Question 2's scenario: parse drops a reference a * follows, so
/// interest's cycle, through B1's product, is gone, and resolve accepts
/// the sheet. The predicate reads parse's product, so it follows the bug:
/// interest is anti-P to it, and resolve's outcome is what circular
/// predicts of an anti-P input, so no violation moves. The polarity line
/// moves, naming parse, which is where the diff between the two commits
/// shows the bug. circular-stated, which reads no morphism, doesn't move.
/// Where interest states circular, the statement and the predicate
/// disagree, and the hypothesis fails every run, naming parse.
#[test]
fn test_hypothesis_provenance() {
    run("TestHypothesisProvenance", || {
        let mut s = sandbox("TestHypothesisProvenance", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        s.commit("the corpus, with parse reading every reference");
        let stated = s.read(STATED_FINDINGS);
        let r = s.update("hyp-parse-drops", &[]);
        s.fails(
            &r,
            &["out/resolve/error.txt records an error, but the run has none."],
        );
        s.edit(
            INTEREST,
            "delete the error resolve no longer gives",
            drop_sections("out/resolve/rust/error.txt"),
        );
        let r = s.update("hyp-parse-drops", &[]);
        s.passes(&r);
        s.commit("parse drops a reference a * follows");
        let d = s.findings_diff();
        diff_has(
            &mut s,
            &d,
            &["polarity cells/interest: anti-P, by the predicate through parse".to_owned()],
            &["polarity cells/interest: P, by the predicate through parse".to_owned()],
        );
        s.same(STATED_FINDINGS, &stated);

        s.edit(
            INTEREST,
            "state what the sheet has",
            insert(archive::PROPERTIES, "circular\n", "out/"),
        );
        let disagree = "the hypothesis circular fails: its sources disagree:\n  cells/interest states circular, and the predicate through parse says anti-P\nA statement and the predicate are two ways of knowing one fact about an input. Fix the code on the predicate's path, the predicate, or the statement.\nAn update writes no findings.";
        let r = s.normal("hyp-parse-drops", &[]);
        s.fails(&r, &[disagree]);
        let findings = s.read(CIRCULAR_FINDINGS);
        let u = s.update("hyp-parse-drops", &[]);
        s.fails(&u, &[disagree]);
        s.result(&u, "checks/circular-stated", Status::Pass);
        s.same(CIRCULAR_FINDINGS, &findings);
        s.done();
    });
}

/// Nothing labels a test P, anti-P or neutral. A prediction names its test
/// and what it predicts of the hypercases of P inputs, of anti-P inputs, and of
/// pairs, and the registry records just that: a test polarity has no field
/// to be written in. Go's test lists each struct's fields by reflection;
/// here each pattern below names every field, with no `..`, so a field
/// added to any of the four fails to compile.
#[test]
fn test_no_test_polarity() {
    let _ = |h: Hypothesis| {
        let Hypothesis {
            name: _,
            description: _,
            property: _,
            predicate: _,
            predictions: _,
        } = h;
    };
    let _ = |p: Prediction| {
        let Prediction {
            test: _,
            p: _,
            anti_p: _,
            same_outcome: _,
        } = p;
    };
    let _ = |h: registry::Hypothesis| {
        let registry::Hypothesis {
            property: _,
            predicate: _,
            predictions: _,
        } = h;
    };
    let _ = |p: registry::Prediction| {
        let registry::Prediction {
            test: _,
            p: _,
            anti_p: _,
            same_outcome: _,
        } = p;
    };
}

/// Registration refuses a property or a hypothesis that can't be
/// evaluated, naming it and what to change.
///
/// A property's, a hypothesis's and a prediction's test's names are
/// archive::Names, which Name::new refuses naming the rule, and neither the
/// name nor what it names. Go's hyp-no-property and hyp-no-classify leave
/// out a hypothesis's property and a predicate's function, which don't
/// compile here, as compile_fail doctests of hypercase's shapes show, and
/// rules of the rewrite table drop their runs from the transcript.
#[test]
fn test_hypothesis_refusals() {
    run("TestHypothesisRefusals", || {
        let mut s = sandbox("TestHypothesisRefusals", "hypotheses");
        let bad_name = "hypercase: the name breaks the naming rule";
        for (reg, want) in [
            ("hyp-property-bad-name", bad_name),
            (
                "hyp-property-twice",
                "hypercase: two properties are named circular. Register each property once.",
            ),
            ("hyp-bad-name", bad_name),
            (
                "hyp-no-predictions",
                "hypercase: the hypothesis circular has no predictions, so it predicts nothing. Give it a Prediction for each test it makes a claim about.",
            ),
            ("hyp-bad-test", bad_name),
            (
                "hyp-test-twice",
                "hypercase: the hypothesis circular has two predictions of resolve. Give it one Prediction per test, with all it predicts of that test's hypercases.",
            ),
            (
                "hyp-predicts-none",
                "hypercase: the hypothesis circular's prediction of resolve predicts nothing. Give it the outcome of a P input's hypercase, of an anti-P input's, or SameOutcome.",
            ),
            (
                "hyp-no-outcome",
                "hypercase: the hypothesis circular's prediction of resolve has the P outcome \"accepted\", which is no outcome: ",
            ),
            (
                "hyp-reads",
                "hypercase: the hypothesis circular's prediction of resolve has the AntiP outcome \"passed; reads circular\", which is no outcome: it predicts the flaws the test reads, circular, and a prediction is of the state, detail and codes alone.",
            ),
            (
                "hyp-contradicts",
                "hypercase: the hypothesis circular's prediction of format predicts \"passed\" of a P input's hypercase and \"skipped no formulas\" of an anti-P input's, and SameOutcome, which contradicts them on every pair. Drop SameOutcome, or predict one outcome of both.",
            ),
            (
                "hyp-twice",
                "hypercase: two hypotheses are named circular-stated. Hypothesis names are unique per package; rename one.",
            ),
            (
                "hyp-check-and-hypothesis",
                "hypercase: a corpus check and a hypothesis are named circular-stated. Their findings share checks/ in the package's harness directory, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one.",
            ),
            (
                "hyp-two-predicates",
                "hypercase: the hypotheses circular and loops both classify inputs by a predicate for the property circular. A corpus root has one predicate per property, so an input's polarity is one fact: give the predicate to one hypothesis, and let the other classify by statements.",
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[want]);
            s.no_results(&r);
        }
        s.done();
    });
}

/// Once registration is over, a run fails before any hypercase runs on a
/// hypothesis whose property the package doesn't register, or registers
/// with another description, and on a hypothesis, predicate or property
/// with no description, beside the check of descriptions.
#[test]
fn test_hypothesis_relations() {
    run("TestHypothesisRelations", || {
        let mut s = sandbox("TestHypothesisRelations", "hypotheses");
        let r = s.normal("hyp-unregistered-property", &[]);
        s.fails(
            &r,
            &["the hypothesis circular-stated classifies inputs by the property circular, and the package registers no property of that name.\nRegister the property."],
        );
        let r = s.normal("hyp-other-description", &[]);
        s.fails(
            &r,
            &["the hypothesis circular-stated classifies inputs by a property named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and give it to the hypothesis."],
        );
        let r = s.normal("hyp-no-descriptions", &[]);
        s.fails(
            &r,
            &[
                "the hypothesis circular has no description.",
                "the hypothesis circular's predicate has no description.",
                "the property circular has no description.",
            ],
        );
        if r.status("cells") == Some(Status::Pass) {
            s.error(format!("cells passed, and shouldn't:\n{}", r.output));
        }
        s.none_below(&r, "cells", Status::Pass);
        s.done();
    });
}

/// A hypothesis that can't be evaluated fails every run, updates included,
/// and an update then writes no findings for it: a predicate that errs or
/// panics, naming each input and the morphisms it followed; a hypothesis
/// that classifies no input P or anti-P; a predicted stopped morphism on
/// none of the predicted test's paths, where the package registers the
/// test. So does a statement the predicate's neither disagrees with, and an
/// input whose test ran and ended before the predicate. A prediction of a
/// test no hypercase under the corpus root is of, and no package registers,
/// fails a normal run, and an update skips it, unless the hypothesis fails
/// otherwise too. The findings of a hypothesis the package no longer
/// registers are a stale entry, which a normal run fails on, and an update
/// deletes. A predicate over a type nothing reaches fails the run before
/// any hypercase runs. A predicate over the corpus type follows no
/// morphism, and its polarities say so.
///
/// Go's hyp-predicate-no-polarity gives a polarity that is none of the
/// three, which no Polarity is here, as a compile_fail doctest of
/// hypercase's shapes shows, and a rule of the rewrite table drops its
/// runs from the transcript.
#[test]
fn test_hypothesis_failures() {
    run("TestHypothesisFailures", || {
        let mut s = sandbox("TestHypothesisFailures", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        let findings = s.read(CIRCULAR_FINDINGS);
        // An input whose test ran and ended before the predicate fails the
        // hypothesis, which a filter and --skip, keeping the test from
        // running, don't.
        let r = s.normal("hyp-looped-fails", &[]);
        s.fails(
            &r,
            &[
                "looped failed on the base: looped: can't loop",
                "the hypothesis circular fails: the predicate didn't classify cells/interest/perturbation/looped/rust, cells/loop/perturbation/looped/rust, cells/missing/perturbation/looped/rust, cells/negative/perturbation/looped/rust and cells/twice/perturbation/looped/rust: their subtests ran, and ended before the predicate could. Fix what the subtests report.\nAn update writes no findings.",
            ],
        );
        not_skipped(&mut s, &r, "checks/circular");
        for (reg, want) in [
            (
                "hyp-predicate-errs",
                "the hypothesis circular fails: its predicate can't classify every input:\n  on cells/interest, the predicate through parse failed: can't follow the cycle\n",
            ),
            (
                "hyp-predicate-panics",
                "the hypothesis circular fails: its predicate can't classify every input:\n  on cells/interest, the predicate through parse panicked: predicate boom\n",
            ),
            // The package registers resolve and wrote its registry, so no
            // other package's update can settle this. P and anti-P predict
            // alike, and the message says it once.
            (
                "hyp-stopped-off-path",
                "the hypothesis circular fails: it predicts \"stopped format\" of resolve, and format is on none of resolve's paths.\nAn update writes no findings.",
            ),
            // Nor can it settle a test the package registers that no hypercase
            // is of, here over a corpus with no archive.
            (
                "hyp-own-unknown",
                "the hypothesis circular fails: it predicts the outcomes of tally, and no rust hypercase under the corpus root is of a test of that name.\nAn update writes no findings.",
            ),
            // A fault another package can settle doesn't spare one it
            // can't.
            (
                "hyp-mixed",
                "the hypothesis circular fails: it predicts the outcomes of calc, and no rust hypercase under the corpus root is of a test of that name; it predicts \"stopped format\" of resolve, and format is on none of resolve's paths.\nAn update writes no findings.",
            ),
        ] {
            for update in [false, true] {
                let r = s.run("", reg, update, &[]);
                s.fails(&r, &[want]);
            }
            s.same(CIRCULAR_FINDINGS, &findings);
        }
        // A registration without circular leaves its findings a stale
        // entry, which the normal run fails on, and the update deletes.
        let none = "the hypothesis first-row-empty fails: it classifies no input as P or anti-P for first-row-empty, so it predicts nothing. State the property in some input's properties section, or give the hypothesis a predicate.\nAn update writes no findings.";
        let r = s.normal("hyp-classifies-none", &[]);
        s.fails(
            &r,
            &[
                none,
                "testdata/hypercase/rust/_top/checks/circular.txt is left by an update, and no update of the package writes it any longer: the package registers no corpus check, hypothesis or cross-check circular.",
            ],
        );
        let r = s.update("hyp-classifies-none", &[]);
        s.fails(&r, &[none]);
        if s.exists(CIRCULAR_FINDINGS) {
            s.error(format!("the update left {CIRCULAR_FINDINGS}"));
        }
        let r = s.update("hyp", &[]);
        s.passes(&r);
        s.same(CIRCULAR_FINDINGS, &findings);
        // A predicted test no hypercase is of, and no package registers, fails a
        // normal run. An update skips the hypothesis, since another package
        // may write the test's registry later in the update, but not when
        // the hypothesis fails otherwise too.
        let refused = "it predicts the outcomes of calc, and no rust hypercase under the corpus root is of a test of that name";
        let r = s.normal("hyp-unknown-test", &[]);
        s.fails(
            &r,
            &[&format!(
                "the hypothesis circular fails: {refused}.\nAn update writes no findings."
            )],
        );
        let r = s.update("hyp-unknown-test", &[]);
        s.passes(&r);
        s.result(&r, "checks/circular", Status::Skip);
        s.contains(
            &r,
            &[&format!(
                "the hypothesis circular can't be evaluated yet: {refused}{}",
                later()
            )],
        );
        s.same(CIRCULAR_FINDINGS, &findings);
        let r = s.update("hyp-unknown-test-panics", &[]);
        s.fails(
            &r,
            &["the hypothesis circular fails: its predicate can't classify every input:\n  on cells/interest, the predicate through parse panicked: predicate boom\n"],
        );
        s.edit(
            "testdata/cells/missing.txtar",
            "state circular of a sheet whose formulas make no cycle",
            insert(archive::PROPERTIES, "circular\n", "out/"),
        );
        let r = s.normal("hyp", &[]);
        s.fails(
            &r,
            &["the hypothesis circular fails: its sources disagree:\n  cells/missing states circular, and the predicate through parse says neither\n"],
        );
        s.edit(
            "testdata/cells/missing.txtar",
            "take the statement back",
            drop_sections(archive::PROPERTIES),
        );
        let r = s.normal("hyp-predicate-unreached", &[]);
        s.fails(
            &r,
            &[&format!(
                "the predicate of the hypothesis circular consumes {}, which no registered corpus type reaches.",
                hypercase_selftest::fixtures::hypotheses::HYP_ERROR_TYPE
            )],
        );

        let r = s.update("hyp-predicate-cells", &[]);
        s.passes(&r);
        s.cat(CIRCULAR_FINDINGS);
        let got = text(s.read(CIRCULAR_FINDINGS));
        for want in [
            "polarity cells/loop/perturbation/looped/rust: P, by the predicate\n",
            "polarity cells/twice: anti-P, stated and by the predicate\n",
            // The predicate over the corpus type reads negative, where
            // parse stops.
            "polarity cells/negative: anti-P, stated and by the predicate\n",
        ] {
            if !got.contains(want) {
                s.error(format!("the findings lack {want:?}:\n{got}"));
            }
        }
        s.done();
    });
}

/// Under a filter or --skip, a hypothesis whose predicate didn't classify
/// every input, since their hypercases didn't run, is skipped, saying why, and
/// leaves its findings as they are. One that classifies by statements
/// alone is evaluated from the committed files.
///
/// Go's `-test.run=TestCorpus/(cells|checks)/(twice|circular)` selects by
/// a pattern per level; the harness here takes one filter and a --skip per
/// name, so the run skips the inputs the pattern leaves out, as the rewrite
/// table's selections say.
#[test]
fn test_hypothesis_run_filter() {
    run("TestHypothesisRunFilter", || {
        let mut s = sandbox("TestHypothesisRunFilter", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        let findings = s.read(CIRCULAR_FINDINGS);
        let only = [
            "--skip",
            "cells/interest",
            "--skip",
            "cells/loop",
            "--skip",
            "cells/missing",
            "--skip",
            "cells/negative",
        ];
        let r = s.normal("hyp", &only);
        s.passes(&r);
        s.result(&r, "checks/circular", Status::Skip);
        s.contains(
            &r,
            &["the hypothesis circular classifies inputs by its predicate, and the hypercases of cells/interest, cells/interest/perturbation/looped/rust, cells/loop, cells/loop/perturbation/looped/rust, cells/missing, cells/missing/perturbation/looped/rust, cells/negative and cells/negative/perturbation/looped/rust didn't run, so the predicate didn't classify them. A run that runs every hypercase evaluates it."],
        );
        s.result(&r, "checks/circular-stated", Status::Pass);
        let r = s.update("hyp", &only);
        s.passes(&r);
        s.same(CIRCULAR_FINDINGS, &findings);
        let r = s.normal("hyp", &["--skip", "cells/negative"]);
        s.passes(&r);
        s.result(&r, "checks/circular", Status::Skip);
        s.contains(
            &r,
            &["the hypothesis circular classifies inputs by its predicate, and the hypercases of cells/negative and cells/negative/perturbation/looped/rust didn't run, so the predicate didn't classify them. A run that runs every hypercase evaluates it."],
        );
        s.result(&r, "checks/circular-stated", Status::Pass);
        let r = s.update("hyp", &["--skip", "cells/negative"]);
        s.passes(&r);
        s.same(CIRCULAR_FINDINGS, &findings);
        s.done();
    });
}

/// The root-package check refuses a statement of a property no registry
/// under the corpus root lists.
#[test]
fn test_hypothesis_root_check() {
    run("TestHypothesisRootCheck", || {
        let mut s = sandbox("TestHypothesisRootCheck", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        s.edit(
            TWICE_SHEET,
            "state a property nothing registers",
            set("variant/cycle/properties", "circular\nanti dangling\n"),
        );
        let r = s.normal("hyp", &[]);
        s.fails(
            &r,
            &["testdata/cells/twice.txtar: variant/cycle/properties states anti dangling, and no registry under the workspace-root corpus lists a property of that name.\nDeclare the property, or correct the line."],
        );
        s.done();
    });
}

/// Checks the update wrote no findings for each hypothesis it skipped.
fn not_written(s: &mut Sandbox, names: &[&str]) {
    for name in names {
        if s.exists(&format!("testdata/hypercase/rust/_top/checks/{name}.txt")) {
            s.error(format!(
                "the update wrote {name}'s findings, though it skipped {name}"
            ));
        }
    }
}

/// The workspace's update runs packages one after another, so the root
/// package's hypotheses can read ./b's registry before ./b's update writes
/// it. An update skips a hypothesis whose every fault a registry yet to be
/// written may settle, and once ./b's update writes it, an update
/// evaluates the hypothesis. shown predicts show, which no hypercase is of
/// while ./b's registry is missing. rowed classifies only rows/two, which
/// states it, in testdata/rows/, which only ./b's count tests, so it
/// classifies none while no registry has a test over that corpus: ./b's is
/// missing, then stale, from when count ran over cells. shown-parsed
/// predicts show stopped at parse, which the stale registry has on none of
/// show's paths. A hypothesis that classifies no input fails an update
/// where no input of no hypercase would be classified, and the update skips
/// it, and a normal run fails on it, where one would be. An archive below
/// the directory of a corpus a test runs over is none of these: the run
/// refuses its directory, and no check runs.
#[test]
fn test_hypothesis_unsettled() {
    run("TestHypothesisUnsettled", || {
        let mut s = sandbox("TestHypothesisUnsettled", "hypotheses-shared");
        s.write(
            "testdata/rows/two.txtar",
            b"Two rows, and the input states rowed.\n-- in/rows/r1 --\n1\n-- in/rows/r2 --\n2\n-- properties --\nrowed\n",
            "a corpus only ./b tests",
        );
        let r = s.run("b", "hyp-b-rows", true, &[]);
        s.passes(&r);
        let reg = s.read("testdata/hypercase/rust/b/registry.json");
        s.remove_all(
            "testdata/hypercase/rust/b",
            "./b's update hasn't written its harness directory yet",
        );
        let later = later();
        let no_rows = "it classifies no input as P or anti-P for rowed, so it predicts nothing, and rows/two, which it would classify, is an input no rust test runs over, since no rust registry has a test over testdata/rows/. Register a test over the corpus, or run the update that writes its registry";
        let r = s.update("hyp-unsettled", &[]);
        s.passes(&r);
        s.result(&r, "checks/shown", Status::Skip);
        s.result(&r, "checks/rowed", Status::Skip);
        s.contains(
            &r,
            &[
                &format!("the hypothesis shown can't be evaluated yet: it predicts the outcomes of show, and no rust hypercase under the corpus root is of a test of that name{later}"),
                &format!("the hypothesis rowed can't be evaluated yet: it predicts the outcomes of count, and no rust hypercase under the corpus root is of a test of that name; {no_rows}{later}"),
            ],
        );
        not_written(&mut s, &["shown", "shown-parsed", "rowed"]);
        // ./b's registry from before show ran through parse, and before
        // count ran over testdata/rows/ rather than consuming the corpus
        // type of testdata/cells/.
        let mut stale = text(reg.clone());
        for (old, new, n) in [
            // show's path
            (
                "\"morphisms\": [\n            \"parse\"\n          ]".to_owned(),
                "\"morphisms\": []".to_owned(),
                1,
            ),
            // count's corpus, and its path's
            ("\"rows\"".to_owned(), "\"cells\"".to_owned(), 2),
            // count's input
            (
                format!("\"spelling\": \"{}\"", registry::RAW_INPUT),
                format!("\"spelling\": \"{CELLS_SPELLING}\""),
                1,
            ),
            (
                format!("\"path\": \"{}\"", type_name::<archive::View>()),
                format!("\"path\": \"{CELLS_TYPE}\""),
                1,
            ),
        ] {
            let got = stale.matches(&old).count();
            assert_eq!(
                got,
                n,
                "./b's registry has {got} of {old}, not {n}:\n{}",
                text(reg.clone())
            );
            stale = stale.replace(&old, &new);
        }
        s.write(
            "testdata/hypercase/rust/b/registry.json",
            stale.as_bytes(),
            "./b's registry from before show ran through parse, and count over testdata/rows/",
        );
        let r = s.update("hyp-unsettled", &[]);
        s.passes(&r);
        s.result(&r, "checks/shown-parsed", Status::Skip);
        s.result(&r, "checks/rowed", Status::Skip);
        s.contains(
            &r,
            &[
                &format!("the hypothesis shown-parsed can't be evaluated yet: it predicts \"stopped parse\" of show, and parse is on none of show's paths{later}"),
                &format!("the hypothesis rowed can't be evaluated yet: {no_rows}{later}"),
            ],
        );
        not_written(&mut s, &["shown-parsed", "rowed"]);
        let r = s.normal("hyp-unsettled", &[]);
        s.fails(
            &r,
            &[&format!(
                "the hypothesis rowed fails: {no_rows}.\nAn update writes no findings."
            )],
        );
        let r = s.run("b", "hyp-b-rows", true, &[]);
        s.passes(&r);
        let r = s.update("hyp-unsettled", &[]);
        s.passes(&r);
        for name in ["shown", "shown-parsed", "rowed"] {
            s.cat(&format!("testdata/hypercase/rust/_top/checks/{name}.txt"));
        }
        let r = s.normal("hyp-unsettled", &[]);
        s.passes(&r);
        // Where every corpus's archives are inputs of hypercases, classifying no
        // input fails an update.
        let none =
            "it classifies no input as P or anti-P for first-row-empty, so it predicts nothing";
        let r = s.update("hyp-unsettled-none", &[]);
        s.fails(
            &r,
            &[&format!("the hypothesis first-row-empty fails: {none}. State the property in some input's properties section, or give the hypothesis a predicate.\nAn update writes no findings.")],
        );
        // So it does where a corpus no test runs over has archives that
        // state nothing: no registry yet to be written can change what the
        // hypothesis classifies.
        s.write(
            "testdata/grid/one.txtar",
            b"An input of a corpus no test runs over.\n-- in/do/a --\nx\n",
            "a corpus no test runs over",
        );
        let r = s.update("hyp-unsettled-none", &[]);
        s.fails(
            &r,
            &[&format!("the hypothesis first-row-empty fails: {none}. State the property in the properties section of an input a rust test runs over, or give the hypothesis a predicate: no rust registry has a test over testdata/grid/, so its archives are inputs no rust test runs over.\nAn update writes no findings.")],
        );
        // Where one of them states the property, a registry yet to be
        // written may make it a hypercase, so an update skips the hypothesis,
        // and a normal run fails on it.
        s.write(
            "testdata/grid/one.txtar",
            b"An input of a corpus no test runs over.\n-- in/do/a --\nx\n-- properties --\nfirst-row-empty\n",
            "state first-row-empty",
        );
        let grid = format!(
            "{none}, and grid/one, which it would classify, is an input no rust test runs over, since no rust registry has a test over testdata/grid/. Register a test over the corpus, or run the update that writes its registry"
        );
        let r = s.update("hyp-unsettled-none", &[]);
        s.passes(&r);
        s.result(&r, "checks/first-row-empty", Status::Skip);
        s.contains(
            &r,
            &[&format!(
                "the hypothesis first-row-empty can't be evaluated yet: {grid}{later}"
            )],
        );
        not_written(&mut s, &["first-row-empty"]);
        let r = s.normal("hyp-unsettled-none", &[]);
        s.fails(
            &r,
            &[&format!(
                "the hypothesis first-row-empty fails: {grid}.\nAn update writes no findings."
            )],
        );
        // Another corpus of no hypercase, whose archive states nothing, goes
        // unnamed.
        s.write(
            "testdata/plain/one.txtar",
            b"An input of another corpus no test runs over.\n-- in/do/a --\nx\n",
            "another corpus no test runs over",
        );
        let r = s.update("hyp-unsettled-none", &[]);
        s.passes(&r);
        s.contains(
            &r,
            &[&format!(
                "the hypothesis first-row-empty can't be evaluated yet: {grid}{later}"
            )],
        );
        // An input that states it in a directory below another is named
        // with its directory.
        s.write(
            "testdata/x/y/a.txtar",
            b"An input two directories down.\n-- in/do/a --\nx\n-- properties --\nfirst-row-empty\n",
            "state first-row-empty two directories down",
        );
        let r = s.update("hyp-unsettled-none", &[]);
        s.passes(&r);
        s.contains(
            &r,
            &[&format!(
                "the hypothesis first-row-empty can't be evaluated yet: {none}, and grid/one and x/y/a, which it would classify, are inputs no rust test runs over, since no rust registry has a test over testdata/grid/ and testdata/x/y/. Register a test over each corpus, or run the update that writes its registry{later}"
            )],
        );
        // One below the directory of a corpus a test runs over is no
        // input of that corpus: the run refuses the directory it is in as
        // it lists the corpus, and no check runs.
        s.write(
            "testdata/cells/sub/a.txtar",
            b"An input below a corpus a test runs over.\n-- in/do/a --\nx\n-- properties --\nfirst-row-empty\n",
            "state first-row-empty below a corpus a test runs over",
        );
        let below = "testdata/cells/sub is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\n    Move it out of the corpus's directory, or delete it.";
        let runs = [
            s.update("hyp-unsettled-none", &[]),
            s.normal("hyp-unsettled-none", &[]),
        ];
        for r in &runs {
            s.fails(r, &[below]);
            s.lacks(r, &["first-row-empty", "checks"]);
        }
        s.done();
    });
}

/// Go: TestChecksListCorpora. The corpus checks list the inputs of each
/// corpus they read as the run does. A file that is no archive in
/// testdata/rows/, which only ./b's count tests, fails each check of the
/// root package in an update, where the root-package check doesn't run,
/// though no test of the package runs over the corpus, and so does a
/// symbolic link in place of that directory in a normal run. One in
/// testdata/grid/, a corpus no test runs over, fails a hypothesis that
/// looks there for an input that states its property, and so does a
/// directory there.
#[test]
fn test_checks_list_corpora() {
    run("TestChecksListCorpora", || {
        let mut s = sandbox("TestChecksListCorpora", "hypotheses-shared");
        s.write(
            "testdata/rows/two.txtar",
            b"Two rows, and the input states rowed.\n-- in/rows/r1 --\n1\n-- in/rows/r2 --\n2\n-- properties --\nrowed\n",
            "a corpus only ./b tests",
        );
        let r = s.run("b", "hyp-b-rows", true, &[]);
        s.passes(&r);
        let r = s.update("hyp-unsettled", &[]);
        s.passes(&r);
        let notes = |corpus: &str| {
            format!(
                "testdata/{corpus}/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't"
            )
        };
        let fix = "\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it.";
        s.write(
            "testdata/rows/notes.md",
            b"Notes.\n",
            "a file that is no archive, in a corpus only ./b tests",
        );
        let before = s.snapshot();
        let r = s.update("hyp-unsettled", &[]);
        s.fails(
            &r,
            &[&format!(
                "the hypothesis rowed can't read its hypercases: {}. No check runs, and an update writes no findings.{fix}",
                notes("rows")
            )],
        );
        s.unchanged(&before);
        s.remove("testdata/rows/notes.md", "the file removed again");

        // A symbolic link in place of the corpus's directory: an update's
        // walk of testdata/ refuses it before anything runs, and a normal
        // run's checks list nothing through it.
        let before = s.snapshot();
        if !s.link("testdata/rows", "") {
            return;
        }
        let r = s.update("hyp-unsettled", &[]);
        s.fails(
            &r,
            &["testdata/ holds no symbolic links: testdata/rows is one, so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again."],
        );
        let r = s.normal("hyp-unsettled", &[]);
        s.fails(
            &r,
            &["the hypothesis rowed can't read its hypercases: testdata/ holds no symbolic links: testdata/rows is one. No check runs, and an update writes no findings.\nRemove it, or replace it with a copy of what it names, if it names anything."],
        );
        s.unlink("testdata/rows");
        s.unchanged(&before);

        s.write(
            "testdata/grid/one.txtar",
            b"An input of a corpus no test runs over.\n-- in/do/a --\nx\n",
            "a corpus no test runs over",
        );
        s.write(
            "testdata/grid/notes.md",
            b"Notes.\n",
            "a file that is no archive, in a corpus no test runs over",
        );
        let r = s.update("hyp-unsettled-none", &[]);
        s.fails(
            &r,
            &[&format!(
                "the hypothesis first-row-empty can't read the inputs no rust test runs over: {}. An update writes no findings.{fix}",
                notes("grid")
            )],
        );
        s.remove("testdata/grid/notes.md", "the file removed again");

        // So does a directory with archives in it, in such a corpus's
        // directory, which the run refuses once a registry declares the
        // corpus.
        s.write(
            "testdata/grid/sub/two.txtar",
            b"An input below a corpus no test runs over.\n-- in/do/a --\nx\n",
            "a directory with an archive, in a corpus no test runs over",
        );
        let r = s.update("hyp-unsettled-none", &[]);
        s.fails(
            &r,
            &["the hypothesis first-row-empty can't read the inputs no rust test runs over: testdata/grid/sub is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory. An update writes no findings.\nMove it out of the corpus's directory, or delete it."],
        );
        s.done();
    });
}

/// ./b registers circular and a hypothesis over it, loops, with no
/// predicate, beside the root package's circular, which has one. The
/// root-package check refuses a second predicate for the property, in ./b,
/// and the property registered with another description. Where looped,
/// which the root package owns, fails on a base, ./b skips the variant,
/// and its hypothesis loops, whose predicate didn't classify it.
#[test]
fn test_hypothesis_shared() {
    run("TestHypothesisShared", || {
        let mut s = sandbox("TestHypothesisShared", "hypotheses-shared");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        let r = s.run("b", "hyp-b-stated", true, &[]);
        s.passes(&r);
        let r = s.normal("hyp", &[]);
        s.passes(&r);
        let r = s.run("b", "hyp-b-predicate", true, &[]);
        s.passes(&r);
        // Where a perturbation ./b doesn't own fails on a base, ./b skips
        // the variants, and skips its hypothesis, whose predicate didn't
        // classify them, rather than fail for what the owner reports.
        let r = s.run("b", "hyp-b-looped-fails", false, &[]);
        s.passes(&r);
        s.result(&r, "checks/loops", Status::Skip);
        s.contains(
            &r,
            &["the hypothesis loops classifies inputs by its predicate, and the hypercases of cells/twice/perturbation/looped/rust didn't run, so the predicate didn't classify them. A run that runs every hypercase evaluates it."],
        );
        let loops = s.read("testdata/hypercase/rust/b/checks/loops.txt");
        let r = s.run("b", "hyp-b-looped-fails", true, &[]);
        s.passes(&r);
        s.result(&r, "checks/loops", Status::Skip);
        s.same("testdata/hypercase/rust/b/checks/loops.txt", &loops);
        let r = s.normal("hyp", &[]);
        s.fails(
            &r,
            &["the hypothesis circular in . and the hypothesis loops in ./b, each in a rust registry, classify inputs by a predicate for the property circular. A corpus root has one predicate per property in each language, so an input's polarity is one fact in each.\nGive the predicate to one hypothesis, and let the others classify by statements."],
        );
        let r = s.run("b", "hyp-b-other-description", true, &[]);
        s.passes(&r);
        let r = s.normal("hyp", &[]);
        s.fails(
            &r,
            &["the property circular has two different entries:\n  . in rust: \"Some cell refers back to itself, directly or through other cells.\"\n  ./b in rust: \"A loop.\""],
        );
        s.done();
    });
}

/// An archive whose form the check refuses still states what its
/// properties sections say, where the hypotheses look for inputs of no
/// hypercase that would settle them, as Go reads such an archive's sections:
/// grid/one, in a corpus no test runs over, has a section of no top-level
/// name, states first-row-empty, and its variant v states anti
/// first-row-empty, so a registry yet to be written may make them hypercases,
/// and the update skips first-row-empty, which classifies no input, rather
/// than fail it. Rust's own: no Go self-test has such an archive.
#[test]
fn test_hypothesis_unchecked_properties() {
    let mut s = sandbox("TestHypothesisUncheckedProperties", "hypotheses");
    s.write(
        "testdata/grid/one.txtar",
        b"An input of a corpus no test runs over, whose form the check refuses.\n-- in/do/a --\nx\n-- bogus --\nx\n-- properties --\nfirst-row-empty\n-- variant/v/about --\nA variant.\n-- variant/v/properties --\nanti first-row-empty\n",
        "an archive whose form the check refuses, which states first-row-empty",
    );
    let r = s.update("hyp-classifies-none", &[]);
    s.passes(&r);
    s.result(&r, "checks/first-row-empty", Status::Skip);
    s.contains(
        &r,
        &[&format!(
            "the hypothesis first-row-empty can't be evaluated yet: it classifies no input as P or anti-P for first-row-empty, so it predicts nothing, and grid/one and grid/one/variant/v, which it would classify, are inputs no rust test runs over, since no rust registry has a test over testdata/grid/. Register a test over the corpus, or run the update that writes its registry{}",
            later()
        )],
    );
    s.finish();
}

/// Gives r the other language's harness, its test file and its registry:
/// the root package's registry, as the update wrote it, with r's test file
/// patterns and its root-package check, listing the corpus types given and
/// running the suite given, and registering nothing else. The other
/// language is Go here, where Go's tests give Rust's. Go:
/// otherHypothesisHarness.
fn other_hypothesis_harness(
    s: &mut Sandbox,
    types: Vec<registry::Type>,
    suite: registry::Suite,
    why: &str,
) {
    let pkg = parse_package("r").unwrap_or_else(|err| panic!("{err}"));
    let mut g = registry::parse(&s.read(&rust_registry("."))).unwrap_or_else(|err| panic!("{err}"));
    g.test_files = TEST_FILES.go.iter().map(|p| p.to_string()).collect();
    g.root_package = true;
    g.properties = Vec::new();
    g.types = types;
    g.morphisms = Vec::new();
    g.suites = vec![suite];
    g.checks = Some(Vec::new());
    s.write(
        "r/corpus_test.go",
        b"// The other language's harness.\n",
        "the test file of the other language's harness",
    );
    s.write(&registry::path_of(LANG.go, &pkg), &g.marshal(), why);
}

/// A hypothesis is evaluated on the hypercases of its own language's tests, and
/// only those. The other language's harness r lists looped over
/// testdata/cells/ too, and runs list over it, so each archive has the
/// other language's looped variant, the same as this language's, and twice
/// has list's hypercases, which this language's run never runs. circular, whose
/// predicate classifies the inputs of its own language's hypercases, is
/// evaluated still, and its findings are as they were. Go:
/// TestHypothesisOtherLanguageVariants.
#[test]
fn test_hypothesis_other_language_variants() {
    run("TestHypothesisOtherLanguageVariants", || {
        let mut s = sandbox("TestHypothesisOtherLanguageVariants", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        let findings = s.read(CIRCULAR_FINDINGS);
        let g = registry::parse(&s.read(&rust_registry("."))).unwrap_or_else(|err| panic!("{err}"));
        let typ = g.types[0].clone();
        let suite = registry::Suite {
            name: "list".to_owned(),
            description: "Lists the sheet's values.".to_owned(),
            consumes: typ.r#type.clone(),
            corpora: vec!["cells".to_owned()],
            paths: vec![registry::Path {
                corpus: "cells".to_owned(),
                morphisms: Vec::new(),
            }],
            probe: Some(false),
            outputs: Vec::new(),
            classifier: None,
        };
        other_hypothesis_harness(
            &mut s,
            vec![typ],
            suite,
            "the registry the other language's update writes for its harness: its looped, over testdata/cells/, and list, which runs over it",
        );
        let (list, looped) = (
            TestId::new("list", LANG.go),
            InputId::perturbation("looped", LANG.go),
        );
        let mut names: Vec<String> = std::fs::read_dir(s.path("testdata/cells"))
            .unwrap_or_else(|err| panic!("{err}"))
            .map(|e| {
                e.unwrap_or_else(|err| panic!("{err}"))
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        let own = InputId::perturbation("looped", LANG.rust);
        for name in names {
            s.edit(
                &format!("testdata/cells/{name}"),
                "the other language's looped variant, as this language's looped makes it",
                |a| {
                    let mut copies = Vec::new();
                    for sec in &a.sections {
                        let m = parse_member(&sec.name).unwrap_or_else(|err| panic!("{err}"));
                        if *m.input() != own {
                            continue;
                        }
                        let name = match m.top() {
                            IN => looped.r#in(m.path()),
                            top @ (DELETE | DECLINED) => looped.section(top),
                            _ => continue,
                        };
                        copies.push(Section {
                            name: name.to_string(),
                            data: sec.data.clone(),
                        });
                    }
                    a.sections.extend(copies);
                    *a = a.place();
                },
            );
        }
        s.edit(
            TWICE_SHEET,
            "list's outcomes on the base and on the other language's looped variant",
            |a| {
                set(&InputId::BASE.out(&list, OUTCOME_FILE).to_string(), "passed\n")(a);
                set(&looped.out(&list, OUTCOME_FILE).to_string(), "passed\n")(a);
                *a = a.place();
            },
        );
        for update in [false, true] {
            let r = if update {
                s.update("hyp", &[])
            } else {
                s.normal("hyp", &[])
            };
            s.passes(&r);
            s.result(&r, "checks/circular", Status::Pass);
        }
        s.same(CIRCULAR_FINDINGS, &findings);
        s.done();
    });
}

/// A corpus that only the other language's tests run over has no hypercase of
/// this language's tests, so a hypothesis looks there for inputs that
/// state its property. The other language's harness r runs tally over
/// testdata/grid/, and no test of this language runs over it. While
/// grid/one states nothing, first-row-empty classifies no input, and no
/// registry yet to be written can change that, so it fails, and names
/// testdata/grid/. Once grid/one states first-row-empty, it is an input
/// the hypothesis would classify that no test of its language runs over:
/// the update skips the hypothesis, and a normal run fails on it. A
/// directory in testdata/grid/ fails the hypothesis as it reads its hypercases,
/// the other language's among them, before it looks there for inputs. Go:
/// TestHypothesisOtherLanguageCorpus.
#[test]
fn test_hypothesis_other_language_corpus() {
    run("TestHypothesisOtherLanguageCorpus", || {
        let mut s = sandbox("TestHypothesisOtherLanguageCorpus", "hypotheses");
        const ONE: &str = "testdata/grid/one.txtar";
        let tally = TestId::new("tally", LANG.go);
        // The other language's registry gives a raw input the path of its
        // own raw input type.
        let suite = registry::Suite {
            name: "tally".to_owned(),
            description: "Tallies an input of testdata/grid/.".to_owned(),
            consumes: registry::TypeName {
                spelling: registry::RAW_INPUT.to_owned(),
                path: "io/fs.FS".to_owned(),
            },
            corpora: vec!["grid".to_owned()],
            paths: vec![registry::Path {
                corpus: "grid".to_owned(),
                morphisms: Vec::new(),
            }],
            probe: Some(false),
            outputs: Vec::new(),
            classifier: None,
        };
        other_hypothesis_harness(
            &mut s,
            Vec::new(),
            suite,
            "the registry the other language's update writes for its harness: tally, over testdata/grid/",
        );
        s.write_merged(
            ONE,
            format!(
                "An input of a corpus only the other language's tests run over.\n-- in/do/a --\nx\n-- {} --\npassed\n",
                InputId::BASE.out(&tally, OUTCOME_FILE)
            )
            .as_bytes(),
            "a corpus only the other language's tally runs over",
        );
        let none =
            "it classifies no input as P or anti-P for first-row-empty, so it predicts nothing";
        let r = s.update("hyp-classifies-none", &[]);
        s.fails(
            &r,
            &[&format!(
                "the hypothesis first-row-empty fails: {none}. State the property in the properties section of an input a rust test runs over, or give the hypothesis a predicate: no rust registry has a test over testdata/grid/, so its archives are inputs no rust test runs over.\nAn update writes no findings."
            )],
        );
        s.edit(ONE, "state first-row-empty", |a| {
            set(
                &InputId::BASE.section(archive::PROPERTIES).to_string(),
                "first-row-empty\n",
            )(a);
            *a = a.place();
        });
        let grid = format!(
            "{none}, and grid/one, which it would classify, is an input no rust test runs over, since no rust registry has a test over testdata/grid/. Register a test over the corpus, or run the update that writes its registry"
        );
        let r = s.update("hyp-classifies-none", &[]);
        s.passes(&r);
        s.result(&r, "checks/first-row-empty", Status::Skip);
        s.contains(
            &r,
            &[&format!(
                "the hypothesis first-row-empty can't be evaluated yet: {grid}{}",
                later()
            )],
        );
        let r = s.normal("hyp-classifies-none", &[]);
        s.fails(
            &r,
            &[&format!(
                "the hypothesis first-row-empty fails: {grid}.\nAn update writes no findings."
            )],
        );
        s.write(
            "testdata/grid/sub/two.txtar",
            b"An input below a corpus only the other language's tests run over.\n-- in/do/a --\nx\n",
            "a directory with an archive, in a corpus only the other language's tally runs over",
        );
        let r = s.update("hyp-classifies-none", &[]);
        s.fails(
            &r,
            &["the hypothesis first-row-empty can't read its hypercases: testdata/grid/sub is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory. No check runs, and an update writes no findings.\nMove it out of the corpus's directory, or delete it."],
        );
        s.done();
    });
}

/// A hypothesis predicts the outcomes of its own language's tests.
/// circular predicts calc, which only the other language's harness r runs,
/// over testdata/cells/, so no hypercase of this language's tests is of calc.
/// The prediction fails a normal run, and an update skips the hypothesis,
/// each saying no hypercase of this language is of calc. Go:
/// TestHypothesisOtherLanguageTest.
#[test]
fn test_hypothesis_other_language_test() {
    run("TestHypothesisOtherLanguageTest", || {
        let mut s = sandbox("TestHypothesisOtherLanguageTest", "hypotheses");
        let r = s.update("hyp", &[]);
        s.passes(&r);
        let findings = s.read(CIRCULAR_FINDINGS);
        let g = registry::parse(&s.read(&rust_registry("."))).unwrap_or_else(|err| panic!("{err}"));
        let mut typ = g.types[0].clone();
        typ.perturbations = Vec::new();
        let suite = registry::Suite {
            name: "calc".to_owned(),
            description: "Calculates the sheet's values.".to_owned(),
            consumes: typ.r#type.clone(),
            corpora: vec!["cells".to_owned()],
            paths: vec![registry::Path {
                corpus: "cells".to_owned(),
                morphisms: Vec::new(),
            }],
            probe: Some(false),
            outputs: Vec::new(),
            classifier: None,
        };
        other_hypothesis_harness(
            &mut s,
            vec![typ],
            suite,
            "the registry the other language's update writes for its harness: calc, over testdata/cells/",
        );
        let refused = "it predicts the outcomes of calc, and no rust hypercase under the corpus root is of a test of that name";
        let r = s.normal("hyp-unknown-test", &[]);
        s.fails(
            &r,
            &[&format!(
                "the hypothesis circular fails: {refused}.\nAn update writes no findings."
            )],
        );
        let r = s.update("hyp-unknown-test", &[]);
        s.passes(&r);
        s.result(&r, "checks/circular", Status::Skip);
        s.contains(
            &r,
            &[&format!(
                "the hypothesis circular can't be evaluated yet: {refused}{}",
                later()
            )],
        );
        s.same(CIRCULAR_FINDINGS, &findings);
        s.done();
    });
}
