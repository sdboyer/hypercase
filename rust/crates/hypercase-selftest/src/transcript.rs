// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The transcripts of Go's self-tests, read. Go's hypercase records what
//! each self-test ran and saw as a transcript,
//! `testdata/transcripts/<test>.txt`, which harness_test.go writes and
//! compares at 8359db6. A transcript is a list of steps, each starting with
//! a line of its own:
//!
//! - `$ [VAR=value ...] go test [./<pkg>] [-<flag> ...]  # <registration>`:
//!   a run of the test child in the fixture's package `<pkg>`, the
//!   sandbox's root when there is none, with the named registration. What
//!   follows is the child's output, as harness_test.go's normalize leaves
//!   it, then `[exit <code>]` when the child's exit code isn't 0.
//! - `$ hypercase strip [<arg> ...]` and `$ git <arg> ...`: a run of the
//!   hypercase command or of git, its output, and `[exit <code>]` likewise.
//! - `$ edit <path>  # <why>` and `$ rm <path>  # <why>`: a person's edit
//!   of a file of the sandbox, and its removal.
//! - `$ cat <path>`: a file of the sandbox, whose text follows.
//! - `# <note>`: a note, whose lines after the first follow.
//!
//! The text that follows a step runs to the next line that starts with
//! `$ ` or `# `. A child's output is `go test -v`'s without its `=== RUN`
//! lines, its timings or the source locations of its messages:
//!
//! - the messages, in the order the tests gave them, whichever tests gave
//!   them, each a line indented by four spaces and the rest of its lines by
//!   eight;
//! - the tree of the tests' results, each `--- PASS: <name>`, `--- FAIL:
//!   <name>` or `--- SKIP: <name>`, indented by four spaces a level, each
//!   test before those it ran;
//! - `PASS` or `FAIL`;
//! - or, for a run that panicked, `panic: <value>` and `[stack]`, in place
//!   of the stack.
//!
//! The output of a run whose tests ran at once is by test, as
//! harness_test.go's byTest gives it: each test's messages follow the line
//! `=== NAME  <name>`, the tests in the order of their names, and the tree
//! gives each test's subtests in that order too.
//!
//! [`parse`] reads a transcript into its steps, and a child's output into
//! its [`RunRecords`], which the self-tests compare with the record
//! stream of the Rust run ([`crate::records`]). Go's output doesn't say
//! which test gave a message, unless it is by test, so neither does a
//! run's records.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use hypercase::records::Status;

use crate::records::{Messages, NodeResult, RunRecords};
use crate::rewrite::{self, Rule};

/// A transcript's steps, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transcript {
    pub steps: Vec<Step>,
}

/// One step of a transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// A run of the test child, and what it left.
    Run(GoRun),
    /// A run of the hypercase command or of git: its command line less
    /// `$ `, its output, and its exit code.
    Command {
        line: String,
        output: String,
        exit: i32,
    },
    /// A person's edit of the file at `path`, a slash path from the
    /// sandbox's root, and why.
    Edit { path: String, why: String },
    /// A person's removal of the file at `path`, and why.
    Remove { path: String, why: String },
    /// The file at `path`, and its text.
    Cat { path: String, text: String },
    /// A note, less its `# `: its first line and those that follow it.
    Note { text: String },
}

/// A run of the test child, as its transcript gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoRun {
    /// The variables the run sets, each `VAR=value`, in order.
    pub env: Vec<String>,
    /// The fixture's package the child runs in, a slash path from the
    /// sandbox's root, or `None` for the sandbox's root.
    pub pkg: Option<String>,
    /// The flags after the package, each as written, such as
    /// `-run=TestCorpus/script/a/`.
    pub args: Vec<String>,
    /// The registration the child registers.
    pub registration: String,
    /// The name of the test the results' paths are below, TestCorpus,
    /// when the run has results.
    pub root: Option<String>,
    /// What the run did: its messages, its results by their paths below
    /// [`GoRun::root`], and its refusal, a panic's value.
    pub records: RunRecords,
    /// The status of the run's `PASS` or `FAIL` line, if it has one.
    pub trailer: Option<Status>,
    /// The child's exit code.
    pub exit: i32,
}

/// What keeps a transcript from being read: the line, from 1, and what is
/// wrong there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub msg: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}

impl std::error::Error for ParseError {}

fn error<T>(line: usize, msg: impl Into<String>) -> Result<T, ParseError> {
    Err(ParseError {
        line,
        msg: msg.into(),
    })
}

/// Reads Go's transcript at `path`, a slash path under the Go tree, whose
/// text is `raw`: it applies the rewrite table `rules` to the text, as to
/// every file of Go's the self-tests read, adding each rule's matches to
/// `fired`, and parses what they leave.
pub fn read(
    path: &str,
    raw: &str,
    rules: &[Rule],
    fired: &mut [usize],
) -> Result<Transcript, ParseError> {
    parse(&rewrite::apply(rules, path, raw, fired))
}

/// Parses a transcript.
pub fn parse(text: &str) -> Result<Transcript, ParseError> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    match lines.pop() {
        Some("") => {}
        _ => return error(lines.len() + 1, "the transcript ends without a newline"),
    }
    let mut steps = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let head = lines[i];
        if !starts_step(head) {
            return error(i + 1, format!("{head:?} starts no step"));
        }
        let mut end = i + 1;
        while end < lines.len() && !starts_step(lines[end]) {
            end += 1;
        }
        steps.push(step(i + 1, head, &lines[i + 1..end])?);
        i = end;
    }
    Ok(Transcript { steps })
}

fn starts_step(line: &str) -> bool {
    line.starts_with("$ ") || line.starts_with("# ")
}

/// Parses the step whose first line, `head`, is line `at`, and whose text
/// is `body`.
fn step(at: usize, head: &str, body: &[&str]) -> Result<Step, ParseError> {
    if let Some(note) = head.strip_prefix("# ") {
        let mut text = note.to_string();
        for l in body {
            text.push('\n');
            text.push_str(l);
        }
        return Ok(Step::Note { text });
    }
    let line = &head[2..];
    let bare = |s: Step| {
        if body.is_empty() {
            Ok(s)
        } else {
            error(
                at + 1,
                format!("{:?} follows a step that has no text", body[0]),
            )
        }
    };
    if let Some(rest) = line.strip_prefix("edit ") {
        let (path, why) = commented(at, rest)?;
        return bare(Step::Edit { path, why });
    }
    if let Some(rest) = line.strip_prefix("rm ") {
        let (path, why) = commented(at, rest)?;
        return bare(Step::Remove { path, why });
    }
    if let Some(path) = line.strip_prefix("cat ") {
        let text = body.iter().map(|l| format!("{l}\n")).collect();
        return Ok(Step::Cat {
            path: path.to_string(),
            text,
        });
    }
    if line.starts_with("hypercase ") || line.starts_with("git ") {
        let (body, exit) = exit_line(at, body)?;
        return Ok(Step::Command {
            line: line.to_string(),
            output: body.iter().map(|l| format!("{l}\n")).collect(),
            exit,
        });
    }
    run(at, line, body).map(Step::Run)
}

/// Splits `<path>  # <why>`.
fn commented(at: usize, rest: &str) -> Result<(String, String), ParseError> {
    match rest.split_once("  # ") {
        Some((path, why)) => Ok((path.to_string(), why.to_string())),
        None => error(at, format!("{rest:?} gives no reason, after \"  # \"")),
    }
}

/// Splits the `[exit <code>]` line off a step's output, if it ends with
/// one: the output before it, and the code, 0 when there is none.
fn exit_line<'a>(at: usize, body: &'a [&'a str]) -> Result<(&'a [&'a str], i32), ParseError> {
    if let Some((last, rest)) = body.split_last()
        && let Some(code) = last
            .strip_prefix("[exit ")
            .and_then(|s| s.strip_suffix(']'))
    {
        return match code.parse::<i32>() {
            Ok(n) if n != 0 => Ok((rest, n)),
            _ => error(at + body.len(), format!("{last:?} is no exit code")),
        };
    }
    Ok((body, 0))
}

/// What starts the line that names the test whose messages follow, in the
/// output of a run by test.
const NAME_LINE: &str = "=== NAME  ";

/// Parses a run of the test child, whose command line, less `$ `, is
/// `line`, at line `at`, and whose output is `body`.
fn run(at: usize, line: &str, body: &[&str]) -> Result<GoRun, ParseError> {
    let Some((cmd, registration)) = line.rsplit_once("  # ") else {
        return error(at, format!("{line:?} is no command a transcript runs"));
    };
    let mut words = cmd.split(' ').peekable();
    let mut env = Vec::new();
    while let Some(w) = words.next_if(|w| w.contains('=') && !w.starts_with('-')) {
        env.push(w.to_string());
    }
    if (words.next(), words.next()) != (Some("go"), Some("test")) {
        return error(at, format!("{line:?} is no command a transcript runs"));
    }
    let pkg = words
        .next_if(|w| w.starts_with("./"))
        .map(|w| w[2..].to_string());
    let mut args = Vec::new();
    for w in words {
        if !w.starts_with('-') {
            return error(at, format!("{w:?}, in {line:?}, is no flag"));
        }
        args.push(w.to_string());
    }

    let (body, exit) = exit_line(at, body)?;
    let mut i = 0;
    let line_at = |i: usize| at + 1 + i;
    let mut records = RunRecords::default();
    // The messages, each a line indented by four spaces, and the rest of
    // its lines by eight; in a run by test, each test's after its name's
    // line, which names a test of the tree.
    let mut in_order: Vec<String> = Vec::new();
    // Each test's line, by its index in the body, its name and its
    // messages.
    let mut by_test: Vec<(usize, String, Vec<String>)> = Vec::new();
    while i < body.len() && (body[i].starts_with(' ') || body[i].starts_with(NAME_LINE)) {
        let l = body[i];
        if let Some(name) = l.strip_prefix(NAME_LINE) {
            if !in_order.is_empty() {
                return error(
                    line_at(i),
                    format!("{l:?} names a test after messages of none"),
                );
            }
            if let Some((_, _, ms)) = by_test.last()
                && ms.is_empty()
            {
                return error(line_at(i), format!("{l:?} follows a test with no messages"));
            }
            if by_test.iter().any(|(_, n, _)| n == name) {
                return error(line_at(i), format!("{l:?} names a test a second time"));
            }
            by_test.push((i, name.to_string(), Vec::new()));
            i += 1;
            continue;
        }
        let messages = match by_test.last_mut() {
            Some((_, _, ms)) => ms,
            None => &mut in_order,
        };
        if let Some(rest) = l.strip_prefix("        ") {
            let Some(m) = messages.last_mut() else {
                return error(
                    line_at(i),
                    format!("{l:?} goes on a message, and none comes before it"),
                );
            };
            m.push('\n');
            m.push_str(rest);
        } else if let Some(rest) = l.strip_prefix("    ") {
            messages.push(rest.to_string());
        } else {
            return error(
                line_at(i),
                format!("{l:?} is indented by fewer than four spaces"),
            );
        }
        i += 1;
    }
    if let Some((n, _, ms)) = by_test.last()
        && ms.is_empty()
    {
        return error(
            line_at(*n),
            format!("{:?} names a test with no messages", body[*n]),
        );
    }
    // The tree: each test's name, by its depth, and the path of each.
    let mut paths: HashMap<String, Vec<String>> = HashMap::new();
    let mut root = None;
    let mut open: Vec<(String, Vec<String>)> = Vec::new();
    while let Some((depth, status, name)) = body.get(i).and_then(|l| result_line(l)) {
        let l = body[i];
        if depth == 0 {
            if root.is_some() {
                return error(line_at(i), format!("{l:?} is a second test at the top"));
            }
            root = Some(name.to_string());
            paths.insert(name.to_string(), Vec::new());
            open.push((name.to_string(), Vec::new()));
            records.results.push(NodeResult {
                path: Vec::new(),
                status,
            });
            i += 1;
            continue;
        }
        if root.is_none() || depth > open.len() {
            return error(line_at(i), format!("{l:?} is below no test"));
        }
        open.truncate(depth);
        let (parent, ppath) = &open[depth - 1];
        let Some(seg) = name
            .strip_prefix(parent.as_str())
            .and_then(|r| r.strip_prefix('/'))
            .filter(|s| !s.is_empty())
        else {
            return error(line_at(i), format!("{l:?} is no subtest of {parent}"));
        };
        let mut path = ppath.clone();
        path.push(seg.to_string());
        paths.insert(name.to_string(), path.clone());
        open.push((name.to_string(), path.clone()));
        records.results.push(NodeResult { path, status });
        i += 1;
    }
    if by_test.is_empty() {
        records.messages = Messages::InOrder(in_order);
    } else {
        let mut tests = BTreeMap::new();
        for (n, name, ms) in by_test {
            let Some(path) = paths.get(&name) else {
                return error(line_at(n), format!("{name} is no test of the run's tree"));
            };
            tests.insert(path.clone(), ms);
        }
        records.messages = Messages::ByTest(tests);
        records.results.sort_by(|a, b| a.path.cmp(&b.path));
    }
    let mut trailer = None;
    match body.get(i).copied() {
        Some("PASS") => trailer = Some(Status::Pass),
        Some("FAIL") => trailer = Some(Status::Fail),
        _ => {}
    }
    if trailer.is_some() {
        i += 1;
    }
    if let Some(value) = body.get(i).and_then(|l| l.strip_prefix("panic: ")) {
        if body.get(i + 1) != Some(&"[stack]") {
            return error(line_at(i + 1), "a panic's value is followed by no [stack]");
        }
        records.refusal = Some(value.to_string());
        i += 2;
    }
    if let Some(l) = body.get(i) {
        return error(
            line_at(i),
            format!("{l:?} is no line of a run's output, there"),
        );
    }

    // What the go command and testing print agree.
    let root_status = records.results.first().map(|r| r.status);
    let want_exit = match (trailer, &records.refusal) {
        (Some(_), Some(_)) => return error(at, "the run both ends and panics"),
        (None, Some(_)) => 2,
        (Some(Status::Pass), None) => 0,
        (Some(_), None) => 1,
        (None, None) => {
            return error(
                at,
                "the run's output ends with neither PASS, FAIL nor a panic",
            );
        }
    };
    if trailer.is_some() && trailer != root_status {
        return error(
            at,
            format!("the run ends with {trailer:?}, and its top test's status is {root_status:?}"),
        );
    }
    if exit != want_exit {
        return error(
            at,
            format!("the run exits {exit}, and its output says it exits {want_exit}"),
        );
    }
    Ok(GoRun {
        env,
        pkg,
        args,
        registration: registration.to_string(),
        root,
        records,
        trailer,
        exit,
    })
}

/// Parses a line of the tree of results: its depth, its status and the
/// test's name.
fn result_line(l: &str) -> Option<(usize, Status, &str)> {
    let rest = l.trim_start_matches(' ');
    let indent = l.len() - rest.len();
    if !indent.is_multiple_of(4) {
        return None;
    }
    let (status, name) = if let Some(n) = rest.strip_prefix("--- PASS: ") {
        (Status::Pass, n)
    } else if let Some(n) = rest.strip_prefix("--- FAIL: ") {
        (Status::Fail, n)
    } else {
        (Status::Skip, rest.strip_prefix("--- SKIP: ")?)
    };
    (!name.is_empty()).then_some((indent / 4, status, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_of(t: &Transcript, i: usize) -> &GoRun {
        match &t.steps[i] {
            Step::Run(r) => r,
            s => panic!("step {i} is {s:?}"),
        }
    }

    fn res(p: &[&str], status: Status) -> NodeResult {
        NodeResult {
            path: p.iter().map(|s| s.to_string()).collect(),
            status,
        }
    }

    /// TestAppliesToNoInput.txt's first runs: messages before the tree, a
    /// skip's among them, and a filtered run.
    #[test]
    fn messages_come_before_the_tree() {
        let t = parse(concat!(
            "$ go test  # probe\n",
            "    script/a: echo's probe says the input isn't for it: no formulas\n",
            "    the suite echo applies to no input: its probe says no to every input of script.\n",
            "        A suite that applies to no input checks nothing. Add an input it applies to, or fix the probe.\n",
            "--- FAIL: TestCorpus\n",
            "    --- PASS: TestCorpus/script\n",
            "        --- PASS: TestCorpus/script/a\n",
            "            --- SKIP: TestCorpus/script/a/echo\n",
            "FAIL\n",
            "[exit 1]\n",
            "$ FIXTURE_UPDATE_GOLDEN=1 go test -run=TestCorpus/script/a/  # probe\n",
            "--- PASS: TestCorpus\n",
            "PASS\n",
        ))
        .unwrap();
        let r = run_of(&t, 0);
        assert_eq!(
            r.records,
            RunRecords {
                messages: Messages::InOrder(vec![
                    "script/a: echo's probe says the input isn't for it: no formulas".to_string(),
                    "the suite echo applies to no input: its probe says no to every input of script.\nA suite that applies to no input checks nothing. Add an input it applies to, or fix the probe.".to_string(),
                ]),
                results: vec![
                    res(&[], Status::Fail),
                    res(&["script"], Status::Pass),
                    res(&["script", "a"], Status::Pass),
                    res(&["script", "a", "echo"], Status::Skip),
                ],
                refusal: None,
            }
        );
        assert_eq!(
            (
                r.root.as_deref(),
                r.trailer,
                r.exit,
                r.registration.as_str()
            ),
            (Some("TestCorpus"), Some(Status::Fail), 1, "probe")
        );
        let r = run_of(&t, 1);
        assert_eq!(r.env, ["FIXTURE_UPDATE_GOLDEN=1"]);
        assert_eq!(r.args, ["-run=TestCorpus/script/a/"]);
        assert_eq!((r.pkg.as_deref(), r.exit), (None, 0));
        assert_eq!(r.records.results, [res(&[], Status::Pass)]);
    }

    /// A variant's subtest is one level, though its name holds a slash,
    /// and its hypercases are below it; a level up ends the levels below.
    #[test]
    fn variants_nest() {
        let t = parse(concat!(
            "$ go test ./b  # variants\n",
            "--- FAIL: TestCorpus\n",
            "    --- FAIL: TestCorpus/script\n",
            "        --- FAIL: TestCorpus/script/twice\n",
            "            --- FAIL: TestCorpus/script/twice/echo\n",
            "            --- FAIL: TestCorpus/script/twice/variant/cycle\n",
            "                --- FAIL: TestCorpus/script/twice/variant/cycle/echo\n",
            "            --- PASS: TestCorpus/script/twice/perturbation/louder\n",
            "    --- FAIL: TestCorpus/checks\n",
            "        --- FAIL: TestCorpus/checks/coverage\n",
            "FAIL\n",
            "[exit 1]\n",
        ))
        .unwrap();
        let r = run_of(&t, 0);
        assert_eq!(r.pkg.as_deref(), Some("b"));
        use Status::*;
        assert_eq!(
            r.records.results,
            [
                res(&[], Fail),
                res(&["script"], Fail),
                res(&["script", "twice"], Fail),
                res(&["script", "twice", "echo"], Fail),
                res(&["script", "twice", "variant/cycle"], Fail),
                res(&["script", "twice", "variant/cycle", "echo"], Fail),
                res(&["script", "twice", "perturbation/louder"], Pass),
                res(&["checks"], Fail),
                res(&["checks", "coverage"], Fail),
            ]
        );
    }

    /// A message's lines after its first are indented by eight spaces, its
    /// own indentation kept, an empty line among them, and a message may
    /// end with a space.
    #[test]
    fn messages_span_lines() {
        let t = parse(concat!(
            "$ go test  # variants\n",
            "    script/twice/variant/cycle: The do/ tree errs, as on a cycle.\n",
            "        echo returned an error, but the input states no flaw echo rejects:\n",
            "          A1 -> B1 -> A1: cycle\n",
            "        \n",
            "        Fix the code.\n",
            "    script/blank: \n",
            "    \n",
            "    stack of the panic: [stack]\n",
            "--- FAIL: TestCorpus\n",
            "FAIL\n",
            "[exit 1]\n",
        ))
        .unwrap();
        assert_eq!(
            run_of(&t, 0).records.messages.all(),
            [
                "script/twice/variant/cycle: The do/ tree errs, as on a cycle.\necho returned an error, but the input states no flaw echo rejects:\n  A1 -> B1 -> A1: cycle\n\nFix the code.",
                "script/blank: ",
                "",
                "stack of the panic: [stack]",
            ]
        );
    }

    /// TestConcurrentInputsMeet.txt's form: in a run by test, each test's
    /// messages are under its name's line, the names are the tree's, a
    /// variant's among them, and the results are in the order of their
    /// paths.
    #[test]
    fn messages_by_test() {
        let t = parse(concat!(
            "$ go test -parallel=2  # concurrent\n",
            "=== NAME  TestCorpus\n",
            "    planned\n",
            "=== NAME  TestCorpus/script/a/echo\n",
            "    script/a: a fails.\n",
            "        echo failed:\n",
            "    a's second\n",
            "=== NAME  TestCorpus/script/b/variant/cycle/echo\n",
            "    script/b/variant/cycle: b's variant.\n",
            "--- FAIL: TestCorpus\n",
            "    --- FAIL: TestCorpus/script\n",
            "        --- FAIL: TestCorpus/script/a\n",
            "            --- FAIL: TestCorpus/script/a/echo\n",
            "        --- PASS: TestCorpus/script/b\n",
            "            --- PASS: TestCorpus/script/b/echo\n",
            "            --- PASS: TestCorpus/script/b/variant/cycle\n",
            "                --- PASS: TestCorpus/script/b/variant/cycle/echo\n",
            "FAIL\n",
            "[exit 1]\n",
        ))
        .unwrap();
        let r = run_of(&t, 0);
        let p = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            r.records.messages,
            Messages::ByTest(BTreeMap::from([
                (p(&[]), p(&["planned"])),
                (
                    p(&["script", "a", "echo"]),
                    p(&["script/a: a fails.\necho failed:", "a's second"])
                ),
                (
                    p(&["script", "b", "variant/cycle", "echo"]),
                    p(&["script/b/variant/cycle: b's variant."])
                ),
            ]))
        );
        use Status::*;
        assert_eq!(
            r.records.results,
            [
                res(&[], Fail),
                res(&["script"], Fail),
                res(&["script", "a"], Fail),
                res(&["script", "a", "echo"], Fail),
                res(&["script", "b"], Pass),
                res(&["script", "b", "echo"], Pass),
                res(&["script", "b", "variant/cycle"], Pass),
                res(&["script", "b", "variant/cycle", "echo"], Pass),
            ]
        );
        assert_eq!(r.args, ["-parallel=2"]);
    }

    /// A refusal at registration panics before any test runs; one once a
    /// test started panics after its tree.
    #[test]
    fn refusals_are_panics() {
        let t = parse(concat!(
            "$ go test -run=^$  # two-names\n",
            "panic: hypercase: two tests are named echo: the suite echo, over hypercase_test.Script, and the suite echo, over hypercase_test.Script. Test names are unique; rename one.\n",
            "[stack]\n",
            "[exit 2]\n",
            "$ go test  # late\n",
            "--- FAIL: TestCorpus\n",
            "panic: hypercase: Register was called after a test started. [recovered, repanicked]\n",
            "[stack]\n",
            "[exit 2]\n",
        ))
        .unwrap();
        let r = run_of(&t, 0);
        assert_eq!(r.args, ["-run=^$"]);
        assert_eq!(
            r.records,
            RunRecords {
                messages: Messages::InOrder(vec![]),
                results: vec![],
                refusal: Some("hypercase: two tests are named echo: the suite echo, over hypercase_test.Script, and the suite echo, over hypercase_test.Script. Test names are unique; rename one.".to_string()),
            }
        );
        assert_eq!((r.root.as_deref(), r.trailer, r.exit), (None, None, 2));
        let r = run_of(&t, 1);
        assert_eq!(r.records.results, [res(&[], Status::Fail)]);
        assert_eq!(
            r.records.refusal.as_deref(),
            Some("hypercase: Register was called after a test started. [recovered, repanicked]")
        );
    }

    /// A transcript's other steps: edits, removals, files, notes with
    /// lines of their own, and runs of the hypercase command and of git.
    #[test]
    fn other_steps() {
        let t = parse(concat!(
            "$ edit testdata/script/twice.txtar  # move cycle's flaws to the base\n",
            "$ rm testdata/script/both.txtar  # \n",
            "$ cat testdata/checks/coverage.txt\n",
            "script twice\n",
            "  indented\n",
            "$ cat testdata/empty.txt\n",
            "# snapshot.Create fails:\n",
            "creating $SANDBOX/corp/testdata/script/six.txtar: the disk is full.\n",
            "\n",
            "# the update's diff:\n",
            "- a\n",
            "$ hypercase strip -root .\n",
            "hypercase strip: testdata/ holds no symbolic links: testdata/export is one. Nothing was removed.\n",
            "[exit 1]\n",
            "$ hypercase strip\n",
            "$ git add -A\n",
            "$ git diff HEAD~1 HEAD -- testdata/checks\n",
            "+polarity cells/twice: P\n",
        ))
        .unwrap();
        assert_eq!(
            t.steps,
            [
                Step::Edit {
                    path: "testdata/script/twice.txtar".into(),
                    why: "move cycle's flaws to the base".into(),
                },
                Step::Remove {
                    path: "testdata/script/both.txtar".into(),
                    why: "".into(),
                },
                Step::Cat {
                    path: "testdata/checks/coverage.txt".into(),
                    text: "script twice\n  indented\n".into(),
                },
                Step::Cat {
                    path: "testdata/empty.txt".into(),
                    text: "".into(),
                },
                Step::Note {
                    text: "snapshot.Create fails:\ncreating $SANDBOX/corp/testdata/script/six.txtar: the disk is full.\n".into(),
                },
                Step::Note {
                    text: "the update's diff:\n- a".into(),
                },
                Step::Command {
                    line: "hypercase strip -root .".into(),
                    output: "hypercase strip: testdata/ holds no symbolic links: testdata/export is one. Nothing was removed.\n".into(),
                    exit: 1,
                },
                Step::Command {
                    line: "hypercase strip".into(),
                    output: "".into(),
                    exit: 0,
                },
                Step::Command {
                    line: "git add -A".into(),
                    output: "".into(),
                    exit: 0,
                },
                Step::Command {
                    line: "git diff HEAD~1 HEAD -- testdata/checks".into(),
                    output: "+polarity cells/twice: P\n".into(),
                    exit: 0,
                },
            ]
        );
    }

    #[test]
    fn what_is_no_transcript_is_an_error() {
        let cases = [
            (
                "$ go test  # x\nPASS",
                "line 2: the transcript ends without a newline",
            ),
            ("PASS\n", "line 1: \"PASS\" starts no step"),
            (
                "$ make  # x\n",
                "line 1: \"make  # x\" is no command a transcript runs",
            ),
            (
                "$ go test\nPASS\n",
                "line 1: \"go test\" is no command a transcript runs",
            ),
            (
                "$ go test ./b x  # r\nPASS\n",
                "line 1: \"x\", in \"go test ./b x  # r\", is no flag",
            ),
            (
                "$ edit a.txt\n",
                "line 1: \"a.txt\" gives no reason, after \"  # \"",
            ),
            (
                "$ rm a.txt  # gone\nb\n",
                "line 2: \"b\" follows a step that has no text",
            ),
            (
                "$ go test  # r\n        more\nPASS\n",
                "line 2: \"        more\" goes on a message, and none comes before it",
            ),
            (
                "$ go test  # r\n  two\nPASS\n",
                "line 2: \"  two\" is indented by fewer than four spaces",
            ),
            (
                "$ go test  # r\n--- PASS: T\n--- PASS: U\nPASS\n",
                "line 3: \"--- PASS: U\" is a second test at the top",
            ),
            (
                "$ go test  # r\n--- PASS: T\n",
                "line 1: the run's output ends with neither PASS, FAIL nor a panic",
            ),
            (
                "$ go test  # r\n--- PASS: T\n        --- PASS: T/a/b\nPASS\n",
                "line 3: \"        --- PASS: T/a/b\" is below no test",
            ),
            (
                "$ go test  # r\n--- PASS: T\n    --- PASS: U/a\nPASS\n",
                "line 3: \"    --- PASS: U/a\" is no subtest of T",
            ),
            (
                "$ go test  # r\n--- PASS: T\nPASS\n    late\n",
                "line 4: \"    late\" is no line of a run's output, there",
            ),
            (
                "$ go test  # r\npanic: x\n[exit 2]\n",
                "line 3: a panic's value is followed by no [stack]",
            ),
            (
                "$ go test  # r\n--- FAIL: T\nFAIL\n",
                "line 1: the run exits 0, and its output says it exits 1",
            ),
            (
                "$ go test  # r\n--- FAIL: T\nPASS\n",
                "line 1: the run ends with Some(Pass), and its top test's status is Some(Fail)",
            ),
            (
                "$ go test  # r\nPASS\npanic: x\n[stack]\n[exit 2]\n",
                "line 1: the run both ends and panics",
            ),
            (
                "$ go test  # r\nPASS\n[exit 0]\n",
                "line 3: \"[exit 0]\" is no exit code",
            ),
            (
                "$ go test  # r\n    a\n=== NAME  T\n    b\n--- PASS: T\nPASS\n",
                "line 3: \"=== NAME  T\" names a test after messages of none",
            ),
            (
                "$ go test  # r\n=== NAME  T\n=== NAME  T/a\n    b\n--- PASS: T\n    --- PASS: T/a\nPASS\n",
                "line 3: \"=== NAME  T/a\" follows a test with no messages",
            ),
            (
                "$ go test  # r\n=== NAME  T\n--- PASS: T\nPASS\n",
                "line 2: \"=== NAME  T\" names a test with no messages",
            ),
            (
                "$ go test  # r\n=== NAME  T\n    a\n=== NAME  T\n    b\n--- PASS: T\nPASS\n",
                "line 4: \"=== NAME  T\" names a test a second time",
            ),
            (
                "$ go test  # r\n=== NAME  T/b\n    a\n--- PASS: T\n    --- PASS: T/a\nPASS\n",
                "line 2: T/b is no test of the run's tree",
            ),
            (
                "$ go test  # r\n=== NAME  T\n        a\n--- PASS: T\nPASS\n",
                "line 3: \"        a\" goes on a message, and none comes before it",
            ),
        ];
        for (text, want) in cases {
            assert_eq!(
                parse(text).map_err(|e| e.to_string()),
                Err(want.to_string()),
                "{text:?}"
            );
        }
    }

    #[test]
    fn read_rewrites_before_it_parses() {
        let rules = [Rule {
            scope: "testdata/transcripts/",
            from: "$ go test  # late\n--- FAIL: TestCorpus\npanic: hypercase: late\n[stack]\n[exit 2]\n",
            to: "",
            why: "a test's",
            fires: 1,
        }];
        let mut fired = [0];
        let t = read(
            "testdata/transcripts/TestX.txt",
            "$ go test  # late\n--- FAIL: TestCorpus\npanic: hypercase: late\n[stack]\n[exit 2]\n$ edit a  # b\n",
            &rules,
            &mut fired,
        )
        .unwrap();
        assert_eq!(fired, [1]);
        assert_eq!(
            t.steps,
            [Step::Edit {
                path: "a".into(),
                why: "b".into()
            }]
        );
    }
}
