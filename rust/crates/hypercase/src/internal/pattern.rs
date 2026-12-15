// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The regular expressions of a project's issue link patterns, which are
//! written in the syntax of Go's package regexp, as the Go implementation
//! reads them: matched with the regex crate, whose syntax is RE2's, as Go's
//! is, with these of Go's rules, where the regex crate's differ:
//!
//! - `\d`, `\s`, `\w` and the word boundaries are ASCII's: `[0-9]`,
//!   `[\t\n\f\r ]`, `[0-9A-Za-z_]`, and the boundary between a character of
//!   `\w` and one that isn't;
//! - `\<` and `\>` are the characters `<` and `>`, and `\b{start}` is a
//!   word boundary before the text `{start}`, where the regex crate's are
//!   the start and the end of a word;
//! - `\p{^Greek}` is `\P{Greek}`;
//! - an octal escape is Go's, `\0` to `\777`, and `\1` to `\7` alone is
//!   refused, as Go refuses a backreference;
//! - a repetition of a repetition, as `a**`, a repeat count over 1000, or
//!   counts that nest to repeat more than 1000 times, as `(a{100}){11}`,
//!   the flags `u`, `x` and `R`, a group name of more than ASCII letters,
//!   digits and underscores, the escapes `\u` and `\U`, and a Unicode class
//!   of a property's value, as `\p{sc=Greek}`, are refused;
//! - an error reads as Go's does, `error parsing regexp: missing closing ):
//!   `(``;
//! - a URL template is expanded as Go's `Regexp.Expand` expands it.
//!
//! Some patterns Go takes the regex crate refuses, with the nearest of
//! Go's errors: Go reads a `{` that starts no repeat count as text, as in
//! `a{`, `a{,5}` and `\b{x}`, and takes `\Q...\E`, a flag given twice, as
//! `(?i-i)`, two groups of one name, a group name that starts with a
//! digit, a class that starts a range, as `[\d-z]`, and the escape of a
//! surrogate, as `\x{D800}`. Go reads `a{01}` as text, where the regex
//! crate reads a count. The regex crate gives a class's `&&`, `--`, `~~`
//! and `[` meanings that Go's lacks, and takes Unicode class names Go
//! doesn't know, as `\p{Alphabetic}`. A group repeated `{0}` times that is
//! its pattern's last is none of its groups. A byte that isn't UTF-8 is
//! matched by no class or `.`, where Go's match it as U+FFFD.

use std::error::Error as StdError;
use std::fmt;

use regex::bytes::Regex;
use regex_syntax::ast::{
    self, Assertion, AssertionKind, Ast, ClassBracketed, ClassPerl, ClassPerlKind, ClassSet,
    ClassSetItem, ClassSetRange, ClassSetUnion, ClassUnicode, ClassUnicodeKind, Flag, Flags,
    FlagsItem, FlagsItemKind, Group, GroupKind, HexLiteralKind, Literal, LiteralKind, Span,
};

/// A compiled pattern, and the name of each of its groups, by index.
#[derive(Clone, Debug)]
pub(crate) struct Pattern {
    re: Regex,
    names: Vec<Option<String>>,
}

/// Why a pattern is not a regular expression. It prints as Go's
/// regexp.Compile error does: `error parsing regexp: {code}: `{expr}``.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    /// What is wrong, in Go's words: "missing closing )".
    code: &'static str,
    /// The part of the pattern that is wrong.
    expr: String,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "error parsing regexp: {}: `{}`", self.code, self.expr)
    }
}

impl StdError for SyntaxError {}

/// The pattern p, compiled, or why it is not a regular expression.
pub(crate) fn compile(p: &str) -> Result<Pattern, SyntaxError> {
    let mut parsed = ast::parse::ParserBuilder::new()
        .octal(true)
        .build()
        .parse(p)
        .map_err(|e| parse_error(p, &e))?;
    if let Some(err) = refusal(p, &parsed) {
        return Err(err);
    }
    asciify(p, &mut parsed);
    // A bytes regex translates without requiring UTF-8 matches.
    regex_syntax::hir::translate::TranslatorBuilder::new()
        .utf8(false)
        .build()
        .translate(p, &parsed)
        .map_err(|e| translate_error(p, &e))?;
    let mut printed = String::new();
    ast::print::Printer::new()
        .print(&parsed, &mut printed)
        .expect("printing to a String doesn't fail");
    let re = Regex::new(&printed).map_err(|_| SyntaxError {
        code: "expression too large",
        expr: p.to_owned(),
    })?;
    let names = re.capture_names().map(|n| n.map(str::to_owned)).collect();
    Ok(Pattern { re, names })
}

/// The text of the span sp of p.
fn text(p: &str, sp: &Span) -> String {
    p[sp.start.offset..sp.end.offset].to_owned()
}

/// p from the start of the group whose span starts at or before at, up to
/// at: what Go names as the bad part of a group's flags or name.
fn group_text(p: &str, at: usize) -> String {
    let start = p[..at].rfind("(?").unwrap_or(0);
    p[start..at].to_owned()
}

/// Go's error for the group around at, whose name is bad: p from the start
/// of the group through the first `>` after it, or to its end. Go reads
/// `(?<` or `(?P<` that ends p as flags.
fn name_error(p: &str, at: usize) -> SyntaxError {
    let start = p[..at].rfind("(?").unwrap_or(0);
    let end = p[start..].find('>').map_or(p.len(), |i| start + i + 1);
    let (code, expr) = match &p[start..] {
        "(?<" => ("invalid or unsupported Perl syntax", "(?<"),
        "(?P<" => ("invalid or unsupported Perl syntax", "(?P"),
        _ => ("invalid named capture", &p[start..end]),
    };
    SyntaxError {
        code,
        expr: expr.to_owned(),
    }
}

/// The repetition operator at at, as Go names it: `*`, `+` or `?`, or a
/// count through its `}`, and the `?` after it.
fn op_text(p: &str, at: usize) -> String {
    let s = &p[at..];
    let mut end = match s.chars().next() {
        Some('{') => s.find('}').map_or(s.len(), |i| i + 1),
        Some(c) => c.len_utf8(),
        None => 0,
    };
    if s[end..].starts_with('?') {
        end += 1;
    }
    s[..end].to_owned()
}

/// The count that starts at the `{` at or before at, through its `}`, or to
/// the end of p.
fn count_text(p: &str, at: usize) -> String {
    let start = p[..=at.min(p.len() - 1)].rfind('{').unwrap_or(at);
    let end = p[start..].find('}').map_or(p.len(), |i| start + i + 1);
    p[start..end].to_owned()
}

/// The escape that starts at the backslash at at, as far as Go's parser
/// reads it before it finds it bad: the backslash and the character after
/// it, and for `\x`, the hex digits it goes on to read.
fn escape_text(p: &str, at: usize) -> String {
    let s = &p[at..];
    let mut chars = s.char_indices().skip(1);
    let Some((i, c)) = chars.next() else {
        return s.to_owned();
    };
    let mut end = i + c.len_utf8();
    if c == 'x' {
        let mut rest = s[end..].chars();
        match rest.next() {
            None => {}
            Some('{') => {
                end += 1;
                let mut r: u32 = 0;
                for c in rest {
                    end += c.len_utf8();
                    let Some(v) = c.to_digit(16) else {
                        break;
                    };
                    r = r * 16 + v;
                    if r > 0x10ffff {
                        break;
                    }
                }
            }
            Some(c1) => {
                end += c1.len_utf8();
                end += rest.next().map_or(0, char::len_utf8);
            }
        }
    }
    s[..end].to_owned()
}

/// The Unicode class that starts at the backslash at at, as Go names it:
/// through the `}` of a name in braces, or to the end of p where there is
/// none, or `\p` and the character after it.
fn class_text(p: &str, at: usize) -> String {
    let s = &p[at..];
    let end = match s[2..].chars().next() {
        Some('{') => s.find('}').map_or(s.len(), |i| i + 1),
        Some(c) => 2 + c.len_utf8(),
        None => 2,
    };
    s[..end].to_owned()
}

/// The backslash of the escape whose error is at at.
fn backslash(p: &str, at: usize) -> usize {
    p[..=at.min(p.len() - 1)].rfind('\\').unwrap_or(at)
}

/// Go's error for the parse error e of p.
fn parse_error(p: &str, e: &ast::Error) -> SyntaxError {
    use ast::ErrorKind as K;
    let sp = e.span();
    let (code, expr) = match e.kind() {
        // Go reads `(?` that ends p as flags.
        K::GroupUnclosed if &p[sp.start.offset..] == "(?" => {
            ("invalid or unsupported Perl syntax", "(?".to_owned())
        }
        K::GroupUnclosed => ("missing closing )", p.to_owned()),
        K::GroupUnopened => ("unexpected )", p.to_owned()),
        K::ClassUnclosed => ("missing closing ]", p[sp.start.offset..].to_owned()),
        // A class at a range's end is a bad escape to Go, which reads the
        // end as one character.
        K::ClassRangeLiteral
            if p[..sp.start.offset].ends_with('-') && p[sp.start.offset..].starts_with('\\') =>
        {
            ("invalid escape sequence", escape_text(p, sp.start.offset))
        }
        K::ClassRangeInvalid | K::ClassRangeLiteral | K::UnicodeClassInvalid => {
            ("invalid character class range", text(p, sp))
        }
        K::EscapeUnexpectedEof if backslash(p, sp.start.offset) == p.len() - 1 => {
            ("trailing backslash at end of expression", String::new())
        }
        K::RepetitionMissing => (
            "missing argument to repetition operator",
            op_text(p, sp.start.offset),
        ),
        // Go's text of a count is without the `?` after it.
        K::RepetitionCountInvalid => {
            let count = text(p, sp);
            let count = count.strip_suffix('?').unwrap_or(&count);
            ("invalid repeat count", count.to_owned())
        }
        K::RepetitionCountUnclosed
        | K::RepetitionCountDecimalEmpty
        | K::DecimalEmpty
        | K::DecimalInvalid => ("invalid repeat count", count_text(p, sp.start.offset)),
        // Go reads a dangling negation's `:` or `)` before it finds it bad.
        K::FlagDanglingNegation => (
            "invalid or unsupported Perl syntax",
            group_text(p, (sp.end.offset + 1).min(p.len())),
        ),
        K::FlagUnrecognized
        | K::FlagDuplicate { .. }
        | K::FlagRepeatedNegation { .. }
        | K::FlagUnexpectedEof => (
            "invalid or unsupported Perl syntax",
            group_text(p, sp.end.offset),
        ),
        // Go reads `(?<` as the start of a group's name.
        K::UnsupportedLookAround if text(p, sp).starts_with("(?<") => {
            return name_error(p, sp.end.offset);
        }
        K::UnsupportedLookAround => ("invalid or unsupported Perl syntax", text(p, sp)),
        K::GroupNameEmpty
        | K::GroupNameInvalid
        | K::GroupNameUnexpectedEof
        | K::GroupNameDuplicate { .. } => return name_error(p, sp.start.offset),
        K::NestLimitExceeded(_) => ("expression nests too deeply", p.to_owned()),
        K::CaptureLimitExceeded => ("expression too large", p.to_owned()),
        // The escapes: an unknown one, a bad hex escape, one cut short,
        // and the regex crate's special word boundaries. Go reads a Unicode
        // class cut short as a class.
        _ => {
            let at = backslash(p, sp.start.offset);
            if p[at..].starts_with("\\p") || p[at..].starts_with("\\P") {
                ("invalid character class range", class_text(p, at))
            } else {
                ("invalid escape sequence", escape_text(p, at))
            }
        }
    };
    SyntaxError { code, expr }
}

/// Go's error for what Go's parser refuses of the parsed pattern a of p,
/// which the regex crate's takes, if it refuses any of it: the first, in
/// the order of p.
fn refusal(p: &str, a: &Ast) -> Option<SyntaxError> {
    let err = |code, expr| Some(SyntaxError { code, expr });
    match a {
        Ast::Literal(l) => literal_refusal(p, l),
        Ast::ClassUnicode(c) => unicode_refusal(p, c),
        Ast::Flags(f) => flags_refusal(p, f.span.start.offset, &f.flags),
        Ast::ClassBracketed(c) => set_refusal(p, &c.kind),
        Ast::Repetition(r) => {
            if let Some(e) = refusal(p, &r.ast) {
                return Some(e);
            }
            let op = text(p, &r.op.span);
            let counts = bounds(&r.op.kind);
            // Go checks a count before the operator after it.
            if let Some((min, max)) = counts
                && (min > 1000 || max.is_some_and(|max| max > 1000))
            {
                let count = op.strip_suffix('?').unwrap_or(&op);
                return err("invalid repeat count", count.to_owned());
            }
            if let Ast::Repetition(inner) = &*r.ast {
                let expr = p[inner.op.span.start.offset..r.op.span.end.offset].to_owned();
                return err("invalid nested repetition operator", expr);
            }
            match counts {
                Some((min, max))
                    if (min >= 2 || max.is_some_and(|max| max >= 2))
                        && !repeat_is_valid(a, 1000) =>
                {
                    err("invalid repeat count", op)
                }
                _ => None,
            }
        }
        Ast::Group(g) => {
            match &g.kind {
                GroupKind::NonCapturing(flags) => {
                    if let Some(e) = flags_refusal(p, g.span.start.offset, flags) {
                        return Some(e);
                    }
                }
                // Go's names are ASCII's letters, digits and underscores.
                GroupKind::CaptureName { name, .. }
                    if !name
                        .name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
                {
                    return Some(name_error(p, g.span.start.offset + 2));
                }
                _ => {}
            }
            refusal(p, &g.ast)
        }
        Ast::Alternation(alt) => alt.asts.iter().find_map(|a| refusal(p, a)),
        Ast::Concat(c) => c.asts.iter().find_map(|a| refusal(p, a)),
        _ => None,
    }
}

/// The least and the most a counted repetition of kind repeats, if it is
/// one: no most for `{n,}`.
fn bounds(kind: &ast::RepetitionKind) -> Option<(u32, Option<u32>)> {
    match kind {
        ast::RepetitionKind::Range(ast::RepetitionRange::Exactly(n)) => Some((*n, Some(*n))),
        ast::RepetitionKind::Range(ast::RepetitionRange::AtLeast(n)) => Some((*n, None)),
        ast::RepetitionKind::Range(ast::RepetitionRange::Bounded(m, n)) => Some((*m, Some(*n))),
        _ => None,
    }
}

/// Whether the counted repetitions in a, nested, repeat what is innermost
/// n times at most, as Go requires of them: for each, its most, or its least
/// where it has no most.
fn repeat_is_valid(a: &Ast, mut n: u32) -> bool {
    if let Ast::Repetition(r) = a
        && let Some((min, max)) = bounds(&r.op.kind)
    {
        let m = max.unwrap_or(min);
        if max == Some(0) {
            return true;
        }
        if m > n {
            return false;
        }
        if let Some(q) = n.checked_div(m) {
            n = q;
        }
    }
    match a {
        Ast::Repetition(r) => repeat_is_valid(&r.ast, n),
        Ast::Group(g) => repeat_is_valid(&g.ast, n),
        Ast::Alternation(alt) => alt.asts.iter().all(|a| repeat_is_valid(a, n)),
        Ast::Concat(c) => c.asts.iter().all(|a| repeat_is_valid(a, n)),
        _ => true,
    }
}

/// Go's error for an escape Go's parser refuses: a digit from 1 to 7 alone,
/// which is a backreference to Go, and `\u` and `\U`.
fn literal_refusal(p: &str, l: &Literal) -> Option<SyntaxError> {
    let bad = match &l.kind {
        LiteralKind::Octal => l.span.end.offset - l.span.start.offset == 2 && l.c != '\0',
        LiteralKind::HexFixed(k) | LiteralKind::HexBrace(k) => *k != HexLiteralKind::X,
        _ => false,
    };
    bad.then(|| SyntaxError {
        code: "invalid escape sequence",
        expr: escape_text(p, l.span.start.offset),
    })
}

/// Go's error for a Unicode class Go's parser refuses: one of a property's
/// value, as `\p{sc=Greek}`.
fn unicode_refusal(p: &str, c: &ClassUnicode) -> Option<SyntaxError> {
    matches!(c.kind, ClassUnicodeKind::NamedValue { .. }).then(|| SyntaxError {
        code: "invalid character class range",
        expr: text(p, &c.span),
    })
}

/// Go's error for a flag Go's parser doesn't know, in the flags of the
/// group that starts at start: `u`, `x` or `R`.
fn flags_refusal(p: &str, start: usize, flags: &Flags) -> Option<SyntaxError> {
    flags.items.iter().find_map(|item| match item.kind {
        FlagsItemKind::Flag(Flag::Unicode | Flag::IgnoreWhitespace | Flag::CRLF) => {
            Some(SyntaxError {
                code: "invalid or unsupported Perl syntax",
                expr: p[start..item.span.end.offset].to_owned(),
            })
        }
        _ => None,
    })
}

/// [`refusal`] of a class's set.
fn set_refusal(p: &str, s: &ClassSet) -> Option<SyntaxError> {
    match s {
        ClassSet::Item(item) => item_refusal(p, item),
        ClassSet::BinaryOp(op) => set_refusal(p, &op.lhs).or_else(|| set_refusal(p, &op.rhs)),
    }
}

/// [`refusal`] of an item of a class's set.
fn item_refusal(p: &str, item: &ClassSetItem) -> Option<SyntaxError> {
    match item {
        ClassSetItem::Literal(l) => literal_refusal(p, l),
        ClassSetItem::Unicode(c) => unicode_refusal(p, c),
        ClassSetItem::Range(r) => {
            literal_refusal(p, &r.start).or_else(|| literal_refusal(p, &r.end))
        }
        ClassSetItem::Bracketed(b) => set_refusal(p, &b.kind),
        ClassSetItem::Union(u) => u.items.iter().find_map(|i| item_refusal(p, i)),
        _ => None,
    }
}

/// Go's error for the translation error e of p: an unknown Unicode class,
/// for one.
fn translate_error(p: &str, e: &regex_syntax::hir::Error) -> SyntaxError {
    SyntaxError {
        code: "invalid character class range",
        expr: text(p, e.span()),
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

/// The word boundary of kind, Go's: ASCII's, in a group that turns
/// Unicode off.
fn ascii_boundary(sp: Span, kind: AssertionKind) -> Ast {
    let flag = |kind| FlagsItem { span: sp, kind };
    Ast::Group(Box::new(Group {
        span: sp,
        kind: GroupKind::NonCapturing(Flags {
            span: sp,
            items: vec![
                flag(FlagsItemKind::Negation),
                flag(FlagsItemKind::Flag(Flag::Unicode)),
            ],
        }),
        ast: Box::new(Ast::Assertion(Box::new(Assertion { span: sp, kind }))),
    }))
}

/// The text s, each character a literal.
fn text_ast(sp: Span, s: &str) -> Vec<Ast> {
    s.chars()
        .map(|c| {
            Ast::Literal(Box::new(Literal {
                span: sp,
                kind: LiteralKind::HexFixed(HexLiteralKind::X),
                c,
            }))
        })
        .collect()
}

/// Gives the Unicode class c Go's meaning of a name that starts with `^`:
/// the class of the rest of the name, negated.
fn caret(c: &mut ClassUnicode) {
    if let ClassUnicodeKind::Named(name) = &c.kind
        && let Some(rest) = name.strip_prefix('^')
    {
        c.kind = ClassUnicodeKind::Named(rest.to_owned());
        c.negated = !c.negated;
    }
}

/// Writes the octal escape l as a hex one, which the regex crate's parser
/// reads without octal escapes, and its printer writes as the parser reads.
fn unoctal(l: &mut Literal) {
    if l.kind == LiteralKind::Octal {
        l.kind = LiteralKind::HexBrace(HexLiteralKind::X);
    }
}

/// Gives each Perl class and word boundary in a Go's meaning: ASCII's.
/// Go reads `\<` and `\>` as the characters, `\b{start}` as `\b` before
/// the text `{start}`, and `\p{^Greek}` as `\P{Greek}`. p is the pattern a
/// was parsed from.
fn asciify(p: &str, a: &mut Ast) {
    match a {
        Ast::Literal(l) => unoctal(l),
        Ast::ClassPerl(c) => *a = Ast::ClassBracketed(Box::new(perl_class(c))),
        Ast::ClassUnicode(c) => caret(c),
        Ast::ClassBracketed(c) => asciify_set(&mut c.kind),
        Ast::Assertion(x) => {
            let sp = x.span;
            match x.kind {
                AssertionKind::WordBoundary | AssertionKind::NotWordBoundary => {
                    *a = ascii_boundary(sp, x.kind.clone());
                }
                AssertionKind::WordBoundaryStartAngle => {
                    *a = text_ast(sp, "<").remove(0);
                }
                AssertionKind::WordBoundaryEndAngle => {
                    *a = text_ast(sp, ">").remove(0);
                }
                AssertionKind::WordBoundaryStart
                | AssertionKind::WordBoundaryEnd
                | AssertionKind::WordBoundaryStartHalf
                | AssertionKind::WordBoundaryEndHalf => {
                    // `\b`, then the rest of the escape as text.
                    let mut asts = vec![ascii_boundary(sp, AssertionKind::WordBoundary)];
                    asts.extend(text_ast(sp, &p[sp.start.offset + 2..sp.end.offset]));
                    *a = Ast::Group(Box::new(Group {
                        span: sp,
                        kind: GroupKind::NonCapturing(Flags {
                            span: sp,
                            items: Vec::new(),
                        }),
                        ast: Box::new(Ast::Concat(Box::new(ast::Concat { span: sp, asts }))),
                    }));
                }
                _ => {}
            }
        }
        Ast::Repetition(r) => asciify(p, &mut r.ast),
        Ast::Group(g) => asciify(p, &mut g.ast),
        Ast::Alternation(alt) => alt.asts.iter_mut().for_each(|a| asciify(p, a)),
        Ast::Concat(c) => c.asts.iter_mut().for_each(|a| asciify(p, a)),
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
        ClassSetItem::Unicode(c) => caret(c),
        ClassSetItem::Literal(l) => unoctal(l),
        ClassSetItem::Range(r) => {
            unoctal(&mut r.start);
            unoctal(&mut r.end);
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
        self.re
            .captures_iter(s)
            .map(|caps| {
                (0..caps.len())
                    .map(|i| caps.get(i).map(|m| (m.start(), m.end())))
                    .collect()
            })
            .collect()
    }

    /// Appends template to dst, with each `$name` or `${name}` in it
    /// replaced by the text of src that the group of that name or number
    /// matched, by the bounds groups gives: Go's `Regexp.Expand`. A name is
    /// letters, digits and underscores; one of ASCII digits alone, without
    /// a leading zero, is a group's number. A group the pattern doesn't have,
    /// or that matched nothing, is replaced by nothing. `$$` is `$`, and a
    /// `$` before no name is itself.
    pub(crate) fn expand(
        &self,
        dst: &mut Vec<u8>,
        template: &str,
        src: &[u8],
        groups: &[Option<(usize, usize)>],
    ) {
        let mut rest = template;
        while let Some((before, after)) = rest.split_once('$') {
            dst.extend_from_slice(before.as_bytes());
            rest = after;
            if let Some(after) = rest.strip_prefix('$') {
                dst.push(b'$');
                rest = after;
                continue;
            }
            let Some((name, after)) = template_name(rest) else {
                dst.push(b'$');
                continue;
            };
            rest = after;
            let at = match group_number(name) {
                Some(n) => groups.get(n).copied().flatten(),
                None => self
                    .names
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.as_deref() == Some(name))
                    .find_map(|(i, _)| groups.get(i).copied().flatten()),
            };
            if let Some((start, end)) = at {
                dst.extend_from_slice(&src[start..end]);
            }
        }
        dst.extend_from_slice(rest.as_bytes());
    }
}

/// The name that starts s, the text after a `$` of a template, and the text
/// after it, if s starts with one: a name, or a name in braces. A name's
/// letters and digits are Unicode's alphanumeric characters, where Go's are
/// its letters and decimal digits; the two differ only on characters such
/// as `²`, which Go's name ends before.
fn template_name(s: &str) -> Option<(&str, &str)> {
    let (braced, s) = match s.strip_prefix('{') {
        Some(s) => (true, s),
        None => (false, s),
    };
    let end = s
        .char_indices()
        .find(|&(_, c)| !(c.is_alphanumeric() || c == '_'))
        .map_or(s.len(), |(i, _)| i);
    if end == 0 {
        return None;
    }
    let (name, rest) = s.split_at(end);
    if braced {
        return rest.strip_prefix('}').map(|rest| (name, rest));
    }
    Some((name, rest))
}

/// The number of the group that name names, if it is one: ASCII digits,
/// without a leading zero, below 10^8 or so, as Go reads them.
fn group_number(name: &str) -> Option<usize> {
    if !name.bytes().all(|b| b.is_ascii_digit()) || (name.len() > 1 && name.starts_with('0')) {
        return None;
    }
    let mut n: usize = 0;
    for b in name.bytes() {
        if n >= 100_000_000 {
            return None;
        }
        n = n * 10 + usize::from(b - b'0');
    }
    Some(n)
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

    /// Each want is what Go's regexp.Compile gives.
    #[test]
    fn errors() {
        let mut bad = Vec::new();
        for (p, want) in [
            (r"sheets#(\d+", r"missing closing ): `sheets#(\d+`"),
            ("(", "missing closing ): `(`"),
            ("(?P<a>", "missing closing ): `(?P<a>`"),
            (")", "unexpected ): `)`"),
            ("a)", "unexpected ): `a)`"),
            ("[a", "missing closing ]: `[a`"),
            ("[a-", "missing closing ]: `[a-`"),
            ("[]", "missing closing ]: `[]`"),
            ("[^]", "missing closing ]: `[^]`"),
            ("[z-a]", "invalid character class range: `z-a`"),
            (r"\p{Foo}", r"invalid character class range: `\p{Foo}`"),
            (r"\P{Foo}", r"invalid character class range: `\P{Foo}`"),
            (r"\pX", r"invalid character class range: `\pX`"),
            (r"[\pX]", r"invalid character class range: `\pX`"),
            (r"\p{Greek", r"invalid character class range: `\p{Greek`"),
            (r"\p", r"invalid character class range: `\p`"),
            (r"\p{}", r"invalid character class range: `\p{}`"),
            (
                r"\p{sc=Greek}",
                r"invalid character class range: `\p{sc=Greek}`",
            ),
            (
                r"[\p{sc=Greek}]",
                r"invalid character class range: `\p{sc=Greek}`",
            ),
            (r"\q", r"invalid escape sequence: `\q`"),
            (r"[\q]", r"invalid escape sequence: `\q`"),
            (r"\1", r"invalid escape sequence: `\1`"),
            (r"\8", r"invalid escape sequence: `\8`"),
            (r"\C", r"invalid escape sequence: `\C`"),
            (r"\Z", r"invalid escape sequence: `\Z`"),
            (r"\u0041", r"invalid escape sequence: `\u`"),
            (r"\u{41}", r"invalid escape sequence: `\u`"),
            (r"\U00000041", r"invalid escape sequence: `\U`"),
            (r"\x", r"invalid escape sequence: `\x`"),
            (r"\xz", r"invalid escape sequence: `\xz`"),
            (r"\xzz", r"invalid escape sequence: `\xzz`"),
            (r"\x1z", r"invalid escape sequence: `\x1z`"),
            (r"\x{zz}", r"invalid escape sequence: `\x{z`"),
            (r"\x{}", r"invalid escape sequence: `\x{}`"),
            (r"\x{12", r"invalid escape sequence: `\x{12`"),
            (r"\x{110000}", r"invalid escape sequence: `\x{110000`"),
            (r"[a-\d]", r"invalid escape sequence: `\d`"),
            (r"[a-\x{zz}]", r"invalid escape sequence: `\x{z`"),
            ("a\\", "trailing backslash at end of expression: ``"),
            ("*", "missing argument to repetition operator: `*`"),
            ("+a", "missing argument to repetition operator: `+`"),
            ("{2}", "missing argument to repetition operator: `{2}`"),
            ("*?", "missing argument to repetition operator: `*?`"),
            ("+?a", "missing argument to repetition operator: `+?`"),
            ("??", "missing argument to repetition operator: `??`"),
            ("{2}?", "missing argument to repetition operator: `{2}?`"),
            ("a|*", "missing argument to repetition operator: `*`"),
            ("(*)", "missing argument to repetition operator: `*`"),
            ("(?i)*", "missing argument to repetition operator: `*`"),
            ("x**", "invalid nested repetition operator: `**`"),
            ("x++", "invalid nested repetition operator: `++`"),
            ("x*+", "invalid nested repetition operator: `*+`"),
            ("x*??", "invalid nested repetition operator: `*??`"),
            ("x*?*", "invalid nested repetition operator: `*?*`"),
            ("a**?", "invalid nested repetition operator: `**?`"),
            ("x{2}{3}", "invalid nested repetition operator: `{2}{3}`"),
            ("x{2}*", "invalid nested repetition operator: `{2}*`"),
            (r"\d{2}{1}", "invalid nested repetition operator: `{2}{1}`"),
            ("a{2,1}", "invalid repeat count: `{2,1}`"),
            ("a{2,1}?", "invalid repeat count: `{2,1}`"),
            ("a{1001}", "invalid repeat count: `{1001}`"),
            ("a{1001}?", "invalid repeat count: `{1001}`"),
            ("a{1001}?b", "invalid repeat count: `{1001}`"),
            ("a{1001,}", "invalid repeat count: `{1001,}`"),
            ("a{0,1001}", "invalid repeat count: `{0,1001}`"),
            ("x*{1001}", "invalid repeat count: `{1001}`"),
            ("(a{100}){100}", "invalid repeat count: `{100}`"),
            ("(a{100}){11}", "invalid repeat count: `{11}`"),
            ("(?:a{2}){501}", "invalid repeat count: `{501}`"),
            ("(?:a{2}?){501}", "invalid repeat count: `{501}`"),
            ("((a{10})*){101}", "invalid repeat count: `{101}`"),
            ("(a{10}|b{200}){6}", "invalid repeat count: `{6}`"),
            ("(?P<>x)", "invalid named capture: `(?P<>`"),
            ("(?P<a", "invalid named capture: `(?P<a`"),
            ("(?<a", "invalid named capture: `(?<a`"),
            ("(?P<é>x)", "invalid named capture: `(?P<é>`"),
            ("(?P<a.b>x)", "invalid named capture: `(?P<a.b>`"),
            ("(?P<a[0]>x)", "invalid named capture: `(?P<a[0]>`"),
            ("(?<=a)", "invalid named capture: `(?<=a)`"),
            ("(?<!a)", "invalid named capture: `(?<!a)`"),
            ("(?", "invalid or unsupported Perl syntax: `(?`"),
            ("(?i", "invalid or unsupported Perl syntax: `(?i`"),
            ("(?<", "invalid or unsupported Perl syntax: `(?<`"),
            ("(?P", "invalid or unsupported Perl syntax: `(?P`"),
            ("(?P<", "invalid or unsupported Perl syntax: `(?P`"),
            ("(?P=a)", "invalid or unsupported Perl syntax: `(?P`"),
            ("(?=a)", "invalid or unsupported Perl syntax: `(?=`"),
            ("(?!a)", "invalid or unsupported Perl syntax: `(?!`"),
            ("(?x)a", "invalid or unsupported Perl syntax: `(?x`"),
            ("(?u)a", "invalid or unsupported Perl syntax: `(?u`"),
            ("(?R)a", "invalid or unsupported Perl syntax: `(?R`"),
            ("(?i-x)a", "invalid or unsupported Perl syntax: `(?i-x`"),
            ("(?ix:a)", "invalid or unsupported Perl syntax: `(?ix`"),
            ("(?-)", "invalid or unsupported Perl syntax: `(?-)`"),
            ("(?i-)", "invalid or unsupported Perl syntax: `(?i-)`"),
            ("(?i-:a)", "invalid or unsupported Perl syntax: `(?i-:`"),
            ("(?--i)a", "invalid or unsupported Perl syntax: `(?--`"),
        ] {
            let got = compile(p).map(|_| ()).map_err(|e| e.to_string());
            if got != Err(format!("error parsing regexp: {want}")) {
                bad.push(format!("compile({p:?}) = {got:?}, want {want:?}"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Patterns whose syntax the regex crate reads otherwise, or not at all,
    /// read as Go's do. Each want is what Go gives.
    #[test]
    fn go_syntax() {
        let mut bad = Vec::new();
        for (p, s, want) in [
            (r"\b{2}", "a", "[[0 0] [1 1]]"),
            (r"\b{start}", "a{start}", "[[1 8]]"),
            (r"\b{end}x", "a{end}x", "[[1 7]]"),
            (r"\b{start-half}", "a{start-half}", "[[1 13]]"),
            (r"\b{end-half}", "a{end-half}", "[[1 11]]"),
            (r"\<a\>", "<a>", "[[0 3]]"),
            (r"\<", "<", "[[0 1]]"),
            (r"\>", ">", "[[0 1]]"),
            (r"\141", "a", "[[0 1]]"),
            (r"\0", "\0", "[[0 1]]"),
            (r"\01a", "\x01a", "[[0 2]]"),
            (r"\07", "\x07", "[[0 1]]"),
            (r"\012", "\n", "[[0 1]]"),
            (r"\0123", "\n3", "[[0 2]]"),
            (r"\12", "\n", "[[0 1]]"),
            (r"\123", "S", "[[0 1]]"),
            (r"\777", "\u{1ff}", "[[0 2]]"),
            (r"[\0-\x{10}]", "\x05", "[[0 1]]"),
            (r"[\x{41}-\x{43}]", "B", "[[0 1]]"),
            (r"\x{10FFFF}", "\u{10ffff}", "[[0 4]]"),
            (r"\pN", "1", "[[0 1]]"),
            (r"\pZ", " ", "[[0 1]]"),
            (r"\p{Greek}", "α", "[[0 2]]"),
            (r"\p{greek}", "α", "[[0 2]]"),
            (r"\p{L}", "a", "[[0 1]]"),
            (r"\p{Lu}", "A", "[[0 1]]"),
            (r"\p{Any}", "a", "[[0 1]]"),
            (r"\p{^Greek}", "a", "[[0 1]]"),
            (r"\P{^Greek}", "α", "[[0 2]]"),
            ("[[:alpha:]]", "a1", "[[0 1]]"),
            ("[[:^alpha:]]", "a1", "[[1 2]]"),
            ("[]a]", "]a", "[[0 1] [1 2]]"),
            ("[^]a]", "b", "[[0 1]]"),
            ("(?<n>x)", "x", "[[0 1 0 1]]"),
            ("(a{100}){10}", "a", "[]"),
            ("(a){0}(b)", "b", "[[0 1 -1 -1 0 1]]"),
            ("(?P<x>a){0}(b)", "b", "[[0 1 -1 -1 0 1]]"),
            ("(?i)K", "k", "[[0 1]]"),
            ("(?i)[k]", "K", "[[0 1]]"),
            ("(?s).", "a", "[[0 1]]"),
            ("(?m)^a$", "a", "[[0 1]]"),
            ("(?U)a+", "aa", "[[0 1] [1 2]]"),
            (".", "a", "[[0 1]]"),
            ("(|a)", "a", "[[0 0 0 0] [1 1 1 1]]"),
            ("()", "a", "[[0 0 0 0] [1 1 1 1]]"),
            ("(?:)", "a", "[[0 0] [1 1]]"),
            (r"\z", "", "[[0 0]]"),
            ("^*", "", "[[0 0]]"),
            ("$+", "", "[[0 0]]"),
            (r"\A*", "", "[[0 0]]"),
            (r"\b*", "", "[[0 0]]"),
            (r"\b+", "a", "[[0 0] [1 1]]"),
            (r"\b", "a b", "[[0 0] [1 1] [2 2] [3 3]]"),
            (r"\Bx", "ax x", "[[1 2]]"),
            (r"\w+", "é ab_9", "[[3 7]]"),
            (r"[\w-]", "-", "[[0 1]]"),
        ] {
            let got = bounds(p, s.as_bytes());
            if got != want {
                bad.push(format!("{p:?} in {s:?} = {got}, want {want}"));
            }
        }
        // A byte that isn't UTF-8 is no word character, to either.
        let got = bounds(r"\b", b"\xffa");
        if got != "[[1 1] [2 2]]" {
            bad.push(format!(r#""\\b" in [255, 97] = {got}, want [[1 1] [2 2]]"#));
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Where the regex crate's reading of a pattern differs from Go's, as
    /// the module's doc says: each want is ours, and each go is Go's.
    #[test]
    fn divergences() {
        let mut bad = Vec::new();
        for (p, s, want, go) in [
            (
                r"[\d-z]",
                &b"1-z"[..],
                r"error parsing regexp: invalid character class range: `\d`",
                "[[0 1] [1 2] [2 3]]",
            ),
            (
                r"\b{x}",
                b"",
                r"error parsing regexp: invalid escape sequence: `\b`",
                "[]",
            ),
            ("(a{100}){0}", b"", "[[0 0]]", "[[0 0 -1 -1]]"),
            (
                "(?P<1a>x)",
                b"x",
                "error parsing regexp: invalid named capture: `(?P<1a>`",
                "[[0 1 0 1]]",
            ),
            (
                "(?P<a>x)(?P<a>y)",
                b"xy",
                "error parsing regexp: invalid named capture: `(?P<a>`",
                "[[0 2 0 1 1 2]]",
            ),
            (
                "(?i-i)a",
                b"a",
                "error parsing regexp: invalid or unsupported Perl syntax: `(?i-i`",
                "[[0 1]]",
            ),
            (
                "(?ii)a",
                b"a",
                "error parsing regexp: invalid or unsupported Perl syntax: `(?ii`",
                "[[0 1]]",
            ),
            (
                "[[:foo:]]",
                b"",
                "[]",
                "error parsing regexp: invalid character class range: `[:foo:]`",
            ),
            (
                "a{",
                b"",
                "error parsing regexp: invalid repeat count: `{`",
                "[]",
            ),
            (
                "a{,5}",
                b"a{,5}",
                "error parsing regexp: invalid repeat count: `{,5}`",
                "[[0 5]]",
            ),
            (
                "a{,}",
                b"",
                "error parsing regexp: invalid repeat count: `{,}`",
                "[]",
            ),
            (
                "a{2}{",
                b"",
                "error parsing regexp: invalid repeat count: `{`",
                "[]",
            ),
            ("a{01}", b"a{01}", "[[0 1]]", "[[0 5]]"),
            (
                r"\Q(\E",
                b"(",
                r"error parsing regexp: invalid escape sequence: `\Q`",
                "[[0 1]]",
            ),
            (
                r"\p{Alphabetic}",
                b"",
                "[]",
                r"error parsing regexp: invalid character class range: `\p{Alphabetic}`",
            ),
            ("[a&&b]", b"&", "[]", "[[0 1]]"),
            (
                "[a--b]",
                b"-",
                "[]",
                "error parsing regexp: invalid character class range: `a--`",
            ),
            ("[a~~b]", b"~", "[]", "[[0 1]]"),
            (
                "[[]",
                b"[",
                "error parsing regexp: missing closing ]: `[]`",
                "[[0 1]]",
            ),
            (
                r"\x{D800}",
                b"",
                r"error parsing regexp: invalid escape sequence: `\x{D800}`",
                "[]",
            ),
            (
                r"[\x{D800}]",
                b"",
                r"error parsing regexp: invalid escape sequence: `\x{D800}`",
                "[]",
            ),
            ("a.b", b"a\xffb", "[]", "[[0 3]]"),
            (r"a\x{FFFD}b", b"a\xffb", "[]", "[[0 3]]"),
            ("a[^x]b", b"a\xffb", "[]", "[[0 3]]"),
        ] {
            let got = bounds(p, s);
            if got != want {
                bad.push(format!("{p:?} in {s:?} = {got}, want {want} (Go: {go})"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// The classes and boundaries are ASCII's, as Go's are; a class of
    /// letters ignoring case folds as Unicode does, as Go's does.
    #[test]
    fn ascii_classes() {
        let found = |p: &str, s: &str| -> Vec<String> {
            let pat = compile(p).unwrap();
            pat.matches(s.as_bytes())
                .iter()
                .map(|m| {
                    let (a, b) = m[0].unwrap();
                    s[a..b].to_owned()
                })
                .collect()
        };
        assert_eq!(found(r"#\d+", "#12 #٣ #4"), ["#12", "#4"]);
        assert_eq!(found(r"a\Db", "aéb a1b"), ["aéb"]);
        assert_eq!(found(r"\w+", "é ab_9"), ["ab_9"]);
        assert_eq!(found(r"[\w-]+", "é a-b"), ["a-b"]);
        assert_eq!(found(r"x[^\d]", "x1 xé"), ["xé"]);
        assert_eq!(found(r"\s", "\u{a0} \u{b}"), [" "]);
        assert_eq!(found(r"\bsheets#\d+\b", "ésheets#3"), ["sheets#3"]);
        assert_eq!(found(r"\Bb", "éb ab"), ["b"]);
        assert_eq!(found(r"(?i)\w", "ſ"), ["ſ"]);
        assert_eq!(found(r"(?i)k", "\u{212a}"), ["\u{212a}"]);
    }

    /// Each want is what Go's Regexp.Expand gives.
    #[test]
    fn expand() {
        let pat = compile(r"(?P<n>\d+)-(\w+)").unwrap();
        let src = b"x12-ab y";
        let m = &pat.matches(src)[0];
        for (tmpl, want) in [
            ("$1", "12"),
            ("${1}", "12"),
            ("$n", "12"),
            ("${n}", "12"),
            ("$1x", ""),
            ("$$", "$"),
            ("$", "$"),
            ("$名", ""),
            ("${}", "${}"),
            ("${n", "${n"),
            ("$2", "ab"),
            ("$3", ""),
            ("$01", ""),
            ("a$nb", "a"),
            ("${2}b", "abb"),
            ("$٣", ""),
        ] {
            let mut got = Vec::new();
            pat.expand(&mut got, tmpl, src, m);
            assert_eq!(String::from_utf8(got).unwrap(), want, "expand({tmpl:?})");
        }
    }
}
