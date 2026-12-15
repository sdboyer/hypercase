// Ported from github.com/sdboyer/hypercase/cmd/hypercase/main.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! `hypercase`, hypercase's command line.
//!
//! Usage:
//!
//! ```text
//! hypercase report [-root dir] [-text] <a> <b>
//! hypercase strip [-root dir] [-column name] [-perturbation name] [-frozen]
//! ```
//!
//! # report
//!
//! report compares two git revisions of a corpus root, read from the
//! repository's object store, never the working tree. A case exists at a
//! revision when its outcome file does. The report writes one HTML page on
//! stdout, which runs no script and loads nothing: the problems it found
//! and doesn't pick between; the corpus checks whose findings changed; the
//! cases that changed, ranked, with changed outcomes first, then cases that
//! appeared, then cases that disappeared, then files that changed under the
//! same outcome, then inputs files that alone changed, each file with its
//! line diff, what changed in its reverse map and the input lines it comes
//! from; the matrix of each corpus at `<b>`; and the descriptions of what
//! the registries and archives declare, from `<b>`, or from `<a>` for what
//! `<b>` lacks. With `-text` it writes the problems, the changed findings
//! and the ranked changes as plain text instead.
//!
//! It reads registries of each format from the oldest this hypercase reads
//! to its own, and refuses another: an older one giving its format and the
//! oldest this hypercase reads, and a newer one naming the hypercase that
//! reads it.
//!
//! report's `-root` names the corpus root, relative to the current directory
//! and inside the repository; it refuses an absolute path. Without `-root`, the
//! corpus root is the one the registry of the package in the current directory
//! records, at `<b>`, or at `<a>` where `<b>` has no workspace there, or, with
//! no registry there, the workspace root, from any directory of the workspace.
//!
//! # strip
//!
//! strip removes update-written sections from the archives of a corpus root,
//! telling them from hand-written ones by name alone, and leaves every
//! hand-written section's bytes as they were. A person runs it, never an
//! update; the update that follows writes the sections again from the inputs
//! and the code. The archives are the `*.txtar` files directly in the
//! directories directly under the corpus root's `testdata/`. Nothing under
//! `testdata/` that strip reaches, `testdata/` itself included, is a symbolic
//! link: a run reads through one, where strip, the root-package check and the
//! report don't, so strip refuses one. It doesn't reach into a nested workspace
//! or another corpus root. With no flags it strips every archive, and removes
//! the registries that record the corpus root and the findings files in their
//! packages' `testdata/checks/`. It keeps a package's registry while a findings
//! file of the package is left, so that strip run again finds it, and every
//! registry while it leaves a `*.txtar` file as it was, for a problem of form,
//! a failed write or a place that is no archive's, so that strip run again
//! reads the registries as this run did.
//!
//! `-column` limits it to a test's sections, at every level, and
//! `-perturbation` to those under a perturbation's variant,
//! `perturbation/<name>/`; given together, they limit it to the test's
//! sections under that variant. Either leaves the registries and findings
//! files as they are. It leaves a frozen case's sections in place, and
//! lists the case; `-frozen` strips them too. It prints a line for each
//! archive it changed, each frozen case it left and each file it left with
//! a problem, then the update to run. A frozen case's line gives the
//! command that strips it: `-column` with its test, `-perturbation` for a
//! case of a perturbation's variant, and `-frozen`. No flag limits strip to
//! one archive or to a hand-written variant, so that command strips the
//! test's other frozen cases too. A line that says to run strip again
//! gives the command, with `-root` unless strip ran at the workspace root
//! on the workspace-root corpus and the registry there, if there is one,
//! records that corpus. A command quotes the root's path where a shell
//! would read it as other than itself.
//!
//! strip's `-root` names the corpus root, relative to the current directory, or
//! by an absolute path. Without `-root`, the corpus root is the one the
//! registry of the package in the current directory records, or, at the
//! workspace root with no registry there, the workspace root. Anywhere else
//! with no registry, strip asks for `-root`, and so it does for a registry's
//! corpus root that lies inside a workspace nested in the package's. Before it
//! reads anything, strip fails when the `testdata/` it reads first is a
//! symbolic link: `-root`'s, or else the current directory's. Its line that
//! says to run strip again then gives `-root` where it was given, naming the
//! same directory, and, inside a workspace, away from its root, with no
//! `-root`, says to name the root with `-root` if the current directory then
//! holds no registry. Strip reads any other package's `testdata/` through a
//! link in its place, the current directory's under `-root` included, and
//! removes a registry there that records the corpus root, and the package's
//! findings file, through the link.
//!
//! # Exit codes
//!
//! Each command exits 0 on success, 1 for a failure and 2 for a usage
//! error; asked for its usage with `-h`, it prints it and exits 0.
//! `hypercase` given no command, or one it doesn't know, prints the usage
//! and exits 2. A write to stdout or stderr that finds the pipe's reader
//! gone ends `hypercase` by SIGPIPE, whatever the command, as it ends Go's,
//! so that `hypercase report ... | head` stops quietly once head has
//! exited.
//!
//! strip exits 1 having removed nothing when the `testdata/` it reads first,
//! `-root`'s or else the current directory's, is a symbolic link; when it can't
//! find the corpus root or the workspace root, or the corpus root holds no
//! `testdata/`; when a registry under the workspace can't be read, or the
//! registries that record the corpus root record different update variables;
//! when reading the corpus root's `testdata/` fails, or `testdata/`, or
//! anything strip reaches under it, is a symbolic link; and when no archive
//! that strip strips has a section `-column` or `-perturbation` selects,
//! counting a frozen case's sections, which it leaves. It exits 1 too when it
//! left an archive or a file in place for a problem, a failed write or removal
//! included. It exits 2 for a usage error: a flag given twice, an unknown flag,
//! an argument, an empty `-root`, or an empty or ill-formed `-column` or
//! `-perturbation`.

mod flag;
mod stdio;
mod strip;

use std::io::Write;

use hypercase::internal::report::{self, Options};
use jenny::fs::OsError;
use jenny::quote::quote;

use crate::flag::{Flags, Stop};
use crate::stdio::Stream;

// The flags are parsed by the flag module, so that the usage and the usage
// errors read as Go's do.

/// The report command's usage line. Go: reportUsage.
const REPORT_USAGE: &str = "hypercase report [-root dir] [-text] <a> <b>";

/// The strip command's usage line. Go: stripUsage.
const STRIP_USAGE: &str =
    "hypercase strip [-root dir] [-column name] [-perturbation name] [-frozen]";

/// Both commands' usage. Go: the constant usage.
fn usage() -> String {
    format!("usage: {REPORT_USAGE}\n       {STRIP_USAGE}")
}

fn main() {
    // Go reads os.Args[1:]; an argument that isn't UTF-8 is read lossily.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let code = run(".", None, &args, &mut Stream::Stdout, &mut Stream::Stderr);
    std::process::exit(code);
}

/// Runs the command in `dir`, with git's environment `env`, or this
/// process's when `env` is `None`, and returns its exit code: 2 for a usage
/// error, 1 for a failure.
fn run(
    dir: &str,
    env: Option<&[String]>,
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    // Go's Fprintln and Fprintf drop the writer's error, as these do.
    let Some(command) = args.first() else {
        let _ = writeln!(stderr, "{}", usage());
        return 2;
    };
    match command.as_str() {
        "report" => return run_report(dir, env, &args[1..], stdout, stderr),
        "strip" => return strip::run_strip(dir, &args[1..], stdout, stderr),
        _ => {}
    }
    let _ = write!(
        stderr,
        "hypercase: no command {}\n{}\n",
        quote(command),
        usage()
    );
    2
}

/// Runs `hypercase report` with the arguments after the command's name, and
/// returns its exit code. Go: runReport.
fn run_report(
    dir: &str,
    env: Option<&[String]>,
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    // The flag set holds the flags' values until it is done; what it parsed
    // is read out of them once it has gone.
    let mut root = String::new();
    let mut text = false;
    let revs = {
        let mut fs = Flags::new(REPORT_USAGE);
        fs.var(
            &mut root,
            "root",
            "the corpus root, relative to the current directory",
        );
        fs.var(
            &mut text,
            "text",
            "write the ranked changes as plain text instead of the page",
        );
        match fs.parse(args, &mut *stderr) {
            Ok(revs) => revs,
            Err(Stop::Help) => return 0,
            Err(Stop::Invalid(_)) => return 2,
        }
    };
    if revs.len() != 2 {
        let _ = write!(
            stderr,
            "hypercase report takes two revisions, and was given {}.\nusage: {REPORT_USAGE}\n",
            revs.len()
        );
        return 2;
    }
    let opts = Options {
        dir: dir.to_owned(),
        env: env.map(<[String]>::to_vec),
        root,
        a: revs[0].clone(),
        b: revs[1].clone(),
    };
    let r = match report::build(&opts) {
        Ok(r) => r,
        Err(err) => {
            let _ = writeln!(stderr, "hypercase report: {err}");
            return 1;
        }
    };
    let written = if text {
        r.write_text(stdout)
    } else {
        r.write_html(stdout)
    };
    if let Err(err) = written {
        // Go's error names the file it wrote, as "write /dev/stdout: bad file
        // descriptor"; this one is the errno's text alone.
        let _ = writeln!(
            stderr,
            "hypercase report: writing the report: {}",
            OsError(err)
        );
        return 1;
    }
    0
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
