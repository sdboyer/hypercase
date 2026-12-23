// Ported from github.com/sdboyer/hypercase/cmd/hypercase/main.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! `hypercase`, hypercase's command line.
//!
//! Usage:
//!
//! ```text
//! hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>
//! hypercase strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]
//! hypercase view [--root dir] [--base rev] [--rev rev] [--json]
//! ```
//!
//! Each command takes its flags in their two-dash form, as `--root`, after
//! its name and before its first argument: every word after that is an
//! argument. A long flag given with one dash, as `-root`, is an unknown
//! flag, a usage error, and so is a flag before the command's name, but for
//! help's. `--help`, `-h` or the help command writes a command's help on
//! stdout. Among a command's flags, `--help` or `-h` writes its help
//! whatever arguments follow, as long as every flag parses; after a flag
//! that takes a value, as in `--format --help`, it is that value. The help
//! command refuses a topic that names no command, or has words after the
//! command's name, `--help` among them, a usage error. With no command,
//! hypercase writes its usage on stderr and exits 2. The [`cobra`] module
//! reads the command line, and writes the help, the usage and the usage
//! errors, as the Go implementation's cobra and pflag do.
//!
//! # report
//!
//! report compares two git revisions of a corpus root, read from the
//! repository's object store, never the working tree. A case exists at a
//! revision when its outcome file does. The report writes one HTML page on
//! stdout, which runs no script and loads nothing: the problems it found
//! and doesn't pick between, a gap on a case that ran nothing, which the
//! run refuses, among them; the corpus checks whose findings changed; the
//! cases that changed, ranked, with changed outcomes first, then cases that
//! disappeared, then files that changed under the same outcome, then inputs
//! files that alone changed, then cases that appeared, each file with its
//! line diff, what changed in its reverse map and the input lines it comes
//! from, and each case with the gap that marks it, named the base's
//! `variant/*` line where that line marks a hand-written variant's case, as
//! the matrix names it too, and labelled a closed gap where its test
//! passed, which the run fails until the gap is removed, and a misplaced
//! gap where the case ran nothing, which the run refuses, or, where the
//! change closed a known gap, the gap that marked the case at `<a>`, named
//! the same way: no gap marks it at `<b>`, and its outcome there says
//! passed; the matrix of each corpus at `<b>`, each case marked where the
//! run fails it or it is a known gap; and the descriptions of what the
//! registries and archives declare, from `<b>`, or from `<a>` for what
//! `<b>` lacks. With `--format text` it writes the problems, the changed
//! findings and the ranked changes as plain text instead.
//!
//! With `--format markdown`, report writes the report as Markdown instead, for
//! a comment on a pull or merge request, which the caller posts. It opens with
//! the state, on one line: how many cases the run fails at `<b>`, as its test
//! failed or panicked on one that no gap marks, or a probe skipped one under a
//! test with none, or a gap marks one whose test passed, a gap that is closed;
//! how many of the cases at `<a>` changed; and, where there are any, how many
//! cases appeared, how many known gaps the change closed, how many corpus
//! checks' findings changed, how many problems the report found at `<b>`, and
//! how many at `<a>`, named for it. A link to `--view-url` follows, where it is
//! given: the address of a page of hypercase view of the same change, an
//! absolute http or https URL. Then come the revisions. With `--view-url`, the
//! report ends there, since the view shows the details. Without it, the details
//! follow, each section folded in a details element, which GitHub and GitLab
//! render: the cases the run fails at `<b>`, a gap on one whose test passed
//! labelled a closed gap, the known gaps closed, the changed findings, the
//! problems at `<b>`, then those at `<a>`, the ranked changes to the cases at
//! `<a>`, each case a list item with its gap, labelled as the HTML labels it,
//! and the paths of its files that changed, each with how it changed, how many
//! lines it adds and removes, and whether its reverse map changed too, and last
//! the cases that appeared, a line for each input naming the tests of its cases
//! that no gap marks, each with its outcome's state where that isn't passed,
//! and a line for each case a gap marks, with its outcome and its gap. It shows
//! no line of a case's files or of their reverse maps, since the change commits
//! them, and leaves out the flaws and the files of the cases that appeared, the
//! input lines, the matrices and the descriptions, which the page and the view
//! show. `--max-bytes` caps the length of a report without `--view-url`, at
//! 60000 bytes unless given, which fits a GitHub comment, of at most 65536
//! characters, with room for lines the caller adds. Past the cap, the details
//! stop before the first case, input's cases that appeared, problem, check's
//! findings or known gap that doesn't fit, and a line says so, and that
//! hypercase report writes the whole report as an HTML page. report fails,
//! writing nothing, where the state and that line alone pass the cap. The
//! [`url`] module says how `--view-url` is checked.
//!
//! report exits 2 for a usage error: an unknown flag, a flag without its value,
//! or a value its type refuses; `--format` other than html, text or markdown;
//! `--view-url` or `--max-bytes` without `--format markdown`; `--view-url` with
//! `--max-bytes`; `--max-bytes` below 1; `--view-url` that is no absolute http
//! or https URL, or has a space; or a number of revisions other than two. It
//! exits 1, with the cause on stderr, where it can't build the report or write
//! it.
//!
//! It reads registries of each format from the oldest this hypercase reads
//! to its own, and refuses another at `<b>`: an older one giving its format
//! and the oldest this hypercase reads, and a newer one naming the
//! hypercase that reads it. At `<a>`, a registry whose head names the
//! corpus root, of such a format, leaves the whole of `<a>` unread past its
//! registries, and report says so in every format, in the changes' place,
//! giving the format and those this hypercase reads: it shows no change,
//! only the corpus at `<b>`, and exits 0. So a change that moves the
//! hypercase a project requires to one that no longer reads the base's
//! format, or back to one that doesn't read it yet, gets a report, not a
//! failure. Any other registry at `<a>` it refuses still fails the report,
//! and so does one of a newer format that names no corpus root, which may
//! be another corpus root's.
//!
//! report reads the archives of each corpus the registries declare as a run
//! lists the corpus's directory. It passes over an entry whose name the Go
//! toolchain ignores, one starting with `.` or `_`, but a temp file a write
//! left, and every other entry must be an archive: a regular file
//! `<name>.txtar`, whose name follows the naming rule. Any other entry fails
//! the report at `<b>`, saying what the entry is, then the fix. At `<a>`,
//! which can't be changed, such an entry leaves the rest of `<a>` unread,
//! and report says so in every format, in the changes' place, saying what
//! the entry is: it shows no change, only the corpus at `<b>`, and exits 0.
//!
//! report's `--root` names the corpus root, relative to the current
//! directory and inside the repository; it refuses an absolute path.
//! Without `--root`, the corpus root is the one the registry of the package
//! in the current directory records, at `<b>`, or at `<a>` where `<b>` has
//! no workspace there, or, with no registry there, the workspace root, from
//! any directory of the workspace. A directory `cargo test --workspace`
//! skips is no package's, and has no registry. A registry's corpus root that
//! lies inside a workspace nested in the package's is refused: report reads
//! a corpus root's registries in the workspace it lies in.
//!
//! # strip
//!
//! strip removes update-written sections from the archives of a corpus root,
//! telling them from hand-written ones by name alone, and leaves every
//! hand-written section's bytes as they were. A person runs it, never an
//! update; the update that follows writes the sections again from the inputs
//! and the code. The archives are the inputs of each corpus the registries
//! that record the corpus root declare, as a run lists the corpus's
//! directory, and every other `*.txtar` file under the corpus root's
//! `testdata/`, as the root-package check finds them: directly in
//! `testdata/`, or in a directory of no declared corpus, at any depth, but
//! not inside a nested workspace or another corpus root. In a corpus's
//! directory, an entry whose name the Go toolchain ignores, one starting
//! with `.` or `_`, is passed over, but a temp file a write left, and every
//! other entry must be an archive, a regular file `<name>.txtar` whose name
//! follows the naming rule, so strip lists a corpus's directory whole, and a
//! nested workspace's `Cargo.toml` there fails it. Nothing under `testdata/`
//! that strip reaches, `testdata/` itself included, is a symbolic link:
//! strip refuses one, as the root-package check does, and as a run and the
//! report do in each corpus they read. With no flags it strips every
//! archive, and removes the registries that record the corpus root and the
//! findings files in their packages' `testdata/checks/`. It keeps a
//! package's registry while a findings file of the package is left, so that
//! strip run again finds it, and every registry while it leaves a `*.txtar`
//! file as it was, for a problem of form, a failed write or a place that is
//! no archive's, so that strip run again reads the registries as this run
//! did.
//!
//! `--test` limits it to a test's sections, at every level, and
//! `--perturbation` to those under a perturbation's variant,
//! `perturbation/<name>/<lang>/`; given together, they limit it to the test's
//! sections under that variant. Either leaves the registries and findings files
//! as they are. It leaves the sections of a case a gap marks in place, and
//! lists the case; `--gaps` strips them too. It prints a line for each archive
//! it changed, each such case it left and each file it left with a problem,
//! then the update to run. The line it prints for each such case gives the
//! command that strips it: `--test` with its test, `--perturbation` for a case
//! of a perturbation's variant, and `--gaps`. No flag limits strip to one
//! archive or to a hand-written variant, so that command strips the test's
//! other marked cases too. A line that says to run strip again gives the
//! command, with `--root` unless strip ran at the workspace root on the
//! workspace-root corpus and the registry there, if there is one, records that
//! corpus. A command quotes the root's path where a shell would read it as
//! other than itself.
//!
//! strip exits 1 having removed nothing when the `testdata/` it reads first,
//! `--root`'s or else the current directory's, is a symbolic link; when it
//! can't find the corpus root or the workspace root, or the corpus root has
//! no `testdata/`; when a registry under the workspace can't be read, or the
//! registries that record the corpus root record different update variables;
//! when reading the corpus root's `testdata/` fails, or `testdata/`, or
//! anything strip reaches under it, is a symbolic link; when a corpus's
//! directory has an entry that is no archive, or a temp file a write left;
//! and when no archive that strip strips has a section `--test` or
//! `--perturbation` selects, counting the sections of a case a gap marks,
//! which it leaves. It exits 1 too when it left an archive or a file in
//! place for a problem, a failed write or removal included. It exits 2 for
//! a usage error: a flag given twice, an unknown flag, a flag without its
//! value, a value its type refuses, an argument, an empty `--root`, or an
//! empty or ill-formed `--test` or `--perturbation`.
//!
//! strip's `--root` names the corpus root, relative to the current directory,
//! or by an absolute path. Without `--root`, the corpus root is the one the
//! registry of the package in the current directory records, or, at the
//! workspace root with no registry there, the workspace root. A directory
//! `cargo test --workspace` skips is no package's, and has no registry.
//! Anywhere else with no registry, strip asks for `--root`, and so it does
//! for a registry's corpus root that lies inside a workspace nested in the
//! package's. Before
//! it reads anything, strip fails when the `testdata/` it reads first is a
//! symbolic link: `--root`'s, or else the current directory's. Its line that
//! says to run strip again then gives `--root` where it was given, naming the
//! same directory, and, inside a workspace, away from its root, with no
//! `--root`, says to name the root with `--root` if the current directory
//! then has no registry. Strip reads any other package's `testdata/` through
//! a link in its place, the current directory's under `--root` included, and
//! removes a registry there that records the corpus root, and the package's
//! findings file, through the link.
//!
//! # view
//!
//! view reads its flags, `--root`, `--base`, `--rev` and `--json`, and
//! refuses an argument, a usage error. It writes no page yet: it fails,
//! saying so.
//!
//! # Exit codes
//!
//! Each command exits 0 on success, 1 for a failure and 2 for a usage
//! error; asked for its help, it writes it on stdout and exits 0. A write
//! to stdout or stderr that finds the pipe's reader gone ends `hypercase`
//! by SIGPIPE, whatever the command, as it ends Go's, so that `hypercase
//! report ... | head` stops quietly once head has exited.

mod cobra;
mod stdio;
mod strip;
mod url;

use std::io::Write;

use hypercase::internal::report::{self, DEFAULT_MAX_BYTES, MarkdownOptions, Options};
use jenny::fs::OsError;
use jenny::quote::quote;

use crate::cobra::{Cmd, Command, Executed, Flag, Kind, Parsed, Refusal, Root, Tree};
use crate::stdio::Stream;

fn main() {
    // Go reads os.Args[1:]; an argument that isn't UTF-8 is read lossily.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let code = run(".", None, &args, &mut Stream::Stdout, &mut Stream::Stderr);
    std::process::exit(code);
}

/// What a command runs with: the directory it runs in, git's environment,
/// or this process's where it is `None`, and where it writes.
pub(crate) struct Context<'a> {
    pub(crate) dir: &'a str,
    pub(crate) env: Option<&'a [String]>,
    pub(crate) stdout: &'a mut dyn Write,
    pub(crate) stderr: &'a mut dyn Write,
}

/// Runs a command, named by its path, with its flags and arguments. Go: a
/// command's RunE.
pub(crate) type Runner = fn(&mut Context<'_>, &str, &Parsed) -> Result<(), Failure>;

/// Why a command failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The command line is a usage error.
    Refused(Refusal),
    /// The command failed for the cause given. Go: ran.
    Ran(String),
    /// The command failed, and has written everything about it. Go:
    /// silent.
    Silent,
}

/// The root command.
const ROOT: Root = Root {
    use_line: "hypercase <command>",
    short: "Report and view what changed in a corpus root, and strip its update-written sections",
};

/// The report's formats, which `--format` names.
const FORMAT_HTML: &str = "html";
const FORMAT_TEXT: &str = "text";
const FORMAT_MARKDOWN: &str = "markdown";

/// The report command. Go: reportCommand.
const REPORT: Command<Runner> = Command {
    use_line: "report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>",
    short: "Report what changed in a corpus root from one git revision to another",
    flags: &[
        Flag {
            name: "root",
            usage: "the corpus root, at `dir` relative to the current directory",
            kind: Kind::String(""),
        },
        Flag {
            name: "format",
            usage: "write the report in `format`: html, the page; text, the problems, the changed findings and the ranked changes as plain text; or markdown, for a comment on a pull or merge request",
            kind: Kind::String(FORMAT_HTML),
        },
        Flag {
            name: "view-url",
            usage: "with --format markdown, write the report's head alone, which links to `url`, a page of hypercase view of the same change",
            kind: Kind::String(""),
        },
        Flag {
            name: "max-bytes",
            usage: "with --format markdown and no --view-url, stop the report's details past `n` bytes",
            kind: Kind::Int(DEFAULT_MAX_BYTES),
        },
    ],
    args: report_args,
    run: run_report,
};

/// The view command. Go: viewCommand.
const VIEW: Command<Runner> = Command {
    use_line: "view [--root dir] [--base rev] [--rev rev] [--json]",
    short: "Write a page of what changed in a corpus root, or of one revision of it",
    flags: &[
        Flag {
            name: "root",
            usage: "the corpus root, at `dir` relative to the current directory",
            kind: Kind::String(""),
        },
        Flag {
            name: "base",
            usage: "show what changed since revision `rev`; without --base, the page shows one revision as it is",
            kind: Kind::String(""),
        },
        Flag {
            name: "rev",
            usage: "compare --base with revision `rev`, or show it, instead of the working tree",
            kind: Kind::String(""),
        },
        Flag {
            name: "json",
            usage: "write the page's model as JSON instead of the page",
            kind: Kind::Bool,
        },
    ],
    args: view_args,
    run: run_view,
};

/// The tree of commands, each run in the directory and with the
/// environment its [`Context`] gives. Go: newCommands.
pub(crate) fn commands() -> Tree<Runner> {
    Tree::new(ROOT, &[REPORT, strip::STRIP, VIEW], help_args)
}

/// Runs the command in `dir`, with git's environment `env`, or this
/// process's when `env` is `None`, and returns its exit code: 2 for a usage
/// error, 1 for a failure. With no command, it writes the usage on stderr,
/// and exits 2.
fn run(
    dir: &str,
    env: Option<&[String]>,
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    let tree = commands();
    // cobra hands a flag given before the command's name to the command.
    // The root takes no flag but help, so such a flag is refused as the
    // root's.
    let root = match tree.parse_flags(Cmd::ROOT, args) {
        Ok(p) => p,
        Err(r) => return exit(&tree, Cmd::ROOT, Failure::Refused(r), stderr),
    };
    // A word that names no command is refused here, as Go's run refuses it
    // before cobra executes the line. A line that reaches the root without
    // asking for help, as one that is empty or starts with --, names no
    // command, where cobra would write the root's help and succeed.
    let (cmd, _, found) = tree.find(args);
    if let Err(r) = found {
        return exit(&tree, cmd, Failure::Refused(r), stderr);
    }
    if cmd == Cmd::ROOT && !root.bool("help") {
        // Go's Fprint drops the writer's error, as this does.
        let _ = write!(stderr, "{}", tree.usage(Cmd::ROOT));
        return 2;
    }
    match tree.execute(args) {
        Executed::Help(cmd) => {
            let _ = write!(stdout, "{}", tree.help(cmd));
            0
        }
        Executed::Refused(cmd, r) => exit(&tree, cmd, Failure::Refused(r), stderr),
        Executed::Run(cmd, runner, parsed) => {
            let ran = {
                let mut ctx = Context {
                    dir,
                    env,
                    stdout,
                    stderr: &mut *stderr,
                };
                runner(&mut ctx, &tree.path(cmd), &parsed)
            };
            match ran {
                Ok(()) => 0,
                Err(failure) => exit(&tree, cmd, failure, stderr),
            }
        }
    }
}

/// Writes `failure`, what running `cmd` came to, on stderr, and returns the
/// exit code. A usage error exits 2: one a command's own check finds, with
/// the command's use line, or one cobra finds, an unknown flag, a flag
/// without its value or a flag's value its type refuses, with its usage.
/// Any other failure exits 1. Go: exit.
fn exit(tree: &Tree<Runner>, cmd: Cmd, failure: Failure, stderr: &mut dyn Write) -> i32 {
    // Go's Fprintf drops the writer's error, as these do.
    match failure {
        Failure::Refused(Refusal::Usage(msg)) => {
            let _ = write!(stderr, "{msg}\nusage: {}\n", tree.use_line(cmd));
            2
        }
        Failure::Refused(Refusal::Error(msg)) => {
            let _ = write!(stderr, "{}: {msg}\n{}", tree.path(cmd), tree.usage(cmd));
            2
        }
        Failure::Silent => 1,
        Failure::Ran(msg) => {
            let _ = writeln!(stderr, "{}: {msg}", tree.path(cmd));
            1
        }
    }
}

/// A usage error of the command `path`, said by it. Go: usagef.
pub(crate) fn usagef(path: &str, msg: &str) -> Failure {
    Failure::Refused(Refusal::Usage(format!("{path}: {msg}")))
}

/// Checks the help command's topic: the name of a command, and nothing
/// after it. cobra's help command takes a topic that names no command as
/// success; this refuses it, as a command line that names no command is
/// refused. Go: the Args newCommands gives the help command.
fn help_args(tree: &Tree<Runner>, _: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    let (cmd, rest, found) = tree.find(&parsed.args);
    found?;
    match rest.first() {
        Some(word) => Err(Refusal::Error(format!(
            "a topic is a command's name alone, and {} follows {}",
            quote(word),
            quote(&tree.path(cmd))
        ))),
        None => Ok(()),
    }
}

/// Checks report's command line, its flags' values first, then its number
/// of revisions. Go: reportCommand.args.
fn report_args(tree: &Tree<Runner>, cmd: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    let path = tree.path(cmd);
    let format = parsed.string("format");
    let (max_bytes, view_url) = (parsed.int("max-bytes"), parsed.string("view-url"));
    let usage = |msg: String| Err(Refusal::Usage(format!("{path}: {msg}")));
    if ![FORMAT_HTML, FORMAT_TEXT, FORMAT_MARKDOWN].contains(&format.as_str()) {
        return usage(format!(
            "--format is html, text or markdown, not {}.",
            quote(&format)
        ));
    }
    if format != FORMAT_MARKDOWN && (parsed.changed("view-url") || parsed.changed("max-bytes")) {
        return usage(
            "--view-url and --max-bytes shape the Markdown report, and are given only with --format markdown.".to_owned(),
        );
    }
    if parsed.changed("view-url") && parsed.changed("max-bytes") {
        return usage(
            "--view-url leaves the details out of the Markdown report, and --max-bytes caps them, so the two are not given together.".to_owned(),
        );
    }
    if max_bytes <= 0 {
        return usage(format!(
            "--max-bytes is a number of bytes above 0, not {max_bytes}."
        ));
    }
    if parsed.changed("view-url") && !url::absolute(&view_url) {
        return usage(format!(
            "--view-url {} is not an absolute http or https URL.",
            quote(&view_url)
        ));
    }
    if parsed.args.len() != 2 {
        return Err(Refusal::Usage(format!(
            "{path} takes two revisions, and was given {}.",
            parsed.args.len()
        )));
    }
    Ok(())
}

/// Runs `hypercase report`. Go: reportCommand.run.
fn run_report(ctx: &mut Context<'_>, _: &str, parsed: &Parsed) -> Result<(), Failure> {
    let format = parsed.string("format");
    let opts = Options {
        dir: ctx.dir.to_owned(),
        env: ctx.env.map(<[String]>::to_vec),
        root: parsed.string("root"),
        a: parsed.args[0].clone(),
        b: parsed.args[1].clone(),
    };
    let r = report::build(&opts).map_err(|err| Failure::Ran(err.to_string()))?;
    let written = match format.as_str() {
        FORMAT_TEXT => r.write_text(ctx.stdout),
        FORMAT_MARKDOWN => r.write_markdown(
            ctx.stdout,
            &MarkdownOptions {
                view_url: parsed.string("view-url"),
                max_bytes: parsed.int("max-bytes"),
            },
        ),
        _ => r.write_html(ctx.stdout),
    };
    // Go's error names the file it wrote, as "write /dev/stdout: bad file
    // descriptor"; this one is the errno's text alone. The Markdown
    // report's own error, that its cap is too small, is its text, as Go's
    // is.
    written.map_err(|err| Failure::Ran(format!("writing the report: {}", OsError(err))))
}

/// Checks view's command line: it takes no arguments. Go:
/// viewCommand.args.
fn view_args(tree: &Tree<Runner>, cmd: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    if parsed.args.is_empty() {
        return Ok(());
    }
    Err(Refusal::Usage(format!(
        "{} takes no arguments, and was given {}; name the revision to compare with --base, or the one to show with --rev.",
        tree.path(cmd),
        parsed.args.len()
    )))
}

/// Runs `hypercase view`, which writes no page yet (catch-up part C8). Go:
/// viewCommand.run.
fn run_view(_: &mut Context<'_>, _: &str, _: &Parsed) -> Result<(), Failure> {
    Err(Failure::Ran("the view isn't ported to Rust yet".to_owned()))
}

#[cfg(test)]
mod bounds_test;
#[cfg(test)]
mod findings_test;
#[cfg(test)]
mod fixture_test;
#[cfg(test)]
mod inputs_test;
#[cfg(test)]
mod main_test;
#[cfg(test)]
mod model_test;
#[cfg(test)]
mod page_test;
#[cfg(test)]
mod ranges_test;
#[cfg(test)]
mod ranks_test;
#[cfg(test)]
mod revisions_test;
#[cfg(test)]
mod statements_test;
#[cfg(test)]
mod strip_test;
#[cfg(test)]
mod usage_test;
#[cfg(test)]
mod view_test;
