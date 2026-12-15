// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/formula.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// A formula is an expression over numbers and cell references, with the
// operators + - * / and parentheses. * and / bind tighter than + and -, and
// operators of one precedence group to the left. A number is digits, with an
// optional fraction: 3, 2.5. There is no unary minus.
//
// A cell's file need not be UTF-8, so formulas are lexed and parsed as
// bytes, as Go lexes and parses its strings.

use jenny::quote::{quote, quote_bytes};

use crate::name::parse_name;

/// Go: tokenKind, with its constants tNumber, tRef and so on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Number,
    Ref,
    Op,
    Open,
    Close,
    /// Any other run of characters.
    Word,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token<'a> {
    pub(crate) kind: TokenKind,
    pub(crate) text: &'a [u8],
    /// The byte offset of text in the lexed string.
    pub(crate) off: usize,
}

fn is_delim(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'+' | b'-' | b'*' | b'/' | b'(' | b')')
}

/// Splits s into tokens. It never fails: what is neither a number, a
/// reference, an operator nor a parenthesis is a word.
pub(crate) fn lex(s: &[u8]) -> Vec<Token<'_>> {
    let mut toks = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let kind = match s[i] {
            b' ' | b'\t' => {
                i += 1;
                continue;
            }
            b'+' | b'-' | b'*' | b'/' => Some(TokenKind::Op),
            b'(' => Some(TokenKind::Open),
            b')' => Some(TokenKind::Close),
            _ => None,
        };
        if let Some(kind) = kind {
            toks.push(Token {
                kind,
                text: &s[i..i + 1],
                off: i,
            });
            i += 1;
            continue;
        }
        let mut j = i;
        while j < s.len() && !is_delim(s[j]) {
            j += 1;
        }
        let w = &s[i..j];
        let kind = if is_number(w) {
            TokenKind::Number
        } else if parse_name(w).is_some() {
            TokenKind::Ref
        } else {
            TokenKind::Word
        };
        toks.push(Token {
            kind,
            text: w,
            off: i,
        });
        i = j;
    }
    toks
}

fn is_number(w: &[u8]) -> bool {
    // Go: strings.Cut(w, ".").
    match w.iter().position(|&c| c == b'.') {
        None => all_digits(w),
        Some(dot) => all_digits(&w[..dot]) && all_digits(&w[dot + 1..]),
    }
}

fn all_digits(s: &[u8]) -> bool {
    !s.is_empty() && s.iter().all(u8::is_ascii_digit)
}

/// Reads a number token. One too large for a float64 is an error; one too
/// small rounds to zero.
pub(crate) fn parse_number(text: &[u8]) -> Result<f64, String> {
    let s = std::str::from_utf8(text).expect("a number token is ASCII");
    // A number token is digits, with an optional fraction, which parse
    // rounds to the nearest float64, and reads as infinity when it is too
    // large for one.
    let v: f64 = s.parse().expect("a number token parses");
    if v.is_infinite() {
        return Err(format!("number out of range: {}", quote(s)));
    }
    Ok(v)
}

/// A parsed formula. Go: the interface expr, with its types number, ref and
/// binary.
#[derive(Clone, Debug)]
pub(crate) enum Expr {
    Number(f64),
    Ref(String),
    Binary { op: u8, l: Box<Expr>, r: Box<Expr> },
}

impl Expr {
    fn prec(&self) -> i32 {
        match self {
            Expr::Number(_) | Expr::Ref(_) => 3,
            Expr::Binary {
                op: b'+' | b'-', ..
            } => 1,
            Expr::Binary { .. } => 2,
        }
    }
}

/// Prints e in canonical form: one space around each operator, parentheses
/// only where the grouping needs them, and each number in its shortest
/// decimal form. Go: appendExpr, whose panic on an unknown expression the
/// enum rules out.
pub(crate) fn append_expr(b: &mut Vec<u8>, e: &Expr) {
    match e {
        Expr::Number(v) => append_number(b, *v),
        Expr::Ref(r) => b.extend_from_slice(r.as_bytes()),
        Expr::Binary { op, l, r } => {
            append_operand(b, l, l.prec() < e.prec());
            b.extend_from_slice(&[b' ', *op, b' ']);
            // Operators group to the left, so a right operand of the same
            // precedence keeps its parentheses: A1 - (B1 - C1).
            append_operand(b, r, r.prec() <= e.prec());
        }
    }
}

/// Writes v, a finite number, in its shortest decimal form, with no
/// exponent: the fewest digits that read back as v, and of two such
/// decimals equally close to v, the one whose last digit is even. Go:
/// strconv.AppendFloat(b, v, 'f', -1, 64).
pub(crate) fn append_number(b: &mut Vec<u8>, v: f64) {
    // Display writes the fewest digits that read back as v, but of two such
    // decimals equally close to v, the larger. Only decimals with a fraction
    // can be two such: v's exact value is then the smaller one's digits
    // followed by a 5.
    let s = v.to_string();
    if !s.contains('.') {
        b.extend_from_slice(s.as_bytes());
        return;
    }
    let mut lower = s.clone().into_bytes();
    let last = lower.last_mut().expect("a digit after the point");
    if (*last - b'0') % 2 == 1 {
        *last -= 1;
        let lower = String::from_utf8(lower).expect("Display writes ASCII");
        // Every finite float64 is exact in 1074 decimal places.
        let exact = format!("{v:.1074}");
        let midway = exact
            .strip_prefix(lower.as_str())
            .and_then(|rest| rest.strip_prefix('5'))
            .is_some_and(|rest| rest.bytes().all(|c| c == b'0'));
        if midway && lower.parse() == Ok(v) {
            b.extend_from_slice(lower.as_bytes());
            return;
        }
    }
    b.extend_from_slice(s.as_bytes());
}

fn append_operand(b: &mut Vec<u8>, e: &Expr, paren: bool) {
    if !paren {
        append_expr(b, e);
        return;
    }
    b.push(b'(');
    append_expr(b, e);
    b.push(b')');
}

/// The cells e refers to, each once, in the order they first appear. Go:
/// refsOf.
pub(crate) fn refs_of(e: &Expr) -> Vec<String> {
    fn walk(e: &Expr, refs: &mut Vec<String>) {
        match e {
            Expr::Ref(r) => {
                if !refs.contains(r) {
                    refs.push(r.clone());
                }
            }
            Expr::Binary { l, r, .. } => {
                walk(l, refs);
                walk(r, refs);
            }
            Expr::Number(_) => {}
        }
    }
    let mut refs = Vec::new();
    walk(e, &mut refs);
    refs
}

/// Go: errEnd.
const ERR_END: &str = "unexpected end of formula";

/// Parses the text after a formula's =. Go: parseFormula, whose errors are
/// only ever formatted into a cell's error, and so are their messages here.
pub(crate) fn parse_formula(s: &[u8]) -> Result<Expr, String> {
    let mut p = Parser { toks: lex(s), i: 0 };
    let e = p.sum()?;
    if p.i < p.toks.len() {
        return Err(p.unexpected());
    }
    Ok(e)
}

pub(crate) struct Parser<'a> {
    pub(crate) toks: Vec<Token<'a>>,
    pub(crate) i: usize,
}

impl Parser<'_> {
    fn op(&mut self, ops: &[u8]) -> Option<u8> {
        let t = self.toks.get(self.i)?;
        if t.kind == TokenKind::Op && ops.contains(&t.text[0]) {
            self.i += 1;
            return Some(t.text[0]);
        }
        None
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut l = self.product()?;
        while let Some(op) = self.op(b"+-") {
            let r = self.product()?;
            l = Expr::Binary {
                op,
                l: Box::new(l),
                r: Box::new(r),
            };
        }
        Ok(l)
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut l = self.operand()?;
        while let Some(op) = self.op(b"*/") {
            let r = self.operand()?;
            l = Expr::Binary {
                op,
                l: Box::new(l),
                r: Box::new(r),
            };
        }
        Ok(l)
    }

    fn operand(&mut self) -> Result<Expr, String> {
        let Some(&t) = self.toks.get(self.i) else {
            return Err(ERR_END.to_owned());
        };
        match t.kind {
            TokenKind::Number => {
                self.i += 1;
                parse_number(t.text).map(Expr::Number)
            }
            TokenKind::Ref => {
                self.i += 1;
                let name = std::str::from_utf8(t.text).expect("a cell name is ASCII");
                Ok(Expr::Ref(name.to_owned()))
            }
            TokenKind::Open => {
                self.i += 1;
                let e = self.sum()?;
                if self
                    .toks
                    .get(self.i)
                    .is_none_or(|t| t.kind != TokenKind::Close)
                {
                    return Err(self.unexpected());
                }
                self.i += 1;
                Ok(e)
            }
            _ => Err(self.unexpected()),
        }
    }

    pub(crate) fn unexpected(&self) -> String {
        match self.toks.get(self.i) {
            None => ERR_END.to_owned(),
            Some(t) => format!("unexpected {}", quote_bytes(t.text)),
        }
    }
}
