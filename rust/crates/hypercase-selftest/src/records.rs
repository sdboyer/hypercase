// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The records of one run, as the self-tests compare them: what Go's run
//! did, read from its transcript ([`crate::transcript`]), and what the Rust
//! run did, read from its record stream ([`hypercase::records`]).
//!
//! Most of Go's transcripts don't say which test gave a message, so a
//! run's records are its messages in the order the run gave them, its
//! results in the order of Go's tree of results, each test before those
//! below it, and its refusal. The transcript of a run whose tests ran at
//! once gives each test's messages under its name, and its tree in the
//! order of the tests' names, so the records of such a run are each test's
//! messages, its results by their paths, and its refusal.
//! [`RunRecords::from_stream`] and [`RunRecords::from_stream_by_test`] read
//! a record stream into them as Go's transcript would show the same run,
//! and [`compare`] says how two runs' records differ.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use hypercase::records::{Record, Status};

/// What one run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunRecords {
    /// The run's messages.
    pub messages: Messages,
    /// The results of the nodes the run reached: for messages in order,
    /// each before those below it, and those below it in the order they
    /// ran; for messages by test, in the order of their paths.
    pub results: Vec<NodeResult>,
    /// The value the run panicked with, for a run hypercase refused.
    pub refusal: Option<String>,
}

/// A run's messages, each as the transcript shows it, less its
/// indentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Messages {
    /// In the order the run gave them, whichever tests gave them.
    InOrder(Vec<String>),
    /// Each test's, by the test's path, in the order it gave them: the
    /// messages of a run whose tests ran at once. A test that gave none
    /// has no entry.
    ByTest(BTreeMap<Vec<String>, Vec<String>>),
}

impl Default for Messages {
    fn default() -> Messages {
        Messages::InOrder(Vec::new())
    }
}

impl Messages {
    /// Every message: in order, or test by test, in the order of the tests'
    /// paths.
    pub fn all(&self) -> Vec<&str> {
        match self {
            Messages::InOrder(ms) => ms.iter().map(String::as_str).collect(),
            Messages::ByTest(by) => by.values().flatten().map(String::as_str).collect(),
        }
    }
}

/// A node's result: its path, from the run's root, and its status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeResult {
    pub path: Vec<String>,
    pub status: Status,
}

/// The line that harness_test.go's normalize puts in place of a message's
/// stack of a panic, and of the lines below it.
const STACK_START: &str = "stack of the panic:";

impl RunRecords {
    /// The records of the Rust run whose record stream is `records`, as
    /// Go's transcript would show the run:
    ///
    /// - A message is as Go's testing prints it: one that holds a newline
    ///   and ends with one loses that newline, as testing's decorate drops
    ///   its last line when it is empty.
    /// - A message's line that is `stack of the panic:`, its indentation
    ///   aside, becomes `stack of the panic: [stack]`, and the lines after
    ///   it that Go's output would indent by more are dropped, as
    ///   harness_test.go's normalize drops the stack. Go indents a
    ///   message's first line by four spaces and the rest by eight, so a
    ///   message that starts with the line drops the rest of its lines.
    /// - The results are in the order of Go's tree: the stream gives a
    ///   node's result once the node is over, after those below it, and
    ///   the tree gives it before them.
    ///
    /// A stream that gives one node two results, or holds two refusals, is
    /// an error.
    pub fn from_stream(records: &[Record]) -> Result<RunRecords, String> {
        let mut out = RunRecords::default();
        let mut messages = Vec::new();
        let mut skip: Option<usize> = None;
        // The index of the first record about each node or one below it,
        // which orders the tree: a node's records are all between its
        // first and its result.
        let mut first: HashMap<&[String], usize> = HashMap::new();
        let mut results: Vec<(&[String], Status)> = Vec::new();
        let mut seen = HashSet::new();
        for (i, r) in records.iter().enumerate() {
            match r {
                Record::Message { path, text } => {
                    note_first(&mut first, path, i);
                    shown(text, &mut skip, &mut messages);
                }
                Record::Result { path, status } => {
                    note_first(&mut first, path, i);
                    if !seen.insert(path) {
                        return Err(format!("the stream gives {path:?} two results"));
                    }
                    results.push((path.as_slice(), *status));
                }
                Record::Refusal { text } => {
                    if out.refusal.is_some() {
                        return Err(format!("the stream holds a second refusal, {text:?}"));
                    }
                    out.refusal = Some(text.clone());
                }
            }
        }
        results.sort_by_key(|(path, _)| (first[path], path.len()));
        out.messages = Messages::InOrder(messages);
        out.results = results
            .into_iter()
            .map(|(path, status)| NodeResult {
                path: path.to_vec(),
                status,
            })
            .collect();
        Ok(out)
    }

    /// The records of the Rust run whose record stream is `records`, as
    /// the transcript of a Go run whose tests ran at once would show the
    /// run: each test's messages, each as [`RunRecords::from_stream`] shows
    /// it, a stack's lines dropped to the end of the test's messages at
    /// most, and the results in the order of their paths.
    pub fn from_stream_by_test(records: &[Record]) -> Result<RunRecords, String> {
        let mut out = RunRecords::from_stream(records)?;
        let mut by: BTreeMap<Vec<String>, (Option<usize>, Vec<String>)> = BTreeMap::new();
        for r in records {
            if let Record::Message { path, text } = r {
                let (skip, messages) = by.entry(path.clone()).or_default();
                shown(text, skip, messages);
            }
        }
        out.messages = Messages::ByTest(by.into_iter().map(|(p, (_, ms))| (p, ms)).collect());
        out.results.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }
}

/// Notes that the record at `i` is about the node at `path`, and so about
/// each node above it.
fn note_first<'a>(first: &mut HashMap<&'a [String], usize>, path: &'a [String], i: usize) {
    for n in 0..=path.len() {
        first.entry(&path[..n]).or_insert(i);
    }
}

/// Adds the message `text` to `messages` as Go's transcript shows it, as
/// [`RunRecords::from_stream`] describes. In Go's output a line indented
/// by four to seven spaces starts a message, and one indented by eight or
/// more goes on the message before it. `skip` is the indentation past
/// which normalize drops lines, after a stack's line, which may reach into
/// the messages after this one.
fn shown(text: &str, skip: &mut Option<usize>, messages: &mut Vec<String>) {
    let text = text.strip_suffix('\n').unwrap_or(text);
    for (n, line) in text.split('\n').enumerate() {
        let own = line.len() - line.trim_start_matches(' ').len();
        let indent = if n == 0 { 4 } else { 8 } + own;
        if let Some(s) = *skip {
            if indent > s {
                continue;
            }
            *skip = None;
        }
        let words = if line.trim() == STACK_START {
            *skip = Some(indent);
            format!("{STACK_START} [stack]")
        } else {
            line[own..].to_string()
        };
        // Go's output takes four spaces off a line that starts a message,
        // and eight off one that goes on the message before it.
        match messages.last_mut() {
            Some(m) if indent >= 8 => {
                m.push('\n');
                m.push_str(&" ".repeat(indent - 8));
                m.push_str(&words);
            }
            _ => messages.push(format!("{}{words}", " ".repeat(indent.min(8) - 4))),
        }
    }
}

/// How the records `got` differ from `want`, each difference a paragraph:
/// the first message, of the first test whose messages differ where they
/// are by test, the first result and the refusal that differ. None means
/// they are the same.
pub fn compare(want: &RunRecords, got: &RunRecords) -> Vec<String> {
    let mut diffs = Vec::new();
    let show = |m: &String| format!("{m:?}");
    match (&want.messages, &got.messages) {
        (Messages::InOrder(w), Messages::InOrder(g)) => {
            diffs.extend(first_difference("message", w, g, show));
        }
        (Messages::ByTest(w), Messages::ByTest(g)) => {
            let none = Vec::new();
            let tests: BTreeSet<&Vec<String>> = w.keys().chain(g.keys()).collect();
            diffs.extend(tests.into_iter().find_map(|t| {
                first_difference(
                    &format!("the test {t:?}'s message"),
                    w.get(t).unwrap_or(&none),
                    g.get(t).unwrap_or(&none),
                    show,
                )
            }));
        }
        (Messages::InOrder(_), Messages::ByTest(_)) => {
            diffs.push("the messages: want them in order, got them by test".to_string());
        }
        (Messages::ByTest(_), Messages::InOrder(_)) => {
            diffs.push("the messages: want them by test, got them in order".to_string());
        }
    }
    if let Some(d) = first_difference("result", &want.results, &got.results, |r| {
        format!("{} {:?}", r.status.as_str(), r.path)
    }) {
        diffs.push(d);
    }
    if want.refusal != got.refusal {
        diffs.push(format!(
            "the refusals differ:\n  want {:?}\n  got  {:?}",
            want.refusal, got.refusal
        ));
    }
    diffs
}

/// Where two lists first differ, if they do: the index, both items, and
/// the lists' lengths.
fn first_difference<T: PartialEq>(
    what: &str,
    want: &[T],
    got: &[T],
    show: impl Fn(&T) -> String,
) -> Option<String> {
    let i = (0..want.len().max(got.len())).find(|&i| want.get(i) != got.get(i))?;
    let at = |l: &[T]| l.get(i).map_or_else(|| "none".to_string(), &show);
    Some(format!(
        "{what} {} of {} wanted, {} got, differs:\n  want {}\n  got  {}",
        i + 1,
        want.len(),
        got.len(),
        at(want),
        at(got)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::{self, Step};

    fn path(p: &str) -> Vec<String> {
        if p.is_empty() {
            return Vec::new();
        }
        p.split(' ').map(str::to_string).collect()
    }

    fn msg(p: &str, text: &str) -> Record {
        Record::Message {
            path: path(p),
            text: text.to_string(),
        }
    }

    fn res(p: &str, status: Status) -> Record {
        Record::Result {
            path: path(p),
            status,
        }
    }

    fn messages(texts: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        let mut skip = None;
        for t in texts {
            shown(t, &mut skip, &mut out);
        }
        out
    }

    /// The stream gives a node's result after those below it; the tree,
    /// before them.
    #[test]
    fn results_come_in_the_tree_order() {
        use Status::*;
        let got = RunRecords::from_stream(&[
            msg("", "planned"),
            res("script a echo", Skip),
            res("script a", Pass),
            msg("script b", "b's work"),
            res("script b variant/cycle echo", Fail),
            res("script b variant/cycle", Fail),
            res("script b", Fail),
            res("script", Fail),
            res("checks coverage", Pass),
            res("checks", Pass),
            msg("", "what ran"),
            res("", Fail),
        ])
        .unwrap();
        let order: Vec<(Vec<String>, Status)> = got
            .results
            .into_iter()
            .map(|r| (r.path, r.status))
            .collect();
        assert_eq!(
            order,
            [
                (path(""), Fail),
                (path("script"), Fail),
                (path("script a"), Pass),
                (path("script a echo"), Skip),
                (path("script b"), Fail),
                (path("script b variant/cycle"), Fail),
                (path("script b variant/cycle echo"), Fail),
                (path("checks"), Pass),
                (path("checks coverage"), Pass),
            ]
        );
        assert_eq!(
            got.messages,
            Messages::InOrder(vec!["planned".into(), "b's work".into(), "what ran".into()])
        );
    }

    #[test]
    fn a_stream_gives_each_node_one_result_and_one_refusal() {
        let two = [res("a", Status::Pass), res("a", Status::Fail)];
        assert_eq!(
            RunRecords::from_stream(&two),
            Err("the stream gives [\"a\"] two results".to_string())
        );
        let refusal = |t: &str| Record::Refusal {
            text: t.to_string(),
        };
        assert_eq!(
            RunRecords::from_stream(&[refusal("hypercase: a"), refusal("hypercase: b")]),
            Err("the stream holds a second refusal, \"hypercase: b\"".to_string())
        );
        assert_eq!(
            RunRecords::from_stream(&[msg("", "x"), refusal("hypercase: a")]).unwrap(),
            RunRecords {
                messages: Messages::InOrder(vec!["x".to_string()]),
                results: vec![],
                refusal: Some("hypercase: a".to_string()),
            }
        );
    }

    /// A message loses its last newline, as Go's testing drops an empty
    /// last line.
    #[test]
    fn a_message_is_as_go_prints_it() {
        assert_eq!(
            messages(&["one\n", "two\nlines\n", "three\n\n", "\n", "", "four"]),
            ["one", "two\nlines", "three\n", "", "", "four"]
        );
    }

    /// A stack's lines are dropped, as normalize drops them: those below
    /// the line, by Go's indentation, to the first that isn't.
    #[test]
    fn a_stack_is_dropped() {
        assert_eq!(
            messages(&[
                "script/a: echo panicked: boom",
                "stack of the panic:\ngoroutine 1\n  main.go:3\n",
                "after",
            ]),
            [
                "script/a: echo panicked: boom",
                "stack of the panic: [stack]",
                "after"
            ]
        );
        // A stack's line within a message keeps its own indentation, and
        // drops only the lines indented by more.
        assert_eq!(
            messages(&["head\n  stack of the panic:\n    frame\n  tail"]),
            ["head\n  stack of the panic: [stack]\n  tail"]
        );
        // The dropping goes on into the messages after, while Go would
        // indent their lines by more; a line it leaves after a dropped
        // first one goes on the message before, as it would read in Go's
        // output.
        assert_eq!(
            messages(&["stack of the panic:", "  deep\n frame", "kept"]),
            ["stack of the panic: [stack]", "kept"]
        );
        assert_eq!(
            messages(&["head\nstack of the panic:", "     x\ny"]),
            ["head\nstack of the panic: [stack]\ny"]
        );
        // A message's first line indented by four spaces or more reads in
        // Go's output as a line of the message before.
        assert_eq!(messages(&["a", "      b"]), ["a\n  b"]);
    }

    #[test]
    fn compare_says_what_differs() {
        let want = RunRecords {
            messages: Messages::InOrder(vec!["a".into(), "b".into()]),
            results: vec![NodeResult {
                path: vec![],
                status: Status::Pass,
            }],
            refusal: None,
        };
        assert_eq!(compare(&want, &want), Vec::<String>::new());
        let got = RunRecords {
            messages: Messages::InOrder(vec!["a".into()]),
            results: vec![NodeResult {
                path: vec![],
                status: Status::Fail,
            }],
            refusal: Some("hypercase: x".into()),
        };
        assert_eq!(
            compare(&want, &got),
            [
                "message 2 of 2 wanted, 1 got, differs:\n  want \"b\"\n  got  none",
                "result 1 of 1 wanted, 1 got, differs:\n  want pass []\n  got  fail []",
                "the refusals differ:\n  want None\n  got  Some(\"hypercase: x\")",
            ]
        );
    }

    /// Read by test, each test's messages are its own, in the order it gave
    /// them, a stack's lines dropped within the test's alone, and the
    /// results are in the order of their paths.
    #[test]
    fn by_test_each_test_has_its_messages() {
        use Status::*;
        let got = RunRecords::from_stream_by_test(&[
            msg("", "planned"),
            msg("script b echo", "b's first"),
            msg("script a echo", "stack of the panic:"),
            msg("script b echo", "      b's second"),
            msg("script a echo", "  a's frame"),
            msg("script a echo", "a's own"),
            res("script b echo", Pass),
            res("script a echo", Fail),
            res("script b", Pass),
            res("script a", Fail),
            res("script", Fail),
            msg("", "what ran"),
            res("", Fail),
        ])
        .unwrap();
        let by = |p: &str, ms: &[&str]| (path(p), ms.iter().map(|m| m.to_string()).collect());
        assert_eq!(
            got.messages,
            Messages::ByTest(BTreeMap::from([
                by("", &["planned", "what ran"]),
                by("script a echo", &["stack of the panic: [stack]", "a's own"]),
                by("script b echo", &["b's first\n  b's second"]),
            ]))
        );
        let order: Vec<Vec<String>> = got.results.into_iter().map(|r| r.path).collect();
        assert_eq!(
            order,
            [
                path(""),
                path("script"),
                path("script a"),
                path("script a echo"),
                path("script b"),
                path("script b echo"),
            ]
        );
    }

    #[test]
    fn compare_by_test_says_which_test_differs() {
        let by = |entries: &[(&str, &[&str])]| RunRecords {
            messages: Messages::ByTest(
                entries
                    .iter()
                    .map(|(p, ms)| (path(p), ms.iter().map(|m| m.to_string()).collect()))
                    .collect(),
            ),
            results: vec![],
            refusal: None,
        };
        let want = by(&[("", &["a"]), ("script a echo", &["b", "c"])]);
        assert_eq!(compare(&want, &want), Vec::<String>::new());
        assert_eq!(
            compare(&want, &by(&[("", &["a"]), ("script a echo", &["b"])])),
            [
                "the test [\"script\", \"a\", \"echo\"]'s message 2 of 2 wanted, 1 got, differs:\n  want \"c\"\n  got  none"
            ]
        );
        assert_eq!(
            compare(&want, &by(&[("script a echo", &["b", "c"])])),
            ["the test []'s message 1 of 1 wanted, 0 got, differs:\n  want \"a\"\n  got  none"]
        );
        let in_order = RunRecords {
            messages: Messages::InOrder(vec!["a".into()]),
            ..RunRecords::default()
        };
        assert_eq!(
            compare(&want, &in_order),
            ["the messages: want them by test, got them in order"]
        );
        assert_eq!(
            compare(&in_order, &want),
            ["the messages: want them in order, got them by test"]
        );
    }

    /// The records of a Rust run that does what TestPanicIsNeverExpected's
    /// Go run did are the same as the Go run's, as its transcript gives
    /// them.
    #[test]
    fn a_stream_and_a_transcript_agree() {
        let t = transcript::parse(concat!(
            "$ go test  # echo\n",
            "    script/boom: The run panics.\n",
            "        echo: Echoes.\n",
            "        echo panicked: boom\n",
            "        Fix the code. A panic is never an expected error.\n",
            "    stack of the panic: [stack]\n",
            "    script/calm: echo's probe says the input isn't for it: calm\n",
            "    what ran, in order:\n",
            "        echo ran on boom\n",
            "--- FAIL: TestCorpus\n",
            "    --- FAIL: TestCorpus/script\n",
            "        --- FAIL: TestCorpus/script/boom\n",
            "            --- FAIL: TestCorpus/script/boom/echo\n",
            "        --- PASS: TestCorpus/script/calm\n",
            "            --- SKIP: TestCorpus/script/calm/echo\n",
            "FAIL\n",
            "[exit 1]\n",
        ))
        .unwrap();
        let Step::Run(go) = &t.steps[0] else {
            panic!("{:?}", t.steps[0])
        };
        use Status::*;
        let rust = RunRecords::from_stream(&[
            msg(
                "script boom echo",
                "script/boom: The run panics.\necho: Echoes.\necho panicked: boom\nFix the code. A panic is never an expected error.",
            ),
            msg("script boom echo", "stack of the panic:\n   0: std::panicking::begin_panic\n   1: selftest::echo\n"),
            res("script boom echo", Fail),
            res("script boom", Fail),
            msg("script calm echo", "script/calm: echo's probe says the input isn't for it: calm"),
            res("script calm echo", Skip),
            res("script calm", Pass),
            res("script", Fail),
            msg("", "what ran, in order:\necho ran on boom"),
            res("", Fail),
        ])
        .unwrap();
        assert_eq!(compare(&go.records, &rust), Vec::<String>::new());
    }
}
