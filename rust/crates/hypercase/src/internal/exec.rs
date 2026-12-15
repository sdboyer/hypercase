// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Running git as the Go implementation runs it with os/exec: the program
//! is found in this process's PATH when the command is made, and the errors
//! of finding it, starting it, and its exit read as Go's do.

use std::error::Error as StdError;
use std::fmt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, ExitStatus, Stdio};

use jenny::Error;
use jenny::fs::{PathError, base, is_abs, join};
use jenny::quote::quote;

use super::osfs;

/// A command to run: a program, its arguments, and the directory and
/// environment it runs in.
#[derive(Clone, Debug)]
pub(crate) struct Command {
    /// The name the program was given, which is its argv[0].
    name: String,
    /// The program: the name given, or the path PATH gave for it.
    path: String,
    args: Vec<String>,
    /// The directory it runs in, or "" for this process's.
    pub dir: String,
    /// Its environment, as `key=value` entries, or `None` for this
    /// process's.
    pub env: Option<Vec<String>>,
    /// The error of finding the program, which starting it gives.
    err: Option<Error>,
}

/// A command that runs the program name with args. A name with no slash is
/// looked for in this process's PATH, whatever environment the command is
/// given. Go: `exec.Command`.
pub(crate) fn command(name: &str, args: &[&str]) -> Command {
    let mut cmd = Command {
        name: name.to_owned(),
        path: name.to_owned(),
        args: args.iter().map(|&a| a.to_owned()).collect(),
        dir: String::new(),
        env: None,
        err: None,
    };
    if base(name) == name {
        match look_path(name) {
            Ok(p) => cmd.path = p,
            Err(err) => cmd.err = Some(err),
        }
    }
    cmd
}

impl Command {
    /// Starts the command, with the given stdin, stdout and stderr. Its
    /// errors are the lookup's, a `chdir` [`PathError`] for a directory that
    /// can't be stat'ed, and a `fork/exec` one for a program that can't be
    /// started. Go: `Cmd.Start`.
    pub(crate) fn start(&self, stdin: Stdio, stdout: Stdio, stderr: Stdio) -> Result<Child, Error> {
        if let Some(err) = &self.err {
            return Err(err.clone());
        }
        let mut cmd = std::process::Command::new(&self.path);
        cmd.arg0(&self.name).args(&self.args);
        match &self.env {
            // Go sets PWD to the directory a command runs in, where it
            // gives the command this process's environment.
            None if !self.dir.is_empty() => {
                cmd.env("PWD", osfs::abs(&self.dir)?);
            }
            None => {}
            Some(env) => {
                cmd.env_clear();
                for (k, v) in environment(env)? {
                    cmd.env(k, v);
                }
            }
        }
        if !self.dir.is_empty() {
            if let Err(err) = osfs::stat(&self.dir) {
                return Err(match err.downcast_ref::<PathError>() {
                    Some(pe) => PathError::new("chdir", &pe.path, pe.err.clone()).into(),
                    None => err,
                });
            }
            cmd.current_dir(&self.dir);
        }
        cmd.stdin(stdin).stdout(stdout).stderr(stderr);
        cmd.spawn()
            .map_err(|e| PathError::new("fork/exec", &self.path, jenny::fs::OsError(e)).into())
    }

    /// Runs the command with no stdin, and returns its stdout and stderr,
    /// with the error of starting it or of its exit: an [`ExitError`] for a
    /// command that exits with a failure.
    pub(crate) fn output_and_stderr(&self) -> (Vec<u8>, Vec<u8>, Option<Error>) {
        let child = match self.start(Stdio::null(), Stdio::piped(), Stdio::piped()) {
            Ok(child) => child,
            Err(err) => return (Vec::new(), Vec::new(), Some(err)),
        };
        match child.wait_with_output() {
            Ok(out) => (out.stdout, out.stderr, exit_error(out.status)),
            Err(e) => (Vec::new(), Vec::new(), Some(jenny::fs::OsError(e).into())),
        }
    }
}

/// The variables of the environment env, each `key=value` entry a key and
/// a value, the last of each key kept, in the order of those last entries.
/// An entry with no `=` is left out, as the OS takes variables by key and
/// value; Go passes it as it is. An entry with a NUL is an error.
fn environment(env: &[String]) -> Result<Vec<(&str, &str)>, Error> {
    let mut seen = std::collections::HashSet::new();
    let mut vars = Vec::new();
    for kv in env.iter().rev() {
        if kv.contains('\0') {
            return Err(Error::new("exec: environment variable contains NUL"));
        }
        // A key may start with "=", as some do on Windows.
        let Some(i) = kv
            .char_indices()
            .skip(1)
            .find(|&(_, c)| c == '=')
            .map(|(i, _)| i)
        else {
            continue;
        };
        let (k, v) = (&kv[..i], &kv[i + 1..]);
        if seen.insert(k) {
            vars.push((k, v));
        }
    }
    vars.reverse();
    Ok(vars)
}

/// The error of a command that exited with a failure. It prints as Go
/// prints it: `exit status N`, or `signal: NAME` for a command a signal
/// ended, with ` (core dumped)` after either where the command dumped core.
/// Go: `exec.ExitError`.
#[derive(Clone, Debug)]
pub(crate) struct ExitError(pub ExitStatus);

impl fmt::Display for ExitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(code) = self.0.code() {
            write!(f, "exit status {code}")?;
        } else if let Some(sig) = self.0.signal() {
            match SIGNALS.get(sig as usize).filter(|name| !name.is_empty()) {
                Some(name) => write!(f, "signal: {name}")?,
                None => write!(f, "signal: signal {sig}")?,
            }
        }
        if self.0.core_dumped() {
            f.write_str(" (core dumped)")?;
        }
        Ok(())
    }
}

impl StdError for ExitError {}

impl From<ExitError> for Error {
    fn from(e: ExitError) -> Error {
        Error::typed(e)
    }
}

/// The error of a command that exited with status, if it failed.
pub(crate) fn exit_error(status: ExitStatus) -> Option<Error> {
    (!status.success()).then(|| ExitError(status).into())
}

/// Go's name for each signal, by number, on this system.
const SIGNALS: [&str; 32] = if cfg!(target_os = "macos") {
    MACOS_SIGNALS
} else {
    LINUX_SIGNALS
};

/// Go's name for each signal, by number, on macOS.
const MACOS_SIGNALS: [&str; 32] = [
    "",
    "hangup",
    "interrupt",
    "quit",
    "illegal instruction",
    "trace/BPT trap",
    "abort trap",
    "EMT trap",
    "floating point exception",
    "killed",
    "bus error",
    "segmentation fault",
    "bad system call",
    "broken pipe",
    "alarm clock",
    "terminated",
    "urgent I/O condition",
    "suspended (signal)",
    "suspended",
    "continued",
    "child exited",
    "stopped (tty input)",
    "stopped (tty output)",
    "I/O possible",
    "cputime limit exceeded",
    "filesize limit exceeded",
    "virtual timer expired",
    "profiling timer expired",
    "window size changes",
    "information request",
    "user defined signal 1",
    "user defined signal 2",
];

/// Go's name for each signal, by number, on Linux.
const LINUX_SIGNALS: [&str; 32] = [
    "",
    "hangup",
    "interrupt",
    "quit",
    "illegal instruction",
    "trace/breakpoint trap",
    "aborted",
    "bus error",
    "floating point exception",
    "killed",
    "user defined signal 1",
    "segmentation fault",
    "user defined signal 2",
    "broken pipe",
    "alarm clock",
    "terminated",
    "stack fault",
    "child exited",
    "continued",
    "stopped (signal)",
    "stopped",
    "stopped (tty input)",
    "stopped (tty output)",
    "urgent I/O condition",
    "CPU time limit exceeded",
    "file size limit exceeded",
    "virtual timer expired",
    "profiling timer expired",
    "window changed",
    "I/O possible",
    "power failure",
    "bad system call",
];

/// The error of a name that no directory of PATH holds a program of.
fn not_found(file: &str) -> Error {
    Error::new(format!(
        "exec: {}: executable file not found in $PATH",
        quote(file)
    ))
}

/// Why file is not a program this process can run, if it isn't: its stat
/// fails, it is a directory, or no one may execute it. Go asks the OS
/// whether this process may; this reads the permission bits, so a file
/// that only another user may execute is found here, and fails to start.
fn executable(file: &str) -> Result<(), Error> {
    let mode = osfs::stat(file)?.mode();
    if mode.is_dir() {
        return Err(jenny::fs::OsError(std::io::Error::from_raw_os_error(21)).into()); // EISDIR
    }
    if mode.0 & 0o111 == 0 {
        return Err(Error::new("permission denied"));
    }
    Ok(())
}

/// The path of the program named file: file itself, where it holds a
/// slash, and otherwise the first program of that name in a directory of
/// this process's PATH, an empty element of which is the current
/// directory. A program found by a relative path in PATH is an error, as
/// Go makes it. Go: `exec.LookPath`.
pub(crate) fn look_path(file: &str) -> Result<String, Error> {
    if matches!(file, "" | "." | "..") {
        return Err(not_found(file));
    }
    if file.contains('/') {
        return executable(file)
            .map(|()| file.to_owned())
            .map_err(|err| Error::wrap(format!("exec: {}: {err}", quote(file)), err));
    }
    let path = osfs::getenv("PATH");
    if path.is_empty() {
        return Err(not_found(file));
    }
    for dir in path.split(':') {
        let dir = if dir.is_empty() { "." } else { dir };
        let p = join(&[dir, file]);
        if executable(&p).is_ok() {
            if !is_abs(&p) {
                return Err(Error::new(format!(
                    "exec: {}: cannot run executable found relative to current directory",
                    quote(file)
                )));
            }
            return Ok(p);
        }
    }
    Err(not_found(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each want is what Go's os/exec gives.
    #[test]
    fn errors() {
        let text = |r: Result<String, Error>| r.map_err(|e| e.to_string());
        assert_eq!(
            text(look_path("hypercase-no-such-program")),
            Err(
                "exec: \"hypercase-no-such-program\": executable file not found in $PATH"
                    .to_owned()
            )
        );
        assert_eq!(
            text(look_path("/hypercase/no/such")),
            Err(
                "exec: \"/hypercase/no/such\": stat /hypercase/no/such: no such file or directory"
                    .to_owned()
            )
        );
        assert_eq!(
            text(look_path("/")),
            Err("exec: \"/\": is a directory".to_owned())
        );
        assert_eq!(text(look_path("/bin/sh")), Ok("/bin/sh".to_owned()));
        assert!(is_abs(&look_path("sh").unwrap()));

        let mut cmd = command("sh", &["-c", "exit 3"]);
        assert_eq!(
            cmd.output_and_stderr().2.map(|e| e.to_string()).as_deref(),
            Some("exit status 3")
        );
        cmd = command("sh", &["-c", "kill -9 $$"]);
        let err = cmd.output_and_stderr().2.unwrap();
        assert_eq!(err.to_string(), "signal: killed");
        assert!(err.find::<ExitError>().is_some());
        cmd = command("sh", &["-c", "echo $X; echo e >&2"]);
        cmd.env = Some(vec!["X=1".to_owned(), "Y".to_owned(), "X=2".to_owned()]);
        let (out, errs, err) = cmd.output_and_stderr();
        assert_eq!(
            (out.as_slice(), errs.as_slice(), err.is_none()),
            (&b"2\n"[..], &b"e\n"[..], true)
        );
        cmd.dir = "/hypercase/no/such".to_owned();
        assert_eq!(
            cmd.output_and_stderr().2.map(|e| e.to_string()).as_deref(),
            Some("chdir /hypercase/no/such: no such file or directory")
        );
        let cmd = command("hypercase-no-such-program", &[]);
        assert_eq!(
            cmd.output_and_stderr().2.map(|e| e.to_string()).as_deref(),
            Some("exec: \"hypercase-no-such-program\": executable file not found in $PATH")
        );
    }
}
