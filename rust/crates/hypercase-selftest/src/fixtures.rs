// Ported from github.com/sdboyer/hypercase/fixtures_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The fixtures' declarations. The child, [`crate::sandbox`]'s, registers
//! one set, chosen by name ([`registration`]).
//!
//! A fixture's inputs steer its tests: each file under an input view's
//! `<tree>/` is an instruction for the suite that follows the tree
//! ([`steered`]). The fixtures' archives are Go's, read from the Go tree's
//! `testdata/fixtures/`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;

use hypercase::archive::{self, Name, View};
use hypercase::decl::{
    Flaw, FormatType, FormatView, InputFault, Inputs, InputsFn, Output, Project, Range,
};
use hypercase::decl::{Format, UpdateVar};
use hypercase::internal::osfs;
use hypercase::{Error, Registration, Suite, T, root, root_package};
use jenny::fs::Fs;
use jenny::quote::quote;

pub mod chain;
pub mod concurrent;
pub mod crosschecks;
pub mod hypotheses;
pub mod inputs;
pub mod layout;
pub mod morphisms;
pub mod outcomes;
pub mod perturbations;
pub mod raw;
pub mod strip;
pub mod subtree;
pub mod topology;

/// The environment variable the fixtures' project runs an update with.
/// Go: fixtureUpdate, harness_test.go's.
pub const FIXTURE_UPDATE: &str = "FIXTURE_UPDATE_GOLDEN";

/// Registers what each item converts into, in order, in a new
/// [`Registration`]: Go's one call of Register.
#[macro_export]
macro_rules! register {
    ($($item:expr),* $(,)?) => {{
        let mut r = ::hypercase::Registration::new();
        r.register([$(::hypercase::Item::from($item)),*]);
        r
    }};
}

/// The option that gives the package each test, perturbation or check:
/// Go's Own.
#[macro_export]
macro_rules! own {
    ($($test:expr),* $(,)?) => {
        ::hypercase::own([$(::hypercase::Owned::from($test)),*])
    };
}

/// The fixtures' project: its update variable, and positions its hypercases
/// steer. In a child given a file to record the views its positions
/// receive to ([`inputs::record_views_to`]), it records them there, as
/// [`inputs::recording_views`] does. Go: project, which harness_test.go's
/// init replaces with recordingViews of it.
pub fn project() -> Project {
    let p = Project {
        update_var: UpdateVar::new(FIXTURE_UPDATE),
        render_error: None,
        codes: None,
        positions: Some(Arc::new(steered_positions)),
        issue_links: Vec::new(),
    };
    match inputs::hooks() {
        Some(path) => inputs::recording_views(p, path),
        None => p,
    }
}

/// The archives of testdata/script/: trees of instructions, under in/,
/// that the fixtures' tests follow. Go: Script.
pub struct Script(FormatView);

/// The type of a format of another directory. Go: Other.
pub struct Other(FormatView);

/// The type of a format of a directory with no archive yet. Go: Later.
pub struct Later(FormatView);

macro_rules! format_types {
    ($($t:ident),*) => {$(
        impl FormatType for $t {
            fn from_view(view: FormatView) -> $t {
                $t(view)
            }

            fn view(&self) -> &View {
                self.0.view()
            }
        }
    )*};
}

format_types!(Script, Other, Later);

/// What [`std::any::type_name`] names [`Script`], [`Other`] and [`Later`],
/// as the Rust run's messages and registries' paths name them, where Go's
/// messages name them `hypercase_test.Script` and its registries' paths
/// `github.com/sdboyer/hypercase_test.Script`. The rewrite table holds
/// these, and a test checks they are type_name's.
pub const SCRIPT_TYPE: &str = "hypercase_selftest::fixtures::Script";
pub const OTHER_TYPE: &str = "hypercase_selftest::fixtures::Other";
pub const LATER_TYPE: &str = "hypercase_selftest::fixtures::Later";

/// How a registry spells [`Script`] and [`Other`]: each type's last module
/// and its name, where Go's spell them `hypercase_test.Script` and
/// `hypercase_test.Other`. The rewrite table has these, and the self-tests
/// check them, as each run compares the registry it is given with what it
/// registers.
pub const SCRIPT_SPELLING: &str = "fixtures::Script";
pub const OTHER_SPELLING: &str = "fixtures::Other";

/// The format of testdata/script/. Go: scriptFormat.
pub fn script_format() -> Format<Script> {
    Format {
        dir: Name::new("script"),
        description: "Trees of instructions, under in/<tree>/, that the fixtures' tests follow."
            .to_owned(),
        perturbations: Vec::new(),
    }
}

/// The format of testdata/other/. Go: otherFormat.
pub fn other_format() -> Format<Other> {
    Format {
        dir: Name::new("other"),
        description: "Trees of instructions, in another directory.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// The format of testdata/later/. Go: laterFormat.
pub fn later_format() -> Format<Later> {
    Format {
        dir: Name::new("later"),
        description: "Trees of instructions, in a directory with no archive yet.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// A suite its inputs steer, over a format. Each file under the input
/// view's `<tree>/` is an instruction:
///
/// ```text
/// <tree>/out/<path>      written as the output <path>
/// <tree>/nonl/<path>     written as <path>, less its final newline
/// <tree>/crlf/<path>     written as <path>, with CRLF line endings
/// <tree>/extranl/<path>  written as <path>, with one more newline
/// <tree>/marker/<path>   written as <path>, with a line shaped like a section marker
/// <tree>/twice/<path>    written as <path>, twice
/// <tree>/up/<path>       written as ../<path>, outside the hypercase's directory
/// <tree>/stdout          written to stdout
/// <tree>/stderr          written to stderr
/// <tree>/error           written as the error, less its final newline
/// <tree>/input-fault     written as a decl::InputFault, wrapped, less its final newline
/// <tree>/panic           panicked with, less its final newline
/// <tree>/panic-deeper    panicked with, less its final newline, by
///                        panic_deeper, a function of its own
/// <tree>/fatal           given to t.fatal, which ends the run
/// <tree>/errorf          given to t.error, less its final newline
/// <tree>/fail            calls t.fail, which gives no text
/// <tree>/error-twice     written as the error twice, less its final newline
/// <tree>/has-none        calls t.has with no flaw
/// <tree>/tempdir         written as dir.txt: the path of a temp dir
/// <tree>/archive         written as archive.txt: the archive's name
/// <tree>/edit            names a section of the archive, or "comment", or
///                        a file under testdata/hypercase/ by its path
///                        from the corpus root, then optionally a line:
///                        the run adds the line, or "edited", to it on
///                        disk, as a person's edit during the run would
/// <tree>/meet            names a meeting, then how many hypercases meet there:
///                        the run waits until that many have come
/// <tree>/probe           read by with_probe's probe, and ignored by the run
/// <tree>/probe-panic     read by with_probe's probe, and ignored by the run
/// <tree>/ranges/<path>   read by steered_inputs, as steered_ranges reads it,
///                        in place of its own map of <path>, and ignored by
///                        the run
/// ```
///
/// and the instructions [`run_steered`] lists. Each output file comes from
/// the instructions that make it, as [`steered_inputs`] maps it, and
/// error.txt from where its error points, as [`steered_positions`] finds
/// it.
///
/// Go's `<tree>/skip`, given to t.Skip, `<tree>/subtest`,
/// `<tree>/subtest-go` and `<tree>/subtest-go-stalled`, given to T.Run,
/// `<tree>/parallel`, which calls T.Parallel, and `<tree>/nil-error`,
/// which writes a nil error, have no
/// counterpart: hypercase's T has no way to skip a hypercase, run a subtest or
/// run in parallel, and writes no missing error, as its compile_fail
/// doctests show. So none is an instruction here, and the run fails on
/// each as on any file that isn't one. Go: steered.
pub fn steered<In: FormatType>(name: &'static str, tree: &'static str) -> Suite<In> {
    Suite {
        name: Name::new(name),
        description: format!("Does what the input's {tree}/ tree says."),
        probe: None,
        outputs: steered_outputs(tree),
        run: Arc::new(move |t, input: &In| {
            as_test(name, || run_steered(t, tree, input.view()));
        }),
        classifier: None,
    }
}

/// The output declarations of a suite that follows the input's `<tree>/`
/// tree. Go: steeredOutputs.
pub fn steered_outputs(tree: &'static str) -> Vec<Output> {
    let decl = |pattern: &str, description: &str, inputs| Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: Some(inputs),
    };
    let input = || Inputs::Func(steered_inputs(tree));
    vec![
        decl(
            "values.txt",
            "The values the input's instructions give.",
            input(),
        ),
        decl(
            "?.txt",
            "A file the input's instructions name with one letter.",
            input(),
        ),
        decl("dir.txt", "The path of a temp dir the run made.", input()),
        decl(
            "archive.txt",
            "The archive's name, as the run received it.",
            input(),
        ),
        decl(
            "error.txt",
            "The error the input's instructions give.",
            Inputs::FromPositions,
        ),
        decl(
            "stdout.txt",
            "What the input's instructions write to stdout.",
            input(),
        ),
        decl(
            "stderr.txt",
            "What the input's instructions write to stderr.",
            input(),
        ),
    ]
}

/// The kinds of instruction under `<tree>/` that make the output file below
/// them: `<tree>/<kind>/<path>` makes `<path>`. Go: steeredKinds.
const STEERED_KINDS: [&str; 6] = ["out", "nonl", "crlf", "extranl", "marker", "twice"];

/// Maps a file a steered suite returns to the instructions under `<tree>/`
/// that make it, each whole: `<tree>/<kind>/<path>` for a kind that makes
/// `<path>`, and `<tree>/stdout`, `<tree>/stderr`, `<tree>/tempdir` and
/// `<tree>/archive` for stdout.txt, stderr.txt, dir.txt and archive.txt.
/// Where the view holds `<tree>/ranges/<path>`, it maps `<path>` as
/// [`steered_ranges`] reads that file instead. Go: steeredInputs.
pub fn steered_inputs(tree: &'static str) -> InputsFn {
    Arc::new(move |input: &View, p: &str| {
        if let Some(rs) = steered_ranges(input, &format!("{tree}/ranges/{p}")) {
            return rs;
        }
        let mut from: Vec<String> = STEERED_KINDS
            .iter()
            .map(|kind| format!("{tree}/{kind}/{p}"))
            .collect();
        match p {
            "stdout.txt" => from.push(format!("{tree}/stdout")),
            "stderr.txt" => from.push(format!("{tree}/stderr")),
            "dir.txt" => from.push(format!("{tree}/tempdir")),
            "archive.txt" => from.push(format!("{tree}/archive")),
            _ => {}
        }
        let mut rs = Vec::new();
        for f in from {
            // A directory, such as <tree>/out/<path> when the run also
            // returns <path>/x, makes nothing at <path>.
            if input.stat(&f).is_ok_and(|info| !info.is_dir()) {
                rs.push(Range {
                    path: f,
                    start: 0,
                    end: 0,
                });
            }
        }
        Ok(rs)
    })
}

/// The ranges a file of the input view states, in place of an inputs map's
/// own, where the view has the file. Each line is a range, `<start> <end>
/// <path>`, whose path may be empty; or `error <text>`, which it returns as
/// the error; or `panic <text>`, which it panics with. Go: steeredRanges.
///
/// Go's Range holds a line number as an int, which may be negative; here it
/// is a usize, so a negative one panics, as a line that is no range does.
pub fn steered_ranges(input: &View, file: &str) -> Option<Result<Vec<Range>, Error>> {
    let data = input.read_file(file).ok()?;
    let text = String::from_utf8_lossy(&data).into_owned();
    let mut rs = Vec::new();
    for line in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
        if let Some(text) = line.strip_prefix("error ") {
            return Some(Err(text.into()));
        }
        if let Some(text) = line.strip_prefix("panic ") {
            panic!("{text}");
        }
        let fields: Vec<&str> = line.splitn(3, ' ').collect();
        let no_range = || -> ! { panic!("{file}: {} is no range", quote(line)) };
        if fields.len() < 2 {
            no_range();
        }
        let (Ok(start), Ok(end)) = (fields[0].parse::<i64>(), fields[1].parse::<i64>()) else {
            no_range();
        };
        let (Ok(start), Ok(end)) = (usize::try_from(start), usize::try_from(end)) else {
            no_range();
        };
        rs.push(Range {
            path: fields.get(2).map_or_else(String::new, |p| p.to_string()),
            start,
            end,
        });
    }
    Some(Ok(rs))
}

/// The fixtures' positions: each line of an error's text of the form `at
/// <start> <end> <path>` is a range of the lines from start to end of the
/// file at path, the rest of the line; and a line `at panic <text>` panics
/// with the text. A path under the root that the view's file loader/root
/// names, an absolute path as a loader's positions give, is of the file at
/// the rest of the path. Go: steeredPositions.
///
/// A line whose numbers are negative is skipped here, as one that holds no
/// numbers is: Go's Range holds it, and a usize can't.
pub fn steered_positions(input: &View, err: &(dyn std::error::Error + 'static)) -> Vec<Range> {
    let mut root = String::new();
    if let Ok(data) = input.read_file("loader/root") {
        let text = String::from_utf8_lossy(&data);
        root = format!("{}/", text.strip_suffix('\n').unwrap_or(&text));
    }
    let mut rs = Vec::new();
    for line in err.to_string().split('\n') {
        let Some(rest) = line.strip_prefix("at ") else {
            continue;
        };
        if let Some(text) = rest.strip_prefix("panic ") {
            panic!("{text}");
        }
        let (start, rest) = rest.split_once(' ').unwrap_or((rest, ""));
        let (end, p) = rest.split_once(' ').unwrap_or((rest, ""));
        let (Ok(s), Ok(e)) = (start.parse::<i64>(), end.parse::<i64>()) else {
            continue;
        };
        let (Ok(s), Ok(e)) = (usize::try_from(s), usize::try_from(e)) else {
            continue;
        };
        let p = p.strip_prefix(root.as_str()).unwrap_or(p);
        rs.push(Range {
            path: p.to_owned(),
            start: s,
            end: e,
        });
    }
    rs
}

/// The suite that follows the do/ tree. Go: echo.
pub fn echo() -> Suite<Script> {
    steered("echo", "do")
}

/// The suite that follows the shout/ tree. Go: shout.
pub fn shout() -> Suite<Script> {
    steered("shout", "shout")
}

thread_local! {
    /// The text of the error the last steered run on this thread wrote, or
    /// `None`, which [`with_judge`] reads. A hypercase runs on one thread, and a
    /// thread runs one hypercase at a time, in a package that runs its inputs
    /// at once too. Go: steeredErrs, by the T of each run.
    static STEERED_ERR: RefCell<Option<String>> = const { RefCell::new(None) };

    /// The name of the test a steered run runs as, which `fail-on/<test>`
    /// compares, while one runs: the suite's, as [`with_name`] last renamed
    /// it. Go reads it as path.Base(t.Name()), from the hypercase's Go test,
    /// which hypercase's T has no counterpart of.
    static TEST_NAME: RefCell<Option<&'static str>> = const { RefCell::new(None) };
}

/// The text of the error the last steered run on this thread wrote, if it
/// wrote one. Go: steeredErrOf.
pub fn steered_err() -> Option<String> {
    STEERED_ERR.with(|e| e.borrow().clone())
}

/// Runs `f` as the test `name`, unless a wrapper outside it already named
/// the test: the outermost name, the suite's as registered, wins.
fn as_test<R>(name: &'static str, f: impl FnOnce() -> R) -> R {
    if TEST_NAME.with(|n| n.borrow().is_some()) {
        return f();
    }
    /// Forgets the name however f ends, through a panic or t.fatal among
    /// the ways.
    struct Forget;
    impl Drop for Forget {
        fn drop(&mut self) {
            TEST_NAME.with(|n| *n.borrow_mut() = None);
        }
    }
    TEST_NAME.with(|n| *n.borrow_mut() = Some(name));
    let _forget = Forget;
    f()
}

/// Runs the instructions of an input's tree, by the file under it each is
/// in: out/<path> writes <path>, error writes the error, input-fault writes a
/// decl::InputFault of its text as the error, wrapped in jenny's error as Go's
/// fmt.Errorf wraps it, errorf fails the hypercase with its text, and fail-on
/// fails it where a file that out/ writes contains its text, as a
/// perturbation's variant may where the base doesn't; fail-on/<test> does so
/// only in that test's hypercase. concurrent fails with its text, reads
/// circular and writes to stderr from threads of the run's own, 1024 times in
/// all; has asks t.has of a flaw named by its text, which no package registers;
/// and cleanup fails with its text from a cleanup. The other cleanup-
/// instructions register cleanups that write to stderr: cleanup-order three,
/// which number themselves; cleanup-fatal and cleanup-panic one, before the run
/// calls t.fatal, or panics, with its text; and cleanup-failnow two, the first
/// to run calling t.fatal with its text. cleanup-panics registers a cleanup
/// that panics, then panics, each with its text.
///
/// Go's goroutines are threads here, scoped to the run, since T is
/// borrowed for it. Go's late, which fails from a goroutine the run
/// doesn't wait for, once the run has returned, can't be written so, and
/// has no counterpart, as hypercase's T documents; nor have cleanup-context,
/// which reads the run's Context, which hypercase's T has none of,
/// cleanup-goexit, cleanup-goexit-fatal, cleanup-goexit-skip and
/// cleanup-goexit-panic, which call a runtime.Goexit T didn't make,
/// cleanup-panic-parallel, which calls T.Parallel, and
/// cleanup-tb-failnow-panic, cleanup-tb-failnow, tb-skipnow and tb-errorf,
/// which call the FailNow, SkipNow or Errorf of the testing.TB T embeds.
/// meet waits at the meeting its text names, as [`concurrent::meet`] does.
/// Go: runSteered.
pub fn run_steered(t: &T, tree: &str, input: &View) {
    STEERED_ERR.with(|e| *e.borrow_mut() = None);
    let mut fail_on = String::new();
    let mut wrote: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let paths = archive::paths(input).unwrap_or_else(|err| t.fatal(err.to_string()));
    for p in paths {
        let Some(rest) = p.strip_prefix(&format!("{tree}/")) else {
            continue;
        };
        let data = input
            .read_file(&p)
            .unwrap_or_else(|err| t.fatal(err.to_string()));
        let text = String::from_utf8_lossy(data.strip_suffix(b"\n").unwrap_or(&data)).into_owned();
        let (kind, sub) = rest.split_once('/').unwrap_or((rest, ""));
        match kind {
            "out" => {
                t.write_file(sub, &data);
                wrote.insert(sub.to_owned(), data);
            }
            "fail-on" => {
                if sub.is_empty() || Some(sub) == TEST_NAME.with(|n| *n.borrow()) {
                    fail_on = text;
                }
            }
            "nonl" => t.write_file(sub, data.strip_suffix(b"\n").unwrap_or(&data)),
            "crlf" => t.write_file(sub, replace_bytes(&data, b"\n", b"\r\n")),
            "extranl" => {
                let mut d = data;
                d.push(b'\n');
                t.write_file(sub, d);
            }
            "marker" => {
                let mut d = data;
                d.extend_from_slice(b"-- x --\n");
                t.write_file(sub, d);
            }
            "twice" => {
                t.write_file(sub, &data);
                t.write_file(sub, &data);
            }
            "up" => t.write_file(&format!("../{sub}"), data),
            "stdout" => t
                .stdout()
                .write_all(&data)
                .expect("a write to the run's stdout"),
            "stderr" => t
                .stderr()
                .write_all(&data)
                .expect("a write to the run's stderr"),
            "error" => {
                STEERED_ERR.with(|e| *e.borrow_mut() = Some(text.clone()));
                t.write_error(text);
            }
            "input-fault" => {
                let msg = format!("reading the view: {text}");
                STEERED_ERR.with(|e| *e.borrow_mut() = Some(msg.clone()));
                t.write_error(jenny::Error::wrap(
                    msg,
                    jenny::Error::typed(InputFault { err: text.into() }),
                ));
            }
            "panic" => panic!("{text}"),
            "panic-deeper" => panic_deeper(&text),
            "fatal" => t.fatal(text),
            "errorf" => t.error(text),
            "fail" => t.fail(),
            "error-twice" => {
                t.write_error(text.clone());
                t.write_error(text);
            }
            "has-none" => {
                t.has(&[]);
            }
            "cleanup" => t.cleanup(move |t| t.error(&text)),
            "cleanup-order" => {
                for i in 0..3 {
                    t.cleanup(move |t| {
                        writeln!(t.stderr(), "cleanup {}", i + 1).expect("a write to stderr");
                    });
                }
            }
            "cleanup-fatal" => {
                t.cleanup(|t| writeln!(t.stderr(), "cleaned up").expect("a write to stderr"));
                t.fatal(text);
            }
            "cleanup-panic" => {
                t.cleanup(|t| writeln!(t.stderr(), "cleaned up").expect("a write to stderr"));
                panic!("{text}");
            }
            // Go's second cleanup writes, after its Fatal, that it went on
            // past it; here t.fatal returns `!`, so the compiler refuses
            // what would follow it.
            "cleanup-failnow" => {
                t.cleanup(|t| {
                    writeln!(t.stderr(), "the next cleanup ran").expect("a write to stderr");
                });
                t.cleanup(move |t| t.fatal(&text));
            }
            "cleanup-panics" => {
                let in_cleanup = format!("cleanup: {text}");
                t.cleanup(move |_| panic!("{in_cleanup}"));
                panic!("{text}");
            }
            "has" => {
                let Some(name) = Name::parse(&text) else {
                    t.fatal(format!("{tree}: {} is no flaw's name", quote(&text)));
                };
                t.has(&[Flaw {
                    name,
                    description: "A flaw no package registers.".to_owned(),
                }]);
            }
            "concurrent" => {
                std::thread::scope(|scope| {
                    for _ in 0..16 {
                        scope.spawn(|| {
                            for _ in 0..64 {
                                t.error(&text);
                                t.has(&[circular()]);
                                writeln!(t.stderr(), ".").expect("a write to stderr");
                            }
                        });
                    }
                });
            }
            "tempdir" => t.write_file("dir.txt", format!("{}\n", temp_dir())),
            "archive" => t.write_file("archive.txt", format!("{}\n", t.archive())),
            "edit" => {
                if let Err(err) = edit_archive(t.archive(), &text) {
                    t.fatal(err);
                }
            }
            "meet" => concurrent::meet(t, &text),
            "probe" | "probe-panic" | "ranges" => {}
            _ => t.fatal(format!("{tree}: no instruction {p}")),
        }
    }
    if !fail_on.is_empty() {
        for (p, data) in &wrote {
            if find_bytes(data, fail_on.as_bytes()) {
                t.error(format!("{p} contains {fail_on}"));
            }
        }
    }
}

/// Panics with `text`, from a function other than [`run_steered`], as a
/// panic that moved to another function would. Go: panicDeeper.
pub fn panic_deeper(text: &str) -> ! {
    panic!("{text}")
}

/// Whether `data` holds `what`. Go: bytes.Contains.
pub fn find_bytes(data: &[u8], what: &[u8]) -> bool {
    what.is_empty() || data.windows(what.len()).any(|w| w == what)
}

/// `s` with every Unicode letter mapped to its upper case, as
/// [`upper_char`] maps it. Go: strings.ToUpper.
pub fn upper_str(s: &str) -> String {
    s.chars().map(upper_char).collect()
}

/// `c`'s upper case, one character for one. Go: unicode.ToUpper, its
/// simple case mapping. Where Rust's [`char::to_uppercase`] gives several
/// characters, from the special casing, Go keeps the character, except the
/// small Greek letters with ypogegrammeni, which it maps to the letters
/// with prosgegrammeni.
pub fn upper_char(c: char) -> char {
    let mut up = c.to_uppercase();
    if up.len() == 1 {
        return up.next().unwrap_or(c);
    }
    let simple = match c {
        '\u{1F80}'..='\u{1F87}' | '\u{1F90}'..='\u{1F97}' | '\u{1FA0}'..='\u{1FA7}' => c as u32 + 8,
        '\u{1FB3}' | '\u{1FC3}' | '\u{1FF3}' => c as u32 + 9,
        _ => return c,
    };
    char::from_u32(simple).unwrap_or(c)
}

/// The judgment of a test whose code under test errs exactly on the inputs
/// that state one of `ps`: it fails the test on an error where the input
/// states none of them, and on none where it states one. Go: judgeErr.
pub fn judge_err(t: &T, err: Option<&dyn std::fmt::Display>, ps: &[Flaw]) {
    let names: Vec<&str> = ps.iter().map(|p| p.name.as_str()).collect();
    let has = t.has(ps);
    match err {
        None if has => t.error(format!(
            "no error, and the input states one of {}",
            names.join(", ")
        )),
        Some(err) if !has => t.error(format!(
            "an error, and the input states none of {}: {err}",
            names.join(", ")
        )),
        _ => {}
    }
}

/// The start of the name of each temp dir a steered run makes, under the
/// system's temp dir: Go's t.TempDir names its dir for the test, under
/// TestCorpus.
pub const TEMP_DIR_PREFIX: &str = "hypercase-selftest-tempdir-";

/// A new temp dir's path, which differs on every run. Go's t.TempDir makes
/// one, which testing removes once the hypercase's test is over; the run only
/// returns the path, so this removes the dir at once.
fn temp_dir() -> String {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = std::env::temp_dir().join(format!(
        "{TEMP_DIR_PREFIX}{}-{n}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir(&dir).unwrap_or_else(|e| panic!("making {}: {e}", dir.display()));
    let _ = std::fs::remove_dir(&dir);
    dir.to_str().expect("a UTF-8 temp dir").to_owned()
}

fn replace_bytes(data: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut rest = data;
    while let Some(i) = rest.windows(from.len()).position(|w| w == from) {
        out.extend_from_slice(&rest[..i]);
        out.extend_from_slice(to);
        rest = &rest[i + from.len()..];
    }
    out.extend_from_slice(rest);
    out
}

/// [`judge_err`] of the error a morphism's code under test returned, if it
/// returned one.
pub fn judge_result<V>(t: &T, r: &Result<V, Error>, ps: &[Flaw]) {
    judge_err(t, r.as_ref().err().map(|e| e as &dyn std::fmt::Display), ps);
}

/// Adds a line to a section of the archive, or to its comment, or to a
/// member of a packed file under testdata/hypercase/, named by its location
/// from the corpus root, as [`hypercase::internal::subtree::split_member`]
/// splits it, unless it already ends with that line. The instruction is the
/// section's name, or the member's location, then optionally the line,
/// which is "edited" when it is left out. Go: editArchive.
fn edit_archive(archive_name: &str, instruction: &str) -> Result<(), Error> {
    let (section, line) = instruction.split_once('\n').unwrap_or((instruction, ""));
    let line = format!("{}\n", if line.is_empty() { "edited" } else { line });
    let corpus = root::find(".", ".")?;
    let edit = |b: &mut Vec<u8>| {
        if !b.ends_with(line.as_bytes()) {
            b.extend_from_slice(line.as_bytes());
        }
    };
    if section.starts_with("testdata/hypercase/") {
        let Some((file, name)) = hypercase::internal::subtree::split_member(section) else {
            return Err(format!("{section} is no member of a packed file").into());
        };
        let mut found = false;
        hypercase::internal::subtree::rewrite(&jenny::fs::join(&[corpus.dir().as_str(), file]), |m| {
            if let Some(data) = m.get_mut(name) {
                found = true;
                edit(data);
            }
        })?;
        if !found {
            return Err(format!("{file} has no member {name}").into());
        }
        return Ok(());
    }
    let p = jenny::fs::join(&[
        corpus.dir().as_str(),
        "testdata",
        "script",
        &format!("{archive_name}.txtar"),
    ]);
    let data = osfs::read_file(&p)?;
    let mut a = archive::parse(&data);
    if section == "comment" {
        edit(&mut a.comment);
    }
    for s in &mut a.sections {
        if s.name == section {
            edit(&mut s.data);
        }
    }
    if a.format() != data {
        archive::write(&p, &a)?;
    }
    Ok(())
}

/// Gives a suite the probe that reads the do/ tree: do/probe holds the
/// reason it says no, and an empty one says no with no reason;
/// do/probe-panic holds what it panics with. Go: withProbe.
pub fn with_probe(mut s: Suite<Script>) -> Suite<Script> {
    s.probe = Some(Arc::new(|input: &Script| steered_probe(input.view(), "do")));
    s
}

/// The probe that reads a tree: `<tree>/probe` holds the reason it says
/// no, and an empty one says no with no reason; `<tree>/probe-panic` holds
/// what it panics with. Go: steeredProbe.
pub fn steered_probe(input: &View, tree: &str) -> Result<(), String> {
    if let Ok(data) = input.read_file(&format!("{tree}/probe-panic")) {
        let text = String::from_utf8_lossy(&data);
        panic!("{}", text.strip_suffix('\n').unwrap_or(&text));
    }
    match input.read_file(&format!("{tree}/probe")) {
        Ok(data) => Err(String::from_utf8_lossy(&data).trim().to_owned()),
        Err(_) => Ok(()),
    }
}

/// The suite, renamed. Its run runs as the test `name`, which a steered
/// run's `fail-on/<test>` compares. Go: withName.
pub fn with_name<In>(mut s: Suite<In>, name: &'static str) -> Suite<In> {
    s.name = Name::new(name);
    let run = s.run;
    s.run = Arc::new(move |t, input: &In| as_test(name, || run(t, input)));
    s
}

/// The suite, with another description. Go: withDescription.
pub fn with_description<In>(mut s: Suite<In>, d: &str) -> Suite<In> {
    s.description = d.to_owned();
    s
}

/// A steered suite that judges its error by `ps`, as [`judge_err`] does.
/// Go: withJudge.
pub fn with_judge<In>(mut s: Suite<In>, ps: Vec<Flaw>) -> Suite<In> {
    let run = s.run;
    s.run = Arc::new(move |t, input: &In| {
        run(t, input);
        let err = steered_err();
        judge_err(t, err.as_ref().map(|e| e as &dyn std::fmt::Display), &ps);
    });
    s
}

/// The suite, with other output declarations. Go: withOutputs.
pub fn with_outputs<In>(mut s: Suite<In>, os: Vec<Output>) -> Suite<In> {
    s.outputs = os;
    s
}

// Go's withCorpus, which names a suite's Corpus, is RawSuite's: only a
// suite over the raw input view names one (raw::raw_steered).

fn flaw(name: &'static str, description: &str) -> Flaw {
    Flaw {
        name: Name::new(name),
        description: description.to_owned(),
    }
}

/// Go: circular.
pub fn circular() -> Flaw {
    flaw(
        "circular",
        "Some cell's formula refers back to itself, directly or through other cells.",
    )
}

/// Go: dangling.
pub fn dangling() -> Flaw {
    flaw(
        "dangling",
        "Some formula refers to a cell the sheet doesn't have.",
    )
}

/// Registered, and no test of the step 3 to 5 fixtures judges by it. Go:
/// malformed.
pub fn malformed() -> Flaw {
    flaw(
        "malformed",
        "Some cell holds neither a number nor a formula.",
    )
}

/// circular, declared again with another description. Go: loop.
pub fn loop_() -> Flaw {
    flaw("circular", "A loop.")
}

/// An output declaration of the do/ tree's instructions.
fn do_output(pattern: &str, description: &str) -> Output {
    Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: Some(Inputs::Func(steered_inputs("do"))),
    }
}

/// A registration of the fixtures, by its name.
pub type Registered = fn() -> Registration;

/// The fixtures' declaration sets, by name. Go: registrations.
///
/// Go's two-projects calls Register twice; here the one registration takes
/// the second project. Go's no-run, unknown and corpus-set register what
/// doesn't compile here, and its late registers once a test started, which
/// a registration built before main runs can't; the transcripts' runs of
/// them are rules of the rewrite table that drop them.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("echo", || {
        register![project(), root_package(), script_format(), own![echo()]]
    }),
    ("echo-nodesc", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![with_description(echo(), " \n")],
        ]
    }),
    ("bad-name", || {
        register![project(), script_format(), own![with_name(echo(), "Echo")]]
    }),
    ("two-names", || {
        register![project(), script_format(), own![echo(), echo()]]
    }),
    ("no-project", || register![script_format(), own![echo()]]),
    ("two-projects", || {
        let mut r = register![project(), script_format(), own![echo()]];
        r.register([project().into()]);
        r
    }),
    ("judged", || {
        register![
            project(),
            root_package(),
            circular(),
            dangling(),
            malformed(),
            script_format(),
            own![with_judge(echo(), vec![circular(), dangling()])],
        ]
    }),
    // judged-circular is judged's echo before it reads dangling, with the
    // same registry.
    ("judged-circular", || {
        register![
            project(),
            root_package(),
            circular(),
            dangling(),
            malformed(),
            script_format(),
            own![with_judge(echo(), vec![circular()])],
        ]
    }),
    ("has-unregistered", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![with_judge(echo(), vec![circular()])],
        ]
    }),
    ("has-registered-later", || {
        let mut r = register![
            project(),
            root_package(),
            script_format(),
            own![with_judge(echo(), vec![circular(), dangling()])],
        ];
        r.register([circular().into(), dangling().into()]);
        r
    }),
    ("has-other-description", || {
        register![
            project(),
            root_package(),
            loop_(),
            script_format(),
            own![with_judge(echo(), vec![circular()])],
        ]
    }),
    ("flaw-nodesc", || {
        let p = || Flaw {
            name: Name::new("circular"),
            description: String::new(),
        };
        register![
            project(),
            root_package(),
            p(),
            script_format(),
            own![with_judge(echo(), vec![p()])],
        ]
    }),
    ("two-flaws", || register![project(), circular(), circular()]),
    ("bad-flaw-name", || {
        register![project(), flaw("Circular", "A loop.")]
    }),
    ("echo-shout", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![echo(), shout()]
        ]
    }),
    // echo-shout, with two corpus checks, registered out of name order.
    ("echo-shout-checks", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![echo(), shout()],
            outcomes::steered_check("none", Vec::new(), None),
            outcomes::hypercases_check(),
        ]
    }),
    ("two-corpora", || {
        register![
            project(),
            root_package(),
            script_format(),
            other_format(),
            own![echo(), steered::<Other>("shout", "shout")],
        ]
    }),
    ("probe", || {
        register![
            project(),
            root_package(),
            circular(),
            script_format(),
            own![with_judge(with_probe(echo()), vec![circular()])],
        ]
    }),
    ("probe-none", || {
        register![
            project(),
            root_package(),
            circular(),
            script_format(),
            own![with_judge(echo(), vec![circular()])],
        ]
    }),
    ("nested", || {
        let mut outputs = steered_outputs("do");
        outputs.push(do_output("*/*", "A file one directory down."));
        register![
            project(),
            root_package(),
            script_format(),
            own![with_outputs(echo(), outputs)],
        ]
    }),
    // unwritable can make each of outputs()'s problems: a.txt matches two
    // declarations, and its RenderError is steered.
    ("unwritable", || {
        let mut outputs = steered_outputs("do");
        outputs.push(do_output("a.txt", "The file a, which ?.txt matches too."));
        outputs.push(do_output("*/*", "A file one directory down."));
        register![
            morphisms::project_render(),
            root_package(),
            script_format(),
            own![with_outputs(echo(), outputs)],
        ]
    }),
    ("narrow", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![with_outputs(echo(), narrow_outputs())],
        ]
    }),
    ("output-nodesc", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![with_outputs(echo(), vec![do_output("values.txt", "\n")])],
        ]
    }),
    ("bad-pattern", || {
        register![
            project(),
            script_format(),
            own![with_outputs(
                echo(),
                vec![do_output("values[.txt", "The values.")]
            )],
        ]
    }),
    ("bad-pattern-path", || {
        register![
            project(),
            script_format(),
            own![with_outputs(
                echo(),
                vec![do_output("../values.txt", "The values.")]
            )],
        ]
    }),
    ("via-pattern", || {
        register![
            project(),
            script_format(),
            own![with_outputs(
                echo(),
                vec![do_output("via/echo/values.txt", "The values.")]
            )],
        ]
    }),
    ("via-class", || {
        register![
            project(),
            script_format(),
            own![with_outputs(
                echo(),
                vec![do_output("[v]ia/echo/*", "The values.")]
            )],
        ]
    }),
    ("bad-dir", || {
        register![
            project(),
            Format::<Script> {
                dir: Name::new("Script"),
                description: "A script.".to_owned(),
                perturbations: Vec::new(),
            },
        ]
    }),
    ("two-roots", || register![project(), root("a"), root("b")]),
    ("bad-root", || register![project(), root("/abs")]),
    ("two-root-packages", || {
        register![project(), root_package(), root_package()]
    }),
    ("no-root-check", || {
        register![project(), script_format(), own![echo()]]
    }),
    // Packages over one shared corpus: a at the workspace root, b below it.
    ("pkg-a", || {
        register![project(), root_package(), script_format(), own![echo()]]
    }),
    ("pkg-a-noroot", || {
        register![project(), script_format(), own![echo()]]
    }),
    ("pkg-a-circular", || {
        register![
            project(),
            root_package(),
            circular(),
            script_format(),
            own![echo()]
        ]
    }),
    ("pkg-b", || {
        register![project(), script_format(), own![shout()]]
    }),
    ("pkg-b-gone", || register![project()]),
    ("root-only", || register![project(), root_package()]),
    ("pkg-b-echo", || {
        register![project(), script_format(), own![with_name(shout(), "echo")]]
    }),
    ("pkg-b-circular", || {
        register![
            project(),
            circular(),
            script_format(),
            own![with_judge(shout(), vec![circular()])],
        ]
    }),
    ("pkg-b-loop", || {
        register![
            project(),
            loop_(),
            script_format(),
            own![with_judge(shout(), vec![loop_()])],
        ]
    }),
    ("pkg-b-root", || {
        register![project(), root_package(), script_format(), own![shout()]]
    }),
    // pkg-b-root-named names the workspace root as its corpus root.
    ("pkg-b-root-named", || {
        register![
            project(),
            root("."),
            root_package(),
            script_format(),
            own![shout()]
        ]
    }),
    ("pkg-b-other", || {
        register![project(), root("other"), script_format(), own![shout()]]
    }),
    ("pkg-b-later", || {
        register![
            project(),
            later_format(),
            own![steered::<Later>("shout", "shout")]
        ]
    }),
    ("corp-a", || {
        register![
            project(),
            root("corp"),
            root_package(),
            script_format(),
            own![echo()]
        ]
    }),
    ("corp-b", || {
        register![
            project(),
            root("corp"),
            root_package(),
            script_format(),
            own![shout()]
        ]
    }),
    ("corp-root-only", || {
        register![project(), root("corp"), root_package()]
    }),
    // Issue links, given out of order.
    ("echo-links", || {
        let mut p = project();
        p.issue_links = vec![
            hypercase::decl::IssueLink::new(
                r"sheets#(\d+)",
                "https://example.com/sheets/issues/$1",
            ),
            hypercase::decl::IssueLink::new(
                r"recipes#(\d+)",
                "https://example.com/recipes/issues/$1",
            ),
        ];
        register![p, root_package(), script_format(), own![echo()]]
    }),
    ("bad-link-pattern", || {
        let mut p = project();
        p.issue_links = vec![hypercase::decl::IssueLink::new(
            r"sheets#(\d+",
            "https://example.com/sheets/issues/$1",
        )];
        register![p, root_package(), script_format(), own![echo()]]
    }),
    ("link-no-url", || {
        let mut p = project();
        p.issue_links = vec![hypercase::decl::IssueLink::new(r"sheets#(\d+)", " ")];
        register![p, root_package(), script_format(), own![echo()]]
    }),
];

/// narrow's declarations: a.txt matches two of them. Go: narrow's, which
/// raw-narrow repeats.
pub fn narrow_outputs() -> Vec<Output> {
    vec![
        do_output("values.txt", "The values."),
        do_output("?.txt", "A file named with one letter."),
        do_output("a.txt", "The file a."),
    ]
}

/// The registration named `name`, among every table of the fixtures', and
/// the topologies' and branchings', which their names give
/// ([`topology::registration`]). Go: harness_test.go's init, which looks
/// it up in each map in turn, and in topologyRegistration.
pub fn registration(name: &str) -> Option<Box<dyn FnOnce() -> Registration>> {
    let table = [
        REGISTRATIONS,
        raw::REGISTRATIONS,
        morphisms::REGISTRATIONS,
        strip::REGISTRATIONS,
        subtree::REGISTRATIONS,
        perturbations::REGISTRATIONS,
        outcomes::REGISTRATIONS,
        chain::REGISTRATIONS,
        inputs::REGISTRATIONS,
        topology::CYCLE_REGISTRATIONS,
        hypotheses::REGISTRATIONS,
        crosschecks::REGISTRATIONS,
        layout::REGISTRATIONS,
        concurrent::REGISTRATIONS,
    ]
    .into_iter()
    .flatten()
    .find(|(n, _)| *n == name)
    .map(|(_, r)| *r);
    match table {
        Some(r) => Some(Box::new(r)),
        None => topology::registration(name),
    }
}

/// A package of a fixture: its directory, and the registration it runs.
/// Go: fixturePkg.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixturePkg {
    pub dir: &'static str,
    pub registration: &'static str,
}

const fn pkg(dir: &'static str, registration: &'static str) -> FixturePkg {
    FixturePkg { dir, registration }
}

/// For each fixture, its packages' directories and the registration each
/// runs, so the self-tests can run every fixture in another form, and
/// check their committed registries. Go: fixturePackages.
pub const FIXTURE_PACKAGES: &[(&str, &[FixturePkg])] = &[
    ("basic", &[pkg(".", "echo")]),
    ("cant-hold", &[pkg(".", "echo")]),
    ("changed", &[pkg(".", "echo")]),
    ("descriptions", &[pkg(".", "echo")]),
    ("error", &[pkg(".", "echo")]),
    ("expected", &[pkg(".", "judged")]),
    ("fatal", &[pkg(".", "echo")]),
    ("form", &[pkg(".", "echo")]),
    ("framework-names", &[pkg(".", "echo")]),
    ("gaps", &[pkg(".", "judged")]),
    ("gaps-form", &[pkg(".", "judged")]),
    ("missing-error", &[pkg(".", "judged")]),
    ("missing-golden", &[pkg(".", "echo")]),
    ("newline", &[pkg(".", "echo")]),
    ("orphans", &[pkg(".", "echo")]),
    ("panic", &[pkg(".", "echo")]),
    ("panic-states", &[pkg(".", "judged")]),
    ("flaws-form", &[pkg(".", "judged")]),
    ("regen", &[pkg(".", "echo")]),
    ("skip", &[pkg(".", "echo")]),
    ("temp-left", &[pkg(".", "echo")]),
    ("tempdir", &[pkg(".", "echo")]),
    ("unexpected", &[pkg(".", "judged")]),
    ("unknown-flaw", &[pkg(".", "judged")]),
    ("unread-flaw", &[pkg(".", "judged")]),
    ("weakness", &[pkg(".", "judged")]),
    ("two-tests", &[pkg(".", "echo-shout")]),
    ("two-corpora", &[pkg(".", "two-corpora")]),
    ("probes", &[pkg(".", "probe")]),
    ("no-input", &[pkg(".", "probe")]),
    ("empty-corpus", &[pkg(".", "echo")]),
    ("outputs", &[pkg(".", "narrow")]),
    ("file-dir", &[pkg(".", "nested")]),
    ("shared", &[pkg(".", "pkg-a"), pkg("b", "pkg-b")]),
    ("ladder", &[pkg(".", "ladder")]),
    ("morphism-errors", &[pkg(".", "ladder")]),
    ("render", &[pkg(".", "ladder-render")]),
    ("input-fault", &[pkg(".", "ladder-input-fault")]),
    ("params", &[pkg(".", "calc-only")]),
    ("two-formats", &[pkg(".", "two-formats")]),
    (
        "shared-ladder",
        &[pkg(".", "ladder-a"), pkg("b", "ladder-b")],
    ),
    ("no-archive", &[pkg(".", "morphism-only")]),
    ("no-product", &[pkg(".", "picked")]),
    ("variants", &[pkg(".", "variants")]),
    ("perturbations", &[pkg(".", "perturbations")]),
    ("perturbation-failures", &[pkg(".", "poke")]),
    ("outcomes", &[pkg(".", "outcomes")]),
    ("outcome-failures", &[pkg(".", "outcomes")]),
    ("check-gaps", &[pkg(".", "check-gaps")]),
    ("chain", &[pkg(".", "chain")]),
    ("chain-render", &[pkg(".", "chain-render")]),
    ("chain-past", &[pkg(".", "chain-past")]),
    ("chain-twice", &[pkg(".", "chain-twice")]),
    ("chain-shared", &[pkg(".", "chain-a"), pkg("b", "chain-b")]),
    ("strip", &[pkg(".", "strip-a"), pkg("b", "strip-b")]),
    ("hypotheses", &[pkg(".", "hyp")]),
    (
        "hypotheses-shared",
        &[pkg(".", "hyp"), pkg("b", "hyp-b-stated")],
    ),
    ("cross-checks", &[pkg(".", "cross-checks")]),
    (
        "cross-checks-shared",
        &[pkg(".", "cross-checks-a"), pkg("b", "cross-checks-b")],
    ),
    ("langs", &[pkg(".", "raw-pkg-a")]),
    ("concurrent", &[pkg(".", "concurrent")]),
    ("concurrent-meet", &[pkg(".", "concurrent-meet")]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The rewrite table names the fixtures' types as type_name does.
    #[test]
    fn type_names() {
        use std::any::type_name;
        assert_eq!(
            [SCRIPT_TYPE, OTHER_TYPE, LATER_TYPE],
            [
                type_name::<Script>(),
                type_name::<Other>(),
                type_name::<Later>()
            ]
        );
    }

    /// No two registrations share a name.
    #[test]
    fn registration_names_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for (n, _) in REGISTRATIONS
            .iter()
            .chain(raw::REGISTRATIONS)
            .chain(morphisms::REGISTRATIONS)
            .chain(strip::REGISTRATIONS)
            .chain(perturbations::REGISTRATIONS)
            .chain(outcomes::REGISTRATIONS)
            .chain(chain::REGISTRATIONS)
            .chain(inputs::REGISTRATIONS)
            .chain(topology::CYCLE_REGISTRATIONS)
            .chain(hypotheses::REGISTRATIONS)
            .chain(crosschecks::REGISTRATIONS)
            .chain(layout::REGISTRATIONS)
            .chain(concurrent::REGISTRATIONS)
        {
            assert!(seen.insert(*n), "two registrations are named {n}");
        }
    }

    /// upper_str and upper_char map a letter as Go's strings.ToUpper and
    /// unicode.ToUpper do, where Rust's full case mapping gives more than
    /// one character.
    #[test]
    fn upper_is_gos() {
        assert_eq!(upper_str("a/é-ß"), "A/É-ß");
        assert_eq!(upper_char('\u{FB00}'), '\u{FB00}');
        assert_eq!(upper_char('\u{1F80}'), '\u{1F88}');
        assert_eq!(upper_char('\u{1F88}'), '\u{1F88}');
        assert_eq!(upper_char('\u{1FB3}'), '\u{1FBC}');
    }
}
