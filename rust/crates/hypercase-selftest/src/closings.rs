// Ported from github.com/sdboyer/hypercase/closings_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The closings' self-test: every closing a run gives says what the update
//! then does. Each grid takes a fixture whose archive one update has
//! written, and runs scenarios on it: an edit of what a morphism or the
//! hypercase makes now (the code's side, F) crossed with an edit of what the
//! archive commits for a file morphism, a perturbation's variant or a hypercase
//! (the committed side, C). The hand-picked grids, [`closing_grids`], each
//! take one fixture's chain of morphisms and its packages. The topology
//! grids, [`topology::topology_grids`], take every chain of up to
//! [`MAX_CHAIN`](crate::fixtures::topology::MAX_CHAIN) morphisms, file
//! morphisms or stages, with each assignment of its morphisms and its
//! suite to two packages that
//! [`topologies`](crate::fixtures::topology::topologies) keeps, and every
//! way the hand-picked grids make one morphism on the chain fail, crossed
//! with each edit of what the archive commits that they make; and, in
//! [`topology::perturbation_grid`], one chain with a perturbation's
//! variant, on which the perturbation makes the stage before the file
//! morphism fail.
//!
//! Each scenario runs a normal run, then an update, of each of the grid's
//! packages, as `cargo test --workspace` runs them, in children that record
//! each hypercase's fate and files and whether its test failed, each run of a
//! morphism's function, and each note's closing and what it claims, in
//! both runs ([`hypercase::testkit::Observed`]). A packed grid's scenarios,
//! every topology grid's but the perturbation grid's, are variants of one
//! archive, which each run reads at once. Where a note is of a known gap
//! with hypercases past it, or its closing claims what normal runs after the
//! update do, the scenario runs one. Then a [`Judge`] checks every note's
//! closing holds, and each claim it makes ([`crate::claim_checks`]).

pub mod observe;
pub mod topology;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use hypercase::archive::{self, Archive, InputId, InputKind, Outcome, TestId, View};
use hypercase::internal::{registry, revmap};
use hypercase::testkit::{Claims, NOTE_KINDS, OBSERVE_ENV, Observed};
use hypercase::toolchain::{LANG, TEST_COMMAND};

use crate::claim_checks::CLAIM_CHECKS;
use crate::fixtures::FIXTURE_UPDATE;
use crate::sandbox::{Run, Sandbox, rust_registry, show};
use observe::Updated;

/// An edit of an archive. Go: a gridEdit's fn.
pub type EditFn = Arc<dyn Fn(&mut Archive) + Send + Sync>;

/// One side of a scenario: an edit of the grid's archive. Go: gridEdit.
#[derive(Clone)]
pub struct GridEdit {
    pub name: String,
    pub f: EditFn,
}

/// The edit named `name`.
pub fn edit(name: &str, f: EditFn) -> GridEdit {
    GridEdit {
        name: name.to_owned(),
        f,
    }
}

/// An edit that changes nothing. Go: func(*archive.Archive) {}.
pub fn none() -> EditFn {
    Arc::new(|_| {})
}

/// Sets a section, adding it at the end when the archive lacks it. Go:
/// step7_test.go's set.
pub fn set(name: &str, data: &str) -> EditFn {
    let (name, data) = (name.to_owned(), data.to_owned());
    Arc::new(move |a| crate::sandbox::set(&name, &data)(a))
}

/// Adds a section before the first whose name starts with `before`. Go:
/// step7_test.go's insert.
pub fn insert(name: &str, data: &str, before: &str) -> EditFn {
    let (name, data, before) = (name.to_owned(), data.to_owned(), before.to_owned());
    Arc::new(move |a| crate::sandbox::insert(&name, &data, &before)(a))
}

/// Removes the sections whose names start with `prefix`. Go:
/// step7_test.go's drop.
pub fn drop(prefix: &str) -> EditFn {
    let prefix = prefix.to_owned();
    Arc::new(move |a| crate::sandbox::drop_sections(&prefix)(a))
}

/// Each edit in turn. Go: seq.
pub fn seq(fns: Vec<EditFn>) -> EditFn {
    Arc::new(move |a| {
        for f in &fns {
            f(a);
        }
    })
}

/// An edit of the archive, made of edits of each side. Go: gridScenario.
#[derive(Clone)]
pub struct GridScenario {
    pub name: String,
    pub edits: Vec<GridEdit>,
}

/// Every scenario of one edit from each list, in order. Go: cross.
pub fn cross(lists: &[Vec<GridEdit>]) -> Vec<GridScenario> {
    let mut scs = vec![GridScenario {
        name: String::new(),
        edits: Vec::new(),
    }];
    for l in lists {
        let mut next = Vec::new();
        for sc in &scs {
            for e in l {
                let name = format!("{} + {}", sc.name, e.name);
                let mut edits = sc.edits.clone();
                edits.push(e.clone());
                next.push(GridScenario {
                    name: name.strip_prefix(" + ").unwrap_or(&name).to_owned(),
                    edits,
                });
            }
        }
        scs = next;
    }
    scs
}

/// The edits of a list whose names start with each prefix and a space, in
/// the order given. Go: editsOf.
pub fn edits_of(l: &[GridEdit], prefixes: &[&str]) -> Vec<GridEdit> {
    prefixes
        .iter()
        .map(|p| {
            l.iter()
                .find(|e| e.name.starts_with(&format!("{p} ")))
                .unwrap_or_else(|| panic!("no edit {p}"))
                .clone()
        })
        .collect()
}

/// A gap marks a test's hypercase of a grid's base with a gap, in the
/// grid's prep, before the first update, which writes the hypercase, a known
/// gap: its test fails on the base, through the fail-on instruction at the
/// section `at`, whose text a file the test reads contains. The
/// instruction goes before the first section whose name starts with
/// `before`. A variant that changes what the text is found in passes the
/// test. Go: gap.
#[derive(Clone, Copy, Debug)]
pub struct Gap {
    pub test: &'static str,
    pub at: &'static str,
    pub text: &'static str,
    pub before: &'static str,
}

impl Gap {
    /// The grid's prep that marks the hypercase, in `archive`, after `first`,
    /// if it is some. Go: gap.prep.
    pub fn prep(self, archive: &str, first: Option<Prep>) -> Prep {
        let archive = archive.to_owned();
        Arc::new(move |s: &mut Sandbox| {
            if let Some(first) = &first {
                first(s);
            }
            let f = seq(vec![
                insert(
                    "gaps",
                    &format!(
                        "{} The importer reads quoted fields. Waits on sheets#9.\n",
                        rust_test(self.test)
                    ),
                    "in/",
                ),
                insert(self.at, &format!("{}\n", self.text), self.before),
            ]);
            s.edit(
                &archive,
                &format!(
                    "mark {}'s hypercase, whose test fails on the base",
                    self.test
                ),
                |a| f(a),
            );
        })
    }
}

/// A package of a grid, as `cargo test --workspace` runs it: its
/// directory, from the sandbox, and its registration. Go: childRun, whose
/// update runAll sets.
#[derive(Clone, Debug)]
pub struct GridPkg {
    pub pkg: String,
    pub registration: String,
}

impl GridPkg {
    pub fn new(pkg: &str, registration: &str) -> GridPkg {
        GridPkg {
            pkg: pkg.to_owned(),
            registration: registration.to_owned(),
        }
    }
}

/// What a grid does before its first update.
pub type Prep = Arc<dyn Fn(&mut Sandbox) + Send + Sync>;

/// A fixture, the packages that run over it, and the scenarios run on its
/// archive. A packed grid's scenarios are hand-written variants of its
/// archive, which its prep writes and the first update writes the hypercases
/// of, each named for its scenario and then edited by it, so that each run
/// reads them all at once, and each update writes the archive once: an
/// update's every write of an archive syncs it to disk. Go: closingGrid.
#[derive(Clone, Default)]
pub struct ClosingGrid {
    pub name: String,
    pub fixture: String,
    /// The fixture's archives left out.
    pub remove: Vec<String>,
    /// What is done before the first update.
    pub prep: Option<Prep>,
    /// The archive the scenarios edit.
    pub archive: String,
    /// The packages, as `cargo test --workspace` runs them.
    pub pkgs: Vec<GridPkg>,
    /// In a package that doesn't own a file morphism: each test past it,
    /// "`<pkg>` `<test>`", and the morphism.
    pub unowned: BTreeMap<String, String>,
    pub scenarios: Vec<GridScenario>,
    pub packed: bool,
}

impl ClosingGrid {
    /// The fixture, written by one update, by path, in a sandbox of the
    /// child `child`. Go: clean.
    pub fn clean(&self, child: &str) -> BTreeMap<String, Vec<u8>> {
        let mut s = Sandbox::new(
            child,
            &format!("TestClosings/grid/{}", self.name),
            &self.fixture,
        );
        for p in &self.remove {
            s.remove(p, "leave the grid's archive");
        }
        if let Some(prep) = &self.prep {
            prep(&mut s);
        }
        for (i, r) in self.run_all(&s, true, None).iter().enumerate() {
            if !r.ok() {
                panic!(
                    "the first update of {:?} failed:\n{}",
                    self.pkgs[i].pkg,
                    show(r)
                );
            }
        }
        let clean = s.snapshot();
        s.finish();
        clean
    }

    /// Runs each package at once, as `cargo test --workspace` runs them,
    /// each recording what it observes to `observe`, then its index, if
    /// `observe` is given. Go: runAll.
    pub fn run_all(&self, s: &Sandbox, update: bool, observe: Option<&Path>) -> Vec<Run> {
        std::thread::scope(|scope| {
            let handles: Vec<_> = self
                .pkgs
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    scope.spawn(move || {
                        let mut env = Vec::new();
                        if update {
                            env.push(format!("{FIXTURE_UPDATE}=1"));
                        }
                        if let Some(o) = observe {
                            env.push(format!("{OBSERVE_ENV}={}-{i}.jsonl", o.display()));
                        }
                        let env: Vec<&str> = env.iter().map(String::as_str).collect();
                        s.exec(&c.pkg, &c.registration, &env, &[])
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("a child's run"))
                .collect()
        })
    }

    /// The perturbations that some package's registry, after the update,
    /// records it owns. Go: owners.
    pub fn owners(&self, s: &Sandbox) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for c in &self.pkgs {
            let reg = registry::parse(&s.read(&rust_registry(&c.pkg)))
                .unwrap_or_else(|e| panic!("reading {}'s registry: {e}", c.registration));
            for typ in &reg.formats {
                for tr in &typ.perturbations {
                    if tr.owned {
                        out.insert(tr.name.clone());
                    }
                }
            }
        }
        out
    }

    /// Runs one scenario, and the runs after it that its closings' claims
    /// need, judges it, and returns what its notes reach, and what is
    /// wrong. Go: run.
    pub fn run(
        &self,
        child: &str,
        clean: &BTreeMap<String, Vec<u8>>,
        sc: &GridScenario,
    ) -> (Reach, Vec<String>) {
        let mut s = Sandbox::new(
            child,
            &format!("TestClosings/grid/{}/{}", self.name, sc.name),
            "",
        );
        for (p, data) in clean {
            s.write(p, data, "the clean fixture");
        }
        for e in &sc.edits {
            s.edit(&self.archive, &e.name, |a| (e.f)(a));
        }
        let before = Rc::new(index(s.merged(&self.archive)));
        let dir = s.temp_dir();
        let mut logs = ChildLogs::default();
        let mut runs = |name: &str, update: bool| -> Vec<Observed> {
            let rs = self.run_all(&s, update, Some(&dir.join(name)));
            let mut obs = Vec::new();
            for (i, r) in rs.into_iter().enumerate() {
                logs.0
                    .push((name.to_owned(), self.pkgs[i].registration.clone(), r));
                obs.extend(read_observed(&dir.join(format!("{name}-{i}.jsonl"))));
            }
            obs
        };
        let normal = runs("normal", false);
        let update = runs("update", true);
        let after = Rc::new(index(s.merged(&self.archive)));
        let u = Updated::new(
            after,
            self.owners(&s),
            hypercases(&update),
            morphism_runs(&update, false),
            hypercases(&normal),
            morphism_runs(&normal, true),
        );
        let mut j = Judge::new(self, before, normal, update, u);
        if j.needs_post() {
            j.u.post = hypercases(&runs("post", false));
        }
        j.judge();
        let mut errors = j.errors;
        if !errors.is_empty() {
            errors.extend(logs.log(&s));
        }
        s.finish();
        (j.reach, errors)
    }

    /// Runs a packed grid's scenarios, and the runs after them that their
    /// closings' claims need, judges each scenario on the records of its
    /// variant, as [`ClosingGrid::run`] judges its one, and returns what
    /// the notes of each that ran reach, by its name, and what is wrong,
    /// each by the scenario it is of, or "base". Go: runPacked.
    pub fn run_packed(
        &self,
        child: &str,
        clean: &BTreeMap<String, Vec<u8>>,
    ) -> (BTreeMap<String, Reach>, Vec<String>) {
        let mut s = Sandbox::new(child, &format!("TestClosings/grid/{}", self.name), "");
        for (p, data) in clean {
            s.write(p, data, "the clean fixture");
        }
        s.edit(&self.archive, "the scenarios", |a| {
            // Each scenario edits its variant's sections alone, so its
            // edits read those, and not every section of the archive.
            let mut order: Vec<String> = Vec::new();
            let mut of: BTreeMap<String, Vec<archive::Section>> = BTreeMap::new();
            for sec in &a.sections {
                let (id, _) = archive::split_input(&sec.name);
                let prefix = id.prefix();
                if !of.contains_key(&prefix) {
                    order.push(prefix.clone());
                }
                of.entry(prefix).or_default().push(sec.clone());
            }
            for sc in &self.scenarios {
                let prefix = format!("{}/", packed_prefix(&sc.name));
                let mut v = Archive {
                    comment: Vec::new(),
                    sections: of.get(&prefix).cloned().unwrap_or_default(),
                };
                for e in &sc.edits {
                    (e.f)(&mut v);
                }
                for sec in &v.sections {
                    if !sec.name.starts_with(&prefix) {
                        panic!(
                            "the scenario {} edits {}, which is no section of its variant's",
                            sc.name, sec.name
                        );
                    }
                }
                if !of.contains_key(&prefix) {
                    order.push(prefix.clone());
                }
                of.insert(prefix, v.sections);
            }
            a.sections = order
                .iter()
                .flat_map(|p| of.get(p).cloned().unwrap_or_default())
                .collect();
            *a = a.place();
            if let Err(ps) = a.check_with_written() {
                panic!("the scenarios make an archive with problems of form: {ps:?}");
            }
        });
        let before = Rc::new(index(s.merged(&self.archive)));
        let dir = s.temp_dir();
        let mut logs = ChildLogs::default();
        let mut runs = |name: &str, update: bool| -> BTreeMap<String, Vec<Observed>> {
            let mut obs = Vec::new();
            for (i, r) in self
                .run_all(&s, update, Some(&dir.join(name)))
                .into_iter()
                .enumerate()
            {
                let got = read_observed(&dir.join(format!("{name}-{i}.jsonl")));
                if got.is_empty() {
                    panic!(
                        "the {name} run of {} recorded nothing:\n{}",
                        self.pkgs[i].registration,
                        show(&r)
                    );
                }
                logs.0
                    .push((name.to_owned(), self.pkgs[i].registration.clone(), r));
                obs.extend(got);
            }
            by_input(obs)
        };
        let normal = runs("normal", false);
        let update = runs("update", true);
        let after = Rc::new(index(s.merged(&self.archive)));
        let owners = self.owners(&s);
        let mut errors = Vec::new();
        // The inputs judged: the base, and each scenario's variant. Every
        // record is of one of them.
        let base = self
            .archive
            .strip_prefix("testdata/")
            .unwrap_or(&self.archive);
        let base = base.strip_suffix(".txtar").unwrap_or(base).to_owned();
        let mut input_names = vec![base.clone()];
        for sc in &self.scenarios {
            input_names.push(format!("{base}/{}", packed_prefix(&sc.name)));
        }
        for run in [&normal, &update] {
            for (c, obs) in run {
                if !input_names.contains(c) {
                    errors.push(format!(
                        "the runs record the input {c}, which no judge reads: {:?}",
                        obs[0]
                    ));
                }
            }
        }
        let empty = Vec::new();
        let mut judges = Vec::new();
        let mut post = false;
        for c in &input_names {
            let n = normal.get(c).unwrap_or(&empty).clone();
            let up = update.get(c).unwrap_or(&empty).clone();
            let u = Updated::new(
                after.clone(),
                owners.clone(),
                hypercases(&up),
                morphism_runs(&up, false),
                hypercases(&n),
                morphism_runs(&n, true),
            );
            let j = Judge::new(self, before.clone(), n, up, u);
            post = post || j.needs_post();
            judges.push(j);
        }
        if post {
            let obs = runs("post", false);
            for (j, c) in judges.iter_mut().zip(&input_names) {
                j.u.post = hypercases(obs.get(c).unwrap_or(&empty));
            }
        }
        // The base is judged as each scenario is, and what its notes reach
        // is no scenario's.
        let mut out = BTreeMap::new();
        let mut judges = judges.into_iter();
        let mut j = judges.next().expect("the base's judge");
        j.judge();
        errors.extend(j.errors.into_iter().map(|e| format!("base: {e}")));
        for (sc, mut j) in self.scenarios.iter().zip(judges) {
            j.judge();
            errors.extend(j.errors.into_iter().map(|e| format!("{}: {e}", sc.name)));
            out.insert(sc.name.clone(), j.reach);
        }
        if !errors.is_empty() {
            errors.extend(logs.log(&s));
        }
        s.finish();
        (out, errors)
    }
}

/// A scenario's runs of its children, which its failure logs: each run,
/// the registration it ran, and what it left. Go: childLogs.
#[derive(Default)]
struct ChildLogs(Vec<(String, String, Run)>);

impl ChildLogs {
    /// Each run, with what its child left. Go: log.
    fn log(&self, s: &Sandbox) -> Vec<String> {
        self.0
            .iter()
            .map(|(run, registration, r)| {
                format!(
                    "the {run} run of {registration}:\n{}",
                    s.sandboxed(&show(r))
                )
            })
            .collect()
    }
}

/// Names the variant that holds a packed grid's scenario. Go:
/// packedPrefix.
pub fn packed_prefix(scenario: &str) -> String {
    format!("variant/{scenario}")
}

/// Records by their input. Go: byInput.
pub fn by_input(obs: Vec<Observed>) -> BTreeMap<String, Vec<Observed>> {
    let mut out: BTreeMap<String, Vec<Observed>> = BTreeMap::new();
    for o in obs {
        out.entry(o.input.clone()).or_default().push(o);
    }
    out
}

/// The records of the file `path`, one JSON object to a line, or none
/// where there is no file. Go: readObserved.
pub fn read_observed(path: &Path) -> Vec<Observed> {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => panic!("{}: {e}", path.display()),
    };
    data.split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| Observed::parse(l).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .collect()
}

/// A note's kind, and the form of its closing: default, cantTell, or, for
/// a staged closing, the first word of the update's fate, and
/// runs-another for a fate of runs on another value than the normal
/// run's, which ran the hypercase on one. Go: closingPair, ordered as
/// comparePairs orders them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosingPair {
    pub kind: String,
    pub form: String,
}

impl Ord for ClosingPair {
    fn cmp(&self, other: &ClosingPair) -> Ordering {
        format!("{} {}", self.kind, self.form).cmp(&format!("{} {}", other.kind, other.form))
    }
}

impl PartialOrd for ClosingPair {
    fn partial_cmp(&self, other: &ClosingPair) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The pairs a note can give: each kind the package declares, as
/// [`NOTE_KINDS`] names them, with each form, but those an exclusion takes
/// out, each saying why no note gives them, and what is wrong with the
/// exclusions: one of a kind or a form that is none, or with no reason.
/// The staged forms are the words the package begins a fate with,
/// [`FATE_VERBS`](hypercase::testkit::FATE_VERBS). Go: closingPairs.
pub fn closing_pairs() -> (Vec<ClosingPair>, Vec<String>) {
    let mut forms: Vec<&str> = vec!["default", "cantTell", "runs-another"];
    forms.extend(hypercase::testkit::FATE_VERBS);
    let staged: Vec<&str> = forms.iter().copied().filter(|f| *f != "default").collect();
    let exclusions: [(&str, Vec<&str>, &str); 9] = [
        (
            "fault",
            vec!["runs"],
            "a fault is of a hypercase the normal run ran on a value, which the update doesn't run as a hypercase that ran nothing",
        ),
        (
            "file",
            vec!["runs"],
            "a file is one the normal run's run of the hypercase made, so the hypercase ran on a value",
        ),
        (
            "knownGap",
            vec!["runs"],
            "a known gap's note is of its run on a value, or its committed files, which a hypercase that ran nothing has none of",
        ),
        (
            "closed",
            vec!["runs"],
            "a closed gap's note is of a hypercase whose test ran on a value and passed, which the update doesn't run as a hypercase that ran nothing",
        ),
        (
            "gap",
            vec!["runs-another"],
            "a gap's note is of a hypercase that ran nothing, which the update never runs on another value",
        ),
        (
            "probeFault",
            vec!["runs-another"],
            "a probe's fault is of a hypercase that ran nothing, which the update never runs on another value",
        ),
        (
            "productOrphan",
            vec!["skipped", "panicked", "fault"],
            "a file morphism's product is a morphism's, which has no probe to skip it or fail it",
        ),
        (
            "inputs",
            staged.clone(),
            "a note of a variant's inputs is about no one hypercase, so it closes on its default",
        ),
        (
            "variantsGap",
            staged,
            "a variant/* line that marks no hypercase is about no one hypercase, so it closes on its default",
        ),
    ];
    let mut names: Vec<&str> = NOTE_KINDS.to_vec();
    names.sort();
    let mut errors = Vec::new();
    let mut out: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (kind, fs, why) in &exclusions {
        if !names.contains(kind) {
            errors.push(format!(
                "closingPairs excludes forms of the kind {kind}, which is no kind of note's: {names:?}"
            ));
        }
        for f in fs {
            if !forms.contains(f) {
                errors.push(format!("closingPairs excludes the form {f} of {kind} notes, which is no form of a closing's: {forms:?}"));
            }
        }
        if why.trim().is_empty() {
            errors.push(format!(
                "closingPairs excludes {fs:?} of {kind} notes, and says no reason"
            ));
        }
        out.entry(kind).or_default().extend(fs);
    }
    let mut ps = Vec::new();
    for kind in &names {
        for form in &forms {
            if !out.get(kind).is_some_and(|fs| fs.contains(form)) {
                ps.push(ClosingPair {
                    kind: (*kind).to_owned(),
                    form: (*form).to_owned(),
                });
            }
        }
    }
    (ps, errors)
}

/// The names of the fields of a closing's claims, as Go names them, in
/// their order, each with whether it is set in `cl`. Its pattern names
/// every field, so a field added to [`Claims`] is a field here too. Go:
/// claimFields, which reads the fields' names by reflection, and the
/// judge's IsZero of each.
pub fn claim_fields(cl: &Claims) -> [(&'static str, bool); 23] {
    let Claims {
        does,
        another,
        variant,
        reruns,
        reads,
        unwritten,
        cant_tell,
        past_fresh,
        run_writes,
        may_write,
        outcome,
        differs,
        panic,
        nothing,
        marked_with_files,
        writes,
        only_adds,
        leaves,
        removes,
        removes_inputs,
        writes_inputs,
        rewrites_inputs,
        owner_rewrites_inputs,
    } = cl;
    [
        ("Does", !does.is_empty()),
        ("Another", *another),
        ("Variant", !variant.is_empty()),
        ("Reruns", !reruns.is_empty()),
        ("Reads", !reads.is_empty()),
        ("Unwritten", !unwritten.is_empty()),
        ("CantTell", !cant_tell.is_empty()),
        ("PastFresh", *past_fresh),
        ("RunWrites", *run_writes),
        ("MayWrite", !may_write.is_empty()),
        ("Outcome", !outcome.is_empty()),
        ("Differs", *differs),
        ("Panic", *panic),
        ("Nothing", *nothing),
        ("MarkedWithFiles", *marked_with_files),
        ("Writes", !writes.is_empty()),
        // Go's IsZero of a slice is whether it is nil: the claims a run
        // records give an empty OnlyAdds as none.
        ("OnlyAdds", !only_adds.is_empty()),
        ("Leaves", !leaves.is_empty()),
        ("Removes", !removes.is_empty()),
        ("RemovesInputs", !removes_inputs.is_empty()),
        ("WritesInputs", !writes_inputs.is_empty()),
        ("RewritesInputs", !rewrites_inputs.is_empty()),
        ("OwnerRewritesInputs", !owner_rewrites_inputs.is_empty()),
    ]
}

/// What a scenario's notes reach: the pairs of a normal run's notes, and
/// the fields of the claims some note sets, and some note leaves unset, and
/// whether a normal run's closing says the update stages a perturbation's
/// variant on what the perturbation makes and the input stops at a
/// morphism before every file morphism on the hypercase's path, where it names
/// no file morphism: restaged. Go: reach.
#[derive(Clone, Debug, Default)]
pub struct Reach {
    pub pairs: Vec<ClosingPair>,
    pub set: BTreeSet<&'static str>,
    pub unset: BTreeSet<&'static str>,
    pub restaged: bool,
}

/// A hypercase of a run: its package, its input, its input's prefix, and its
/// test, ordered as Go's compareHypercases orders them, by package, input and
/// test. Go: hypercaseKey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HypercaseKey {
    pub pkg: String,
    pub c: String,
    pub prefix: String,
    pub test: String,
}

impl HypercaseKey {
    /// The hypercase a record is of.
    pub fn of(o: &Observed) -> HypercaseKey {
        HypercaseKey {
            pkg: o.pkg.clone(),
            c: o.input.clone(),
            prefix: o.prefix.clone(),
            test: o.test.clone(),
        }
    }
}

impl Ord for HypercaseKey {
    fn cmp(&self, other: &HypercaseKey) -> Ordering {
        format!("{} {} {}", self.pkg, self.c, self.test)
            .cmp(&format!("{} {} {}", other.pkg, other.c, other.test))
            .then_with(|| self.prefix.cmp(&other.prefix))
    }
}

impl PartialOrd for HypercaseKey {
    fn partial_cmp(&self, other: &HypercaseKey) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Each hypercase's record of a run. Go: hypercases.
pub fn hypercases(obs: &[Observed]) -> BTreeMap<HypercaseKey, Observed> {
    obs.iter()
        .filter(|o| o.record == "hypercase")
        .map(|o| (HypercaseKey::of(o), o.clone()))
        .collect()
}

/// A morphism whose function ran on an input, in a package. Go:
/// morphismKey.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MorphismKey {
    pub pkg: String,
    pub c: String,
    pub morphism: String,
}

impl MorphismKey {
    pub fn new(pkg: &str, c: &str, morphism: &str) -> MorphismKey {
        MorphismKey {
            pkg: pkg.to_owned(),
            c: c.to_owned(),
            morphism: morphism.to_owned(),
        }
    }
}

/// The morphisms whose functions a run ran, on each input, in each package,
/// but, where `as_update` is false, in a normal run's staging of an input as
/// its update stages it. Go: morphismRuns.
pub fn morphism_runs(obs: &[Observed], as_update: bool) -> BTreeSet<MorphismKey> {
    obs.iter()
        .filter(|o| o.record == "morphism" && (as_update || !o.as_update))
        .map(|o| MorphismKey::new(&o.pkg, &o.input, &o.morphism))
        .collect()
}

/// The hypercases past a note's hypercase, in its package and input, by the update's
/// records: those whose path holds the hypercase's test. Go: past.
pub fn past(hypercases: &BTreeMap<HypercaseKey, Observed>, n: &Observed) -> Vec<HypercaseKey> {
    hypercases
        .iter()
        .filter(|(k, o)| {
            !n.test.is_empty() && k.pkg == n.pkg && k.c == n.input && o.path.contains(&n.test)
        })
        .map(|(k, _)| k.clone())
        .collect()
}

/// Says how a note's body mentions the update, which is its closing's to
/// name, or "": by the update command, its variable, or the word
/// "update", in any case. Go: updateInBody.
pub fn update_in_body(body: &str) -> String {
    let cmd = format!("{FIXTURE_UPDATE}=1 {}", TEST_COMMAND.rust);
    if body.contains(&cmd) {
        return format!("the update command, {cmd}");
    }
    if body.contains(FIXTURE_UPDATE) {
        return format!("the update variable, {FIXTURE_UPDATE}");
    }
    if body.to_lowercase().contains("update") {
        return r#"the word "update""#.to_owned();
    }
    String::new()
}

fn run_name(update: bool) -> &'static str {
    if update { "update" } else { "normal run" }
}

/// What a claim's check reads of the run that gave the note: the note,
/// what its closing claims, the note's kind, as [`NOTE_KINDS`] names it,
/// the archive before the runs, and, for a note of a hypercase, this run's
/// record of the hypercase: the normal run's, or, for an update's note, the
/// update's. What the runs did, the update and the normal run's records of
/// the hypercases and morphisms, is the check's other argument, an
/// [`Updated`]. Go: noteCheck.
pub struct NoteCheck<'a> {
    pub g: &'a ClosingGrid,
    pub n: Observed,
    pub cl: Claims,
    pub kind: String,
    pub hypercase: bool,
    pub this: Observed,
    pub before: Rc<Indexed>,
}

impl NoteCheck<'_> {
    /// Whether the closing says what the update does, or that the package
    /// can't tell. Go: staged.
    pub fn staged(&self) -> bool {
        !self.cl.does.is_empty() || !self.cl.cant_tell.is_empty()
    }

    /// Names a file of the note's hypercase, by its path under
    /// `out/<test>/<lang>/`. Go: out.
    pub fn out(&self, p: &str) -> String {
        input_at(&self.n.prefix)
            .out(&rust_test(&self.n.test), p)
            .to_string()
    }
}

/// The test of the name that the Rust hypercase runs, which runs every hypercase
/// of the closings' fixtures. Go: goTest.
pub fn rust_test(name: &str) -> TestId {
    TestId::new(name, LANG.rust)
}

/// The input whose sections' names start with `prefix`, as the update's
/// records give it. Go: inputAt.
pub fn input_at(prefix: &str) -> InputId {
    archive::split_input(prefix).0
}

/// A section of an archive, and whether it has it. Go: section.
pub fn section(x: &Indexed, name: &str) -> (String, bool) {
    match x.by_name.get(name) {
        Some(data) => (data.clone(), true),
        None => (String::new(), false),
    }
}

/// A judge checks one scenario's records. Go: judge.
pub struct Judge<'a> {
    g: &'a ClosingGrid,
    before: Rc<Indexed>,
    normal: Vec<Observed>,
    update: Vec<Observed>,
    u: Updated,
    reach: Reach,
    errors: Vec<String>,
}

impl<'a> Judge<'a> {
    fn new(
        g: &'a ClosingGrid,
        before: Rc<Indexed>,
        normal: Vec<Observed>,
        update: Vec<Observed>,
        u: Updated,
    ) -> Judge<'a> {
        Judge {
            g,
            before,
            normal,
            update,
            u,
            reach: Reach::default(),
            errors: Vec::new(),
        }
    }

    fn kind(n: &Observed) -> Option<&'static str> {
        usize::try_from(n.kind)
            .ok()
            .and_then(|k| NOTE_KINDS.get(k))
            .copied()
    }

    /// Whether the scenario's claims need a normal run after the update:
    /// for a known gap's note of a hypercase with hypercases past it, whose closing says
    /// whether they fail in normal runs, or a note that claims they do.
    /// Go: needsPost.
    fn needs_post(&self) -> bool {
        self.normal.iter().chain(&self.update).any(|n| {
            n.record == "note"
                && (n.claims.as_ref().is_some_and(|cl| cl.past_fresh)
                    || Judge::kind(n) == Some("knownGap")
                        && !past(&self.u.hypercases, n).is_empty())
        })
    }

    fn judge(&mut self) {
        let nc = hypercases(&self.normal);
        self.reach.set.clear();
        self.reach.unset.clear();
        let notes: Vec<Observed> = self
            .normal
            .iter()
            .chain(&self.update)
            .filter(|n| n.record == "note")
            .cloned()
            .collect();
        for n in notes {
            let key = HypercaseKey::of(&n);
            let mut u = self.u.clone();
            let cl = n
                .claims
                .clone()
                .unwrap_or_else(|| panic!("a note's record holds no claims: {n:?}"));
            let mut c = NoteCheck {
                g: self.g,
                n: n.clone(),
                cl: in_merged_names(&cl),
                kind: Judge::kind(&n).unwrap_or("").to_owned(),
                hypercase: false,
                this: Observed::default(),
                before: self.before.clone(),
            };
            let mut nr = Observed::default();
            let bad = |errors: &mut Vec<String>, nr: &Observed, uhc: &Observed, msg: String| {
                errors.push(format!(
                    "{}, {}, in {}, in the {}: {msg}\nthe note: {}\n{}\nits claims: {cl:?}\nthe normal run's hypercase: {nr:?}\nthe update's: {uhc:?}",
                    n.input,
                    n.test,
                    n.pkg,
                    run_name(n.update),
                    n.body,
                    n.closing
                ));
            };
            if !n.test.is_empty() {
                // A normal run's note is of a hypercase both runs record, and an
                // update's of one the update records: a normal run that
                // finds a variant's inputs invalid runs none of its hypercases.
                let nok = match nc.get(&key) {
                    Some(r) => {
                        nr = r.clone();
                        true
                    }
                    None => false,
                };
                let uok = match self.u.hypercases.get(&key) {
                    Some(r) => {
                        u.hypercase = r.clone();
                        true
                    }
                    None => {
                        u.hypercase = Observed::default();
                        false
                    }
                };
                if !uok || !nok && !n.update {
                    bad(
                        &mut self.errors,
                        &nr,
                        &u.hypercase,
                        format!("the normal run recorded the hypercase: {nok}, the update: {uok}"),
                    );
                    continue;
                }
                c.hypercase = true;
                c.this = if n.update {
                    u.hypercase.clone()
                } else {
                    nr.clone()
                };
                if c.this.fate != n.this {
                    bad(
                        &mut self.errors,
                        &nr,
                        &u.hypercase,
                        format!(
                            "the note's staging has this run's fate as {:?}, and the hypercase's is {:?}",
                            n.this, c.this.fate
                        ),
                    );
                }
            }
            let how = update_in_body(&n.body);
            if !how.is_empty() {
                bad(
                    &mut self.errors,
                    &nr,
                    &u.hypercase,
                    format!(
                        "the note's body mentions the update, by {how}, which is its closing's to name"
                    ),
                );
            }
            for (f, set) in claim_fields(&c.cl) {
                if set {
                    self.reach.set.insert(f);
                } else {
                    self.reach.unset.insert(f);
                }
            }
            let mut form = n.form.clone();
            match form.as_str() {
                "default" => {
                    if n.closing != n.default {
                        bad(
                            &mut self.errors,
                            &nr,
                            &u.hypercase,
                            "the closing is the default, and differs from it".to_owned(),
                        );
                    }
                }
                "staged" => {
                    let verb =
                        c.cl.does
                            .split_once(' ')
                            .map_or(c.cl.does.as_str(), |(v, _)| v);
                    form = verb.to_owned();
                    if c.cl.another {
                        form.push_str("-another");
                    }
                }
                "cantTell" => {}
                _ => bad(
                    &mut self.errors,
                    &nr,
                    &u.hypercase,
                    format!("the note's form is {form:?}"),
                ),
            }
            for (name, check) in CLAIM_CHECKS {
                let msg = check(&c, &u).message();
                if !msg.is_empty() {
                    bad(
                        &mut self.errors,
                        &nr,
                        &u.hypercase,
                        format!("{name}: {msg}"),
                    );
                }
            }
            if n.update {
                // An update tells nothing of itself: each note closes on its
                // default, whose claims hold of the update, as checked.
                if form != "default" {
                    bad(
                        &mut self.errors,
                        &nr,
                        &u.hypercase,
                        format!("an update's note has a {form} closing"),
                    );
                }
                continue;
            }
            if n.test.is_empty() && form != "default" {
                bad(
                    &mut self.errors,
                    &nr,
                    &u.hypercase,
                    format!("a variant's note about no one hypercase has a {form} closing"),
                );
            }
            if !c.cl.variant.is_empty()
                && c.cl.does.starts_with("stopped ")
                && c.cl.reruns.is_empty()
                && !u.hypercase.path.is_empty()
            {
                self.reach.restaged = true;
            }
            if n.declined {
                // The update declines the variant too.
                for k in self.u.hypercases.keys() {
                    if k.pkg == n.pkg && k.c == n.input {
                        bad(
                            &mut self.errors,
                            &nr,
                            &u.hypercase,
                            format!(
                                "the update runs {}'s hypercase of the variant the normal run finds declined",
                                k.test
                            ),
                        );
                    }
                }
            }
            let kind = Judge::kind(&n);
            if kind.is_none() {
                bad(
                    &mut self.errors,
                    &nr,
                    &u.hypercase,
                    format!("the note's kind is {}, which no noteKind is", n.kind),
                );
            }
            self.reach.pairs.push(ClosingPair {
                kind: kind.unwrap_or("").to_owned(),
                form,
            });
        }
        self.written();
        self.failed_with_notes();
    }

    /// Checks that, in each run, a hypercase's test fails where the run gives
    /// notes of the hypercase, which report closes, and only there. Go:
    /// failedWithNotes.
    fn failed_with_notes(&mut self) {
        for run in [&self.normal, &self.update] {
            let noted: BTreeSet<HypercaseKey> = run
                .iter()
                .filter(|o| o.record == "note" && !o.test.is_empty())
                .map(HypercaseKey::of)
                .collect();
            for o in run {
                if o.record != "hypercase" {
                    continue;
                }
                let k = HypercaseKey::of(o);
                if o.failed && !noted.contains(&k) {
                    self.errors.push(format!(
                        "{}, {}, in {}: the hypercase's test fails in the {} with no note of the hypercase: {o:?}",
                        o.input,
                        o.test,
                        o.pkg,
                        run_name(o.update)
                    ));
                } else if !o.failed && noted.contains(&k) {
                    self.errors.push(format!(
                        "{}, {}, in {}: the {} gives notes of the hypercase, and its test passes: {o:?}",
                        o.input,
                        o.test,
                        o.pkg,
                        run_name(o.update)
                    ));
                }
            }
        }
    }

    /// Checks each hypercase the update records against the archive after it: a
    /// hypercase it wrote holds its files, and a file morphism's its product,
    /// and a hypercase it didn't write is as it was. Each range of an inputs
    /// file it wrote names a section of the hypercase's view's directories,
    /// which holds the bytes the view had at the range's path, and lines of
    /// them ([`inputs_held`]). Go: written.
    fn written(&mut self) {
        let mut keys: Vec<&HypercaseKey> = self.u.hypercases.keys().collect();
        keys.sort_by(|a, b| format!("{} {}", a.c, a.test).cmp(&format!("{} {}", b.c, b.test)));
        let mut errors = Vec::new();
        for k in keys {
            let ur = &self.u.hypercases[k];
            let prefix = &ur.prefix;
            if !ur.ran || !ur.writable {
                if hypercase_sections(&self.before, prefix, &k.test)
                    != hypercase_sections(&self.u.after, prefix, &k.test)
                {
                    errors.push(format!("{}, {}, in {}: the update records it wrote nothing for the hypercase, and the hypercase changed: {ur:?}", k.c, k.test, k.pkg));
                }
                continue;
            }
            let msg = hypercase_written(&self.u.after, ur);
            if !msg.is_empty() {
                errors.push(format!("{}, {}, in {}: {msg}", k.c, k.test, k.pkg));
            }
            if ur.files.contains_key("inputs") {
                let msg = inputs_held(&self.u.after, ur, self.gap_on_path(ur), self.unowned(ur));
                if !msg.is_empty() {
                    errors.push(format!("{}, {}, in {}: {msg}", k.c, k.test, k.pkg));
                }
            }
        }
        self.errors.extend(errors);
    }

    /// Whether a hypercase is of a perturbation's variant that no package owns: no
    /// update rewrites the variant's inputs, so its own sections keep the
    /// bytes they had, and the update ran the hypercase on what the perturbation
    /// makes. Go: unowned.
    fn unowned(&self, ur: &Observed) -> bool {
        let (id, _) = archive::split_input(&ur.prefix);
        id.kind() == Some(InputKind::Perturbation) && !self.u.owners.contains(id.name())
    }

    /// Whether the last file morphism on a hypercase's path, the one whose
    /// product the hypercase's ranges name, has a hypercase that a gap marks
    /// and that has committed files in the update, in any package: the
    /// archive then keeps the morphism's committed product, and the hypercase's
    /// view is what the morphism made. Go: gapOnPath.
    fn gap_on_path(&self, ur: &Observed) -> bool {
        let Some(last) = ur.path.first() else {
            return false;
        };
        self.u.hypercases.iter().any(|(k, o)| {
            k.c == ur.input && k.prefix == ur.prefix && k.test == *last && o.marked_with_files
        })
    }
}

/// Whether the update did with a hypercase what the normal run did: the same
/// fate, files and product, written alike, and where both ran it, on the
/// same input view. A probe that fails the hypercase in both, alike, fails it
/// alike on any value. An update writes a known gap only to add
/// framework files it lacks, [`UPGRADED`], which the normal run says, as
/// the normal run made them. Go: sameHypercase.
pub fn same_hypercase(n: &Observed, u: &Observed) -> bool {
    if n.fate != u.fate
        || n.marked_with_files != u.marked_with_files
        || n.product != u.product
        || n.via != u.via
        || n.ran != u.ran
    {
        return false;
    }
    if n.fate == "runs" && n.on_value && u.on_value && n.view != u.view {
        return false;
    }
    if u.marked_with_files && u.writable {
        for (p, data) in &u.files {
            match n.files.get(p) {
                Some(made) if made == data && UPGRADED.contains(&p.as_str()) => {}
                _ => return false,
            }
        }
        return !u.files.is_empty();
    }
    n.writable == u.writable && n.files == u.files
}

/// The framework's files the upgrade adds to a known gap that lacks
/// them, by path under its test's directory. Go: upgraded.
pub const UPGRADED: [&str; 2] = ["outcome", "inputs"];

/// An archive whose sections are indexed once: by name, by the hypercase whose
/// files or product each is, and by the perturbation whose variant's inputs
/// each is. A packed grid's judges read its one archive for each of its
/// scenarios, so a scan of every section at each look would be quadratic
/// in the grid. Go: indexed.
#[derive(Debug)]
pub struct Indexed {
    pub a: Archive,
    pub by_name: BTreeMap<String, String>,
    /// Each hypercase's `out/<test>/<lang>/` and `via/<test>/<lang>/` sections,
    /// by name, under its input's prefix and its test.
    pub hypercases: BTreeMap<HypercaseAt, BTreeMap<String, String>>,
    /// Each file morphism's hypercase's `via/<test>/<lang>/` files, by their
    /// paths below it.
    pub products: BTreeMap<HypercaseAt, BTreeMap<String, String>>,
    /// Each perturbation's variant's in/ and delete sections, by name, under
    /// the perturbation's name.
    pub inputs: BTreeMap<String, BTreeMap<String, String>>,
}

/// A hypercase of an archive: its input's prefix, and its test. Go: hypercaseAt.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HypercaseAt {
    pub prefix: String,
    pub test: String,
}

/// `cl`, what a closing says, with each file it says the update writes,
/// adds, leaves or removes named as an archive merged with the members of
/// packed files names it, as the judge reads archives: a closing names a
/// file by its member's name in the archive's packed file in the Rust
/// harness directory. may_write stays as the note names its file. Go:
/// inMergedNames.
fn in_merged_names(cl: &Claims) -> Claims {
    let merged = |p: &str| {
        archive::parse_harness_path(LANG.rust, p).map_or_else(|_| p.to_owned(), |m| m.to_string())
    };
    let mut cl = cl.clone();
    cl.writes = merged(&cl.writes);
    cl.leaves = merged(&cl.leaves);
    cl.removes = merged(&cl.removes);
    cl.only_adds = cl.only_adds.iter().map(|p| merged(p)).collect();
    cl
}

/// Indexes an archive's sections. Go: index.
pub fn index(a: Archive) -> Indexed {
    let mut x = Indexed {
        a: Archive::default(),
        by_name: BTreeMap::new(),
        hypercases: BTreeMap::new(),
        products: BTreeMap::new(),
        inputs: BTreeMap::new(),
    };
    for s in &a.sections {
        let data = String::from_utf8_lossy(&s.data).into_owned();
        x.by_name.insert(s.name.clone(), data.clone());
        let Ok(m) = archive::parse_member(&s.name) else {
            continue;
        };
        let (input, top) = (m.input(), m.top());
        if (top == archive::OUT || top == archive::VIA) && m.test().lang() == LANG.rust {
            let at = HypercaseAt {
                prefix: input.prefix(),
                test: m.test().name().to_owned(),
            };
            x.hypercases
                .entry(at.clone())
                .or_default()
                .insert(s.name.clone(), data.clone());
            if top == archive::VIA {
                x.products
                    .entry(at)
                    .or_default()
                    .insert(m.path().to_owned(), data);
            }
        } else if input.kind() == Some(InputKind::Perturbation)
            && (top == archive::IN || top == archive::DELETE)
        {
            x.inputs
                .entry(input.name().to_owned())
                .or_default()
                .insert(s.name.clone(), data);
        }
    }
    x.a = a;
    x
}

/// A hypercase's files and product in an archive, by section. Go:
/// hypercaseSections.
pub fn hypercase_sections(x: &Indexed, prefix: &str, test: &str) -> BTreeMap<String, String> {
    x.hypercases
        .get(&hypercase_at(prefix, test))
        .cloned()
        .unwrap_or_default()
}

/// A file morphism's hypercase's product in an archive, by its files' paths
/// below `via/<test>/<lang>/`. Go: product.
pub fn product(x: &Indexed, prefix: &str, test: &str) -> BTreeMap<String, String> {
    x.products
        .get(&hypercase_at(prefix, test))
        .cloned()
        .unwrap_or_default()
}

/// A perturbation's variant's committed inputs in an archive, by section. Go:
/// inputs.
pub fn inputs(x: &Indexed, tr: &str) -> BTreeMap<String, String> {
    x.inputs.get(tr).cloned().unwrap_or_default()
}

fn hypercase_at(prefix: &str, test: &str) -> HypercaseAt {
    HypercaseAt {
        prefix: prefix.to_owned(),
        test: test.to_owned(),
    }
}

/// Whether a gap marks a hypercase, by its input's prefix and its test,
/// as the judge reads the gaps itself, apart from the archive package: the
/// base's gaps marks the base's hypercases and, with lines that start with
/// `perturbation/<name>/<lang>`, a perturbation's variant's, and a
/// hand-written variant's own gaps mark its hypercases. Go: marked.
pub fn marked(x: &Indexed, prefix: &str, test: &str) -> bool {
    let mut section = archive::GAPS.to_owned();
    let mut lead = format!("{} ", rust_test(test));
    let id = input_at(prefix);
    match id.kind() {
        Some(InputKind::Perturbation) => lead = format!("{id} {lead}"),
        Some(InputKind::Variant) => section = id.section(archive::GAPS).to_string(),
        None => {}
    }
    let data = x.by_name.get(&section).map_or("", String::as_str);
    data.split('\n').any(|l| l.starts_with(&lead))
}

/// An input view's files, by path. Go: viewFiles.
pub fn view_files(view: &View) -> Result<BTreeMap<String, String>, String> {
    use jenny::fs::Fs;
    let paths = archive::paths(view).map_err(|e| e.to_string())?;
    let mut out = BTreeMap::new();
    for p in paths {
        let data = view.read_file(&p).map_err(|e| e.to_string())?;
        out.insert(p, String::from_utf8_lossy(&data).into_owned());
    }
    Ok(out)
}

/// Says how the inputs file an update wrote for a hypercase doesn't map it into
/// the hypercase's view, or "". Each range names, as [`revmap::File::resolve`]
/// resolves it in the hypercase's language, a section under the directory that
/// commits the view's files: past a file morphism, the last one's
/// product's, `<prefix>via/<morphism>/<lang>/`; otherwise in/, or the
/// input's own `<prefix>in/`. The section holds the bytes the view had at
/// its path, and the range's lines are lines of them, unless the update
/// left the section as it was: past a file morphism whose hypercase a gap marks
/// while it has committed files, `gap_past`, or in the own in/ of a
/// perturbation's variant no package owns, `unowned`. Go: inputsHeld.
pub fn inputs_held(x: &Indexed, ur: &Observed, gap_past: bool, unowned: bool) -> String {
    let data = ur.files.get("inputs").map_or("", String::as_str);
    let files = match revmap::parse(data.as_bytes()) {
        Ok(files) => files,
        Err(e) => {
            return format!("the update wrote an inputs file that doesn't parse: {e}");
        }
    };
    let dirs: Vec<String> = match ur.path.first() {
        Some(last) => vec![input_at(&ur.prefix).via_dir(&rust_test(last))],
        None => vec![format!("{}in/", ur.prefix), "in/".to_owned()],
    };
    for f in &files {
        let f = f.resolve(&rust_test(&ur.test), false); // only its ranges are read
        let path = String::from_utf8_lossy(&f.path).into_owned();
        for r in &f.ranges {
            let sec = String::from_utf8_lossy(&r.section).into_owned();
            let Some(p) = dirs.iter().find_map(|d| sec.strip_prefix(d.as_str())) else {
                return format!(
                    "the inputs file maps {path} to the section {sec}, under none of {dirs:?}, which commit the files of the hypercase's view"
                );
            };
            if gap_past
                || unowned && !ur.prefix.is_empty() && sec.starts_with(&format!("{}in/", ur.prefix))
            {
                continue;
            }
            let view = ur.view.get(p);
            let (got, held) = section(x, &sec);
            let v = view.map_or("", String::as_str);
            let mut lines = v.matches('\n').count();
            if !v.is_empty() && !v.ends_with('\n') {
                lines += 1;
            }
            if view.is_none() {
                return format!(
                    "the inputs file maps {path} to the section {sec}, and the hypercase's view has no file {p}"
                );
            }
            if !held || got != v {
                return format!(
                    "the inputs file maps {path} to the section {sec}, which holds {got:?}, and the hypercase's view had {v:?} at {p}"
                );
            }
            if r.end > lines {
                return format!(
                    "the inputs file maps {path} to lines {} to {} of the section {sec}, which has {lines}",
                    r.start, r.end
                );
            }
        }
    }
    String::new()
}

/// Says how an archive doesn't hold what an update records it wrote for a
/// hypercase: its files, and a file morphism's product, or "". Go: hypercaseWritten.
pub fn hypercase_written(x: &Indexed, ur: &Observed) -> String {
    let out = input_at(&ur.prefix).out_dir(&rust_test(&ur.test));
    for (p, data) in &ur.files {
        let (got, ok) = section(x, &format!("{out}{p}"));
        if !ok || got != *data {
            return format!(
                "the update records it wrote {p} as {data:?}, and the archive has {got:?}"
            );
        }
    }
    if ur.via {
        let got = product(x, &ur.prefix, &ur.test);
        if got != ur.product {
            return format!(
                "the update records it wrote the product {:?}, and the archive has {got:?}",
                ur.product
            );
        }
    }
    String::new()
}

/// Checks that `r`, a normal run's record of a hypercase with no file morphism
/// between it and the file morphism `l` on its path, took what the archive
/// before the runs commits for `l`. At an outcome other than passed or
/// failed, or one with an error.txt, the input stops before the hypercase, at
/// the morphism a stopped one names, or at `l` itself. Any other gives its
/// product, which is the hypercase's input view, or which a morphism past `l`
/// fails on: one that isn't a file morphism on `path`, and whose stop
/// isn't the fate `not_fate`. It returns what is wrong, or "". Go:
/// readsCommitted.
pub fn reads_committed(
    before: &Indexed,
    prefix: &str,
    l: &str,
    r: &Observed,
    path: &[String],
    not_fate: &str,
) -> String {
    let at = input_at(prefix);
    let (data, _) = section(
        before,
        &at.out(&rust_test(l), archive::OUTCOME_FILE).to_string(),
    );
    let o = archive::parse_outcome(data.as_bytes());
    let (_, erred) = section(before, &at.out(&rust_test(l), "error.txt").to_string());
    let gives = matches!(o, Ok(Outcome::Passed { .. } | Outcome::Failed { .. })) && !erred;
    let want_fate = match &o {
        Ok(Outcome::Stopped { morphism }) => format!("stopped {}", morphism.as_str()),
        _ => format!("stopped {l}"),
    };
    let stopped_at = r.fate.strip_prefix("stopped ");
    if !gives && r.fate != want_fate {
        return format!(
            "the closing says a normal run reads {l}'s outcome, which the archive commits as {data:?}, and the normal run's fate of {} is {:?}",
            r.test, r.fate
        );
    }
    if !gives {
        return String::new();
    }
    match stopped_at {
        None if r.view != product(before, prefix, l) => format!(
            "the closing says a normal run reads {l}'s product, whose committed outcome gives it, and the normal run's input view of {} isn't the committed product: {:?}",
            r.test, r.view
        ),
        Some(at) if path.iter().any(|p| p == at) || r.fate == not_fate => format!(
            "the closing says a normal run reads {l}'s product, whose committed outcome gives it, and the input stops before {} in the normal run at {at}, a file morphism on its path or the morphism the update fails",
            r.test
        ),
        _ => String::new(),
    }
}

/// The edits of the chain fixture's archive, testdata/export/prices.txtar:
/// of what import makes now, each under in/import/, and of what prices
/// commits. Go: chainF.
fn chain_f() -> Vec<GridEdit> {
    vec![
        edit("F0 none", none()),
        edit(
            "F1 probe r1",
            insert(
                "in/import/out/evaluate/probe",
                "r1\n",
                "in/import/out/quote/",
            ),
        ),
        edit(
            "F2 probe-panic",
            insert(
                "in/import/out/evaluate/probe-panic",
                "pp\n",
                "in/import/out/quote/",
            ),
        ),
        edit(
            "F3 probe empty",
            insert("in/import/out/evaluate/probe", "\n", "in/import/out/quote/"),
        ),
        edit(
            "F4 probe bad",
            insert(
                "in/import/out/evaluate/probe",
                "one\ntwo\n",
                "in/import/out/quote/",
            ),
        ),
        edit(
            "F5 resolve error",
            insert(
                "in/import/out/resolve/error",
                "boom\n",
                "in/import/out/quote/",
            ),
        ),
        edit(
            "F6 parse error",
            insert("in/import/out/parse/error", "bad\n", "in/import/out/quote/"),
        ),
        edit(
            "F7 import errs, stated",
            seq(vec![
                insert("flaws", "unterminated\n", "in/"),
                insert("in/import/error", "line 1\n", "in/import/out/"),
            ]),
        ),
        edit(
            "F8 import fault",
            insert("in/import/fail", "gen\n", "in/import/out/"),
        ),
        edit(
            "F9 values change",
            set("in/import/out/evaluate/out/values.txt", "a1 4\nb1 8\n"),
        ),
        edit(
            "F10 evaluate error",
            insert(
                "in/import/out/evaluate/error",
                "e\n",
                "in/import/out/quote/",
            ),
        ),
        edit(
            "F11 evaluate panic",
            insert(
                "in/import/out/evaluate/panic",
                "ep\n",
                "in/import/out/quote/",
            ),
        ),
        edit(
            "F12 import errs",
            insert("in/import/error", "line 1\n", "in/import/out/"),
        ),
        edit(
            "F13 evaluate errorf",
            insert(
                "in/import/out/evaluate/errorf",
                "e\n",
                "in/import/out/quote/",
            ),
        ),
        edit(
            "F14 evaluate makes no output",
            drop("in/import/out/evaluate/out/values.txt"),
        ),
    ]
}

/// Go: chainC.
fn chain_c() -> Vec<GridEdit> {
    vec![
        edit("C0 none", none()),
        edit(
            "C1 import error committed",
            insert(
                "out/import/rust/error.txt",
                "stale\n",
                "out/import/rust/inputs",
            ),
        ),
        edit("C2 import outcome missing", drop("out/import/rust/outcome")),
        edit(
            "C3 import outcome stopped foo",
            set("out/import/rust/outcome", "stopped foo\n"),
        ),
        edit(
            "C4 via probe stale",
            insert(
                "via/import/rust/evaluate/probe",
                "stale\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C5 via probe empty",
            insert(
                "via/import/rust/evaluate/probe",
                "\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C6 via probe bad",
            insert(
                "via/import/rust/evaluate/probe",
                "one\ntwo\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C7 via probe-panic",
            insert(
                "via/import/rust/evaluate/probe-panic",
                "sp\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C8 via resolve error",
            insert(
                "via/import/rust/resolve/error",
                "stale\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C9 via parse error",
            insert(
                "via/import/rust/parse/error",
                "stale\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C10 via values",
            set("via/import/rust/evaluate/out/values.txt", "a1 9\n"),
        ),
        edit(
            "C11 via extra Z9",
            insert("via/import/rust/quote/Z9", "9\n", "out/"),
        ),
        edit("C12 via drop A1", drop("via/import/rust/quote/A1")),
        edit(
            "C13 out stray",
            insert(
                "out/evaluate/rust/stray.txt",
                "s\n",
                "out/evaluate/rust/values.txt",
            ),
        ),
        edit("C14 out drop values", drop("out/evaluate/rust/values.txt")),
        edit(
            "C15 via evaluate panic",
            insert(
                "via/import/rust/evaluate/panic",
                "sp\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C16 via undeclared out",
            insert(
                "via/import/rust/evaluate/out/zz.json",
                "x\n",
                "via/import/rust/evaluate/out/values.txt",
            ),
        ),
        edit(
            "C17 via evaluate error",
            insert(
                "via/import/rust/evaluate/error",
                "stale\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C18 evaluate outcome skipped",
            set("out/evaluate/rust/outcome", "skipped x\n"),
        ),
        edit(
            "C19 via undeclared out and values",
            seq(vec![
                insert(
                    "via/import/rust/evaluate/out/zz.json",
                    "x\n",
                    "via/import/rust/evaluate/out/values.txt",
                ),
                set("via/import/rust/evaluate/out/values.txt", "a1 9\n"),
            ]),
        ),
        edit(
            "C20 via evaluate errorf",
            insert(
                "via/import/rust/evaluate/errorf",
                "stale\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C21 via evaluate fatal",
            insert(
                "via/import/rust/evaluate/fatal",
                "stale\n",
                "via/import/rust/quote/",
            ),
        ),
        edit(
            "C22 via values, b1 kept",
            set("via/import/rust/evaluate/out/values.txt", "a1 9\nb1 6\n"),
        ),
        edit("C23 evaluate's files deleted", drop("out/evaluate/rust/")),
    ]
}

/// The edits of louder's variant of prices: its committed inputs, and
/// what its hypercases commit. Go: louderC.
fn louder_c() -> Vec<GridEdit> {
    vec![
        edit("V0 none", none()),
        edit(
            "V1 inputs import/error",
            insert(
                "perturbation/louder/rust/in/import/error",
                "line 1\n",
                "perturbation/louder/rust/in/import/out/",
            ),
        ),
        edit(
            "V2 inputs values stale",
            set(
                "perturbation/louder/rust/in/import/out/evaluate/out/values.txt",
                "A1 9\n",
            ),
        ),
        edit(
            "V3 via probe-panic",
            insert(
                "perturbation/louder/rust/via/import/rust/evaluate/probe-panic",
                "x\n",
                "perturbation/louder/rust/via/import/rust/evaluate/out/",
            ),
        ),
        edit(
            "V4 via probe stale",
            insert(
                "perturbation/louder/rust/via/import/rust/evaluate/probe",
                "stale\n",
                "perturbation/louder/rust/via/import/rust/evaluate/out/",
            ),
        ),
        edit(
            "V5 delete-only inputs, and a stray",
            seq(vec![
                insert(
                    "perturbation/louder/rust/delete",
                    "nothing/here\n",
                    "perturbation/louder/rust/via/",
                ),
                insert(
                    "perturbation/louder/rust/out/evaluate/rust/stray.txt",
                    "s\n",
                    "perturbation/louder/rust/out/evaluate/rust/values.txt",
                ),
            ]),
        ),
        edit(
            "V6 inputs undeclared",
            insert(
                "perturbation/louder/rust/in/import/out/undeclared/x",
                "x\n",
                "perturbation/louder/rust/in/import/out/evaluate/",
            ),
        ),
        edit(
            "V7 inputs import/fail",
            insert(
                "perturbation/louder/rust/in/import/fail",
                "x\n",
                "perturbation/louder/rust/in/import/out/",
            ),
        ),
        edit(
            "V8 inputs import/panic",
            insert(
                "perturbation/louder/rust/in/import/panic",
                "x\n",
                "perturbation/louder/rust/in/import/out/",
            ),
        ),
        edit(
            "V9 inputs probe",
            insert(
                "perturbation/louder/rust/in/import/out/evaluate/probe",
                "r9\n",
                "perturbation/louder/rust/in/import/out/evaluate/out/",
            ),
        ),
        edit(
            "V10 inputs import/error, and via drops A1",
            seq(vec![
                insert(
                    "perturbation/louder/rust/in/import/error",
                    "line 1\n",
                    "perturbation/louder/rust/in/import/out/",
                ),
                drop("perturbation/louder/rust/via/import/rust/quote/A1"),
            ]),
        ),
        edit("V11 no inputs", drop("perturbation/louder/rust/in/")),
    ]
}

/// The chain-twice fixture's edits of what export makes now, under
/// in/export/. Go: twiceF.
fn twice_f() -> Vec<GridEdit> {
    vec![
        edit("T0 none", none()),
        edit(
            "T1 export errs, stated",
            seq(vec![
                insert("flaws", "unterminated\n", "in/"),
                insert("in/export/error", "x\n", "in/export/out/"),
            ]),
        ),
        edit(
            "T2 export errs",
            insert("in/export/error", "x\n", "in/export/out/"),
        ),
        edit(
            "T3 export fault",
            insert("in/export/fail", "gen\n", "in/export/out/"),
        ),
        edit(
            "T4 export panic",
            insert("in/export/panic", "xp\n", "in/export/out/"),
        ),
        edit(
            "T5 export makes import/error",
            insert(
                "in/export/out/import/error",
                "ie\n",
                "in/export/out/import/out/",
            ),
        ),
        edit(
            "T6 export makes import/fail",
            insert(
                "in/export/out/import/fail",
                "if\n",
                "in/export/out/import/out/",
            ),
        ),
        edit(
            "T7 export's A1 changed",
            set("in/export/out/import/out/quote/A1", "4\n"),
        ),
        edit(
            "T8 export makes import/panic",
            insert(
                "in/export/out/import/panic",
                "ip\n",
                "in/export/out/import/out/",
            ),
        ),
        edit("T9 export undeclared", set("in/export/out/zz", "z\n")),
        edit(
            "T10 import undeclared",
            set("in/export/out/import/out/undeclared/x", "x\n"),
        ),
    ]
}

/// The chain-twice fixture's edits of what sheet commits. Go: twiceC.
fn twice_c() -> Vec<GridEdit> {
    vec![
        edit("D0 none", none()),
        edit(
            "D1 via export drops A1",
            drop("via/export/rust/import/out/quote/A1"),
        ),
        edit(
            "D2 via export import/error",
            insert(
                "via/export/rust/import/error",
                "stale\n",
                "via/export/rust/import/out/",
            ),
        ),
        edit(
            "D3 via export import/fail",
            insert(
                "via/export/rust/import/fail",
                "stale\n",
                "via/export/rust/import/out/",
            ),
        ),
        edit(
            "D4 via export import/panic",
            insert(
                "via/export/rust/import/panic",
                "stale\n",
                "via/export/rust/import/out/",
            ),
        ),
        edit(
            "D5 export error committed",
            insert(
                "out/export/rust/error.txt",
                "stale\n",
                "out/export/rust/inputs",
            ),
        ),
        edit("D6 export outcome missing", drop("out/export/rust/outcome")),
        edit(
            "D7 via import Z9",
            insert("via/import/rust/quote/Z9", "9\n", "out/"),
        ),
        edit("D8 via import drops A1", drop("via/import/rust/quote/A1")),
        edit(
            "D9 import error committed",
            insert(
                "out/import/rust/error.txt",
                "stale\n",
                "out/import/rust/inputs",
            ),
        ),
        edit(
            "D10 list files stale",
            set("out/list/rust/files.txt", "0 files\n"),
        ),
        edit(
            "D11 via export A1 changed",
            set("via/export/rust/import/out/quote/A1", "4\n"),
        ),
        edit(
            "D12 via export import undeclared",
            insert(
                "via/export/rust/import/out/undeclared/x",
                "x\n",
                "via/import/",
            ),
        ),
        edit(
            "D13 export outcome stopped foo",
            set("out/export/rust/outcome", "stopped foo\n"),
        ),
    ]
}

/// The perturbations fixture's edits of twice's base, on a path with no
/// file morphism. Go: perturbationsF.
fn perturbations_f() -> Vec<GridEdit> {
    vec![
        edit("B0 none", none()),
        edit(
            "B1 evaluate probe",
            insert("in/evaluate/probe", "r1\n", "in/evaluate/out/"),
        ),
        edit(
            "B2 resolve error",
            insert("in/resolve/error", "A1 -> A1: cycle\n", "in/evaluate/out/"),
        ),
        edit(
            "B3 values change",
            set("in/evaluate/out/values.txt", "a1 seven\n"),
        ),
        edit(
            "B4 evaluate probe-panic",
            insert("in/evaluate/probe-panic", "pp\n", "in/evaluate/out/"),
        ),
        edit(
            "B5 evaluate probe empty",
            insert("in/evaluate/probe", "\n", "in/evaluate/out/"),
        ),
        edit(
            "B6 evaluate error",
            insert("in/evaluate/error", "e\n", "in/evaluate/out/"),
        ),
    ]
}

/// The perturbations fixture's edits of what upper's variant commits. Go:
/// perturbationsC.
fn perturbations_c() -> Vec<GridEdit> {
    vec![
        edit("U0 none", none()),
        edit(
            "U1 inputs resolve error",
            insert(
                "perturbation/upper/rust/in/resolve/error",
                "A1 -> A1: cycle\n",
                "perturbation/upper/rust/out/",
            ),
        ),
        edit(
            "U2 inputs evaluate probe",
            insert(
                "perturbation/upper/rust/in/evaluate/probe",
                "a stale reason\n",
                "perturbation/upper/rust/out/",
            ),
        ),
        edit(
            "U3 inputs delete values",
            insert(
                "perturbation/upper/rust/delete",
                "evaluate/out/values.txt\n",
                "perturbation/upper/rust/out/",
            ),
        ),
        edit(
            "U4 delete-only inputs, and a stray",
            seq(vec![
                insert(
                    "perturbation/upper/rust/delete",
                    "nothing/here\n",
                    "perturbation/upper/rust/out/",
                ),
                insert(
                    "perturbation/upper/rust/out/evaluate/rust/stray.txt",
                    "a stray\n",
                    "perturbation/upper/rust/out/evaluate/rust/values.txt",
                ),
            ]),
        ),
        edit(
            "U5 inputs evaluate probe-panic",
            insert(
                "perturbation/upper/rust/in/evaluate/probe-panic",
                "sp\n",
                "perturbation/upper/rust/out/",
            ),
        ),
        edit(
            "U6 inputs evaluate probe empty",
            insert(
                "perturbation/upper/rust/in/evaluate/probe",
                "\n",
                "perturbation/upper/rust/out/",
            ),
        ),
        edit(
            "U7 inputs values stale",
            set(
                "perturbation/upper/rust/in/evaluate/out/values.txt",
                "A1 NINE\n",
            ),
        ),
        edit(
            "U8 evaluate outcome stopped foo",
            set(
                "perturbation/upper/rust/out/evaluate/rust/outcome",
                "stopped foo\n",
            ),
        ),
        edit(
            "U9 inputs evaluate error",
            insert(
                "perturbation/upper/rust/in/evaluate/error",
                "stale\n",
                "perturbation/upper/rust/out/",
            ),
        ),
        edit(
            "U10 inputs delete resolve/error, and evaluate outcome stopped foo",
            seq(vec![
                insert(
                    "perturbation/upper/rust/delete",
                    "resolve/error\n",
                    "perturbation/upper/rust/out/",
                ),
                set(
                    "perturbation/upper/rust/out/evaluate/rust/outcome",
                    "stopped foo\n",
                ),
            ]),
        ),
        edit(
            "U11 inputs delete empty",
            insert(
                "perturbation/upper/rust/delete",
                "",
                "perturbation/upper/rust/out/",
            ),
        ),
    ]
}

/// The grids the closings' self-test runs, but the topology grids. Go:
/// closingGrids.
pub fn closing_grids() -> Vec<ClosingGrid> {
    const PRICES: &str = "testdata/export/prices.txtar";
    const SHEET: &str = "testdata/grid/sheet.txtar";
    let strs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let chain_remove = strs(&[
        "testdata/export/empty.txtar",
        "testdata/export/names.txtar",
        "testdata/export/looped.txtar",
        "testdata/script/plain.txtar",
    ]);
    let chain = ClosingGrid {
        fixture: "chain".to_owned(),
        remove: chain_remove,
        archive: PRICES.to_owned(),
        pkgs: vec![GridPkg::new("", "chain")],
        ..ClosingGrid::default()
    };
    let twice = ClosingGrid {
        fixture: "chain-twice".to_owned(),
        archive: SHEET.to_owned(),
        pkgs: vec![GridPkg::new("", "chain-twice")],
        ..ClosingGrid::default()
    };
    let write_b: Prep =
        Arc::new(|s: &mut Sandbox| s.write_package_tests("b", "./b is a package with tests"));

    let mut gs = Vec::new();
    let mut add = |name: &str, mut g: ClosingGrid, scs: Vec<GridScenario>| {
        g.name = name.to_owned();
        g.scenarios = scs;
        gs.push(g);
    };
    let (chain_f, chain_c, louder_c) = (chain_f(), chain_c(), louder_c());
    // chain: one package owns import, a file morphism, and the ladder and
    // suites past it.
    add(
        "chain",
        chain.clone(),
        cross(&[chain_f.clone(), chain_c.clone()]),
    );
    // louder: the perturbation's variant past import, which it declines where
    // evaluate makes no output.
    add(
        "louder",
        chain.clone(),
        cross(&[
            edits_of(&chain_f, &["F0", "F1", "F5", "F9", "F12", "F14"]),
            louder_c.clone(),
        ]),
    );
    // gap-<test>: a gap marks a hypercase of import, or past it,
    // whose test fails on the base's b1, which the doubled variant and
    // louder's change.
    let chain_gaps = |test: &str| match test {
        "import" => Gap {
            test: "import",
            at: "in/import/fail-on",
            text: "b1 6",
            before: "in/import/out/",
        },
        "evaluate" => Gap {
            test: "evaluate",
            at: "in/import/out/evaluate/fail-on",
            text: "b1 6",
            before: "in/import/out/evaluate/out/",
        },
        "list" => Gap {
            test: "list",
            at: "in/import/out/list/fail-on",
            text: "b1 6",
            before: "in/import/out/quote/",
        },
        _ => unreachable!("no gap of {test}"),
    };
    for test in ["import", "evaluate", "list"] {
        let mut g = chain.clone();
        g.prep = Some(chain_gaps(test).prep(PRICES, None));
        add(
            &format!("gap-{test}"),
            g,
            cross(&[
                edits_of(&chain_f, &["F0", "F1", "F2", "F3", "F5", "F8", "F9", "F12"]),
                edits_of(
                    &chain_c,
                    &["C0", "C1", "C4", "C5", "C8", "C10", "C11", "C22", "C23"],
                ),
            ]),
        );
    }
    // gap-outcome-<test>: a gap marks a hypercase that commits no
    // outcome.
    for test in ["evaluate", "import"] {
        let mut g = chain.clone();
        g.prep = Some(chain_gaps(test).prep(PRICES, None));
        add(
            &format!("gap-outcome-{test}"),
            g,
            cross(&[
                vec![edit(
                    "no outcome",
                    drop(
                        &InputId::BASE
                            .out(&rust_test(test), archive::OUTCOME_FILE)
                            .to_string(),
                    ),
                )],
                edits_of(&chain_f, &["F0", "F9"]),
            ]),
        );
    }
    // variants-gap: a variant/* line for import, whose hypercase fails on the
    // base's b1, marks none: doubled's import passes, and unclosed's errs as
    // its flaw says.
    {
        let mut g = chain.clone();
        g.prep = Some(chain_gaps("import").prep(PRICES, None));
        add(
            "variants-gap",
            g,
            vec![GridScenario {
                name: "variant/* import marks none".to_owned(),
                edits: vec![edit(
                    "variant/* import",
                    set(
                        "gaps",
                        "import/rust The importer reads quoted fields. Waits on sheets#9.\nvariant/* import/rust The importer reads quoted fields. Waits on sheets#9.\n",
                    ),
                )],
            }],
        );
    }
    // chain-render: import errs on quoted, and the project's RenderError
    // panics on its error, so the update writes nothing for import's hypercase,
    // or for the hypercases past it.
    let render = ClosingGrid {
        fixture: "chain-render".to_owned(),
        archive: "testdata/export/quoted.txtar".to_owned(),
        pkgs: vec![GridPkg::new("", "chain-render")],
        ..ClosingGrid::default()
    };
    add(
        "chain-render",
        render,
        cross(&[vec![
            edit("R0 none", none()),
            edit(
                "R1 import errs, and the renderer panics",
                seq(vec![
                    set("flaws", "circular\nunterminated\n"),
                    insert("in/import/error", "line 1: unclosed quote\n", "in/quote/"),
                    insert("in/render/panic", "the renderer panicked\n", "via/"),
                ]),
            ),
        ]]),
    );
    // chain-twice: export, then import, two file morphisms in sequence.
    let (twice_f, twice_c) = (twice_f(), twice_c());
    add(
        "chain-twice",
        twice.clone(),
        cross(&[twice_f.clone(), twice_c.clone()]),
    );
    // chain-twice-gap-<test>: a gap marks a hypercase of export,
    // or past it, whose test fails on the grid's A1, which T7 changes.
    let twice_gaps = |test: &str| match test {
        "export" => Gap {
            test: "export",
            at: "in/export/fail-on",
            text: "3",
            before: "in/export/out/",
        },
        "import" => Gap {
            test: "import",
            at: "in/export/out/import/fail-on",
            text: "3",
            before: "in/export/out/import/out/",
        },
        "list" => Gap {
            test: "list",
            at: "in/export/out/import/out/list/fail-on",
            text: "3",
            before: "in/export/out/import/out/quote/",
        },
        _ => unreachable!("no gap of {test}"),
    };
    for test in ["export", "import", "list"] {
        let mut g = twice.clone();
        g.prep = Some(twice_gaps(test).prep(SHEET, None));
        add(
            &format!("chain-twice-gap-{test}"),
            g,
            cross(&[
                edits_of(&twice_f, &["T0", "T1", "T3", "T7"]),
                edits_of(&twice_c, &["D0", "D1", "D2", "D5", "D7", "D11"]),
            ]),
        );
    }
    // chain-twice-shared: ./b owns import and list, and only uses export.
    let mut shared = twice.clone();
    shared.prep = Some(write_b.clone());
    shared.pkgs = vec![
        GridPkg::new("", "chain-twice-a"),
        GridPkg::new("b", "chain-twice-b"),
    ];
    shared.unowned = [("b import", "export"), ("b list", "export")]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    let shared_c = edits_of(
        &twice_c,
        &["D0", "D1", "D2", "D5", "D7", "D8", "D10", "D11", "D12"],
    );
    add(
        "chain-twice-shared",
        shared.clone(),
        cross(&[twice_f.clone(), shared_c.clone()]),
    );
    for test in ["import", "list"] {
        let mut g = shared.clone();
        g.prep = Some(twice_gaps(test).prep(SHEET, Some(write_b.clone())));
        add(
            &format!("chain-twice-shared-gap-{test}"),
            g,
            cross(std::slice::from_ref(&shared_c)),
        );
    }
    // chain-shared: ./b owns evaluate, whose probe runs past import, which
    // it only uses, and louder, which the root package only uses.
    let cs = ClosingGrid {
        fixture: "chain-shared".to_owned(),
        archive: PRICES.to_owned(),
        pkgs: vec![GridPkg::new("", "chain-a"), GridPkg::new("b", "chain-b")],
        unowned: [("b evaluate", "import"), ("b list", "import")]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
        ..ClosingGrid::default()
    };
    let cs_f = edits_of(&chain_f, &["F0", "F1", "F3", "F5", "F9", "F12"]);
    let mut cs_c = edits_of(&chain_c, &["C0", "C1", "C4", "C5", "C10", "C13"]);
    cs_c.extend(edits_of(&louder_c, &["V1", "V5"]));
    add(
        "chain-shared",
        cs.clone(),
        cross(&[cs_f.clone(), cs_c.clone()]),
    );
    // chain-shared-gap-evaluate: a gap marks evaluate's hypercase,
    // whose test fails on the base's a1.
    let mut cs_gap = cs;
    cs_gap.prep = Some(
        Gap {
            test: "evaluate",
            at: "in/import/out/evaluate/fail-on",
            text: "a1 3",
            before: "in/import/out/evaluate/out/",
        }
        .prep(PRICES, None),
    );
    add("chain-shared-gap-evaluate", cs_gap, cross(&[cs_f, cs_c]));
    // perturbations: upper's variant, with no file morphism on any path.
    let tr_remove = strs(&[
        "testdata/script/errs.txtar",
        "testdata/script/garbled.txtar",
    ]);
    let tr = ClosingGrid {
        fixture: "perturbations".to_owned(),
        archive: "testdata/script/twice.txtar".to_owned(),
        remove: tr_remove.clone(),
        prep: Some(Arc::new(|s: &mut Sandbox| {
            s.edit(
                "testdata/script/twice.txtar",
                "evaluate writes a file",
                crate::sandbox::set("in/evaluate/out/values.txt", "a1 six\n"),
            )
        })),
        pkgs: vec![GridPkg::new("", "tr-ladder-eval")],
        ..ClosingGrid::default()
    };
    add(
        "perturbations",
        tr,
        cross(&[perturbations_f(), perturbations_c()]),
    );
    // perturbations-unowned: no package owns upper, or looped. The root
    // package owned them for the first update, which wrote their variants'
    // inputs.
    let unowned = ClosingGrid {
        fixture: "perturbations".to_owned(),
        archive: "testdata/script/twice.txtar".to_owned(),
        remove: tr_remove,
        prep: Some(Arc::new(move |s: &mut Sandbox| {
            write_b(s);
            let r = s.update("perturbations", &[]);
            s.passes(&r);
        })),
        pkgs: vec![GridPkg::new("", "tr-unowned"), GridPkg::new("b", "tr-b")],
        ..ClosingGrid::default()
    };
    let inputs_edits = vec![
        edit("W0 none", none()),
        edit(
            "W1 inputs values stale",
            set("perturbation/upper/rust/in/do/out/values.txt", "A1 SEVEN\n"),
        ),
        edit(
            "W2 inputs delete empty",
            insert(
                "perturbation/upper/rust/delete",
                "",
                "perturbation/upper/rust/out/",
            ),
        ),
    ];
    add(
        "perturbations-unowned",
        unowned.clone(),
        cross(std::slice::from_ref(&inputs_edits)),
    );
    // perturbations-unowned-noroot: perturbations-unowned, where no package
    // declares the root package, so no root-package check runs.
    let mut noroot = unowned;
    noroot.pkgs = vec![
        GridPkg::new("", "tr-unowned-noroot"),
        GridPkg::new("b", "tr-b"),
    ];
    add(
        "perturbations-unowned-noroot",
        noroot,
        cross(&[inputs_edits]),
    );
    gs
}

/// A job of [`run_parallel`].
pub type Job<'a, T> = Box<dyn FnOnce() -> T + Send + 'a>;

/// Runs each job on a pool of threads, one to a CPU, as Go runs parallel
/// subtests, and gives each one's result, in the jobs' order, or the
/// message it panicked with: a panic ends its job alone, as Go's t.Fatalf
/// ends its subtest.
pub fn run_parallel<T: Send>(jobs: Vec<Job<'_, T>>) -> Vec<Result<T, String>> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
    let n = jobs.len();
    let jobs: Vec<Mutex<Option<Job<'_, T>>>> =
        jobs.into_iter().map(|j| Mutex::new(Some(j))).collect();
    let results: Vec<Mutex<Option<Result<T, String>>>> = (0..n).map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |p| p.get());
    std::thread::scope(|scope| {
        for _ in 0..threads.min(n.max(1)) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, AtomicOrdering::Relaxed);
                    if i >= n {
                        return;
                    }
                    let job = jobs[i].lock().expect("a job").take().expect("a job once");
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                        .map_err(|p| panic_message(&*p));
                    *results[i].lock().expect("a result") = Some(r);
                }
            });
        }
    });
    results
        .into_iter()
        .map(|r| r.into_inner().expect("a result").expect("each job ran"))
        .collect()
}

/// What a panic's payload says.
fn panic_message(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_else(|| "a panic".to_owned())
}
