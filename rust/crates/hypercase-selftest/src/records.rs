// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The records of one run, as the self-tests compare them: what Go's run
//! did, read from its transcript ([`crate::transcript`]), and what the Rust
//! run did, read from its record stream ([`hypercase::records`]).
//!
//! Go's transcript doesn't say which test gave a message, so a run's
//! records are its messages in the order the run gave them, its results in
//! the order of Go's tree of results, each test before those below it, and
//! its refusal. [`RunRecords::from_stream`] reads a record stream into
//! them as Go's transcript would show the same run, and [`compare`] says
//! how two runs' records differ.

use std::collections::{HashMap, HashSet};

use hypercase::records::{Record, Status};

/// What one run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunRecords {
    /// The run's messages, in order, each as the transcript shows it, less
    /// its indentation.
    pub messages: Vec<String>,
    /// The results of the nodes the run reached, each before those below
    /// it, and those below it in the order they ran.
    pub results: Vec<NodeResult>,
    /// The value the run panicked with, for a run hypercase refused.
    pub refusal: Option<String>,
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
                    shown(text, &mut skip, &mut out.messages);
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
        out.results = results
            .into_iter()
            .map(|(path, status)| NodeResult {
                path: path.to_vec(),
                status,
            })
            .collect();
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
/// the first message, the first result and the refusal that differ. None
/// means they are the same.
pub fn compare(want: &RunRecords, got: &RunRecords) -> Vec<String> {
    let mut diffs = Vec::new();
    if let Some(d) = first_difference("message", &want.messages, &got.messages, |m| {
        format!("{m:?}")
    }) {
        diffs.push(d);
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
        assert_eq!(got.messages, ["planned", "b's work", "what ran"]);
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
                messages: vec!["x".to_string()],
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
            messages: vec!["a".into(), "b".into()],
            results: vec![NodeResult {
                path: vec![],
                status: Status::Pass,
            }],
            refusal: None,
        };
        assert_eq!(compare(&want, &want), Vec::<String>::new());
        let got = RunRecords {
            messages: vec!["a".into()],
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
