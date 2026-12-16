// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The regular expressions of a project's issue link patterns, which the Go
//! implementation compiles with Go's package regexp. Here the regex crate
//! compiles them. Its syntax is RE2's, as Go's is, but its `\d`, `\s`, `\w`,
//! `\b` and `\B` are Unicode's where Go's are ASCII's, so this gives them
//! Go's meaning: `[0-9]`, `[\t\n\f\r ]`, `[0-9A-Za-z_]`, the boundary
//! between a character of `\w` and one that isn't, and its opposite.
//!
//! A pattern with a group that has no closing `)` is refused with Go's
//! error, ``error parsing regexp: missing closing ): `sheets#(\d+` ``, and
//! so is `(?`, where Go's error is `invalid or unsupported Perl syntax`.
//! Every other error has the regex crate's words in that form, with the
//! part of the pattern the regex crate names, or the whole pattern where it
//! names none: ``error parsing regexp: unopened group: `)` ``, where Go's
//! reads ``unexpected ): `)` ``.
//!
//! Beyond the errors, the two read these patterns differently:
//!
//! - The regex crate takes what Go refuses: a repetition of a repetition,
//!   as `x**`; a repeat count over 1000; the flags `x`, `u` and `R`; a group
//!   name of more than ASCII letters, digits and underscores, as
//!   `(?P<a.b>x)`; the escapes `\u` and `\U`; the Unicode classes
//!   `\p{sc=Greek}` and `\p{Alphabetic}`; and the classes `[[:foo:]]` and
//!   `[a--b]`.
//! - Go takes what the regex crate refuses: an octal escape, as `\141`;
//!   `\p{^Greek}`, which is `\P{Greek}`; a `{` that starts no repeat count,
//!   as in `a{` and `a{,5}`, which is text; `\Q...\E`; a flag given twice,
//!   as `(?i-i)`; two groups of one name; a group name that starts with a
//!   digit; a class that starts a range, as `[\d-z]`; the class `[[]`; and
//!   the escape of a surrogate, as `\x{D800}`.
//! - They match otherwise: `\<` and `\>` are the start and the end of a
//!   word to the regex crate, and the characters `<` and `>` to Go;
//!   `\b{start}`, `\b{end}`, `\b{start-half}` and `\b{end-half}` are kinds
//!   of word boundary to the regex crate, and `\b` before the text
//!   `{start}` and so on to Go; Go reads `a{01}` as text, where the regex
//!   crate reads a count; a class's `&&` and `~~` are operators to the regex
//!   crate and characters to Go; a group repeated `{0}` times that is its
//!   pattern's last is none of its groups to the regex crate; a byte that
//!   isn't UTF-8 is matched by no class, `.` or `\x{FFFD}`, where Go's
//!   match it as U+FFFD; and a match of no text may fall inside a
//!   character's UTF-8, as `x*` and `\B` do in `é`, where Go's fall between
//!   characters.
//!
//! A URL template is expanded as the regex crate expands it, which is as
//! Go's `Regexp.Expand` expands `$1`, `${1}`, `$name` and `${name}`. They
//! differ on `$01`, `${01}` and `${+1}`, which are group 1 to the regex
//! crate and a group of that name to Go, so nothing; on a name that isn't
//! ASCII, as `$名`, which the regex crate leaves as it is and Go reads as a
//! name, so nothing; and on braces around more than letters, digits and
//! underscores, as `${}` and `${a-b}`, which the regex crate reads as a
//! name, so nothing, and Go leaves as they are.

use std::error::Error as StdError;
use std::fmt;

use regex::bytes::Regex;
use regex_syntax::ast::{
    self, Assertion, AssertionKind, Ast, ClassBracketed, ClassPerl, ClassPerlKind, ClassSet,
    ClassSetItem, ClassSetRange, ClassSetUnion, Flag, Flags, FlagsItem, FlagsItemKind, Group,
    GroupKind, HexLiteralKind, Literal, LiteralKind, Span,
};

/// A compiled pattern.
#[derive(Clone, Debug)]
pub(crate) struct Pattern(Regex);

/// Why a pattern is not a regular expression. It prints in the form of Go's
/// regexp.Compile error: `error parsing regexp: {what}: `{expr}``.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    /// What is wrong: Go's words for a group with no closing `)`, "missing
    /// closing )", and the regex crate's for the rest.
    what: String,
    /// The part of the pattern that is wrong: all of it for a group with no
    /// closing `)`, as in Go's error, and where the regex crate names no
    /// part.
    expr: String,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "error parsing regexp: {}: `{}`", self.what, self.expr)
    }
}

impl StdError for SyntaxError {}

/// The pattern p, compiled, or why it is not a regular expression.
pub(crate) fn compile(p: &str) -> Result<Pattern, SyntaxError> {
    let mut parsed = ast::parse::Parser::new().parse(p).map_err(|e| {
        if *e.kind() == ast::ErrorKind::GroupUnclosed {
            SyntaxError {
                what: "missing closing )".to_owned(),
                expr: p.to_owned(),
            }
        } else {
            error(p, e.kind(), e.span())
        }
    })?;
    asciify(&mut parsed);
    // The translation finds the errors the parser doesn't, such as a
    // Unicode class with no such name. A bytes regex translates without
    // requiring UTF-8 matches.
    regex_syntax::hir::translate::TranslatorBuilder::new()
        .utf8(false)
        .build()
        .translate(p, &parsed)
        .map_err(|e| error(p, e.kind(), e.span()))?;
    let mut printed = String::new();
    ast::print::Printer::new()
        .print(&parsed, &mut printed)
        .expect("printing to a String doesn't fail");
    let re = Regex::new(&printed).map_err(|e| SyntaxError {
        what: e.to_string(),
        expr: p.to_owned(),
    })?;
    Ok(Pattern(re))
}

/// The regex crate's error what, at the span sp of p: the span's text, or
/// all of p where the span is empty.
fn error(p: &str, what: &impl fmt::Display, sp: &Span) -> SyntaxError {
    let expr = match &p[sp.start.offset..sp.end.offset] {
        "" => p,
        text => text,
    };
    SyntaxError {
        what: what.to_string(),
        expr: expr.to_owned(),
    }
}

/// The ASCII class that Go gives the Perl class of kind, as class items.
fn perl_items(kind: &ClassPerlKind, sp: Span) -> Vec<ClassSetItem> {
    let lit = |c: char| Literal {
        span: sp,
        kind: LiteralKind::HexFixed(HexLiteralKind::X),
        c,
    };
    let range = |a: char, b: char| {
        ClassSetItem::Range(ClassSetRange {
            span: sp,
            start: lit(a),
            end: lit(b),
        })
    };
    match kind {
        ClassPerlKind::Digit => vec![range('0', '9')],
        ClassPerlKind::Space => ['\t', '\n', '\x0c', '\r', ' ']
            .into_iter()
            .map(|c| ClassSetItem::Literal(lit(c)))
            .collect(),
        ClassPerlKind::Word => vec![
            range('0', '9'),
            range('A', 'Z'),
            ClassSetItem::Literal(lit('_')),
            range('a', 'z'),
        ],
    }
}

/// The bracketed class that is the Perl class c, as Go defines it.
fn perl_class(c: &ClassPerl) -> ClassBracketed {
    ClassBracketed {
        span: c.span,
        negated: c.negated,
        kind: ClassSet::Item(ClassSetItem::Union(ClassSetUnion {
            span: c.span,
            items: perl_items(&c.kind, c.span),
        })),
    }
}

/// The word boundary x, Go's: ASCII's, in a group that turns Unicode off.
fn ascii_boundary(x: &Assertion) -> Ast {
    let flag = |kind| FlagsItem { span: x.span, kind };
    Ast::Group(Box::new(Group {
        span: x.span,
        kind: GroupKind::NonCapturing(Flags {
            span: x.span,
            items: vec![
                flag(FlagsItemKind::Negation),
                flag(FlagsItemKind::Flag(Flag::Unicode)),
            ],
        }),
        ast: Box::new(Ast::Assertion(Box::new(x.clone()))),
    }))
}

/// Gives each Perl class, `\b` and `\B` in a Go's meaning: ASCII's.
fn asciify(a: &mut Ast) {
    match a {
        Ast::ClassPerl(c) => *a = Ast::ClassBracketed(Box::new(perl_class(c))),
        Ast::ClassBracketed(c) => asciify_set(&mut c.kind),
        Ast::Assertion(x)
            if matches!(
                x.kind,
                AssertionKind::WordBoundary | AssertionKind::NotWordBoundary
            ) =>
        {
            *a = ascii_boundary(x);
        }
        Ast::Repetition(r) => asciify(&mut r.ast),
        Ast::Group(g) => asciify(&mut g.ast),
        Ast::Alternation(alt) => alt.asts.iter_mut().for_each(asciify),
        Ast::Concat(c) => c.asts.iter_mut().for_each(asciify),
        _ => {}
    }
}

/// [`asciify`] of a class's set.
fn asciify_set(s: &mut ClassSet) {
    match s {
        ClassSet::Item(item) => asciify_item(item),
        ClassSet::BinaryOp(op) => {
            asciify_set(&mut op.lhs);
            asciify_set(&mut op.rhs);
        }
    }
}

/// [`asciify`] of an item of a class's set.
fn asciify_item(item: &mut ClassSetItem) {
    match item {
        ClassSetItem::Perl(c) if c.negated => {
            *item = ClassSetItem::Bracketed(Box::new(perl_class(c)));
        }
        ClassSetItem::Perl(c) => {
            *item = ClassSetItem::Union(ClassSetUnion {
                span: c.span,
                items: perl_items(&c.kind, c.span),
            });
        }
        ClassSetItem::Bracketed(b) => asciify_set(&mut b.kind),
        ClassSetItem::Union(u) => u.items.iter_mut().for_each(asciify_item),
        _ => {}
    }
}

impl Pattern {
    /// The bounds of each successive match in s that overlaps no earlier
    /// one, and of each group in it, by index: `None` for a group that
    /// matched nothing.
    pub(crate) fn matches(&self, s: &[u8]) -> Vec<Vec<Option<(usize, usize)>>> {
        self.0
            .captures_iter(s)
            .map(|caps| {
                caps.iter()
                    .map(|m| m.map(|m| (m.start(), m.end())))
                    .collect()
            })
            .collect()
    }

    /// Appends template to dst, with each `$name` or `${name}` in it
    /// replaced by the text of src that the group of that name or number
    /// matched, in the match of src whose bounds and groups' are groups, as
    /// [`Pattern::matches`] gives them. It expands as the regex crate's
    /// `Captures::expand` does, which needs the match's captures: it finds
    /// them again from where the match starts, which finds the same match,
    /// since no match starts between there and the earlier match.
    pub(crate) fn expand(
        &self,
        dst: &mut Vec<u8>,
        template: &str,
        src: &[u8],
        groups: &[Option<(usize, usize)>],
    ) {
        let (start, _) = groups[0].expect("a match has bounds");
        let caps = self
            .0
            .captures_at(src, start)
            .expect("a match is found again from where it starts");
        caps.expand(template.as_bytes(), dst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bounds of each match of p in s and of its groups, as Go prints
    /// what `FindAllSubmatchIndex` gives with `%v`, or p's error.
    fn bounds(p: &str, s: &[u8]) -> String {
        let pat = match compile(p) {
            Ok(pat) => pat,
            Err(e) => return e.to_string(),
        };
        let found: Vec<String> = pat
            .matches(s)
            .iter()
            .map(|m| {
                let groups: Vec<String> = m
                    .iter()
                    .flat_map(|g| match g {
                        Some((a, b)) => [a.to_string(), b.to_string()],
                        None => ["-1".to_owned(), "-1".to_owned()],
                    })
                    .collect();
                format!("[{}]", groups.join(" "))
            })
            .collect();
        format!("[{}]", found.join(" "))
    }

    /// A group with no closing `)` is refused with Go's error; every other
    /// error has the regex crate's words in Go's form. Each want is ours,
    /// and each go is what Go's regexp.Compile gives.
    #[test]
    fn errors() {
        let mut bad = Vec::new();
        for (p, want, go) in [
            (
                r"sheets#(\d+",
                r"missing closing ): `sheets#(\d+`",
                r"missing closing ): `sheets#(\d+`",
            ),
            ("(", "missing closing ): `(`", "missing closing ): `(`"),
            (
                "(?P<a>",
                "missing closing ): `(?P<a>`",
                "missing closing ): `(?P<a>`",
            ),
            (
                "(?",
                "missing closing ): `(?`",
                "invalid or unsupported Perl syntax: `(?`",
            ),
            ("a)", "unopened group: `)`", "unexpected ): `a)`"),
            (
                r"\p{Foo}",
                r"Unicode property not found: `\p{Foo}`",
                r"invalid character class range: `\p{Foo}`",
            ),
            // The regex crate names no part of the pattern.
            (
                "(?P<>x)",
                "empty capture group name: `(?P<>x)`",
                "invalid named capture: `(?P<>`",
            ),
        ] {
            let got = compile(p).map(|_| ()).map_err(|e| e.to_string());
            if got != Err(format!("error parsing regexp: {want}")) {
                bad.push(format!(
                    "compile({p:?}) = {got:?}, want {want:?} (Go: {go:?})"
                ));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// `\d`, `\s`, `\w`, `\b` and `\B` are ASCII's, as Go's are, in a class
    /// or out of one; a class of letters ignoring case folds as Unicode
    /// does, as Go's does. Each want is what Go gives.
    #[test]
    fn ascii_classes() {
        let mut bad = Vec::new();
        for (p, s, want) in [
            (r"#\d+", "#12 #٣ #4".as_bytes(), "[[0 3] [8 10]]"),
            (r"a\Db", "aéb a1b".as_bytes(), "[[0 4]]"),
            (r"\w+", "é ab_9".as_bytes(), "[[3 7]]"),
            (r"[\w-]+", "é a-b".as_bytes(), "[[3 6]]"),
            (r"x[^\d]", "x1 xé".as_bytes(), "[[3 6]]"),
            (r"[\D]", b"1a", "[[1 2]]"),
            (r"[^\W]", "é_".as_bytes(), "[[2 3]]"),
            (r"\W", "é".as_bytes(), "[[0 2]]"),
            (r"\s", "\u{a0} \u{b}".as_bytes(), "[[2 3]]"),
            (r"[\S]", "\u{a0}".as_bytes(), "[[0 2]]"),
            (r"\bsheets#\d+\b", "ésheets#3".as_bytes(), "[[2 10]]"),
            (r"\Bb", "éb ab".as_bytes(), "[[5 6]]"),
            (r"\b", b"a b", "[[0 0] [1 1] [2 2] [3 3]]"),
            (r"\b", b"\xffa", "[[1 1] [2 2]]"),
            (r"(?i)\w", "ſ".as_bytes(), "[[0 2]]"),
            (r"(?i)k", "\u{212a}".as_bytes(), "[[0 3]]"),
        ] {
            let got = bounds(p, s);
            if got != want {
                bad.push(format!("{p:?} in {s:?} = {got}, want {want}"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Where the regex crate reads a pattern otherwise than Go, as the
    /// module's doc says: each want is ours, and each go is Go's.
    #[test]
    fn divergences() {
        let mut bad = Vec::new();
        for (p, s, want, go) in [
            // The regex crate takes what Go refuses.
            (
                "x**",
                &b"xx"[..],
                "[[0 2]]",
                "error parsing regexp: invalid nested repetition operator: `**`",
            ),
            (
                "a{1001}",
                b"",
                "[]",
                "error parsing regexp: invalid repeat count: `{1001}`",
            ),
            (
                "(?x)a b",
                b"ab",
                "[[0 2]]",
                "error parsing regexp: invalid or unsupported Perl syntax: `(?x`",
            ),
            (
                "(?u)a",
                b"a",
                "[[0 1]]",
                "error parsing regexp: invalid or unsupported Perl syntax: `(?u`",
            ),
            (
                "(?R)a",
                b"a",
                "[[0 1]]",
                "error parsing regexp: invalid or unsupported Perl syntax: `(?R`",
            ),
            (
                "(?P<a.b>x)",
                b"x",
                "[[0 1 0 1]]",
                "error parsing regexp: invalid named capture: `(?P<a.b>`",
            ),
            (
                "(?P<é>x)",
                b"x",
                "[[0 1 0 1]]",
                "error parsing regexp: invalid named capture: `(?P<é>`",
            ),
            (
                r"\u{41}",
                b"A",
                "[[0 1]]",
                r"error parsing regexp: invalid escape sequence: `\u`",
            ),
            (
                r"\U00000041",
                b"A",
                "[[0 1]]",
                r"error parsing regexp: invalid escape sequence: `\U`",
            ),
            (
                r"\p{sc=Greek}",
                b"",
                "[]",
                r"error parsing regexp: invalid character class range: `\p{sc=Greek}`",
            ),
            (
                r"\p{Alphabetic}",
                b"",
                "[]",
                r"error parsing regexp: invalid character class range: `\p{Alphabetic}`",
            ),
            (
                "[[:foo:]]",
                b"",
                "[]",
                "error parsing regexp: invalid character class range: `[:foo:]`",
            ),
            (
                "[a--b]",
                b"-",
                "[]",
                "error parsing regexp: invalid character class range: `a--`",
            ),
            // Go takes what the regex crate refuses.
            (
                r"\141",
                b"a",
                r"error parsing regexp: backreferences are not supported: `\1`",
                "[[0 1]]",
            ),
            (
                r"\0",
                b"\0",
                r"error parsing regexp: backreferences are not supported: `\0`",
                "[[0 1]]",
            ),
            (
                r"\p{^Greek}",
                b"a",
                r"error parsing regexp: Unicode property not found: `\p{^Greek}`",
                "[[0 1]]",
            ),
            (
                "a{",
                b"",
                "error parsing regexp: unclosed counted repetition: `{`",
                "[]",
            ),
            (
                "a{,5}",
                b"a{,5}",
                "error parsing regexp: repetition quantifier expects a valid decimal: `a{,5}`",
                "[[0 5]]",
            ),
            (
                r"\Q(\E",
                b"(",
                r"error parsing regexp: unrecognized escape sequence: `\Q`",
                "[[0 1]]",
            ),
            (
                "(?i-i)a",
                b"a",
                "error parsing regexp: duplicate flag: `i`",
                "[[0 1]]",
            ),
            (
                "(?P<a>x)(?P<a>y)",
                b"xy",
                "error parsing regexp: duplicate capture group name: `a`",
                "[[0 2 0 1 1 2]]",
            ),
            (
                "(?P<1a>x)",
                b"x",
                "error parsing regexp: invalid capture group character: `1`",
                "[[0 1 0 1]]",
            ),
            (
                r"[\d-z]",
                b"1-z",
                r"error parsing regexp: invalid range boundary, must be a literal: `\d`",
                "[[0 1] [1 2] [2 3]]",
            ),
            (
                "[[]",
                b"[",
                "error parsing regexp: unclosed character class: `[]`",
                "[[0 1]]",
            ),
            (
                r"\x{D800}",
                b"",
                "error parsing regexp: hexadecimal literal is not a Unicode scalar value: `D800`",
                "[]",
            ),
            // They match otherwise.
            (r"\<a\>", b"<a>", "[[1 2]]", "[[0 3]]"),
            (r"\b{start}", b"a{start}", "[[0 0] [2 2]]", "[[1 8]]"),
            (r"\b{end}x", b"a{end}x", "[]", "[[1 7]]"),
            (
                r"\b{start-half}",
                b"a{start-half}",
                "[[0 0] [2 2] [8 8] [13 13]]",
                "[[1 13]]",
            ),
            (
                r"\b{end-half}",
                b"a{end-half}",
                "[[1 1] [5 5] [10 10] [11 11]]",
                "[[1 11]]",
            ),
            ("a{01}", b"a{01}", "[[0 1]]", "[[0 5]]"),
            ("[a&&b]", b"&", "[]", "[[0 1]]"),
            ("[a~~b]", b"~", "[]", "[[0 1]]"),
            ("(a{100}){0}", b"", "[[0 0]]", "[[0 0 -1 -1]]"),
            ("a.b", b"a\xffb", "[]", "[[0 3]]"),
            (r"a\x{FFFD}b", b"a\xffb", "[]", "[[0 3]]"),
            ("a[^x]b", b"a\xffb", "[]", "[[0 3]]"),
            ("x*", "é".as_bytes(), "[[0 0] [1 1] [2 2]]", "[[0 0] [2 2]]"),
            (
                r"\B",
                "é".as_bytes(),
                "[[0 0] [1 1] [2 2]]",
                "[[0 0] [2 2]]",
            ),
        ] {
            let got = bounds(p, s);
            if got != want {
                bad.push(format!("{p:?} in {s:?} = {got}, want {want} (Go: {go})"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// A template expands as the regex crate expands it: as Go's
    /// Regexp.Expand does for the templates the goldens use, `$1` and
    /// `${n}`, and otherwise where the module's doc says. Each want is ours,
    /// and each go is what Go gives.
    #[test]
    fn expand() {
        let pat = compile(r"(?P<n>\d+)-(\w+)").unwrap();
        let src = b"x12-ab y";
        let m = &pat.matches(src)[0];
        let mut bad = Vec::new();
        for (tmpl, want, go) in [
            (
                "https://example.com/sheets/issues/$1",
                "https://example.com/sheets/issues/12",
                "https://example.com/sheets/issues/12",
            ),
            ("$1", "12", "12"),
            ("${1}", "12", "12"),
            ("$n", "12", "12"),
            ("${n}", "12", "12"),
            ("$2", "ab", "ab"),
            ("${2}b", "abb", "abb"),
            ("$3", "", ""),
            ("$1x", "", ""),
            ("a$nb", "a", "a"),
            ("$$", "$", "$"),
            ("$", "$", "$"),
            ("${n", "${n", "${n"),
            ("$01", "12", ""),
            ("${01}", "12", ""),
            ("${+1}", "12", "${+1}"),
            ("$名", "$名", ""),
            ("$٣", "$٣", ""),
            ("${}", "", "${}"),
            ("${a-b}", "", "${a-b}"),
        ] {
            let mut got = Vec::new();
            pat.expand(&mut got, tmpl, src, m);
            if got != want.as_bytes() {
                bad.push(format!(
                    "expand({tmpl:?}) = {:?}, want {want:?} (Go: {go:?})",
                    String::from_utf8_lossy(&got)
                ));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Each match expands with its own groups, read in the whole text, as Go
    /// expands each match FindAllSubmatchIndex gives: a match past the first
    /// is no match of `^`. Each want is what Go gives.
    #[test]
    fn expand_each_match() {
        let mut bad = Vec::new();
        for (p, s, tmpl, want) in [
            ("^(a)|(a)", "aa", "$1-$2", ["a-", "-a"]),
            (r"sheets#(\d+)", "sheets#1 sheets#22", "$1", ["1", "22"]),
        ] {
            let pat = compile(p).unwrap();
            let got: Vec<String> = pat
                .matches(s.as_bytes())
                .iter()
                .map(|m| {
                    let mut url = Vec::new();
                    pat.expand(&mut url, tmpl, s.as_bytes(), m);
                    String::from_utf8(url).unwrap()
                })
                .collect();
            if got != want {
                bad.push(format!(
                    "{p:?} in {s:?}, {tmpl:?}: got {got:?}, want {want:?}"
                ));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
