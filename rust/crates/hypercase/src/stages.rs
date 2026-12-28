// Ported from github.com/sdboyer/hypercase/stages.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use jenny::quote::quote;

use crate::archive::{self, InputId, Outcome, holds, holds_name, parse_outcome};
use crate::closing::{Claims, Closing, NoteKind, Notes, observing};
use crate::harness::NodeRun;
use crate::hypotheses::RegisteredHypothesis;
use crate::inputs::{Origin, via_origin};
use crate::internal::registry;
use crate::run::{
    AnInput, ConverterVerdict, ERROR_FILE, Hooks, Runner, and_list, call, indent, run_t,
};
use crate::suite::{
    RegisteredConverter, RegisteredType, Test, Ty, converter_test, fs_type, test_id,
};

/// The plan of a corpus: its corpus type, the converter that produces each
/// type its tests reach, and those tests. Go: plan.
pub(crate) struct CorpusPlan {
    pub(crate) root: Arc<RegisteredType>,
    pub(crate) producer: HashMap<Ty, Arc<RegisteredConverter>>,
    /// The tests over the corpus type, by name.
    pub(crate) tests: Vec<Arc<Test>>,
    /// The hypotheses whose predicates the corpus type reaches, by name.
    pub(crate) predicates: Vec<Arc<RegisteredHypothesis>>,
}

impl Runner {
    /// Plans each corpus type's tests: the one path of converters from the
    /// type to each type a test consumes. It fails the run where a type
    /// is reached by more than one path, or by none, and records each
    /// converter's and suite's corpora and paths. Go: planPaths.
    pub(crate) fn plan_paths(&mut self, t: &mut NodeRun<'_>) -> bool {
        let mut ok = true;
        let mut types = self.types.clone();
        types.sort_by(|a, b| a.dir.cmp(&b.dir));
        let mut converters = self.converters.clone();
        converters.sort_by(|a, b| a.name.cmp(&b.name));

        let mut consumers: HashMap<Ty, Vec<String>> = HashMap::new();
        let mut consumed: Vec<Ty> = Vec::new();
        let mut add_consumer = |typ: Ty, who: String| {
            if !consumers.contains_key(&typ) {
                consumed.push(typ);
            }
            consumers.entry(typ).or_default().push(who);
        };
        for c in &self.tests {
            if c.corpus.is_empty() {
                add_consumer(c.consumes, format!("the {} {}", c.kind(), c.name));
            }
        }
        for l in &converters {
            if !l.owned {
                add_consumer(l.input, format!("the converter {}", l.name));
            }
        }
        let mut hypotheses: Vec<Arc<RegisteredHypothesis>> = Vec::new();
        for c in &self.checks {
            if let Some(h) = c.hypothesis()
                && let Some(p) = &h.predicate
            {
                hypotheses.push(h.clone());
                add_consumer(
                    p.consumes,
                    format!("the predicate of the hypothesis {}", h.name),
                );
            }
        }
        let consume = |typ: &Ty| -> String {
            let who = &consumers[typ];
            if who.len() > 1 {
                return format!("{} consume", and_list(who));
            }
            format!("{} consumes", who[0])
        };

        let mut reached: HashMap<Ty, bool> = HashMap::new();
        for ct in &types {
            let (paths, cyclic) = walk_paths(ct.go_type, &converters);
            let mut p = CorpusPlan {
                root: ct.clone(),
                producer: HashMap::new(),
                tests: Vec::new(),
                predicates: Vec::new(),
            };
            for typ in &consumed {
                let ps = paths.get(typ).map(Vec::as_slice).unwrap_or(&[]);
                if ps.is_empty() {
                    continue;
                }
                reached.insert(*typ, true);
                let cycle = cyclic.get(typ).cloned().unwrap_or_default();
                if ps.len() > 1 || !cycle.is_empty() {
                    ok = false;
                    let lines: Vec<String> = ps
                        .iter()
                        .map(|path| format!("  {}", path_string(ct, path)))
                        .collect();
                    let mut how = format!("by {} paths", ps.len());
                    if !cycle.is_empty() {
                        how = format!("through the cycle {cycle}, so by more than one path");
                    }
                    t.error(format_args!(
                        "from the corpus type {}, of testdata/{}/, {}, which {}, is reached {how}:\n{}\nThere must be exactly one path to each type a test consumes. Remove a converter, or give the paths distinct product types.",
                        ct.go_type,
                        ct.dir,
                        typ,
                        consume(typ),
                        lines.join("\n")
                    ));
                    continue;
                }
                for l in &ps[0] {
                    p.producer.insert(l.output, l.clone());
                }
            }
            let one = |typ: &Ty| {
                paths.get(typ).is_some_and(|ps| ps.len() == 1) && !cyclic.contains_key(typ)
            };
            for c in &self.tests {
                if c.corpus.is_empty() && one(&c.consumes) {
                    p.tests.push(c.clone());
                }
            }
            for l in &converters {
                if one(&l.input) {
                    self.corpora
                        .entry(l.name.clone())
                        .or_default()
                        .push(ct.dir.clone());
                    self.paths
                        .entry(l.name.clone())
                        .or_default()
                        .push(path_from(&ct.dir, &paths[&l.input][0]));
                }
            }
            for c in &p.tests {
                if c.converter.is_none() {
                    self.corpora
                        .entry(c.name.clone())
                        .or_default()
                        .push(ct.dir.clone());
                    self.paths
                        .entry(c.name.clone())
                        .or_default()
                        .push(path_from(&ct.dir, &paths[&c.consumes][0]));
                }
            }
            for h in &hypotheses {
                let typ = h.predicate.as_ref().expect("a predicate").consumes;
                if one(&typ) {
                    p.predicates.push(h.clone());
                    let name = h.name.as_str().to_owned();
                    self.predicate_corpora
                        .entry(name.clone())
                        .or_default()
                        .push(ct.dir.clone());
                    self.predicate_paths
                        .entry(name)
                        .or_default()
                        .push(path_from(&ct.dir, &paths[&typ][0]));
                }
            }
            self.plans.push(Arc::new(p));
        }
        self.plan_raw();
        for typ in &consumed {
            if reached.contains_key(typ) {
                continue;
            }
            ok = false;
            if *typ == fs_type() {
                t.error(format_args!(
                    "{} fs.FS, which no corpus type is. A converter consumes a corpus type, for the raw trees, or a stage another converter reaches; only a suite runs over the raw input view, by naming a Corpus.\nDeclare a decl.Type for the archives' directory, and consume it.",
                    consume(typ)
                ));
                continue;
            }
            t.error(format_args!(
                "{} {}, which no registered corpus type reaches.\nRegister the converter that produces it, or the corpus type.",
                consume(typ),
                typ
            ));
        }
        if !ok {
            t.log(format_args!(
                "No case runs until each type a test consumes is reached by one path."
            ));
        }
        ok
    }

    /// Plans the suites over raw input views: one plan per directory a
    /// suite names, whose root is the raw input view itself. It sorts every
    /// plan by its directory. Go: planRaw.
    fn plan_raw(&mut self) {
        let mut raw: HashMap<String, usize> = HashMap::new();
        let mut plans: Vec<CorpusPlan> = Vec::new();
        for c in &self.tests {
            if c.corpus.is_empty() {
                continue;
            }
            let i = *raw.entry(c.corpus.clone()).or_insert_with(|| {
                plans.push(CorpusPlan {
                    root: Arc::new(RegisteredType {
                        dir: c.corpus.clone(),
                        description: String::new(),
                        go_type: fs_type(),
                        new: Arc::new(|view| Rc::new(view) as Rc<dyn Any>),
                        perturbations: Vec::new(),
                    }),
                    producer: HashMap::new(),
                    tests: Vec::new(),
                    predicates: Vec::new(),
                });
                plans.len() - 1
            });
            plans[i].tests.push(c.clone());
            self.corpora.insert(c.name.clone(), vec![c.corpus.clone()]);
            self.paths
                .insert(c.name.clone(), vec![path_from(&c.corpus, &[])]);
        }
        self.plans.extend(plans.into_iter().map(Arc::new));
        self.plans.sort_by(|a, b| a.root.dir.cmp(&b.root.dir));
    }
}

/// A path as the registry records it: from the corpus directory, nearest
/// the test first.
fn path_from(dir: &str, path: &[Arc<RegisteredConverter>]) -> registry::Path {
    registry::Path {
        corpus: dir.to_owned(),
        converters: path.iter().rev().map(|l| l.name.clone()).collect(),
    }
}

/// The paths of converters from `root` to each type the converters reach,
/// and, for each type a cycle reaches, the cycle's converters. Go:
/// walkPaths.
#[allow(clippy::type_complexity)]
fn walk_paths(
    root: Ty,
    converters: &[Arc<RegisteredConverter>],
) -> (
    HashMap<Ty, Vec<Vec<Arc<RegisteredConverter>>>>,
    HashMap<Ty, String>,
) {
    struct Walk<'a> {
        converters: &'a [Arc<RegisteredConverter>],
        paths: HashMap<Ty, Vec<Vec<Arc<RegisteredConverter>>>>,
        cycles: Vec<String>,
        cycle_at: Vec<Ty>,
        on_path: HashMap<Ty, bool>,
    }
    // STACK: recurses once per converter on the path, and a path holds each
    // type once, so at most once per converter.
    fn walk(w: &mut Walk<'_>, typ: Ty, path: &mut Vec<Arc<RegisteredConverter>>) {
        w.paths.entry(typ).or_default().push(path.clone());
        w.on_path.insert(typ, true);
        for l in w.converters {
            if l.input != typ {
                continue;
            }
            if w.on_path.get(&l.output).copied().unwrap_or(false) {
                let mut names = Vec::new();
                for (i, pl) in path.iter().enumerate() {
                    if pl.input == l.output {
                        for q in &path[i..] {
                            names.push(q.name.clone());
                        }
                        break;
                    }
                }
                names.push(l.name.clone());
                w.cycles.push(names.join(", "));
                w.cycle_at.push(l.output);
                continue;
            }
            path.push(l.clone());
            walk(w, l.output, path);
            path.pop();
        }
        w.on_path.insert(typ, false);
    }
    let mut w = Walk {
        converters,
        paths: HashMap::new(),
        cycles: Vec::new(),
        cycle_at: Vec::new(),
        on_path: HashMap::new(),
    };
    walk(&mut w, root, &mut Vec::new());

    let mut cyclic: HashMap<Ty, String> = HashMap::new();
    for (i, at) in w.cycle_at.iter().enumerate() {
        let mut queue = std::collections::VecDeque::from([*at]);
        while let Some(typ) = queue.pop_front() {
            if cyclic.get(&typ).is_some_and(|c| !c.is_empty()) {
                continue;
            }
            cyclic.insert(typ, w.cycles[i].clone());
            for l in converters {
                if l.input == typ {
                    queue.push_back(l.output);
                }
            }
        }
    }
    (w.paths, cyclic)
}

/// A path of converters from a corpus type, in a message.
fn path_string(ct: &RegisteredType, path: &[Arc<RegisteredConverter>]) -> String {
    let mut s = ct.go_type.to_string();
    for l in path {
        s += &format!(" → {} → {}", l.name, l.output);
    }
    s
}

/// A converter, as the key of an input's runs and reads: the address of the
/// registration's one value of it, which the runner keeps for the run.
pub(crate) type ConverterKey = usize;

pub(crate) fn key(l: &Arc<RegisteredConverter>) -> ConverterKey {
    Arc::as_ptr(l) as usize
}

/// The runs of the converters on an input's paths, by converter.
pub(crate) type ConverterRuns = Rc<RefCell<HashMap<ConverterKey, Rc<RefCell<ConverterRun>>>>>;

/// What an input's cases read: its view, as the corpus type's value,
/// and the products of the converters on their paths, each made once. Go:
/// inputState, whose r and c are the arguments of its methods here.
pub(crate) struct InputState {
    pub(crate) plan: Arc<CorpusPlan>,
    pub(crate) root: Rc<dyn Any>,
    /// The input's view, and where the archive commits its files.
    pub(crate) origin: Rc<Origin>,
    pub(crate) runs: ConverterRuns,
    pub(crate) reads: RefCell<HashMap<ConverterKey, Rc<ConverterRead>>>,
    /// The staging runs every converter, as an update does, and reads no
    /// bytes converter's committed product.
    pub(crate) update: bool,
    /// The input view a perturbation makes, where a normal run stages its
    /// variant on the committed inputs, which differ from it.
    pub(crate) made: Option<Rc<Origin>>,
    /// The input staged as its update stages it, for a normal run's closings.
    pub(crate) as_update: RefCell<Option<Rc<InputState>>>,
    /// The runs of the normal staging that the update's shares, on its
    /// paths before any file converter, where both stage the same values.
    /// Go: normal, the normal staging itself.
    pub(crate) normal: Option<ConverterRuns>,
}

/// A converter's run on an input: what one call of its function left. A
/// file converter's also holds its product's files, and the faults of its
/// Run, if any: files with no call of its pipeline recorded, files jenny
/// refuses, or a product an archive can't hold. Only a product with no
/// fault has a view and a value. Go: converterRun.
#[derive(Default)]
pub(crate) struct ConverterRun {
    pub(crate) value: Option<Rc<dyn Any>>,
    pub(crate) out: Rc<crate::run::Called>,
    /// A file converter's product, by path in its view: empty when it made
    /// none. Go: nil when it made none, which no reader tells from empty.
    pub(crate) product: BTreeMap<String, Vec<u8>>,
    pub(crate) origin: Option<Rc<Origin>>,
    pub(crate) problems: Notes,
    /// A file converter's case's verdict, once judged.
    pub(crate) verdict: Option<Rc<ConverterVerdict>>,
    /// A file converter's case's verdict under a bare Project, once judged.
    pub(crate) bare: Option<Rc<ConverterVerdict>>,
}

/// A file converter's committed product and outcome, as a normal run reads
/// them. Go: converterRead.
#[derive(Default)]
pub(crate) struct ConverterRead {
    pub(crate) value: Option<Rc<dyn Any>>,
    pub(crate) origin: Option<Rc<Origin>>,
    pub(crate) stop: Option<Rc<Stoppage>>,
}

/// Where converting stopped on an input's path. Go: stoppage.
pub(crate) struct Stoppage {
    pub(crate) converter: Arc<RegisteredConverter>,
    /// The converter that failed: the converter itself, or the one a
    /// committed stopped outcome names.
    pub(crate) failed: String,
    /// The section of the converter's committed outcome, which a normal run
    /// read, or "" where the converter ran.
    pub(crate) outcome: String,
    /// The committed outcome, as its file holds it less its newline.
    pub(crate) committed: Vec<u8>,
    /// The archive commits no outcome for the converter.
    pub(crate) missing: bool,
    /// The section of the converter's committed error.txt, where the
    /// archive commits one, which stops converting at the converter in a
    /// normal run.
    pub(crate) erred: String,
    /// A problem of the file converter's case keeps it from being written,
    /// so converting stops there in an update.
    pub(crate) broken: bool,
}

impl Stoppage {
    /// Converting stopped where the converter `l` failed.
    pub(crate) fn at(l: &Arc<RegisteredConverter>) -> Stoppage {
        Stoppage {
            converter: l.clone(),
            failed: l.name.clone(),
            outcome: String::new(),
            committed: Vec::new(),
            missing: false,
            erred: String::new(),
            broken: false,
        }
    }
}

/// A value staged for an input, and its origin, or where converting
/// stopped.
pub(crate) type Staged = Result<(Rc<dyn Any>, Rc<Origin>), Rc<Stoppage>>;

impl InputState {
    /// The value of `typ` for the input, and its origin: the root's, or the
    /// product of the converters on the path to it, each run once; or where
    /// converting stopped. Go: inputState.stage.
    // STACK: recurses once per converter on the plan's path to typ.
    pub(crate) fn stage(&self, r: &Runner, c: &AnInput, typ: Ty) -> Staged {
        if typ == self.plan.root.go_type {
            return Ok((self.root.clone(), self.origin.clone()));
        }
        let l = self.plan.producer[&typ].clone();
        if l.file && !self.update {
            let rd = self.read(r, c, &l);
            if let Some(b) = &rd.stop {
                return Err(b.clone());
            }
            return Ok((
                rd.value.clone().expect("a read product's value"),
                rd.origin.clone().expect("a read product's origin"),
            ));
        }
        let (input, from) = self.stage(r, c, l.input)?;
        let lr = self.run_converter(r, c, &l, &input);
        if l.file && self.held_back(r, c, &l, &lr, &input, &from) {
            return Err(Rc::new(Stoppage {
                broken: true,
                ..Stoppage::at(&l)
            }));
        }
        let lr = lr.borrow();
        if lr.out.none() {
            return Err(Rc::new(Stoppage::at(&l)));
        }
        let value = lr.value.clone().expect("a converter's product");
        if !l.file {
            return Ok((value, from));
        }
        Ok((value, lr.origin.clone().expect("a product's origin")))
    }

    /// Whether a file converter's run is held back: its case has a problem
    /// that keeps an update from writing it, so converting stops there in
    /// an update. A package that doesn't own the converter judges the case
    /// under a bare Project, as the converter's owner's Project is not its
    /// own.
    fn held_back(
        &self,
        r: &Runner,
        c: &AnInput,
        l: &Arc<RegisteredConverter>,
        lr: &Rc<RefCell<ConverterRun>>,
        input: &Rc<dyn Any>,
        from: &Origin,
    ) -> bool {
        if l.owned {
            return !self.converter_verdict(r, c, l, lr, input, from).writable;
        }
        let bare = lr.borrow().bare.clone();
        let bare = match bare {
            Some(v) => v,
            None => {
                let v = self.judge_converter(r, &Hooks::bare(), c, l, lr, input, from);
                lr.borrow_mut().bare = Some(v.clone());
                v
            }
        };
        !bare.writable
    }

    /// A file converter's case's verdict on the input, judged once.
    pub(crate) fn converter_verdict(
        &self,
        r: &Runner,
        c: &AnInput,
        l: &Arc<RegisteredConverter>,
        lr: &Rc<RefCell<ConverterRun>>,
        input: &Rc<dyn Any>,
        from: &Origin,
    ) -> Rc<ConverterVerdict> {
        let verdict = lr.borrow().verdict.clone();
        if let Some(v) = verdict {
            return v;
        }
        let v = self.judge_converter(r, &r.hooks, c, l, lr, input, from);
        lr.borrow_mut().verdict = Some(v.clone());
        v
    }

    #[allow(clippy::too_many_arguments)]
    fn judge_converter(
        &self,
        r: &Runner,
        hooks: &Hooks,
        c: &AnInput,
        l: &Arc<RegisteredConverter>,
        lr: &Rc<RefCell<ConverterRun>>,
        input: &Rc<dyn Any>,
        from: &Origin,
    ) -> Rc<ConverterVerdict> {
        let lr = lr.borrow();
        let mut notes = Notes::default();
        let test = converter_test(l);
        let (files, unjudged, mut writable) =
            r.verdict(hooks, &mut notes, c, &test, input, from, &lr.out, Some(&lr));
        if !lr.problems.is_empty() {
            notes.append(&lr.problems);
            writable = false;
        }
        Rc::new(ConverterVerdict {
            files,
            unjudged,
            writable,
            notes,
        })
    }

    /// What the update does with a test's case: staging the input as an
    /// update does, from what a perturbation makes where this staging has it,
    /// and running the test's probe. Go: inputState.updateFate.
    pub(crate) fn update_fate(&self, r: &Runner, c: &AnInput, test: &Test) -> UpdateFate {
        let au = self
            .as_update
            .borrow_mut()
            .get_or_insert_with(|| Rc::new(self.as_update_state()))
            .clone();
        let input = match au.stage(r, c, test.consumes) {
            Err(b) => return UpdateFate::Stopped(b),
            Ok((input, _)) => input,
        };
        let Some(probe) = &test.probe else {
            return UpdateFate::Runs;
        };
        let mut said = Ok(());
        let p = call(|_| said = probe(&*input));
        if p.panicked {
            return UpdateFate::Fault {
                fault: probe_panics(test, &p.panic_value),
                panicked: true,
            };
        }
        let Err(why) = said else {
            return UpdateFate::Runs;
        };
        let fault = probe_fault(test, &why);
        if !fault.is_empty() {
            return UpdateFate::Fault {
                fault,
                panicked: false,
            };
        }
        UpdateFate::Skipped(why)
    }

    /// The input staged as its update stages it: on what a perturbation makes,
    /// where this staging has it, and otherwise sharing this staging's runs
    /// before any file converter.
    fn as_update_state(&self) -> InputState {
        let mut au = InputState {
            plan: self.plan.clone(),
            root: self.root.clone(),
            origin: self.origin.clone(),
            runs: ConverterRuns::default(),
            reads: RefCell::new(HashMap::new()),
            update: true,
            made: None,
            as_update: RefCell::new(None),
            normal: Some(self.runs.clone()),
        };
        if let Some(made) = &self.made {
            au.root = (self.plan.root.new)(made.view.clone());
            au.origin = made.clone();
            au.normal = None;
        }
        au
    }

    /// Whether the update stages a test's case on another value than this
    /// run, where it reaches the case: on what a perturbation makes, or on
    /// another product of the last file converter on its path than the one
    /// the archive commits. update_fate has staged the update. Go:
    /// inputState.restages.
    pub(crate) fn restages(&self, c: &AnInput, test: &Test) -> bool {
        let (last, _) = self.plan.file_converters_on_path(test.consumes);
        let Some(last) = last else {
            return self.made.is_some();
        };
        let au = self
            .as_update
            .borrow()
            .clone()
            .expect("the update's staging");
        let mut lr = au.runs.borrow().get(&key(&last)).cloned();
        if lr.is_none()
            && let Some(normal) = &au.normal
        {
            lr = normal.borrow().get(&key(&last)).cloned();
        }
        match lr {
            None => true,
            Some(lr) => lr.borrow().product != c.product(&last),
        }
    }

    /// A file converter's committed product and outcome, read once.
    fn read(&self, r: &Runner, c: &AnInput, l: &Arc<RegisteredConverter>) -> Rc<ConverterRead> {
        if let Some(rd) = self.reads.borrow().get(&key(l)) {
            return rd.clone();
        }
        let mut rd = ConverterRead::default();
        let section = c.out(&l.name, archive::OUTCOME_FILE);
        match c.a.archive().section(&section) {
            None => {
                rd.stop = Some(Rc::new(Stoppage {
                    outcome: section,
                    missing: true,
                    ..Stoppage::at(l)
                }));
            }
            Some(data) => {
                let mut b = Stoppage {
                    outcome: section,
                    committed: data.strip_suffix(b"\n").unwrap_or(data).to_vec(),
                    ..Stoppage::at(l)
                };
                match parse_outcome(data) {
                    Ok(Outcome::Passed { .. } | Outcome::Failed { .. })
                        if c.a.archive().section(&c.out(&l.name, ERROR_FILE)).is_some() =>
                    {
                        b.erred = c.out(&l.name, ERROR_FILE);
                        rd.stop = Some(Rc::new(b));
                    }
                    Ok(Outcome::Passed { .. } | Outcome::Failed { .. }) => {
                        let origin = Rc::new(via_origin(l, &c.id, &c.product(l)));
                        rd.value = Some((r.products[&key(l)].new)(origin.view.clone()));
                        rd.origin = Some(origin);
                    }
                    Ok(Outcome::Stopped { converter }) => {
                        b.failed = converter.as_str().to_owned();
                        rd.stop = Some(Rc::new(b));
                    }
                    _ => rd.stop = Some(Rc::new(b)),
                }
            }
        }
        let rd = Rc::new(rd);
        self.reads.borrow_mut().insert(key(l), rd.clone());
        rd
    }

    /// A converter's run on the input, run once. An update's staging shares
    /// the normal staging's run of a converter with no file converter
    /// before it, whose input both stage alike. A file converter's Run
    /// returns its product's files, made by the jenny pipeline it calls
    /// with [`T::calls`], which records each call: one that returns files
    /// with no call recorded fails the case, and so do files jenny refuses,
    /// and a product an archive can't hold. Go: inputState.runConverter.
    pub(crate) fn run_converter(
        &self,
        r: &Runner,
        c: &AnInput,
        l: &Arc<RegisteredConverter>,
        input: &Rc<dyn Any>,
    ) -> Rc<RefCell<ConverterRun>> {
        if let Some(normal) = &self.normal
            && self.plan.file_converters_on_path(l.input).0.is_none()
        {
            return run_converter_in(normal, r.update, r, c, l, input);
        }
        run_converter_in(&self.runs, self.update, r, c, l, input)
    }
}

/// Runs a converter on the input into `runs`, once, for a staging that
/// stages as an update does when `update` is set.
fn run_converter_in(
    runs: &ConverterRuns,
    update: bool,
    r: &Runner,
    c: &AnInput,
    l: &Arc<RegisteredConverter>,
    input: &Rc<dyn Any>,
) -> Rc<RefCell<ConverterRun>> {
    if let Some(lr) = runs.borrow().get(&key(l)) {
        return lr.clone();
    }
    let lr = Rc::new(RefCell::new(ConverterRun::default()));
    runs.borrow_mut().insert(key(l), lr.clone());
    let hook = observing().converter.clone();
    if let Some(hook) = hook {
        hook(r, c, update, l);
    }
    // The owner's run checks the flaws the converter reads against its
    // registrations, which needn't be this package's.
    let t = Rc::new(c.new_t(r, &l.name, true, l.owned));
    if !l.file {
        let run = l.run.clone().expect("a converter's run");
        let mut value = None;
        let out = run_t(&t, |t, o| match run(t, &**input) {
            Ok(v) => value = Some(v),
            Err(e) => o.err = Some(e.into()),
        });
        c.add_converter_cleanups(&t);
        let mut lr_ = lr.borrow_mut();
        lr_.value = value;
        lr_.out = Rc::new(out);
        drop(lr_);
        return lr;
    }
    let files_of = l.files.clone().expect("a file converter's run");
    let mut files = None;
    let out = run_t(&t, |t, o| match files_of(t, &**input) {
        Ok(fs) => files = Some(fs),
        Err(e) => o.err = Some(e.into()),
    });
    c.add_converter_cleanups(&t);
    let mut lr_ = lr.borrow_mut();
    let none = out.none();
    lr_.out = Rc::new(out);
    if none {
        drop(lr_);
        return lr;
    }
    if t.st().calls == 0 {
        lr_.problems.add(
            NoteKind::Fault,
            format!(
                "{}'s Run returned its product, and recorded no call of the jenny pipeline that makes it.",
                l.name
            ),
            Closing::new(
                format!(
                    "Fix {}'s Run: call the pipeline with GenerateWith(t.Calls, in), so the case records each call it makes.",
                    l.name
                ),
                nothing(),
            ),
        );
    }
    let mut made = jenny::new_fs();
    if let Err(err) = made.add(&files.expect("a file converter's files").0) {
        lr_.problems.add(
            NoteKind::Fault,
            format!(
                "{}'s Run returned files that jenny refuses:\n  {}",
                l.name,
                indent(&err.to_string(), "  ")
            ),
            Closing::new(format!("Fix {}'s jenny pipeline.", l.name), nothing()),
        );
        drop(lr_);
        return lr;
    }
    let (product, problems) = product_of(l, &c.id, &made);
    lr_.product = product;
    lr_.problems.append(&problems);
    if lr_.problems.is_empty() {
        let origin = Rc::new(via_origin(l, &c.id, &lr_.product));
        lr_.value = Some((r.products[&key(l)].new)(origin.view.clone()));
        lr_.origin = Some(origin);
    }
    drop(lr_);
    lr
}

/// A file converter's product, by path in its view, from what its jenny
/// made for the input `input`, and the problems that keep it from being
/// one.
fn product_of(
    l: &RegisteredConverter,
    input: &InputId,
    made: &jenny::FS,
) -> (BTreeMap<String, Vec<u8>>, Notes) {
    let mut files = BTreeMap::new();
    let mut problems = Notes::default();
    for f in made.as_files() {
        let Some(data) = jenny::bytes_of(&f) else {
            // Go names the file's dynamic type, %T; a jenny::File that
            // isn't bytes is a tree.
            problems.add(
                NoteKind::Fault,
                format!(
                    "{} made {}, which its FS gave as a jenny::Tree, not as rendered bytes.",
                    l.name,
                    f.path()
                ),
                Closing::advice(
                    "An FS renders each file it adds, so this is a bug in hypercase or jenny: report it to hypercase.",
                ),
            );
            continue;
        };
        files.insert(f.path().to_owned(), data.to_vec());
    }
    let at = |p: &str| input.via(&test_id(&l.name), p).to_string();
    let mut paths = Vec::new();
    for p in files.keys() {
        if let Err(err) = holds_name(&at(p)) {
            problems.add(
                NoteKind::Fault,
                format!("{} can't be held in an archive: {}.", quote(&at(p)), err),
                Closing::new(
                    format!("Fix {}'s jenny so the file's name can be held.", l.name),
                    nothing(),
                ),
            );
            continue;
        }
        paths.push(p.clone());
    }
    for p in archive::check_via(input, &test_id(&l.name), &paths) {
        problems.add(
            NoteKind::Fault,
            format!("{p}."),
            Closing::new(
                format!(
                    "Fix {}'s jenny: what it makes is its product's input view, with the trees as its top-level directories.",
                    l.name
                ),
                nothing(),
            ),
        );
    }
    for p in &paths {
        let hit = l.declared_product(p);
        match hit.len() {
            0 => problems.add(
                NoteKind::Fault,
                format!("{} is not declared.", at(p)),
                Closing::new(
                    format!(
                        "Declare it in {}'s Product, with a description, or fix {}'s jenny.",
                        l.name, l.name
                    ),
                    nothing(),
                ),
            ),
            1 => {}
            _ => problems.add(
                NoteKind::Fault,
                format!(
                    "{} matches two of {}'s product declarations, {} and {}.",
                    at(p),
                    l.name,
                    hit[0],
                    hit[1]
                ),
                Closing::new(
                    "Change the patterns so that one declaration matches each file.",
                    nothing(),
                ),
            ),
        }
        if let Err(err) = holds(&files[p]) {
            problems.add(
                NoteKind::Fault,
                format!("{} can't be held in an archive: {}.", at(p), err),
                Closing::new(
                    format!("Fix {}'s jenny so the file can be held.", l.name),
                    nothing(),
                ),
            );
        }
    }
    (files, problems)
}

/// The claims that the update writes nothing for the case.
pub(crate) fn nothing() -> Claims {
    Claims {
        nothing: true,
        ..Claims::default()
    }
}

impl CorpusPlan {
    /// The last file converter on the path to `typ`, and the last there
    /// that the package doesn't own. Go: fileConvertersOnPath.
    pub(crate) fn file_converters_on_path(
        &self,
        mut typ: Ty,
    ) -> (
        Option<Arc<RegisteredConverter>>,
        Option<Arc<RegisteredConverter>>,
    ) {
        let (mut last, mut unowned) = (None, None);
        while typ != self.root.go_type {
            let l = &self.producer[&typ];
            if l.file && last.is_none() {
                last = Some(l.clone());
            }
            if l.file && !l.owned && unowned.is_none() {
                unowned = Some(l.clone());
            }
            typ = l.input;
        }
        (last, unowned)
    }

    /// The last file converter on the path to `typ` that an update of fate
    /// `f` reaches: before the converter where converting stops, if it
    /// stops.
    pub(crate) fn reran(&self, mut typ: Ty, f: &UpdateFate) -> Option<Arc<RegisteredConverter>> {
        let mut reached = f.stop().is_none();
        while typ != self.root.go_type {
            let l = &self.producer[&typ];
            reached = reached || f.stop().is_some_and(|b| Arc::ptr_eq(l, &b.converter));
            if reached && l.file {
                return Some(l.clone());
            }
            typ = l.input;
        }
        None
    }
}

/// What the update does with a case: converting stops before it, its probe
/// says the input isn't for it, its probe has a fault there, or it runs. Go:
/// updateFate, a struct of a stoppage and flags, whose words fateWords
/// refuses, by panicking, for a fate whose fields no one kind gives; here
/// each kind is a variant, so no fate combines two.
#[derive(Clone, Default)]
pub(crate) enum UpdateFate {
    /// The update runs the case.
    #[default]
    Runs,
    /// Converting stops before the case, where a converter on its path
    /// failed, or, for a broken stoppage, where a problem of a file
    /// converter's case keeps the update from writing it. Go: stop,
    /// compared by identity.
    Stopped(Rc<Stoppage>),
    /// The probe says the input isn't for the test, for this reason. Go:
    /// skip.
    Skipped(String),
    /// The probe has a fault there: `panicked` when the fault is its panic,
    /// which the update writes. Go: fault and panicked.
    Fault { fault: String, panicked: bool },
}

impl UpdateFate {
    /// Whether the update runs the case.
    pub(crate) fn runs(&self) -> bool {
        matches!(self, UpdateFate::Runs)
    }

    /// Where converting stops before the case, if it does. Go: stop.
    pub(crate) fn stop(&self) -> Option<&Rc<Stoppage>> {
        match self {
            UpdateFate::Stopped(b) => Some(b),
            _ => None,
        }
    }

    /// The probe's reason for saying the input isn't for the test, or "".
    /// Go: skip.
    pub(crate) fn skip(&self) -> &str {
        match self {
            UpdateFate::Skipped(why) => why,
            _ => "",
        }
    }

    /// The probe's fault, or "". Go: fault.
    pub(crate) fn fault(&self) -> &str {
        match self {
            UpdateFate::Fault { fault, .. } => fault,
            _ => "",
        }
    }

    /// Whether the fault is the probe's panic. Go: panicked.
    pub(crate) fn panicked(&self) -> bool {
        matches!(self, UpdateFate::Fault { panicked: true, .. })
    }

    /// Whether two fates are one as a closing tells them: Go's same, which
    /// compares two stoppages by the converter that failed, and the rest by
    /// the probe's reason and fault, not by whether the fault is a panic.
    pub(crate) fn same(&self, g: &UpdateFate) -> bool {
        match (self.stop(), g.stop()) {
            (None, None) => self.skip() == g.skip() && self.fault() == g.fault(),
            (Some(f), Some(g)) => !f.broken && !g.broken && f.failed == g.failed,
            _ => false,
        }
    }
}

/// A probe's panic, as a fate's fault.
pub(crate) fn probe_panics(test: &Test, v: &str) -> String {
    format!("{}'s probe panics: {v}", test.name)
}

/// What is wrong with a probe's reason for saying the input isn't for it, or
/// "" for a reason an outcome holds.
pub(crate) fn probe_fault(test: &Test, why: &str) -> String {
    if why.trim().is_empty() {
        return format!(
            "{}'s probe says the input isn't for it, and gives no reason",
            test.name
        );
    }
    if let Err(err) = archive::Detail::parse(why) {
        return format!(
            "{}'s probe says the input isn't for it, with a reason an outcome can't hold: {}",
            test.name, err
        );
    }
    String::new()
}
