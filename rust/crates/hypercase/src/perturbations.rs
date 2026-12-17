// Ported from github.com/sdboyer/hypercase/perturbations.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use jenny::fs::Fs;

use crate::archive::{
    self, Archive, CheckedArchive, DECLINED, DELETE, GAPS, Gap, IN, InputKind, Section,
    VariantInput,
};
use crate::closing::{Claims, Closing, NoteKind, Notes, report};
use crate::decl::Flaw;
use crate::harness::{NodeRun, Plan};
use crate::inputs::{made_origin, overlay_origin};
use crate::internal::{diff, erase, registry};
use crate::regfile::flaw_names;
use crate::register::{Registrations, check_listed, refuse};
use crate::run::{
    AnInput, ArchiveWrites, PlannedArchive, Runner, and_list, call, check_registered, emit_cases,
    new_input, problem_list,
};
use crate::stages::CorpusPlan;
use crate::suite::{RegisteredType, Ty};

/// One of a registered corpus type's perturbations, or one given to
/// [`own`](crate::own). Go: perturbation.
pub(crate) struct Perturbation {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) gives: Vec<Flaw>,
    pub(crate) keeps: Vec<Flaw>,
    /// The corpus type it is of.
    pub(crate) go_type: Ty,
    pub(crate) probe: Option<erase::ProbeFn>,
    pub(crate) generate: Option<erase::GenerateFn>,
}

impl Perturbation {
    /// Go: newPerturbation.
    pub(crate) fn new(e: erase::Perturbation) -> Perturbation {
        Perturbation {
            name: e.name.as_str().to_owned(),
            description: e.description,
            gives: e.gives,
            keeps: e.keeps,
            go_type: Ty {
                id: e.type_id,
                name: e.type_name,
            },
            probe: e.probe,
            generate: e.generate,
        }
    }

    /// Whether two perturbations are one declaration, as far as anything but
    /// their functions shows.
    pub(crate) fn same_declaration(&self, o: &Perturbation) -> bool {
        self.name == o.name
            && self.description == o.description
            && self.go_type == o.go_type
            && self.gives == o.gives
            && self.keeps == o.keeps
            && self.probe.is_none() == o.probe.is_none()
            && self.generate.is_none() == o.generate.is_none()
    }
}

/// Refuses a corpus type's perturbations that break a rule of their own, as
/// the type is registered. A perturbation's name is a Name, so Go's refusal of
/// it doesn't arise; a perturbation with the zero Jenny has no Jenny.
pub(crate) fn check_perturbations(t: &RegisteredType) {
    for (i, tr) in t.perturbations.iter().enumerate() {
        for o in &t.perturbations[..i] {
            if o.name == tr.name {
                refuse(&format!(
                    "the corpus type {} lists two perturbations named {}. Perturbation names are unique per corpus type; rename one.",
                    t.go_type, tr.name
                ));
            }
        }
        if tr.generate.is_none() {
            refuse(&format!(
                "the perturbation {}, of the corpus type {}, has no Jenny. Give it the jenny that makes its variant's input view from the base's.",
                tr.name, t.go_type
            ));
        }
        check_listed(&format!("the perturbation {}", tr.name), "Gives", &tr.gives);
        check_listed(&format!("the perturbation {}", tr.name), "Keeps", &tr.keeps);
        for p in &tr.gives {
            for q in &tr.keeps {
                if p.name == q.name {
                    refuse(&format!(
                        "the perturbation {} both gives and keeps {}. Every variant has a flaw the perturbation gives: list it in Gives alone.",
                        tr.name, p.name
                    ));
                }
            }
        }
    }
}

impl Registrations {
    /// Registers a perturbation the package owns. Whether a corpus type the
    /// package registers lists it waits until the registration is complete.
    pub(crate) fn own_perturbation(&mut self, tr: Rc<Perturbation>) {
        for o in &self.owned_perturbations {
            if o.go_type == tr.go_type && o.name == tr.name {
                refuse(&format!(
                    "the perturbation {} is given to hypercase.Own twice. Own it once.",
                    tr.name
                ));
            }
        }
        self.owned_perturbations.push(tr);
    }
}

impl Runner {
    /// Checks what relates a perturbation to the rest of the registration,
    /// once it is complete: each perturbation the package owns is one a corpus
    /// type it registers lists, and each flaw a perturbation gives or
    /// keeps is registered. It records which of the types' perturbations the
    /// package owns. Go: checkPerturbationRelations.
    pub(crate) fn check_perturbation_relations(
        &mut self,
        t: &mut NodeRun<'_>,
        owned: &[Rc<Perturbation>],
    ) -> bool {
        let mut ok = true;
        self.owned.clear();
        for o in owned {
            let Some(ct) = self.types.iter().rev().find(|c| c.go_type == o.go_type) else {
                t.error(format_args!(
                    "the package owns the perturbation {}, of the corpus type {}, and registers no such corpus type.\nRegister the corpus type, which lists the perturbation in its Perturbations.",
                    o.name, o.go_type
                ));
                ok = false;
                continue;
            };
            match ct.perturbations.iter().find(|tr| tr.name == o.name) {
                None => {
                    t.error(format_args!(
                        "the package owns the perturbation {}, and the corpus type {} lists no perturbation of that name.\nList the perturbation in the type's Perturbations, or remove it from hypercase.Own.",
                        o.name, ct.go_type
                    ));
                    ok = false;
                }
                Some(tr) if !tr.same_declaration(o) => {
                    t.error(format_args!(
                        "the package owns a perturbation named {} that differs from the one the corpus type {} lists.\nOwn the declaration the type lists: declare the perturbation once, and use that declaration in both places.",
                        o.name, ct.go_type
                    ));
                    ok = false;
                }
                Some(tr) => {
                    self.owned.insert(Rc::as_ptr(tr));
                }
            }
        }
        for ct in &self.types {
            for tr in &ct.perturbations {
                let what = format!(
                    "the perturbation {}, of the corpus type {},",
                    tr.name, ct.go_type
                );
                ok = check_registered(
                    &self.flaws,
                    t,
                    &what,
                    "gives",
                    &format!("{}'s Gives", tr.name),
                    &tr.gives,
                ) && ok;
                ok = check_registered(
                    &self.flaws,
                    t,
                    &what,
                    "keeps",
                    &format!("{}'s Keeps", tr.name),
                    &tr.keeps,
                ) && ok;
            }
        }
        ok
    }

    /// Whether the package owns the perturbation.
    pub(crate) fn owns(&self, tr: &Rc<Perturbation>) -> bool {
        self.owned.contains(&Rc::as_ptr(tr))
    }
}

/// A variant of an archive's base, with what its cases run on. A
/// perturbation's is made when its archive is planned, so a perturbation runs
/// once per base, outside the cases. Go: plannedVariant.
pub(crate) struct PlannedVariant {
    pub(crate) kind: InputKind,
    pub(crate) name: String,
    pub(crate) about: Vec<u8>,
    /// The section that holds the variant's gaps lines.
    pub(crate) gaps_at: String,
    pub(crate) flaws: Vec<String>,
    pub(crate) gaps: Vec<Gap>,
    /// What the archive holds of the variant. Go: the zero VariantInput for
    /// a perturbation's variant the archive holds nothing of.
    pub(crate) committed: Option<VariantInput>,

    /// A perturbation's variant's perturbation.
    pub(crate) tr: Option<Rc<Perturbation>>,
    /// Why the perturbation declines the base.
    pub(crate) declined: String,
    /// What went wrong making the variant, and what to do about it.
    pub(crate) problem: String,
    pub(crate) fix: String,
    /// The input view the perturbation made, and the sections that record it.
    pub(crate) made: BTreeMap<String, Vec<u8>>,
    pub(crate) sections: Vec<Section>,

    /// How the variant runs, decided as it is planned.
    pub(crate) run: VariantRun,
}

/// How a variant runs, which Go's runVariant decides as the variant's Go
/// test runs. A case is a test the harness takes whole, before the run, so
/// here it is decided as the variant is planned, from what the archive
/// holds and the perturbation made, which the run doesn't change.
#[derive(Clone)]
pub(crate) enum VariantRun {
    /// A hand-written variant: its cases run on its committed inputs.
    HandWritten,
    /// The perturbation failed on the base, in the package that owns it: the
    /// variant fails, and no case runs.
    OwnerProblem,
    /// The perturbation failed on the base, in a package that doesn't own it:
    /// the variant skips.
    Problem,
    /// The perturbation declines the base: no case runs.
    Declined { owner: bool },
    /// The cases run on what the perturbation makes: in an update, and where
    /// the archive holds none of the variant's inputs.
    Made { owner: bool },
    /// The archive's inputs for the variant are invalid, and no case runs
    /// on them.
    Invalid(Vec<archive::Problem>),
    /// A normal run's cases run on the inputs the archive holds.
    Committed { owner: bool },
}

impl PlannedVariant {
    /// The variant's case: `<kind>/<name>`.
    pub(crate) fn input_name(&self) -> String {
        format!("{}/{}", self.kind.as_str(), self.name)
    }

    /// Whether the variant's cases run.
    pub(crate) fn runs(&self) -> bool {
        self.tr.is_none() || self.declined.is_empty() && self.problem.is_empty()
    }

    /// Whether the archive holds any of the variant's inputs.
    fn committed_inputs(&self) -> bool {
        self.committed.as_ref().is_some_and(|v| v.inputs)
    }
}

impl Perturbation {
    /// What the perturbation's variants state, for a message about what one of
    /// them states.
    pub(crate) fn states(&self) -> String {
        format!(
            "The variant states what {} gives, and each flaw it keeps that the base states.",
            self.name
        )
    }
}

impl Runner {
    /// Plans an archive's variants: its hand-written ones, in the order
    /// written, then one per perturbation of its corpus type, by name. Each
    /// perturbation runs here, on the base's input view, since whether its
    /// variant has cases sets the count of each suite's cases, which
    /// doesn't depend on the harness's filter. Go: planVariants, and the
    /// part of runVariant that decides how each runs.
    pub(crate) fn plan_variants(
        &self,
        p: &CorpusPlan,
        a: &CheckedArchive,
        base: &archive::Base,
    ) -> Vec<PlannedVariant> {
        let mut vs = Vec::new();
        let mut committed: BTreeMap<String, VariantInput> = BTreeMap::new();
        for v in a.variants() {
            if v.kind == InputKind::Perturbation {
                committed.insert(v.name.clone(), v);
                continue;
            }
            vs.push(PlannedVariant {
                kind: InputKind::Variant,
                name: v.name.clone(),
                about: v.about.clone(),
                gaps_at: format!("{}{GAPS}", v.prefix()),
                flaws: v.flaws.clone(),
                gaps: v.gaps.clone(),
                committed: Some(v),
                tr: None,
                declined: String::new(),
                problem: String::new(),
                fix: String::new(),
                made: BTreeMap::new(),
                sections: Vec::new(),
                run: VariantRun::HandWritten,
            });
        }
        let mut trs = p.root.perturbations.clone();
        trs.sort_by(|a, b| a.name.cmp(&b.name));
        let (stated, gaps) = (a.flaws(), a.gaps());
        let mut view = None;
        for tr in trs {
            let mut v = PlannedVariant {
                kind: InputKind::Perturbation,
                name: tr.name.clone(),
                about: tr.description.clone().into_bytes(),
                gaps_at: GAPS.to_owned(),
                flaws: Vec::new(),
                gaps: gaps
                    .iter()
                    .filter(|g| g.perturbation == tr.name)
                    .cloned()
                    .collect(),
                committed: committed.remove(&tr.name),
                tr: Some(tr.clone()),
                declined: String::new(),
                problem: String::new(),
                fix: String::new(),
                made: BTreeMap::new(),
                sections: Vec::new(),
                run: VariantRun::HandWritten,
            };
            let (flaws, neither) =
                registry::variant_flaws(&flaw_names(&tr.gives), &flaw_names(&tr.keeps), &stated);
            v.flaws = flaws;
            if !neither.is_empty() {
                v.declined = format!(
                    "the base states {}, which {} neither gives nor keeps",
                    and_list(&neither),
                    tr.name
                );
            } else {
                let view = view.get_or_insert_with(|| base.view());
                make_variant(&mut v, base, view);
            }
            v.run = self.variant_run(&v, base);
            vs.push(v);
        }
        vs
    }

    /// How a perturbation's variant runs. Go: runVariant's switch.
    fn variant_run(&self, v: &PlannedVariant, base: &archive::Base) -> VariantRun {
        let tr = v.tr.as_ref().expect("a perturbation's variant");
        let owner = self.owns(tr);
        if !v.problem.is_empty() && owner {
            return VariantRun::OwnerProblem;
        }
        if !v.problem.is_empty() {
            return VariantRun::Problem;
        }
        if !v.declined.is_empty() {
            return VariantRun::Declined { owner };
        }
        if self.update || !v.committed_inputs() {
            return VariantRun::Made { owner };
        }
        let committed = v.committed.as_ref().expect("the committed inputs");
        let (_, invalid) = base.input_view(committed);
        if !invalid.is_empty() {
            return VariantRun::Invalid(invalid);
        }
        VariantRun::Committed { owner }
    }
}

/// Runs a perturbation on a base, whose input view is `view`: its probe, then
/// its jenny. Go: makeVariant.
fn make_variant(v: &mut PlannedVariant, base: &archive::Base, view: &archive::View) {
    let tr = v.tr.clone().expect("a perturbation's variant");
    if let Some(probe) = &tr.probe {
        let mut said = Ok(());
        let c = call(|_| said = probe(view));
        if c.panicked {
            v.problem = format!(
                "{}'s probe panicked on the base: {}",
                tr.name, c.panic_value
            );
            v.fix = "Fix the probe.".to_owned();
            return;
        }
        if let Err(why) = said {
            if why.trim().is_empty() {
                v.problem = format!(
                    "{}'s probe said the base isn't for it, and gave no reason.",
                    tr.name
                );
                v.fix = "Fix the probe: when it says no, it says why.".to_owned();
                return;
            }
            if let Err(err) = archive::check_declined(&why) {
                v.problem = format!(
                    "{}'s probe said the base isn't for it, and {}",
                    tr.name, err
                );
                v.fix = "Fix the probe.".to_owned();
                return;
            }
            v.declined = why;
            return;
        }
    }
    // A perturbation with the zero Jenny is refused at registration.
    let generate = tr.generate.clone().expect("a perturbation's jenny");
    let mut made = None;
    let mut failed = None;
    let c = call(|_| match generate(view) {
        Ok(fs) => made = Some(fs),
        Err(err) => failed = Some(err),
    });
    if c.panicked {
        v.problem = format!("{} panicked on the base: {}", tr.name, c.panic_value);
        v.fix = "Fix its jenny.".to_owned();
        return;
    }
    if let Some(err) = failed {
        v.problem = format!("{} failed on the base: {}", tr.name, err);
        v.fix = "Fix its jenny, or make its probe decline such a base.".to_owned();
        return;
    }
    let made = made.expect("the jenny's FS");
    let mut files = BTreeMap::new();
    let mut held = Vec::new();
    for f in made.as_files() {
        // A jenny's FS renders each file it adds, and as_files gives each
        // one as Bytes, so no perturbation reaches this, and no test does: it
        // guards against a change to jenny, which would otherwise record
        // an unrendered file as empty bytes. Go names the file's dynamic
        // type, %T; a jenny::File that isn't bytes is a tree.
        let Some(data) = jenny::bytes_of(&f) else {
            v.problem = format!(
                "{} made {}, which its FS gave as a jenny::Tree, not as rendered bytes.",
                tr.name,
                f.path()
            );
            v.fix = "An FS renders each file it adds, so this is a bug in hypercase or jenny: report it to hypercase.".to_owned();
            return;
        };
        if let Err(err) = archive::holds(data) {
            held.push(format!("  {}: {}", f.path(), err));
        }
        files.insert(f.path().to_owned(), data.to_vec());
    }
    if !held.is_empty() {
        v.problem = format!(
            "{} made files an archive can't hold:\n{}",
            tr.name,
            held.join("\n")
        );
        v.fix = "Fix its jenny.".to_owned();
        return;
    }
    let ns = archive::nested(&files);
    if !ns.is_empty() {
        v.problem = format!(
            "{} made an input view no file tree holds: it holds {}.",
            tr.name,
            ns.join("; ")
        );
        v.fix = "Fix its jenny.".to_owned();
        return;
    }
    let sections = base.variant_sections(InputKind::Perturbation, &tr.name, &files);
    if sections.is_empty() {
        v.problem = format!(
            "{} made an input view equal to the base's. A variant changes the base.",
            tr.name
        );
        v.fix = "Make its probe decline such a base.".to_owned();
        return;
    }
    // The variant's sections, as an archive of their own, have no problem
    // of form. The base's are left out: the archive's check passed them,
    // and it reads a perturbation's variant apart from the base.
    let own = Archive {
        comment: Vec::new(),
        sections: sections.clone(),
    };
    if let Err(ps) = own.check() {
        v.problem = format!(
            "{} made a variant an archive can't hold:\n{}",
            tr.name,
            problem_list(&ps)
        );
        v.fix = "Fix its jenny: what it makes is the variant's whole input view, with the trees as its top-level directories.".to_owned();
        return;
    }
    v.made = files;
    v.sections = sections;
}

impl PlannedVariant {
    /// The section that records why a perturbation declines the base:
    /// perturbation/<name>/declined.
    pub(crate) fn declined_section(&self) -> String {
        format!("{}/{}/{DECLINED}", archive::PERTURBATION, self.name)
    }

    /// What the variant's declined section holds: the reason the perturbation
    /// declines the base, as one line.
    fn declined_data(&self) -> Vec<u8> {
        format!("{}\n", self.declined).into_bytes()
    }

    /// The committed sections that record a perturbation's variant: its in/
    /// and delete.
    fn inputs<'a>(&self, a: &'a Archive) -> Vec<&'a Section> {
        let prefix = format!("{}/{}/", archive::PERTURBATION, self.name);
        a.sections
            .iter()
            .filter(|s| {
                s.name.starts_with(&format!("{prefix}{IN}/"))
                    || s.name == format!("{prefix}{DELETE}")
            })
            .collect()
    }

    /// How the committed inputs of a perturbation's variant differ from those
    /// it made, one difference to a line, or "" when they don't.
    fn input_diffs(&self, a: &Archive) -> String {
        let mut committed: BTreeMap<&str, &[u8]> = self
            .inputs(a)
            .into_iter()
            .map(|s| (s.name.as_str(), s.data.as_slice()))
            .collect();
        let mut lines = Vec::new();
        for s in &self.sections {
            match committed.get(s.name.as_str()) {
                None => lines.push(format!("{} is new", s.name)),
                Some(g) if *g != s.data.as_slice() => lines.push(format!(
                    "{} differs (-committed +made):\n{}",
                    s.name,
                    trim_newline(&diff::lines(g, &s.data))
                )),
                Some(_) => {}
            }
            committed.remove(s.name.as_str());
        }
        for name in committed.keys() {
            lines.push(format!("{name} is no longer made"));
        }
        lines.join("\n")
    }
}

/// A diff less its last newline. Go: strings.TrimSuffix(diff.Lines(...),
/// "\n").
pub(crate) fn trim_newline(s: &str) -> &str {
    s.strip_suffix('\n').unwrap_or(s)
}

/// Whether an input view holds `files`, and no other file.
fn holds_exactly(view: &archive::View, files: &BTreeMap<String, Vec<u8>>) -> bool {
    let paths = view.paths();
    if paths.len() != files.len() {
        return false;
    }
    paths
        .iter()
        .all(|p| match (view.read_file(p), files.get(p)) {
            (Ok(data), Some(want)) => data == *want,
            _ => false,
        })
}

impl Runner {
    /// What a package's update does with a variant's inputs that differ
    /// from what the perturbation makes: in the package that owns it, its
    /// update rewrites them, and in one that doesn't, the update of the
    /// package that owns it does, if a package does.
    fn rewrites_inputs(&self, tr: &Rc<Perturbation>) -> Claims {
        if self.owns(tr) {
            return Claims {
                rewrites_inputs: tr.name.clone(),
                ..Claims::default()
            };
        }
        Claims {
            owner_rewrites_inputs: tr.name.clone(),
            ..Claims::default()
        }
    }

    /// Compares a perturbation's committed inputs with those it made, as
    /// goldens, in the package that owns it, and fails on a declined
    /// section the archive holds for the variant, which the perturbation
    /// makes. An update writes the inputs whole, in place of the declined
    /// section.
    fn judge_inputs(
        &self,
        t: &mut NodeRun<'_>,
        c: &AnInput,
        pc: &PlannedArchive,
        v: &PlannedVariant,
        w: &RefCell<ArchiveWrites>,
    ) {
        if self.update {
            w.borrow_mut().replace_inputs(&v.name, &v.sections);
            return;
        }
        let a = pc.a.archive();
        let mut ns = Notes::default();
        if a.section(&v.declined_section()).is_some() {
            ns.add(
                NoteKind::Inputs,
                format!(
                    "{} is written, and {} doesn't decline the base: it makes its variant.",
                    v.declined_section(),
                    v.name
                ),
                Closing::claims(Claims {
                    removes: v.declined_section(),
                    ..Claims::default()
                }),
            );
        }
        if !v.committed_inputs() {
            ns.add(
                NoteKind::Inputs,
                format!(
                    "{}'s variant of the base isn't written: the archive holds none of its inputs.",
                    v.name
                ),
                Closing::claims(Claims {
                    writes_inputs: v.name.clone(),
                    ..Claims::default()
                }),
            );
        } else {
            let d = v.input_diffs(a);
            if !d.is_empty() {
                ns.add(
                    NoteKind::Inputs,
                    format!(
                        "{}'s variant of the base differs from its committed inputs:\n{d}",
                        v.name
                    ),
                    Closing::advice(format!(
                        "If the change is intended, run {} and read the diff before committing.",
                        self.update_cmd()
                    )),
                );
            }
        }
        if !ns.is_empty() {
            t.fail(report(&c.header(), ns, &mut self.variant_staging(c)));
        }
    }

    /// Finishes a perturbation's variant that the perturbation declines: no
    /// case runs. Its owner's update replaces the variant's inputs with its
    /// declined section, which says why, and its owner's normal run
    /// compares the section as it does an outcome. What is left under
    /// perturbation/<name>/out/ is each test's orphan. A file converter has
    /// no product on the variant, so its owner's update removes the
    /// committed one, which other cases read, unless a gaps line marks its
    /// case.
    #[allow(clippy::too_many_arguments)]
    fn declined(
        &self,
        t: &mut NodeRun<'_>,
        c: &AnInput,
        p: &CorpusPlan,
        pc: &PlannedArchive,
        v: &PlannedVariant,
        owner: bool,
        w: &RefCell<ArchiveWrites>,
    ) {
        let a = pc.a.archive();
        let mut ns = Notes::default();
        if owner && self.update {
            w.borrow_mut().replace_inputs(
                &v.name,
                &[Section {
                    name: v.declined_section(),
                    data: v.declined_data(),
                }],
            );
        } else if owner {
            let ins = v.inputs(a);
            if !ins.is_empty() {
                let names: Vec<String> = ins.iter().map(|s| s.name.clone()).collect();
                ns.add(
                    NoteKind::Inputs,
                    format!(
                        "{} {} written, and {} declines the base: {}",
                        and_list(&names),
                        is_are(names.len()),
                        v.name,
                        v.declined
                    ),
                    Closing::claims(Claims {
                        removes_inputs: v.name.clone(),
                        ..Claims::default()
                    }),
                );
            }
            match a.section(&v.declined_section()) {
                None => ns.add(
                    NoteKind::Inputs,
                    format!(
                        "{} has no golden, and {} declines the base: {}",
                        v.declined_section(),
                        v.name,
                        v.declined
                    ),
                    Closing::claims(Claims {
                        writes: v.declined_section(),
                        ..Claims::default()
                    }),
                ),
                Some(g) if g != v.declined_data().as_slice() => ns.add(
                    NoteKind::Inputs,
                    format!(
                        "{} differs (-golden +got):\n{}",
                        v.declined_section(),
                        trim_newline(&diff::lines(g, &v.declined_data()))
                    ),
                    Closing::advice(format!(
                        "If the change is intended, run {} and read the diff before committing.",
                        self.update_cmd()
                    )),
                ),
                Some(_) => {}
            }
        }
        for test in &p.tests {
            let gap = c.gap(&test.name);
            if let Some(g) = gap {
                ns.add(
                    NoteKind::Gap,
                    format!(
                        "{} marks the case of {}, and {} declines the base: {}",
                        c.gap_at(g),
                        g.case(),
                        v.name,
                        v.declined
                    ),
                    Closing::advice("Remove the line, or fix the perturbation."),
                );
            }
            for f in c.goldens(&test.name).keys() {
                let out = c.out(&test.name, f);
                ns.add_file(
                    NoteKind::Orphan,
                    out.clone(),
                    format!(
                        "{out} is recorded, and {} declines the base: {}",
                        v.name, v.declined
                    ),
                    Closing::new(
                        "If the perturbation should make the variant, fix it. If not, delete the section by hand;",
                        Claims {
                            leaves: out,
                            ..Claims::default()
                        },
                    ),
                );
            }
            let Some(l) = test.converter.as_ref().filter(|l| l.file) else {
                continue;
            };
            if gap.is_some() {
                continue;
            }
            let dir = l.via_dir(&c.prefix);
            if self.update {
                w.borrow_mut().replace_product(&dir, &BTreeMap::new());
                continue;
            }
            for f in c.product(l).keys() {
                ns.add_file(
                    NoteKind::ProductOrphan,
                    format!("{dir}{f}"),
                    format!(
                        "{dir}{f} is recorded, and {} declines the base: {}",
                        v.name, v.declined
                    ),
                    Closing::claims(Claims {
                        removes: format!("{dir}{f}"),
                        ..Claims::default()
                    }),
                );
            }
        }
        if !ns.is_empty() {
            t.fail(report(&c.header(), ns, &mut self.declined_staging(c)));
            return;
        }
        t.skip(format_args!(
            "{}: {} declines the base: {}",
            c.name, v.name, v.declined
        ));
    }
}

fn is_are(n: usize) -> &'static str {
    if n == 1 { "is" } else { "are" }
}

/// Plans one variant's node: its work and cases, as it runs, and, in the
/// package that owns its perturbation, the judging of its inputs. `base`
/// is the base's input, and `shared` the base's `variant/*` lines, which
/// mark a hand-written variant's cases; a hand-written variant's input
/// joins `hand` once its node runs. Go: runVariant, as the variant's Go
/// test runs it, and the append to hand of the input it returns.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_variant(
    plan: &mut Plan<Runner>,
    p: &Rc<CorpusPlan>,
    pc: &Rc<PlannedArchive>,
    vi: usize,
    base: &Rc<AnInput>,
    shared: &[Gap],
    hand: &Rc<RefCell<Vec<Rc<AnInput>>>>,
    w: &Rc<RefCell<ArchiveWrites>>,
) {
    let v = &pc.variants[vi];
    let prefix = format!("{}/", v.input_name());
    let mut c = new_input(
        p,
        pc,
        &prefix,
        v.about.clone(),
        &v.gaps_at,
        v.flaws.clone(),
        v.gaps.clone(),
    );
    c.tr = v.tr.clone();
    if c.tr.is_none() {
        c.base = Some(base.clone());
        c.shared = shared.iter().map(|g| (g.test.clone(), g.clone())).collect();
    }
    let c = Rc::new(c);
    plan.variant(v.kind, &v.name);
    if v.kind == InputKind::Variant {
        let (c, hand) = (c.clone(), hand.clone());
        plan.work(move |_, _| hand.borrow_mut().push(c));
    }
    // A variant whose perturbation another package owns, and failed on the
    // base, runs none of its cases, as if the harness's filter had left
    // them out.
    if !matches!(v.run, VariantRun::Problem) {
        let c = c.clone();
        plan.work(move |r, _| r.mark_ran(&c));
    }
    let (p, pc, w) = (p.clone(), pc.clone(), w.clone());
    let cleanups = c.clone();
    match v.run.clone() {
        VariantRun::HandWritten => {
            {
                let (c, p, pc) = (c.clone(), p.clone(), pc.clone());
                plan.work(move |r, _| {
                    let v = &pc.variants[vi];
                    let committed = v.committed.as_ref().expect("a hand-written variant");
                    let view = pc.base.variant_view(committed);
                    c.set_view(r, &p, overlay_origin(view, &c.prefix, &committed.overlay));
                });
            }
            emit_cases(plan, &c, &p.tests, &w);
        }
        VariantRun::OwnerProblem => plan.work(move |r, t| {
            let v = &pc.variants[vi];
            let mut ns = Notes::default();
            ns.add(NoteKind::Fault, v.problem.clone(), Closing::advice(v.fix.clone()));
            t.fail(report(&c.header(), ns, &mut r.variant_staging(&c)));
        }),
        VariantRun::Problem => plan.work(move |_, t| {
            let v = &pc.variants[vi];
            t.skip(format_args!(
                "{}: the perturbation {} failed on the base, and the package that owns it reports why.",
                c.name, v.name
            ));
        }),
        VariantRun::Declined { owner } => plan.work(move |r, t| {
            r.declined(t, &c, &p, &pc, &pc.variants[vi], owner, &w);
        }),
        VariantRun::Made { owner } => {
            {
                let (c, p, pc, w) = (c.clone(), p.clone(), pc.clone(), w.clone());
                plan.work(move |r, t| {
                    let v = &pc.variants[vi];
                    // An update runs the cases on what the perturbation makes,
                    // in every package: what it writes depends on the inputs
                    // and the code alone, never on sections an update wrote.
                    if owner {
                        r.judge_inputs(t, &c, &pc, v, &w);
                    }
                    c.set_view(r, &p, made_origin(v, &c.prefix));
                });
            }
            emit_cases(plan, &c, &p.tests, &w);
        }
        VariantRun::Invalid(invalid) => plan.work(move |r, t| {
            let v = &pc.variants[vi];
            let tr = v.tr.as_ref().expect("a perturbation's variant");
            // An update reads what the perturbation makes instead, and its
            // owner's rewrites them.
            let mut ns = Notes::default();
            ns.add(
                NoteKind::Inputs,
                format!(
                    "The archive's inputs for {}'s variant are invalid, and no case runs on them:\n{}",
                    v.name,
                    problem_list(&invalid)
                ),
                Closing::claims(r.rewrites_inputs(tr)),
            );
            t.fail(report(&c.header(), ns, &mut r.variant_staging(&c)));
        }),
        VariantRun::Committed { owner } => {
            // The differences of the committed inputs from what the
            // perturbation makes, where a failing case may be one the
            // workspace's update fixes: another package's normal run reads
            // committed inputs that may differ from what the perturbation
            // makes.
            let stale: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
            {
                let (c, p, pc, w, stale) =
                    (c.clone(), p.clone(), pc.clone(), w.clone(), stale.clone());
                plan.work(move |r, t| {
                    let v = &pc.variants[vi];
                    let committed = v.committed.as_ref().expect("the committed inputs");
                    let (view, _) = pc.base.input_view(committed);
                    let view = view.expect("inputs the plan found valid");
                    if owner {
                        r.judge_inputs(t, &c, &pc, v, &w);
                    }
                    let made = holds_exactly(&view, &v.made);
                    c.set_view(r, &p, overlay_origin(view, &c.prefix, &committed.overlay));
                    // A case before which converting stops on the inputs may
                    // be one the update, which stages the variant on what
                    // the perturbation makes, runs. Inputs that differ only in
                    // a delete line naming a path the base lacks give the
                    // same view, on which the update runs each case as this
                    // run does, so no failure is theirs.
                    let diffs = v.input_diffs(pc.a.archive());
                    if !diffs.is_empty() && !made {
                        c.set_made(made_origin(v, &c.prefix));
                        if !owner {
                            *stale.borrow_mut() = Some(diffs);
                        }
                    }
                });
            }
            emit_cases(plan, &c, &p.tests, &w);
            plan.work(move |r, t| {
                let Some(diffs) = stale.borrow_mut().take() else {
                    return;
                };
                if !t.failed() {
                    return;
                }
                // However its cases failed, the failures may be the
                // inputs'. Each case's notes say what the update does with
                // it.
                let v = &pc.variants[vi];
                let tr = v.tr.as_ref().expect("a perturbation's variant");
                let mut ns = Notes::default();
                ns.add(
                    NoteKind::Inputs,
                    format!(
                        "A case of the variant failed, and the archive's inputs for {}'s variant, which a normal run reads, differ from what {} makes now:\n{diffs}",
                        v.name, v.name
                    ),
                    Closing::claims(r.rewrites_inputs(tr)),
                );
                t.fail(report(&c.header(), ns, &mut r.variant_staging(&c)));
            });
        }
    }
    plan.work(move |_, t| cleanups.run_converter_cleanups(t));
    plan.end();
}
