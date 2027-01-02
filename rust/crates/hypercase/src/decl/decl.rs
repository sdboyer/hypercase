// Ported from github.com/sdboyer/hypercase/decl/decl.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::sync::Arc;

use jenny::Jenny;
use jenny::quote::quote;

use super::FormatView;
use crate::archive::{Name, View};

/// hypercase's error: what the code under test returns, which a test writes
/// with [`T::write_error`](crate::T::write_error), what a morphism's run
/// returns when its input has no product, and what a classifier, an inputs
/// map or a corpus check returns when it fails. Any Rust error converts
/// into it, with `?` or `into`, and so does a string. Its `Display` is its
/// text: a hypercase's error.txt holds it, as Go's holds what the error's
/// `Error` method gives. The crate root re-exports it, as
/// `hypercase::Error`.
///
/// A perturbation's jenny returns jenny's error type.
pub type Error = Box<dyn std::error::Error + Send + Sync + 'static>;

/// An error that says a hypercase's input can't be judged at all: its view
/// lacks what the test reads, such as the sheet/ tree every sheet has, or holds
/// two files where the test reads one. That is the input's fault, not a verdict
/// of the code under test, and no flaw states it. A morphism's run returns one,
/// or a test writes one with [`T::write_error`](crate::T::write_error), itself
/// or wrapped, and hypercase finds it through `source`, as Go's errors.As finds
/// Go's, and inside jenny's error with [`jenny::Error::find`]. The hypercase
/// then fails in every run, with the error's text, whether or not a gap marks
/// it, and an update writes nothing for it. The faults T records in the same
/// run, such as a call of `has` with no flaw, and a panic are reported beside
/// it. The test's failure and the files it wrote aren't checked: they come from
/// an input that can't be judged. The project's `render_error`,
/// `codes` and `positions` never receive it.
///
/// An error that joins one with other errors, as jenny's error can, is the
/// input's fault as a whole: the note quotes all their text, and none of
/// them is rendered. Past a value morphism that returns one, the hypercases
/// stop, as past any error. Past a file morphism, an update writes nothing
/// for them, and a normal run runs them on the product and outcome the
/// morphism's hypercase commits, or, where it commits none, fails them with a
/// note that the update writes nothing for them. What the test wrote to
/// stdout and stderr is logged, since no stdout.txt or stderr.txt is
/// checked. The files a faulted hypercase commits stay as they are, and the
/// hypercases and checks that read them go on reading them until the input is
/// fixed. Go: InputFault.
///
/// ```
/// use hypercase::decl::InputFault;
///
/// let err: hypercase::Error = InputFault { err: "no sheet/ tree".into() }.into();
/// assert_eq!(err.to_string(), "no sheet/ tree");
/// ```
#[derive(Debug)]
pub struct InputFault {
    /// What the input lacks: no sheet/ tree.
    pub err: Error,
}

/// Its text is `err`'s, or says there is none where that is only space.
/// Go: Error.
impl std::fmt::Display for InputFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.err.to_string().trim().is_empty() {
            return f.pad("no reason given");
        }
        std::fmt::Display::fmt(&self.err, f)
    }
}

/// Its source is `err`. Go: Unwrap.
impl std::error::Error for InputFault {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.err)
    }
}

/// What a project supplies to hypercase. Every package that registers
/// with hypercase registers its project.
///
/// Its hooks, `render_error`, `codes` and `positions`, each receive an
/// error that a test wrote with [`T::write_error`](crate::T::write_error),
/// or that a morphism's run returned, as it was given: an [`Error`]. A
/// hook finds an error type of its own with `downcast_ref`, and in the
/// errors an error wraps through `source`, where Go's uses errors.As or
/// errors.Is. A file morphism's run that returns jenny's error, a
/// [`jenny::Error`], returns what its jenny's generator returned inside
/// jenny's wrapping, which Go's errors.As follows through Unwrap: there,
/// `downcast_ref::<jenny::Error>()` gives it, and [`jenny::Error::find`] is
/// Go's errors.As over it.
///
/// ```
/// # use std::sync::Arc;
/// # use hypercase::decl::CodesFn;
/// #[derive(Debug)]
/// struct Coded(String);
///
/// impl std::fmt::Display for Coded {
///     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
///         write!(f, "an error with the code {}", self.0)
///     }
/// }
///
/// impl std::error::Error for Coded {}
///
/// let codes: CodesFn = Arc::new(|err| {
///     let mut at = Some(err);
///     while let Some(e) = at {
///         if let Some(c) = e.downcast_ref::<Coded>() {
///             return vec![c.0.clone()];
///         }
///         at = e.source();
///     }
///     Vec::new()
/// });
/// let err: hypercase::Error = Box::new(Coded("C101".to_owned()));
/// assert_eq!(codes(&*err), ["C101"]);
/// ```
#[derive(Clone)]
pub struct Project {
    /// The environment variable that runs an update. Set to 1, it makes
    /// the corpus tests write the goldens instead of comparing them. An
    /// update is the whole workspace's, `<UpdateVar>=1 cargo test
    /// --workspace`, and each package's registry records where it runs: in
    /// the workspace root, or at the top of the package's repository where
    /// the workspace root is outside it. The packages whose updates run in
    /// one directory give their projects one variable, as their registries
    /// record one command.
    pub update_var: UpdateVar,
    /// Renders an error that a test wrote with
    /// [`T::write_error`](crate::T::write_error), or that a morphism's run
    /// returned, for the hypercase's error.txt. It receives the hypercase's
    /// input view, so it can quote the input the error points at, and the
    /// error, and what it returns ends with a newline. Without it, error.txt is
    /// the error's text and a newline. A panic's error.txt is never rendered:
    /// it is the panic's value, then the function the panic came from, where
    /// hypercase finds one, on a line of its own, as `in <function>`. The
    /// function is named as the panic's backtrace names it, so a release build
    /// can name another (hypercase#332). An [`InputFault`] is never rendered
    /// either: no run writes an error.txt for its hypercase.
    pub render_error: Option<RenderErrorFn>,
    /// The codes of an error that a test wrote or a morphism returned, for
    /// the codes line of the hypercase's outcome, sorted, each once. A code is
    /// not empty, and has no space, semicolon, carriage return or newline.
    /// Without it, an outcome has no codes line.
    pub codes: Option<CodesFn>,
    /// Where in the hypercase's input view an error that a test wrote or a
    /// morphism returned points: the ranges of an error.txt whose
    /// declaration states [`Inputs::FromPositions`]. It receives that view,
    /// the one `render_error` receives, so it can read what turns a
    /// position into a path in the view, such as a file that names the root
    /// the error's positions are under. It may be called for such an
    /// error.txt on any run of its hypercase, so it is a function of its
    /// arguments alone. Every package that registers such a declaration,
    /// owned or used, supplies it. A panic's error.txt has no error to give
    /// it, and so no ranges.
    pub positions: Option<PositionsFn>,
    /// Links from the text that names an issue, in a gap or a description, to
    /// the issue: one per issue tracker the project's gaps name. The registry
    /// records them, and `hypercase report` reads them from there.
    pub issue_links: Vec<IssueLink>,
}

/// A project's error renderer: [`Project::render_error`].
pub type RenderErrorFn =
    Arc<dyn Fn(&View, &(dyn std::error::Error + 'static)) -> Vec<u8> + Send + Sync>;
/// A project's error codes: [`Project::codes`].
pub type CodesFn = Arc<dyn Fn(&(dyn std::error::Error + 'static)) -> Vec<String> + Send + Sync>;
/// A project's error positions: [`Project::positions`].
pub type PositionsFn =
    Arc<dyn Fn(&View, &(dyn std::error::Error + 'static)) -> Vec<Range> + Send + Sync>;

/// The name of a project's update variable: an environment variable's
/// name, uppercase ASCII letters, digits and underscores, starting with a
/// letter. Go checks the name at registration; here its constructor does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateVar(String);

impl UpdateVar {
    /// The variable `name`. It panics with hypercase's refusal when `name`
    /// is not an environment variable's name, as Go's Register does.
    pub fn new(name: &str) -> UpdateVar {
        if !env_var_name(name) {
            panic!(
                "hypercase: the project's UpdateVar, {}, is not an environment variable's name: uppercase ASCII letters, digits and underscores, starting with a letter. Name the variable that runs an update, such as RECIPES_UPDATE_GOLDEN.",
                quote(name)
            );
        }
        UpdateVar(name.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether `s` matches Go's updateVarRE, `^[A-Z][A-Z0-9_]*$`, read by its
/// bytes.
fn env_var_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b[0].is_ascii_uppercase()
        && b[1..]
            .iter()
            .all(|&c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

/// A span of lines in one file of a hypercase's input view: the view
/// [`Project::render_error`] receives, the input's view with its variant's
/// overlay laid over it, or, past a file morphism, the last one's product.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Range {
    /// The file's slash path in the view: sheet/A1.
    pub path: String,
    /// The span's first line, counted from 1. Start and end both 0 is the
    /// whole file.
    pub start: usize,
    /// The span's last line, included.
    pub end: usize,
}

/// Where an output declaration's files come from, in the hypercase's input
/// view. Go: the sealed interface Inputs, which InputsFunc and the
/// constants AllInputs and FromPositions implement.
#[derive(Clone)]
pub enum Inputs {
    /// A map of each file to its ranges. It receives one output file, by
    /// its path under the test's directory, or, for a file morphism's
    /// product, by its path in the product, and the hypercase's input view, the
    /// one [`Project::render_error`] receives, which past a file morphism
    /// is the last one's product; for a file morphism's own declarations,
    /// it is the morphism's input view. It is called for each file of each
    /// run of the hypercase, so it is a function of its arguments alone. An
    /// error.txt declaration takes none. Go: InputsFunc.
    Func(InputsFn),
    /// Each of the declaration's files depends on the whole input view. It
    /// is the explicit escape from a map, and the hypercase's inputs file says
    /// so of each file. Go: AllInputs.
    All,
    /// An error.txt's ranges are where the project's
    /// [`Project::positions`] says the error points. Only a declaration
    /// whose pattern is exactly error.txt states it. Go: FromPositions.
    FromPositions,
}

/// A map of an output's files to their ranges: [`Inputs::Func`].
pub type InputsFn = Arc<dyn Fn(&View, &str) -> Result<Vec<Range>, Error> + Send + Sync>;

/// A link from text that names an issue to the issue. Each match of the
/// pattern, in a gap or a description, links to the URL that the
/// template makes from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueLink {
    /// A regular expression that matches text naming an issue:
    /// `sheets#(\d+)`. Its syntax is the regex crate's, with Go's ASCII
    /// meaning of `\d`, `\s`, `\w`, `\b` and `\B`. The module doc of
    /// [`crate::internal::pattern`] lists where it reads a pattern
    /// otherwise than Go's package regexp does.
    pattern: String,
    /// The template of the issue's URL. It may use the expression's groups,
    /// as the regex crate's `Captures::expand` does:
    /// `https://example.com/sheets/issues/$1`.
    url: String,
}

impl IssueLink {
    /// The link from matches of `pattern` to `url`. It panics with
    /// hypercase's refusal when `pattern` is not a regular expression or
    /// `url` is blank, as Go's Register does.
    pub fn new(pattern: &str, url: &str) -> IssueLink {
        if let Err(err) = crate::internal::pattern::compile(pattern) {
            panic!(
                "hypercase: the project's issue link pattern {} is not a regular expression: {err}. Fix the pattern.",
                quote(pattern)
            );
        }
        if url.trim().is_empty() {
            panic!(
                "hypercase: the project's issue link pattern {} has no URL. Give the template of the issue's URL, such as https://example.com/sheets/issues/$1.",
                quote(pattern)
            );
        }
        IssueLink {
            pattern: pattern.to_owned(),
            url: url.to_owned(),
        }
    }

    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

/// The type bound to a format: the type a format gives an input view,
/// everything under its archive's in/, with the trees as its top-level
/// directories. A test that consumes the type receives the raw trees.
///
/// Its value holds a [`FormatView`], which only hypercase makes, from an
/// archive, so every value of a format's type wraps an archive's input view.
/// Go: a struct type whose one field is an embedded fs.FS,
/// `T ~struct{ fs.FS }`.
pub trait FormatType: 'static {
    /// The value that wraps the input view hypercase read. Where it panics
    /// on the view of one of an archive's inputs, its base or a variant, as
    /// the run reads it, the input fails, with the panic, and nothing after
    /// that in the archive runs: no later hypercase or variant, which skip, and
    /// no update's write. Where it panics on a file morphism's product, or,
    /// in a normal run, on what a perturbation makes now of a variant whose
    /// committed inputs differ from it, the hypercase that asked for the value
    /// fails, as a hypercase that panics does, and the run goes on with the
    /// input's next hypercase.
    fn from_view(view: FormatView) -> Self;

    /// The input view the value wraps.
    fn view(&self) -> &View;
}

/// A format's declaration: its directory of archives, the type `T`
/// bound to it, and its perturbations.
pub struct Format<T: FormatType> {
    /// The directory of the format's archives, `testdata/<dir>/` under the
    /// corpus root. Nothing in an archive names its format.
    pub dir: Name,
    /// What the format's inputs are. It is required.
    pub description: String,
    /// The format's perturbations. Each makes a variant of every archive's
    /// base it doesn't decline, so every package that runs the format runs
    /// them. In each language, one package owns each, by giving it to
    /// [`own`](crate::own), and writes and judges its variants' inputs.
    pub perturbations: Vec<Perturbation<T>>,
}

/// A perturbation makes a variant of an input from its base: one mechanical
/// change, such as a cycle added, that makes a useful input from most bases of
/// its format. An update writes the variant's in/ files, under
/// `perturbation/<name>/<lang>/` in the base's archive, and every test runs on
/// it. Where the perturbation declines the base, the update writes why instead,
/// as `perturbation/<name>/<lang>/declined`.
///
/// ```
/// # use hypercase::archive::{Name, View};
/// # use hypercase::decl::{FormatType, FormatView, Perturbation};
/// # struct Sheet(FormatView);
/// # impl FormatType for Sheet {
/// #     fn from_view(v: FormatView) -> Sheet { Sheet(v) }
/// #     fn view(&self) -> &View { self.0.view() }
/// # }
/// let looped: Perturbation<Sheet> = Perturbation {
///     name: Name::new("looped"),
///     description: "Adds a cycle.".to_owned(),
///     gives: Vec::new(),
///     keeps: Vec::new(),
///     probe: None,
///     jenny: jenny::r#for::<Sheet>([])
///         .new("looped", |_: &Sheet| -> Result<jenny::Files, jenny::Error> { Ok(jenny::Files::default()) }),
/// };
/// ```
///
/// A perturbation gives its jenny. Go's Register refuses one that has none,
/// "the perturbation looped, of the format …, has no Jenny"; here it
/// doesn't compile:
///
/// ```compile_fail,E0063
/// # use hypercase::archive::{Name, View};
/// # use hypercase::decl::{FormatType, FormatView, Perturbation};
/// # struct Sheet(FormatView);
/// # impl FormatType for Sheet {
/// #     fn from_view(v: FormatView) -> Sheet { Sheet(v) }
/// #     fn view(&self) -> &View { self.0.view() }
/// # }
/// let looped: Perturbation<Sheet> = Perturbation {
///     name: Name::new("looped"),
///     description: "Adds a cycle.".to_owned(),
///     gives: Vec::new(),
///     keeps: Vec::new(),
///     probe: None,
/// };
/// ```
pub struct Perturbation<T: FormatType> {
    /// The perturbation's name, and that of its variant's sections,
    /// `perturbation/<name>/<lang>/`. Names are unique per format.
    pub name: Name,
    /// What the perturbation changes. It is required, and it is the
    /// description of each variant the perturbation makes.
    pub description: String,
    /// The flaws every variant has. A variant's flaws are `gives`, and each
    /// flaw of `keeps` its base states.
    pub gives: Vec<Flaw>,
    /// The flaws a variant has when its base states them. A base that
    /// states a flaw the perturbation neither gives nor keeps is declined,
    /// with that as the reason.
    pub keeps: Vec<Flaw>,
    /// Decides from the base's input view alone whether the perturbation
    /// makes a variant of it. When it says no, it gives the reason: one
    /// line, not empty, with no space at either end, and not shaped like an
    /// archive's section marker, such as "-- x --". A perturbation with no
    /// probe makes a variant of every base it doesn't decline for its
    /// flaws.
    pub probe: Option<ProbeFn<T>>,
    /// Makes the variant's input view from the base's: the files it
    /// generates are the variant's whole input view, by their paths in it,
    /// with the trees as their top-level directories. The zero Jenny,
    /// [`Jenny::default`], is none, and registration refuses the perturbation
    /// as having no Jenny.
    pub jenny: Jenny<'static, T>,
}

/// A probe: whether an input is for what probes it, from the value it
/// consumes alone. `Ok(())` is yes; `Err(why)` is no, and why. Go: `func(in
/// T) (why string, ok bool)`.
pub type ProbeFn<T> = Arc<dyn Fn(&T) -> Result<(), String> + Send + Sync>;

/// A named fact about an input that the code under test should refuse it
/// for, such as circular: a sheet in which some formula refers back to
/// itself. An input states the flaws it has in its archive's flaws section,
/// or, for an input whose right behavior is undecided, the flaw its pending
/// decision would most likely need, and a test reads them with
/// [`T::has`](crate::T::has).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flaw {
    /// The flaw's name, as an input's flaws section states it.
    pub name: Name,
    /// What the fact is. It is required.
    pub description: String,
}

/// A named fact about an input that a hypothesis classifies inputs by,
/// such as circular: a sheet in which some formula refers back to itself.
/// An input's polarity for it is P, anti-P or neither. An input states its
/// polarity by hand in its archive's properties section, and a
/// hypothesis's predicate may classify it too. No test reads a property:
/// [`T::has`](crate::T::has) reads flaws, which are named apart from
/// properties.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// The property's name, as an input's properties section states it.
    pub name: Name,
    /// What the fact is. It is required.
    pub description: String,
}

/// A declaration of a class of files a test writes under its directory,
/// `out/<test>/<lang>/`. Every file a hypercase writes matches exactly one of its
/// test's declarations: each file it writes with
/// [`T::write_file`](crate::T::write_file), and stdout.txt, stderr.txt and
/// error.txt, which the framework writes for it.
#[derive(Clone)]
pub struct Output {
    /// Matches the files' slash paths under the test's directory, in the
    /// syntax of Go's path.Match: values.txt, or tables/*.csv. A `*`
    /// doesn't match a slash.
    pub pattern: String,
    /// What the files hold. It is required.
    pub description: String,
    /// Where in the hypercase's input view the files come from: a map,
    /// [`Inputs::Func`]; [`Inputs::All`]; or, for error.txt,
    /// [`Inputs::FromPositions`] or [`Inputs::All`]. It is required: a
    /// declaration that states none fails the run. The hypercase's inputs file,
    /// `out/<test>/<lang>/inputs`, records what it gives for each file.
    pub inputs: Option<Inputs>,
}

#[cfg(test)]
mod decl_test;
