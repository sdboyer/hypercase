// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The record stream: what a run of [`main`](crate::main) did, for a
//! program to read, as hypercase's own self-tests read it. Go's hypercase
//! has none: its self-tests read the output of `go test -v`.
//!
//! When the environment variable [`ENV`], `HYPERCASE_RECORDS`, names a
//! file, the run appends its records to the file, which it creates if need
//! be. Each record is one JSON object on a line of its own, written whole
//! by one write, so a run cut short leaves each record it made.
//!
//! # The nodes of a run
//!
//! A record is about one node of the run, named by its path, a list of
//! segments:
//!
//! - the run itself: `[]`;
//! - a corpus: `[<corpus>]`, by its directory under testdata/;
//! - an archive: `[<corpus>, <archive>]`, by its name less .txtar;
//! - one of an archive's variants: `[<corpus>, <archive>,
//!   "variant/<name>"]` for a hand-written variant, and
//!   `"perturbation/<name>/<lang>"` for a perturbation's, by the language
//!   of the hypercase that made it;
//! - a hypercase: the path of its input, the archive or the variant, then its
//!   test's name;
//! - the corpus checks, `["checks"]`, and each check, `["checks", <name>]`.
//!
//! A hypercase and a check are each a test of the harness, whose name is its
//! path's segments joined with slashes: `script/twice/echo`,
//! `script/twice/variant/cycle/echo`, `checks/coverage`.
//!
//! # The records
//!
//! - `{"record":"message","path":[...],"text":"..."}`: a message about the
//!   node, such as a failure's text, a skip's reason, or what the run logs.
//!   Messages are in the order the run gave them, whichever nodes they are
//!   about.
//! - `{"record":"result","path":[...],"status":"pass"}`: the node's result,
//!   once the node is over, so after those of the nodes below it. The
//!   status is `fail` for a node that failed or below which one failed,
//!   `skip` for one that skipped and didn't fail, and `pass` for any other.
//!   A node the run didn't reach, such as a hypercase the harness's filter
//!   leaves out, has none.
//! - `{"record":"refusal","text":"hypercase: ..."}`: hypercase refused what
//!   the package registered, and the run panics with the text. A refusal
//!   at registration, as [`main`](crate::main) builds the registration
//!   before anything runs, is a process's only record.
//!
//! A listing of the tests, `--list`, runs nothing and records nothing.

use std::fs::{File, OpenOptions};
use std::io::Write;

use serde::{Deserialize, Serialize};

use crate::internal::json::Encoder;

/// The environment variable that names the file a run appends its records
/// to. Unset or empty, the run records nothing.
pub const ENV: &str = "HYPERCASE_RECORDS";

/// One record of a run, its kind in its member `record`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "lowercase", deny_unknown_fields)]
pub enum Record {
    /// A message about a node.
    Message { path: Vec<String>, text: String },
    /// A node's result, once it is over.
    Result { path: Vec<String>, status: Status },
    /// A refusal, with the text the run panics with.
    Refusal { text: String },
}

/// A node's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Skip,
}

impl Status {
    /// The status as a record holds it: `pass`, `fail` or `skip`.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail => "fail",
            Status::Skip => "skip",
        }
    }
}

impl Record {
    /// The record's line, with its newline.
    pub fn encode(&self) -> Vec<u8> {
        let mut enc = Encoder::new();
        enc.set_escape_html(false);
        enc.encode(self).expect("a record holds only strings")
    }
}

/// Parses a record stream: one record a line, each line ending with a
/// newline. A line that isn't a record, as [the module](self) describes
/// them, is an error that names it.
pub fn parse(data: &str) -> Result<Vec<Record>, String> {
    let mut records = Vec::new();
    let mut rest = data;
    let mut n = 0;
    while !rest.is_empty() {
        n += 1;
        let Some((line, next)) = rest.split_once('\n') else {
            return Err(format!("line {n}: the stream ends without a newline"));
        };
        rest = next;
        records.push(parse_line(line).map_err(|e| format!("line {n}: {e}"))?);
    }
    Ok(records)
}

/// The record a line holds, or serde_json's error.
fn parse_line(line: &str) -> Result<Record, String> {
    serde_json::from_str(line).map_err(|e| e.to_string())
}

/// Where a run's records go: the file [`ENV`] names, or nowhere.
pub(crate) struct Stream {
    out: Option<Out>,
}

/// A stream's file, by its path, for the message of an error writing it.
struct Out {
    path: String,
    w: Box<dyn Write>,
}

impl Stream {
    /// The stream [`ENV`] names, opened for appending. It panics when the
    /// file can't be opened.
    pub(crate) fn from_env() -> Stream {
        match std::env::var(ENV) {
            Ok(path) if !path.is_empty() => {
                let w = Box::new(open(&path));
                Stream {
                    out: Some(Out { path, w }),
                }
            }
            _ => Stream::none(),
        }
    }

    /// A stream that records nothing.
    pub(crate) fn none() -> Stream {
        Stream { out: None }
    }

    /// A stream into `w`, named `path` in the message of an error.
    #[cfg(test)]
    pub(crate) fn to(path: &str, w: Box<dyn Write>) -> Stream {
        Stream {
            out: Some(Out {
                path: path.to_string(),
                w,
            }),
        }
    }

    /// Writes one record, whole. It panics when the write fails.
    pub(crate) fn write(&mut self, r: &Record) {
        if let Some(out) = &mut self.out {
            out.w
                .write_all(&r.encode())
                .and_then(|()| out.w.flush())
                .unwrap_or_else(|e| panic!("writing hypercase's records to {}: {e}", out.path));
        }
    }
}

fn open(path: &str) -> File {
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .unwrap_or_else(|e| panic!("opening hypercase's records, {path}: {e}"))
}

/// Records a refusal with the text the run panics with, in the stream
/// [`ENV`] names. A refusal at registration comes before [`main`] opens the
/// stream, so this opens it for the one record.
///
/// [`main`]: crate::main
pub(crate) fn refusal(text: &str) {
    Stream::from_env().write(&Record::Refusal {
        text: text.to_string(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segs(p: &[&str]) -> Vec<String> {
        p.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn records_encode_one_line_each() {
        let rs = [
            Record::Message {
                path: segs(&["script", "twice", "variant/cycle", "echo"]),
                text: "script/twice: <a> & \"b\"\n  c".to_string(),
            },
            Record::Result {
                path: vec![],
                status: Status::Fail,
            },
            Record::Refusal {
                text: "hypercase: two tests are named echo".to_string(),
            },
        ];
        let lines: Vec<String> = rs
            .iter()
            .map(|r| String::from_utf8(r.encode()).unwrap())
            .collect();
        assert_eq!(
            lines,
            [
                "{\"record\":\"message\",\"path\":[\"script\",\"twice\",\"variant/cycle\",\"echo\"],\"text\":\"script/twice: <a> & \\\"b\\\"\\n  c\"}\n",
                "{\"record\":\"result\",\"path\":[],\"status\":\"fail\"}\n",
                "{\"record\":\"refusal\",\"text\":\"hypercase: two tests are named echo\"}\n",
            ]
        );
        assert_eq!(parse(&lines.concat()).unwrap(), rs);
    }

    #[test]
    fn every_status_round_trips() {
        for status in [Status::Pass, Status::Fail, Status::Skip] {
            let r = Record::Result {
                path: segs(&["checks", "coverage"]),
                status,
            };
            let line = String::from_utf8(r.encode()).unwrap();
            assert_eq!(parse(&line).unwrap(), [r]);
        }
    }

    #[test]
    fn what_is_no_record_is_an_error() {
        // The texts after each line's number are serde_json's.
        let cases = [
            ("[]\n", "line 1: missing field `record` at line 1 column 2"),
            (
                "{\"path\":[]}\n",
                "line 1: missing field `record` at line 1 column 11",
            ),
            (
                "{\"record\":3}\n",
                "line 1: invalid type: integer `3`, expected variant identifier at line 1 column 11",
            ),
            (
                "{\"record\":\"note\"}\n",
                "line 1: unknown variant `note`, expected one of `message`, `result`, `refusal` at line 1 column 16",
            ),
            (
                "{\"record\":\"message\",\"text\":\"x\"}\n",
                "line 1: missing field `path`",
            ),
            (
                "{\"record\":\"message\",\"path\":\"a/b\",\"text\":\"x\"}\n",
                "line 1: invalid type: string \"a/b\", expected a sequence",
            ),
            (
                "{\"record\":\"message\",\"path\":[1],\"text\":\"x\"}\n",
                "line 1: invalid type: integer `1`, expected a string",
            ),
            (
                "{\"record\":\"result\",\"path\":[],\"status\":\"ok\"}\n",
                "line 1: unknown variant `ok`, expected one of `pass`, `fail`, `skip`",
            ),
            (
                "{\"record\":\"refusal\",\"text\":\"x\",\"path\":[]}\n",
                "line 1: unknown field `path`, expected `text`",
            ),
            (
                "{\"record\":\"refusal\",\"text\":\"x\"}\n{\"record\":\"refusal\"}\n",
                "line 2: missing field `text`",
            ),
            (
                "{\"record\":\"refusal\",\"text\":\"x\"}",
                "line 1: the stream ends without a newline",
            ),
        ];
        for (data, want) in cases {
            assert_eq!(parse(data), Err(want.to_string()), "{data:?}");
        }
        assert!(parse("{\n").unwrap_err().starts_with("line 1: "));
    }

    #[test]
    fn a_stream_writes_each_record_whole() {
        let buf = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        struct Shared(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.borrow_mut().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut s = Stream::to("mem", Box::new(Shared(buf.clone())));
        let r = Record::Refusal {
            text: "hypercase: x".to_string(),
        };
        s.write(&r);
        s.write(&r);
        let got = String::from_utf8(buf.borrow().clone()).unwrap();
        assert_eq!(parse(&got).unwrap(), [r.clone(), r]);
        Stream::none().write(&Record::Refusal {
            text: String::new(),
        });
    }
}
