// Ported from github.com/sdboyer/hypercase/fixtures_hypotheses_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 12's declarations: hypotheses over [`Cells`], a small sheet whose
//! cells are the files of its c/ tree, each a number or a formula that
//! refers to other cells: c/A1 with the text =B1*2 refers to B1. parse
//! reads the cells, resolve refuses a sheet with a cycle or a reference to
//! a missing cell, evaluate prints the cells of a sheet resolve accepts,
//! and format prints the formulas. looped makes a variant whose first
//! formula refers to its own cell. Each break is a registration whose code
//! differs, as a change to the code under test would.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{
    CorpusType, CorpusView, Inputs, Output, Perturbation, Project, Property, Type, UpdateVar,
};
use hypercase::{
    Hypothesis, Item, Morphism, Polarity, Predicate, Prediction, RawSuite, Registration, Suite,
    root_package, r#use,
};
use jenny::Files;
use jenny::fs::Fs;

use super::morphisms::grid_type;
use super::outcomes::steered_check;
use super::{FIXTURE_UPDATE, Registered, with_name};
use crate::{own, register};

/// The corpus type of testdata/cells/. Go: Cells.
pub struct Cells(CorpusView);

impl CorpusType for Cells {
    fn from_view(view: CorpusView) -> Cells {
        Cells(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// A parsed sheet: each cell's text, and the cells each formula refers to.
/// Go: hypParsed, by pointer.
#[derive(Clone, Default)]
pub struct HypParsed {
    cells: BTreeMap<String, String>,
    refs: BTreeMap<String, Vec<String>>,
}

/// A sheet resolve accepted. Go: hypResolved.
pub struct HypResolved(HypParsed);

/// An error of the sheet's, with its code. Go: hypError.
#[derive(Debug)]
pub struct HypError {
    code: String,
    msg: String,
}

impl fmt::Display for HypError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for HypError {}

fn hyp_error(code: &str, msg: String) -> HypError {
    HypError {
        code: code.to_owned(),
        msg,
    }
}

/// What [`std::any::type_name`] names Cells and the stages, as the Rust
/// run's messages and registries' paths name them, where Go's messages
/// name them `hypercase_test.Cells` and `*hypercase_test.hypParsed`, and
/// its registries' paths `github.com/sdboyer/hypercase_test.Cells` and
/// `*github.com/sdboyer/hypercase_test.hypParsed`. The rewrite table has
/// these, and a test checks they are type_name's.
pub const CELLS_TYPE: &str = "hypercase_selftest::fixtures::hypotheses::Cells";
pub const HYP_PARSED_TYPE: &str = "hypercase_selftest::fixtures::hypotheses::HypParsed";
pub const HYP_RESOLVED_TYPE: &str = "hypercase_selftest::fixtures::hypotheses::HypResolved";
pub const HYP_ERROR_TYPE: &str = "hypercase_selftest::fixtures::hypotheses::HypError";

/// How a registry spells Cells and the stages: each type's last module and
/// its name, where Go's spell them `hypercase_test.Cells`,
/// `*hypercase_test.hypParsed` and `*hypercase_test.hypResolved`. The
/// rewrite table has these, and the self-tests check them, as each run
/// compares the registry it is given with what it registers.
pub const CELLS_SPELLING: &str = "hypotheses::Cells";
pub const HYP_PARSED_SPELLING: &str = "hypotheses::HypParsed";
pub const HYP_RESOLVED_SPELLING: &str = "hypotheses::HypResolved";

/// The project of step 12's fixtures: its update variable, and Codes,
/// which gives a [`HypError`]'s code. Go: hypProject.
pub fn hyp_project() -> Project {
    Project {
        update_var: UpdateVar::new(FIXTURE_UPDATE),
        render_error: None,
        codes: Some(Arc::new(|err| match err.downcast_ref::<HypError>() {
            Some(e) => vec![e.code.clone()],
            None => Vec::new(),
        })),
        positions: None,
        issue_links: Vec::new(),
    }
}

/// Go: hypCircular.
pub fn hyp_circular() -> Property {
    Property {
        name: Name::new("circular"),
        description: "Some cell refers back to itself, directly or through other cells.".to_owned(),
    }
}

/// The changes to the code under test a registration makes. Go:
/// hypBreaks.
#[derive(Clone, Copy, Default)]
pub struct HypBreaks {
    /// resolve accepts a sheet with a cycle.
    pub accept_cycles: bool,
    /// parse reads a reference that a * follows as a number, so it refers
    /// to nothing.
    pub drop_products: bool,
    /// format's probe says no to a sheet whose first formula refers only
    /// to its own cell.
    pub skip_self_ref: bool,
    /// The predicate fails on a sheet with a cycle.
    pub predicate_errs: bool,
}

/// Each match of the pattern `[A-Z][0-9]+\*?` in `s`, leftmost first, none
/// overlapping another. Go: hypRef.FindAllString.
fn hyp_refs(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_uppercase() {
            let mut end = i + 1;
            while end < b.len() && b[end].is_ascii_digit() {
                end += 1;
            }
            if end > i + 1 {
                if end < b.len() && b[end] == b'*' {
                    end += 1;
                }
                out.push(&s[i..end]);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The names of the files of the input view's c/ tree, in order.
fn cell_names(input: &View) -> Result<Vec<String>, jenny::Error> {
    Ok(input
        .read_dir("c")?
        .iter()
        .map(|e| e.name().to_owned())
        .collect())
}

/// Go: hypParse.
pub fn hyp_parse(b: HypBreaks) -> Morphism<Cells, HypParsed> {
    Morphism {
        name: Name::new("parse"),
        description: "Reads each cell of the sheet, and the cells each formula refers to."
            .to_owned(),
        outputs: vec![Output {
            pattern: "error.txt".to_owned(),
            description: "Why some cell can't be read.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        run: Arc::new(move |t, input: &Cells| {
            let mut p = HypParsed::default();
            for name in cell_names(input.view())? {
                let data = input.view().read_file(&format!("c/{name}"))?;
                let text = String::from_utf8_lossy(&data).trim().to_owned();
                if text.starts_with('-') {
                    // The bug a known gap marks: a negative number is
                    // valid.
                    let err = hyp_error("P101", format!("{name}: unexpected \"-\""));
                    t.error(format!("can't read the sheet: {err}"));
                    return Err(err.into());
                }
                if let Some(f) = text.strip_prefix('=') {
                    for r in hyp_refs(f) {
                        if b.drop_products && r.ends_with('*') {
                            continue;
                        }
                        p.refs
                            .entry(name.clone())
                            .or_default()
                            .push(r.trim_end_matches('*').to_owned());
                    }
                }
                p.cells.insert(name, text);
            }
            Ok(p)
        }),
    }
}

/// Go: hypResolve.
pub fn hyp_resolve(b: HypBreaks) -> Morphism<HypParsed, HypResolved> {
    Morphism {
        name: Name::new("resolve"),
        description: "Refuses a sheet with a cycle, or with a reference to a missing cell."
            .to_owned(),
        outputs: vec![Output {
            pattern: "error.txt".to_owned(),
            description: "Why the sheet's references can't be resolved.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        run: Arc::new(move |_, p: &HypParsed| {
            if !b.accept_cycles && hyp_cycle(p) {
                return Err(hyp_error("S201", "a cell refers back to itself".to_owned()).into());
            }
            for (c, rs) in &p.refs {
                for r in rs {
                    if !p.cells.contains_key(r) {
                        return Err(hyp_error(
                            "S202",
                            format!("{c} refers to {r}, which the sheet lacks"),
                        )
                        .into());
                    }
                }
            }
            Ok(HypResolved(p.clone()))
        }),
    }
}

/// Whether some cell refers back to itself, directly or through other
/// cells. A reference to a missing cell leads nowhere. Go: hypCycle.
fn hyp_cycle(p: &HypParsed) -> bool {
    fn visit<'a>(
        p: &'a HypParsed,
        c: &'a str,
        visiting: &mut BTreeSet<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> bool {
        if visiting.contains(c) {
            return true;
        }
        if done.contains(c) {
            return false;
        }
        visiting.insert(c);
        for r in p.refs.get(c).into_iter().flatten() {
            if p.cells.contains_key(r) && visit(p, r, visiting, done) {
                return true;
            }
        }
        visiting.remove(c);
        done.insert(c);
        false
    }
    let (mut visiting, mut done) = (BTreeSet::new(), BTreeSet::new());
    p.cells
        .keys()
        .any(|c| visit(p, c, &mut visiting, &mut done))
}

/// Go: hypEvaluate.
pub fn hyp_evaluate() -> Suite<HypResolved> {
    Suite {
        name: Name::new("evaluate"),
        description: "Prints each cell of a resolved sheet.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "values.txt".to_owned(),
            description: "Each cell and its text, one per line.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        run: Arc::new(|t, r: &HypResolved| {
            let mut out = String::new();
            for (c, text) in &r.0.cells {
                out.push_str(&format!("{c} {text}\n"));
            }
            t.write_file("values.txt", out);
        }),
        classifier: None,
    }
}

/// The sheet's formula cells, in cell order. Go: hypFormulas.
fn hyp_formulas(p: &HypParsed) -> Vec<&str> {
    p.cells
        .iter()
        .filter(|(_, text)| text.starts_with('='))
        .map(|(c, _)| c.as_str())
        .collect()
}

/// Go: hypFormat.
pub fn hyp_format(b: HypBreaks) -> Suite<HypParsed> {
    Suite {
        name: Name::new("format"),
        description: "Prints each formula of the sheet.".to_owned(),
        probe: Some(Arc::new(move |p: &HypParsed| {
            let fs = hyp_formulas(p);
            let Some(first) = fs.first() else {
                return Err("no formulas".to_owned());
            };
            if b.skip_self_ref && p.refs.get(*first).is_some_and(|rs| rs == &[*first]) {
                return Err("a cell refers to itself".to_owned());
            }
            Ok(())
        })),
        outputs: vec![Output {
            pattern: "formulas.txt".to_owned(),
            description: "Each formula cell and its formula, one per line.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        run: Arc::new(|t, p: &HypParsed| {
            let mut out = String::new();
            for c in hyp_formulas(p) {
                out.push_str(&format!("{c} {}\n", p.cells[c]));
            }
            t.write_file("formulas.txt", out);
        }),
        classifier: None,
    }
}

/// Replaces the first formula with a reference to its own cell. Go:
/// hypLooped.
pub fn hyp_looped() -> Perturbation<Cells> {
    Perturbation {
        name: Name::new("looped"),
        description: "The first formula, in cell order, replaced by a reference to its own cell, so the sheet has a cycle.".to_owned(),
        gives: Vec::new(),
        keeps: Vec::new(),
        probe: Some(Arc::new(|base: &Cells| {
            if hyp_first_formula(base).is_none() {
                return Err("no formula to loop".to_owned());
            }
            Ok(())
        })),
        jenny: jenny::r#for::<Cells>([]).new(
            "looped",
            |base: &Cells| -> Result<Files, jenny::Error> {
                let first = hyp_first_formula(base);
                let mut out = Vec::new();
                for name in cell_names(base.view())? {
                    let mut data = base.view().read_file(&format!("c/{name}"))?;
                    if first.as_deref() == Some(name.as_str()) {
                        data = format!("={name}\n").into_bytes();
                    }
                    out.push(jenny::new_file(format!("c/{name}"), data, &[]).into());
                }
                Ok(Files(out))
            },
        ),
    }
}

/// The base's first formula cell, in cell order, if it has one. Go:
/// hypFirstFormula, which is "" for none.
fn hyp_first_formula(base: &Cells) -> Option<String> {
    let names = cell_names(base.view()).ok()?;
    names.into_iter().find(|name| {
        base.view()
            .read_file(&format!("c/{name}"))
            .is_ok_and(|data| data.starts_with(b"="))
    })
}

/// Go: cellsType.
pub fn cells_type() -> Type<Cells> {
    Type {
        dir: Name::new("cells"),
        description: "A small sheet: one file per cell under in/c/, holding a number or a formula."
            .to_owned(),
        perturbations: vec![hyp_looped()],
    }
}

/// Classifies a parsed sheet for circular: P where its formulas make a
/// cycle, neither where they make none and refer to a missing cell, and
/// anti-P otherwise.
fn classify(b: HypBreaks, p: &HypParsed) -> Result<Polarity, hypercase::Error> {
    if hyp_cycle(p) {
        if b.predicate_errs {
            return Err("can't follow the cycle".into());
        }
        return Ok(Polarity::P);
    }
    if p.refs.values().flatten().any(|r| !p.cells.contains_key(r)) {
        return Ok(Polarity::Neither);
    }
    Ok(Polarity::AntiP)
}

/// Classifies a sheet for circular from what parse made of it, as
/// [`classify`] does. Go: hypPredicate.
pub fn hyp_predicate(b: HypBreaks) -> Predicate<HypParsed> {
    Predicate {
        description: "P where the parsed formulas make a cycle; neither where they make none and refer to a missing cell; anti-P otherwise.".to_owned(),
        classify: Arc::new(move |p: &HypParsed| classify(b, p)),
    }
}

fn prediction(test: &'static str, p: &str, anti_p: &str, same_outcome: bool) -> Prediction {
    Prediction {
        test: Name::new(test),
        p: p.to_owned(),
        anti_p: anti_p.to_owned(),
        same_outcome,
    }
}

/// What circular predicts: resolve refuses a sheet with a cycle with S201
/// and accepts one without, evaluate is stopped at resolve on a sheet with
/// a cycle, and format's outcome is the same over each pair. Go:
/// hypPredictions.
pub fn hyp_predictions() -> Vec<Prediction> {
    vec![
        prediction("resolve", "passed; codes S201", "passed", false),
        prediction("evaluate", "stopped resolve", "", false),
        prediction("format", "", "", true),
    ]
}

/// Go: hypCircularHypothesis.
pub fn hyp_circular_hypothesis(b: HypBreaks) -> Hypothesis {
    Hypothesis {
        name: Name::new("circular"),
        description: "resolve refuses a sheet with a cycle and accepts one without, evaluate is stopped at resolve on a sheet with a cycle, and format's outcome doesn't depend on whether a sheet has one.".to_owned(),
        property: hyp_circular(),
        predicate: Some(hyp_predicate(b).into()),
        predictions: hyp_predictions(),
    }
}

/// circular's claim, classified by statements alone. Go: hypStated.
pub fn hyp_stated() -> Hypothesis {
    let mut predictions = hyp_predictions();
    predictions.truncate(2);
    Hypothesis {
        name: Name::new("circular-stated"),
        description: "circular's claim about resolve and evaluate, over the inputs that state circular or anti circular.".to_owned(),
        property: hyp_circular(),
        predicate: None,
        predictions,
    }
}

/// A property the inputs of testdata/rows/ state, a corpus only ./b
/// tests, by [`hyp_count`]. Go: hypRowed.
pub fn hyp_rowed() -> Property {
    Property {
        name: Name::new("rowed"),
        description: "The input lists rows, one file each.".to_owned(),
    }
}

/// Counts the files of an input of testdata/rows/, one per row, under
/// in/rows/. Go: hypCount.
pub fn hyp_count() -> RawSuite {
    Suite {
        name: Name::new("count"),
        description: "Counts the input's rows.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "count.txt".to_owned(),
            description: "How many rows the input lists.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        run: Arc::new(|t, input: &View| {
            let rows = input.read_dir("rows").unwrap_or_else(|err| t.fatal(err));
            t.write_file("count.txt", format!("{}\n", rows.len()));
        }),
        classifier: None,
    }
    .raw(Name::new("rows"))
}

/// A property no input states. Go: hypFirstRowEmpty.
pub fn hyp_first_row_empty() -> Property {
    Property {
        name: Name::new("first-row-empty"),
        description: "No cell is on the first row.".to_owned(),
    }
}

fn hypothesis(
    name: &'static str,
    description: &str,
    property: Property,
    ps: Vec<Prediction>,
) -> Hypothesis {
    Hypothesis {
        name: Name::new(name),
        description: description.to_owned(),
        property,
        predicate: None,
        predictions: ps,
    }
}

/// Registers circular, circular-stated, shown, shown-parsed and rowed, and
/// what else is given. Go: unsettledHypotheses.
fn unsettled_hypotheses(more: Vec<Item>) -> Registration {
    let mut hs: Vec<Item> = vec![
        hyp_circular_hypothesis(HypBreaks::default()).into(),
        hyp_stated().into(),
        hyp_rowed().into(),
        hypothesis(
            "shown",
            "show's outcome doesn't depend on whether a sheet has a cycle.",
            hyp_circular(),
            vec![prediction("show", "", "", true)],
        )
        .into(),
        hypothesis(
            "shown-parsed",
            "A claim that show is stopped at parse on a sheet with a cycle, which show, passing, violates.",
            hyp_circular(),
            vec![prediction("show", "stopped parse", "", false)],
        )
        .into(),
        hypothesis(
            "rowed",
            "count passes on an input that lists rows.",
            hyp_rowed(),
            vec![prediction("count", "passed", "", false)],
        )
        .into(),
    ];
    hs.extend(more);
    hypotheses(HypBreaks::default(), hs)
}

/// The sheet's code, as `b` breaks it, owned. Go: the Own of hypotheses.
fn owned(b: HypBreaks) -> hypercase::RegisterOption {
    own![
        hyp_parse(b),
        hyp_resolve(b),
        hyp_evaluate(),
        hyp_format(b),
        hyp_looped()
    ]
}

/// Registers the sheet's code, as `b` breaks it, with the hypotheses
/// given, or circular and circular-stated. Go: hypotheses.
fn hypotheses(b: HypBreaks, hs: Vec<Item>) -> Registration {
    let hs = if hs.is_empty() {
        vec![hyp_circular_hypothesis(b).into(), hyp_stated().into()]
    } else {
        hs
    };
    let mut r = register![
        hyp_project(),
        root_package(),
        hyp_circular(),
        cells_type(),
        owned(b)
    ];
    r.register(hs);
    r
}

/// The corpus type with looped's jenny failing on every base, and that
/// looped. Go: loopedFails.
fn looped_fails() -> (Type<Cells>, Perturbation<Cells>) {
    let failing = || Perturbation {
        jenny: jenny::r#for::<Cells>([])
            .new("looped", |_: &Cells| -> Result<Files, jenny::Error> {
                Err(jenny::Error::new("can't loop"))
            }),
        ..hyp_looped()
    };
    let mut ty = cells_type();
    ty.perturbations = vec![failing()];
    (ty, failing())
}

/// circular with the given predictions. Go: withPredictions.
fn with_predictions(ps: Vec<Prediction>) -> Hypothesis {
    Hypothesis {
        predictions: ps,
        ..hyp_circular_hypothesis(HypBreaks::default())
    }
}

/// A predicate that panics. Go: hyp-predicate-panics' predicate.
fn panicking() -> Predicate<HypParsed> {
    Predicate {
        description: "Panics.".to_owned(),
        classify: Arc::new(|_: &HypParsed| panic!("predicate boom")),
    }
}

/// circular as ./b registers it, named loops, with the predicate given.
fn loops(predicate: Option<Predicate<HypParsed>>) -> Hypothesis {
    Hypothesis {
        name: Name::new("loops"),
        predicate: predicate.map(Into::into),
        ..hyp_circular_hypothesis(HypBreaks::default())
    }
}

/// What ./b registers: the property, the corpus type, parse, used, and
/// format, as show, owned, with the items given.
fn below(property: Property, ty: Type<Cells>, more: Vec<Item>) -> Registration {
    let mut r = register![
        hyp_project(),
        property,
        ty,
        r#use([hyp_parse(HypBreaks::default()).into()]),
        own![with_name(hyp_format(HypBreaks::default()), "show")]
    ];
    r.register(more);
    r
}

/// Step 12's declaration sets, by name. Go: hypothesisRegistrations.
///
/// Go's hyp-no-property, hyp-no-classify and hyp-predicate-no-polarity
/// declare what doesn't compile here: a hypothesis with no property, a
/// predicate with no function, and a polarity that is none of the three,
/// as compile_fail doctests of hypercase's shapes show, and rules of the
/// rewrite table drop their runs from the transcripts.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("hyp", || hypotheses(HypBreaks::default(), Vec::new())),
    ("hyp-resolve-accepts", || {
        hypotheses(
            HypBreaks {
                accept_cycles: true,
                ..HypBreaks::default()
            },
            Vec::new(),
        )
    }),
    ("hyp-format-skips", || {
        hypotheses(
            HypBreaks {
                skip_self_ref: true,
                ..HypBreaks::default()
            },
            Vec::new(),
        )
    }),
    ("hyp-parse-drops", || {
        hypotheses(
            HypBreaks {
                drop_products: true,
                ..HypBreaks::default()
            },
            Vec::new(),
        )
    }),
    ("hyp-predicate-errs", || {
        hypotheses(
            HypBreaks {
                predicate_errs: true,
                ..HypBreaks::default()
            },
            Vec::new(),
        )
    }),
    ("hyp-predicate-panics", || {
        let h = Hypothesis {
            predicate: Some(panicking().into()),
            ..hyp_circular_hypothesis(HypBreaks::default())
        };
        hypotheses(HypBreaks::default(), vec![h.into()])
    }),
    // A predicate over the corpus type follows no morphism.
    ("hyp-predicate-cells", || {
        let p = Predicate {
            description: "As circular's predicate, from the references in the cells' text."
                .to_owned(),
            classify: Arc::new(|input: &Cells| {
                let mut p = HypParsed::default();
                for name in cell_names(input.view())? {
                    let data = input.view().read_file(&format!("c/{name}"))?;
                    let text = String::from_utf8_lossy(&data).into_owned();
                    if let Some(f) = text.strip_prefix('=') {
                        for r in hyp_refs(f) {
                            p.refs
                                .entry(name.clone())
                                .or_default()
                                .push(r.trim_end_matches('*').to_owned());
                        }
                    }
                    p.cells.insert(name, text);
                }
                classify(HypBreaks::default(), &p)
            }),
        };
        let h = Hypothesis {
            predicate: Some(p.into()),
            ..hyp_circular_hypothesis(HypBreaks::default())
        };
        hypotheses(HypBreaks::default(), vec![h.into()])
    }),
    // A predicate over a type nothing reaches.
    ("hyp-predicate-unreached", || {
        let p = Predicate {
            description: "Unreached.".to_owned(),
            classify: Arc::new(|_: &HypError| Ok(Polarity::P)),
        };
        let h = Hypothesis {
            predicate: Some(p.into()),
            ..hyp_circular_hypothesis(HypBreaks::default())
        };
        hypotheses(HypBreaks::default(), vec![h.into()])
    }),
    // A perturbation whose jenny fails on every base, so each of its
    // variants' tests ends before the predicate runs.
    ("hyp-looped-fails", || {
        let (ty, failing) = looped_fails();
        let b = HypBreaks::default();
        register![
            hyp_project(),
            root_package(),
            hyp_circular(),
            ty,
            own![
                hyp_parse(b),
                hyp_resolve(b),
                hyp_evaluate(),
                hyp_format(b),
                failing
            ],
            hyp_circular_hypothesis(b),
            hyp_stated()
        ]
    }),
    // circular and circular-stated, and three hypotheses whose faults can
    // rest on ./b's tests: shown and shown-parsed predict ./b's show, and
    // rowed classifies inputs of testdata/rows/, which only ./b's count
    // tests.
    ("hyp-unsettled", || unsettled_hypotheses(Vec::new())),
    // The same, and first-row-empty, which predicts show and classifies no
    // input, since no input states first-row-empty, and the corpus type of
    // testdata/grid/, which no test runs over, so that its archives are
    // inputs of no hypercase.
    ("hyp-unsettled-none", || {
        unsettled_hypotheses(vec![
            grid_type().into(),
            hyp_first_row_empty().into(),
            hypothesis(
                "first-row-empty",
                "Moving a sheet down doesn't change show's outcome.",
                hyp_first_row_empty(),
                vec![prediction("show", "", "", true)],
            )
            .into(),
        ])
    }),
    // A predicate that panics, in a hypothesis that predicts a test no
    // registry has.
    ("hyp-unknown-test-panics", || {
        let h = Hypothesis {
            predicate: Some(panicking().into()),
            ..with_predictions(vec![prediction("calc", "passed", "", false)])
        };
        hypotheses(HypBreaks::default(), vec![h.into()])
    }),
    // What evaluation refuses.
    ("hyp-unknown-test", || {
        hypotheses(
            HypBreaks::default(),
            vec![with_predictions(vec![prediction("calc", "passed", "", false)]).into()],
        )
    }),
    ("hyp-stopped-off-path", || {
        hypotheses(
            HypBreaks::default(),
            vec![
                with_predictions(vec![prediction(
                    "resolve",
                    "stopped format",
                    "stopped format",
                    false,
                )])
                .into(),
            ],
        )
    }),
    // A fault no other package can settle beside one another can.
    ("hyp-mixed", || {
        hypotheses(
            HypBreaks::default(),
            vec![
                with_predictions(vec![
                    prediction("calc", "passed", "", false),
                    prediction("resolve", "stopped format", "", false),
                ])
                .into(),
            ],
        )
    }),
    // A test the package registers over a corpus with no archive, so no
    // hypercase is of it.
    ("hyp-own-unknown", || {
        let tally = Suite {
            name: Name::new("tally"),
            description: "Tallies an input of testdata/tallies/, which holds none.".to_owned(),
            probe: None,
            outputs: Vec::new(),
            run: Arc::new(|_, _: &View| {}),
            classifier: None,
        }
        .raw(Name::new("tallies"));
        hypotheses(
            HypBreaks::default(),
            vec![
                tally.into(),
                with_predictions(vec![prediction("tally", "passed", "", false)]).into(),
            ],
        )
    }),
    ("hyp-classifies-none", || {
        register![
            hyp_project(),
            root_package(),
            hyp_circular(),
            hyp_first_row_empty(),
            cells_type(),
            owned(HypBreaks::default()),
            hypothesis(
                "first-row-empty",
                "Moving a sheet down changes no outcome.",
                hyp_first_row_empty(),
                vec![prediction("format", "", "", true)],
            )
        ]
    }),
    // What the run refuses once registration is over.
    ("hyp-unregistered-property", || {
        register![
            hyp_project(),
            root_package(),
            cells_type(),
            owned(HypBreaks::default()),
            hyp_stated()
        ]
    }),
    ("hyp-other-description", || {
        let mut h = hyp_stated();
        h.property.description = "A loop.".to_owned();
        hypotheses(HypBreaks::default(), vec![h.into()])
    }),
    ("hyp-no-descriptions", || {
        let bare = Property {
            name: Name::new("circular"),
            description: String::new(),
        };
        let h = Hypothesis {
            description: " ".to_owned(),
            predicate: Some(
                Predicate {
                    description: String::new(),
                    ..hyp_predicate(HypBreaks::default())
                }
                .into(),
            ),
            property: bare.clone(),
            ..hyp_circular_hypothesis(HypBreaks::default())
        };
        register![
            hyp_project(),
            root_package(),
            bare,
            cells_type(),
            owned(HypBreaks::default()),
            h
        ]
    }),
    // What registration refuses.
    ("hyp-property-bad-name", || {
        register![
            hyp_project(),
            root_package(),
            Property {
                name: Name::new("Circular"),
                description: "A loop.".to_owned(),
            }
        ]
    }),
    ("hyp-property-twice", || {
        register![
            hyp_project(),
            root_package(),
            hyp_circular(),
            hyp_circular()
        ]
    }),
    ("hyp-bad-name", || {
        let h = Hypothesis {
            name: Name::new("Circular"),
            ..hyp_stated()
        };
        hypotheses(HypBreaks::default(), vec![h.into()])
    }),
    ("hyp-no-predictions", || {
        hypotheses(
            HypBreaks::default(),
            vec![with_predictions(Vec::new()).into()],
        )
    }),
    ("hyp-bad-test", || {
        hypotheses(
            HypBreaks::default(),
            vec![with_predictions(vec![prediction("", "passed", "", false)]).into()],
        )
    }),
    ("hyp-test-twice", || {
        let first = hyp_predictions().remove(0);
        hypotheses(
            HypBreaks::default(),
            vec![with_predictions(vec![first.clone(), first]).into()],
        )
    }),
    ("hyp-predicts-none", || {
        hypotheses(
            HypBreaks::default(),
            vec![with_predictions(vec![prediction("resolve", "", "", false)]).into()],
        )
    }),
    ("hyp-no-outcome", || {
        hypotheses(
            HypBreaks::default(),
            vec![with_predictions(vec![prediction("resolve", "accepted", "", false)]).into()],
        )
    }),
    ("hyp-reads", || {
        hypotheses(
            HypBreaks::default(),
            vec![
                with_predictions(vec![prediction(
                    "resolve",
                    "",
                    "passed; reads circular",
                    false,
                )])
                .into(),
            ],
        )
    }),
    ("hyp-contradicts", || {
        hypotheses(
            HypBreaks::default(),
            vec![
                with_predictions(vec![prediction(
                    "format",
                    "passed",
                    "skipped no formulas",
                    true,
                )])
                .into(),
            ],
        )
    }),
    ("hyp-twice", || {
        hypotheses(
            HypBreaks::default(),
            vec![hyp_stated().into(), hyp_stated().into()],
        )
    }),
    ("hyp-check-and-hypothesis", || {
        hypotheses(
            HypBreaks::default(),
            vec![
                hyp_stated().into(),
                steered_check("circular-stated", Vec::new(), None).into(),
            ],
        )
    }),
    ("hyp-two-predicates", || {
        let h = Hypothesis {
            name: Name::new("loops"),
            ..hyp_circular_hypothesis(HypBreaks::default())
        };
        hypotheses(
            HypBreaks::default(),
            vec![
                hyp_circular_hypothesis(HypBreaks::default()).into(),
                h.into(),
            ],
        )
    }),
    // A second package's hypothesis, with a predicate for circular, as the
    // root package's circular has.
    ("hyp-b-predicate", || {
        below(
            hyp_circular(),
            cells_type(),
            vec![loops(Some(hyp_predicate(HypBreaks::default()))).into()],
        )
    }),
    // hyp-b-predicate, where looped, which the root package owns, fails on
    // every base, so this package skips its variants.
    ("hyp-b-looped-fails", || {
        let (ty, _) = looped_fails();
        below(
            hyp_circular(),
            ty,
            vec![loops(Some(hyp_predicate(HypBreaks::default()))).into()],
        )
    }),
    // The same, with no predicate, and circular described otherwise.
    ("hyp-b-other-description", || {
        let other = Property {
            name: Name::new("circular"),
            description: "A loop.".to_owned(),
        };
        let h = Hypothesis {
            property: other.clone(),
            ..loops(None)
        };
        below(other, cells_type(), vec![h.into()])
    }),
    // The same, with no predicate.
    ("hyp-b-stated", || {
        below(hyp_circular(), cells_type(), vec![loops(None).into()])
    }),
    // The same, and count, over testdata/rows/.
    ("hyp-b-rows", || {
        below(
            hyp_circular(),
            cells_type(),
            vec![hyp_count().into(), loops(None).into()],
        )
    }),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The rewrite table names step 12's types as type_name does.
    #[test]
    fn type_names() {
        use std::any::type_name;
        assert_eq!(
            [
                CELLS_TYPE,
                HYP_PARSED_TYPE,
                HYP_RESOLVED_TYPE,
                HYP_ERROR_TYPE
            ],
            [
                type_name::<Cells>(),
                type_name::<HypParsed>(),
                type_name::<HypResolved>(),
                type_name::<HypError>()
            ]
        );
    }

    /// hyp_refs finds what Go's hypRef.FindAllString does.
    #[test]
    fn refs_are_gos() {
        assert_eq!(hyp_refs("B1*2+C10"), ["B1*", "C10"]);
        assert_eq!(hyp_refs("AB12*"), ["B12*"]);
        assert_eq!(hyp_refs("A+1*B"), Vec::<&str>::new());
        assert_eq!(hyp_refs("A1A2**"), ["A1", "A2*"]);
    }
}
