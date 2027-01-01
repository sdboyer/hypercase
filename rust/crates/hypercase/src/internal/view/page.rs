// Ported from github.com/sdboyer/hypercase/internal/view/page/page.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The view's page: a [`Model`] rendered as one static HTML page, with the
//! model embedded as JSON, the files of its hypercases highlighted, the script
//! and style sheet that render them, and hypercase's mark, as its icon and
//! at the head of its header, inline. The page loads
//! nothing, so it works opened from disk and kept as a CI artifact. It
//! reads nothing but the model and the highlighting of the model's
//! sections, which [`files`] derives from the model: another page or tool
//! can render the same model. The highlighting is done here, when the page
//! is written, so the page's script only places it.
//!
//! The page's script and style sheet are the Go implementation's own
//! files, `internal/view/page/page.js` and `page.css`, which this module
//! includes from the Go tree, so the two implementations' pages share one
//! script and one style sheet.
//!
//! Go highlights a file with chroma, by the lexer chroma has for the
//! extension of the file's name. This module has two of those lexers:
//! chroma's plaintext lexer, for a `.txt` file and a file whose name has no
//! extension, and its CSV lexer, for a `.csv` file. Its HTML for those is
//! chroma's, byte for byte. A file of any other extension shows as plain
//! text, as Go shows one that chroma's lexer fails on, with
//! [`File::plain`] saying why. Go highlights such a file where chroma has
//! a lexer for its extension, and shows it as plain text with no reason
//! where chroma has none. [`css`] is the style sheet Go's `page.CSS`
//! writes from chroma's github and github-dark styles, as fixed text,
//! `page/chroma.css`. `page/testdata/chroma.go` writes that file, and the
//! HTML Go gives for the inputs the tests compare with, in
//! `page/testdata/highlight.json`. CI's Go job runs it and fails where
//! either file changes, so a change to chroma's output fails there until
//! both are written again.
//!
//! The tests compare the page of the sheets toy's model with Go's, the Go
//! tree's own `cmd/hypercase/testdata/sheets-view.html`, which Go's tests
//! keep current with the page's script and style sheet.
//!
//! Go's `NoMatchTimeouts` turns off the match timeouts of the regular
//! expressions chroma's lexers match with. This module's lexers match no
//! regular expression, so it has no counterpart. A reason a file shows as
//! plain text, and the error past [`BOUND`], name a lexer as `the CSV
//! lexer`, where Go's say `chroma's CSV lexer`. A lexer that panics is
//! reported on standard error as well, by Rust's panic hook, which Go's
//! recover doesn't do.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use jenny::fs::OsError;
use serde::{Deserialize, Serialize};

use super::{Model, Rev};
use crate::archive::{IN, OUT, OUTCOME_FILE, VIA, parse_member};
use crate::internal::json;

#[cfg(test)]
mod page_test;

/// The page's style sheet, Go's.
const STYLE: &str = include_str!("../../../../../../internal/view/page/page.css");

/// The page's script, Go's.
const SCRIPT: &str = include_str!("../../../../../../internal/view/page/page.js");

/// The style sheet of highlighted files, as Go's `page.CSS` writes it.
const CHROMA_CSS: &str = include_str!("page/chroma.css");

/// The id of the script element that has the page's model, as JSON. Go:
/// ModelID.
pub const MODEL_ID: &str = "model";

/// The id of the script element that has the page's files, highlighted, as
/// JSON. Go: FilesID.
pub const FILES_ID: &str = "files";

/// Writes the page of a model. The model and the files are JSON with every
/// `<`, `>` and `&` escaped, so no text in them can end the element they
/// are in. Go: Write.
pub fn write(w: &mut dyn io::Write, m: &Model) -> Result<(), jenny::Error> {
    write_in(w, m, Some(BOUND), lexer_for)
}

/// [`write`], with each lexer's time bounded by `bound`, or by nothing
/// where it is `None`, and each file's lexer chosen by `lexers`.
fn write_in(
    w: &mut dyn io::Write,
    m: &Model,
    bound: Option<Duration>,
    lexers: fn(&str) -> Lexing,
) -> Result<(), jenny::Error> {
    let data = json::marshal(m).expect("a model always encodes");
    let fs = files_in(m, bound, lexers)?;
    let files = json::marshal(&fs).expect("files always encode");
    let title = match &m.changes {
        Some(c) => format!("hypercase view: {} to {}", label(&c.base), label(&m.rev)),
        None => format!("hypercase view: {}", label(&m.rev)),
    };
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(
        format!(
            r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{}</title>
{}
<style>
{STYLE}{}</style>
</head>
<body>
<header>{}<div id="top"></div></header>
<div id="controls"></div>
<main id="app">
<section id="todo-pane" aria-label="To do"><div id="todo"></div></section>
<section id="matrix-pane" aria-label="Base cases"><div id="matrix"></div><div id="legend"></div></section>
</main>
<dialog id="hypercase" aria-label="A hypercase" tabindex="-1"><div id="hypercase-body"></div></dialog>
<div id="pop" popover></div>
<noscript><p>The page renders its model with a script, which this browser doesn't run. hypercase view --json writes the model as JSON.</p></noscript>
<script type="application/json" id="{MODEL_ID}">"#,
            escape(&title),
            *crate::internal::brand::ICON_LINK,
            css(),
            crate::internal::brand::SVG,
        )
        .as_bytes(),
    );
    b.extend_from_slice(&data);
    b.extend_from_slice(
        format!(
            r#"</script>
<script type="application/json" id="{FILES_ID}">"#
        )
        .as_bytes(),
    );
    b.extend_from_slice(&files);
    b.extend_from_slice(
        format!(
            "</script>
<script>
{SCRIPT}</script>
</body>
</html>
"
        )
        .as_bytes(),
    );
    w.write_all(&b).map_err(OsError)?;
    Ok(())
}

/// What names a revision in a page's title: the name it was given, but
/// where that is its commit's hash, or a prefix of it, which says nothing
/// of what the revision is, its commit's subject, or, for a commit with
/// none, the hash's first 12 digits. With no commit, it is the files on
/// disk, as the page names them. Go: Label.
pub fn label(r: &Rev) -> String {
    if r.commit.is_empty() {
        return "the files on disk".to_owned();
    }
    if !is_hash(&r.name, &r.commit) {
        return r.name.clone();
    }
    if !r.subject.is_empty() {
        return r.subject.clone();
    }
    r.commit.chars().take(12).collect()
}

/// Whether a revision's name is its commit's hash, or a prefix of it, in
/// hexadecimal digits of either case.
fn is_hash(name: &str, commit: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !name.is_empty() && commit.starts_with(&lower) && lower.bytes().all(|c| c.is_ascii_hexdigit())
}

/// The page's files: for each archive, by path, each of its sections that
/// is a file a hypercase shows, by section name, as HTML. Those are each file of
/// a variant's input, under `in/`, and each file of a hypercase, under
/// `out/<test>/<lang>/` and `via/<morphism>/<lang>/`, but its outcome and
/// inputs files, which have no output. A section that isn't UTF-8, or that
/// the loader dropped, is left out. An inputs file a hypercase lists among its
/// files, one beside a hypercase the run doesn't run, is a file the run fails,
/// which a hypercase shows though the loader drops its maps. It fails where a
/// file's lexer takes longer than [`BOUND`], naming the file's archive. Go:
/// Files.
pub fn files(m: &Model) -> Result<BTreeMap<String, BTreeMap<String, File>>, jenny::Error> {
    files_in(m, Some(BOUND), lexer_for)
}

/// [`files`], with each lexer's time bounded by `bound`, or by nothing
/// where it is `None`, and each file's lexer chosen by `lexers`.
fn files_in(
    m: &Model,
    bound: Option<Duration>,
    lexers: fn(&str) -> Lexing,
) -> Result<BTreeMap<String, BTreeMap<String, File>>, jenny::Error> {
    let mut listed: BTreeSet<(&str, String)> = BTreeSet::new();
    for c in &m.corpora {
        for r in &c.rows {
            for hc in &r.hypercases {
                if hc.files.iter().any(|f| f == INPUTS) {
                    listed.insert((
                        &r.archive,
                        r.id.input().out(&hc.test_id, INPUTS).to_string(),
                    ));
                }
            }
        }
    }
    let mut out = BTreeMap::new();
    for a in &m.archives {
        let mut secs = BTreeMap::new();
        for s in &a.sections {
            let shown = listed.contains(&(a.path.as_str(), s.name.clone()))
                || !s.dropped && is_file(&s.name);
            if s.base64 || !shown {
                continue;
            }
            let f = highlight_in(&s.name, &s.data, bound, lexers(&s.name), as_file)
                .map_err(|err| jenny::Error::wrap(format!("{}: {err}", a.path), err))?;
            secs.insert(s.name.clone(), f);
        }
        out.insert(a.path.clone(), secs);
    }
    Ok(out)
}

/// The name of a hypercase's inputs file.
const INPUTS: &str = "inputs";

/// Whether a section is a file a hypercase shows: an input's, a product's, or
/// a hypercase's but its outcome and its inputs file.
fn is_file(name: &str) -> bool {
    let Ok(m) = parse_member(name) else {
        return false;
    };
    match m.top() {
        IN | VIA => true,
        OUT => m.path() != OUTCOME_FILE && m.path() != INPUTS,
        _ => false,
    }
}

/// How many tokens a lexer may give for each byte of a file, and for an
/// empty file, before the file shows as plain text. A token has at least
/// one byte of the file, but for the few empty ones a lexer gives as it
/// changes state, so a lexer past the budget is one that never ends. It
/// counts tokens, not time, so whether a file highlights doesn't depend on
/// the machine. Go: TokenBudget, where some of chroma's lexers give empty
/// tokens without end on some ordinary text.
pub const TOKEN_BUDGET: usize = 4;

/// How long highlighting one file may take, from its lexer's start to its
/// HTML, before [`highlight`], and so the page, fails. A lexer that gives
/// tokens without end is stopped by [`TOKEN_BUDGET`], so a lexer past the
/// bound is one stuck within one call, which nothing else stops. The page
/// has no file whose highlighting depends on the clock: past the bound it
/// isn't written. Go: Bound.
pub const BOUND: Duration = Duration::from_secs(10);

/// One file of a page, as HTML. Go: File.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub html: String,
    /// Why the file shows as plain text though it isn't a plain-text file:
    /// this implementation has no lexer for its name's extension, or its
    /// lexer erred, gave tokens that differ from the file's text or more
    /// than [`TOKEN_BUDGET`] allows, or panicked. It is empty for a file
    /// its lexer highlights, and for a plain-text file, which no lexer
    /// reads.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub plain: String,
}

/// A file's HTML, highlighted by the lexer for the extension of the file's
/// name, or as plain text, with no bound, for a plain-text file: a `.txt`
/// file or one whose name has no extension. Its lines are numbered as an
/// inputs file's ranges count them: a line ends at a line feed, or at the
/// end of a file with none. A carriage return shows as ␍ and a NUL as ␀,
/// each in a span of class [`CONTROL_CLASS`], apart from those glyphs in
/// the file, since the page's HTML parser would make a carriage return a
/// line break, or drop a NUL. The lexer reads each CRLF as a line feed, so
/// a file with CRLF line ends highlights as its form with LF ones does.
/// Where there is no lexer for the extension, or the lexer errs on the
/// file, gives tokens that differ from the file's text or more than
/// [`TOKEN_BUDGET`] allows, or panics, the file shows as plain text, and
/// [`File::plain`] says why. Where it takes longer than [`BOUND`], it
/// fails. Go: Highlight.
pub fn highlight(name: &str, data: &str) -> Result<File, jenny::Error> {
    highlight_in(name, data, Some(BOUND), lexer_for(name), as_file)
}

/// [`highlight`], with the file's HTML as its lines, for a page that
/// numbers and wraps each line itself: each line's tokens, highlighted and
/// marked as [`highlight`]'s file shows them, in spans of chroma's classes,
/// without the line's number, its line feed or anything around them. The
/// lines are those [`highlight`] numbers, none for an empty file. The
/// string is [`File::plain`]: why the lines are plain text, though the file
/// isn't a plain-text file. CSS colors the tokens, in a line under an
/// element of class `chroma`. Past [`BOUND`] it fails, as [`highlight`]
/// does. Go: Lines.
pub fn lines(name: &str, data: &str) -> Result<(Vec<String>, String), jenny::Error> {
    lines_in(name, data, Some(BOUND), lexer_for(name))
}

/// [`lines`], with the lexer's time bounded by `bound`, or by nothing where
/// it is `None`, and the file read as `lexing` says.
fn lines_in(
    name: &str,
    data: &str,
    bound: Option<Duration>,
    lexing: Lexing,
) -> Result<(Vec<String>, String), jenny::Error> {
    let f = highlight_in(name, data, bound, lexing, as_lines)?;
    if f.html.is_empty() {
        return Ok((Vec::new(), f.plain));
    }
    let html = f.html.strip_suffix('\n').unwrap_or(&f.html);
    Ok((html.split('\n').map(str::to_owned).collect(), f.plain))
}

/// How a file is read, by its name's extension.
#[derive(Clone, Copy)]
enum Lexing {
    /// As plain text, which no lexer reads: a file of chroma's plaintext
    /// lexer, or one whose name has no extension.
    Plain,
    /// By a lexer.
    Lexer(&'static dyn Lexer),
    /// As plain text, though Go may highlight it: a file of an extension
    /// this implementation has no lexer for.
    NoLexer,
}

/// How a file is read, by its name's extension: as chroma picks a lexer
/// for the name `file` with that extension, from its plaintext and CSV
/// lexers. chroma matches a lexer's patterns with an editor's backup
/// suffix, `~`, as well, so `.txt~` and `.csv~` are theirs too.
fn lexer_for(name: &str) -> Lexing {
    match ext(name) {
        "" | ".txt" | ".txt~" => Lexing::Plain,
        ".csv" | ".csv~" => Lexing::Lexer(&CSV),
        _ => Lexing::NoLexer,
    }
}

/// The extension of a slash path's last element: from its last dot, or
/// empty where it has none. Go: path.Ext.
fn ext(name: &str) -> &str {
    let last = name.rsplit('/').next().unwrap_or(name);
    last.rfind('.').map_or("", |i| &last[i..])
}

/// A function that writes a file's tokens as HTML.
type Format = fn(&[Token]) -> String;

/// A file as its lexer reads it: with each CRLF's carriage return taken
/// out, and each other carriage return and each NUL replaced by a
/// character the file doesn't have. The formatted file's marks then
/// replace those characters.
struct Lexed {
    /// The text the lexer reads.
    text: Arc<str>,
    /// The file's length, in bytes.
    n: usize,
    /// Where in the text each CRLF's line feed is.
    crs: Vec<usize>,
    /// The character that stands for a carriage return, and the one that
    /// stands for a NUL.
    cr: String,
    nul: String,
}

impl Lexed {
    fn new(data: &str) -> Lexed {
        let cr = unused(data, '\u{e000}');
        let nul = unused(data, next(cr));
        let (cr, nul) = (cr.to_string(), nul.to_string());
        let mut text = String::with_capacity(data.len());
        let mut crs = Vec::new();
        let bytes = data.as_bytes();
        for (i, c) in data.char_indices() {
            match c {
                '\r' if bytes.get(i + 1) == Some(&b'\n') => crs.push(text.len()),
                '\r' => text.push_str(&cr),
                '\0' => text.push_str(&nul),
                c => text.push(c),
            }
        }
        Lexed {
            text: text.into(),
            n: data.len(),
            crs,
            cr,
            nul,
        }
    }

    /// The file's HTML, from tokens of the text, written by `format`.
    fn render(&self, toks: Vec<Token>, format: Format) -> Result<String, String> {
        let toks = restore(toks, &self.text, self.n, &self.crs, &self.cr, &self.nul)?;
        let html = format(&toks);
        let mut out = String::with_capacity(html.len());
        let (cr, nul) = (first(&self.cr), first(&self.nul));
        for c in html.chars() {
            if c == cr {
                out.push_str(&format!(r#"<span class="{CONTROL_CLASS}">␍</span>"#));
            } else if c == nul {
                out.push_str(&format!(r#"<span class="{CONTROL_CLASS}">␀</span>"#));
            } else {
                out.push(c);
            }
        }
        Ok(out)
    }

    /// The file as plain text. The text as one token of plain text is the
    /// file's text, so restoring it never fails.
    fn plain(&self, format: Format) -> String {
        self.render(vec![Token::new(Type::Text, &self.text)], format)
            .expect("the text as one token is the file's text")
    }
}

/// A string's first character, for a string of one.
fn first(s: &str) -> char {
    s.chars().next().expect("a string of one character")
}

/// The character after `c`. Only a file with each of the more than a
/// million characters from U+E000 on would make [`unused`] run past the
/// last, which panics here.
fn next(c: char) -> char {
    char::from_u32(u32::from(c) + 1).expect("a character before the last")
}

/// The first character from `from` on that a file doesn't have.
fn unused(data: &str, from: char) -> char {
    let mut c = from;
    while data.contains(c) {
        c = next(c);
    }
    c
}

/// [`highlight`], with the lexer's time bounded by `bound`, or by nothing
/// where it is `None`, the file read as `lexing` says, and its tokens
/// written as HTML by `format`.
fn highlight_in(
    name: &str,
    data: &str,
    bound: Option<Duration>,
    lexing: Lexing,
    format: Format,
) -> Result<File, jenny::Error> {
    let lexed = Arc::new(Lexed::new(data));
    let lexer = match lexing {
        Lexing::Plain => {
            return Ok(File {
                html: lexed.plain(format),
                plain: String::new(),
            });
        }
        Lexing::NoLexer => {
            return Ok(File {
                html: lexed.plain(format),
                plain: format!(
                    "hypercase's Rust implementation has no lexer for {} files",
                    ext(name)
                ),
            });
        }
        Lexing::Lexer(lexer) => lexer,
    };
    let budget = TOKEN_BUDGET * (lexed.text.len() + 1);
    let wait = |rx: &Receiver<Result<String, String>>| match bound {
        None => Some(rx.recv().expect("a lexer's thread sends before it ends")),
        Some(d) => match rx.recv_timeout(d) {
            Ok(r) => Some(r),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                panic!("a lexer's thread sends before it ends")
            }
        },
    };
    let ours = Arc::clone(&lexed);
    let render = move |toks: Vec<Token>| ours.render(toks, format);
    match run(lexer, Arc::clone(&lexed.text), budget, wait, render) {
        Ok(html) => Ok(File {
            html,
            plain: String::new(),
        }),
        Err(Fail::Late) => Err(jenny::Error::new(format!(
            "highlighting {name} with the {} lexer took longer than {:?}",
            lexer.name(),
            bound.unwrap_or_default()
        ))),
        Err(Fail::Why(why)) => Ok(File {
            html: lexed.plain(format),
            plain: why,
        }),
    }
}

/// Why [`run`] gives no HTML.
#[derive(Debug, PartialEq, Eq)]
enum Fail {
    /// Its wait ended before the HTML came.
    Late,
    /// The lexer erred, gave more tokens than the budget, gave tokens the
    /// render failed on, or the two panicked.
    Why(String),
}

/// What `render` makes of a lexer's tokens of a text, or why there is
/// none: the lexer erred, gave more than `budget` tokens, `render` failed
/// on its tokens, the two panicked, or `wait` gave up first, for which the
/// error is [`Fail::Late`]. They run on a thread of their own, which a
/// lexer still running is left on: its tokens are read no more, so the
/// thread ends at the lexer's next token. A lexer that never returns from
/// one call keeps the thread, and whatever work it does, until the process
/// exits. `wait` waits on the thread's result: it gives the result, or
/// `None` where it stops waiting first.
fn run<W, R>(
    lexer: &'static dyn Lexer,
    text: Arc<str>,
    budget: usize,
    wait: W,
    render: R,
) -> Result<String, Fail>
where
    W: FnOnce(&Receiver<Result<String, String>>) -> Option<Result<String, String>>,
    R: FnOnce(Vec<Token>) -> Result<String, String> + Send + 'static,
{
    // A channel of one, so a thread past the bound sends to no one, and
    // ends.
    let (tx, rx) = mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    thread::spawn(move || {
        let r = panic::catch_unwind(AssertUnwindSafe(|| {
            let it = lexer
                .tokenise(&text)
                .map_err(|err| format!("the {} lexer: {err}", lexer.name()))?;
            let mut it = Stopping {
                it,
                stop: &stopped,
                budget,
                n: 0,
                over: false,
            };
            let toks = coalesce(&mut it);
            if it.over {
                return Err(format!(
                    "the {} lexer gave more than {budget} tokens for the file's {} bytes, {TOKEN_BUDGET} for each byte and {TOKEN_BUDGET} more",
                    lexer.name(),
                    text.len(),
                ));
            }
            render(toks).map_err(|err| format!("the {} lexer: {err}", lexer.name()))
        }));
        let r = r.unwrap_or_else(|p| {
            Err(format!(
                "highlighting with the {} lexer panicked: {}",
                lexer.name(),
                panicked(p.as_ref())
            ))
        });
        let _ = tx.send(r);
    });
    match wait(&rx) {
        Some(r) => r.map_err(Fail::Why),
        None => {
            stop.store(true, Ordering::SeqCst);
            Err(Fail::Late)
        }
    }
}

/// What a panic's payload says: its message, where it is a string.
fn panicked(p: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        return (*s).to_owned();
    }
    if let Some(s) = p.downcast_ref::<String>() {
        return s.clone();
    }
    "a panic that isn't a string".to_owned()
}

/// A lexer's tokens, which end once `stop` is set, or once there have been
/// `budget` of them, past which `over` is set.
struct Stopping<'a> {
    it: Box<dyn Iterator<Item = Token> + 'a>,
    stop: &'a AtomicBool,
    budget: usize,
    n: usize,
    over: bool,
}

impl Iterator for Stopping<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        if self.stop.load(Ordering::SeqCst) || self.over {
            return None;
        }
        let t = self.it.next()?;
        self.n += 1;
        if self.n > self.budget {
            self.over = true;
            return None;
        }
        Some(t)
    }
}

/// The tokens, with each run of tokens of one type made one token, up to
/// the token that makes it 8192 bytes or more, and with every empty token
/// left out. Go: chroma.Coalesce.
fn coalesce(it: &mut dyn Iterator<Item = Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    for t in it {
        if t.value.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(prev) if prev.ty == t.ty && prev.value.len() < 8192 => {
                prev.value.push_str(&t.value)
            }
            _ => out.push(t),
        }
    }
    out
}

/// A lexer's tokens of the text it read, as the file has them: with each
/// CRLF's carriage return put back before its line feed, as the character
/// `cr`, and with each of the characters that stand for a carriage return
/// or a NUL in a token of plain text of its own, so no class of the
/// lexer's lands on one. A lexer can add a line feed the text doesn't
/// have, as a lexer of embedded languages does to the end of an embedded
/// block, and this drops it. Tokens whose text is otherwise not the text
/// read are an error, which names where in the file, of `n` bytes, they
/// differ.
fn restore(
    toks: Vec<Token>,
    text: &str,
    n: usize,
    crs: &[usize],
    cr: &str,
    nul: &str,
) -> Result<Vec<Token>, String> {
    let text = text.as_bytes();
    let (cr, nul) = (cr.as_bytes(), nul.as_bytes());
    let mut crs = crs;
    let mut out = Vec::new();
    // Where in the text, and in the file, the tokens have reached.
    let (mut i, mut at) = (0, 0);
    for t in &toks {
        let v = t.value.as_bytes();
        let mut piece: Vec<u8> = Vec::new();
        let flush = |out: &mut Vec<Token>, piece: &mut Vec<u8>| {
            if !piece.is_empty() {
                let value = String::from_utf8(std::mem::take(piece))
                    .expect("a piece ends where a character does");
                out.push(Token { ty: t.ty, value });
            }
        };
        let mut j = 0;
        while j < v.len() {
            let rest = &v[j..];
            let here = &text[i..];
            if i < text.len() && rest.starts_with(cr) && here.starts_with(cr) {
                flush(&mut out, &mut piece);
                out.push(Token::new(Type::Text, utf8(cr)));
                (i, j, at) = (i + cr.len(), j + cr.len(), at + 1);
            } else if i < text.len() && rest.starts_with(nul) && here.starts_with(nul) {
                flush(&mut out, &mut piece);
                out.push(Token::new(Type::Text, utf8(nul)));
                (i, j, at) = (i + nul.len(), j + nul.len(), at + 1);
            } else if i < text.len()
                && rest[0] != b'\n'
                && (here.starts_with(cr) || here.starts_with(nul))
            {
                // Tokens with part of a stand-in differ from the file at
                // its carriage return or NUL.
                return Err(format!("its tokens differ from the file at byte {at}"));
            } else if i < text.len() && rest[0] == text[i] {
                if crs.first() == Some(&i) {
                    flush(&mut out, &mut piece);
                    out.push(Token::new(Type::Text, utf8(cr)));
                    crs = &crs[1..];
                    at += 1;
                }
                piece.push(rest[0]);
                (i, j, at) = (i + 1, j + 1, at + 1);
            } else if rest[0] == b'\n' {
                j += 1;
            } else {
                return Err(format!("its tokens differ from the file at byte {at}"));
            }
        }
        flush(&mut out, &mut piece);
    }
    if i != text.len() {
        return Err(format!("its tokens end at byte {at} of the file's {n}"));
    }
    Ok(out)
}

/// A stand-in's bytes, as a string.
fn utf8(b: &[u8]) -> &str {
    std::str::from_utf8(b).expect("a stand-in is a character")
}

/// The class of the span that shows a carriage return or a NUL in a
/// highlighted file. Go: ControlClass.
pub const CONTROL_CLASS: &str = "ctl";

/// The style sheet of highlighted files: chroma's github style's rules, and
/// its github-dark style's under the page's dark theme. Each leaves the
/// background of a file, and of each token, to the page, but for a diff's
/// inserted and deleted lines. A carriage return's or a NUL's mark is in
/// the page's muted color, `var(--muted)`, in either theme. It is Go's
/// `page.CSS()`, as fixed text. Go: CSS.
pub fn css() -> &'static str {
    CHROMA_CSS
}

/// A token's type, of those this module's lexers give. Go: chroma's
/// TokenType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Type {
    Text,
    Error,
    Punctuation,
    String,
    StringDouble,
    StringEscape,
}

impl Type {
    /// Its class in chroma's HTML, empty for one that gets no span.
    fn class(self) -> &'static str {
        match self {
            Type::Text => "",
            Type::Error => "err",
            Type::Punctuation => "p",
            Type::String => "s",
            Type::StringDouble => "s2",
            Type::StringEscape => "se",
        }
    }
}

/// A piece of a file's text, of a type. Go: chroma.Token.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Token {
    ty: Type,
    value: String,
}

impl Token {
    fn new(ty: Type, value: &str) -> Token {
        Token {
            ty,
            value: value.to_owned(),
        }
    }
}

/// What reads a file's text as tokens. Go: chroma.Lexer.
trait Lexer: Sync {
    /// Its name, as a reason the file shows as plain text gives it.
    fn name(&self) -> &str;

    /// The tokens of a text, in order, or why there are none.
    fn tokenise<'a>(
        &'a self,
        text: &'a str,
    ) -> Result<Box<dyn Iterator<Item = Token> + 'a>, String>;
}

/// chroma's CSV lexer, for RFC 4180's CSV with UTF-8 text and LF or CRLF
/// line ends.
struct Csv;

/// The CSV lexer.
static CSV: Csv = Csv;

impl Lexer for Csv {
    fn name(&self) -> &str {
        "CSV"
    }

    fn tokenise<'a>(
        &'a self,
        text: &'a str,
    ) -> Result<Box<dyn Iterator<Item = Token> + 'a>, String> {
        Ok(Box::new(CsvTokens {
            text,
            pos: 0,
            escaped: false,
        }))
    }
}

/// The tokens of chroma's CSV lexer, whose rules match at `pos`, the first
/// that matches giving the token. In its root state they are: a line feed,
/// with a carriage return before it or none, as punctuation; a comma, as
/// punctuation; a double quote, as a double-quoted string, which enters the
/// escaped state; and a run of anything but a carriage return, a line feed
/// or a comma, as a string. In the escaped state: two double quotes, as an
/// escape; a double quote, as a double-quoted string, which leaves it; and
/// a run of anything but a double quote, as a double-quoted string. A
/// character no rule matches, a carriage return without a line feed after
/// it, is an error token of its own.
struct CsvTokens<'a> {
    text: &'a str,
    pos: usize,
    escaped: bool,
}

impl Iterator for CsvTokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        let rest = &self.text[self.pos..];
        let first = rest.chars().next()?;
        let run = |stop: &dyn Fn(char) -> bool| rest.find(stop).unwrap_or(rest.len());
        let (ty, len) = if self.escaped {
            if rest.starts_with("\"\"") {
                (Type::StringEscape, 2)
            } else if first == '"' {
                self.escaped = false;
                (Type::StringDouble, 1)
            } else {
                (Type::StringDouble, run(&|c| c == '"'))
            }
        } else if rest.starts_with("\r\n") {
            (Type::Punctuation, 2)
        } else if first == '\n' || first == ',' {
            (Type::Punctuation, 1)
        } else if first == '"' {
            self.escaped = true;
            (Type::StringDouble, 1)
        } else if first == '\r' {
            (Type::Error, 1)
        } else {
            (Type::String, run(&|c| matches!(c, '\r' | '\n' | ',')))
        };
        self.pos += len;
        Some(Token::new(ty, &rest[..len]))
    }
}

/// Tokens split at each line feed, as lines of tokens: a token with a line
/// feed in it ends one line, up to and with the line feed, and the rest of
/// it starts the next. A last line that is one empty token is left out.
/// Go: chroma.SplitTokensIntoLines.
fn split_lines(toks: &[Token]) -> Vec<Vec<Token>> {
    let mut out = Vec::new();
    let mut line = Vec::new();
    for t in toks {
        let mut value = t.value.as_str();
        loop {
            let Some(i) = value.find('\n') else {
                line.push(Token::new(t.ty, value));
                break;
            };
            line.push(Token::new(t.ty, &value[..=i]));
            out.push(std::mem::take(&mut line));
            value = &value[i + 1..];
            if value.is_empty() {
                break;
            }
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    if out
        .last()
        .is_some_and(|last: &Vec<Token>| last.len() == 1 && last[0].value.is_empty())
    {
        out.pop();
    }
    out
}

/// A file's tokens as [`highlight`]'s HTML: chroma's HTML formatter's,
/// with a class on each token and a number on each line.
fn as_file(toks: &[Token]) -> String {
    let lines = split_lines(toks);
    let digits = lines.len().to_string().len();
    let mut b = String::from(r#"<pre class="chroma"><code>"#);
    for (i, line) in lines.iter().enumerate() {
        b.push_str(&format!(
            r#"<span class="line"><span class="ln">{:>digits$}</span><span class="cl">"#,
            i + 1
        ));
        for t in line {
            token(&mut b, t);
        }
        b.push_str("</span></span>");
    }
    b.push_str("</code></pre>");
    b
}

/// A file's tokens as [`lines`]' HTML: each line's tokens, but for its line
/// feed, then a line feed, as chroma's HTML formatter writes a line with a
/// class on each token and nothing around them. A line's tokens have no
/// other line feed, so the HTML has none but those.
fn as_lines(toks: &[Token]) -> String {
    let mut b = String::new();
    for mut line in split_lines(toks) {
        let last = line.last_mut().expect("a line has a token");
        if let Some(v) = last.value.strip_suffix('\n') {
            last.value = v.to_owned();
        }
        if last.value.is_empty() {
            line.pop();
        }
        for t in &line {
            token(&mut b, t);
        }
        b.push('\n');
    }
    b
}

/// Writes a token as chroma's HTML formatter does: its text, escaped, in a
/// span of its type's class, where its type has one.
fn token(b: &mut String, t: &Token) {
    let class = t.ty.class();
    if class.is_empty() {
        b.push_str(&escape(&t.value));
    } else {
        b.push_str(&format!(
            r#"<span class="{class}">{}</span>"#,
            escape(&t.value)
        ));
    }
}

/// `s` with each of `<`, `>`, `&`, `'` and `"` written as a character
/// reference, as `&lt;`, `&gt;`, `&amp;`, `&#39;` and `&#34;`. Go:
/// html.EscapeString.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&#39;"),
            '"' => out.push_str("&#34;"),
            c => out.push(c),
        }
    }
    out
}
