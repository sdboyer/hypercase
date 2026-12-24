// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::type_name;
use std::collections::BTreeMap;

use super::spelling;

/// A type of this module, which type_name names by the crate's path to it.
struct Row;

/// TestSpelling: a registry's spelling of a Rust type is type_name's path with
/// each path in it shortened to its last module and its name, so a type of a
/// module of the crate is spelled `regfile_test::Row`, and each type of the
/// standard library's crates, `std`, `core` and `alloc`, by its name alone. A
/// name with no path, as `i64`, is spelled as it is, and so is all that is no
/// path, in a reference, a tuple, an array, a slice, a function or a trait
/// object alike. Every character that isn't ASCII is part of a name, as the
/// undertie in `a‿b` and a combining mark are. Go: reflect.Type's String, which
/// needs no test here.
#[test]
fn test_spelling() {
    for (path, want) in [
        ("sheet::Parsed", "sheet::Parsed"),
        ("sheets::sheet::Parsed", "sheet::Parsed"),
        (
            "alloc::boxed::Box<sheets::sheet::Parsed>",
            "Box<sheet::Parsed>",
        ),
        ("alloc::vec::Vec<sheets::sheet::Row>", "Vec<sheet::Row>"),
        ("alloc::string::String", "String"),
        ("i64", "i64"),
        ("&str", "&str"),
        (
            "core::option::Option<&mut alloc::vec::Vec<a::b::c::D>>",
            "Option<&mut Vec<c::D>>",
        ),
        (
            "(a::b::C, i64, [x::Y; 2], &[x::Y])",
            "(b::C, i64, [x::Y; 2], &[x::Y])",
        ),
        (
            "fn(a::b::C) -> core::result::Result<x::y::Z, alloc::string::String>",
            "fn(b::C) -> Result<y::Z, String>",
        ),
        (
            "alloc::boxed::Box<dyn core::ops::function::Fn(&a::b::C) -> std::path::PathBuf>",
            "Box<dyn Fn(&b::C) -> PathBuf>",
        ),
        ("hypercase::archive::fs::View", "fs::View"),
        ("crate::a\u{203f}b::Row", "a\u{203f}b::Row"),
        (
            "x::cafe\u{301}::Cafe\u{301}<x::y::Z>",
            "cafe\u{301}::Cafe\u{301}<y::Z>",
        ),
    ] {
        assert_eq!(spelling(path), want, "the spelling of {path}");
    }
    for (path, want) in [
        (type_name::<Row>(), "regfile_test::Row"),
        (
            type_name::<BTreeMap<String, Vec<Box<Row>>>>(),
            "BTreeMap<String, Vec<Box<regfile_test::Row>>>",
        ),
        (
            type_name::<Option<fn(&Row) -> u8>>(),
            "Option<fn(&regfile_test::Row) -> u8>",
        ),
    ] {
        assert_eq!(spelling(path), want, "the spelling of {path}");
    }
}
