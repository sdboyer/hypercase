// Ported from github.com/sdboyer/hypercase/register.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::sync::Arc;

use jenny::fs::valid_path;
use jenny::quote::quote;

use crate::archive::{PARAMS_TREE, VIA, reserved_for, valid_corpus_dir, valid_test_name};
use crate::checks::RegisteredCheck;
use crate::decl::{CorpusType, Flaw, Output, Perturbation, Project, Property, Type};
use crate::inputs::{check_inputs, check_product_inputs};
use crate::internal::erase;
use crate::internal::root::{CorpusRoot, parse_corpus_root};
use crate::perturbations::{self, check_perturbations};
use crate::run::STDOUT_FILE;
use crate::suite::{RegisteredConverter, RegisteredType, Test, Ty, converter_test, fs_type};
use crate::toolchain::ROOT;
use crate::{Check, Converter, CrossCheck, FileConverter, Hypothesis, RawSuite, Suite};

/// What a package declares to hypercase, which its corpus test target
/// builds in the function it passes to [`main`](crate::main): its project,
/// its flaws, its properties, its corpus types, its suites, its corpus
/// checks, its hypotheses, its cross-checks and its options, among them the
/// tests it owns and the converters it uses. A suite
/// registered directly is one the package owns, as one given to [`own`] is.
///
/// A refusal, such as two tests with one name, panics with the message
/// the framework would otherwise print, so no case runs. A check that needs
/// the whole set, such as a perturbation's gives naming a flaw, or the
/// paths from the corpus types to the types the tests consume, waits until
/// the registration is complete, and fails the run before any case runs.
///
/// Only what hypercase registers converts into an [`Item`], so registering
/// a converter or a perturbation directly, or anything else, doesn't
/// compile. Go's Register takes `...any` and refuses those when the package
/// initializes:
///
/// ```compile_fail,E0277
/// # use std::sync::Arc;
/// # use hypercase::archive::Name;
/// # use hypercase::{Converter, Registration};
/// let parse: Converter<String, Vec<String>> = Converter {
///     name: Name::new("parse"),
///     description: "Splits.".to_owned(),
///     outputs: Vec::new(),
///     run: Arc::new(|_, s: &String| Ok(vec![s.clone()])),
/// };
/// Registration::new().register([parse.into()]);
/// ```
#[derive(Default)]
pub struct Registration {
    reg: Registrations,
}

impl Registration {
    /// An empty registration.
    pub fn new() -> Registration {
        Registration::default()
    }

    /// Registers each item, in order. Go: Register, which a package calls
    /// from its init functions; here the registration is built in the
    /// function the test target passes to [`main`](crate::main), before any
    /// case runs, so Go's refusal of a Register once a test started has no
    /// counterpart.
    pub fn register(&mut self, items: impl IntoIterator<Item = Item>) -> &mut Registration {
        for item in items {
            match item.0 {
                ItemKind::Project(p) => self.reg.add_project(p),
                ItemKind::Flaw(p) => self.reg.add_flaw(p),
                ItemKind::Property(p) => self.reg.add_property(p),
                ItemKind::Option(o) => (o.apply)(&mut self.reg),
                ItemKind::Suite(c) => self.reg.add_test(c),
                ItemKind::Check(c) => self.reg.add_check(c),
                ItemKind::Hypothesis(h) => self.reg.add_hypothesis(h),
                ItemKind::CrossCheck(c) => self.reg.add_cross_check(c),
                ItemKind::Type(e) => self.reg.add_type(e),
            }
        }
        self
    }

    /// What the registration holds, for the runner.
    pub(crate) fn into_registrations(self) -> Registrations {
        self.reg
    }
}

/// One thing a [`Registration`] takes: a [`Project`], a [`Flaw`], a
/// [`Property`], a corpus [`Type`], a [`Suite`] or [`RawSuite`], a
/// [`Check`], a [`Hypothesis`], a [`CrossCheck`], or an option,
/// [`RegisterOption`].
pub struct Item(ItemKind);

enum ItemKind {
    Project(Project),
    Flaw(Flaw),
    Property(Property),
    Type(erase::Type),
    Suite(Test),
    Check(Check),
    Hypothesis(Hypothesis),
    CrossCheck(CrossCheck),
    Option(RegisterOption),
}

impl From<Project> for Item {
    fn from(p: Project) -> Item {
        Item(ItemKind::Project(p))
    }
}

impl From<Flaw> for Item {
    fn from(p: Flaw) -> Item {
        Item(ItemKind::Flaw(p))
    }
}

impl From<Property> for Item {
    fn from(p: Property) -> Item {
        Item(ItemKind::Property(p))
    }
}

impl<T: CorpusType> From<Type<T>> for Item {
    fn from(t: Type<T>) -> Item {
        Item(ItemKind::Type(t.erase()))
    }
}

impl<T: 'static> From<Suite<T>> for Item {
    fn from(s: Suite<T>) -> Item {
        Item(ItemKind::Suite(s.test()))
    }
}

impl From<RawSuite> for Item {
    fn from(s: RawSuite) -> Item {
        Item(ItemKind::Suite(s.test()))
    }
}

impl From<Check> for Item {
    fn from(c: Check) -> Item {
        Item(ItemKind::Check(c))
    }
}

impl From<Hypothesis> for Item {
    fn from(h: Hypothesis) -> Item {
        Item(ItemKind::Hypothesis(h))
    }
}

impl From<CrossCheck> for Item {
    fn from(c: CrossCheck) -> Item {
        Item(ItemKind::CrossCheck(c))
    }
}

impl From<RegisterOption> for Item {
    fn from(o: RegisterOption) -> Item {
        Item(ItemKind::Option(o))
    }
}

/// A registration that isn't a declaration: the tests the package owns,
/// the converters it uses, where its corpus root is, that it runs the
/// root-package check, or that it runs its inputs at once. Go: Option.
pub struct RegisterOption {
    apply: Box<dyn FnOnce(&mut Registrations)>,
}

/// One thing [`own`] takes: a [`Suite`] or [`RawSuite`], a converter,
/// [`Converter`] or [`FileConverter`], a [`Perturbation`], a [`Check`], a
/// [`Hypothesis`], or a [`CrossCheck`]. Go's Own takes `...any`, and
/// refuses anything else when the package initializes; here it doesn't
/// compile.
pub struct Owned(OwnedKind);

enum OwnedKind {
    Suite(Test),
    Converter(RegisteredConverter),
    Perturbation(erase::Perturbation),
    Check(Check),
    Hypothesis(Hypothesis),
    CrossCheck(CrossCheck),
}

impl<T: 'static> From<Suite<T>> for Owned {
    fn from(s: Suite<T>) -> Owned {
        Owned(OwnedKind::Suite(s.test()))
    }
}

impl From<RawSuite> for Owned {
    fn from(s: RawSuite) -> Owned {
        Owned(OwnedKind::Suite(s.test()))
    }
}

impl<In: 'static, Out: 'static> From<Converter<In, Out>> for Owned {
    fn from(l: Converter<In, Out>) -> Owned {
        Owned(OwnedKind::Converter(l.converter()))
    }
}

impl<In: 'static, Out: CorpusType> From<FileConverter<In, Out>> for Owned {
    fn from(l: FileConverter<In, Out>) -> Owned {
        Owned(OwnedKind::Converter(l.converter()))
    }
}

impl<T: CorpusType> From<Perturbation<T>> for Owned {
    fn from(t: Perturbation<T>) -> Owned {
        Owned(OwnedKind::Perturbation(t.erase()))
    }
}

impl From<Check> for Owned {
    fn from(c: Check) -> Owned {
        Owned(OwnedKind::Check(c))
    }
}

impl From<Hypothesis> for Owned {
    fn from(h: Hypothesis) -> Owned {
        Owned(OwnedKind::Hypothesis(h))
    }
}

impl From<CrossCheck> for Owned {
    fn from(c: CrossCheck) -> Owned {
        Owned(OwnedKind::CrossCheck(c))
    }
}

/// One thing `r#use` takes: a converter, [`Converter`] or
/// [`FileConverter`]. Go's Use takes `...any`, and refuses a perturbation,
/// a suite or anything else when the package initializes; here it doesn't
/// compile:
///
/// ```compile_fail,E0277
/// # use std::sync::Arc;
/// # use hypercase::archive::Name;
/// # use hypercase::{r#use, Suite};
/// let echo: Suite<String> = Suite {
///     name: Name::new("echo"),
///     description: "Echoes.".to_owned(),
///     probe: None,
///     outputs: Vec::new(),
///     run: Arc::new(|_, _| {}),
///     classifier: None,
/// };
/// r#use([echo.into()]);
/// ```
pub struct Used(RegisteredConverter);

impl<In: 'static, Out: 'static> From<Converter<In, Out>> for Used {
    fn from(l: Converter<In, Out>) -> Used {
        Used(l.converter())
    }
}

impl<In: 'static, Out: CorpusType> From<FileConverter<In, Out>> for Used {
    fn from(l: FileConverter<In, Out>) -> Used {
        Used(l.converter())
    }
}

/// The option that registers the tests the package owns: suites, and
/// converters, [`Converter`] and [`FileConverter`] values. The package runs
/// their cases, and writes and judges their sections. One package owns each
/// test, by its name and language.
///
/// It also takes the corpus checks, the hypotheses and the cross-checks the
/// package owns: it runs them, and writes and judges their findings.
///
/// It also takes the perturbations the package owns: it writes their
/// variants' inputs, and judges them against what the perturbations make.
/// Every package's normal run fails a variant the perturbation makes whose
/// inputs make no input view; for a base the perturbation declines, the
/// owner's normal run fails on any inputs the archive commits. Every
/// package's update runs the variants' cases on what the perturbations
/// make, and every normal run on the inputs the archive commits. So after a
/// perturbation changed, the update of a package that doesn't own it, alone,
/// leaves that package's normal run failing on each case whose output on
/// those inputs differs from what the update wrote, until the workspace's
/// update rewrites them. A corpus type the package registers lists each,
/// and in each language one package owns each perturbation. Go: Own.
pub fn own(tests: impl IntoIterator<Item = Owned>) -> RegisterOption {
    let tests: Vec<Owned> = tests.into_iter().collect();
    RegisterOption {
        apply: Box::new(move |r: &mut Registrations| {
            for item in tests {
                match item.0 {
                    OwnedKind::Suite(c) => r.add_test(c),
                    OwnedKind::Check(c) => r.add_check(c),
                    OwnedKind::Hypothesis(h) => r.add_hypothesis(h),
                    OwnedKind::CrossCheck(c) => r.add_cross_check(c),
                    OwnedKind::Converter(mut l) => {
                        l.owned = true;
                        r.add_converter(l)
                    }
                    OwnedKind::Perturbation(e) => {
                        r.own_perturbation(Arc::new(perturbations::Perturbation::new(e)))
                    }
                }
            }
        }),
    }
}

/// The option that registers converters, [`Converter`] and
/// [`FileConverter`] values, whose products the package's tests read, and
/// whose tests another package owns. The package computes their products,
/// and neither writes nor judges their sections. Converting still stops at
/// a converter that has no product, before the package's cases past it, and
/// what the converter writes, to stderr and with
/// [`T::write_file`](crate::T::write_file), is dropped. A file converter's
/// product is the exception in a normal run: the package's cases past it
/// read the product and the outcome the archive commits, as every package's
/// do, and the converter doesn't run. Go: Use.
pub fn r#use(converters: impl IntoIterator<Item = Used>) -> RegisterOption {
    let converters: Vec<Used> = converters.into_iter().collect();
    RegisterOption {
        apply: Box::new(move |r: &mut Registrations| {
            for l in converters {
                r.add_converter(l.0);
            }
        }),
    }
}

/// The option that passes the package's corpus root, as a clean slash path
/// relative to the workspace root, such as tutorial/step03, or `..` for the
/// directory above it: the path is `.`, or else none of its names is empty or
/// `.`, and each `..` comes first, so it has no slash at either end.
/// `root(".")` passes the workspace root itself, which a package elsewhere that
/// registers [`root_package`] names so. Without it, the corpus root is the
/// workspace root. Corpora live under the corpus root, at `testdata/<corpus>/`,
/// and every package over one corpus root shares its archives. The corpus root
/// is a directory of the package's git repository, by a path through no
/// symbolic link, and the repository's top has the package's registry, which
/// records the corpus root, where each command finds it. A corpus root outside
/// the workspace lets a project keep each language's code in a directory of its
/// own. A package download is in no git repository, so [`main`](crate::main)
/// run from one fails. Registering it panics with hypercase's refusal when
/// `dir` is not a clean slash path relative to the workspace root, or when the
/// registration already has a corpus root. Go: Root.
pub fn root(dir: &str) -> RegisterOption {
    let dir = dir.to_owned();
    RegisterOption {
        apply: Box::new(move |r: &mut Registrations| {
            if r.root_set {
                refuse(&format!(
                    "Register was given hypercase.Root a second time, with {}. A package has one corpus root; pass it once.",
                    quote(&dir)
                ));
            }
            let Ok(c) = parse_corpus_root(&dir) else {
                refuse(&format!(
                    "hypercase.Root was given {}, which is not a clean slash path relative to the {}, such as walkthrough/step05, or .. for the directory above it. Pass the corpus root's path.",
                    quote(&dir),
                    ROOT.rust
                ));
            };
            r.root = c;
            r.root_set = true;
        }),
    }
}

/// The option that registers the root-package check for the package's
/// corpus root. In each language whose tests run over a corpus root, one
/// package registers it: for the workspace-root corpus, the workspace's
/// root package, or a package elsewhere that names the workspace root with
/// [`root`]`(".")`. While none of a language's registries over the corpus
/// root records the check, a normal run of any language over it fails, and
/// the report and the view refuse the registries. [`main`](crate::main)
/// runs the check first, before the package's cases, in normal runs only.
/// It reads every package's registry and every archive under the root, and
/// reports what no test owns.
///
/// It also compares the files of the languages whose tests run over the corpus
/// root. A test of one name is one test, which each language runs, so each of
/// its cases commits the same files in every language: its case on the base,
/// and on each hand-written variant, and on the variants of a perturbation of
/// one name, each language's case on the variant its own perturbation makes. A
/// perturbation of one name is one perturbation, so each language's variant of
/// an input has the same in/ tree and delete section, or the same declined
/// section, and a variant that one language makes and another declines differs.
/// A case that commits no file, or a variant no section, as one whose
/// language's update hasn't written it yet, isn't compared, nor is a case a gap
/// marks, nor a variant a gap marks and the cases on it, which the gap says are
/// wrong: the check compares the others with each other, where at least two
/// remain. Where the variants that commit sections and that no gap marks, of
/// one at least, are each the same as a marked one, the gap is closed, and the
/// check fails. Go: RootPackage.
pub fn root_package() -> RegisterOption {
    RegisterOption {
        apply: Box::new(|r: &mut Registrations| {
            if r.root_package {
                refuse(
                    "Register was given hypercase.RootPackage a second time. Register the root-package check once.",
                );
            }
            r.root_package = true;
        }),
    }
}

/// The option that runs the inputs of each corpus the package reads at once:
/// [`main`](crate::main) runs each archive's inputs on a thread of its own,
/// beside the corpus's other archives, as many at once as the harness's
/// `--test-threads` gives, or, without it, `RUST_TEST_THREADS`, or, without
/// that, as many as [`std::thread::available_parallelism`] counts.
/// `--test-threads 0`, a `RUST_TEST_THREADS` that isn't a whole number of 1 or
/// more, and, without either, a machine whose parallelism can't be counted each
/// fail the run, saying why, unless it only lists its tests. An archive's own
/// inputs run in order on its thread, as without the option: its base's cases,
/// then each variant's, then, in an update, the write of what they made. An
/// input's tests run in order too, since they share its converters' products.
/// The corpora run one after another, and what runs before them, such as the
/// root-package check, and after them, such as the corpus checks, runs as
/// without the option.
///
/// Each archive's thread is named after the archive, `<corpus>/<archive>`,
/// and has a stack of 8 MiB, the main thread's on Linux and macOS, where the
/// cases run without the option. A panic on it that nothing catches prints
/// where the harness reports the step it struck in, as without the option,
/// under the thread's name, in the form std's panic hook gives it as
/// `RUST_BACKTRACE` asks: unset or `0`, std's note on backtraces follows the
/// first such panic; `full`, a backtrace in std's full form follows each;
/// and any other value, one in std's short form, with std's note on what
/// that form leaves out. The backtrace's frames aren't those std's hook
/// prints.
///
/// What the run writes is what a run of one input at a time writes, byte for
/// byte, and the harness reports each case, with its messages, in the order
/// such a run does. A bug in hypercase can make the two runs differ
/// ([sdboyer/hypercase#268](https://github.com/sdboyer/hypercase/issues/268)):
/// where one of hypercase's own steps panics right after a case that panicked,
/// a run one at a time doesn't run the archive's next case, and the archive's
/// thread runs it, before the archive's write. The package's suites,
/// converters, probes, predicates and project hooks then run on several threads
/// at once, which is why each function a package registers is `Send + Sync`;
/// the values of an archive's inputs, and what its converters make of them, are
/// made and read on its thread alone. Registering it panics with hypercase's
/// refusal when the registration already has it. Go: ConcurrentInputs.
pub fn concurrent_inputs() -> RegisterOption {
    RegisterOption {
        apply: Box::new(|r: &mut Registrations| {
            if r.concurrent_inputs {
                refuse(
                    "Register was given hypercase.ConcurrentInputs a second time. Pass it once.",
                );
            }
            r.concurrent_inputs = true;
        }),
    }
}

/// What the package registered. Go: registrations, held in the package
/// global reg; here the [`Registration`] value holds it, so it has no
/// mutex and no "started" flag.
pub(crate) struct Registrations {
    pub(crate) project: Option<Project>,
    pub(crate) flaws: Vec<Flaw>,
    pub(crate) properties: Vec<Property>,
    pub(crate) types: Vec<Arc<RegisteredType>>,
    /// The converters, owned and used.
    pub(crate) converters: Vec<Arc<RegisteredConverter>>,
    /// The owned suites and converters.
    pub(crate) tests: Vec<Arc<Test>>,
    /// The perturbations given to [`own`].
    pub(crate) owned_perturbations: Vec<Arc<perturbations::Perturbation>>,
    /// The corpus checks, the hypotheses and the cross-checks.
    pub(crate) checks: Vec<RegisteredCheck>,
    /// The corpus root, relative to the workspace root.
    pub(crate) root: CorpusRoot,
    pub(crate) root_set: bool,
    pub(crate) root_package: bool,
    pub(crate) concurrent_inputs: bool,
}

impl Default for Registrations {
    fn default() -> Registrations {
        Registrations {
            project: None,
            flaws: Vec::new(),
            properties: Vec::new(),
            types: Vec::new(),
            converters: Vec::new(),
            tests: Vec::new(),
            owned_perturbations: Vec::new(),
            checks: Vec::new(),
            root: CorpusRoot::workspace_root(),
            root_set: false,
            root_package: false,
            concurrent_inputs: false,
        }
    }
}

impl Registrations {
    /// Go: addProject, whose checks of the update variable and the issue
    /// links are decl::UpdateVar's and decl::IssueLink's constructors'.
    fn add_project(&mut self, p: Project) {
        if self.project.is_some() {
            refuse(
                "Register was given a decl.Project a second time. Register the project once per package.",
            );
        }
        self.project = Some(p);
    }

    /// Go: addFlaw, whose check of the name is Name's.
    fn add_flaw(&mut self, p: Flaw) {
        for o in &self.flaws {
            if o.name == p.name {
                refuse(&format!(
                    "two flaws are named {}. Register each flaw once.",
                    p.name
                ));
            }
        }
        self.flaws.push(p);
    }

    /// Go: addTest. A suite's name, its corpus's and its classifier's are
    /// Names, its run and its classifier's function are required fields, and
    /// only a suite over the raw input view names a corpus, so Go's refusals
    /// of those don't arise.
    pub(crate) fn add_test(&mut self, c: Test) {
        if c.consumes == fs_type() && c.corpus.is_empty() {
            refuse(&format!(
                "the suite {} consumes fs.FS and names no Corpus. Name the directory of the archives it runs over, testdata/<corpus>/ under the corpus root, or consume a corpus type.",
                c.name
            ));
        }
        // The corpus follows the naming rule, as a Name does, so one
        // valid_corpus_dir refuses is a reserved one.
        if !c.corpus.is_empty() && !valid_corpus_dir(&c.corpus) {
            refuse(&format!(
                "the suite {} names the corpus {}, a name reserved for {}. Name another directory.",
                c.name,
                c.corpus,
                reserved_for(&c.corpus)
            ));
        }
        for t in &self.types {
            if !c.corpus.is_empty() && t.dir == c.corpus {
                refuse_corpus_of_type(&c, t);
            }
        }
        check_patterns("suite", &c.name, &c.outputs);
        check_inputs("suite", &c.name, &c.outputs);
        self.check_test_name("suite", &c.name, &c.describe());
        self.tests.push(Arc::new(c));
    }

    /// Go: addConverter. A converter's name is a Name, and its run a
    /// required field, so of Go's refusals of the two kinds only a file
    /// converter's empty Product arises, and a value converter's product
    /// that is a corpus type, which only a registered corpus type tells.
    pub(crate) fn add_converter(&mut self, l: RegisteredConverter) {
        if l.file {
            if l.product.is_empty() {
                refuse(&format!(
                    "the file converter {} declares no Product. Declare the product's files in Product, each with a pattern and a description, as a suite declares its outputs.",
                    l.name
                ));
            }
            check_product_patterns(&l);
            check_product_inputs(&l);
        } else if self.types.iter().any(|t| t.go_type == l.output) {
            refuse_value_of_type(&l);
        }
        check_patterns("converter", &l.name, &l.outputs);
        check_inputs("converter", &l.name, &l.outputs);
        for o in &l.outputs {
            if o.pattern == STDOUT_FILE {
                refuse(&format!(
                    "the converter {} declares the output stdout.txt, which a converter never writes: what it writes to t.Stderr is its stderr.txt. Remove the declaration.",
                    l.name
                ));
            }
        }
        for o in &self.converters {
            if o.name != l.name || o.input != l.input || o.output != l.output {
                continue;
            }
            if o.owned && l.owned {
                refuse(&format!(
                    "the converter {} is given to hypercase.Own twice. Own it once.",
                    l.name
                ));
            } else if !o.owned && !l.owned {
                refuse(&format!(
                    "the converter {} is given to hypercase.Use twice. Use it once.",
                    l.name
                ));
            } else {
                refuse(&format!(
                    "the converter {} is given to both hypercase.Own and hypercase.Use. A package owns a converter, or only uses it: pass it to one.",
                    l.name
                ));
            }
        }
        self.check_test_name("converter", &l.name, &l.describe());
        let l = Arc::new(l);
        self.converters.push(l.clone());
        if l.owned {
            self.tests.push(Arc::new(converter_test(&l)));
        }
    }

    fn check_test_name(&self, kind: &str, name: &str, what: &str) {
        // The name follows the naming rule, as a Name does, so a name
        // valid_test_name refuses is one of those.
        if !valid_test_name(name) {
            refuse(&format!(
                "the {kind} name {name} is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the {kind}."
            ));
        }
        for c in &self.tests {
            if c.name == name {
                refuse(&format!(
                    "two tests are named {name}: {}, and {what}. Test names are unique; rename one.",
                    c.describe()
                ));
            }
        }
        for l in &self.converters {
            if l.name == name {
                refuse(&format!(
                    "two tests are named {name}: {}, and {what}. Test names are unique; rename one.",
                    l.describe()
                ));
            }
        }
    }

    /// Go: addType. A corpus type's directory and its perturbations' names are
    /// Names, so Go's refusals of them don't arise.
    pub(crate) fn add_type(&mut self, e: erase::Type) {
        let t = RegisteredType {
            dir: e.dir.as_str().to_owned(),
            description: e.description,
            go_type: Ty {
                id: e.type_id,
                name: e.type_name,
            },
            new: e.new,
            perturbations: e
                .perturbations
                .into_iter()
                .map(|tr| Arc::new(perturbations::Perturbation::new(tr)))
                .collect(),
        };
        // Go refuses a value converter whose product is a corpus type as
        // the converter is registered, by the product's shape; here only
        // the corpus type's registration tells, so a converter registered
        // before its product's type is refused here, with the converter's
        // message.
        for l in &self.converters {
            if !l.file && l.output == t.go_type {
                refuse_value_of_type(l);
            }
        }
        // The directory follows the naming rule, as a Name does, so one
        // valid_corpus_dir refuses is a reserved one.
        if !valid_corpus_dir(&t.dir) {
            refuse(&format!(
                "the corpus type {} declares the directory {}, a name reserved for {}. Name another directory.",
                t.go_type,
                t.dir,
                reserved_for(&t.dir)
            ));
        }
        for o in &self.types {
            if o.go_type == t.go_type && o.dir == t.dir {
                refuse(&format!(
                    "the corpus type {} is registered twice. Register it once.",
                    t.go_type
                ));
            } else if o.dir == t.dir {
                refuse(&format!(
                    "two corpus types declare the directory {}: {} and {}. An archive's directory gives its type; declare another directory for one of them.",
                    t.dir, o.go_type, t.go_type
                ));
            } else if o.go_type == t.go_type {
                refuse(&format!(
                    "the corpus type {} is declared twice, with the directories {} and {}. A corpus type has one directory; register one declaration.",
                    t.go_type, o.dir, t.dir
                ));
            }
        }
        for c in &self.tests {
            if c.corpus == t.dir {
                refuse_corpus_of_type(c, &t);
            }
        }
        check_perturbations(&t);
        self.types.push(Arc::new(t));
    }
}

/// Refuses a value converter whose product is a corpus type: Go's
/// addConverter, for a hypercase.Converter whose product is shaped as a
/// corpus type.
fn refuse_value_of_type(l: &RegisteredConverter) -> ! {
    refuse(&format!(
        "the converter {} is a hypercase.Converter, and its product, {}, is shaped as a corpus type, whose input view is files. Declare it as a hypercase.FileConverter, whose Run makes the product's files, or make the product a stage, a type that isn't a named fs.FS wrapper.",
        l.name, l.output
    ))
}

pub(crate) fn check_listed(what: &str, field: &str, ps: &[Flaw]) {
    for (i, p) in ps.iter().enumerate() {
        for q in &ps[..i] {
            if p.name == q.name {
                refuse(&format!(
                    "{what} {} {} twice. List each flaw once.",
                    field.to_lowercase(),
                    p.name
                ));
            }
        }
    }
}

fn check_patterns(kind: &str, name: &str, outputs: &[Output]) {
    for o in outputs {
        if jenny::fs::r#match(&o.pattern, "").is_err()
            || !valid_path(&o.pattern)
            || o.pattern == "."
        {
            refuse(&format!(
                "the {kind} {name} declares an output with the pattern {}, which is not a pattern of slash paths under out/{name}/ in the syntax of path.Match. Fix the pattern.",
                quote(&o.pattern)
            ));
        }
        // A pattern that may match a path under via/, as */x may, and
        // other paths too, is left to the run, which fails a case on an
        // output there.
        if o.pattern
            .split_once('/')
            .is_some_and(|(first, _)| matches_only(first, VIA))
        {
            refuse(&format!(
                "the {kind} {name} declares an output with the pattern {}, under via/, where an inputs file names a file converter's product. Declare the output outside via/.",
                quote(&o.pattern)
            ));
        }
    }
}

/// Whether the path.Match pattern of one path segment, `pattern`, matches
/// `name` and nothing else: whether each of its terms matches one
/// character, `name`'s, as a character, an escaped one, or a class that
/// admits only it does. A pattern it can't read, which path.Match refuses,
/// matches nothing only. Go: matchesOnly.
pub(crate) fn matches_only(pattern: &str, name: &str) -> bool {
    let mut got = String::new();
    let mut rest = pattern;
    while let Some(first) = rest.chars().next() {
        let read = match first {
            '*' | '?' => return false,
            '[' => only_in_class(&rest[1..]),
            _ => pattern_char(rest),
        };
        let Some((c, after)) = read else {
            return false;
        };
        got.push(c);
        rest = after;
    }
    got == name
}

/// The one character a character class admits, read after its `[`, and the
/// pattern after its `]`; or none, for a class that admits more than one
/// character, or none, as a negated one does, and for one it can't read.
/// Go: onlyInClass.
fn only_in_class(pattern: &str) -> Option<(char, &str)> {
    if pattern.starts_with('^') {
        return None;
    }
    let (mut c, mut rest, mut n) = ('\0', pattern, 0);
    loop {
        if rest.is_empty() {
            return None;
        }
        if n > 0 && rest.starts_with(']') {
            return Some((c, &rest[1..]));
        }
        let (lo, mut after) = pattern_char(rest)?;
        let mut hi = lo;
        if let Some(range) = after.strip_prefix('-') {
            (hi, after) = pattern_char(range)?;
        }
        if lo != hi || n > 0 && lo != c {
            return None;
        }
        (c, rest, n) = (lo, after, n + 1);
    }
}

/// One character of a pattern, or an escaped one, and the pattern after
/// it; or none, at a `\` that ends the pattern. Go: patternChar.
fn pattern_char(pattern: &str) -> Option<(char, &str)> {
    let pattern = pattern.strip_prefix('\\').unwrap_or(pattern);
    let c = pattern.chars().next()?;
    Some((c, &pattern[c.len_utf8()..]))
}

fn check_product_patterns(l: &RegisteredConverter) {
    for o in &l.product {
        let tree = o
            .pattern
            .split_once('/')
            .map_or(o.pattern.as_str(), |(t, _)| t);
        if !valid_pattern(&o.pattern) {
            refuse(&format!(
                "the converter {} declares a product file with the pattern {}, which is not a pattern of slash paths in its product's input view, in the syntax of path.Match. Fix the pattern.",
                l.name,
                quote(&o.pattern)
            ));
        } else if !o.pattern.contains('/') {
            refuse(&format!(
                "the converter {} declares a product file with the pattern {}, which matches only files outside any tree. A product's file is in a tree, a top-level directory of its input view, as sheet/A1 is: fix the pattern.",
                l.name,
                quote(&o.pattern)
            ));
        } else if tree == PARAMS_TREE {
            refuse(&format!(
                "the converter {} declares a product file with the pattern {}, in the tree params, which every input view reserves. Fix the pattern.",
                l.name,
                quote(&o.pattern)
            ));
        }
    }
}

fn valid_pattern(p: &str) -> bool {
    jenny::fs::r#match(p, "").is_ok() && valid_path(p) && p != "."
}

fn refuse_corpus_of_type(c: &Test, t: &RegisteredType) -> ! {
    refuse(&format!(
        "the suite {} names the Corpus {}, and the corpus type {} declares that directory. An archive's directory gives its type: make the suite consume {}, or a stage it reaches, and remove Corpus.",
        c.name, t.dir, t.go_type, t.go_type
    ))
}

/// Panics with a refusal at registration. [`main`](crate::main) records it
/// in the record stream, as it builds the registration.
pub(crate) fn refuse(msg: &str) -> ! {
    panic!("hypercase: {msg}")
}

// Go's inTest, the stack walk that refuses a Register once a test started,
// has no counterpart: a registration is complete before main runs a case.
// Go's updateVarRE is decl::UpdateVar's constructor's, and nameRule and
// validName are archive's NAME_RULE and valid_name.

#[cfg(test)]
pub(crate) mod register_test;
