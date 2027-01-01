// Ported from github.com/sdboyer/hypercase/internal/view/page/page_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's tests of chroma's other lexers, and of its regular expressions'
// match timeouts, have no counterpart, since this module has neither:
// TestHighlightEmbedded, TestHighlightLoops, TestHighlightDevicetreeDrops
// and TestHighlightNoMatchTimeout. Nor has TestHighlightLexerOnce, since
// choosing a lexer here matches the extension against two lexers' and
// reads no lexer's configuration. TestStyleContrast, TestBackgroundsAreDeltas
// and TestPlainWords read only page.css and page.js, the Go
// implementation's own files, which this module includes, so Go's tests
// of them cover this module's page too. The tests of Go's that name a file
// whose extension has a lexer in chroma, but none here, check here that
// the file shows as plain text, saying why; where Go's test is of what
// such a lexer does, this one is of a CSV file or a plain-text one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use regex::Regex;
use serde::Deserialize;

use super::super::{Archive, Corpus, Hypercase, KINDS, Model, Rev, Row, Section, new_matrix};
use super::{
    BOUND, CONTROL_CLASS, CSV, FILES_ID, Fail, File, Lexer, Lexing, SCRIPT, TOKEN_BUDGET, Token,
    Type, as_file, css, ext, files, files_in, highlight, highlight_in, is_file, label, lexer_for,
    lines, lines_in, run, write, write_in,
};
use crate::archive::{HypercaseId, InputId, TestId};
use crate::internal::txtar;
use crate::toolchain::LANG;

/// How a file of a test is read: by the lexer of its extension among the
/// tests' own, as Go's tests register theirs with chroma, or as the page
/// reads it.
fn lexers(name: &str) -> Lexing {
    match ext(name) {
        ".hcpanic" => Lexing::Lexer(&BAD_PANIC),
        ".hcerror" => Lexing::Lexer(&BAD_ERROR),
        ".hcdrop" => Lexing::Lexer(&BAD_DROP),
        ".hcadd" => Lexing::Lexer(&BAD_ADD),
        ".hcswap" => Lexing::Lexer(&BAD_SWAP),
        ".hchang" => Lexing::Lexer(&HangLexer),
        ".hcplain" => Lexing::Lexer(&PlainLexer),
        ".hclf" => Lexing::Lexer(&LfLexer),
        _ => lexer_for(name),
    }
}

/// A file's HTML as [`highlight`] gives it, with the tests' lexers, and why
/// it shows as plain text, or empty. Its lexer's time has no bound, as a
/// lexer that ends can take any time on a loaded machine, and what a test
/// sees mustn't depend on it; test_highlight_bound tests the bound. A
/// lexer stuck within one call keeps its test running until it is
/// stopped.
fn highlighted(name: &str, data: &str) -> (String, String) {
    let f = highlight_in(name, data, None, lexers(name), as_file)
        .unwrap_or_else(|err| panic!("{name}: {err}"));
    (f.html, f.plain)
}

/// The reason a file whose extension has no lexer here shows as plain
/// text.
fn no_lexer(name: &str) -> String {
    format!(
        "hypercase's Rust implementation has no lexer for {} files",
        ext(name)
    )
}

/// The classes of a highlighted file's spans.
fn classes(h: &str) -> Vec<String> {
    let class = Regex::new(r#"class="([^"]*)""#).unwrap();
    class.captures_iter(h).map(|c| c[1].to_owned()).collect()
}

/// Go: TestHighlight. A file is highlighted by the lexer for its name's
/// extension, and is plain text where the name has no extension or there
/// is no lexer for it, saying why where Go has one; every file's lines are
/// numbered, and its text is escaped.
#[test]
fn test_highlight() {
    let (got, plain) = highlighted("in/csv/sheet.csv", "4,\"tea, green\"\n");
    assert!(plain.is_empty(), "in/csv/sheet.csv: {plain}");
    for token in [
        r#"<span class="s">4</span>"#,
        r#"<span class="s2">&#34;tea, green&#34;</span>"#,
    ] {
        assert!(
            got.contains(token),
            "in/csv/sheet.csv isn't highlighted as its extension says, with {token}:\n{got}"
        );
    }
    assert!(
        got.contains(r#"<span class="ln">1</span>"#),
        "in/csv/sheet.csv's lines aren't numbered:\n{got}"
    );
    // Go highlights these by chroma's lexers for their languages.
    for (name, data) in [
        ("out/format/go/sheet.go", "package sheet\n"),
        ("in/sheet/schema.cue", "package sheet\n\nA1: 1\n"),
        ("out/calc/go/values.json", "{\"A1\": 1}\n"),
        ("in/sheet/style.yaml", "A1: bold\n"),
    ] {
        let (got, plain) = highlighted(name, data);
        assert_eq!(plain, no_lexer(name), "{name}: why it shows as plain text");
        assert!(plain_text(&got, data), "{name} isn't plain text:\n{got}");
        assert!(
            got.contains(r#"<span class="ln">1</span>"#),
            "{name}'s lines aren't numbered:\n{got}"
        );
    }
    let (json, _) = highlighted("out/calc/go/values.json", "{\"A1\": 1}\n");
    assert!(
        json.contains("{&#34;A1&#34;: 1}"),
        "out/calc/values.json's text isn't escaped:\n{json}"
    );
    for name in [
        "in/sheet/A1",
        "out/calc/go/stdout.zzz",
        "out/calc/go/error.txt",
    ] {
        let (got, plain) = highlighted(name, "package <x> & y: 1\n");
        let want = if name.ends_with(".zzz") {
            no_lexer(name)
        } else {
            String::new()
        };
        assert_eq!(plain, want, "{name}: why it shows as plain text");
        for c in classes(&got) {
            assert!(
                ["chroma", "line", "ln", "cl"].contains(&c.as_str()),
                "{name} has a token of class {c}, where it should be plain text:\n{got}"
            );
        }
        assert!(
            got.contains("package &lt;x&gt; &amp; y: 1"),
            "{name}'s text isn't escaped as plain text:\n{got}"
        );
    }
}

/// Go: TestLines. A file's lines are the lines [`highlight`] numbers, none
/// for an empty file, each without a line feed, and they show the text
/// highlight's file shows, each byte but a line feed in spans of the same
/// classes: a token across lines, as a quoted field is, has its class on
/// its part of each line, and a carriage return or a NUL shows as its
/// mark. Their reason for being plain text is the file's.
#[test]
fn test_lines() {
    for (name, data) in [
        (
            "out/format/go/sheet.go",
            "package sheet\n\n/* a\nb */\nvar s = `x\ny`\n",
        ),
        ("in/sheet/schema.cue", "package sheet\n\nA1: 1\n"),
        ("out/calc/go/values.json", "{\"A1\": 1}"),
        ("in/sheet/style.yaml", "A1: bold\r\nB1: <i>\r\n"),
        ("in/csv/sheet.csv", "4,6,=A1+B1\n\"tea, green\",2\n"),
        ("in/csv/quoted.csv", "\"a\r\nb\",<c>\r\n\"d\ne\""),
        ("in/csv/nul.csv", "a\x00,b\n\"c\rd\"\n"),
        ("out/format/go/nul.go", "package x\x00\n// a\rb\n"),
        ("in/sheet/A1", "a <b> & c\n\n"),
        ("in/sheet/B1", "\n"),
    ] {
        let (f, why) = highlighted(name, data);
        let (lines, plain) =
            lines_in(name, data, None, lexers(name)).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert_eq!(plain, why, "{name}: why its lines are plain text");
        let mut n = data.matches('\n').count();
        if !data.ends_with('\n') {
            n += 1;
        }
        assert_eq!(lines.len(), n, "{name}'s lines: {lines:?}");
        for (i, l) in lines.iter().enumerate() {
            assert!(
                !l.contains('\n'),
                "{name}'s line {} has a line feed: {l:?}",
                i + 1
            );
        }
        let mut joined = lines.join("\n");
        if data.ends_with('\n') {
            joined.push('\n');
        }
        let (got, got_classes) = shown(&joined);
        let (want, want_classes) = shown(&f);
        assert_eq!(
            got, want,
            "{name}'s lines show one text, and highlight's file another"
        );
        for (i, b) in got.bytes().enumerate() {
            assert!(
                b == b'\n' || got_classes[i] == want_classes[i],
                "{name}'s lines put byte {i}, of {got:?}, in a span of class {:?}, and highlight's file in one of {:?}",
                got_classes[i],
                want_classes[i]
            );
        }
    }
    for name in ["in/csv/empty.csv", "in/sheet/empty"] {
        let got = lines_in(name, "", None, lexers(name)).unwrap();
        assert_eq!(
            got,
            (Vec::new(), String::new()),
            "{name}, empty: want no lines"
        );
    }
}

/// Go: TestHighlightCR. A file's lines are numbered by its line feeds, as
/// an inputs file's ranges count them, so a carriage return, alone or
/// before a line feed, starts no line, and shows as ␍, in its own span and
/// in no error token, since it is none.
#[test]
fn test_highlight_cr() {
    for (name, data) in [
        ("in/sheet/x.csv", "a,b\r\nc\rd\n"),
        ("in/sheet/q.csv", "\"a\rb\",\"c\r\nd\"\r\n"),
        ("out/calc/values.txt", "{\"A1\": 1,\r\n \"B1\": 2}\r\n"),
        ("in/sheet/A1", "a\r\n\rb\n\r"),
    ] {
        let (got, plain) = highlighted(name, data);
        assert!(plain.is_empty(), "{name}: {plain}");
        assert_eq!(
            got.matches(r#"<span class="ln">"#).count(),
            data.matches('\n').count() + usize::from(!data.ends_with('\n')),
            "{name}: numbered lines:\n{got}"
        );
        let mark = format!(r#"<span class="{CONTROL_CLASS}">␍</span>"#);
        assert!(
            !got.contains('\r') && got.matches(&mark).count() == data.matches('\r').count(),
            "{name}: carriage returns don't each show as ␍ in their own span:\n{got:?}"
        );
        assert!(
            !got.contains(&format!(
                r#"<span class="err"><span class="{CONTROL_CLASS}">"#
            )),
            "{name}: a carriage return shows as an error token:\n{got:?}"
        );
    }
}

/// Go: TestHighlightCRLF. A file with CRLF line ends highlights as its form
/// with LF ones does, each of its carriage returns shown as ␍ before its
/// line feed.
#[test]
fn test_highlight_crlf() {
    for (name, lf) in [
        ("in/x.csv", "a,b\nc,d\n"),
        ("in/q.csv", "\"a\nb\",c\n\"\"\"\"\n,\n"),
        ("in/app.txt", "key=value\nempty\n"),
    ] {
        let (lf_html, plain) = highlighted(name, lf);
        assert!(plain.is_empty(), "{name}: {plain}");
        let crlf = lf.replace('\n', "\r\n");
        let (crlf_html, plain) = highlighted(name, &crlf);
        assert!(plain.is_empty(), "{name} with CRLF line ends: {plain}");
        let (lf_text, lf_classes) = shown(&lf_html);
        let (crlf_text, crlf_classes) = shown(&crlf_html);
        assert_eq!(
            crlf_text,
            lf.replace('\n', "␍\n"),
            "{name} with CRLF line ends: want each carriage return as ␍ before its line feed"
        );
        let classes: Vec<&String> = crlf_classes
            .iter()
            .filter(|c| *c != CONTROL_CLASS)
            .collect();
        assert_eq!(
            crlf_classes.len() - classes.len(),
            "␍".len() * lf.matches('\n').count(),
            "{name}: bytes in spans of class {CONTROL_CLASS}, want each ␍'s"
        );
        assert!(
            lf_text == crlf_text.replace('␍', "")
                && classes
                    .iter()
                    .map(|c| c.as_str())
                    .eq(lf_classes.iter().map(String::as_str)),
            "{name} highlights with CRLF line ends unlike with LF ones:\n{crlf_html:?}\n{lf_html:?}"
        );
    }
}

/// The text a highlighted file shows, less its line numbers, and the
/// classes of the spans each byte of it is in, but a line's. Go: shown.
fn shown(h: &str) -> (String, Vec<String>) {
    let class = Regex::new(r#"class="([^"]*)""#).unwrap();
    let mut text = String::new();
    let mut classes = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut h = h;
    while !h.is_empty() {
        if h.starts_with("<span") {
            let end = h.find('>').unwrap();
            let cls = class
                .captures(&h[..end])
                .map_or(String::new(), |m| m[1].to_owned());
            stack.push(cls);
            h = &h[end + 1..];
        } else if let Some(rest) = h.strip_prefix("</span>") {
            stack.pop();
            h = rest;
        } else if h.starts_with('<') {
            h = &h[h.find('>').unwrap() + 1..];
        } else {
            let n = h.find('<').unwrap_or(h.len());
            let s = unescape(&h[..n]);
            h = &h[n..];
            if stack.iter().any(|c| c == "ln") {
                continue;
            }
            let spans: Vec<&str> = stack
                .iter()
                .map(String::as_str)
                .filter(|c| *c != "line" && *c != "cl")
                .collect();
            let cls = spans.join(" ");
            text.push_str(&s);
            classes.extend(std::iter::repeat_n(cls, s.len()));
        }
    }
    (text, classes)
}

/// Text with the character references chroma's HTML has, as Go's
/// html.UnescapeString reads them.
fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Go: TestHighlightGlyphs. A file that has the glyphs ␍ and ␀ shows them
/// as text, apart from a carriage return and a NUL, and from the
/// characters that stand in for them while the lexer runs.
#[test]
fn test_highlight_glyphs() {
    let class = format!(r#"class="{CONTROL_CLASS}""#);
    for name in ["in/a.txt", "in/a.csv"] {
        let (glyphs, plain) = highlighted(name, "press ␍ or ␀ \u{e000}\u{e001}\n");
        assert!(plain.is_empty(), "{name}: {plain}");
        let (bytes, plain) = highlighted(name, "press \r or \x00 \u{e000}\u{e001}\n");
        assert!(plain.is_empty(), "{name}: {plain}");
        assert!(
            !glyphs.contains(&class) && glyphs.contains("press ␍ or ␀ \u{e000}\u{e001}"),
            "{name}: the glyphs show as control characters:\n{glyphs:?}"
        );
        assert!(
            bytes.matches(&class).count() == 2 && bytes.contains("\u{e000}\u{e001}"),
            "{name}: a carriage return and a NUL don't each show marked, apart from the characters the file has:\n{bytes:?}"
        );
    }
}

/// Go: TestHighlightNUL. A NUL, which the page's HTML parser would drop,
/// shows as ␀ in its own span, in no token of the lexer's.
#[test]
fn test_highlight_nul() {
    for (name, data) in [
        ("in/csv/loop.csv", "=B1\x00,=A1\n"),
        ("in/csv/quoted.csv", "\"=B1\x00\",=A1\n"),
        ("out/calc/values.txt", "{\"A1\": 1}\x00\n"),
    ] {
        let (got, plain) = highlighted(name, data);
        assert!(plain.is_empty(), "{name}: {plain}");
        let (text, classes) = shown(&got);
        let i = text.find('␀');
        assert!(
            !got.contains('\0') && i.is_some_and(|i| classes[i] == CONTROL_CLASS),
            "{name}: the NUL doesn't show as ␀ in its own span alone:\n{got:?}"
        );
    }
}

/// How a bad lexer fails on every file: by panicking, by returning an
/// error, or by returning tokens that leave out the file's first
/// character, that add one before it, or that change its last.
#[derive(Clone, Copy)]
enum Fails {
    Panic,
    Error,
    Drop,
    Add,
    Swap,
}

/// A lexer that fails on every file of its extension. Go: badLexer.
struct BadLexer {
    name: &'static str,
    fails: Fails,
}

static BAD_PANIC: BadLexer = BadLexer {
    name: "badhcpanic",
    fails: Fails::Panic,
};
static BAD_ERROR: BadLexer = BadLexer {
    name: "badhcerror",
    fails: Fails::Error,
};
static BAD_DROP: BadLexer = BadLexer {
    name: "badhcdrop",
    fails: Fails::Drop,
};
static BAD_ADD: BadLexer = BadLexer {
    name: "badhcadd",
    fails: Fails::Add,
};
static BAD_SWAP: BadLexer = BadLexer {
    name: "badhcswap",
    fails: Fails::Swap,
};

/// One token of plain text, as an iterator of tokens.
fn one(value: String) -> Box<dyn Iterator<Item = Token>> {
    Box::new(std::iter::once(Token {
        ty: Type::Text,
        value,
    }))
}

impl Lexer for BadLexer {
    fn name(&self) -> &str {
        self.name
    }

    fn tokenise<'a>(
        &'a self,
        text: &'a str,
    ) -> Result<Box<dyn Iterator<Item = Token> + 'a>, String> {
        // Go's drop and swap leave out the file's first byte and change its
        // last. A string here can't start or end with part of a
        // character, so these do the same to a character, which for an
        // ASCII character is the same.
        let mut chars = text.chars();
        match self.fails {
            Fails::Panic => panic!("a lexer's bug"),
            Fails::Error => Err("a lexer's error".to_owned()),
            Fails::Drop => {
                chars.next();
                Ok(one(chars.as_str().to_owned()))
            }
            Fails::Add => Ok(one(format!("x{text}"))),
            Fails::Swap => {
                chars.next_back();
                Ok(one(format!("{}y", chars.as_str())))
            }
        }
    }
}

/// A lexer that never ends on a file of its extension: its tokens' first
/// never comes, and the thread it runs on waits until the tests end. Go:
/// hangLexer.
struct HangLexer;

impl Lexer for HangLexer {
    fn name(&self) -> &str {
        "hang"
    }

    fn tokenise<'a>(&'a self, _: &'a str) -> Result<Box<dyn Iterator<Item = Token> + 'a>, String> {
        Ok(Box::new(std::iter::from_fn(|| {
            loop {
                thread::park();
            }
        })))
    }
}

/// A lexer whose tokens' first, in its first call, sends on `entered` and
/// waits on `release`; it gives a token from each of its first four calls
/// and then ends, counting its calls. Go: stuckLexer.
struct StuckLexer {
    entered: Mutex<Sender<()>>,
    release: Mutex<Receiver<()>>,
    calls: AtomicUsize,
}

impl Lexer for StuckLexer {
    fn name(&self) -> &str {
        "stuck"
    }

    fn tokenise<'a>(&'a self, _: &'a str) -> Result<Box<dyn Iterator<Item = Token> + 'a>, String> {
        Ok(Box::new(std::iter::from_fn(move || {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 1 {
                self.entered.lock().unwrap().send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
            } else if n > 4 {
                return None;
            }
            Some(Token::new(Type::Text, "a"))
        })))
    }
}

/// Whether a file's HTML shows a text as plain text: each of its bytes, in
/// no token of a lexer's, but a carriage return or a NUL in its own span.
/// Go: plainText.
fn plain_text(h: &str, text: &str) -> bool {
    let (got, classes) = shown(h);
    got == text && classes.iter().all(|c| c.is_empty() || c == CONTROL_CLASS)
}

/// Go: TestHighlightFails. A file whose lexer panics, errs, or gives
/// tokens that differ from the file's text shows as plain text, and
/// highlight, lines, files and the page's files say why, naming the lexer.
#[test]
fn test_highlight_fails() {
    for ext in ["hcpanic", "hcerror", "hcdrop", "hcadd", "hcswap"] {
        let name = format!("out/calc/go/x.{ext}");
        let lexer = format!("the bad{ext} lexer");
        let f = highlight_in(&name, "a\n", Some(BOUND), lexers(&name), as_file);
        assert!(
            f.as_ref()
                .is_ok_and(|f| plain_text(&f.html, "a\n") && f.plain.contains(&lexer)),
            "{name}: {f:?}, want plain text and why, naming its lexer"
        );
        let l = lines_in(&name, "a\n", Some(BOUND), lexers(&name));
        assert!(
            l.as_ref()
                .is_ok_and(|(lines, plain)| *lines == ["a"] && plain.contains(&lexer)),
            "lines of {name}: {l:?}, want plain text and why, naming its lexer"
        );
        let mut m = Model {
            archives: vec![Archive {
                path: "testdata/sheet/a.txtar".to_owned(),
                sections: vec![Section {
                    name: name.clone(),
                    data: "a\n".to_owned(),
                    ..Section::default()
                }],
                ..Archive::default()
            }],
            ..Model::default()
        };
        let fs = files_in(&m, Some(BOUND), lexers).unwrap_or_else(|err| panic!("{name}: {err}"));
        let f = &fs["testdata/sheet/a.txtar"][&name];
        assert!(
            plain_text(&f.html, "a\n") && f.plain.contains(&format!("bad{ext}")),
            "files with {name}: {f:?}, want plain text and why"
        );
        m.matrix = Some(new_matrix(&m));
        let mut b = Vec::new();
        write_in(&mut b, &m, Some(BOUND), lexers).unwrap_or_else(|err| panic!("{name}: {err}"));
        let page = String::from_utf8(b).unwrap();
        let (_, after) = page
            .split_once(&format!(
                r#"<script type="application/json" id="{FILES_ID}">"#
            ))
            .unwrap();
        let (data, _) = after.split_once("</script>").unwrap();
        let written: BTreeMap<String, BTreeMap<String, File>> = serde_json::from_str(data)
            .unwrap_or_else(|err| panic!("the page's files with {name}: {err}"));
        let f = &written["testdata/sheet/a.txtar"][&name];
        assert!(
            plain_text(&f.html, "a\n") && f.plain.contains(&format!("bad{ext}")),
            "write with {name}: the page's file is {f:?}, want plain text and why"
        );
    }
}

/// Go: TestHighlightBound. Where a file's lexer doesn't end within the
/// bound, highlighting fails, saying it took longer, and so do the file's
/// lines and writing a page of the file's archive, which writes nothing.
#[test]
fn test_highlight_bound() {
    let bound = Some(Duration::from_millis(20));
    let name = "in/a.hchang";
    let want = "highlighting in/a.hchang with the hang lexer took longer than 20ms";
    let f = highlight_in(name, "a\rb\n", bound, lexers(name), as_file);
    assert!(
        f.as_ref().is_err_and(|err| err.to_string() == want),
        "{f:?}, want no file, and {want:?}"
    );
    let l = lines_in(name, "a\rb\n", bound, lexers(name));
    assert!(
        l.as_ref().is_err_and(|err| err.to_string() == want),
        "its lines: {l:?}, want none, and {want:?}"
    );
    let mut m = Model {
        archives: vec![Archive {
            path: "testdata/sheet/a.txtar".to_owned(),
            sections: vec![Section {
                name: "in/sheet/a.hchang".to_owned(),
                data: "a\n".to_owned(),
                ..Section::default()
            }],
            ..Archive::default()
        }],
        ..Model::default()
    };
    m.matrix = Some(new_matrix(&m));
    let mut b = Vec::new();
    let err = write_in(&mut b, &m, bound, lexers);
    assert!(
        err.as_ref().is_err_and(|err| err
            .to_string()
            .starts_with("testdata/sheet/a.txtar: highlighting in/sheet/a.hchang "))
            && b.is_empty(),
        "writing the page: {err:?}, and {} bytes written; want an error naming the archive, and none",
        b.len()
    );
}

/// Go: TestHighlightStops. Past the bound, a lexer's tokens are read no
/// more once it gives its next one, so what is rendered is the token it
/// gives then. The bound passes while the lexer's first call waits, and
/// the lexer would give four tokens in all.
#[test]
fn test_highlight_stops() {
    let (entered, on_entered) = mpsc::channel();
    let (release, on_release) = mpsc::channel();
    let lexer: &'static StuckLexer = Box::leak(Box::new(StuckLexer {
        entered: Mutex::new(entered),
        release: Mutex::new(on_release),
        calls: AtomicUsize::new(0),
    }));
    let (rendered, on_rendered) = mpsc::channel();
    let r = run(
        lexer,
        Arc::from("a"),
        1 << 20,
        |_| {
            on_entered.recv().unwrap();
            None
        },
        move |toks| {
            rendered.send(toks).unwrap();
            Ok(String::new())
        },
    );
    assert_eq!(r, Err(Fail::Late), "run");
    release.send(()).unwrap();
    let toks = on_rendered.recv().unwrap();
    let n = lexer.calls.load(Ordering::SeqCst);
    assert!(
        n == 1 && toks.len() == 1,
        "the lexer's tokens were read {n} times, and {} tokens were rendered; want 1 and 1",
        toks.len()
    );
}

/// Go: TestHighlightPlainUnbounded. A plain-text file, or one whose
/// extension has no lexer here, is plain text, which no lexer reads, so no
/// bound applies to it, and a plain-text file is never marked as plain
/// for a lexer's failing.
#[test]
fn test_highlight_plain_unbounded() {
    for name in ["in/sheet/A1", "in/a.hcnolexer", "out/calc/go/stdout.txt"] {
        let f = highlight_in(name, "a\rb\n", Some(Duration::ZERO), lexers(name), as_file);
        let want = if name.ends_with(".hcnolexer") {
            no_lexer(name)
        } else {
            String::new()
        };
        assert!(
            f.as_ref()
                .is_ok_and(|f| f.plain == want && plain_text(&f.html, "a␍b\n")),
            "{name}: {f:?}, want plain text, and {want:?}"
        );
    }
}

/// chroma's plaintext lexer under an extension of its own, so a file of it
/// is read by the lexer, as any other lexer's is: a run of characters but a
/// line feed, or a line feed, each as plain text. Go: plainLexer.
struct PlainLexer;

impl Lexer for PlainLexer {
    fn name(&self) -> &str {
        "plain"
    }

    fn tokenise<'a>(
        &'a self,
        text: &'a str,
    ) -> Result<Box<dyn Iterator<Item = Token> + 'a>, String> {
        let mut rest = text;
        Ok(Box::new(std::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let n = match rest.find('\n') {
                Some(0) => 1,
                Some(i) => i,
                None => rest.len(),
            };
            let (value, after) = rest.split_at(n);
            rest = after;
            Some(Token::new(Type::Text, value))
        })))
    }
}

/// Go: TestHighlightPlainAsLexed. A plain-text file, which no lexer reads,
/// has the HTML chroma's plaintext lexer would give it, with CRLFs, CRs,
/// NULs, a long line, no last line feed, and no text.
#[test]
fn test_highlight_plain_as_lexed() {
    let long = format!("{}\ny\n", "x".repeat(9000));
    for data in ["a\r\nb\n", "a\rb\x00c\n", &long, "no line feed", "\n\n", ""] {
        let plain = highlight_in("in/a.txt", data, Some(BOUND), lexers("in/a.txt"), as_file);
        let lexed = highlight_in(
            "in/a.hcplain",
            data,
            Some(BOUND),
            lexers("in/a.hcplain"),
            as_file,
        );
        assert!(
            matches!((&plain, &lexed), (Ok(p), Ok(l)) if l.plain.is_empty() && p.html == l.html),
            "{:?}: plain {plain:?}, lexed {lexed:?}, want the same HTML",
            &data[..data.len().min(20)]
        );
    }
}

/// A lexer that gives a file's text as one token, then empty tokens, `n` in
/// all. Go: countedLexer.
struct CountedLexer {
    n: usize,
}

impl Lexer for CountedLexer {
    fn name(&self) -> &str {
        "counted"
    }

    fn tokenise<'a>(
        &'a self,
        text: &'a str,
    ) -> Result<Box<dyn Iterator<Item = Token> + 'a>, String> {
        let first = std::iter::once(Token::new(Type::Punctuation, text));
        let empty = std::iter::repeat_n(Token::new(Type::Punctuation, ""), self.n - 1);
        Ok(Box::new(first.chain(empty)))
    }
}

/// Waits for a lexer for as long as it takes.
fn forever(rx: &Receiver<Result<String, String>>) -> Option<Result<String, String>> {
    rx.recv().ok()
}

/// Go: TestHighlightBudget. A lexer may give TOKEN_BUDGET tokens for each
/// byte of a file and TOKEN_BUDGET more, the empty file's among them; one
/// more, and the file shows as plain text, saying how many.
#[test]
fn test_highlight_budget() {
    for data in ["", "a\n", "a,b,c\n"] {
        let n = TOKEN_BUDGET * (data.len() + 1);
        let lexer: &'static CountedLexer = Box::leak(Box::new(CountedLexer { n }));
        let h = run(lexer, Arc::from(data), n, forever, |toks| {
            Ok(toks.iter().map(|t| t.value.as_str()).collect())
        });
        assert_eq!(
            h,
            Ok(data.to_owned()),
            "{data:?}, {n} tokens: want the file's text rendered"
        );
        let lexer: &'static CountedLexer = Box::leak(Box::new(CountedLexer { n: n + 1 }));
        let h = run(lexer, Arc::from(data), n, forever, |_| Ok(String::new()));
        let want = format!(
            "the counted lexer gave more than {n} tokens for the file's {} bytes, {TOKEN_BUDGET} for each byte and {TOKEN_BUDGET} more",
            data.len()
        );
        assert_eq!(h, Err(Fail::Why(want)), "{data:?}, {} tokens", n + 1);
    }
}

/// A lexer that adds a line feed before each character of the private use
/// area, such as one that stands for a carriage return or a NUL, as a
/// lexer of embedded languages can add one before a block's end. Go:
/// lfLexer.
struct LfLexer;

impl Lexer for LfLexer {
    fn name(&self) -> &str {
        "lf"
    }

    fn tokenise<'a>(
        &'a self,
        text: &'a str,
    ) -> Result<Box<dyn Iterator<Item = Token> + 'a>, String> {
        let mut b = String::new();
        for c in text.chars() {
            if ('\u{e000}'..='\u{f8ff}').contains(&c) {
                b.push('\n');
            }
            b.push(c);
        }
        Ok(one(b))
    }
}

/// Go: TestHighlightAddedLineFeed. A line feed a lexer adds before a lone
/// carriage return or a NUL is dropped, as one it adds anywhere else is.
#[test]
fn test_highlight_added_line_feed() {
    for (data, want) in [("a\rb", "a␍b"), ("a\x00b", "a␀b")] {
        let (got, plain) = highlighted("in/a.hclf", data);
        assert!(plain.is_empty(), "{data:?}: {plain}");
        assert_eq!(shown(&got).0, want, "{data:?} shows as");
    }
}

/// Go: TestHighlightWhere. Where tokens differ from a file, the reason the
/// file shows as plain text names the byte of the file, which a carriage
/// return of a CRLF, which the lexer doesn't read, and the characters that
/// stand in for a carriage return or a NUL, which are longer, would move.
#[test]
fn test_highlight_where() {
    for (name, data, want) in [
        (
            "in/a.hcswap",
            "a\r\n\x00\rb",
            "differ from the file at byte 5",
        ),
        ("in/a.hcdrop", "a\r\n", "end at byte 0 of the file's 3"),
        ("in/a.hcdrop", "\r\n\r\n", "end at byte 2 of the file's 4"),
        ("in/a.hcswap", "a\r", "differ from the file at byte 1"),
        ("in/a.hcswap", "a\x00", "differ from the file at byte 1"),
        ("in/a.hcswap", "\r\na\r", "differ from the file at byte 3"),
        ("in/a.hcswap", "\x00a\r", "differ from the file at byte 2"),
    ] {
        let (_, plain) = highlighted(name, data);
        assert!(
            plain.contains(want),
            "{name} of {data:?}: {plain:?}, want an error whose tokens {want}"
        );
    }
}

/// Go: TestLabel. A page's title names a revision by the name it was
/// given, unless that is its commit's hash, which names it by its subject,
/// and names the files on disk so.
#[test]
fn test_label() {
    let c = "8c1f0e2a9b7d4c3e5f6a1b2c3d4e5f6a7b8c9d0e";
    let rev = |name: &str, commit: &str, subject: &str| Rev {
        name: name.to_owned(),
        commit: commit.to_owned(),
        subject: subject.to_owned(),
    };
    for (r, want) in [
        (rev("HEAD~1", c, "Add a sheet"), "HEAD~1"),
        (rev("main", c, "Add a sheet"), "main"),
        (rev(c, c, "Add a sheet"), "Add a sheet"),
        (rev("8C1F0E2", c, "Add a sheet"), "Add a sheet"),
        (rev(&c[..7], c, ""), &c[..12]),
        // A name of hex digits that isn't the commit's hash is a name.
        (rev("deadbeef", c, "Add a sheet"), "deadbeef"),
        (rev("the working tree", "", ""), "the files on disk"),
    ] {
        assert_eq!(label(&r), want, "label({r:?})");
    }
}

/// Go: TestHeaderMark. The page's header has hypercase's mark, as it is,
/// before the element the page's script writes the header into, and the
/// page has the mark there alone, but for its icon's link, which has it as
/// a data URL.
#[test]
fn test_header_mark() {
    let mut b = Vec::new();
    write(&mut b, &Model::default()).unwrap();
    let page = String::from_utf8(b).unwrap();
    let want = format!(
        "\n<body>\n<header>{}<div id=\"top\"></div></header>\n",
        crate::internal::brand::SVG
    );
    assert!(
        page.contains(&want),
        "the page's body doesn't start with a header of the mark, then the element the script writes into:\n{}",
        &page[page.find("<body>").unwrap_or(0)..]
            .chars()
            .take(600)
            .collect::<String>()
    );
    assert_eq!(
        page.matches(crate::internal::brand::SVG).count(),
        1,
        "the page has the mark more than once, or not at all"
    );
}

/// Go: TestFiles. The files a page has are each variant's input files and
/// each hypercase's outputs, under out/ and via/, but its outcome and inputs
/// files; no other section, and none that isn't UTF-8 or that the loader
/// dropped. An inputs file a hypercase lists among its files, beside a hypercase the
/// run doesn't run, is one, though the loader drops it.
#[test]
fn test_files() {
    let section = |name: &str, data: &str, base64: bool, dropped: bool| Section {
        name: name.to_owned(),
        data: data.to_owned(),
        base64,
        dropped,
    };
    let sections = vec![
        section("in/sheet/A1", "1\n", false, false),
        section("gaps", "calc A gap (#1)\n", false, false),
        section("flaws", "malformed\n", false, false),
        section("out/calc/go/outcome", "passed\n", false, false),
        section(
            "out/calc/go/inputs",
            "stdout.txt\n  all inputs\n",
            false,
            false,
        ),
        section("out/calc/go/stdout.txt", "1\n", false, false),
        section(
            "out/calc/go/sub/outcome",
            "a file named outcome\n",
            false,
            false,
        ),
        section("via/import/go/sheet/A1", "1\n", false, false),
        section("variant/cycle/about", "A cycle.\n", false, false),
        section("variant/cycle/in/sheet/B1", "=A1\n", false, false),
        section("variant/cycle/delete", "sheet/C1\n", false, false),
        section(
            "variant/cycle/out/calc/go/error.txt",
            "cycle\n",
            false,
            false,
        ),
        section(
            "variant/cycle/out/calc/go/outcome",
            "failed\n",
            false,
            false,
        ),
        section(
            "variant/cycle/out/calc/go/failure",
            "calc missed the cycle\n",
            false,
            false,
        ),
        section("perturbation/looped/go/declined", "no cell\n", false, false),
        section("perturbation/renamed/go/in/sheet/A2", "1\n", false, false),
        section(
            "perturbation/renamed/go/via/import/go/sheet/A2",
            "1\n",
            false,
            false,
        ),
        section(
            "perturbation/renamed/go/out/calc/go/inputs",
            "stdout.txt\n  all inputs\n",
            false,
            true,
        ),
        section(
            "perturbation/renamed/go/out/calc/go/outcome",
            "skipped no formulas\n",
            false,
            false,
        ),
        section(
            "perturbation/renamed/go/out/import/go/inputs",
            "stdout.txt\n  all inputs\n",
            false,
            true,
        ),
        section("out/calc/go/data.bin", "AAEC", true, false),
        section("out/calc/go/dropped.txt", "x\n", false, true),
    ];
    // A hypercase of a test of the Go registries, as the loader builds it.
    let hypercase = |test: &str, files: &[&str]| {
        let id = TestId::new(test, LANG.go);
        Hypercase {
            test: id.to_string(),
            test_id: id,
            files: files.iter().map(|f| (*f).to_owned()).collect(),
            ..Hypercase::default()
        }
    };
    // The skipped calc hypercase of perturbation/renamed lists its inputs file;
    // no hypercase lists import's, nor the base's calc's, which ran.
    let rows = vec![
        Row {
            input: "sheet/a".to_owned(),
            id: HypercaseId::new("sheet", "a", &InputId::BASE, &TestId::ZERO),
            archive: "testdata/sheet/a.txtar".to_owned(),
            hypercases: vec![hypercase("calc", &["stdout.txt"])],
            ..Row::default()
        },
        Row {
            input: "sheet/a/perturbation/renamed/go".to_owned(),
            id: HypercaseId::new(
                "sheet",
                "a",
                &InputId::perturbation("renamed", LANG.go),
                &TestId::ZERO,
            ),
            archive: "testdata/sheet/a.txtar".to_owned(),
            prefix: "perturbation/renamed/go/".to_owned(),
            hypercases: vec![hypercase("calc", &["inputs"]), hypercase("import", &[])],
            ..Row::default()
        },
    ];
    let m = Model {
        corpora: vec![Corpus {
            rows,
            ..Corpus::default()
        }],
        archives: vec![Archive {
            path: "testdata/sheet/a.txtar".to_owned(),
            sections: sections.clone(),
            ..Archive::default()
        }],
        ..Model::default()
    };
    let fs = files(&m).unwrap();
    let got: Vec<&str> = sections
        .iter()
        .filter(|s| fs["testdata/sheet/a.txtar"].contains_key(&s.name))
        .map(|s| s.name.as_str())
        .collect();
    let want = [
        "in/sheet/A1",
        "out/calc/go/stdout.txt",
        "out/calc/go/sub/outcome",
        "via/import/go/sheet/A1",
        "variant/cycle/in/sheet/B1",
        "variant/cycle/out/calc/go/error.txt",
        "variant/cycle/out/calc/go/failure",
        "perturbation/renamed/go/in/sheet/A2",
        "perturbation/renamed/go/via/import/go/sheet/A2",
        "perturbation/renamed/go/out/calc/go/inputs",
    ];
    assert_eq!(got, want, "the page's files");
    assert_eq!(
        fs["testdata/sheet/a.txtar"].len(),
        want.len(),
        "the page's files"
    );
}

/// Go: TestCSS. The dark style's rules apply under the page's dark theme
/// alone, after a rule that takes every token back to the text's color and
/// background, so no light rule colors a token the dark style leaves
/// alone, as the light style's color of an error token; neither style
/// gives a file or a token a background, which shades a delta alone, but a
/// diff's inserted and deleted lines; and the marks of a carriage return
/// and a NUL are muted.
#[test]
fn test_css() {
    let css = css();
    let (light, dark) = css
        .split_once("@media (prefers-color-scheme: dark) {\n")
        .unwrap_or_else(|| panic!("the style sheet has no dark theme:\n{css}"));
    let scope = r#":root:not([data-theme="light"]) "#;
    let lines: Vec<&str> = dark
        .strip_suffix("}\n")
        .unwrap_or(dark)
        .split('\n')
        .collect();
    assert_eq!(
        lines[0],
        format!(
            "{scope}.chroma span {{ color: inherit; background: none; font-weight: inherit; font-style: inherit; }}"
        ),
        "the dark theme doesn't start by taking tokens back to the text's color and background"
    );
    let first_line = |s: &str| s.split('\n').next().unwrap_or("").to_owned();
    assert!(
        light
            .find(".chroma .err {")
            .is_some_and(|i| first_line(&light[i..]).contains("color")),
        "the light style no longer gives an error token a color, which the dark theme's first rule takes away:\n{light}"
    );
    for l in &lines {
        assert!(
            l.is_empty() || l.starts_with(scope),
            "a dark rule applies outside the dark theme: {l:?}"
        );
    }
    assert!(
        !light.contains(scope),
        "a light rule is scoped to the dark theme:\n{light}"
    );
    for l in css.split('\n') {
        let sel = l.split_once(" {").map_or(l, |(sel, _)| sel);
        assert!(
            !l.contains("background-color") || sel.ends_with(" .gi") || sel.ends_with(" .gd"),
            "a style gives a file or a token a background, which shades a delta alone: {l:?}"
        );
    }
    assert!(
        light
            .find(".chroma .gi {")
            .is_some_and(|i| first_line(&light[i..]).contains("background-color")),
        "the light style no longer shades a diff's inserted lines:\n{light}"
    );
    assert!(
        light.contains(".chroma .k {") && dark.contains(&format!("{scope}.chroma .k {{")),
        "a style's keyword rule is missing:\n{css}"
    );
    // A page that has the style sheet without the view's own, as the
    // tutorial's site does, shows the marks muted too.
    assert!(
        light.contains(&format!(
            ".chroma span.{CONTROL_CLASS} {{ color: var(--muted) !important; }}\n"
        )),
        "the style sheet doesn't mute the marks of a carriage return and a NUL:\n{css}"
    );
}

/// The Rust tree, `rust/`.
fn rust_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Go: readArchives. The .txtar files of `fsys`, by their slash paths, in
/// lexical order, with their bytes. It passes over .git, .claude, where
/// other checkouts are, and whatever a .gitignore in the tree ignores: a
/// build's output, whose files the build writes and removes while a test
/// reads, and which the walk never opens. Only the tree's own .gitignore
/// files count, what the repository declares, never .git/info/exclude or a
/// user's excludes. Of a .gitignore, it reads the two forms of a line this
/// repository uses: a path from the file's directory, /<path>, or /<path>/
/// for a directory only, and a name, ignored at any depth below it. Any
/// other line is an error, never a pattern misread.
fn read_archives(fsys: &dyn jenny::fs::Fs) -> Result<Vec<(String, Vec<u8>)>, jenny::Error> {
    use jenny::fs::{Step, base, join, walk_dir};
    let mut out = Vec::new();
    let mut any_paths = std::collections::BTreeSet::new();
    let mut dir_paths = std::collections::BTreeSet::new();
    // Each ignored name, with the directory of its .gitignore.
    let mut names: Vec<(String, String)> = Vec::new();
    walk_dir(fsys, ".", &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry for a path the walk read");
        let ignored = any_paths.contains(p)
            || d.is_dir() && dir_paths.contains(p)
            || names.iter().any(|(dir, name)| {
                name == base(p) && (dir == "." || p.starts_with(&format!("{dir}/")))
            });
        if p != "." && ignored {
            return Ok(if d.is_dir() {
                Step::SkipDir
            } else {
                Step::Continue
            });
        }
        if d.is_dir() {
            if d.name() == ".git" || d.name() == ".claude" {
                return Ok(Step::SkipDir);
            }
            let file = join(&[p, ".gitignore"]);
            let rules = match fsys.read_file(&file) {
                Ok(rules) => rules,
                Err(err) if err.is_not_exist() => return Ok(Step::Continue),
                Err(err) => return Err(err),
            };
            for line in String::from_utf8_lossy(&rules).split('\n') {
                let (rest, anchored) = line.strip_prefix('/').map_or((line, false), |r| (r, true));
                let (rest, dir_only) = rest.strip_suffix('/').map_or((rest, false), |r| (r, true));
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if rest.is_empty()
                    || rest.contains([' ', '\t', '\r', '*', '?', '[', ']', '\\', '!'])
                    || !anchored && line.contains('/')
                {
                    return Err(jenny::Error::new(format!(
                        "{file}: {} is no line read_archives reads: it reads /<path>, /<path>/ and a name with no slash, none with whitespace or any of * ? [ ] \\ !",
                        jenny::quote::quote(line)
                    )));
                }
                if anchored && dir_only {
                    dir_paths.insert(join(&[p, rest]));
                } else if anchored {
                    any_paths.insert(join(&[p, rest]));
                } else {
                    names.push((p.to_owned(), rest.to_owned()));
                }
            }
            return Ok(Step::Continue);
        }
        if p.ends_with(".txtar") {
            out.push((p.to_owned(), fsys.read_file(p)?));
        }
        Ok(Step::Continue)
    })?;
    Ok(out)
}

/// Go: vanishing. A tree whose listings name directories, `gone`, that are
/// no longer there when a reader opens them, as a build's are when the
/// build removes them.
struct Vanishing {
    fsys: jenny::fs::MapFs,
    gone: &'static [&'static str],
}

impl jenny::fs::Fs for Vanishing {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, jenny::Error> {
        self.fsys.read_file(path)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<jenny::fs::DirEntry>, jenny::Error> {
        if self.gone.contains(&path) {
            return Err(jenny::fs::PathError::new("open", path, jenny::fs::NotExist).into());
        }
        self.fsys.read_dir(path)
    }

    fn stat(&self, path: &str) -> Result<jenny::fs::FileInfo, jenny::Error> {
        self.fsys.stat(path)
    }
}

/// Go: TestReadArchives. [`read_archives`] reads a tree's archives but
/// those in .git, in .claude, and in what its .gitignore files ignore: an
/// anchored path, file or directory; an anchored path with a trailing
/// slash, a directory only, so a file of that name is read; and a name, at
/// any depth below its .gitignore and nowhere else, not even in a
/// directory the walk reaches after it. It never opens an ignored
/// directory, so a directory a build removes there, as rustc removes its
/// temporary ones, is nothing to it. One removed elsewhere fails it, as
/// does a .gitignore line of a form it doesn't read.
#[test]
fn test_read_archives() {
    let tree = |toy_ignore: &str| -> jenny::fs::MapFs {
        [
            (".gitignore", "# Build output.\n.hypercase.lock\n/walkthrough/site/public/\n/rust/target/\n/drop.txtar\n/kept.txtar/\nskip.txtar\n"),
            ("drop.txtar", "drop"),
            ("kept.txtar", "kept"),
            ("skip.txtar", "skip"),
            ("sub/deep/skip.txtar", "skip"),
            ("zoo/local.txtar", "local"),
            ("toy/x/local.txtar", "local"),
            ("a.txtar", "a"),
            ("sub/b.txtar", "b"),
            ("sub/c.txt", "c"),
            (".git/d.txtar", "d"),
            (".claude/worktrees/x/e.txtar", "e"),
            ("rust/target/debug/deps/rustc1XVjWR/f.txtar", "f"),
            ("rust/target/g.txtar", "g"),
            ("walkthrough/site/public/h.txtar", "h"),
            ("walkthrough/site/public.txtar", "i"),
            ("toy/.gitignore", toy_ignore),
            ("toy/target/tmp/j.txtar", "j"),
            ("target/k.txtar", "k"),
            ("toy/testdata/.hypercase.lock", "l"),
        ]
        .into_iter()
        .map(|(p, d)| (p.to_owned(), d.as_bytes().to_vec()))
        .collect()
    };
    let toy_ignore = "/target\nlocal.txtar\n";
    let got = read_archives(&Vanishing {
        fsys: tree(toy_ignore),
        gone: &["rust/target/debug/deps/rustc1XVjWR"],
    })
    .unwrap();
    let got: Vec<(&str, &str)> = got
        .iter()
        .map(|(p, d)| (p.as_str(), std::str::from_utf8(d).unwrap()))
        .collect();
    let want = [
        ("a.txtar", "a"),
        ("kept.txtar", "kept"),
        ("sub/b.txtar", "b"),
        ("target/k.txtar", "k"),
        ("walkthrough/site/public.txtar", "i"),
        ("zoo/local.txtar", "local"),
    ];
    assert_eq!(got, want, "read_archives read");
    let err = read_archives(&Vanishing {
        fsys: tree(toy_ignore),
        gone: &["sub"],
    })
    .expect_err("read_archives of a tree whose sub is gone when it opens it read it");
    assert!(
        err.is_not_exist(),
        "read_archives of a tree whose sub is gone when it opens it gave the error {err}, want one that says it doesn't exist"
    );
    for line in ["*.log", "!keep", "a/b", "/", "/a b", "/a*/"] {
        let want = format!(
            "toy/.gitignore: {} is no line read_archives reads",
            jenny::quote::quote(line)
        );
        match read_archives(&tree(&format!("{line}\n"))) {
            Err(err) if err.to_string().starts_with(&want) => {}
            other => panic!(
                "read_archives with the .gitignore line {line:?} gave {other:?}, want an error that begins {want:?}"
            ),
        }
    }
}

/// Go: TestTokenBudgetCorpora. No file of an archive in the repository's
/// working tree that its .gitignore files don't ignore, Go's corpora and
/// the Rust toy's, that a lexer reads comes near [`TOKEN_BUDGET`]: each
/// gives at most one token for each of its bytes and one more, a quarter of
/// the budget. It reads the archives [`read_archives`] reads.
#[test]
fn test_token_budget_corpora() {
    let root = rust_dir().join("..");
    let root = root.to_str().expect("a UTF-8 path");
    let archives = read_archives(&jenny::fs::dir_fs(root)).unwrap();
    let mut lexed = 0;
    for (p, data) in archives {
        for f in txtar::parse(&data).files {
            let Lexing::Lexer(lexer) = lexer_for(&f.name) else {
                continue;
            };
            if !is_file(&f.name) {
                continue;
            }
            let text = String::from_utf8_lossy(&f.data);
            let it = lexer.tokenise(&text).unwrap_or_else(|err| {
                panic!("{}: {}: {err}", p, f.name);
            });
            let n = it.take(TOKEN_BUDGET * (f.data.len() + 1) + 1).count();
            assert!(
                n <= f.data.len() + 1,
                "{}: {} gives {n} tokens for its {} bytes, more than one for each byte and one more",
                p,
                f.name,
                f.data.len()
            );
            lexed += 1;
        }
    }
    assert!(
        lexed > 0,
        "no archive in the repository has a file a lexer reads"
    );
}

/// What `page/testdata/chroma.go` writes of Go's highlighting.
#[derive(Deserialize)]
struct Golden {
    files: Vec<GoldenFile>,
    lexed: Vec<GoldenLexing>,
}

/// A file's highlighting, as Go's page.Highlight and page.Lines give it.
#[derive(Deserialize)]
struct GoldenFile {
    name: String,
    data: String,
    html: String,
    plain: String,
    lines: Option<Vec<String>>,
}

/// The tokens chroma's CSV lexer gives for a text, each its type's name in
/// Go and its text.
#[derive(Deserialize)]
struct GoldenLexing {
    data: String,
    tokens: Vec<(String, String)>,
}

/// Go's highlighting, from `page/testdata/highlight.json`.
fn golden() -> Golden {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/internal/view/page/testdata/highlight.json");
    let data = std::fs::read(&p).unwrap_or_else(|err| panic!("{}: {err}", p.display()));
    serde_json::from_slice(&data).unwrap_or_else(|err| panic!("{}: {err}", p.display()))
}

/// A plain-text file's HTML and lines, and a CSV file's, are Go's, byte for
/// byte, for inputs that reach each rule of chroma's plaintext and CSV
/// lexers, and each of the ways the page shows a carriage return and a
/// NUL.
#[test]
fn test_highlight_as_go() {
    let g = golden();
    assert!(!g.files.is_empty(), "highlight.json has no files");
    for f in &g.files {
        let short: String = f.data.chars().take(40).collect();
        let got = highlight(&f.name, &f.data).unwrap_or_else(|err| panic!("{}: {err}", f.name));
        assert_eq!(
            got,
            File {
                html: f.html.clone(),
                plain: f.plain.clone()
            },
            "{} of {short:?}: highlight",
            f.name
        );
        let got = lines(&f.name, &f.data).unwrap_or_else(|err| panic!("{}: {err}", f.name));
        assert_eq!(
            got,
            (f.lines.clone().unwrap_or_default(), f.plain.clone()),
            "{} of {short:?}: lines",
            f.name
        );
    }
}

/// The CSV lexer's tokens are chroma's, before they are coalesced, for
/// texts with the carriage returns the page never gives it.
#[test]
fn test_csv_tokens_as_go() {
    let g = golden();
    assert!(!g.lexed.is_empty(), "highlight.json has no lexings");
    let go_name = |ty: Type| match ty {
        Type::Text => "Text",
        Type::Error => "Error",
        Type::Punctuation => "Punctuation",
        Type::String => "LiteralString",
        Type::StringDouble => "LiteralStringDouble",
        Type::StringEscape => "LiteralStringEscape",
    };
    for l in &g.lexed {
        let got: Vec<(String, String)> = CSV
            .tokenise(&l.data)
            .unwrap()
            .map(|t| (go_name(t.ty).to_owned(), t.value))
            .collect();
        assert_eq!(got, l.tokens, "the tokens of {:?}", l.data);
    }
}

/// The page of the sheets toy's step 11 model, as Go's view writes it to
/// `testdata/sheets-view.json`, is Go's page of it,
/// `testdata/sheets-view.html`, byte for byte: its title, its style sheets,
/// the model and its files, as JSON, and its script. Both are read from the
/// Go tree, as the page's script and style sheet are, so a change that Go's
/// page makes with its golden is one the port's page makes too.
#[test]
fn test_page_as_go() {
    let dir = rust_dir().join("../cmd/hypercase/testdata");
    let json = std::fs::read(dir.join("sheets-view.json")).unwrap();
    let m: Model = serde_json::from_slice(&json).unwrap();
    assert!(
        m.json() == json,
        "the model read from sheets-view.json doesn't write it back"
    );
    let want = std::fs::read(dir.join("sheets-view.html")).unwrap();
    let mut got = Vec::new();
    write(&mut got, &m).unwrap();
    if got != want {
        let at = got.iter().zip(&want).take_while(|(a, b)| a == b).count();
        let around = |b: &[u8]| {
            String::from_utf8_lossy(&b[at.saturating_sub(200)..(at + 200).min(b.len())])
                .into_owned()
        };
        panic!(
            "the page differs from sheets-view.html at byte {at} of {} (golden {}):\ngot:\n{}\nwant:\n{}",
            got.len(),
            want.len(),
            around(&got),
            around(&want)
        );
    }
}

/// Every kind of change the view's model gives a member has a symbol in the
/// `KINDS` object of the page's script, which is Go's page.js, so none
/// shows as `?`. The script knows a kind by its name, which the model has
/// to give as Go's does. The test reads only that object, since the script
/// names some kinds elsewhere too, as the to-do view does. Not in Go's
/// tests.
#[test]
fn test_page_kinds() {
    const START: &str = "const KINDS = {";
    let symbols = SCRIPT
        .find(START)
        .and_then(|at| {
            let rest = &SCRIPT[at + START.len()..];
            rest.find("};").map(|end| &rest[..end])
        })
        .expect("the page's script has no `const KINDS = {`, or no `};` after it");
    for k in KINDS {
        let key = if k.contains(' ') {
            format!("'{k}': ")
        } else {
            format!(" {k}: ")
        };
        assert!(
            symbols.contains(&key),
            "the KINDS of the page's script have no symbol for the kind {k:?}"
        );
    }
}
