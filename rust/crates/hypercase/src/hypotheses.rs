// Ported from github.com/sdboyer/hypercase/hypotheses.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::Arc;

use jenny::quote::{quote, quote_bytes};

use crate::archive::{HypercaseId, InputId, Name, Outcome, Statement, TestId, parse_outcome};
use crate::checks::{CheckOf, Hypercase, RegisteredCheck};
use crate::decl::{Error, Property};
use crate::harness::NodeRun;
use crate::internal::registry;
use crate::register::{Registrations, refuse};
use crate::run::{AnInput, Runner, and_list, call, indent};
use crate::suite::{Ty, test_id, typed};
use crate::toolchain::LANG;

/// A claim that relates many runs: it names a property, classifies every
/// input under the corpus root by it, and predicts, test by test, the
/// outcome of the hypercases of inputs that have it and of those that don't.
/// The package that registers it, in its [`Registration`](crate::Registration)
/// or with [`own`](crate::own), owns it, and [`main`](crate::main)
/// evaluates it as the test `checks/<name>`, once the package's hypercases have
/// run, as it runs a corpus check.
///
/// An input's polarity for the property comes from two sources: what its
/// archive states in its properties section, and the hypothesis's
/// predicate. Where both classify an input and disagree, the hypothesis
/// fails. An input neither classifies is unclassified.
///
/// Its findings are a golden, `checks/<name>.txt` in the package's harness
/// directory, as a corpus check's are: one line for each input, its
/// polarity and where it came from, and one for each hypercase that breaks a
/// prediction, each a violation.
///
/// A hypothesis has its property. Go's Register refuses one that names no
/// property, "the hypothesis circular names no property"; here the field
/// can't be left out, as a compile_fail doctest of hypercase's shapes
/// shows, and a property's name is a [`Name`], never empty.
#[derive(Clone)]
pub struct Hypothesis {
    /// The hypothesis's name, and that of its findings' file, under the
    /// naming rule. It is unique among the package's corpus checks and
    /// hypotheses, whose findings share `checks/` in the package's harness
    /// directory.
    pub name: Name,
    /// What the hypothesis claims. It is required.
    pub description: String,
    /// The property the hypothesis classifies inputs by. The package
    /// registers it.
    pub property: Property,
    /// The predicate that classifies each input by its value of the type
    /// the predicate consumes, or `None` for none. A corpus root has at
    /// most one predicate per property.
    pub predicate: Option<AnyPredicate>,
    /// The hypothesis's predictions, one per test.
    pub predictions: Vec<Prediction>,
}

/// An input's polarity for a property, a fact about the input: it has the
/// property, it has its opposite, or no prediction can be made from it.
///
/// A polarity is one of the three. Go's Polarity is an int, and a
/// predicate that gives none of them fails the hypothesis, "gave
/// Polarity(0), which is no polarity"; here no value but the three is a
/// Polarity, as a compile_fail doctest of hypercase's shapes shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polarity {
    /// The polarity of an input that has the property.
    P,
    /// The polarity of an input that has the property's opposite.
    AntiP,
    /// The polarity of an input from which no prediction about the
    /// property can be made.
    Neither,
}

/// The polarity, as findings name it: P, anti-P or neither.
impl fmt::Display for Polarity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Polarity::P => "P",
            Polarity::AntiP => "anti-P",
            Polarity::Neither => "neither",
        })
    }
}

/// Classifies inputs for a hypothesis's property from their values of the
/// type `In`: a corpus type, or a type a morphism reaches, such as a
/// parsed sheet. Its answer follows what the morphisms on its path made of
/// the input, so each polarity it gives names those morphisms. Where
/// the input stops before `In`, the predicate classifies nothing.
///
/// A predicate has its function. Go's Register refuses one with no
/// Classify, "the hypothesis circular's predicate has no Classify"; here
/// the field can't be left out, as a compile_fail doctest of hypercase's
/// shapes shows.
pub struct Predicate<In: 'static> {
    /// How the predicate classifies an input. It is required.
    pub description: String,
    /// Gives the input's polarity, from its value of `In`, which it reads
    /// by reference. An error, or a panic, fails the hypothesis, and an
    /// update then writes no findings for it.
    pub classify: PolarityFn<In>,
}

/// A predicate's function: [`Predicate::classify`].
pub type PolarityFn<In> = Arc<dyn Fn(&In) -> Result<Polarity, Error> + Send + Sync>;

impl<In: 'static> Clone for Predicate<In> {
    fn clone(&self) -> Predicate<In> {
        Predicate {
            description: self.description.clone(),
            classify: self.classify.clone(),
        }
    }
}

/// A [`Predicate`] of any type, as a [`Hypothesis`] takes it: every
/// Predicate converts into one.
#[derive(Clone)]
pub struct AnyPredicate(Arc<ErasedPredicate>);

/// A predicate with its type erased. Go: predicate.
pub(crate) struct ErasedPredicate {
    pub(crate) description: String,
    pub(crate) consumes: Ty,
    pub(crate) classify: Arc<dyn Fn(&dyn Any) -> Result<Polarity, Error> + Send + Sync>,
}

impl<In: 'static> From<Predicate<In>> for AnyPredicate {
    fn from(p: Predicate<In>) -> AnyPredicate {
        let classify = p.classify;
        AnyPredicate(Arc::new(ErasedPredicate {
            description: p.description,
            consumes: Ty::of::<In>(),
            classify: Arc::new(move |input: &dyn Any| classify(typed::<In>(input))),
        }))
    }
}

/// What a hypothesis predicts of one test's hypercases. An outcome is written
/// as an outcome file's lines joined by a semicolon and a space, with no
/// reads line: `passed; codes S201`, or `stopped resolve`. A hypercase meets
/// it when its committed outcome has exactly that state, detail and
/// codes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prediction {
    /// The test's name.
    pub test: Name,
    /// The outcome of the hypercase of each input whose polarity is P, or "" to
    /// predict nothing of it.
    pub p: String,
    /// The outcome of the hypercase of each input whose polarity is anti-P, or
    /// "" to predict nothing of it.
    pub anti_p: String,
    /// Predicts that, over each pair, a base and one of its variants, one
    /// P and the other anti-P, the two hypercases have the same outcome: the
    /// same state, detail and codes.
    pub same_outcome: bool,
}

/// A registered hypothesis. Go: hypothesis, whose description is its
/// check's.
pub(crate) struct RegisteredHypothesis {
    pub(crate) name: Name,
    pub(crate) property: Property,
    pub(crate) predicate: Option<Arc<ErasedPredicate>>,
    pub(crate) predictions: Vec<RegisteredPrediction>,
}

/// A registered prediction, its outcomes parsed. Go: prediction.
pub(crate) struct RegisteredPrediction {
    test: String,
    p: Option<Outcome>,
    anti_p: Option<Outcome>,
    same_outcome: bool,
}

/// Reads a prediction's outcome, written as an outcome's line, less its
/// reads. Go: parsePredicted.
fn parse_predicted(s: &str) -> Result<Outcome, String> {
    let o = parse_outcome(format!("{}\n", s.replace("; ", "\n")).as_bytes())
        .map_err(|err| err.to_string())?;
    if let Some(reads) = o.reads().filter(|r| !r.is_empty()) {
        let names: Vec<&str> = reads.iter().map(Name::as_str).collect();
        return Err(format!(
            "it predicts the flaws the test reads, {}, and a prediction is of the state, detail and codes alone",
            names.join(" ")
        ));
    }
    Ok(o)
}

/// Whether two outcomes have the same state, detail and codes, which is
/// all a prediction compares. Go: sameOutcome.
fn same_outcome(a: &Outcome, b: &Outcome) -> bool {
    a.state() == b.state() && a.detail() == b.detail() && a.codes() == b.codes()
}

/// An outcome as a finding quotes it: its line, less its reads. Go:
/// predicted.
fn predicted(o: &Outcome) -> Vec<u8> {
    let less = match o {
        Outcome::Passed { detail, codes, .. } => Outcome::Passed {
            detail: detail.clone(),
            codes: codes.clone(),
            reads: BTreeSet::new(),
        },
        Outcome::Failed { detail, codes, .. } => Outcome::Failed {
            detail: detail.clone(),
            codes: codes.clone(),
            reads: BTreeSet::new(),
        },
        Outcome::Panicked { .. } => Outcome::Panicked {
            reads: BTreeSet::new(),
        },
        o => o.clone(),
    };
    less.line()
}

impl Registrations {
    /// Go: addProperty, whose check of the name is Name's.
    pub(crate) fn add_property(&mut self, p: Property) {
        for o in &self.properties {
            if o.name == p.name {
                refuse(&format!(
                    "two properties are named {}. Register each property once.",
                    p.name
                ));
            }
        }
        self.properties.push(p);
    }

    /// Registers a hypothesis the package owns, as a corpus check whose
    /// findings the framework computes. Go: addHypothesis. A hypothesis's
    /// name, its property's and each prediction's test are Names, and its
    /// property and a predicate's function are required fields, so Go's
    /// refusals of those don't arise.
    pub(crate) fn add_hypothesis(&mut self, h: Hypothesis) {
        if h.predictions.is_empty() {
            refuse(&format!(
                "the hypothesis {} has no predictions, so it predicts nothing. Give it a Prediction for each test it makes a claim about.",
                h.name
            ));
        }
        let mut e = RegisteredHypothesis {
            name: h.name.clone(),
            property: h.property,
            predicate: h.predicate.map(|p| p.0),
            predictions: Vec::new(),
        };
        for p in &h.predictions {
            let what = format!("the hypothesis {}'s prediction of {}", h.name, p.test);
            if e.predictions.iter().any(|o| o.test == p.test.as_str()) {
                refuse(&format!(
                    "the hypothesis {} has two predictions of {}. Give it one Prediction per test, with all it predicts of that test's hypercases.",
                    h.name, p.test
                ));
            }
            if p.p.is_empty() && p.anti_p.is_empty() && !p.same_outcome {
                refuse(&format!(
                    "{what} predicts nothing. Give it the outcome of a P input's hypercase, of an anti-P input's, or SameOutcome."
                ));
            }
            let mut ep = RegisteredPrediction {
                test: p.test.as_str().to_owned(),
                p: None,
                anti_p: None,
                same_outcome: p.same_outcome,
            };
            for (text, which, into) in
                [(&p.p, "P", &mut ep.p), (&p.anti_p, "AntiP", &mut ep.anti_p)]
            {
                if text.is_empty() {
                    continue;
                }
                match parse_predicted(text) {
                    Ok(o) => *into = Some(o),
                    Err(err) => refuse(&format!(
                        "{what} has the {which} outcome {}, which is no outcome: {err}. Write it as an outcome file's lines joined by \"; \", with no reads line, such as passed; codes S201.",
                        quote(text)
                    )),
                }
            }
            if let (true, Some(po), Some(ao)) = (ep.same_outcome, &ep.p, &ep.anti_p)
                && !same_outcome(po, ao)
            {
                refuse(&format!(
                    "{what} predicts {} of a P input's hypercase and {} of an anti-P input's, and SameOutcome, which contradicts them on every pair. Drop SameOutcome, or predict one outcome of both.",
                    quote(&p.p),
                    quote(&p.anti_p)
                ));
            }
            e.predictions.push(ep);
        }
        self.check_check_name(&h.name, "hypothesis");
        if e.predicate.is_some() {
            for o in &self.checks {
                if let Some(oh) = o.hypothesis()
                    && oh.predicate.is_some()
                    && oh.property.name == e.property.name
                {
                    refuse(&format!(
                        "the hypotheses {} and {} both classify inputs by a predicate for the property {}. A corpus root has one predicate per property, so an input's polarity is one fact: give the predicate to one hypothesis, and let the other classify by statements.",
                        o.name, h.name, e.property.name
                    ));
                }
            }
        }
        self.checks.push(RegisteredCheck {
            name: h.name,
            description: h.description,
            of: CheckOf::Hypothesis(Arc::new(e)),
        });
    }
}

impl Runner {
    /// Checks what relates each hypothesis to the package's other
    /// registrations, once the registration is complete: its property is
    /// one the package registers, as it registers it. Go:
    /// checkHypothesisRelations.
    pub(crate) fn check_hypothesis_relations(&self, t: &mut NodeRun<'_>) -> bool {
        let mut ok = true;
        for c in &self.checks {
            let Some(h) = c.hypothesis() else {
                continue;
            };
            match self.properties.iter().find(|p| p.name == h.property.name) {
                None => {
                    t.error(format_args!(
                        "the hypothesis {} classifies inputs by the property {}, and the package registers no property of that name.\nRegister the property.",
                        h.name, h.property.name
                    ));
                    ok = false;
                }
                Some(p) if *p != h.property => {
                    t.error(format_args!(
                        "the hypothesis {} classifies inputs by a property named {}, which the package registers with another description.\nKeep one declaration of {}, with one description: register it, and give it to the hypothesis.",
                        h.name, h.property.name, h.property.name
                    ));
                    ok = false;
                }
                Some(_) => {}
            }
        }
        ok
    }
}

/// What one source said of an input: its polarity, or, from a predicate,
/// where the input stopped before it, or how it failed. Go:
/// classification, whose polarity is 0 for none.
#[derive(Clone, Debug, Default)]
pub(crate) struct Classification {
    /// The directory of the input's corpus, under testdata/.
    dir: String,
    polarity: Option<Polarity>,
    /// The morphism where the input stopped before the predicate.
    stopped: String,
    /// How the predicate failed.
    failed: String,
}

impl Runner {
    /// Runs the predicate of each of the package's hypotheses that reaches
    /// the input, on the value the input's hypercases read, once they have run,
    /// and records what it said. Go: classify.
    pub(crate) fn classify(&self, c: &AnInput) {
        let Some(state) = c.state.borrow().clone() else {
            return;
        };
        for h in &state.plan.predicates {
            let pred = h.predicate.as_ref().expect("a hypothesis with a predicate");
            let mut got = Classification {
                dir: state.plan.root.dir.clone(),
                ..Classification::default()
            };
            match state.stage(self, c, pred.consumes) {
                Err(stop) => got.stopped = stop.failed.clone(),
                Ok((v, _)) => {
                    let mut ran = None;
                    let p = call(|_| ran = Some((pred.classify)(&*v)));
                    if p.panicked {
                        got.failed = format!("panicked: {}", p.panic_value);
                    } else {
                        match ran.expect("a predicate that didn't panic returned") {
                            Err(err) => got.failed = format!("failed: {err}"),
                            Ok(pol) => got.polarity = Some(pol),
                        }
                    }
                }
            }
            self.classified
                .lock()
                .expect("what the predicates said")
                .entry(h.name.as_str().to_owned())
                .or_default()
                .insert(c.name.clone(), got);
        }
    }

    /// Records that the input's node ran: the harness's filter and its
    /// `--skip` keep the others from running. Go: r.ran[c.name] = true.
    pub(crate) fn mark_ran(&self, c: &AnInput) {
        self.ran
            .lock()
            .expect("the inputs that ran")
            .insert(c.name.clone());
    }
}

/// What a hypothesis knows of one input under the corpus root: its hypercases,
/// by test, and its polarity. Go: hypothesisInput.
struct HypothesisInput<'a> {
    /// `<type>/<archive>`, then `/<input>` for a variant.
    name: String,
    /// The name of its base, for a variant; "" for a base.
    base: String,
    stated: Option<Polarity>,
    /// What the predicate said, `None` where no predicate reaches the
    /// input.
    pred: Option<Classification>,
    /// The predicate's morphisms, nearest it first.
    path: Vec<String>,
    hypercases: HashMap<&'a TestId, &'a Hypercase>,
    pol: Option<Polarity>,
    /// Where pol came from, as a finding says.
    sources: String,
}

/// Why a hypothesis can't be evaluated. Go: evaluateHypothesis's error,
/// which runChecks tells apart with errors.As.
pub(crate) enum HypothesisError {
    /// A fault no registry yet to be written can settle, among the faults
    /// named, or an error of its own. Go: a plain error.
    Fails(String),
    /// What kept it from reading the inputs no test of this language runs
    /// over, as the uncovered corpora give it. Go: that error, returned as
    /// it is.
    Read(jenny::Error),
    /// Faults a registry yet to be written may settle, each a clause. Go:
    /// an *unsettledError.
    Unsettled(Vec<String>),
}

impl fmt::Display for HypothesisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HypothesisError::Fails(s) => f.write_str(s),
            HypothesisError::Read(err) => write!(f, "{err}"),
            HypothesisError::Unsettled(clauses) => f.write_str(&clauses.join("; ")),
        }
    }
}

/// One fault of a hypothesis's evaluation, as a clause of its error, and
/// whether another package's update can settle it. Go: hypothesisFault.
#[derive(PartialEq, Eq)]
struct HypothesisFault {
    text: String,
    unsettled: bool,
}

/// The directories under the corpus root's `testdata/` whose archives are
/// inputs of no hypercase of this language's tests, and the inputs there that
/// state a property, as [`Runner::uncovered_corpora`] gives them.
pub(crate) type Uncovered = Result<(Vec<String>, Vec<UncoveredInput>), jenny::Error>;

/// An input no test of this language runs over: its corpus's directory
/// under testdata/, and its name, as a hypercase's name gives it. Go:
/// uncoveredInput.
pub(crate) struct UncoveredInput {
    pub(crate) dir: String,
    pub(crate) name: String,
}

impl Runner {
    /// Classifies every input of `hypercases`, the hypercases of this language's
    /// tests, and gives the hypothesis's findings: a line for each input,
    /// its polarity and where it came from, and one for each violated
    /// prediction. An input whose node ended before the predicate, a
    /// predicate's failure, a disagreement between the sources, a
    /// prediction of a test no hypercase is of or of a stopped morphism on none
    /// of the test's paths, and a hypothesis that classifies no input P or
    /// anti-P, are errors. The error is [`HypothesisError::Unsettled`] when
    /// a registry yet to be written may settle every fault it names: one of
    /// a test the package doesn't register, or one that an input of no hypercase
    /// may change by becoming a hypercase. `uncovered` gives the corpus
    /// directories whose archives are inputs of none of `hypercases`, and the
    /// inputs there that state a property. Go: evaluateHypothesis.
    pub(crate) fn evaluate_hypothesis(
        &self,
        h: &RegisteredHypothesis,
        hypercases: &[Hypercase],
        uncovered: &dyn Fn(&str) -> Uncovered,
    ) -> Result<Vec<String>, HypothesisError> {
        let classified = self.classified.lock().expect("what the predicates said");
        let own_classified = classified.get(h.name.as_str());
        let no_paths = Vec::new();
        let paths = self
            .predicate_paths
            .get(h.name.as_str())
            .unwrap_or(&no_paths);
        let mut inputs: Vec<HypothesisInput<'_>> = Vec::new();
        let mut by_name: HashMap<String, usize> = HashMap::new();
        // the inputs whose nodes ran and ended before the predicate
        let mut ended: Vec<String> = Vec::new();
        let mut tests: HashMap<&TestId, Vec<&Hypercase>> = HashMap::new();
        for c in hypercases {
            let name = c.input_name();
            let i = match by_name.get(&name) {
                Some(&i) => i,
                None => {
                    let mut input = HypothesisInput {
                        name: name.clone(),
                        base: String::new(),
                        stated: None,
                        pred: None,
                        path: Vec::new(),
                        hypercases: HashMap::new(),
                        pol: None,
                        sources: String::new(),
                    };
                    if !c.input.is_base() {
                        input.base =
                            HypercaseId::new(&c.r#type, &c.archive, &InputId::BASE, &TestId::ZERO)
                                .to_string();
                    }
                    for st in &c.stated {
                        if st.property == h.property.name.as_str() {
                            input.stated = Some(if st.anti {
                                Polarity::AntiP
                            } else {
                                Polarity::P
                            });
                        }
                    }
                    if h.predicate.is_some() {
                        for p in paths {
                            if p.corpus == c.r#type {
                                input.path = p.morphisms.clone();
                                match own_classified.and_then(|m| m.get(&name)) {
                                    Some(got) => input.pred = Some(got.clone()),
                                    None => ended.push(name.clone()),
                                }
                            }
                        }
                    }
                    by_name.insert(name, inputs.len());
                    inputs.push(input);
                    inputs.len() - 1
                }
            };
            inputs[i].hypercases.insert(&c.test, c);
            tests.entry(&c.test).or_default().push(c);
        }
        match ended.len() {
            0 => {}
            1 => {
                return Err(HypothesisError::Fails(format!(
                    "the predicate didn't classify {}: its subtest ran, and ended before the predicate could. Fix what the subtest reports",
                    ended[0]
                )));
            }
            _ => {
                return Err(HypothesisError::Fails(format!(
                    "the predicate didn't classify {}: their subtests ran, and ended before the predicate could. Fix what the subtests report",
                    and_list(&ended)
                )));
            }
        }

        let mut disagree = Vec::new();
        let mut failed = Vec::new();
        let mut classifies = false;
        for input in &mut inputs {
            let by = format!("by the predicate{}", through(&input.path));
            let pred_pol = input.pred.as_ref().and_then(|p| p.polarity);
            match (&input.pred, input.stated, pred_pol) {
                (Some(p), _, _) if !p.failed.is_empty() => failed.push(format!(
                    "on {}, the predicate{} {}",
                    input.name,
                    through(&input.path),
                    p.failed
                )),
                (_, Some(stated), Some(pol)) if pol != stated => disagree.push(format!(
                    "{} states {}, and the predicate{} says {}",
                    input.name,
                    stated_text(stated, h.property.name.as_str()),
                    through(&input.path),
                    pol
                )),
                (_, Some(stated), Some(_)) => {
                    input.pol = Some(stated);
                    input.sources = format!("stated and {by}");
                }
                (_, Some(stated), None) => {
                    input.pol = Some(stated);
                    input.sources = "stated".to_owned();
                }
                (_, None, Some(pol)) => {
                    input.pol = Some(pol);
                    input.sources = by;
                }
                (_, None, None) => {}
            }
            classifies = classifies || matches!(input.pol, Some(Polarity::P | Polarity::AntiP));
        }
        if !failed.is_empty() {
            return Err(HypothesisError::Fails(format!(
                "its predicate can't classify every input:\n  {}",
                indent(&failed.join("\n"), "  ")
            )));
        }
        if !disagree.is_empty() {
            return Err(HypothesisError::Fails(format!(
                "its sources disagree:\n  {}\nA statement and the predicate are two ways of knowing one fact about an input. Fix the code on the predicate's path, the predicate, or the statement",
                indent(&disagree.join("\n"), "  ")
            )));
        }

        // What the registries give can be stale in an update, where
        // another package may not have written its registry yet. So a fault
        // is unsettled where it rests on a test the package doesn't
        // register, whose hypercases, paths and inputs another package's update
        // may write. One that rests on the package's own tests is final,
        // since the package wrote its registry before its checks run.
        let mut faults: Vec<HypothesisFault> = Vec::new();
        let mut unknown: Vec<String> = Vec::new();
        let mut own_unknown = false;
        for p in &h.predictions {
            let own = self.registers(&p.test);
            let Some(cs) = tests.get(&test_id(&p.test)) else {
                unknown.push(p.test.clone());
                own_unknown = own_unknown || own;
                continue;
            };
            for o in [&p.p, &p.anti_p].into_iter().flatten() {
                let Outcome::Stopped { morphism } = o else {
                    continue;
                };
                if cs.iter().any(|c| {
                    c.path
                        .contains(&TestId::new(morphism.as_str(), c.test.lang()))
                }) {
                    continue;
                }
                let f = HypothesisFault {
                    text: format!(
                        "it predicts {} of {}, and {} is on none of {}'s paths",
                        quote_bytes(&predicted(o)),
                        p.test,
                        morphism,
                        p.test
                    ),
                    unsettled: !own,
                };
                if !faults.contains(&f) {
                    faults.push(f);
                }
            }
        }
        match unknown.len() {
            0 => {}
            1 => faults.insert(
                0,
                HypothesisFault {
                    text: format!(
                        "it predicts the outcomes of {}, and no {} hypercase under the corpus root is of a test of that name",
                        unknown[0],
                        LANG.rust
                    ),
                    unsettled: !own_unknown,
                },
            ),
            _ => faults.insert(
                0,
                HypothesisFault {
                    text: format!(
                        "it predicts the outcomes of {}, and no {} hypercase under the corpus root is of a test of those names",
                        and_list(&unknown),
                        LANG.rust
                    ),
                    unsettled: !own_unknown,
                },
            ),
        }
        // An input exists here only as hypercases, the hypercases of this language's
        // tests. Where an input of none of them would be classified P or
        // anti-P, by a statement in its archive or by the predicate, which
        // ran on it, another package's registry of this language, missing
        // or stale, may yet make it a hypercase. One the hypothesis wouldn't
        // classify can't change what it classifies.
        if !classifies {
            let (dirs, stating) =
                uncovered(h.property.name.as_str()).map_err(HypothesisError::Read)?;
            // name → the directory of its corpus
            let mut would: BTreeMap<String, String> =
                stating.into_iter().map(|in_| (in_.name, in_.dir)).collect();
            if let Some(m) = own_classified {
                for (name, got) in m {
                    if !by_name.contains_key(name)
                        && matches!(got.polarity, Some(Polarity::P | Polarity::AntiP))
                    {
                        would.entry(name.clone()).or_insert_with(|| got.dir.clone());
                    }
                }
            }
            // The directories named are those of the inputs it would
            // classify, where there are some, and otherwise all of them.
            let names: Vec<String> = dirs
                .iter()
                .filter(|d| would.is_empty() || would.values().any(|w| w == *d))
                .map(|d| format!("testdata/{d}/"))
                .collect();
            let mut state = if dirs.is_empty() {
                "State the property in some input's properties section".to_owned()
            } else {
                format!(
                    "State the property in the properties section of an input a {} test runs over",
                    LANG.rust
                )
            };
            if h.predicate.is_none() {
                state += ", or give the hypothesis a predicate";
            }
            let mut text = format!(
                "it classifies no input as P or anti-P for {}, so it predicts nothing",
                h.property.name
            );
            if !would.is_empty() {
                let is = if would.len() > 1 {
                    "are inputs"
                } else {
                    "is an input"
                };
                let corpus = if names.len() > 1 {
                    "each corpus"
                } else {
                    "the corpus"
                };
                let would_names: Vec<String> = would.keys().cloned().collect();
                text += &format!(
                    ", and {}, which it would classify, {is} no {} test runs over",
                    and_list(&would_names),
                    LANG.rust
                );
                if !names.is_empty() {
                    text += &format!(
                        ", since no {} registry has a test over {}",
                        LANG.rust,
                        and_list(&names)
                    );
                }
                text += &format!(
                    ". Register a test over {corpus}, or run the update that writes its registry"
                );
            } else if !dirs.is_empty() {
                text += &format!(
                    ". {state}: no {} registry has a test over {}, so {} inputs no {} test runs over",
                    LANG.rust,
                    and_list(&names),
                    its_their(dirs.len()),
                    LANG.rust
                );
            } else {
                text += &format!(". {state}");
            }
            faults.push(HypothesisFault {
                text,
                unsettled: !would.is_empty(),
            });
        }
        if !faults.is_empty() {
            let settled = faults.iter().any(|f| !f.unsettled);
            let clauses: Vec<String> = faults.into_iter().map(|f| f.text).collect();
            if settled {
                return Err(HypothesisError::Fails(clauses.join("; ")));
            }
            return Err(HypothesisError::Unsettled(clauses));
        }

        let mut findings = Vec::new();
        for input in &inputs {
            findings.push(format!("polarity {}: {}", input.name, polarity_text(input)));
        }
        for p in &h.predictions {
            for input in &inputs {
                let Some(c) = input.hypercases.get(&test_id(&p.test)) else {
                    continue;
                };
                let want = if input.pol == Some(Polarity::AntiP) {
                    &p.anti_p
                } else {
                    &p.p
                };
                if let (Some(want), Some(pol @ (Polarity::P | Polarity::AntiP))) = (want, input.pol)
                    && !meets(c, want)
                {
                    findings.push(format!(
                        "violation {} {}: predicted {} for {pol}, {}; committed {}{}",
                        input.name,
                        p.test,
                        quote_bytes(&predicted(want)),
                        input.sources,
                        committed(c),
                        gap_note(input, c)
                    ));
                }
                if !p.same_outcome || input.base.is_empty() {
                    continue;
                }
                let Some(base) = by_name.get(&input.base).map(|&i| &inputs[i]) else {
                    continue;
                };
                let (Some(base_pol), Some(pol)) = (base.pol, input.pol) else {
                    continue;
                };
                if !opposite(base_pol, pol) {
                    continue;
                }
                let Some(bc) = base.hypercases.get(&test_id(&p.test)) else {
                    continue;
                };
                if let (Some(bo), Some(o)) = (&bc.outcome, &c.outcome)
                    && same_outcome(bo, o)
                {
                    continue;
                }
                findings.push(format!(
                    "violation {} {}: predicted the base's outcome over a pair, the base {base_pol}, {}, and this input {pol}, {}; the base committed {}, and this input {}{}{}",
                    input.name,
                    p.test,
                    base.sources,
                    input.sources,
                    committed(bc),
                    committed(c),
                    gap_note(base, bc),
                    gap_note(input, c)
                ));
            }
        }
        Ok(findings)
    }

    /// Whether the package registers the test of that name. Go: registers.
    fn registers(&self, test: &str) -> bool {
        self.tests.iter().any(|t| t.name == test)
    }

    /// The inputs over the corpora a hypothesis's predicate reaches whose
    /// nodes didn't run, so the predicate didn't classify them. Go:
    /// unrunInputs.
    pub(crate) fn unrun_inputs(
        &self,
        h: &RegisteredHypothesis,
        hypercases: &[Hypercase],
    ) -> Vec<String> {
        if h.predicate.is_none() {
            return Vec::new();
        }
        let no_paths = Vec::new();
        let paths = self
            .predicate_paths
            .get(h.name.as_str())
            .unwrap_or(&no_paths);
        let ran = self.ran.lock().expect("the inputs that ran");
        let mut missing = Vec::new();
        let mut seen = BTreeSet::new();
        for c in hypercases {
            let name = c.input_name();
            if !seen.insert(name.clone()) {
                continue;
            }
            if !paths.iter().any(|p| p.corpus == c.r#type) {
                continue;
            }
            if !ran.contains(&name) {
                missing.push(name);
            }
        }
        missing
    }
}

impl RegisteredHypothesis {
    /// The hypothesis as its package's registry records it. Go: entry.
    pub(crate) fn entry(&self, r: &Runner) -> registry::Hypothesis {
        let name = self.name.as_str();
        registry::Hypothesis {
            property: self.property.name.as_str().to_owned(),
            predicate: self.predicate.as_ref().map(|p| registry::Predicate {
                description: p.description.clone(),
                consumes: crate::regfile::type_name(p.consumes),
                corpora: r.predicate_corpora.get(name).cloned().unwrap_or_default(),
                paths: r.predicate_paths.get(name).cloned().unwrap_or_default(),
            }),
            predictions: self
                .predictions
                .iter()
                .map(|p| registry::Prediction {
                    test: p.test.clone(),
                    p: p.p.as_ref().map(lossy_predicted).unwrap_or_default(),
                    anti_p: p.anti_p.as_ref().map(lossy_predicted).unwrap_or_default(),
                    same_outcome: p.same_outcome,
                })
                .collect(),
        }
    }
}

/// An outcome as a registry records a prediction of it, its bytes read as
/// UTF-8: they are a prediction's, which is a Rust string.
fn lossy_predicted(o: &Outcome) -> String {
    String::from_utf8_lossy(&predicted(o)).into_owned()
}

/// An input's polarity, and where it came from, as its line of findings
/// gives them. Go: polarityText.
fn polarity_text(input: &HypothesisInput<'_>) -> String {
    let mut s = match input.pol {
        None => "unclassified".to_owned(),
        Some(pol) => format!("{pol}, {}", input.sources),
    };
    if let Some(p) = &input.pred
        && !p.stopped.is_empty()
    {
        s += &format!("; the input stopped at {} before the predicate", p.stopped);
        match input.hypercases.get(&test_id(&p.stopped)) {
            Some(c) if !c.gap.is_empty() => {
                s += &format!(" (known gap: {} {})", input.name, p.stopped);
            }
            Some(c) if !c.variant_gap.is_empty() => {
                s += &format!(" (known gap: {})", input.name);
            }
            _ => {}
        }
    }
    s
}

/// What an input's properties section states, as its line is written. Go:
/// statedText.
fn stated_text(p: Polarity, property: &str) -> String {
    Statement {
        property: property.to_owned(),
        anti: p == Polarity::AntiP,
    }
    .to_string()
}

/// The morphisms a predicate's answer followed, nearest the predicate
/// first as a registry records them, in the order the morphisms run: "
/// through import, then parse". It is "" for a predicate over its corpus
/// type. Go: through.
fn through(morphisms: &[String]) -> String {
    if morphisms.is_empty() {
        return String::new();
    }
    let order: Vec<&str> = morphisms.iter().rev().map(String::as_str).collect();
    format!(" through {}", order.join(", then "))
}

/// Whether two polarities make a pair: one P and the other anti-P. Go:
/// opposite.
fn opposite(a: Polarity, b: Polarity) -> bool {
    matches!(
        (a, b),
        (Polarity::P, Polarity::AntiP) | (Polarity::AntiP, Polarity::P)
    )
}

/// Whether a hypercase's committed outcome is the predicted one. A hypercase with no
/// outcome file meets no prediction. Go: meets.
fn meets(c: &Hypercase, want: &Outcome) -> bool {
    c.outcome.as_ref().is_some_and(|o| same_outcome(o, want))
}

/// A hypercase's committed outcome as a finding quotes it. Go: committed.
fn committed(c: &Hypercase) -> String {
    match &c.outcome {
        None => "no outcome".to_owned(),
        Some(o) => quote_bytes(&predicted(o)),
    }
}

/// The known gap behind a hypercase: its own gap; the gap that marks its input,
/// a perturbation's variant, by the input's name; or, for a hypercase where
/// the input stopped, the line on the hypercase of the morphism where it
/// stopped. Go: gapNote.
fn gap_note(input: &HypothesisInput<'_>, c: &Hypercase) -> String {
    if !c.gap.is_empty() {
        return format!(" (known gap: {} {})", input.name, c.test.name());
    }
    if !c.variant_gap.is_empty() {
        return format!(" (known gap: {})", input.name);
    }
    if let Some(Outcome::Stopped { morphism }) = &c.outcome
        && let Some(l) = input
            .hypercases
            .get(&TestId::new(morphism.as_str(), c.test.lang()))
        && !l.gap.is_empty()
    {
        return format!(" (known gap: {} {})", input.name, l.test.name());
    }
    String::new()
}

/// "its archives are" for one directory, and "their archives are" for
/// more. Go: itsTheir.
fn its_their(n: usize) -> &'static str {
    if n == 1 {
        "its archives are"
    } else {
        "their archives are"
    }
}

/// What each predicate said of each input whose hypercases ran, by the
/// hypothesis's name and then the input's. Go: the runner's classified.
pub(crate) type Classified = BTreeMap<String, BTreeMap<String, Classification>>;
