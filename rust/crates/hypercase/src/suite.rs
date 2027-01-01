// Ported from github.com/sdboyer/hypercase/suite.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::{Any, TypeId, type_name};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use crate::Error;
use crate::archive::{Gap, Name, TestId, View};
use crate::classify::{Classifier, ErasedClassifier};
use crate::decl::{Output, ProbeFn};
use crate::perturbations::Perturbation;
use crate::t::T;
use crate::toolchain::LANG;

/// A test of the matrix: it covers a class of outputs, or one command. `In`
/// is the type the suite consumes: a corpus type, for the raw trees, or a
/// stage, the product of a value morphism. The suite runs over every archive
/// whose corpus type reaches `In` through the registered morphisms, and its
/// files for an input are that hypercase's files, under `out/<name>/<lang>/`. A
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
    /// The test's name, and that of its directory, `out/<name>/<lang>/`. Test
    /// names are unique per language per corpus root, morphisms' and
    /// suites' together.
    pub name: Name,
    /// What the suite does. It is required.
    pub description: String,
    /// Decides whether an input is for the suite, from the value of the
    /// type it consumes alone. When it says no, it gives the reason, one
    /// line with no space at either end and no semicolon, as an outcome's
    /// detail is, and the hypercase is skipped: it runs nothing. A suite with no
    /// probe is for every input. A probe says no only to an input the suite
    /// can never apply to. An input the test gets wrong today is a known
    /// gap, a line in its archive's gaps section.
    pub probe: Option<ProbeFn<In>>,
    /// Declares every file the suite's hypercases may write, stdout.txt,
    /// stderr.txt and error.txt included. A file no declaration matches
    /// fails its hypercase, and so does one that two declarations match.
    pub outputs: Vec<Output>,
    /// Runs the test on one input, as a Rust test does: it reads the
    /// input's flaws with [`T::has`], calls the code under test, and
    /// fails with [`T::error`] when the code did wrong. It writes the hypercase's
    /// files with [`T::write_file`], the error the code returned with
    /// [`T::write_error`], and what the code wrote with [`T::stdout`] and
    /// [`T::stderr`], compared as stdout.txt and stderr.txt. Whether the
    /// hypercase passes is the test's call, made through its T.
    pub run: RunFn<In>,
    /// Refines the outcomes of the suite's hypercases that ran and returned. A
    /// suite with none leaves them unrefined.
    pub classifier: Option<Classifier<In>>,
}

/// A suite's function: [`Suite::run`]. It receives the hypercase's [`T`] and
/// the value of the type the suite consumes. Go: `func(t *T, in In)`.
pub type RunFn<In> = Arc<dyn Fn(&T, &In) + Send + Sync>;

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
/// # use std::sync::Arc;
/// # use hypercase::archive::Name;
/// # use hypercase::Suite;
/// let echo: Suite<String> = Suite {
///     name: Name::new("echo"),
///     description: "Echoes.".to_owned(),
///     probe: None,
///     outputs: Vec::new(),
///     run: Arc::new(|_, _| {}),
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

/// The test of the given name, as this hypercase runs it: in its language,
/// [`LANG`]'s Rust side, which follows the test's name wherever an archive
/// or a hypercase's address names the test, as `out/<test>/<lang>/`. Go: testID.
pub(crate) fn test_id(name: &str) -> TestId {
    TestId::new(name, LANG.rust)
}

/// The lines of `gaps` that mark hypercases of this hypercase's tests, and the
/// variants its perturbations make: those in its language, as
/// [`Gap::lang`] gives it. A line in another language marks a hypercase that
/// language's hypercase runs, or a variant it makes. Go: ownGaps.
pub(crate) fn own_gaps(gaps: Vec<Gap>) -> Vec<Gap> {
    gaps.into_iter().filter(|g| g.lang() == LANG.rust).collect()
}

/// An erased probe, of a suite's test: Go's `func(in any) (string,
/// bool)`.
pub(crate) type ErasedProbe = Arc<dyn Fn(&dyn Any) -> Result<(), String> + Send + Sync>;

/// An erased suite's function.
pub(crate) type ErasedRun = Arc<dyn Fn(&T, &dyn Any) + Send + Sync>;

/// A test with its type erased: a suite's, or a morphism's. Go: aTest.
pub(crate) struct Test {
    pub(crate) name: String,
    pub(crate) description: String,
    /// A raw suite's corpus, or "" for any other test.
    pub(crate) corpus: String,
    pub(crate) outputs: Vec<Output>,
    pub(crate) consumes: Ty,
    pub(crate) probe: Option<ErasedProbe>,
    /// A suite's function; none for a morphism's test.
    pub(crate) run: Option<ErasedRun>,
    /// A suite's classifier, if it has one.
    pub(crate) classifier: Option<ErasedClassifier>,
    /// The test's morphism, for a morphism's test.
    pub(crate) morphism: Option<Arc<RegisteredMorphism>>,
}

impl Test {
    /// What the test is, in a message.
    pub(crate) fn kind(&self) -> &'static str {
        if self.morphism.is_some() {
            return "morphism";
        }
        "suite"
    }

    /// The test and what it consumes, in a message.
    pub(crate) fn describe(&self) -> String {
        if let Some(l) = &self.morphism {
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

    /// The patterns of the test's output declarations that match a
    /// file's path.
    pub(crate) fn declared(&self, p: &str) -> Vec<String> {
        declared_in(&self.outputs, p)
    }
}

/// The patterns of declarations that match a path. Go: the loops of
/// aTest.declared and morphism.declaredProduct, which drop path.Match's
/// error as a mismatch.
fn declared_in(outputs: &[Output], p: &str) -> Vec<String> {
    outputs
        .iter()
        .filter(|o| jenny::fs::r#match(&o.pattern, p).unwrap_or(false))
        .map(|o| o.pattern.clone())
        .collect()
}

impl<In: 'static> Suite<In> {
    /// The suite's test. Go: Suite.test.
    pub(crate) fn test(self) -> Test {
        self.erase(String::new())
    }

    /// The suite's test, over the archives of `corpus`, or "" for none.
    fn erase(self, corpus: String) -> Test {
        let probe = self
            .probe
            .map(|probe| Arc::new(move |input: &dyn Any| probe(typed::<In>(input))) as ErasedProbe);
        let run = self.run;
        let run = Arc::new(move |t: &T, input: &dyn Any| run(t, typed::<In>(input))) as ErasedRun;
        Test {
            name: self.name.as_str().to_owned(),
            description: self.description,
            corpus,
            outputs: self.outputs,
            consumes: Ty::of::<In>(),
            probe,
            run: Some(run),
            classifier: self.classifier.map(Classifier::erase),
            morphism: None,
        }
    }
}

impl RawSuite {
    /// The suite's test, over the raw input views of its corpus. Go:
    /// Suite.test, for a Suite[fs.FS].
    pub(crate) fn test(self) -> Test {
        let corpus = self.corpus.as_str().to_owned();
        self.suite.erase(corpus)
    }
}

/// A value of the type a test consumes, as its erased function receives
/// it. The runner gives a test only the type it consumes. Go: the type
/// assertion `in.(T)`, which panics on any other.
pub(crate) fn typed<T: 'static>(input: &dyn Any) -> &T {
    match input.downcast_ref::<T>() {
        Some(input) => input,
        None => panic!(
            "hypercase: a test over {} was given another type",
            type_name::<T>()
        ),
    }
}

/// A registered corpus type. Go: corpusType.
pub(crate) struct RegisteredType {
    pub(crate) dir: String,
    pub(crate) description: String,
    pub(crate) go_type: Ty,
    /// Makes a value of the type from its input view.
    pub(crate) new: Arc<dyn Fn(View) -> Rc<dyn Any> + Send + Sync>,
    pub(crate) perturbations: Vec<Arc<Perturbation>>,
}

/// An erased value morphism's function. Go: morphism.run.
pub(crate) type ValueRunFn = Arc<dyn Fn(&T, &dyn Any) -> Result<Rc<dyn Any>, Error> + Send + Sync>;

/// An erased file morphism's function. Go: morphism.files.
pub(crate) type FileRunFn = Arc<dyn Fn(&T, &dyn Any) -> Result<jenny::Files, Error> + Send + Sync>;

/// A registered [`Morphism`](crate::Morphism) or
/// [`FileMorphism`](crate::FileMorphism), owned or used. Go: morphism,
/// of morphism.go.
pub(crate) struct RegisteredMorphism {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) outputs: Vec<Output>,
    pub(crate) input: Ty,
    pub(crate) output: Ty,
    pub(crate) owned: bool,
    /// A value morphism's function.
    pub(crate) run: Option<ValueRunFn>,
    /// A file morphism's: its product is a corpus type, whose input view
    /// `files` makes, and whose files `product` declares.
    pub(crate) file: bool,
    pub(crate) files: Option<FileRunFn>,
    pub(crate) product: Vec<Output>,
}

impl RegisteredMorphism {
    /// The morphism, its kind, and the types it goes from and to, in a
    /// message. Go: describe.
    pub(crate) fn describe(&self) -> String {
        let kind = if self.file {
            "file morphism"
        } else {
            "morphism"
        };
        format!(
            "the {kind} {}, from {} to {}",
            self.name, self.input, self.output
        )
    }

    /// The patterns of a file morphism's product declarations that match a
    /// file's path in its product.
    pub(crate) fn declared_product(&self, p: &str) -> Vec<String> {
        declared_in(&self.product, p)
    }
}

/// The morphism's test, in the package that owns it. Go: morphism.test.
pub(crate) fn morphism_test(l: &Arc<RegisteredMorphism>) -> Test {
    Test {
        name: l.name.clone(),
        description: l.description.clone(),
        corpus: String::new(),
        outputs: l.outputs.clone(),
        consumes: l.input,
        probe: None,
        run: None,
        classifier: None,
        morphism: Some(l.clone()),
    }
}

// Go's isCorpusShape, which tells a value morphism whose product is shaped
// as a corpus type, has no counterpart: a file morphism's product is a
// CorpusType, and registration refuses a value morphism whose product is a
// registered corpus type.
