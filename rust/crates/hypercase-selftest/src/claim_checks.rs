// Ported from github.com/sdboyer/hypercase/closings_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The checks of each field of a closing's claims, against what the runs
//! did. The closings' self-test fails on a field of the claims with no
//! check here, so no closing claims what it doesn't check. Each check is a
//! [`Check`], whose verdict only the [`Updated`] it is given makes: a
//! check observes what the runs did through its second argument, as Go's
//! TestClaimChecks requires of each ([`crate::closings::observe`]). They
//! live outside [`crate::closings`], which alone builds an `Updated`. Go:
//! claimChecks.

use std::collections::BTreeSet;

use hypercase::archive::{self, InputId};
use hypercase::toolchain::LANG;

use crate::closings::observe::{Check, Updated, Verdict};
use crate::closings::{
    CaseKey, MorphismKey, NoteCheck, UPGRADED, case_sections, input_at, inputs, marked,
    reads_committed, rust_test, same_case, section, view_files,
};

/// The checks, by the field of the claims each checks, as Go names it,
/// sorted, in the order the judge runs them. Go: claimChecks, by
/// checkNames.
pub const CLAIM_CHECKS: [(&str, Check); 23] = [
    ("Another", another),
    ("CantTell", cant_tell),
    ("Differs", differs),
    ("Does", does),
    ("Leaves", leaves),
    ("MarkedWithFiles", marked_with_files),
    ("MayWrite", may_write),
    ("Nothing", nothing),
    ("OnlyAdds", only_adds),
    ("Outcome", outcome),
    ("OwnerRewritesInputs", owner_rewrites_inputs),
    ("Panic", panic),
    ("PastFresh", past_fresh),
    ("Reads", reads),
    ("Removes", removes),
    ("RemovesInputs", removes_inputs),
    ("Reruns", reruns),
    ("RewritesInputs", rewrites_inputs),
    ("RunWrites", run_writes),
    ("Unwritten", unwritten),
    ("Variant", variant),
    ("Writes", writes),
    ("WritesInputs", writes_inputs),
];

fn does(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let d = &c.cl.does;
    let msg = if !c.case && !d.is_empty() {
        "a variant's note about no one case says what the update does with a case".to_owned()
    } else if c.n.update && !d.is_empty() {
        "an update's note says what the update does otherwise than itself".to_owned()
    } else if !c.case || c.n.update {
        String::new()
    } else if !d.is_empty() && *d != u.case.fate {
        format!(
            "the closing says the update's fate is {d:?}, and it is {:?}",
            u.case.fate
        )
    } else if !d.is_empty() && same_case(&c.this, &u.case) {
        "the closing says the update does otherwise with the case than the normal run, and it does the same".to_owned()
    } else if !c.staged() && !same_case(&c.this, &u.case) {
        "the closing is the note's default, and the update does otherwise with the case".to_owned()
    } else {
        String::new()
    };
    u.verdict(msg)
}

fn another(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let want = c.case && c.cl.does == "runs" && c.this.on_value;
    if c.cl.another != want {
        return u.verdict(format!("the closing says the update runs the case on another value: {}, and the update runs a case the normal run ran on a value: {want}", c.cl.another));
    }
    if c.cl.another && c.this.view == u.case.view {
        return u.verdict("the closing says the update runs the case on another value, and it ran the case on the input view the normal run did".to_owned());
    }
    u.holds()
}

fn variant(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let v = &c.cl.variant;
    let differs = c.case && c.this.root != u.case.root;
    if !c.staged() && !v.is_empty() {
        return u
            .verdict("the note's default says the update stages the variant otherwise".to_owned());
    }
    if !c.staged() {
        return u.holds();
    }
    if !v.is_empty() != differs {
        return u.verdict(format!("the closing says the update stages the variant on what {v:?} makes, and the update's input view of the case differs from the normal run's: {differs}"));
    }
    if !v.is_empty() && input_at(&c.n.prefix) != InputId::perturbation(v, LANG.rust) {
        return u.verdict(format!(
            "the closing names the perturbation {v}, and the case is {}",
            c.n.input
        ));
    }
    u.holds()
}

/// The morphism a closing says the update reruns is the last file
/// morphism on the case's path whose function the package's update ran on
/// the input, as its records of each run of a morphism show, and none
/// where the closing says nothing of what the update does with the input:
/// in its default, and where the package can't tell.
fn reruns(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let mut want = "";
    if !c.cl.does.is_empty()
        && let Some(l) = u.case.path.iter().find(|l| {
            u.morphisms
                .contains(&MorphismKey::new(&c.n.pkg, &c.n.input, l))
        })
    {
        want = l;
    }
    if c.cl.reruns != want {
        return u.verdict(format!("the closing says the update reruns {:?}, and the last file morphism on the case's path, {:?}, whose function the update ran on the input is {want:?}", c.cl.reruns, u.case.path));
    }
    u.holds()
}

/// Where the closing says what the update does with the case, and the
/// update stages no variant and runs no file morphism on the case's path,
/// as its records of each run of a morphism show, the closing names the
/// last of them, and this run's case took what the archive commits for it.
/// At an outcome other than passed or failed, or beside a committed
/// error.txt, the input stops before the case, at the morphism a stopped
/// outcome names, or at the morphism itself. A passed or failed one gives
/// its product, which is the case's input view, or which a morphism past
/// it fails on: one that isn't a file morphism, and isn't the morphism
/// the update fails before them.
fn reads(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let reached = u.case.path.iter().any(|l| {
        u.morphisms
            .contains(&MorphismKey::new(&c.n.pkg, &c.n.input, l))
    });
    let mut want = "";
    if !c.cl.does.is_empty() && c.cl.variant.is_empty() && !u.case.path.is_empty() && !reached {
        want = &u.case.path[0];
    }
    if c.cl.reads != want {
        return u.verdict(format!("the closing says a normal run reads {:?}'s outcome and product, where the update reaches no file morphism on the case's path, and the last of {:?}, which the update reaches none of: {}, is {want:?}", c.cl.reads, u.case.path, !reached));
    }
    if want.is_empty() {
        return u.holds();
    }
    u.verdict(reads_committed(
        &c.before,
        &c.n.prefix,
        want,
        &c.this,
        &u.case.path,
        &c.cl.does,
    ))
}

/// Where the update writes nothing for a case past a file morphism whose
/// case it writes nothing for, its fate there, a closing that says what the
/// update does with the case names the morphism, as does the update's own
/// note of the case. The update wrote neither case, as each of its records
/// of them, in every package, says, and the archive holds both as they
/// were.
fn unwritten(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let mut want = "";
    if let Some(l) = u.case.fate.strip_prefix("broken ")
        && c.case
        && (c.n.update || !c.cl.does.is_empty())
    {
        want = l;
    }
    if c.cl.unwritten != want {
        return u.verdict(format!("the closing says the update writes nothing for the case of the morphism {:?}, and the morphism whose case the update's fate of the case, {:?}, says it writes nothing for is {want:?}", c.cl.unwritten, u.case.fate));
    }
    if want.is_empty() {
        return u.holds();
    }
    let recs: Vec<&CaseKey> = u
        .cases
        .keys()
        .filter(|k| {
            k.c == c.n.input
                && k.prefix == c.n.prefix
                && (k.test == want || k.test == c.n.test && k.pkg == c.n.pkg)
        })
        .collect();
    let mut morphism = false;
    for k in recs {
        morphism = morphism || k.test == want;
        let o = &u.cases[k];
        if o.ran && o.writable {
            return u.verdict(format!("the closing says the update writes nothing for the case of the morphism {want}, nor for {}, and the update of {} wrote {}'s", c.n.test, k.pkg, k.test));
        }
    }
    for test in [want, c.n.test.as_str()] {
        if case_sections(&c.before, &c.n.prefix, test) != case_sections(&u.after, &c.n.prefix, test)
        {
            return u.verdict(format!("the closing says the update writes nothing for the case of the morphism {want}, nor for {}, and {test}'s changed", c.n.test));
        }
    }
    if !morphism {
        return u.verdict(format!("the closing says the update writes nothing for the case of the morphism {want}, and no package's update records the case"));
    }
    u.holds()
}

/// The file morphism a closing says the package can't tell past is the
/// last on the case's path that the package doesn't own, as the grid's
/// registrations say. Only its owner runs it in a normal run: this
/// package's normal run ran its function on the input nowhere, in its
/// staging as the update stages it neither, and took what the archive
/// commits for it, as its record of the case past the morphism, the next
/// file morphism on the path or the case itself, shows.
fn cant_tell(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let mut want = "";
    if c.case && !c.n.update {
        want =
            c.g.unowned
                .get(&format!("{} {}", c.n.pkg, c.n.test))
                .map_or("", String::as_str);
    }
    if c.cl.cant_tell != want {
        return u.verdict(format!("the closing says the package can't tell, as it doesn't own {:?}, and the file morphism on the case's path it doesn't own is {want:?}", c.cl.cant_tell));
    }
    if want.is_empty() {
        return u.holds();
    }
    if u.normal_morphisms
        .contains(&MorphismKey::new(&c.n.pkg, &c.n.input, want))
    {
        return u.verdict(format!("the closing says only the package that owns {want} runs it in a normal run, and this package's normal run ran it on the input"));
    }
    let Some(i) = u.case.path.iter().position(|l| l == want) else {
        return u.verdict(format!(
            "the closing names {want}, which no file morphism on the case's path, {:?}, is",
            u.case.path
        ));
    };
    let test = if i > 0 {
        u.case.path[i - 1].clone()
    } else {
        c.n.test.clone()
    };
    let key = CaseKey {
        pkg: c.n.pkg.clone(),
        c: c.n.input.clone(),
        prefix: c.n.prefix.clone(),
        test: test.clone(),
    };
    let Some(r) = u.normal.get(&key) else {
        return u.verdict(format!("the closing says a normal run reads {want}'s outcome and product, and the normal run recorded no case of {test}, past it"));
    };
    u.verdict(reads_committed(
        &c.before,
        &c.n.prefix,
        want,
        r,
        &u.case.path,
        "",
    ))
}

/// The cases past a morphism whose case is a known gap fail in normal runs
/// when the update writes them from what the morphism makes now, and a
/// normal run reads the known gap's committed outcome and product, which
/// the update leaves in place: a normal run after the update fails such a
/// case, and gives it another fate, other files or another product than the
/// update wrote. A known gap's note of a case with cases past it, closing
/// on its default, says so just where they do. A staged closing says what
/// the update does with the case, and to run it and fix what it reports:
/// the update's own note of the case closes on its default, and says it.
fn past_fresh(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let pf = c.cl.past_fresh;
    if !c.case && pf {
        return u
            .verdict("a variant's note about no one case says the cases past it fail".to_owned());
    }
    if !c.case || !pf && (c.kind != "knownGap" || c.staged()) {
        return u.holds();
    }
    if pf
        && case_sections(&c.before, &c.n.prefix, &c.n.test)
            != case_sections(&u.after, &c.n.prefix, &c.n.test)
    {
        return u.verdict("the closing says the update leaves the case's committed outcome and product in place, and they changed".to_owned());
    }
    let mut parted = Vec::new();
    for (k, uk) in &u.cases {
        if k.pkg != c.n.pkg
            || k.c != c.n.input
            || !uk.path.contains(&c.n.test)
            || !uk.ran
            || !uk.writable
        {
            continue;
        }
        let Some(pk) = u.post.get(k) else {
            return u.verdict(format!(
                "the normal run after the update recorded no case of {}",
                k.test
            ));
        };
        if pk.failed && (pk.fate != uk.fate || pk.files != uk.files || pk.product != uk.product) {
            parted.push(k.test.clone());
        }
    }
    if pf && parted.is_empty() {
        return u.verdict(format!("the closing says the cases past {} fail in normal runs, and a normal run after the update fails none the update wrote, giving it other than the update wrote", c.n.test));
    }
    if !pf && !parted.is_empty() {
        return u.verdict(format!("the closing doesn't say the cases past {} fail in normal runs, and a normal run after the update fails {parted:?}, giving them other than the update wrote", c.n.test));
    }
    u.holds()
}

fn run_writes(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    if c.cl.run_writes && (u.case.fate != "runs" || !u.case.on_value) {
        return u.verdict("the closing says what the update writes for the case is its run's, and the update didn't run it".to_owned());
    }
    u.holds()
}

/// That the update's run may still write the file rests on the update
/// running the case on another value than this run, which the check
/// observes, so no update's note claims it. That it may is all the claim
/// says: whether the run writes the file or not, no observation refutes
/// it.
fn may_write(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let mw = &c.cl.may_write;
    if mw.is_empty() {
        return u.holds();
    }
    if *mw != c.n.file {
        return u.verdict(format!(
            "the closing says the update's run may still write {mw}, and the note is about {}",
            c.n.file
        ));
    }
    if u.case.fate != "runs" || !u.case.on_value || c.this.view == u.case.view {
        return u.verdict(format!("the closing says the update's run of the case may still write the file, and the update didn't run the case on another value than this run: its fate is {:?}, on a value: {}, on this run's view: {}", u.case.fate, u.case.on_value, c.this.view == u.case.view));
    }
    u.holds()
}

fn outcome(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    if c.cl.outcome.is_empty() {
        return u.holds();
    }
    let (got, _) = section(&u.after, &c.out("outcome"));
    if got != format!("{}\n", c.cl.outcome) {
        return u.verdict(format!(
            "the closing says the update writes the outcome {:?}, and the archive has {got:?}",
            c.cl.outcome
        ));
    }
    u.holds()
}

fn differs(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    // What the closing says the update writes, if it says.
    let writes = if !c.cl.outcome.is_empty() {
        format!("{}\n", c.cl.outcome)
    } else if c.cl.run_writes && u.case.ran && u.case.writable {
        u.case.files.get("outcome").cloned().unwrap_or_default()
    } else {
        String::new()
    };
    let this = c.this.files.get("outcome");
    let this_s = this.map_or("", String::as_str);
    if c.cl.differs && !writes.is_empty() && (this.is_none() || this_s == writes) {
        return u.verdict(format!(
            "the closing says the outcome the update writes, {writes:?}, isn't this run's, which is {this_s:?}"
        ));
    }
    if !c.cl.differs && !c.cl.outcome.is_empty() && this.is_some() && this_s != writes {
        return u.verdict(format!("the closing doesn't say the outcome the update writes, {writes:?}, isn't this run's, which is {this_s:?}"));
    }
    u.holds()
}

fn panic(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    if !c.cl.panic {
        return u.holds();
    }
    let v = u.case.fate.split_once("'s probe panics: ").map(|(_, v)| v);
    let (got, _) = section(&u.after, &c.out("error.txt"));
    if c.cl.outcome != "panicked" {
        return u.verdict(format!(
            "the closing says the update writes a panic, and the outcome {:?}",
            c.cl.outcome
        ));
    }
    let Some(v) = v else {
        return u.verdict(format!(
            "the closing says the update writes the probe's panic, and its fate is {:?}",
            u.case.fate
        ));
    };
    // The panic's value, then the function it came from: the probe's.
    let site = std::any::type_name_of_val(&crate::fixtures::steered_probe);
    if got != format!("{v}\nin {site}\n") {
        return u.verdict(format!(
            "the closing says the update writes the panic {v:?}, from {site}, in error.txt, and the archive has {got:?}"
        ));
    }
    u.holds()
}

fn nothing(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    if !c.cl.nothing {
        return u.holds();
    }
    if !c.case {
        return u.verdict(
            "a variant's note about no one case says the update writes nothing for a case"
                .to_owned(),
        );
    }
    if u.case.ran && u.case.writable {
        return u.verdict("the closing says the update writes nothing for the case, and it records that it wrote it".to_owned());
    }
    if case_sections(&c.before, &c.n.prefix, &c.n.test)
        != case_sections(&u.after, &c.n.prefix, &c.n.test)
    {
        return u.verdict(
            "the closing says the update writes nothing for the case, and it changed".to_owned(),
        );
    }
    u.holds()
}

/// A case a gap marks, as the judge reads the gaps itself, that has
/// committed files: the update leaves each of them as it was.
fn marked_with_files(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    if !c.cl.marked_with_files {
        return u.holds();
    }
    let was = case_sections(&c.before, &c.n.prefix, &c.n.test);
    let msg = if !c.case {
        "a variant's note about no one case says a gap marks a case"
    } else if !marked(&c.before, &c.n.prefix, &c.n.test) {
        "the closing says a gap marks the case, and none marks it"
    } else if was.is_empty() {
        "the closing says a gap marks the case, which has committed files, and it has none"
    } else if was != case_sections(&u.after, &c.n.prefix, &c.n.test) {
        "the closing says a gap marks the case, which has committed files, and the update changed them"
    } else {
        ""
    };
    u.verdict(msg.to_owned())
}

fn writes(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let w = &c.cl.writes;
    if w.is_empty() {
        return u.holds();
    }
    let (got, ok) = section(&u.after, w);
    // Why the perturbation declines the base, as the note gives it: one line
    // a declined section holds, where the update ran none of the variant's
    // cases.
    if !c.n.prefix.is_empty() && *w == format!("{}{}", c.n.prefix, archive::DECLINED) {
        let why = c.n.body.split_once(" declines the base: ").map(|(_, w)| w);
        let why_s = why.unwrap_or("");
        if !ok
            || why.is_none()
            || got != format!("{why_s}\n")
            || archive::check_declined(why_s).is_err()
        {
            return u.verdict(format!("the closing says the update writes {w}, with the reason the note gives, {why_s:?}, and the archive has {got:?}"));
        }
        let ran: BTreeSet<&str> = u
            .cases
            .iter()
            .filter(|(k, o)| {
                k.pkg == c.n.pkg && k.c == c.n.input && k.prefix == c.n.prefix && o.ran
            })
            .map(|(k, _)| k.test.as_str())
            .collect();
        if !ran.is_empty() {
            return u.verdict(format!(
                "the closing says the update writes {w}, and the update ran the variant's cases of {:?}",
                ran.into_iter().collect::<Vec<_>>()
            ));
        }
        return u.holds();
    }
    // A file of the case's, or of its file morphism's product.
    let mut want = None;
    let (input, test) = (input_at(&c.n.prefix), rust_test(&c.n.test));
    if let Some(rel) = w.strip_prefix(&input.out_dir(&test)) {
        want = u.case.files.get(rel);
    } else if let Some(rel) = w.strip_prefix(&input.via_dir(&test))
        && u.case.via
    {
        want = u.case.product.get(rel);
    }
    if !ok || want.is_none() || !u.case.ran || !u.case.writable || Some(&got) != want {
        return u.verdict(format!(
            "the closing says the update writes {w}, and the archive has {got:?}"
        ));
    }
    u.holds()
}

fn only_adds(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let adds = &c.cl.only_adds;
    if adds.is_empty() {
        return u.holds();
    }
    let mut was = case_sections(&c.before, &c.n.prefix, &c.n.test);
    let is = case_sections(&u.after, &c.n.prefix, &c.n.test);
    for s in adds {
        let rel = s.strip_prefix(&c.out(""));
        let had = was.contains_key(s);
        if rel.is_none() || had || !rel.is_some_and(|r| UPGRADED.contains(&r)) {
            return u.verdict(format!("the closing says the update adds {adds:?} and changes nothing else of the case, and {s} is no framework file of the case's that the upgrade adds, or the case had it: {had}"));
        }
        let rel = rel.unwrap_or_default();
        was.insert(
            s.clone(),
            u.case.files.get(rel).cloned().unwrap_or_default(),
        );
    }
    if was != is {
        return u.verdict(format!("the closing says the update adds {adds:?} and changes nothing else of the case, and the case is {is:?}"));
    }
    u.holds()
}

fn leaves(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let l = &c.cl.leaves;
    if l.is_empty() {
        return u.holds();
    }
    let (was, ok) = section(&c.before, l);
    let (is, still) = section(&u.after, l);
    if !ok || !still || was != is {
        return u.verdict(format!("the closing says the update leaves {l} in place, and the archive had it: {ok}, and has it as it was: {}", still && was == is));
    }
    u.holds()
}

fn removes(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let r = &c.cl.removes;
    if r.is_empty() {
        return u.holds();
    }
    let (_, ok) = section(&c.before, r);
    let (_, still) = section(&u.after, r);
    if !ok || still {
        return u.verdict(format!(
            "the closing says the update removes {r}, and the archive had it: {ok}, and still has it: {still}"
        ));
    }
    u.holds()
}

fn removes_inputs(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let tr = &c.cl.removes_inputs;
    if tr.is_empty() {
        return u.holds();
    }
    let (was, is) = (inputs(&c.before, tr), inputs(&u.after, tr));
    if was.is_empty() || !is.is_empty() {
        return u.verdict(format!(
            "the closing says the update removes {tr}'s inputs, and the archive had {:?}, and has {:?}",
            was.keys().collect::<Vec<_>>(),
            is.keys().collect::<Vec<_>>()
        ));
    }
    u.holds()
}

fn writes_inputs(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let tr = &c.cl.writes_inputs;
    if tr.is_empty() {
        return u.holds();
    }
    let was = inputs(&c.before, tr);
    if !was.is_empty() {
        return u.verdict(format!(
            "the closing says the update writes {tr}'s inputs, which the archive lacks, and it had {:?}",
            was.keys().collect::<Vec<_>>()
        ));
    }
    inputs_made(c, u, tr)
}

/// The package that owns the perturbation rewrites its variant's inputs, and
/// its registry, after the update, records that it owns it.
fn rewrites_inputs(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let tr = &c.cl.rewrites_inputs;
    if tr.is_empty() {
        return u.holds();
    }
    if !u.owners.contains(tr) {
        return u.verdict(format!("the closing says this package's update rewrites {tr}'s inputs, and no registry records a package owns it"));
    }
    if inputs(&c.before, tr) == inputs(&u.after, tr) {
        return u.verdict(format!(
            "the closing says this package's update rewrites {tr}'s inputs, and they are as they were"
        ));
    }
    inputs_made(c, u, tr)
}

/// In a package that doesn't own the perturbation, the closing says the
/// owner's update rewrites the inputs, and, if no package owns it, that no
/// update rewrites them: which holds is what the registries the update
/// wrote record.
fn owner_rewrites_inputs(c: &NoteCheck<'_>, u: &Updated) -> Verdict {
    let tr = &c.cl.owner_rewrites_inputs;
    if tr.is_empty() {
        return u.holds();
    }
    let same = inputs(&c.before, tr) == inputs(&u.after, tr);
    let owned = u.owners.contains(tr);
    if owned && same {
        return u.verdict(format!("the closing says the update of the package that owns {tr} rewrites its inputs, and they are as they were"));
    }
    if owned {
        return inputs_made(c, u, tr);
    }
    if !same {
        return u.verdict(format!("the closing says that if no package owns {tr}, no update rewrites its inputs, and no registry records a package owns it, and the update changed them"));
    }
    u.holds()
}

/// Checks that, after the update, the inputs the archive holds for the
/// note's variant, of the perturbation `tr`, give the input view the update
/// ran the variant's cases on: what the perturbation makes. Go: inputsMade.
fn inputs_made(c: &NoteCheck<'_>, u: &Updated, tr: &str) -> Verdict {
    if c.n.prefix != InputId::perturbation(tr, LANG.rust).prefix() {
        return u.verdict(format!(
            "the closing names {tr}'s inputs, and the note is of {}",
            c.n.input
        ));
    }
    // Go's Variants reads an archive Check need not pass; here the
    // variants are a checked archive's. The archive is merged with the
    // files of its harness directories, so its check is CheckWithWritten's.
    let checked = match u.after.a.check_with_written() {
        Ok(checked) => checked,
        Err(ps) => {
            return u.verdict(format!(
                "the closing says the update writes {tr}'s inputs, and the archive has problems of form: {ps:?}"
            ));
        }
    };
    let vc = checked
        .variants()
        .into_iter()
        .rfind(|v| v.id == InputId::perturbation(tr, LANG.rust));
    let Some(vc) = vc.filter(|v| v.inputs) else {
        return u.verdict(format!(
            "the closing says the update writes {tr}'s inputs, and the archive holds none"
        ));
    };
    let (view, ps) = u.after.a.base().input_view(&vc);
    if !ps.is_empty() {
        return u.verdict(format!("the closing says the update writes {tr}'s inputs, and those the archive holds are invalid: {ps:?}"));
    }
    let view = view.expect("an input view, where its inputs have no problem");
    let files = match view_files(&view) {
        Ok(files) => files,
        Err(e) => return u.verdict(e),
    };
    let mut ran = false;
    for (k, uk) in &u.cases {
        if k.c == c.n.input && uk.on_value {
            ran = true;
            if uk.root != files {
                return u.verdict(format!("the closing says the update writes {tr}'s inputs, which give {files:?}, and it ran {}, in {}, on {:?}", k.test, k.pkg, uk.root));
            }
        }
    }
    if !ran {
        return u.verdict(format!(
            "the closing says the update writes {tr}'s inputs, and it ran no case of the variant on a value"
        ));
    }
    u.holds()
}
