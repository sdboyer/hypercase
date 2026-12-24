// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! JSON as hypercase writes it, the same bytes as the Go implementation
//! writes: a registry, the records a run writes, and the values the tests
//! encode.
//!
//! The layout is serde_json's, with a struct's fields in the order they are
//! declared and a map's members sorted by name, and with these rules of
//! Go's encoding/json, which serde_json writes otherwise:
//! - `<`, `>` and `&` in a string are `\u003c`, `\u003e` and `\u0026`,
//!   unless an [`Encoder`] turns that off;
//! - U+2028 and U+2029 are `\u2028` and `\u2029`;
//! - a float is its shortest form, with no `.0` for a whole number, and in
//!   exponent form, `1e+21` or `1e-7`, below 1e-6 or from 1e21 up.
//!
//! Floats differ from Go's in two ways, and nothing hypercase writes holds a
//! float. NaN and the infinities are `null`, as serde_json writes them
//! without asking the formatter, where Go refuses them. Where two shortest
//! forms are exactly as close to the float, this writes the higher one and
//! Go the one whose last digit is even: 2161636471855163.25 is
//! `2161636471855163.3` here and `2161636471855163.2` in Go.
//!
//! A field that is left out when it is empty, as `omitempty` leaves it out
//! in Go, is `#[serde(skip_serializing_if = "json::is_empty")]`, for the
//! types that implement [`Empty`].

use std::collections::BTreeMap;
use std::io::{self, Write};

use serde::Serialize;
use serde_json::ser::{CompactFormatter, Formatter, PrettyFormatter, Serializer};

/// v as compact JSON, with `<`, `>` and `&` escaped.
pub fn marshal<T: ?Sized + Serialize>(v: &T) -> Result<Vec<u8>, serde_json::Error> {
    Encoder::new().write(v, false)
}

/// v as JSON with each member and element on its own line, indented by
/// `indent` for each level, with `<`, `>` and `&` escaped.
pub fn marshal_indent<T: ?Sized + Serialize>(
    v: &T,
    indent: &str,
) -> Result<Vec<u8>, serde_json::Error> {
    let mut enc = Encoder::new();
    enc.set_indent(indent);
    enc.write(v, false)
}

/// Writes values as JSON, each followed by a newline.
#[derive(Clone, Debug)]
pub struct Encoder {
    indent: Option<String>,
    escape_html: bool,
}

impl Default for Encoder {
    fn default() -> Encoder {
        Encoder::new()
    }
}

impl Encoder {
    /// An encoder that writes compact JSON with `<`, `>` and `&` escaped.
    pub fn new() -> Encoder {
        Encoder {
            indent: None,
            escape_html: true,
        }
    }

    /// Puts each member and element on its own line, indented by `indent`
    /// for each level.
    pub fn set_indent(&mut self, indent: &str) {
        self.indent = Some(indent.to_owned());
    }

    /// Whether `<`, `>` and `&` are escaped.
    pub fn set_escape_html(&mut self, on: bool) {
        self.escape_html = on;
    }

    /// v as JSON, followed by a newline.
    pub fn encode<T: ?Sized + Serialize>(&self, v: &T) -> Result<Vec<u8>, serde_json::Error> {
        self.write(v, true)
    }

    fn write<T: ?Sized + Serialize>(
        &self,
        v: &T,
        newline: bool,
    ) -> Result<Vec<u8>, serde_json::Error> {
        let mut out = Vec::new();
        match &self.indent {
            Some(indent) => {
                let f = Rules {
                    inner: PrettyFormatter::with_indent(indent.as_bytes()),
                    escape_html: self.escape_html,
                };
                v.serialize(&mut Serializer::with_formatter(&mut out, f))?;
            }
            None => {
                let f = Rules {
                    inner: CompactFormatter,
                    escape_html: self.escape_html,
                };
                v.serialize(&mut Serializer::with_formatter(&mut out, f))?;
            }
        }
        if newline {
            out.push(b'\n');
        }
        Ok(out)
    }
}

/// A serde_json formatter, compact or pretty, with the rules the module
/// documents for strings and floats.
struct Rules<F> {
    inner: F,
    escape_html: bool,
}

/// Writes the finite float f as the module documents, given its shortest
/// fixed and exponent forms and whether it is outside [1e-6, 1e21), which
/// f32's thresholds compare in f32.
fn write_float<W: ?Sized + Write>(
    w: &mut W,
    f: f64,
    shortest: String,
    exp: String,
    small: bool,
) -> io::Result<()> {
    if f != 0.0 && small {
        // Rust writes 1e21 and 1e-7; the exponent's sign is always written.
        let s = match exp.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => exp,
        };
        return w.write_all(s.as_bytes());
    }
    w.write_all(shortest.as_bytes())
}

macro_rules! delegate {
    ($($name:ident($($arg:ident: $ty:ty),*);)*) => {
        $(fn $name<W: ?Sized + Write>(&mut self, w: &mut W $(, $arg: $ty)*) -> io::Result<()> {
            self.inner.$name(w $(, $arg)*)
        })*
    };
}

impl<F: Formatter> Formatter for Rules<F> {
    delegate! {
        begin_array();
        end_array();
        begin_array_value(first: bool);
        end_array_value();
        begin_object();
        end_object();
        begin_object_key(first: bool);
        end_object_key();
        begin_object_value();
        end_object_value();
    }

    fn write_f64<W: ?Sized + Write>(&mut self, w: &mut W, f: f64) -> io::Result<()> {
        let abs = f.abs();
        write_float(
            w,
            f,
            format!("{f}"),
            format!("{f:e}"),
            abs < 1e-6 || abs >= 1e21,
        )
    }

    fn write_f32<W: ?Sized + Write>(&mut self, w: &mut W, f: f32) -> io::Result<()> {
        let abs = f.abs();
        write_float(
            w,
            f64::from(f),
            format!("{f}"),
            format!("{f:e}"),
            abs < 1e-6 || abs >= 1e21,
        )
    }

    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        w: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        let mut start = 0;
        for (i, c) in fragment.char_indices() {
            let esc = match c {
                '<' if self.escape_html => "\\u003c",
                '>' if self.escape_html => "\\u003e",
                '&' if self.escape_html => "\\u0026",
                '\u{2028}' => "\\u2028",
                '\u{2029}' => "\\u2029",
                _ => continue,
            };
            w.write_all(&fragment.as_bytes()[start..i])?;
            w.write_all(esc.as_bytes())?;
            start = i + c.len_utf8();
        }
        w.write_all(&fragment.as_bytes()[start..])
    }
}

/// A type whose empty value a field with `skip_serializing_if =
/// "json::is_empty"` leaves out: false, zero, an empty string, list or
/// map, and `None`. `Some` is never empty, even of an empty value.
pub trait Empty {
    /// Whether the value is empty.
    fn is_empty_value(&self) -> bool;
}

/// Whether v is empty, for `#[serde(skip_serializing_if = "json::is_empty")]`.
pub fn is_empty<T: ?Sized + Empty>(v: &T) -> bool {
    v.is_empty_value()
}

impl Empty for bool {
    fn is_empty_value(&self) -> bool {
        !*self
    }
}

macro_rules! empty_numbers {
    ($($t:ty),*) => {
        $(impl Empty for $t {
            fn is_empty_value(&self) -> bool {
                *self == 0
            }
        })*
    };
}

empty_numbers!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

impl Empty for str {
    fn is_empty_value(&self) -> bool {
        self.is_empty()
    }
}

impl Empty for String {
    fn is_empty_value(&self) -> bool {
        self.is_empty()
    }
}

impl<T> Empty for [T] {
    fn is_empty_value(&self) -> bool {
        self.is_empty()
    }
}

impl<T> Empty for Vec<T> {
    fn is_empty_value(&self) -> bool {
        self.is_empty()
    }
}

impl<K, V> Empty for BTreeMap<K, V> {
    fn is_empty_value(&self) -> bool {
        self.is_empty()
    }
}

impl<T> Empty for Option<T> {
    fn is_empty_value(&self) -> bool {
        self.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize)]
    struct Sample {
        text: String,
        list: Vec<i64>,
        map: BTreeMap<String, i64>,
        #[serde(skip_serializing_if = "is_empty")]
        gone: String,
        #[serde(skip_serializing_if = "is_empty")]
        kept: Option<Vec<u8>>,
        floats: Vec<f64>,
    }

    fn sample() -> Sample {
        Sample {
            text: "<a & b> \u{2028}\u{2029} \u{8}\u{c}\u{1}\u{7f} \"q\" \\".into(),
            list: Vec::new(),
            map: [("b".to_owned(), 2), ("a".to_owned(), 1)]
                .into_iter()
                .collect(),
            gone: String::new(),
            kept: Some(Vec::new()),
            floats: vec![
                1.0,
                -0.0,
                0.5,
                1e20,
                1e21,
                1e-6,
                1e-7,
                123456789.125,
                2.5e-300,
            ],
        }
    }

    // Each want is what Go's encoding/json writes for the same Go value.
    #[test]
    fn compact() {
        let got = String::from_utf8(marshal(&sample()).unwrap()).unwrap();
        let want = concat!(
            "{\"text\":\"\\u003ca \\u0026 b\\u003e \\u2028\\u2029 \\b\\f\\u0001",
            "\u{7f}",
            r#" \"q\" \\","list":[],"map":{"a":1,"b":2},"kept":[],"floats":[1,-0,0.5,100000000000000000000,1e+21,0.000001,1e-7,123456789.125,2.5e-300]}"#
        );
        assert_eq!(got, want);
    }

    #[test]
    fn indented() {
        let got = String::from_utf8(marshal_indent(&[sample()], "  ").unwrap()).unwrap();
        assert!(got.starts_with("[\n  {\n    \"text\": \"\\u003ca"), "{got}");
        assert!(
            got.contains("\"list\": [],\n    \"map\": {\n      \"a\": 1,\n      \"b\": 2\n    },"),
            "{got}"
        );
        assert!(got.ends_with("\n  }\n]"), "{got}");
    }

    #[test]
    fn encoder() {
        let mut enc = Encoder::new();
        enc.set_escape_html(false);
        assert_eq!(enc.encode("<&>\u{2028}").unwrap(), b"\"<&>\\u2028\"\n");
        enc.set_indent("\t");
        assert_eq!(
            enc.encode(&BTreeMap::from([("k", 1)])).unwrap(),
            b"{\n\t\"k\": 1\n}\n"
        );
        assert_eq!(enc.encode(&Vec::<u8>::new()).unwrap(), b"[]\n");
    }

    #[test]
    fn infinities_are_null() {
        assert_eq!(marshal(&[f64::NAN, f64::INFINITY]).unwrap(), b"[null,null]");
    }

    // Go writes [2161636471855163.2,1125899906842624.2]. Each literal is
    // its float's exact value, halfway between the two shortest forms.
    #[test]
    #[allow(clippy::excessive_precision)]
    fn ties_take_the_higher_form() {
        assert_eq!(
            marshal(&[2161636471855163.25f64, 1125899906842624.25]).unwrap(),
            b"[2161636471855163.3,1125899906842624.3]"
        );
    }
}
