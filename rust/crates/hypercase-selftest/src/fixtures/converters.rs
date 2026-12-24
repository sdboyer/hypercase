// Ported from github.com/sdboyer/hypercase/fixtures_lifts_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 6's fixtures: a ladder of converters over the corpus type Script,
//!
//! ```text
//! Script → parse → Parsed → resolve → Graph
//! ```
//!
//! and suites over each rung: calc over Script, format over Parsed, and
//! evaluate over Graph. Each converter follows the instructions under the
//! input view's `<converter>/`:
//!
//! ```text
//! <converter>/error          returned as the error, less its final newline
//! <converter>/errorf         failed the case with, less its final newline
//! <converter>/fatal          given to t.fatal, less its final newline
//! <converter>/panic          panicked with, less its final newline
//! <converter>/stderr         written to stderr
//! <converter>/stdout         written to stdout, which a converter can't
//! <converter>/write-error    given to t.write_error, which a converter can't call
//! <converter>/archive        the archive's name, written to stderr
//! <converter>/write/<path>   written with t.write_file, as <path>
//! ```
//!
//! It also holds the log of what the fixtures' functions ran, which the
//! child logs once the run is over.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::rc::Rc;

use hypercase::archive::{self, Name, View};
use hypercase::decl::{CorpusType, CorpusView, Inputs, InputsFn, Output, Project, Range, Type};
use hypercase::{
    Converter, Error, RegisterOption, Registration, Suite, T, root, root_package, r#use,
};
use jenny::fs::Fs;

use super::inputs::maps_nothing;
use super::outcomes::paths_check;
use super::{
    Other, Registered, Script, circular, dangling, judge_result, malformed, other_type, project,
    run_steered, script_type, steered, steered_outputs, steered_probe, with_judge, with_name,
};
use crate::{own, register};

/// A stage: the case's view, and the trail of the converters that made it
/// and of the tests that changed it. Go: Parsed, held by a pointer, so a
/// test that reads it can change it; here its readers get it by reference,
/// and its trail is a RefCell, so mutate changes it as Go's does.
pub struct Parsed {
    pub(super) view: View,
    pub(super) trail: RefCell<Vec<String>>,
}

/// A stage past Parsed. Go: Graph, held by a pointer.
pub struct Graph {
    view: View,
    trail: Vec<String>,
}

/// A second corpus type, of testdata/grid/, with its own converter to
/// Parsed. Go: Grid.
pub struct Grid(CorpusView);

impl CorpusType for Grid {
    fn from_view(view: CorpusView) -> Grid {
        Grid(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// A stage that pick makes. Go: Picked, an interface, so that a converter
/// of it can return neither a product nor an error, nil and nil; a
/// converter's run here returns its product or an error, so Picked is a
/// struct.
pub struct Picked {
    view: View,
}

/// What [`std::any::type_name`] names the stages and Grid, as the Rust
/// run's messages and registries name them, where Go's name them
/// `*hypercase_test.Parsed` and the registries
/// `*github.com/sdboyer/hypercase_test.Parsed`. The rewrite table holds
/// these, and a test checks they are type_name's.
pub const PARSED_TYPE: &str = "hypercase_selftest::fixtures::converters::Parsed";
pub const GRAPH_TYPE: &str = "hypercase_selftest::fixtures::converters::Graph";
pub const GRID_TYPE: &str = "hypercase_selftest::fixtures::converters::Grid";
pub const PICKED_TYPE: &str = "hypercase_selftest::fixtures::converters::Picked";

/// A file of a script's rows/ tree. Go: Row, and Go's rows makes a slice
/// of pointers to it.
pub struct Row {
    pub name: String,
}

/// Makes a vector, a generic type, whose name spells its type argument.
/// Go: rows, which makes a slice, a stage with no name of its own.
pub fn rows() -> Converter<Script, Vec<Row>> {
    Converter {
        name: Name::new("rows"),
        description: "Lists the script's rows/ tree, a row a file.".to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|_, input: &Script| {
            let entries = match input.view().read_dir("rows") {
                Ok(entries) => entries,
                Err(err) if err.is_not_exist() => Vec::new(),
                Err(err) => return Err(err.into()),
            };
            Ok(entries
                .iter()
                .map(|e| Row {
                    name: format!("rows/{}", e.name()),
                })
                .collect())
        }),
    }
}

/// Two values, of a generic type, which each language names with its type
/// arguments, each spelled its own way. Go: Pair.
pub struct Pair<A, B> {
    pub first: A,
    pub second: B,
}

/// Makes a value of a generic type. Go: pair.
pub fn pair() -> Converter<Script, Pair<i64, String>> {
    Converter {
        name: Name::new("pair"),
        description:
            "Pairs the count of the script's rows/ files with the pattern that finds them."
                .to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|_, input: &Script| {
            let n = match input.view().read_dir("rows") {
                Ok(entries) => entries.len(),
                Err(err) if err.is_not_exist() => 0,
                Err(err) => return Err(err.into()),
            };
            Ok(Pair {
                first: i64::try_from(n).expect("a count of files fits an i64"),
                second: "rows/*".to_owned(),
            })
        }),
    }
}

/// Two modules' types of one name, Template, as Go's text/template and
/// html/template have.
pub mod text {
    pub struct Template;
}
pub mod html {
    pub struct Template;
}

/// What [`std::any::type_name`] names the products of text-templates and
/// html-templates, where Go's registries name them
/// `map[string]*text/template.Template` and
/// `map[string]*html/template.Template`. A test checks they are
/// type_name's.
pub const TEXT_TEMPLATES_TYPE: &str = "alloc::collections::btree::map::BTreeMap<alloc::string::String, hypercase_selftest::fixtures::converters::text::Template>";
pub const HTML_TEMPLATES_TYPE: &str = "alloc::collections::btree::map::BTreeMap<alloc::string::String, hypercase_selftest::fixtures::converters::html::Template>";

/// Makes a map of [`text::Template`], whose type has the name of
/// html-templates' product. Go: textTemplates.
fn text_templates() -> Converter<Parsed, BTreeMap<String, text::Template>> {
    Converter {
        name: Name::new("text-templates"),
        description: "Makes no text templates.".to_owned(),
        outputs: Vec::new(),
        run: Rc::new(|_, _: &Parsed| Ok(BTreeMap::new())),
    }
}

/// Makes a map of [`html::Template`], whose type has the name of
/// text-templates' product. Go: htmlTemplates.
fn html_templates() -> Converter<Parsed, BTreeMap<String, html::Template>> {
    Converter {
        name: Name::new("html-templates"),
        description: "Makes no HTML templates.".to_owned(),
        outputs: Vec::new(),
        run: Rc::new(|_, _: &Parsed| Ok(BTreeMap::new())),
    }
}

/// The corpus type of testdata/grid/. Go: gridType.
pub fn grid_type() -> Type<Grid> {
    Type {
        dir: Name::new("grid"),
        description: "Trees of instructions, in a grid.".to_owned(),
        perturbations: Vec::new(),
    }
}

thread_local! {
    /// What the fixtures' functions ran, in order: converters, and suites'
    /// probes and runs. Go: runLog.
    static RUN_LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Adds a line to the run log. Go: logRun.
pub fn log_run(line: String) {
    RUN_LOG.with(|l| l.borrow_mut().push(line));
}

/// What the child logs once the run is over: what ran, in order, when
/// anything logged its run. Go: TestCorpus's t.Logf of runLog, in
/// harness_test.go.
pub fn what_ran() -> Vec<String> {
    let log = RUN_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()));
    if log.is_empty() {
        return Vec::new();
    }
    vec![format!("what ran, in order:\n{}", log.join("\n"))]
}

/// The output declarations of the converters [`steer_converter`] steers:
/// error.txt comes from where the error points, and stderr.txt, which
/// `<converter>/stderr` and `<converter>/archive` steer, from the whole
/// input view. Go: converterOutputs.
pub fn converter_outputs() -> Vec<Output> {
    vec![
        Output {
            pattern: "error.txt".to_owned(),
            description: "Why the converter has no product for the input.".to_owned(),
            inputs: Some(Inputs::FromPositions),
        },
        Output {
            pattern: "stderr.txt".to_owned(),
            description: "What the converter writes to stderr.".to_owned(),
            inputs: Some(Inputs::All),
        },
    ]
}

/// A file's text, less its final newline.
fn trimmed(data: &[u8]) -> String {
    String::from_utf8_lossy(data.strip_suffix(b"\n").unwrap_or(data)).into_owned()
}

/// The declaration of the files a converter writes from its
/// `<converter>/write/` tree, which [`converter_outputs`] leaves out. Go:
/// renderOutput.
pub fn render_output() -> Output {
    Output {
        pattern: "render/*".to_owned(),
        description:
            "A rendering of the converter's product, as the input's <converter>/write/ tree says."
                .to_owned(),
        inputs: Some(Inputs::Func(written_from())),
    }
}

/// Maps a file a converter writes to the file of its input view's
/// `<converter>/write/` tree that [`write_steered`] writes it from. Go:
/// writtenFrom.
pub fn written_from() -> InputsFn {
    Rc::new(|input: &View, p: &str| {
        let paths = archive::paths(input)?;
        for from in paths {
            if let Some((_, rest)) = from.split_once("/write/")
                && rest == p
            {
                return Ok(vec![Range {
                    path: from,
                    start: 0,
                    end: 0,
                }]);
            }
        }
        Ok(Vec::new())
    })
}

/// Follows a converter's instructions, under `<name>/` in its input view,
/// and logs its run: stderr and archive write to stderr, stdout to stdout,
/// write-error is given to t.write_error, write/<path> is written as
/// <path>, fatal is given to t.fatal, and recover-fatal too, under a
/// catch_unwind, as code that recovers around a callback has; failnow calls
/// t.fail_now; panic panics, errorf fails the case with its text, and error
/// is the error the converter returns. cleanup registers a cleanup that
/// logs its run, then fails the case, which panics, since the converter's
/// run has returned.
///
/// Go's cleanup also logs whether t.Context is canceled, in the run and in
/// the cleanup: hypercase's T has no Context, so this logs neither, which
/// the rewrite table says. Go's goexit, which calls a runtime.Goexit T
/// didn't make, has no counterpart, so no file of that name is read; nor
/// is Go's fail, which fails the case with no message, since only Go's
/// step that then calls a runtime.Goexit gives it. Go: steerConverter.
pub fn steer_converter(t: &T, name: &str, input: &View) -> Result<(), Error> {
    log_run(format!("{name} ran on {}", t.archive()));
    let read = |f: &str| input.read_file(&format!("{name}/{f}")).ok();
    if let Some(data) = read("errorf") {
        t.error(trimmed(&data));
    }
    // Go's writes to stderr and stdout drop their errors.
    if let Some(data) = read("stderr") {
        let _ = t.stderr().write_all(&data);
    }
    if let Some(data) = read("stdout") {
        let _ = t.stdout().write_all(&data);
    }
    if let Some(data) = read("write-error") {
        t.write_error(trimmed(&data));
    }
    write_steered(t, name, input);
    if read("archive").is_some() {
        let _ = writeln!(t.stderr(), "archive: {}", t.archive());
    }
    if let Some(data) = read("fatal") {
        t.fatal(trimmed(&data));
    }
    if read("cleanup").is_some() {
        let (name, archive) = (name.to_owned(), t.archive().to_owned());
        t.cleanup(move |t| {
            log_run(format!("{name}'s cleanup ran on {archive}"));
            t.error("a failure from the cleanup");
        });
    }
    if read("failnow").is_some() {
        t.fail_now();
    }
    if let Some(data) = read("recover-fatal") {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            t.fatal(trimmed(&data));
        }));
    }
    if let Some(data) = read("panic") {
        panic!("{}", trimmed(&data));
    }
    if let Some(data) = read("error") {
        return Err(trimmed(&data).into());
    }
    Ok(())
}

/// Writes, with t.write_file, each file of the input view's
/// `<name>/write/` tree, at its path below the tree. Go: writeSteered.
pub fn write_steered(t: &T, name: &str, input: &View) {
    let dir = format!("{name}/write");
    if input.stat(&dir).is_err() {
        return;
    }
    let paths = archive::paths(input).unwrap_or_else(|err| t.fatal(err.to_string()));
    for p in paths {
        let Some(rest) = p.strip_prefix(&format!("{dir}/")) else {
            continue;
        };
        let data = input
            .read_file(&p)
            .unwrap_or_else(|err| t.fatal(err.to_string()));
        t.write_file(rest, data);
    }
}

/// A copy of the converter `l` whose outputs declare, beside
/// [`converter_outputs`], the files it writes from its `<converter>/write/`
/// tree. Go: writing.
pub fn writing<In, Out>(mut l: Converter<In, Out>) -> Converter<In, Out> {
    l.outputs.push(render_output());
    l
}

fn trail(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

/// Go: parse.
pub fn parse() -> Converter<Script, Parsed> {
    Converter {
        name: Name::new("parse"),
        description: "Parses the script, as its parse/ tree says.".to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|t, input: &Script| {
            let err = steer_converter(t, "parse", input.view());
            judge_result(t, &err, &[malformed()]);
            err?;
            Ok(Parsed {
                view: input.view().clone(),
                trail: RefCell::new(trail(&["parse"])),
            })
        }),
    }
}

/// Go: resolve.
pub fn resolve() -> Converter<Parsed, Graph> {
    Converter {
        name: Name::new("resolve"),
        description: "Resolves the parsed script, as its resolve/ tree says.".to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|t, p: &Parsed| {
            let err = steer_converter(t, "resolve", &p.view);
            judge_result(t, &err, &[circular(), dangling()]);
            err?;
            let mut trail = p.trail.borrow().clone();
            trail.push("resolve".to_owned());
            Ok(Graph {
                view: p.view.clone(),
                trail,
            })
        }),
    }
}

/// A second path from Script to Graph. Go: direct, which returns its
/// product beside its error; a run here returns one of them, and Go's
/// converting reads only the error when there is one.
pub fn direct() -> Converter<Script, Graph> {
    Converter {
        name: Name::new("direct"),
        description: "Resolves the script without parsing it.".to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|t, input: &Script| {
            steer_converter(t, "direct", input.view())?;
            Ok(Graph {
                view: input.view().clone(),
                trail: trail(&["direct"]),
            })
        }),
    }
}

/// Closes a cycle: Graph back to Parsed. Go: back.
pub fn back() -> Converter<Graph, Parsed> {
    Converter {
        name: Name::new("back"),
        description: "Turns a graph back into a parsed script.".to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|_, g: &Graph| {
            let mut trail = g.trail.clone();
            trail.push("back".to_owned());
            Ok(Parsed {
                view: g.view.clone(),
                trail: RefCell::new(trail),
            })
        }),
    }
}

/// Go: gridParse.
pub fn grid_parse() -> Converter<Grid, Parsed> {
    Converter {
        name: Name::new("grid-parse"),
        description: "Parses a grid, as its parse/ tree says.".to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|t, input: &Grid| {
            steer_converter(t, "grid-parse", input.view())?;
            Ok(Parsed {
                view: input.view().clone(),
                trail: RefCell::new(trail(&["grid-parse"])),
            })
        }),
    }
}

/// A suite over a stage that the input's `<tree>/` steers, as
/// [`steered`]'s does, and that logs its probe and its run. Go: staged.
pub fn staged<In: 'static>(
    name: &'static str,
    tree: &'static str,
    view: fn(&In) -> &View,
) -> Suite<In> {
    Suite {
        name: Name::new(name),
        description: format!(
            "Does what the input's {tree}/ tree says, from the stage it consumes."
        ),
        probe: Some(Rc::new(move |input: &In| {
            log_run(format!("{name}'s probe ran"));
            steered_probe(view(input), tree)
        })),
        outputs: steered_outputs(tree),
        run: Rc::new(move |t, input: &In| {
            log_run(format!("{name} ran on {}", t.archive()));
            run_steered(t, tree, view(input));
        }),
        classifier: None,
    }
}

fn parsed_view(p: &Parsed) -> &View {
    &p.view
}

fn graph_view(g: &Graph) -> &View {
    &g.view
}

fn picked_view(p: &Picked) -> &View {
    &p.view
}

/// Go: pick, whose run returns no product and no error, nil and nil, when
/// the input's pick/none says so. A converter's run here has no way to
/// return neither, as hypercase's shapes doctests show, so this one returns
/// the product there too, and the self-tests of a converter with no product
/// are pending.
pub fn pick() -> Converter<Script, Picked> {
    Converter {
        name: Name::new("pick"),
        description: "Picks the script's view, as its pick/ tree says.".to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|t, input: &Script| {
            steer_converter(t, "pick", input.view())?;
            Ok(Picked {
                view: input.view().clone(),
            })
        }),
    }
}

/// Go: unpick.
pub fn unpick() -> Converter<Picked, Parsed> {
    Converter {
        name: Name::new("unpick"),
        description: "Parses the picked view.".to_owned(),
        outputs: converter_outputs(),
        run: Rc::new(|_, p: &Picked| {
            Ok(Parsed {
                view: p.view.clone(),
                trail: RefCell::new(trail(&["unpick"])),
            })
        }),
    }
}

/// Go: walk.
pub fn walk() -> Suite<Picked> {
    staged("walk", "walk", picked_view)
}

/// Go: evaluate.
pub fn evaluate() -> Suite<Graph> {
    staged("evaluate", "evaluate", graph_view)
}

/// Go: format.
pub fn format() -> Suite<Parsed> {
    with_trail(staged("format", "format", parsed_view))
}

/// Go: calc.
pub fn calc() -> Suite<Script> {
    with_judge(logged(steered("calc", "calc")), vec![malformed()])
}

/// Go: outline.
pub fn outline() -> Suite<Parsed> {
    staged("outline", "outline", parsed_view)
}

/// Appends to the shared Parsed, which its readers must not do. Go:
/// mutate.
pub fn mutate() -> Suite<Parsed> {
    Suite {
        name: Name::new("mutate"),
        description: "Appends itself to the parsed script's trail.".to_owned(),
        probe: None,
        outputs: Vec::new(),
        run: Rc::new(|_, p: &Parsed| {
            p.trail.borrow_mut().push("mutate".to_owned());
        }),
        classifier: None,
    }
}

/// Makes a suite over Parsed write trail.txt too: the trail of the value
/// it receives. Go: withTrail.
pub fn with_trail(mut s: Suite<Parsed>) -> Suite<Parsed> {
    let run = s.run;
    s.outputs.push(Output {
        pattern: "trail.txt".to_owned(),
        description: "The trail of the parsed script, as the suite received it.".to_owned(),
        inputs: Some(Inputs::Func(maps_nothing())),
    });
    s.run = Rc::new(move |t, p: &Parsed| {
        run(t, p);
        t.write_file("trail.txt", format!("{}\n", p.trail.borrow().join(" ")));
    });
    s
}

/// The suite, logging its runs under the name it has now. Go: logged.
pub fn logged<In: 'static>(mut s: Suite<In>) -> Suite<In> {
    let run = s.run;
    let name = s.name.as_str().to_owned();
    s.run = Rc::new(move |t, input: &In| {
        log_run(format!("{name} ran on {}", t.archive()));
        run(t, input);
    });
    s
}

/// The project that renders errors: "rendered: " and the error's text,
/// then the input's quote/text, quoted. The view's render/ tree steers it:
/// render/panic is panicked with, and render/nonl leaves off the newline.
/// Go: projectRender, a project of its own, whose positions are
/// steered_positions.
pub fn project_render() -> Project {
    Project {
        positions: Some(Rc::new(super::steered_positions)),
        render_error: Some(Rc::new(|input, err| {
            if let Ok(data) = input.read_file("render/panic") {
                panic!("{}", trimmed(&data));
            }
            let mut out = format!("rendered: {err}").into_bytes();
            if input.read_file("render/nonl").is_ok() {
                return out;
            }
            out.push(b'\n');
            if let Ok(data) = input.read_file("quote/text") {
                out.extend_from_slice(b"  quote: ");
                out.extend_from_slice(&data);
            }
            out
        })),
        ..project()
    }
}

/// A copy of parse under another name. Go: parse2.
pub fn parse2() -> Converter<Script, Parsed> {
    Converter {
        name: Name::new("parse2"),
        ..parse()
    }
}

/// The ladder's registration: the project, the root-package check, Script,
/// the tests, owned, and malformed, circular and dangling. Go: ladder.
pub fn ladder(p: Project, tests: RegisterOption) -> Registration {
    register![
        p,
        root_package(),
        script_type(),
        tests,
        malformed(),
        circular(),
        dangling(),
    ]
}

/// Grid's declaration of the script directory, as ladder-b-grid gives it.
fn grid_in_script() -> Type<Grid> {
    Type {
        dir: Name::new("script"),
        description: "A grid, in the script directory.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// Grid's declaration of the script directory, as dir-twice gives it.
fn grid_twice() -> Type<Grid> {
    Type {
        dir: Name::new("script"),
        description: "A grid.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// Step 6's declaration sets, by name. Go: converterRegistrations.
///
/// Go's converter-no-run gives a converter no Run, its bare-converter a
/// converter to Register, its use-suite a suite to Use, and its own-other a
/// flaw to Own: none of those compiles here, as hypercase's doctests show,
/// and the transcripts' runs of them are rules of the rewrite table that
/// drop them. Go tells a corpus type by its shape, and here only the type's
/// registration tells, so fs-product, whose converter's product is Other,
/// registers otherType before the converter, which Go's doesn't, for Go's
/// refusal.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    // The types each language's registries name alike: a corpus type, a
    // converter's input and product, and a suite's input; and rows's
    // product too, a vector, which each language spells its own way, and
    // pair's, a generic type, whose type arguments each language spells its
    // own way.
    ("langs-types", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_type(),
            own![parse(), format()],
        ]
    }),
    ("langs-types-rows", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_type(),
            own![parse(), format(), rows()],
        ]
    }),
    ("langs-types-pair", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_type(),
            own![parse(), format(), pair()],
        ]
    }),
    ("ladder", || {
        ladder(
            project(),
            own![parse(), resolve(), evaluate(), format(), calc()],
        )
    }),
    ("ladder-shuffled", || {
        ladder(
            project(),
            own![format(), calc(), resolve(), evaluate(), parse()],
        )
    }),
    ("ladder-mutate", || {
        ladder(
            project(),
            own![parse(), resolve(), evaluate(), format(), calc(), mutate()],
        )
    }),
    ("ladder-render", || {
        ladder(
            project_render(),
            own![parse(), resolve(), evaluate(), format(), calc()],
        )
    }),
    ("ladder-writes", || {
        ladder(
            project(),
            own![writing(parse()), resolve(), evaluate(), format(), calc()],
        )
    }),
    // Packages over one shared ladder: a owns the converters, b uses parse.
    ("ladder-a", || {
        ladder(project(), own![parse(), resolve(), evaluate()])
    }),
    ("ladder-a-useonly", || {
        register![
            project(),
            root_package(),
            malformed(),
            circular(),
            dangling(),
            script_type(),
            r#use([parse().into()]),
            own![resolve(), evaluate()],
        ]
    }),
    ("ladder-b", || {
        register![
            project(),
            script_type(),
            r#use([parse().into()]),
            own![outline()]
        ]
    }),
    ("ladder-b-owns", || {
        register![
            project(),
            malformed(),
            script_type(),
            own![parse(), outline()]
        ]
    }),
    // ladder-b-producer uses resolve, and reaches it through parse2, a copy
    // of parse it owns, where ., as ladder-a-paths, owns parse and resolve.
    ("ladder-b-producer", || {
        register![
            project(),
            script_type(),
            own![parse2(), evaluate()],
            r#use([resolve().into()]),
            malformed(),
            circular(),
            dangling(),
        ]
    }),
    // ladder-a-uses-producer reaches resolve as ladder-b-producer does, by
    // using parse2, in place of owning parse.
    ("ladder-a-uses-producer", || {
        register![
            project(),
            root_package(),
            script_type(),
            own![resolve(), paths_check()],
            r#use([parse2().into()]),
            malformed(),
            circular(),
            dangling(),
        ]
    }),
    // ladder-b-shared-producer reaches resolve as . does, by using parse.
    ("ladder-b-shared-producer", || {
        register![
            project(),
            script_type(),
            own![evaluate()],
            r#use([parse().into(), resolve().into()]),
            malformed(),
            circular(),
            dangling(),
        ]
    }),
    ("ladder-a-paths", || {
        ladder(project(), own![parse(), resolve(), paths_check()])
    }),
    // ladder-b-suite owns a suite named parse, which follows the outline/
    // tree.
    ("ladder-b-suite", || {
        register![
            project(),
            script_type(),
            own![steered::<Script>("parse", "outline")]
        ]
    }),
    ("ladder-b-grid", || {
        register![
            project(),
            grid_in_script(),
            own![steered::<Grid>("outline", "outline")]
        ]
    }),
    ("ladder-b-grid-other", || {
        register![
            project(),
            root("other"),
            root_package(),
            grid_in_script(),
            own![steered::<Grid>("outline", "outline")],
        ]
    }),
    // Paths.
    ("two-paths", || {
        ladder(project(), own![parse(), resolve(), direct(), evaluate()])
    }),
    ("split", || {
        let mut r = ladder(project(), own![parse(), resolve(), evaluate()]);
        r.register([own![direct()].into()]);
        r
    }),
    ("split-second", || {
        ladder(project(), own![direct(), evaluate()])
    }),
    ("cycle", || {
        ladder(project(), own![parse(), resolve(), back(), evaluate()])
    }),
    ("unreached", || ladder(project(), own![evaluate()])),
    ("picked", || {
        ladder(project(), own![pick(), walk(), unpick(), format()])
    }),
    ("fs-converter", || {
        register![
            project(),
            root_package(),
            script_type(),
            own![Converter::<View, Parsed> {
                name: Name::new("parse-raw"),
                description: "Parses the raw view.".to_owned(),
                outputs: Vec::new(),
                run: Rc::new(|_, input: &View| {
                    Ok(Parsed {
                        view: input.clone(),
                        trail: RefCell::new(Vec::new()),
                    })
                }),
            }],
        ]
    }),
    ("two-types", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_type(),
            grid_type(),
            own![parse(), grid_parse(), format()],
        ]
    }),
    // Refusals. Go's copy returns Other{in.FS}; only hypercase makes a
    // value of a corpus type, so this one has no product to return, and
    // its registration is refused before it could run.
    ("fs-product", || {
        register![
            project(),
            script_type(),
            other_type(),
            own![Converter::<Script, Other> {
                name: Name::new("copy"),
                description: "Copies the script.".to_owned(),
                outputs: Vec::new(),
                run: Rc::new(|_, _: &Script| -> Result<Other, Error> {
                    unreachable!("the registration refuses the converter")
                }),
            }],
        ]
    }),
    // deref makes a reference to parse's Parsed: another type of the name
    // Parsed.
    ("one-name-two-types", || {
        register![
            project(),
            script_type(),
            own![
                parse(),
                Converter::<Parsed, &'static Parsed> {
                    name: Name::new("deref"),
                    description: "Copies the parsed script.".to_owned(),
                    outputs: Vec::new(),
                    run: Rc::new(|_, _: &Parsed| -> Result<&'static Parsed, Error> {
                        unreachable!("the registration refuses the converter")
                    }),
                }
            ],
        ]
    }),
    ("one-name-two-maps", || {
        register![
            project(),
            script_type(),
            own![parse(), text_templates(), html_templates()]
        ]
    }),
    ("converter-stdout", || {
        let mut l = parse();
        l.outputs.push(Output {
            pattern: "stdout.txt".to_owned(),
            description: "What it prints.".to_owned(),
            inputs: Some(Inputs::All),
        });
        register![project(), script_type(), own![l]]
    }),
    ("converter-txt", || {
        let mut l = parse();
        l.outputs.push(Output {
            pattern: "*.txt".to_owned(),
            description: "Its renderings.".to_owned(),
            inputs: Some(Inputs::All),
        });
        register![project(), script_type(), own![l]]
    }),
    ("converter-bad-name", || {
        let l = Converter {
            name: Name::new("Parse"),
            ..parse()
        };
        register![project(), script_type(), own![l]]
    }),
    ("checks-dir", || {
        register![
            project(),
            Type::<Script> {
                dir: Name::new("checks"),
                description: "A script.".to_owned(),
                perturbations: Vec::new(),
            },
        ]
    }),
    ("type-twice", || {
        register![project(), script_type(), script_type()]
    }),
    ("type-two-dirs", || {
        register![
            project(),
            script_type(),
            Type::<Script> {
                dir: Name::new("grid"),
                description: "A script, in a grid.".to_owned(),
                perturbations: Vec::new(),
            },
        ]
    }),
    ("dir-twice", || {
        register![project(), script_type(), grid_twice()]
    }),
    ("dir-twice-calls", || {
        let mut r = register![project(), script_type()];
        r.register([grid_twice().into()]);
        r
    }),
    ("converter-suite-name", || {
        register![
            project(),
            script_type(),
            own![parse(), with_name(calc(), "parse")]
        ]
    }),
    ("converter-suite-name-calls", || {
        let mut r = register![project(), script_type(), own![with_name(calc(), "parse")]];
        r.register([own![parse()].into()]);
        r
    }),
    ("two-converters-name", || {
        let g = Converter {
            name: Name::new("parse"),
            ..grid_parse()
        };
        register![project(), script_type(), grid_type(), own![parse(), g]]
    }),
    ("own-and-use", || {
        register![
            project(),
            script_type(),
            own![parse()],
            r#use([parse().into()])
        ]
    }),
    ("own-and-use-calls", || {
        let mut r = register![project(), script_type(), r#use([parse().into()])];
        r.register([own![parse()].into()]);
        r
    }),
    // Relations and descriptions.
    ("converter-reads-unregistered", || {
        register![project(), root_package(), script_type(), own![parse()]]
    }),
    ("converter-reads-later", || {
        let mut r = register![project(), root_package(), script_type(), own![parse()]];
        r.register([malformed().into()]);
        r
    }),
    ("converter-only", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_type(),
            own![parse()]
        ]
    }),
    ("calc-only", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_type(),
            own![calc()]
        ]
    }),
    // grid-converter registers a corpus type and a converter over it, and
    // no suite.
    ("grid-converter", || {
        register![project(), grid_type(), own![grid_parse()]]
    }),
    ("converter-nodesc", || {
        let mut l = parse();
        l.description = String::new();
        l.outputs = vec![
            Output {
                pattern: "error.txt".to_owned(),
                description: " ".to_owned(),
                inputs: Some(Inputs::FromPositions),
            },
            Output {
                pattern: "stderr.txt".to_owned(),
                description: "What it writes.".to_owned(),
                inputs: Some(Inputs::All),
            },
        ];
        register![
            project(),
            root_package(),
            malformed(),
            Type::<Script> {
                dir: Name::new("script"),
                description: String::new(),
                perturbations: Vec::new(),
            },
            own![l, calc()],
        ]
    }),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The rewrite table names the stages and Grid, and the products of
    /// text-templates and html-templates, as type_name does.
    #[test]
    fn type_names() {
        use std::any::type_name;
        assert_eq!(
            [PARSED_TYPE, GRAPH_TYPE, GRID_TYPE, PICKED_TYPE],
            [
                type_name::<Parsed>(),
                type_name::<Graph>(),
                type_name::<Grid>(),
                type_name::<Picked>()
            ]
        );
        assert_eq!(
            [TEXT_TEMPLATES_TYPE, HTML_TEMPLATES_TYPE],
            [
                type_name::<BTreeMap<String, text::Template>>(),
                type_name::<BTreeMap<String, html::Template>>()
            ]
        );
    }
}
