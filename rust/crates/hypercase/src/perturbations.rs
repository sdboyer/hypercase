// Ported from github.com/sdboyer/hypercase/perturbations.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use jenny::fs::Fs;
use jenny::quote::quote_bytes;

use crate::archive::{
    self, Archive, CheckedArchive, DECLINED, DELETE, GAPS, Gap, IN, InputId, InputKind, Section,
    VariantInput, parse_member,
};
use crate::closing::{Claims, Closing, NoteKind, Notes, report};
use crate::decl::Flaw;
use crate::harness::{NodeRun, Steps};
use crate::inputs::{made_origin, overlay_origin};
use crate::internal::{diff, erase, registry};
use crate::regfile::flaw_names;
use crate::register::{Registrations, check_listed, refuse};
use crate::run::{
    AnInput, ArchiveWrites, PlannedArchive, Runner, Stop, and_list, call, check_registered,
    emit_hypercases, new_input,
};
use crate::stages::CorpusPlan;
use crate::subtree::{shown, shown_problems};
use crate::suite::{RegisteredType, Ty, own_gaps, test_id};
use crate::toolchain::LANG;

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
    pub(crate) fn own_perturbation(&mut self, tr: Arc<Perturbation>) {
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
        owned: &[Arc<Perturbation>],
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
                    self.owned.push(tr.clone());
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
    pub(crate) fn owns(&self, tr: &Arc<Perturbation>) -> bool {
        self.owned.iter().any(|o| Arc::ptr_eq(o, tr))
    }
}

/// A variant of an archive's base, with what its hypercases run on. A
/// perturbation's is made when its archive is planned, so a perturbation runs
/// once per base, outside the hypercases. Go: plannedVariant.
pub(crate) struct PlannedVariant {
    pub(crate) id: InputId,
    pub(crate) about: Vec<u8>,
    /// The section of the variant's gaps.
    pub(crate) gaps_at: String,
    pub(crate) flaws: Vec<String>,
    pub(crate) gaps: Vec<Gap>,
    /// What the archive holds of the variant. Go: the zero VariantInput for
    /// a perturbation's variant the archive holds nothing of.
    pub(crate) committed: Option<VariantInput>,

    /// A perturbation's variant's perturbation.
    pub(crate) tr: Option<Arc<Perturbation>>,
    /// The line of the base's gaps that marks the variant itself, where
    /// `marked` records that one does and that the archive commits sections
    /// that record the variant: they record today's behavior, and no update
    /// rewrites them. A variant a gap marks that the archive records
    /// nothing of is one the update writes, as it writes one no gap marks.
    pub(crate) gap: Gap,
    pub(crate) marked: bool,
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
/// test runs. Rust's harness takes each test whole, before the run, so
/// here it is decided as the variant is planned, from what the archive
/// holds and the perturbation made, which the run doesn't change.
#[derive(Clone)]
pub(crate) enum VariantRun {
    /// A hand-written variant: its hypercases run on its committed inputs.
    HandWritten,
    /// The perturbation failed on the base, in the package that owns it: the
    /// variant fails, and no test runs on it.
    OwnerProblem,
    /// The perturbation failed on the base, in a package that doesn't own it:
    /// the variant skips.
    Problem,
    /// The perturbation declines the base: no test runs on the variant.
    Declined { owner: bool },
    /// The hypercases run on what the perturbation makes: in an update, and where
    /// the archive holds none of the variant's inputs.
    Made { owner: bool },
    /// A gap marks the variant, whose committed inputs record today's
    /// behavior: every run's hypercases read them, but none where they are
    /// invalid.
    Marked {
        owner: bool,
        invalid: Vec<archive::Problem>,
    },
    /// The committed inputs for the variant are invalid, and no test runs on
    /// them.
    Invalid(Vec<archive::Problem>),
    /// A normal run's hypercases run on the committed inputs.
    Committed { owner: bool },
}

impl PlannedVariant {
    /// Whether the variant's hypercases run. A marked variant's hypercases run as its
    /// committed sections record it: on its committed inputs, and not where
    /// they record that the perturbation declines the base.
    pub(crate) fn runs(&self) -> bool {
        if self.tr.is_none() {
            return true;
        }
        if !self.problem.is_empty() {
            return false;
        }
        if self.marked {
            return self.committed_inputs();
        }
        self.declined.is_empty()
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
    /// variant has hypercases sets the count of each suite's hypercases, which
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
            if v.id.kind() == Some(InputKind::Perturbation) {
                if v.id.lang() == LANG.rust {
                    committed.insert(v.id.name().to_owned(), v);
                }
                continue;
            }
            vs.push(PlannedVariant {
                id: v.id.clone(),
                about: v.about.clone(),
                gaps_at: v.id.section(GAPS).to_string(),
                flaws: v.flaws.clone(),
                gaps: own_gaps(v.gaps.clone()),
                committed: Some(v),
                tr: None,
                gap: Gap::default(),
                marked: false,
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
        let (stated, gaps) = (a.flaws(), own_gaps(a.gaps()));
        let mut view = None;
        for tr in trs {
            let id = InputId::perturbation(&tr.name, LANG.rust);
            let mut v = PlannedVariant {
                gaps: gaps
                    .iter()
                    .filter(|g| g.perturbation == id && !g.marks_variant())
                    .cloned()
                    .collect(),
                id,
                about: tr.description.clone().into_bytes(),
                gaps_at: GAPS.to_owned(),
                flaws: Vec::new(),
                committed: committed.remove(&tr.name),
                tr: Some(tr.clone()),
                gap: Gap::default(),
                marked: false,
                declined: String::new(),
                problem: String::new(),
                fix: String::new(),
                made: BTreeMap::new(),
                sections: Vec::new(),
                run: VariantRun::HandWritten,
            };
            if let Some(g) = gaps
                .iter()
                .find(|g| g.perturbation == v.id && g.marks_variant())
            {
                v.gap = g.clone();
                v.marked = !v.recorded(a.archive()).is_empty();
            }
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
        if v.marked && !v.committed_inputs() {
            // A gap marks the variant, and the archive records that the
            // perturbation declines the base.
            return VariantRun::Declined { owner };
        }
        if v.marked {
            let committed = v.committed.as_ref().expect("the committed inputs");
            let (_, invalid) = base.input_view(committed);
            return VariantRun::Marked { owner, invalid };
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
        files.insert(f.path().to_owned(), data.to_vec());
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
    let sections = base.variant_sections(&InputId::perturbation(&tr.name, LANG.rust), &files);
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
    if let Err(mut ps) = own.check_with_written() {
        // A section the grammar refuses keeps the language in its name, and
        // in its problem's, which a message leaves out, as the harness
        // directory does.
        let id = InputId::perturbation(&tr.name, LANG.rust);
        let (prefix, harness) = (id.prefix(), id.harness_prefix());
        for p in &mut ps {
            p.section = p.section.replacen(&prefix, &harness, 1);
            p.msg = p.msg.replace(&prefix, &harness);
        }
        v.problem = format!(
            "{} made a variant with problems of form:\n{}",
            tr.name,
            shown_problems(&ps)
        );
        v.fix = "Fix its jenny: what it makes is the variant's whole input view, with the trees as its top-level directories.".to_owned();
        return;
    }
    v.made = files;
    v.sections = sections;
}

impl PlannedVariant {
    /// The section that records why a perturbation declines the base:
    /// perturbation/<name>/<lang>/declined.
    pub(crate) fn declined_section(&self) -> String {
        self.id.section(DECLINED).to_string()
    }

    /// What the variant's declined section holds: the reason the perturbation
    /// declines the base, as one line.
    fn declined_data(&self) -> Vec<u8> {
        format!("{}\n", self.declined).into_bytes()
    }

    /// The committed sections that record a perturbation's variant: its in/
    /// and delete.
    fn inputs<'a>(&self, a: &'a Archive) -> Vec<&'a Section> {
        a.sections
            .iter()
            .filter(|s| {
                parse_member(&s.name)
                    .is_ok_and(|m| *m.input() == self.id && (m.top() == IN || m.top() == DELETE))
            })
            .collect()
    }

    /// The committed sections that record a perturbation's variant: its in/
    /// and delete, then its declined. Go: plannedVariant.recorded.
    fn recorded<'a>(&self, a: &'a Archive) -> Vec<&'a Section> {
        let mut ss = self.inputs(a);
        let declined = self.declined_section();
        ss.extend(a.sections.iter().filter(|s| s.name == declined));
        ss
    }

    /// The sections that record what a perturbation makes of the base: its
    /// variant's in/ and delete, or its declined section. Go:
    /// plannedVariant.makes.
    fn makes(&self) -> Vec<Section> {
        if !self.declined.is_empty() {
            return vec![Section {
                name: self.declined_section(),
                data: self.declined_data(),
            }];
        }
        self.sections.clone()
    }

    /// How the committed inputs of a perturbation's variant differ from those
    /// it made, one difference to a line, or "" when they don't.
    fn input_diffs(&self, a: &Archive) -> String {
        section_diffs(&self.inputs(a), &self.sections)
    }
}

/// How the committed sections that record a perturbation's variant differ
/// from those made, one difference to a line, or "" when they don't. Go:
/// sectionDiffs.
fn section_diffs(recorded: &[&Section], made: &[Section]) -> String {
    let mut committed: BTreeMap<&str, &[u8]> = recorded
        .iter()
        .map(|s| (s.name.as_str(), s.data.as_slice()))
        .collect();
    let mut lines = Vec::new();
    for s in made {
        match committed.get(s.name.as_str()) {
            None => lines.push(format!("{} is new", shown(&s.name))),
            Some(g) if *g != s.data.as_slice() => lines.push(format!(
                "{} differs (-committed +made):\n{}",
                shown(&s.name),
                trim_newline(&diff::lines(g, &s.data))
            )),
            Some(_) => {}
        }
        committed.remove(s.name.as_str());
    }
    for name in committed.keys() {
        lines.push(format!("{} is no longer made", shown(name)));
    }
    lines.join("\n")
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
    fn rewrites_inputs(&self, tr: &Arc<Perturbation>) -> Claims {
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

    /// Compares what a perturbation makes of the base with the committed
    /// sections of its variant, which a gap marks, in the package that owns
    /// it, in normal runs and updates alike, and returns the note of a
    /// change. Go: runner.markedNotes.
    fn marked_notes(&self, c: &AnInput, pc: &PlannedArchive, v: &PlannedVariant) -> Notes {
        let mut ns = Notes::default();
        let d = section_diffs(&v.recorded(pc.a.archive()), &v.makes());
        if !d.is_empty() {
            ns.add(
                NoteKind::Inputs,
                format!(
                    "{} marks the variant: {}\nIts committed files record today's behavior, and {} now gives different ones:\n{d}",
                    c.gap_at(&v.gap),
                    quote_bytes(&v.gap.raw),
                    v.id.name()
                ),
                Closing::advice(
                    "If the gap is closed, remove the line. If the wrong behavior changed shape, delete the variant's in/, delete and declined files.",
                ),
            );
        }
        ns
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
            w.borrow_mut().replace_inputs(&v.id, &v.sections);
            return;
        }
        let a = pc.a.archive();
        let mut ns = Notes::default();
        if a.section(&v.declined_section()).is_some() {
            ns.add(
                NoteKind::Inputs,
                format!(
                    "{} is written, and {} doesn't decline the base: it makes its variant.",
                    shown(&v.declined_section()),
                    v.id.name()
                ),
                Closing::claims(Claims {
                    removes: shown(&v.declined_section()),
                    ..Claims::default()
                }),
            );
        }
        if !v.committed_inputs() {
            ns.add(
                NoteKind::Inputs,
                format!(
                    "{}'s variant of the base isn't written: its owner's harness directory has none of its inputs.",
                    v.id.name()
                ),
                Closing::claims(Claims {
                    writes_inputs: v.id.name().to_owned(),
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
                        v.id.name()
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
    /// hypercase runs. Its owner's update replaces the variant's inputs with its
    /// declined section, which says why, and its owner's normal run
    /// compares the section as it does an outcome. What is left under
    /// perturbation/<name>/<lang>/out/ is each test's orphan. A file
    /// morphism has no product on the variant, so its owner's update
    /// removes the committed one, which other hypercases read, unless a gap marks
    /// its hypercase. A variant a gap marks, whose committed declined section
    /// records that the perturbation declines the base, is declined for the
    /// reason that section gives, and its owner judges what the
    /// perturbation makes against its committed sections, which no update
    /// rewrites.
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
        let mut why = v.declined.clone();
        if v.marked {
            let data = a.section(&v.declined_section()).unwrap_or_default();
            why = std::str::from_utf8(data.strip_suffix(b"\n").unwrap_or(data))
                .expect("the archive's check refuses a declined section that isn't UTF-8")
                .to_owned();
            if owner {
                ns = self.marked_notes(c, pc, v);
            }
        } else if owner && self.update {
            w.borrow_mut().replace_inputs(
                &v.id,
                &[Section {
                    name: v.declined_section(),
                    data: v.declined_data(),
                }],
            );
        } else if owner {
            let ins = v.inputs(a);
            if !ins.is_empty() {
                let names: Vec<String> = ins.iter().map(|s| shown(&s.name)).collect();
                ns.add(
                    NoteKind::Inputs,
                    format!(
                        "{} {} written, and {} declines the base: {}",
                        and_list(&names),
                        is_are(names.len()),
                        v.id.name(),
                        why
                    ),
                    Closing::claims(Claims {
                        removes_inputs: v.id.name().to_owned(),
                        ..Claims::default()
                    }),
                );
            }
            match a.section(&v.declined_section()) {
                None => ns.add(
                    NoteKind::Inputs,
                    format!(
                        "{} has no golden, and {} declines the base: {}",
                        shown(&v.declined_section()),
                        v.id.name(),
                        why
                    ),
                    Closing::claims(Claims {
                        writes: shown(&v.declined_section()),
                        ..Claims::default()
                    }),
                ),
                Some(g) if g != v.declined_data().as_slice() => ns.add(
                    NoteKind::Inputs,
                    format!(
                        "{} differs (-golden +got):\n{}",
                        shown(&v.declined_section()),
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
                        "{} marks {}, where no hypercase exists, since {} declines the base: {}",
                        c.gap_at(g),
                        g.hypercase(),
                        v.id.name(),
                        why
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
                        v.id.name(), why
                    ),
                    Closing::new(
                        "If the perturbation should make the variant, fix it. If not, delete the file by hand;",
                        Claims {
                            leaves: out,
                            ..Claims::default()
                        },
                    ),
                );
            }
            let Some(l) = test.morphism.as_ref().filter(|l| l.file) else {
                continue;
            };
            if gap.is_some() {
                continue;
            }
            if self.update {
                w.borrow_mut()
                    .replace_product(&c.id, &test_id(&l.name), &BTreeMap::new());
                continue;
            }
            for f in c.product(l).keys() {
                let at = c.via(l, f);
                ns.add_file(
                    NoteKind::ProductOrphan,
                    at.clone(),
                    format!(
                        "{at} is recorded, and {} declines the base: {}",
                        v.id.name(),
                        why
                    ),
                    Closing::claims(Claims {
                        removes: at,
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
            c.name,
            v.id.name(),
            why
        ));
    }
}

fn is_are(n: usize) -> &'static str {
    if n == 1 { "is" } else { "are" }
}

/// Plans one variant's node: its work and hypercases, as it runs, and, in the
/// package that owns its perturbation, the judging of its inputs. `base`
/// is the base's input, and `shared` the base's `variant/*` lines, which
/// mark a hand-written variant's hypercases; a hand-written variant's input
/// joins `hand` once its node runs. Once the archive stops, `stop`, the
/// variant skips, and runs nothing but its morphisms' cleanups. Go:
/// runVariant, as the variant's Go test runs it, and the append to hand of
/// the input it returns.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_variant(
    plan: &mut Steps<Runner>,
    p: &Arc<CorpusPlan>,
    pc: &Arc<PlannedArchive>,
    vi: usize,
    base: &Rc<AnInput>,
    shared: &[Gap],
    hand: &Rc<RefCell<Vec<Rc<AnInput>>>>,
    w: &Rc<RefCell<ArchiveWrites>>,
    stop: &Rc<Stop>,
) {
    let v = &pc.variants[vi];
    let mut c = new_input(
        p,
        pc,
        v.id.clone(),
        v.about.clone(),
        &v.gaps_at,
        v.flaws.clone(),
        v.gaps.clone(),
    );
    c.tr = v.tr.clone();
    if c.tr.is_none() {
        c.base = Some(base.clone());
        c.shared = shared
            .iter()
            .map(|g| (g.test.name().to_owned(), g.clone()))
            .collect();
    }
    let c = Rc::new(c);
    plan.variant(&v.id);
    {
        let (c, stop) = (c.clone(), stop.clone());
        plan.work(move |_, t| {
            if let Some(why) = stop.why() {
                t.skip(format_args!("{} doesn't run, since {why}.", c.name));
            }
        });
    }
    if v.id.kind() == Some(InputKind::Variant) {
        let (c, hand, stop) = (c.clone(), hand.clone(), stop.clone());
        plan.work(move |_, _| {
            if !stop.stopped() {
                hand.borrow_mut().push(c);
            }
        });
    }
    // A variant whose perturbation another package owns, and failed on the
    // base, runs none of its hypercases, as if the harness's filter had left
    // them out.
    if !matches!(v.run, VariantRun::Problem) {
        let (c, stop) = (c.clone(), stop.clone());
        plan.work(move |r, _| {
            if !stop.stopped() {
                r.mark_ran(&c);
            }
        });
    }
    let (p, pc, w, stop) = (p.clone(), pc.clone(), w.clone(), stop.clone());
    let cleanups = c.clone();
    match v.run.clone() {
        VariantRun::HandWritten => {
            {
                let (c, p, pc, stop) = (c.clone(), p.clone(), pc.clone(), stop.clone());
                plan.work(move |r, t| {
                    if stop.stopped() {
                        return;
                    }
                    let v = &pc.variants[vi];
                    let committed = v.committed.as_ref().expect("a hand-written variant");
                    let view = pc.base.variant_view(committed);
                    let from = overlay_origin(view, &c.id, &committed.overlay);
                    c.view_or_stop(r, t, &p, from, &stop);
                });
            }
            emit_hypercases(plan, &c, &p.tests, &w, &stop);
        }
        VariantRun::OwnerProblem => plan.work(move |r, t| {
            if stop.stopped() {
                return;
            }
            let v = &pc.variants[vi];
            let mut ns = Notes::default();
            ns.add(NoteKind::Fault, v.problem.clone(), Closing::advice(v.fix.clone()));
            t.fail(report(&c.header(), ns, &mut r.variant_staging(&c)));
        }),
        VariantRun::Problem => plan.work(move |_, t| {
            if stop.stopped() {
                return;
            }
            let v = &pc.variants[vi];
            t.skip(format_args!(
                "{}: the perturbation {} failed on the base, and the package that owns it reports why.",
                c.name, v.id.name()
            ));
        }),
        VariantRun::Declined { owner } => plan.work(move |r, t| {
            if stop.stopped() {
                return;
            }
            r.declined(t, &c, &p, &pc, &pc.variants[vi], owner, &w);
        }),
        VariantRun::Made { owner } => {
            {
                let (c, p, pc, w, stop) =
                    (c.clone(), p.clone(), pc.clone(), w.clone(), stop.clone());
                plan.work(move |r, t| {
                    if stop.stopped() {
                        return;
                    }
                    let v = &pc.variants[vi];
                    // An update runs the hypercases on what the perturbation makes,
                    // in every package: what it writes depends on the inputs
                    // and the code alone, never on sections an update wrote.
                    if owner {
                        r.judge_inputs(t, &c, &pc, v, &w);
                    }
                    c.view_or_stop(r, t, &p, made_origin(v), &stop);
                });
            }
            emit_hypercases(plan, &c, &p.tests, &w, &stop);
        }
        VariantRun::Marked { owner, invalid } => {
            // A gap marks the variant, whose committed inputs record today's
            // behavior. No update rewrites them, so every run reads them,
            // and the package that owns the perturbation judges what it
            // makes against them.
            let runs = invalid.is_empty();
            {
                let (c, p, pc, stop) = (c.clone(), p.clone(), pc.clone(), stop.clone());
                plan.work(move |r, t| {
                    if stop.stopped() {
                        return;
                    }
                    let v = &pc.variants[vi];
                    let mut ns = Notes::default();
                    if owner {
                        ns = r.marked_notes(&c, &pc, v);
                    }
                    if !invalid.is_empty() {
                        ns.add(
                            NoteKind::Inputs,
                            format!(
                                "The committed inputs for {}'s variant are invalid, and no test runs on them:\n{}",
                                v.id.name(),
                                shown_problems(&invalid)
                            ),
                            Closing::advice("A gap marks the variant: fix them by hand."),
                        );
                    }
                    if !ns.is_empty() {
                        t.fail(report(&c.header(), ns, &mut r.variant_staging(&c)));
                    }
                    if !invalid.is_empty() {
                        return;
                    }
                    let committed = v.committed.as_ref().expect("the committed inputs");
                    let (view, _) = pc.base.input_view(committed);
                    let view = view.expect("inputs the plan found valid");
                    let from = overlay_origin(view, &c.id, &committed.overlay);
                    c.view_or_stop(r, t, &p, from, &stop);
                });
            }
            if runs {
                emit_hypercases(plan, &c, &p.tests, &w, &stop);
            }
        }
        VariantRun::Invalid(invalid) => plan.work(move |r, t| {
            if stop.stopped() {
                return;
            }
            let v = &pc.variants[vi];
            let tr = v.tr.as_ref().expect("a perturbation's variant");
            // An update reads what the perturbation makes instead, and its
            // owner's rewrites them.
            let mut ns = Notes::default();
            ns.add(
                NoteKind::Inputs,
                format!(
                    "The committed inputs for {}'s variant are invalid, and no test runs on them:\n{}",
                    v.id.name(),
                    shown_problems(&invalid)
                ),
                Closing::claims(r.rewrites_inputs(tr)),
            );
            t.fail(report(&c.header(), ns, &mut r.variant_staging(&c)));
        }),
        VariantRun::Committed { owner } => {
            // The differences of the committed inputs from what the
            // perturbation makes, where a failing hypercase may be one the
            // workspace's update fixes: another package's normal run reads
            // committed inputs that may differ from what the perturbation
            // makes.
            let stale: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
            {
                let (c, p, pc, w, stale, stop) = (
                    c.clone(),
                    p.clone(),
                    pc.clone(),
                    w.clone(),
                    stale.clone(),
                    stop.clone(),
                );
                plan.work(move |r, t| {
                    if stop.stopped() {
                        return;
                    }
                    let v = &pc.variants[vi];
                    let committed = v.committed.as_ref().expect("the committed inputs");
                    let (view, _) = pc.base.input_view(committed);
                    let view = view.expect("inputs the plan found valid");
                    if owner {
                        r.judge_inputs(t, &c, &pc, v, &w);
                    }
                    let made = holds_exactly(&view, &v.made);
                    let from = overlay_origin(view, &c.id, &committed.overlay);
                    if !c.view_or_stop(r, t, &p, from, &stop) {
                        return;
                    }
                    // A hypercase before which the input stops on the inputs may
                    // be one the update, which stages the variant on what
                    // the perturbation makes, runs. Inputs that differ only in
                    // a delete line naming a path the base lacks give the
                    // same view, on which the update runs each hypercase as this
                    // run does, so no failure is theirs.
                    let diffs = v.input_diffs(pc.a.archive());
                    if !diffs.is_empty() && !made {
                        c.set_made(made_origin(v));
                        if !owner {
                            *stale.borrow_mut() = Some(diffs);
                        }
                    }
                });
            }
            emit_hypercases(plan, &c, &p.tests, &w, &stop);
            plan.work(move |r, t| {
                if stop.stopped() {
                    return;
                }
                let Some(diffs) = stale.borrow_mut().take() else {
                    return;
                };
                if !t.failed() {
                    return;
                }
                // However its hypercases failed, the failures may be the
                // inputs'. Each hypercase's notes say what the update does with
                // it.
                let v = &pc.variants[vi];
                let tr = v.tr.as_ref().expect("a perturbation's variant");
                let mut ns = Notes::default();
                ns.add(
                    NoteKind::Inputs,
                    format!(
                        "A hypercase of the variant failed, and the committed inputs for {}'s variant, which a normal run reads, differ from what {} makes now:\n{diffs}",
                        v.id.name(), v.id.name()
                    ),
                    Closing::claims(r.rewrites_inputs(tr)),
                );
                t.fail(report(&c.header(), ns, &mut r.variant_staging(&c)));
            });
        }
    }
    plan.work(move |_, t| cleanups.run_morphism_cleanups(t));
    plan.end();
}
