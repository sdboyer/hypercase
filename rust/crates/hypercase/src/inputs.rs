// Ported from github.com/sdboyer/hypercase/inputs.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use jenny::fs::{Fs, valid_path};
use jenny::quote::quote;

use crate::archive::{IN, InputId, View, parse_member};
use crate::closing::{Closing, NoteKind, Notes};
use crate::decl::{Inputs, Output, Range};
use crate::harness::NodeRun;
use crate::internal::revmap;
use crate::perturbations::PlannedVariant;
use crate::register::refuse;
use crate::run::{
    AnInput, Called, ERROR_FILE, FAILURE_FILE, Hooks, OUTCOME_FILE, Runner, and_list, call,
};
use crate::stages::{MorphismRun, nothing};
use crate::suite::{RegisteredMorphism, Test};

/// What an output declaration's Inputs states. Go: statement, whose
/// statesOther, a value of decl.Inputs' kind that is none of its
/// constants, has no counterpart: decl::Inputs has no other value, and
/// none of a nil function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Statement {
    /// No Inputs: Go's nil, and a nil InputsFunc.
    None,
    Func,
    All,
    Positions,
}

/// What an Inputs states, told by its value alone.
pub(crate) fn stated(i: Option<&Inputs>) -> Statement {
    match i {
        None => Statement::None,
        Some(Inputs::Func(_)) => Statement::Func,
        Some(Inputs::All) => Statement::All,
        Some(Inputs::FromPositions) => Statement::Positions,
    }
}

/// Refuses the Inputs of a test's output declarations that break a rule
/// of their own, as the test is registered.
pub(crate) fn check_inputs(kind: &str, name: &str, outputs: &[Output]) {
    for o in outputs {
        let matches = jenny::fs::r#match(&o.pattern, ERROR_FILE).unwrap_or(false);
        match stated(o.inputs.as_ref()) {
            Statement::Positions => {
                if o.pattern != ERROR_FILE {
                    refuse(&format!(
                        "the {kind} {name} declares the output {} with Inputs: decl.FromPositions, which only a declaration whose pattern is {ERROR_FILE} states: Positions finds where an error points, and only {ERROR_FILE} holds one. Give it a decl.InputsFunc or decl.AllInputs.",
                        quote(&o.pattern)
                    ));
                }
            }
            Statement::Func => {
                if o.pattern == ERROR_FILE {
                    refuse(&format!(
                        "the {kind} {name} declares the output {ERROR_FILE} with a decl.InputsFunc. Its ranges come from where the error points, through the project's Positions, or from the whole input view: state decl.FromPositions or decl.AllInputs."
                    ));
                } else if matches {
                    refuse(&format!(
                        "the {kind} {name} declares the output {} with a decl.InputsFunc, and the pattern matches {ERROR_FILE}, whose ranges come from the project's Positions or the whole input view, never from a function. State decl.AllInputs, or change the pattern so it doesn't match {ERROR_FILE} and declare {ERROR_FILE} on its own, with decl.FromPositions or decl.AllInputs.",
                        quote(&o.pattern)
                    ));
                }
            }
            Statement::None | Statement::All => {}
        }
    }
}

/// Refuses the Inputs of a file morphism's product declarations that break
/// a rule of their own.
pub(crate) fn check_product_inputs(l: &RegisteredMorphism) {
    for o in &l.product {
        if stated(o.inputs.as_ref()) == Statement::Positions {
            refuse(&format!(
                "the morphism {} declares the product file {} with Inputs: decl.FromPositions, and Positions finds where an error points, which a product file never holds. Give it a decl.InputsFunc or decl.AllInputs.",
                l.name,
                quote(&o.pattern)
            ));
        }
    }
}

impl Runner {
    /// Fails the run on output declarations that state no Inputs, and on
    /// FromPositions where the project has no Positions. A used morphism's
    /// declarations are checked here, as no package that owns it may be
    /// run. Go: checkStatements.
    pub(crate) fn check_statements(&self, t: &mut NodeRun<'_>) {
        let mut positioned = Vec::new();
        let mut check = |t: &mut NodeRun<'_>, kind: &str, name: &str, outputs: &[Output]| {
            for o in outputs {
                let matches = jenny::fs::r#match(&o.pattern, ERROR_FILE).unwrap_or(false);
                match stated(o.inputs.as_ref()) {
                    Statement::Positions => {
                        positioned.push(format!("the {kind} {name}'s {}", o.pattern));
                    }
                    Statement::None => {
                        if o.pattern == ERROR_FILE {
                            t.error(format_args!(
                                "the {kind} {name} declares the output {} with no Inputs.\nState where its files come from: decl.FromPositions, which takes its ranges from where the error points, through the project's Positions, or decl.AllInputs.",
                                o.pattern
                            ));
                        } else if matches {
                            t.error(format_args!(
                                "the {kind} {name} declares the output {} with no Inputs, and the pattern matches {ERROR_FILE}.\nState decl.AllInputs, or change the pattern so it doesn't match {ERROR_FILE} and declare {ERROR_FILE} on its own, with decl.FromPositions or decl.AllInputs, and the rest with a decl.InputsFunc or decl.AllInputs.",
                                o.pattern
                            ));
                        } else {
                            t.error(format_args!(
                                "the {kind} {name} declares the output {} with no Inputs.\nState where its files come from: a decl.InputsFunc, which maps each file to the lines of the input view it comes from, or decl.AllInputs.",
                                o.pattern
                            ));
                        }
                    }
                    Statement::Func | Statement::All => {}
                }
            }
        };
        for l in &self.morphisms {
            if !l.owned {
                check(t, "morphism", &l.name, &l.outputs);
            }
            for o in &l.product {
                if stated(o.inputs.as_ref()) == Statement::None {
                    t.error(format_args!(
                        "the morphism {} declares the product file {} with no Inputs.\nState where its files come from: a decl.InputsFunc, which maps each file to the lines of the morphism's input view it comes from, or decl.AllInputs.",
                        l.name, o.pattern
                    ));
                }
            }
        }
        for c in &self.tests {
            check(t, c.kind(), &c.name, &c.outputs);
        }
        if self.hooks.positions.is_none() && !positioned.is_empty() {
            let states = if positioned.len() > 1 {
                "state"
            } else {
                "states"
            };
            t.error(format_args!(
                "the project has no Positions, and {} {states} decl.FromPositions, which takes error.txt's ranges from it.\nGive the decl.Project its Positions, which finds where an error points, or state decl.AllInputs in place of decl.FromPositions.",
                and_list(&positioned)
            ));
        }
    }
}

/// Where the files of a hypercase's input view are committed: each in the
/// sections of `files`, less those the input lays over its base, in those
/// of `over`. Go: origin.
pub(crate) struct Origin {
    pub(crate) view: View,
    /// The input whose sections commit the view's files but a variant's
    /// own: the base, under its in/, or, past a file morphism, the input
    /// whose `via/<morphism>/<lang>/` commits the product, `morphism`
    /// naming the morphism.
    pub(crate) files: InputId,
    pub(crate) morphism: Option<String>,
    /// The variant whose own in/ sections commit its own files, and `own`
    /// the paths of those files.
    pub(crate) over: InputId,
    pub(crate) own: HashSet<String>,
}

impl Origin {
    /// The section that commits the view's file `p`, as a range of an
    /// inputs file names it, as [`revmap::written`] writes it: without the
    /// language of a perturbation's variant or of a morphism's hypercase.
    pub(crate) fn section(&self, p: &str) -> String {
        if self.own.contains(p) {
            return revmap::written(&self.over.r#in(p));
        }
        match &self.morphism {
            Some(l) => revmap::product(&self.files, l, p),
            None => revmap::written(&self.files.r#in(p)),
        }
    }
}

/// A base's origin: every file in its in/.
pub(crate) fn base_origin(view: View) -> Origin {
    Origin {
        view,
        files: InputId::BASE,
        morphism: None,
        over: InputId::BASE,
        own: HashSet::new(),
    }
}

/// The origin of the view of the variant `input`, laid over the base: its
/// own files are the paths of `overlay`. A hand-written variant's are its
/// in/ sections' paths, a file of the base's bytes among them, and so are
/// a perturbation's whose inputs a normal run reads. Go: overlayOrigin.
pub(crate) fn overlay_origin(
    view: View,
    input: &InputId,
    overlay: &BTreeMap<String, Vec<u8>>,
) -> Origin {
    Origin {
        view,
        files: InputId::BASE,
        morphism: None,
        over: input.clone(),
        own: overlay.keys().cloned().collect(),
    }
}

/// The origin of the view a perturbation makes, which an update stages its
/// variant on, as do the normal runs of a variant whose archive commits
/// none of its inputs: its own files are those the sections that record it
/// commit, the paths whose bytes differ from the base's or that the base
/// lacks. A file the perturbation makes with the base's bytes is the
/// base's. Go: madeOrigin.
pub(crate) fn made_origin(v: &PlannedVariant) -> Origin {
    let own = v
        .sections
        .iter()
        .filter_map(|s| parse_member(&s.name).ok())
        .filter(|m| m.top() == IN)
        .map(|m| m.path().to_owned())
        .collect();
    Origin {
        view: View::new(v.made.clone()),
        files: InputId::BASE,
        morphism: None,
        over: v.id.clone(),
        own,
    }
}

/// A file morphism's product's origin, in the input `input`: every file
/// is under its via/. Go: viaOrigin.
pub(crate) fn via_origin(
    l: &RegisteredMorphism,
    input: &InputId,
    product: &BTreeMap<String, Vec<u8>>,
) -> Origin {
    Origin {
        view: View::new(product.clone()),
        files: input.clone(),
        morphism: Some(l.name.clone()),
        over: InputId::BASE,
        own: HashSet::new(),
    }
}

/// What is wrong with a range of a hypercase's input view. Go: rangeFault, whose
/// rangeNegative has no counterpart: a decl::Range's lines are unsigned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RangeFault {
    /// No fault: the view holds the lines.
    Held,
    /// The range names no file.
    NoPath,
    /// Its path isn't a valid slash path.
    Invalid,
    /// Its path is a directory of the view.
    Dir,
    /// The view has no file at its path.
    Absent,
    /// One of Start and End is 0, and not both.
    Half,
    /// End is before Start.
    Backward,
    /// End is past the file's last line.
    Past,
}

impl RangeFault {
    /// What the fault says of the range `r`, of a file of `lines` lines.
    pub(crate) fn says(self, r: &Range, lines: usize) -> String {
        match self {
            RangeFault::NoPath => "it names no file: its Path is empty".to_owned(),
            RangeFault::Invalid => format!(
                "its Path, {}, is no valid slash path of a view: one that is unrooted, with no empty, . or .. element",
                quote(&r.path)
            ),
            RangeFault::Dir => format!(
                "{} is a directory of the input view the hypercase ran on, not a file",
                r.path
            ),
            RangeFault::Absent => {
                format!("the input view the hypercase ran on has no file {}", r.path)
            }
            RangeFault::Half => format!(
                "its Start is {} and its End {}: Start and End both 0 is the whole file, and lines count from 1",
                r.start, r.end
            ),
            RangeFault::Backward => {
                format!("its End, {}, is before its Start, {}", r.end, r.start)
            }
            RangeFault::Past => format!(
                "its End, {}, is past the last line of {}, which has {}",
                r.end,
                r.path,
                line_words(lines)
            ),
            RangeFault::Held => panic!("hypercase: no words for the range fault 0"),
        }
    }
}

fn line_words(n: usize) -> String {
    match n {
        0 => "none".to_owned(),
        1 => "1 line".to_owned(),
        _ => format!("{n} lines"),
    }
}

impl Origin {
    /// The section and lines a range of the view names, or its fault, and
    /// the number of lines of the file it names.
    pub(crate) fn check(&self, r: &Range) -> (revmap::Range, RangeFault, usize) {
        let none = || revmap::Range {
            section: Vec::new(),
            start: 0,
            end: 0,
        };
        if r.path.is_empty() {
            return (none(), RangeFault::NoPath, 0);
        }
        if !valid_path(&r.path) {
            return (none(), RangeFault::Invalid, 0);
        }
        match self.view.stat(&r.path) {
            Err(_) => return (none(), RangeFault::Absent, 0),
            Ok(info) if info.is_dir() => return (none(), RangeFault::Dir, 0),
            Ok(_) => {}
        }
        let data = self.view.read_file(&r.path).unwrap_or_else(|err| {
            panic!(
                "hypercase: an input view states the file {}, and can't read it: {}",
                r.path, err
            )
        });
        let n = line_count(&data);
        if r.start == 0 && r.end == 0 {
        } else if r.start == 0 || r.end == 0 {
            return (none(), RangeFault::Half, n);
        } else if r.end < r.start {
            return (none(), RangeFault::Backward, n);
        } else if r.end > n {
            return (none(), RangeFault::Past, n);
        }
        (
            revmap::Range {
                section: self.section(&r.path).into_bytes(),
                start: r.start,
                end: r.end,
            },
            RangeFault::Held,
            n,
        )
    }
}

/// A file's lines: those that end with a newline, and a last one that
/// doesn't.
pub(crate) fn line_count(data: &[u8]) -> usize {
    let mut n = data.iter().filter(|&&b| b == b'\n').count();
    if data.last().is_some_and(|&b| b != b'\n') {
        n += 1;
    }
    n
}

/// A file a hypercase's inputs file maps: its path under out/<test>/<lang>/, or
/// in a file morphism's product, its section, and its declaration.
struct Mapped<'a> {
    rel: String,
    section: String,
    product: bool,
    decl: &'a Output,
}

impl Runner {
    /// A hypercase's inputs file, which maps each file of the hypercase but its
    /// outcome and its failure to the lines
    /// of its input view it comes from: the file's data, whether it has
    /// one, and whether a fault of the hypercase's Inputs or the project's
    /// Positions keeps it from having one. A hypercase with a file no one judged,
    /// or a declaration that states no Inputs, has none, with no fault. Go:
    /// mapInputs.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn map_inputs(
        &self,
        hooks: &Hooks,
        ns: &mut Notes,
        c: &AnInput,
        test: &Test,
        from: &Origin,
        files: &BTreeMap<String, Vec<u8>>,
        unjudged: &BTreeSet<String>,
        out: &Called,
        lr: Option<&MorphismRun>,
    ) -> (Vec<u8>, bool, bool) {
        if !unjudged.is_empty() || lr.is_some_and(|lr| !lr.problems.is_empty()) {
            return (Vec::new(), false, false);
        }
        let mut each = Vec::new();
        for p in files.keys() {
            if p == OUTCOME_FILE || p == FAILURE_FILE {
                continue;
            }
            each.push(Mapped {
                rel: p.clone(),
                section: c.out(&test.name, p),
                product: false,
                decl: declaration(&test.outputs, p),
            });
        }
        if let Some(lr) = lr {
            let l = test.morphism.as_ref().expect("a morphism's test");
            for p in lr.product.keys() {
                each.push(Mapped {
                    rel: p.clone(),
                    section: c.via(l, p),
                    product: true,
                    decl: declaration(&l.product, p),
                });
            }
        }
        for f in &each {
            match stated(f.decl.inputs.as_ref()) {
                Statement::None => return (Vec::new(), false, false),
                Statement::Positions if hooks.positions.is_none() => {
                    return (Vec::new(), false, false);
                }
                _ => {}
            }
        }
        let mut fault = false;
        let mut made = Vec::new();
        for f in &each {
            let mut m = revmap::File {
                path: f.rel.clone().into_bytes(),
                all: false,
                ranges: Vec::new(),
            };
            if f.product {
                let l = test.morphism.as_ref().expect("a morphism's test");
                m.path = revmap::product(&InputId::BASE, &l.name, &f.rel).into_bytes();
            }
            let mut ranges = Vec::new();
            let mut says = format!("The Inputs of {}'s output {}", test.name, f.decl.pattern);
            if f.product {
                says = format!(
                    "The Inputs of {}'s product file {}",
                    test.name, f.decl.pattern
                );
            }
            let mut fix = Closing::new(format!("Fix {}'s Inputs.", f.decl.pattern), nothing());
            match &f.decl.inputs {
                Some(Inputs::All) => m.all = true,
                Some(Inputs::FromPositions) => {
                    if !out.panicked {
                        says = format!("The project's Positions, on {}'s error,", test.name);
                        fix = Closing::new("Fix Positions.", nothing());
                        let positions = hooks.positions.as_ref().expect("the project's Positions");
                        let err = out.err.as_ref().expect("the error error.txt holds");
                        let p = call(|_| ranges = positions(&from.view, &**err));
                        if p.panicked {
                            ns.add(
                                NoteKind::Fault,
                                format!(
                                    "The project's Positions panicked on {}'s error: {}",
                                    test.name, p.panic_value
                                ),
                                fix,
                            );
                            fault = true;
                            continue;
                        }
                    }
                }
                Some(Inputs::Func(func)) => {
                    let mut got = Ok(Vec::new());
                    let p = call(|_| got = func(&from.view, &f.rel));
                    if p.panicked {
                        ns.add(
                            NoteKind::Fault,
                            format!("{says} panicked on {}: {}", f.section, p.panic_value),
                            fix,
                        );
                        fault = true;
                        continue;
                    }
                    match got {
                        Ok(rs) => ranges = rs,
                        Err(err) => {
                            ns.add(
                                NoteKind::Fault,
                                format!("{says} failed on {}: {err}", f.section),
                                fix,
                            );
                            fault = true;
                            continue;
                        }
                    }
                }
                None => {}
            }
            for rg in &ranges {
                let (got, bad, lines) = from.check(rg);
                if bad != RangeFault::Held {
                    ns.add(
                        NoteKind::Fault,
                        format!(
                            "{says} gave {} the range {}, and {}.",
                            f.section,
                            range_literal(rg),
                            bad.says(rg, lines)
                        ),
                        fix.clone(),
                    );
                    fault = true;
                    continue;
                }
                m.ranges.push(got);
            }
            made.push(m);
        }
        if fault {
            return (Vec::new(), false, true);
        }
        (revmap::format(&made), true, false)
    }
}

/// The declaration that matches a judged file, which has one.
fn declaration<'a>(outputs: &'a [Output], p: &str) -> &'a Output {
    outputs
        .iter()
        .find(|o| jenny::fs::r#match(&o.pattern, p).unwrap_or(false))
        .unwrap_or_else(|| panic!("hypercase: no declaration matches the judged file {p}"))
}

/// A range, as Go's literal of it reads.
fn range_literal(r: &Range) -> String {
    format!(
        "decl.Range{{Path: {}, Start: {}, End: {}}}",
        quote(&r.path),
        r.start,
        r.end
    )
}

#[cfg(test)]
mod inputs_test;
#[cfg(test)]
mod origin_test;
