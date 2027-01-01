// Ported from github.com/sdboyer/hypercase/cmd/hypercase/find.go (1b132d7c).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::io::{self, Write};

use hypercase::archive::parse_test_id;
use hypercase::internal::json::Encoder;
use hypercase::internal::report::{self, ViewOptions};
use hypercase::internal::view::{Found, Query, Segment};
use jenny::fs::OsError;
use jenny::quote::quote;

use crate::cobra::{Cmd, Command, Flag, Kind, Parsed, Refusal, Tree};
use crate::{Context, Failure, Runner};

/// The find command. Go: findCommand.
pub(crate) const FIND: Command<Runner> = Command {
    use_line: "find [--root dir] [--code code]... [--issue ref]... [--test name/lang]... [--json] [word...]",
    short: "List the gaps and inputs of a corpus root that match codes, issues, tests or words",
    flags: &[
        Flag {
            name: "root",
            usage: "the corpus root, at `dir` relative to the current directory",
            kind: Kind::Once,
        },
        Flag {
            name: "code",
            usage: "find what has a hypercase whose outcome records `code` among its codes; given again, either code",
            kind: Kind::StringArray,
        },
        Flag {
            name: "issue",
            usage: "find the gaps whose text, and the inputs whose description, name the issue `ref`, by a link's text or URL, or in so many words; given again, either issue",
            kind: Kind::StringArray,
        },
        Flag {
            name: "test",
            usage: "find what has a hypercase of the test `name/lang`, by its name and the language of the hypercase that ran it; given again, either test",
            kind: Kind::StringArray,
        },
        Flag {
            name: "json",
            usage: "write what it finds as JSON instead of text",
            kind: Kind::OnceBool,
        },
    ],
    args: find_args,
    run: run_find,
};

/// Checks find's command line, as [`query`] reads it. Go:
/// findCommand.args.
fn find_args(tree: &Tree<Runner>, cmd: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    query(&tree.path(cmd), parsed).map(|_| ())
}

/// What find's command line asks for, read from its flags' values, then
/// its words, or the usage error of the command `path` that refuses it.
/// Go: findCommand.args, and the query findCommand.run makes.
fn query(path: &str, parsed: &Parsed) -> Result<Query, Refusal> {
    let usage = |msg: String| Refusal::Usage(format!("{path}: {msg}"));
    if parsed.changed("root") && parsed.string("root").is_empty() {
        return Err(usage(
            "--root names the corpus root, and was given an empty name.".to_owned(),
        ));
    }
    for (name, what) in [
        ("code", "an error code"),
        ("issue", "an issue"),
        ("test", "a test"),
    ] {
        for v in parsed.strings(name) {
            if v.trim().is_empty() {
                return Err(usage(format!(
                    "--{name} names {what}, and was given an empty name, or only white space."
                )));
            }
            if v.trim() != v {
                return Err(usage(format!(
                    "--{name} names {what}, and was given {}, with white space around it.",
                    quote(v)
                )));
            }
        }
    }
    let mut tests = Vec::new();
    for v in parsed.strings("test") {
        let id = parse_test_id(v).map_err(|err| usage(format!("--test {err}.")))?;
        tests.push(id.to_string());
    }
    if parsed.args.iter().any(|w| w.trim().is_empty()) {
        return Err(usage(
            "a word to find is empty, or only white space.".to_owned(),
        ));
    }
    // find's flags end at its first word, so a flag given after it would
    // be a word, and find would look for it instead.
    if !parsed.after_dash
        && let Some(w) = parsed.args.iter().find(|w| w.starts_with('-'))
    {
        return Err(usage(format!(
            "find reads flags only before its first word, and {}, after it, starts with a dash. Give flags before the words, and words that start with a dash after --, as in hypercase find -- -3.",
            quote(w)
        )));
    }
    let q = Query {
        codes: parsed.strings("code").to_vec(),
        issues: parsed.strings("issue").to_vec(),
        tests,
        words: parsed.args.clone(),
    };
    if q.codes.is_empty() && q.issues.is_empty() && q.tests.is_empty() && q.words.is_empty() {
        return Err(usage(
            "find needs something to find: a --code, an --issue, a --test or a word.".to_owned(),
        ));
    }
    Ok(q)
}

/// Runs `hypercase find`. Go: findCommand.run.
fn run_find(ctx: &mut Context<'_>, path: &str, parsed: &Parsed) -> Result<(), Failure> {
    let q = query(path, parsed).map_err(Failure::Refused)?;
    let opts = ViewOptions {
        dir: ctx.dir.to_owned(),
        env: ctx.env.map(<[String]>::to_vec),
        root: parsed.string("root"),
        rev: String::new(),
        base: String::new(),
    };
    let m = report::build_view(&opts).map_err(|err| Failure::Ran(err.to_string()))?;
    let found = m.find(&q);
    let written = if parsed.bool("json") {
        write_found_json(ctx.stdout, &found)
    } else {
        write_found(ctx.stdout, &found)
    };
    // As the report's, a failed write's error is the errno's text alone,
    // where Go's names the file it wrote.
    written.map_err(|err| Failure::Ran(format!("writing what it found: {}", OsError(err))))
}

/// Writes what find found as indented JSON, ending with a newline, with no
/// character escaped for HTML, as view writes its model. Go:
/// writeFoundJSON.
fn write_found_json(w: &mut dyn Write, f: &Found) -> io::Result<()> {
    let mut enc = Encoder::new();
    enc.set_escape_html(false);
    enc.set_indent("  ");
    w.write_all(&enc.encode(f).expect("what find found always encodes"))
}

/// Writes what find found as plain text: the heading gaps, then the
/// heading inputs, each followed by its items, or by none where it has no
/// item, then, where there are any, the heading problems, followed by each
/// problem. A gap is a line of its hypercase's address and outcome, or no
/// outcome, marked where it is a closed or a misplaced gap or the run
/// fails it, or, for a gap that marks a perturbation's variant, of the
/// variant's address and the words the variant, marked where it is a closed
/// gap or the archive doesn't record the variant; then a line of its text,
/// which names the base's variant/* line where that is the line, then a
/// line for each issue the text links to. An input is a line of its name
/// and the first sentence of its description, then a line for each issue
/// the description links to, a line of the flaws it states, where it
/// states any, and a line for each of its hypercases that find matched, with its
/// outcome. A problem is a line of where it is and what it is. Go:
/// writeFound.
pub(crate) fn write_found(w: &mut dyn Write, f: &Found) -> io::Result<()> {
    let mut out = String::new();
    let issues = |out: &mut String, links: &[Segment]| {
        for l in links {
            if l.text == l.url {
                out.push_str(&format!("    issue {}\n", l.url));
            } else {
                out.push_str(&format!("    issue {}: {}\n", l.text, l.url));
            }
        }
    };
    out.push_str("gaps\n");
    if f.gaps.is_empty() {
        out.push_str("  none\n");
    }
    for g in &f.gaps {
        let mut line = format!("  {}: {}", g.address, outcome_or_none(&g.outcome));
        if g.variant && g.closed {
            line = format!("  {}: the variant, a closed gap", g.address);
        } else if g.variant && g.unrecorded {
            line = format!(
                "  {}: the variant, which the archive doesn't record",
                g.address
            );
        } else if g.variant {
            line = format!("  {}: the variant", g.address);
        } else if g.closed {
            line.push_str(", a closed gap");
        } else if g.misplaced {
            line.push_str(", a misplaced gap");
        } else if g.fails {
            line.push_str(", which the run fails");
        }
        out.push_str(&line);
        out.push('\n');
        if g.shared {
            out.push_str(&format!("    the base's variant/* line: {}\n", g.gap));
        } else {
            out.push_str(&format!("    {}\n", g.gap));
        }
        issues(&mut out, &g.issues);
    }
    out.push_str("inputs\n");
    if f.inputs.is_empty() {
        out.push_str("  none\n");
    }
    for i in &f.inputs {
        let mut line = format!("  {}", i.input);
        let s = first_sentence(&i.description);
        if !s.is_empty() {
            line.push_str(": ");
            line.push_str(&s);
        }
        out.push_str(&line);
        out.push('\n');
        issues(&mut out, &i.issues);
        if !i.flaws.is_empty() {
            let flaws: Vec<String> = i
                .flaws
                .iter()
                .map(|st| match st.how.as_str() {
                    "" => st.name.clone(),
                    how => format!("{} ({how})", st.name),
                })
                .collect();
            out.push_str(&format!("    flaws: {}\n", flaws.join(", ")));
        }
        for c in &i.hypercases {
            out.push_str(&format!(
                "    {}: {}\n",
                c.test,
                outcome_or_none(&c.outcome)
            ));
        }
    }
    if !f.problems.is_empty() {
        out.push_str("problems\n");
    }
    for p in &f.problems {
        if p.r#where.is_empty() {
            out.push_str(&format!("  {}\n", p.msg));
        } else {
            out.push_str(&format!("  {}: {}\n", p.r#where, p.msg));
        }
    }
    w.write_all(out.as_bytes())
}

/// A hypercase's outcome on one line, or no outcome for a hypercase that has none.
/// Go: outcomeOrNone.
fn outcome_or_none(outcome: &str) -> &str {
    if outcome.is_empty() {
        return "no outcome";
    }
    outcome
}

/// The first sentence of a description, on one line: its text up to the
/// first full stop, question mark or exclamation mark, with the closing
/// quotes and brackets that follow it, that ends the text or that white
/// space follows, each run of white space one space. It is the whole text
/// where no such mark ends a sentence. Go: firstSentence.
pub(crate) fn first_sentence(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let b = s.as_bytes();
    for i in 0..b.len() {
        if !b".?!".contains(&b[i]) {
            continue;
        }
        // The mark is one byte, so the text after it starts a character.
        let mut end = i + 1;
        while let Some(c) = s[end..].chars().next() {
            if !CLOSERS.contains(c) {
                break;
            }
            end += c.len_utf8();
        }
        if end == b.len() || b[end] == b' ' {
            return s[..end].to_owned();
        }
    }
    s
}

/// The closing quotes and brackets that [`first_sentence`] keeps after the
/// mark that ends a sentence. Go: closers.
const CLOSERS: &str = "\"')]’”";
