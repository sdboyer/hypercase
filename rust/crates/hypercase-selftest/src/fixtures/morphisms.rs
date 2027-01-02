// Ported from github.com/sdboyer/hypercase/fixtures_lifts_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 6's fixtures: a ladder of morphisms over Script, a format's type,
//!
//! ```text
//! Script → parse → Parsed → resolve → Graph
//! ```
//!
//! and suites over each rung: calc over Script, print over Parsed, and
//! evaluate over Graph. Each morphism follows the instructions under the
//! input view's `<morphism>/`:
//!
//! ```text
//! <morphism>/error          returned as the error, less its final newline
//! <morphism>/input-fault    returned as a decl::InputFault, less its final newline
//! <morphism>/errorf         failed the hypercase with, less its final newline
//! <morphism>/fatal          given to t.fatal, less its final newline
//! <morphism>/panic          panicked with, less its final newline
//! <morphism>/stderr         written to stderr
//! <morphism>/stdout         written to stdout, which a morphism can't
//! <morphism>/write-error    given to t.write_error, which a morphism can't call
//! <morphism>/archive        the archive's name, written to stderr
//! <morphism>/write/<path>   written with t.write_file, as <path>
//! ```
//!
//! It also holds the log of what the fixtures' functions ran, which the
//! child logs once the run is over.

use std::cell::RefCell;
use std::io::Write;
use std::sync::Arc;

use hypercase::archive::{self, Name, View};
use hypercase::decl::{
    Format, FormatType, FormatView, InputFault, Inputs, InputsFn, Output, Project, Range,
};
use hypercase::{
    Error, Morphism, RegisterOption, Registration, Suite, T, root, root_package, r#use,
};
use jenny::fs::Fs;

use super::chain::{export_format, import_morphism};
use super::inputs::maps_nothing;
use super::outcomes::paths_check;
use super::{
    Other, Registered, Script, circular, dangling, judge_result, malformed, other_format, project,
    run_steered, script_format, steered, steered_outputs, steered_probe, with_judge, with_name,
};
use crate::{own, register};

/// A stage: the hypercase's view, and the trail of the morphisms that made it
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

/// A second format, of testdata/grid/, with its own morphism to
/// Parsed. Go: Grid.
pub struct Grid(FormatView);

impl FormatType for Grid {
    fn from_view(view: FormatView) -> Grid {
        Grid(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// A stage that pick makes. Go: Picked, an interface, so that a morphism
/// of it can return neither a product nor an error, nil and nil; a
/// morphism's run here returns its product or an error, so Picked is a
/// struct.
pub struct Picked {
    view: View,
}

/// What [`std::any::type_name`] names the stages and Grid, as the Rust
/// run's messages and registries' paths name them, where Go's messages
/// name them `*hypercase_test.Parsed` and its registries' paths
/// `*github.com/sdboyer/hypercase_test.Parsed`. The rewrite table holds
/// these, and a test checks they are type_name's.
pub const PARSED_TYPE: &str = "hypercase_selftest::fixtures::morphisms::Parsed";
pub const GRAPH_TYPE: &str = "hypercase_selftest::fixtures::morphisms::Graph";
pub const GRID_TYPE: &str = "hypercase_selftest::fixtures::morphisms::Grid";
pub const PICKED_TYPE: &str = "hypercase_selftest::fixtures::morphisms::Picked";

/// How a registry spells the stages, Grid and Picked: each type's last
/// module and its name, where Go's spell them `*hypercase_test.Parsed`,
/// `hypercase_test.Grid` and the like. The rewrite table has these, and the
/// self-tests check them, as each run compares the registry it is given
/// with what it registers.
pub const PARSED_SPELLING: &str = "morphisms::Parsed";
pub const GRAPH_SPELLING: &str = "morphisms::Graph";
pub const GRID_SPELLING: &str = "morphisms::Grid";
pub const PICKED_SPELLING: &str = "morphisms::Picked";

/// The format of testdata/grid/. Go: gridFormat.
pub fn grid_format() -> Format<Grid> {
    Format {
        dir: Name::new("grid"),
        description: "Trees of instructions, in a grid.".to_owned(),
        perturbations: Vec::new(),
    }
}

thread_local! {
    /// What the fixtures' functions ran, in order: morphisms, and suites'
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

/// The output declarations of the morphisms [`steer_morphism`] steers:
/// error.txt comes from where the error points, and stderr.txt, which
/// `<morphism>/stderr` and `<morphism>/archive` steer, from the whole
/// input view. Go: morphismOutputs.
pub fn morphism_outputs() -> Vec<Output> {
    vec![
        Output {
            pattern: "error.txt".to_owned(),
            description: "Why the morphism has no product for the input.".to_owned(),
            inputs: Some(Inputs::FromPositions),
        },
        Output {
            pattern: "stderr.txt".to_owned(),
            description: "What the morphism writes to stderr.".to_owned(),
            inputs: Some(Inputs::All),
        },
    ]
}

/// A file's text, less its final newline.
fn trimmed(data: &[u8]) -> String {
    String::from_utf8_lossy(data.strip_suffix(b"\n").unwrap_or(data)).into_owned()
}

/// The declaration of the files a morphism writes from its
/// `<morphism>/write/` tree, which [`morphism_outputs`] leaves out. Go:
/// renderOutput.
pub fn render_output() -> Output {
    Output {
        pattern: "render/*".to_owned(),
        description:
            "A rendering of the morphism's product, as the input's <morphism>/write/ tree says."
                .to_owned(),
        inputs: Some(Inputs::Func(written_from())),
    }
}

/// Maps a file a morphism writes to the file of its input view's
/// `<morphism>/write/` tree that [`write_steered`] writes it from. Go:
/// writtenFrom.
pub fn written_from() -> InputsFn {
    Arc::new(|input: &View, p: &str| {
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

/// Follows a morphism's instructions, under `<name>/` in its input view,
/// and logs its run: stderr and archive write to stderr, stdout to stdout,
/// write-error is given to t.write_error, write/<path> is written as
/// <path>, fatal is given to t.fatal, and recover-fatal too, under a
/// catch_unwind, as code that recovers around a callback has; failnow calls
/// t.fail_now; panic panics, errorf fails the hypercase with its text,
/// input-fault is the reason of the decl::InputFault the morphism returns,
/// and error is the error it returns where it has no input-fault. cleanup
/// registers a cleanup that logs its run, then fails the hypercase, which
/// panics, since the morphism's run has returned.
///
/// Go's cleanup also logs whether t.Context is canceled, in the run and in
/// the cleanup: hypercase's T has no Context, so this logs neither, which
/// the rewrite table says. Go's goexit, which calls a runtime.Goexit T
/// didn't make, has no counterpart, so no file of that name is read; nor
/// is Go's fail, which fails the hypercase with no message, since only Go's
/// step that then calls a runtime.Goexit gives it. Go: steerMorphism.
pub fn steer_morphism(t: &T, name: &str, input: &View) -> Result<(), Error> {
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
    if let Some(data) = read("input-fault") {
        return Err(InputFault {
            err: trimmed(&data).into(),
        }
        .into());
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

/// A copy of the morphism `l` whose outputs declare, beside
/// [`morphism_outputs`], the files it writes from its `<morphism>/write/`
/// tree. Go: writing.
pub fn writing<In, Out>(mut l: Morphism<In, Out>) -> Morphism<In, Out> {
    l.outputs.push(render_output());
    l
}

fn trail(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

/// Go: parse.
pub fn parse() -> Morphism<Script, Parsed> {
    Morphism {
        name: Name::new("parse"),
        description: "Parses the script, as its parse/ tree says.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|t, input: &Script| {
            let err = steer_morphism(t, "parse", input.view());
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
pub fn resolve() -> Morphism<Parsed, Graph> {
    Morphism {
        name: Name::new("resolve"),
        description: "Resolves the parsed script, as its resolve/ tree says.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|t, p: &Parsed| {
            let err = steer_morphism(t, "resolve", &p.view);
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
/// hypercase reads only the error when there is one.
pub fn direct() -> Morphism<Script, Graph> {
    Morphism {
        name: Name::new("direct"),
        description: "Resolves the script without parsing it.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|t, input: &Script| {
            steer_morphism(t, "direct", input.view())?;
            Ok(Graph {
                view: input.view().clone(),
                trail: trail(&["direct"]),
            })
        }),
    }
}

/// Closes a cycle: Graph back to Parsed. Go: back.
pub fn back() -> Morphism<Graph, Parsed> {
    Morphism {
        name: Name::new("back"),
        description: "Turns a graph back into a parsed script.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|_, g: &Graph| {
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
pub fn grid_parse() -> Morphism<Grid, Parsed> {
    Morphism {
        name: Name::new("grid-parse"),
        description: "Parses a grid, as its parse/ tree says.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|t, input: &Grid| {
            steer_morphism(t, "grid-parse", input.view())?;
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
        probe: Some(Arc::new(move |input: &In| {
            log_run(format!("{name}'s probe ran"));
            steered_probe(view(input), tree)
        })),
        outputs: steered_outputs(tree),
        run: Arc::new(move |t, input: &In| {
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
/// the input's pick/none says so. A morphism's run here has no way to
/// return neither, as hypercase's shapes doctests show, so this one returns
/// the product there too, and the self-tests of a morphism with no product
/// are pending.
pub fn pick() -> Morphism<Script, Picked> {
    Morphism {
        name: Name::new("pick"),
        description: "Picks the script's view, as its pick/ tree says.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|t, input: &Script| {
            steer_morphism(t, "pick", input.view())?;
            Ok(Picked {
                view: input.view().clone(),
            })
        }),
    }
}

/// Go: unpick.
pub fn unpick() -> Morphism<Picked, Parsed> {
    Morphism {
        name: Name::new("unpick"),
        description: "Parses the picked view.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|_, p: &Picked| {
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

/// Go: print.
pub fn print() -> Suite<Parsed> {
    with_trail(staged("print", "print", parsed_view))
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
        run: Arc::new(|_, p: &Parsed| {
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
    s.run = Arc::new(move |t, p: &Parsed| {
        run(t, p);
        t.write_file("trail.txt", format!("{}\n", p.trail.borrow().join(" ")));
    });
    s
}

/// The suite, logging its runs under the name it has now. Go: logged.
pub fn logged<In: 'static>(mut s: Suite<In>) -> Suite<In> {
    let run = s.run;
    let name = s.name.as_str().to_owned();
    s.run = Arc::new(move |t, input: &In| {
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
        positions: Some(Arc::new(super::steered_positions)),
        render_error: Some(Arc::new(|input, err| {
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

/// The project that is [`project_render`] with codes, which give no code.
/// Its render_error, codes and positions each log that they received the
/// input's fault, where the error holds an [`InputFault`], which hypercase
/// never gives them. Go: projectInputFault.
pub fn project_input_fault() -> Project {
    let render = project_render()
        .render_error
        .expect("project_render's render_error");
    Project {
        positions: Some(Arc::new(|input, err| {
            log_input_fault("Positions", err);
            super::steered_positions(input, err)
        })),
        render_error: Some(Arc::new(move |input, err| {
            log_input_fault("RenderError", err);
            render(input, err)
        })),
        codes: Some(Arc::new(|err| {
            log_input_fault("Codes", err);
            Vec::new()
        })),
        ..project()
    }
}

/// Logs that the hook received the input's fault, where `err` holds an
/// [`InputFault`], through `source` or inside jenny's error. Go:
/// logInputFault.
fn log_input_fault(hook: &str, err: &(dyn std::error::Error + 'static)) {
    let mut at = Some(err);
    while let Some(e) = at {
        if e.is::<InputFault>()
            || e.downcast_ref::<jenny::Error>()
                .is_some_and(|je| je.find::<InputFault>().is_some())
        {
            log_run(format!("{hook} received the input's fault: {err}"));
            return;
        }
        at = e.source();
    }
}

/// A copy of parse under another name. Go: parse2.
pub fn parse2() -> Morphism<Script, Parsed> {
    Morphism {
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
        script_format(),
        tests,
        malformed(),
        circular(),
        dangling(),
    ]
}

/// Grid's declaration of the script directory, as ladder-b-grid gives it.
fn grid_in_script() -> Format<Grid> {
    Format {
        dir: Name::new("script"),
        description: "A grid, in the script directory.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// Grid's declaration of the script directory, as dir-twice gives it.
fn grid_twice() -> Format<Grid> {
    Format {
        dir: Name::new("script"),
        description: "A grid.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// Step 6's declaration sets, by name. Go: morphismRegistrations.
///
/// Go's morphism-no-run gives a morphism no Run, its bare-morphism a
/// morphism to Register, its use-suite a suite to Use, and its own-other a
/// flaw to Own: none of those compiles here, as hypercase's doctests show,
/// and the transcripts' runs of them are rules of the rewrite table that
/// drop them. Go tells a format's type by its shape, and here only the type's
/// registration tells, so fs-product, whose morphism's product is Other,
/// registers otherFormat before the morphism, which Go's doesn't, for Go's
/// refusal.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("ladder", || {
        ladder(
            project(),
            own![parse(), resolve(), evaluate(), print(), calc()],
        )
    }),
    ("ladder-shuffled", || {
        ladder(
            project(),
            own![print(), calc(), resolve(), evaluate(), parse()],
        )
    }),
    ("ladder-mutate", || {
        ladder(
            project(),
            own![parse(), resolve(), evaluate(), print(), calc(), mutate()],
        )
    }),
    ("ladder-render", || {
        ladder(
            project_render(),
            own![parse(), resolve(), evaluate(), print(), calc()],
        )
    }),
    ("ladder-input-fault", || {
        ladder(
            project_input_fault(),
            own![parse(), resolve(), evaluate(), print(), calc()],
        )
    }),
    ("ladder-writes", || {
        ladder(
            project(),
            own![writing(parse()), resolve(), evaluate(), print(), calc()],
        )
    }),
    // Packages over one shared ladder: a owns the morphisms, b uses parse.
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
            script_format(),
            r#use([parse().into()]),
            own![resolve(), evaluate()],
        ]
    }),
    ("ladder-b", || {
        register![
            project(),
            script_format(),
            r#use([parse().into()]),
            own![outline()]
        ]
    }),
    ("ladder-b-owns", || {
        register![
            project(),
            malformed(),
            script_format(),
            own![parse(), outline()]
        ]
    }),
    // ladder-b-producer uses resolve, and reaches it through parse2, a copy
    // of parse it owns, where ., as ladder-a-paths, owns parse and resolve.
    ("ladder-b-producer", || {
        register![
            project(),
            script_format(),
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
            script_format(),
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
            script_format(),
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
            script_format(),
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
        ladder(project(), own![pick(), walk(), unpick(), print()])
    }),
    ("fs-morphism", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![Morphism::<View, Parsed> {
                name: Name::new("parse-raw"),
                description: "Parses the raw view.".to_owned(),
                outputs: Vec::new(),
                run: Arc::new(|_, input: &View| {
                    Ok(Parsed {
                        view: input.clone(),
                        trail: RefCell::new(Vec::new()),
                    })
                }),
            }],
        ]
    }),
    ("two-formats", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_format(),
            grid_format(),
            own![parse(), grid_parse(), print()],
        ]
    }),
    // Refusals. Go's copy returns Other{in.FS}; only hypercase makes a
    // value of a format's type, so this one has no product to return, and
    // its registration is refused before it could run.
    ("fs-product", || {
        register![
            project(),
            script_format(),
            other_format(),
            own![Morphism::<Script, Other> {
                name: Name::new("copy"),
                description: "Copies the script.".to_owned(),
                outputs: Vec::new(),
                run: Arc::new(|_, _: &Script| -> Result<Other, Error> {
                    unreachable!("the registration refuses the morphism")
                }),
            }],
        ]
    }),
    ("morphism-stdout", || {
        let mut l = parse();
        l.outputs.push(Output {
            pattern: "stdout.txt".to_owned(),
            description: "What it prints.".to_owned(),
            inputs: Some(Inputs::All),
        });
        register![project(), script_format(), own![l]]
    }),
    // morphism-via declares an output under via/import/, where an inputs
    // file names import's product files.
    ("morphism-via", || {
        let mut l = import_morphism();
        l.outputs.push(Output {
            pattern: "via/import/parse/*".to_owned(),
            description: "What parse does, again.".to_owned(),
            inputs: Some(Inputs::All),
        });
        register![project(), script_format(), export_format(), own![l]]
    }),
    ("morphism-txt", || {
        let mut l = parse();
        l.outputs.push(Output {
            pattern: "*.txt".to_owned(),
            description: "Its renderings.".to_owned(),
            inputs: Some(Inputs::All),
        });
        register![project(), script_format(), own![l]]
    }),
    ("morphism-bad-name", || {
        let l = Morphism {
            name: Name::new("Parse"),
            ..parse()
        };
        register![project(), script_format(), own![l]]
    }),
    ("checks-dir", || {
        register![
            project(),
            Format::<Script> {
                dir: Name::new("checks"),
                description: "A script.".to_owned(),
                perturbations: Vec::new(),
            },
        ]
    }),
    ("hypercase-dir", || {
        register![
            project(),
            Format::<Script> {
                dir: Name::new("hypercase"),
                description: "A script.".to_owned(),
                perturbations: Vec::new(),
            },
        ]
    }),
    ("type-twice", || {
        register![project(), script_format(), script_format()]
    }),
    ("type-two-dirs", || {
        register![
            project(),
            script_format(),
            Format::<Script> {
                dir: Name::new("grid"),
                description: "A script, in a grid.".to_owned(),
                perturbations: Vec::new(),
            },
        ]
    }),
    ("dir-twice", || {
        register![project(), script_format(), grid_twice()]
    }),
    ("dir-twice-calls", || {
        let mut r = register![project(), script_format()];
        r.register([grid_twice().into()]);
        r
    }),
    ("morphism-suite-name", || {
        register![
            project(),
            script_format(),
            own![parse(), with_name(calc(), "parse")]
        ]
    }),
    ("morphism-suite-name-calls", || {
        let mut r = register![project(), script_format(), own![with_name(calc(), "parse")]];
        r.register([own![parse()].into()]);
        r
    }),
    ("two-morphisms-name", || {
        let g = Morphism {
            name: Name::new("parse"),
            ..grid_parse()
        };
        register![project(), script_format(), grid_format(), own![parse(), g]]
    }),
    ("own-and-use", || {
        register![
            project(),
            script_format(),
            own![parse()],
            r#use([parse().into()])
        ]
    }),
    ("own-and-use-calls", || {
        let mut r = register![project(), script_format(), r#use([parse().into()])];
        r.register([own![parse()].into()]);
        r
    }),
    // Relations and descriptions.
    ("morphism-reads-unregistered", || {
        register![project(), root_package(), script_format(), own![parse()]]
    }),
    ("morphism-reads-later", || {
        let mut r = register![project(), root_package(), script_format(), own![parse()]];
        r.register([malformed().into()]);
        r
    }),
    ("morphism-only", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_format(),
            own![parse()]
        ]
    }),
    ("calc-only", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_format(),
            own![calc()]
        ]
    }),
    // grid-morphism registers a format and a morphism over it, and
    // no suite.
    ("grid-morphism", || {
        register![project(), grid_format(), own![grid_parse()]]
    }),
    ("morphism-nodesc", || {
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
            Format::<Script> {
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

    /// The rewrite table names the stages and Grid as type_name does.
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
    }
}
