// Ported from github.com/sdboyer/hypercase/internal/registrytest/registrytest_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{Populated, key_paths};
use crate::internal::json;

/// Go: TestKeyPaths' inner.
#[derive(Serialize)]
struct Inner {
    a: String,
}

impl Populated for Inner {
    fn populated() -> Inner {
        Inner { a: "x".to_owned() }
    }
}

/// Go: TestKeyPaths' Embedded, which entry embeds.
#[derive(Serialize)]
struct Embedded {
    e: String,
}

/// Go: TestKeyPaths' struct{}, the element of a set.
#[derive(Serialize)]
struct Empty {}

/// Go: TestKeyPaths' entry, which serializes as encoding/json writes Go's:
/// its embedded struct's `e` among its keys, `Plain` and `Opts` by their
/// Go names, the field tagged `-,` as `-`, and the numbers of each kind.
#[derive(Serialize)]
struct Entry {
    #[serde(flatten)]
    embedded: Embedded,
    #[serde(rename = "Plain")]
    plain: String,
    #[serde(rename = "Opts", skip_serializing_if = "json::is_empty")]
    opts: String,
    #[serde(rename = "-")]
    dash: String,
    nested: Inner,
    ptr: Option<Inner>,
    list: Vec<Inner>,
    map: BTreeMap<String, Inner>,
    set: BTreeMap<String, Empty>,
    #[serde(skip_serializing_if = "json::is_empty")]
    count: i64,
    i8: i8,
    i16: i16,
    i32: i32,
    i64: i64,
    u: usize,
    u8: u8,
    u16: u16,
    u32: u32,
    u64: u64,
    uintptr: usize,
    f32: f32,
    f64: f64,
    text: Text,
}

/// Go: TestKeyPaths' text, a value encoding/json reads and writes as text,
/// whose field is unexported. Here its encoding is a string, whatever its
/// fields.
struct Text {
    s: String,
}

impl Serialize for Text {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.s)
    }
}

impl Populated for Entry {
    fn populated() -> Entry {
        Entry {
            embedded: Embedded { e: "x".to_owned() },
            plain: "x".to_owned(),
            opts: "x".to_owned(),
            dash: "x".to_owned(),
            nested: Inner::populated(),
            ptr: Some(Inner::populated()),
            list: vec![Inner::populated()],
            map: BTreeMap::from([("*".to_owned(), Inner::populated())]),
            set: BTreeMap::from([("*".to_owned(), Empty {})]),
            count: 1,
            i8: 1,
            i16: 1,
            i32: 1,
            i64: 1,
            u: 1,
            u8: 1,
            u16: 1,
            u32: 1,
            u64: 1,
            uintptr: 1,
            f32: 1.0,
            f64: 1.0,
            text: Text { s: "x".to_owned() },
        }
    }
}

/// TestKeyPaths: KeyPaths reads each key as the encoding writes it,
/// through nested structs, pointers, lists and maps. A map of empty structs
/// holds its key, and a number of each kind holds one.
/// A value the encoding writes as a string, whatever its fields, is one key.
///
/// Go's test also checks that KeyPaths reads an embedded struct's keys
/// among its parent's, a field with no tag, or a tag of only options, by
/// its Go name, and one tagged `-,` as `-`, as encoding/json names them by
/// reflection. Here a type's encoding is its `Serialize`: the embedded
/// struct is flattened into the entry, and each name is the field's
/// rename, Go's name.
#[test]
fn test_key_paths() {
    let want = [
        "-", "Opts", "Plain", "count", "e", "f32", "f64", "i16", "i32", "i64", "i8", "list",
        "list[].a", "map", "map.*", "map.*.a", "nested", "nested.a", "ptr", "ptr.a", "set",
        "set.*", "text", "u", "u16", "u32", "u64", "u8", "uintptr",
    ];
    assert_eq!(key_paths::<Entry>(), want, "KeyPaths");
}
