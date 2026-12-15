// Ported from github.com/sdboyer/hypercase/suite.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::{Any, TypeId, type_name};
use std::fmt;
use std::rc::Rc;

use crate::Error;
use crate::archive::{Name, VIA, View};
use crate::classify::{Classifier, ErasedClassifier};
use crate::decl::{Output, ProbeFn};
use crate::perturbations::Perturbation;
use crate::t::T;

/// A test of the matrix: it covers a class of outputs, or one command.
/// `In` is the type the suite consumes: a corpus type, for the raw trees,
/// or a stage, the product of a value lift. The suite runs over every
/// archive whose corpus type reaches `In` through the registered lifts, and
/// its files for an input are that case's files, under `out/<name>/`. A
/// suite over the raw input views of a directory with no corpus type is a
/// [`RawSuite`].
///
/// A suite has its function. Go's Register refuses a suite with no Run,
/// "the suite echo has no Run"; here it doesn't compile:
///
/// ```compile_fail,E0063
/// # use hypercase::archive::Name;
/// # use hypercase::Suite;
/// let echo: Suite<String> = Suite {
///     name: Name::new("echo"),
///     description: "Echoes.".to_owned(),
///     probe: None,
///     outputs: Vec::new(),
///     classifier: None,
/// };
/// ```
pub struct Suite<In: 'static> {
    /// The test's name, and that of its directory, `out/<name>/`. Test
    /// names are unique per corpus root, lifts' and suites' together.
    pub name: Name,
    /// What the suite does. It is required.
    pub description: String,
    /// Decides whether an input is for the suite, from the value of the
    /// type it consumes alone. When it says no, it gives the reason, one
    /// line with no space at either end and no semicolon, as an outcome's
    /// detail is, and the case is skipped: it runs nothing. A suite with no
    /// probe is for every input. A probe says no only to an input the suite
    /// can never apply to. An input the test gets wrong today is a known
    /// gap, a line in its archive's gaps section.
    pub probe: Option<ProbeFn<In>>,
    /// Declares every file the suite's cases may write, stdout.txt,
    /// stderr.txt and error.txt included. A file no declaration matches
    /// fails its case, and so does one that two declarations match.
    pub outputs: Vec<Output>,
    /// Runs the test on one input, as a Rust test does: it reads the
    /// input's properties with [`T::has`], calls the code under test, and
    /// fails with [`T::error`] when the code did wrong. It writes the case's
    /// files with [`T::write_file`], the error the code returned with
    /// [`T::write_error`], and what the code wrote with [`T::stdout`] and
    /// [`T::stderr`], compared as stdout.txt and stderr.txt. Whether the
    /// case passes is the test's call, made through its T.
    pub run: RunFn<In>,
    /// Refines the outcomes of the suite's cases that ran and returned. A
    /// suite with none leaves them unrefined.
    pub classifier: Option<Classifier<In>>,
}

/// A suite's function: [`Suite::run`]. It receives the case's [`T`] and
/// the value of the type the suite consumes. Go: `func(t *T, in In)`.
pub type RunFn<In> = Rc<dyn Fn(&T, &In)>;

/// A suite over the raw input views of the archives of one directory,
/// `testdata/<corpus>/` under the corpus root, which no corpus type declares.
/// Go: a Suite[fs.FS] whose Corpus names the directory.
///
/// Only a suite over the raw input view names a corpus. Go's Register
/// refuses a suite that consumes another type and names one, "the suite
/// echo consumes … and names the Corpus …"; here only a [`Suite`] of
/// [`View`] makes a RawSuite:
///
/// ```compile_fail,E0599
/// # use std::rc::Rc;
/// # use hypercase::archive::Name;
/// # use hypercase::Suite;
/// let echo: Suite<String> = Suite {
///     name: Name::new("echo"),
///     description: "Echoes.".to_owned(),
///     probe: None,
///     outputs: Vec::new(),
///     run: Rc::new(|_, _| {}),
///     classifier: None,
/// };
/// let raw = echo.raw(Name::new("script"));
/// ```
pub struct RawSuite {
    /// The directory of the archives the suite runs over.
    pub corpus: Name,
    /// The suite, over the raw input view.
    pub suite: Suite<View>,
}

impl Suite<View> {
    /// The suite, over the raw input views of `testdata/<corpus>/`.
    pub fn raw(self, corpus: Name) -> RawSuite {
        RawSuite {
            corpus,
            suite: self,
        }
    }
}

/// A type as the runner tells types apart, and names one in a message.
/// Go: reflect.Type, whose String and the registry's goTypeName name it;
/// here both are [`std::any::type_name`]'s.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ty {
    pub(crate) id: TypeId,
    pub(crate) name: &'static str,
}

impl Ty {
    pub(crate) fn of<T: 'static>() -> Ty {
        Ty {
            id: TypeId::of::<T>(),
            name: type_name::<T>(),
        }
    }
}

impl PartialEq for Ty {
    fn eq(&self, other: &Ty) -> bool {
        self.id == other.id
    }
}

impl Eq for Ty {}

impl std::hash::Hash for Ty {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.id.hash(h)
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// The raw input view's type. Go: fsType, `reflect.TypeFor[fs.FS]()`.
pub(crate) fn fs_type() -> Ty {
    Ty::of::<View>()
}

/// An erased probe, of a suite's column: Go's `func(in any) (string,
/// bool)`.
pub(crate) type ErasedProbe = Rc<dyn Fn(&dyn Any) -> Result<(), String>>;

/// An erased suite's function.
pub(crate) type ErasedRun = Rc<dyn Fn(&T, &dyn Any)>;

/// A test with its type erased: a suite's, or a lift's. Go: column.
pub(crate) struct Column {
    pub(crate) name: String,
    pub(crate) description: String,
    /// A raw suite's corpus, or "" for any other column.
    pub(crate) corpus: String,
    pub(crate) outputs: Vec<Output>,
    pub(crate) consumes: Ty,
    pub(crate) probe: Option<ErasedProbe>,
    /// A suite's function; none for a lift's column.
    pub(crate) run: Option<ErasedRun>,
    /// A suite's classifier, if it has one.
    pub(crate) classifier: Option<ErasedClassifier>,
    /// The column's lift, for a lift's column.
    pub(crate) lift: Option<Rc<RegisteredLift>>,
}

impl Column {
    /// What the column is, in a message.
    pub(crate) fn kind(&self) -> &'static str {
        if self.lift.is_some() {
            return "lift";
        }
        "suite"
    }

    /// The column and what it consumes, in a message.
    pub(crate) fn describe(&self) -> String {
        if let Some(l) = &self.lift {
            return l.describe();
        }
        if !self.corpus.is_empty() {
            return format!(
                "the suite {}, over the raw input views of testdata/{}/",
                self.name, self.corpus
            );
        }
        format!("the suite {}, over {}", self.name, self.consumes)
    }

    /// The patterns of the column's output declarations that match a
    /// file's path.
    pub(crate) fn declared(&self, p: &str) -> Vec<String> {
        declared_in(&self.outputs, p)
    }
}

/// The patterns of declarations that match a path. Go: the loops of
/// column.declared and lift.declaredProduct, which drop path.Match's error
/// as a mismatch.
fn declared_in(outputs: &[Output], p: &str) -> Vec<String> {
    outputs
        .iter()
        .filter(|o| jenny::fs::r#match(&o.pattern, p).unwrap_or(false))
        .map(|o| o.pattern.clone())
        .collect()
}

impl<In: 'static> Suite<In> {
    /// The suite's column. Go: Suite.column.
    pub(crate) fn column(self) -> Column {
        self.erase(String::new())
    }

    /// The suite's column, over the archives of `corpus`, or "" for none.
    fn erase(self, corpus: String) -> Column {
        let probe = self
            .probe
            .map(|probe| Rc::new(move |input: &dyn Any| probe(typed::<In>(input))) as ErasedProbe);
        let run = self.run;
        let run = Rc::new(move |t: &T, input: &dyn Any| run(t, typed::<In>(input))) as ErasedRun;
        Column {
            name: self.name.as_str().to_owned(),
            description: self.description,
            corpus,
            outputs: self.outputs,
            consumes: Ty::of::<In>(),
            probe,
            run: Some(run),
            classifier: self.classifier.map(Classifier::erase),
            lift: None,
        }
    }
}

impl RawSuite {
    /// The suite's column, over the raw input views of its corpus. Go:
    /// Suite.column, for a Suite[fs.FS].
    pub(crate) fn column(self) -> Column {
        let corpus = self.corpus.as_str().to_owned();
        self.suite.erase(corpus)
    }
}

/// A value of the type a column consumes, as its erased function receives
/// it. The runner gives a column only the type it consumes. Go: the type
/// assertion `in.(T)`, which panics on any other.
pub(crate) fn typed<T: 'static>(input: &dyn Any) -> &T {
    match input.downcast_ref::<T>() {
        Some(input) => input,
        None => panic!(
            "hypercase: a column over {} was given another type",
            type_name::<T>()
        ),
    }
}

/// A registered corpus type. Go: corpusType.
pub(crate) struct RegisteredType {
    pub(crate) dir: String,
    pub(crate) description: String,
    pub(crate) go_type: Ty,
    /// Makes a case of the type from its input view.
    pub(crate) new: Rc<dyn Fn(View) -> Rc<dyn Any>>,
    pub(crate) perturbations: Vec<Rc<Perturbation>>,
}

/// An erased value lift's function. Go: lift.run.
pub(crate) type ValueRunFn = Rc<dyn Fn(&T, &dyn Any) -> Result<Rc<dyn Any>, Error>>;

/// An erased file lift's function. Go: lift.files.
pub(crate) type FileRunFn = Rc<dyn Fn(&T, &dyn Any) -> Result<jenny::Files, Error>>;

/// A registered [`Lift`](crate::Lift) or [`FileLift`](crate::FileLift),
/// owned or used. Go: lift, of lift.go.
pub(crate) struct RegisteredLift {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) outputs: Vec<Output>,
    pub(crate) input: Ty,
    pub(crate) output: Ty,
    pub(crate) owned: bool,
    /// A value lift's function.
    pub(crate) run: Option<ValueRunFn>,
    /// A file lift's: its product is a corpus type, whose input view
    /// `files` makes, and whose files `product` declares.
    pub(crate) file: bool,
    pub(crate) files: Option<FileRunFn>,
    pub(crate) product: Vec<Output>,
}

impl RegisteredLift {
    /// The lift, its kind and what it lifts, in a message. Go: describe.
    pub(crate) fn describe(&self) -> String {
        let kind = if self.file { "file lift" } else { "lift" };
        format!(
            "the {kind} {}, from {} to {}",
            self.name, self.input, self.output
        )
    }

    /// The prefix of a file lift's product's sections in a case whose
    /// sections start with `prefix`.
    pub(crate) fn via_dir(&self, prefix: &str) -> String {
        format!("{prefix}{VIA}/{}/", self.name)
    }

    /// The patterns of a file lift's product declarations that match a
    /// file's path in its product.
    pub(crate) fn declared_product(&self, p: &str) -> Vec<String> {
        declared_in(&self.product, p)
    }
}

/// The lift's column, in the package that owns it. Go: lift.column.
pub(crate) fn lift_column(l: &Rc<RegisteredLift>) -> Column {
    Column {
        name: l.name.clone(),
        description: l.description.clone(),
        corpus: String::new(),
        outputs: l.outputs.clone(),
        consumes: l.input,
        probe: None,
        run: None,
        classifier: None,
        lift: Some(l.clone()),
    }
}

// Go's isCorpusShape, which tells a value lift whose product is shaped as a
// corpus type, has no counterpart: a file lift's product is a CorpusType,
// and registration refuses a value lift whose product is a registered
// corpus type.
