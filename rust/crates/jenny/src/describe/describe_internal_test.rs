// Ported from github.com/sdboyer/jenny/describe_internal_test.go (f3af700).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The tests of the nodes that record how a Jenny was composed, which are
//! private to the crate.
//!
//! Go's TestDescribeNew also checks the import path of each func's package,
//! which a Rust symbol doesn't record: only Go's DiagramDocs reads it.

// The funcs of a Jenny over String, as Go's over string, take a &String.
#![allow(clippy::ptr_arg)]

use std::any::type_name;

use super::{Node, Op, Symbol, node, split_symbol};
use crate::Error;
use crate::file::{File, Files, new_file};
use crate::fs::bytes_mapper;
use crate::jenny::{Jenny, r#for};
use crate::pipeline::{pipeline, prefix};

const THIS_FILE: &str = "describe_internal_test.rs";

fn gen_one(s: &String) -> Result<Option<File>, Error> {
    Ok(Some(new_file(s.as_str(), "", &[]).into()))
}

fn gen_many(s: &String) -> Result<Files, Error> {
    Ok(Files(vec![new_file(s.as_str(), "", &[]).into()]))
}

fn gen_all(_: &[String]) -> Result<Option<File>, Error> {
    Ok(Some(new_file("all", "", &[]).into()))
}

fn gen_all_many(_: &[String]) -> Result<Files, Error> {
    Ok(Files::default())
}

fn gen_generic<T>(_: &T) -> Result<Option<File>, Error> {
    Ok(None)
}

/// Go's gens, whose methods Value and Pointer have a value and a pointer
/// receiver. Here they are an associated fn of the type, and one of a
/// trait the type implements.
struct Gens;

impl Gens {
    fn value(_: &String) -> Result<Option<File>, Error> {
        Ok(None)
    }
}

trait Gen {
    fn pointer(_: &String) -> Result<Option<File>, Error>;
}

impl Gen for Gens {
    fn pointer(_: &String) -> Result<Option<File>, Error> {
        Ok(None)
    }
}

fn add_header(f: File) -> Result<File, Error> {
    Ok(f)
}

fn prefixed(j: Jenny<'_, String>) -> Jenny<'_, String> {
    j.prefix("wrapped")
}

fn lengths(s: &String) -> Result<i64, Error> {
    Ok(s.len() as i64)
}

fn all_lengths(_: &[String]) -> Result<Vec<i64>, Error> {
    Ok(Vec::new())
}

/// The node fields these tests compare: all but the positions of funcs,
/// which are checked on their own. Go: shape.
#[derive(Debug, PartialEq)]
struct View {
    op: Op,
    r#in: &'static str,
    out: &'static str,
    name: String,
    dir: String,
    many_in: bool,
    many_out: bool,
    r#fn: String,
    children: Vec<View>,
}

fn view(n: &Node) -> View {
    View {
        op: n.op,
        r#in: n.r#in,
        out: n.out,
        name: n.name.clone(),
        dir: n.dir.clone(),
        many_in: n.many_in,
        many_out: n.many_out,
        r#fn: n.r#fn.name.clone(),
        children: n.children.iter().map(|c| view(c)).collect(),
    }
}

#[track_caller]
fn check_shape(j: &Jenny<'_, String>, want: Node) {
    assert_eq!(view(&j.describe()), view(&want), "node mismatch");
}

/// A node with the given fields, over String.
fn string_node(op: Op) -> Node {
    node(op, type_name::<String>())
}

fn new_node(name: &str, r#fn: &str, many_in: bool, many_out: bool) -> Node {
    Node {
        name: name.to_owned(),
        r#fn: Symbol {
            name: r#fn.to_owned(),
            ..Symbol::default()
        },
        many_in,
        many_out,
        ..string_node(Op::New)
    }
}

/// TestDescribeNew. A fn pointer, which Go has no counterpart of, has no
/// name of its own: only a fn item's type names it.
#[test]
fn test_describe_new() {
    let str = r#for::<String>([]);
    type OneToOne = fn(&String) -> Result<Option<File>, Error>;
    let cases: [(Jenny<'_, String>, &str, bool, bool); 8] = [
        (str.new("One", gen_one), "gen_one", false, false),
        (str.new("Many", gen_many), "gen_many", false, true),
        (str.new("All", gen_all), "gen_all", true, false),
        (str.new("AllMany", gen_all_many), "gen_all_many", true, true),
        (
            str.new("Generic", gen_generic::<String>),
            "gen_generic",
            false,
            false,
        ),
        (str.new("Value", Gens::value), "Gens::value", false, false),
        (
            str.new("Pointer", <Gens as Gen>::pointer),
            "Gens::pointer",
            false,
            false,
        ),
        (str.new("FnPointer", gen_one as OneToOne), "", false, false),
    ];
    for (j, r#fn, many_in, many_out) in cases {
        let n = j.describe();
        check_shape(&j, new_node(&n.name, r#fn, many_in, many_out));
    }

    let (one, line) = (str.new("One", gen_one), line!());
    let n = one.describe();
    assert_eq!(
        (n.r#fn.file.as_str(), n.r#fn.line),
        (THIS_FILE, line),
        "gen_one was given at"
    );

    let (lit, line) = (str.new("Literal", |_: &String| Ok(None)), line!());
    assert_eq!(
        lit.describe().r#fn,
        Symbol {
            name: String::new(),
            file: THIS_FILE.to_owned(),
            line,
        },
        "a closure has no name, and is where it was given"
    );
}

/// TestDescribeComposition.
#[test]
fn test_describe_composition() {
    let str = r#for::<String>([]);
    let (one, all) = (str.new("One", gen_one), str.new("All", gen_all));
    let new_one = || new_node("One", "gen_one", false, false);
    let new_all = || new_node("All", "gen_all", true, false);
    let with = |op: Op, children: Vec<Node>| Node {
        children: children.into_iter().map(std::sync::Arc::new).collect(),
        ..string_node(op)
    };

    let zero: Jenny<'_, String> = Jenny::default();
    check_shape(&zero, string_node(Op::Empty));
    check_shape(&pipeline::<String>([]), string_node(Op::Pipeline));
    check_shape(
        &pipeline([one.clone(), zero.clone()]),
        with(Op::Pipeline, vec![new_one(), string_node(Op::Empty)]),
    );
    check_shape(
        &one.clone().prefix("a").prefix("b"),
        Node {
            dir: "b".to_owned(),
            ..with(
                Op::Prefix,
                vec![Node {
                    dir: "a".to_owned(),
                    ..with(Op::Prefix, vec![new_one()])
                }],
            )
        },
    );
    check_shape(
        &prefix("p", [one.clone(), all.clone()]),
        Node {
            dir: "p".to_owned(),
            ..with(
                Op::Prefix,
                vec![with(Op::Pipeline, vec![new_one(), new_all()])],
            )
        },
    );
    check_shape(
        &one.clone().map(add_header),
        Node {
            r#fn: Symbol {
                name: "add_header".to_owned(),
                ..Symbol::default()
            },
            ..with(Op::Map, vec![new_one()])
        },
    );
    check_shape(
        &one.clone().map(bytes_mapper(|_: &File, b: Vec<u8>| Ok(b))),
        with(Op::Map, vec![new_one()]),
    );
    check_shape(
        &one.clone().with([prefixed]),
        Node {
            r#fn: Symbol {
                name: "prefixed".to_owned(),
                ..Symbol::default()
            },
            ..with(
                Op::With,
                vec![Node {
                    dir: "wrapped".to_owned(),
                    ..with(Op::Prefix, vec![new_one()])
                }],
            )
        },
    );
    check_shape(
        &str.prefix_by(|s: &String| s.clone(), [one.clone(), all.clone()]),
        with(Op::PrefixBy, vec![new_one(), new_all()]),
    );

    let num = r#for::<i64>([]);
    let num_one = num.new("Num", |_: &i64| -> Result<Option<File>, Error> { Ok(None) });
    let num_shape = || Node {
        name: "Num".to_owned(),
        ..node(Op::New, type_name::<i64>())
    };
    let cases: [(Jenny<'_, String>, &str, bool, bool); 4] = [
        (
            str.adapt(lengths, [num_one.clone()]),
            "lengths",
            false,
            false,
        ),
        (
            str.adapt(
                |_: &String| -> Result<Vec<i64>, Error> { Ok(Vec::new()) },
                [num_one.clone()],
            ),
            "",
            false,
            true,
        ),
        (
            str.adapt(
                |_: &[String]| -> Result<i64, Error> { Ok(0) },
                [num_one.clone()],
            ),
            "",
            true,
            false,
        ),
        (
            str.adapt(all_lengths, [num_one.clone()]),
            "all_lengths",
            true,
            true,
        ),
    ];
    for (j, r#fn, many_in, many_out) in cases {
        check_shape(
            &j,
            Node {
                out: type_name::<i64>(),
                r#fn: Symbol {
                    name: r#fn.to_owned(),
                    ..Symbol::default()
                },
                many_in,
                many_out,
                children: vec![std::sync::Arc::new(num_shape())],
                ..string_node(Op::Adapt)
            },
        );
    }
}

/// TestDescribeKeepsBehavior: a Jenny's behavior doesn't depend on its
/// node. With keeps the jenny its wrapper returns, and a zero Jenny still
/// generates nothing.
#[test]
fn test_describe_keeps_behavior() {
    let x = ["x".to_owned()];
    let one = r#for::<String>([]).new("One", gen_one);
    let fl = one
        .clone()
        .with([prefixed])
        .generate(&x)
        .expect("With(prefixed)");
    assert_eq!(
        fl.iter().map(File::path).collect::<Vec<_>>(),
        ["wrapped/x"],
        "With(prefixed) made"
    );
    let zero: Jenny<'_, String> = Jenny::default();
    let fl = zero
        .with([|j: Jenny<'static, String>| j])
        .generate(&x)
        .expect("a wrapped zero Jenny");
    assert!(
        fl.is_empty(),
        "a wrapped zero Jenny made {} files",
        fl.len()
    );
    let fails = one
        .with([|_: Jenny<'static, String>| {
            r#for::<String>([]).new("Fails", |_: &String| -> Result<Option<File>, Error> {
                Err(Error::new("boom"))
            })
        }])
        .generate(&x);
    assert!(
        fails.is_err(),
        "the jenny a wrapper returns wasn't the one that ran"
    );
}

/// TestSplitSymbol, over the type names Rust gives fn items and closures.
#[test]
fn test_split_symbol() {
    for (sym, name) in [
        ("a::b::f", "f"),
        ("a::b::T::m", "T::m"),
        ("<a::b::T as a::b::Tr>::m", "T::m"),
        ("a::b::f<u8>", "f"),
        ("a::b::T<alloc::string::String>::m", "T::m"),
        ("<a::b::T<u8> as a::b::Tr<i8>>::m", "T::m"),
        ("a::b::f<fn(u8) -> u8>", "f"),
        ("core::option::Option<u8>::Some", "Option::Some"),
        ("a::b::f::{{closure}}", ""),
        ("a::b::f::{{closure}}::{{closure}}", ""),
        ("a::b::T::m::{{closure}}", ""),
        ("<a::b::T as a::b::Tr>::m::{{closure}}", ""),
        ("a::outer::inner", "inner"),
        ("a::b::functional", "functional"),
        ("main::main", "main"),
        ("f", "f"),
        ("", ""),
    ] {
        assert_eq!(split_symbol(sym), name, "split_symbol({sym:?})");
    }
}
