// Ported from github.com/sdboyer/hypercase/internal/subtree/pack_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;

use super::{EXT, FormatError, UnpackError, pack, unpack};
use crate::internal::{conflict, txtar};

/// The directory of the shared cases: Go's testdata, read from the Go
/// tree. Go: testdata/pack.
fn cases_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../internal/subtree/testdata/pack")
}

/// The cases of `cases.json`, which the Go tests read too. Go:
/// readPackCases.
fn read_pack_cases() -> Value {
    let data = std::fs::read(cases_dir().join("cases.json")).expect("cases.json");
    serde_json::from_slice(&data).expect("cases.json is JSON")
}

/// A case's name and bytes, given as text or, for bytes that aren't text,
/// in hex. Go: caseBytes.bytes.
fn case_bytes(c: &Value) -> (String, Vec<u8>) {
    let name = c["name"].as_str().expect("a name").to_owned();
    if let Some(text) = c["text"].as_str() {
        return (name, text.as_bytes().to_vec());
    }
    let hex = c["hex"].as_str().expect("text or hex");
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect();
    (name, bytes)
}

/// TestPackShared: [`pack`] writes each case's members as the bytes of its
/// file in Go's `testdata/pack/`, and [`unpack`] reads the file back as its
/// members, in order of name; and [`unpack`] refuses each refused case at
/// its offset, with its message. The Go tests check the same files.
#[test]
fn test_pack_shared() {
    let cs = read_pack_cases();
    let packed = cs["packed"].as_array().expect("packed cases");
    let refused = cs["refused"].as_array().expect("refused cases");
    assert!(
        !packed.is_empty() && !refused.is_empty(),
        "cases.json has no cases"
    );
    for c in packed {
        let name = c["name"].as_str().expect("a name");
        let want =
            std::fs::read(cases_dir().join(format!("{name}{EXT}"))).expect("the case's file");
        let members: BTreeMap<String, Vec<u8>> = c["members"]
            .as_array()
            .expect("members")
            .iter()
            .map(case_bytes)
            .collect();
        let got = pack(&members).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert_eq!(got, want, "{name}: pack gives the file's bytes");
        let ms = unpack(&want).unwrap_or_else(|err| panic!("{name}: {err}"));
        let back: BTreeMap<String, Vec<u8>> = ms
            .iter()
            .map(|m| (m.name.clone(), m.data.clone()))
            .collect();
        let names: Vec<&str> = ms.iter().map(|m| m.name.as_str()).collect();
        let sorted: Vec<&str> = members.keys().map(String::as_str).collect();
        assert_eq!(
            names, sorted,
            "{name}: unpack gives the members in order of name"
        );
        assert_eq!(back, members, "{name}: unpack gives the members' bytes");
    }
    for c in refused {
        let (name, data) = case_bytes(c);
        let want = FormatError {
            path: String::new(),
            offset: c["offset"].as_u64().expect("an offset") as usize,
            msg: c["error"].as_str().expect("an error").to_owned(),
        };
        assert_eq!(unpack(&data), Err(UnpackError::Format(want)), "{name}");
    }
}

/// TestPackNoSections: txtar's reader finds no section in what [`pack`]
/// writes of a shared case's members, unless a member's bytes have a line
/// that starts with txtar's marker: no header of a packed file is a txtar
/// header.
#[test]
fn test_pack_no_sections() {
    let mut n = 0;
    for c in read_pack_cases()["packed"]
        .as_array()
        .expect("packed cases")
    {
        let name = c["name"].as_str().expect("a name");
        let members: BTreeMap<String, Vec<u8>> = c["members"]
            .as_array()
            .expect("members")
            .iter()
            .map(case_bytes)
            .collect();
        if members
            .values()
            .any(|b| b.starts_with(b"-- ") || b.windows(4).any(|w| w == b"\n-- "))
        {
            continue;
        }
        n += 1;
        let data = pack(&members).unwrap_or_else(|err| panic!("{name}: {err}"));
        let files = txtar::parse(&data).files;
        assert!(
            files.is_empty(),
            "{name}: txtar's reader finds {} sections in what pack writes, want none",
            files.len()
        );
    }
    assert!(
        n > 0,
        "cases.json has no case whose members have no txtar header"
    );
}

/// TestPackRefused: [`pack`] refuses a name that is empty or has a
/// newline, and writes nothing. A name that isn't UTF-8, which Go's test
/// has too, is no `String`.
#[test]
fn test_pack_refused() {
    for name in ["", "a\nb", "a\n"] {
        let members = BTreeMap::from([
            ("ok".to_owned(), b"x\n".to_vec()),
            (name.to_owned(), b"y\n".to_vec()),
        ]);
        assert!(
            pack(&members).is_err(),
            "pack of the member {name:?} succeeds"
        );
    }
}

/// TestFormatErrorPath: a [`FormatError`] names the packed file and the
/// byte offset.
#[test]
fn test_format_error_path() {
    let err = unpack(b"== a 1 ==\nxy").expect_err("a refusal");
    let UnpackError::Format(_) = err else {
        panic!("unpack gives {err:?}, want a FormatError");
    };
    assert_eq!(
        err.named(&format!("testdata/hypercase/go/_top/sheet/x{EXT}"))
            .to_string(),
        "testdata/hypercase/go/_top/sheet/x.hypercase, at byte 11: the 1 byte of the member a are followed by no newline"
    );
}

/// A packed file a merge left git's conflict markers in, inside a member's
/// bytes or around its header, is a [`conflict::Error`] at the first
/// marker's line, not a [`FormatError`], and a member whose bytes have
/// lines shaped like conflict markers reads back as it was. Go:
/// TestUnpackConflict.
#[test]
fn test_unpack_conflict() {
    let cases: &[(&str, &str, usize)] = &[
        (
            "in a member's bytes",
            "== out/echo/values.txt 5 ==\n<<<<<<< HEAD\nA1 7\n=======\nA1 8\n>>>>>>> main\n\n",
            28,
        ),
        (
            "around a header",
            "== out/echo/outcome 7 ==\npassed\n\n<<<<<<< HEAD\n== out/echo/values.txt 6 ==\nA1 77\n=======\n== out/echo/values.txt 5 ==\nA1 8\n>>>>>>> main\n\n",
            33,
        ),
    ];
    for (name, data, offset) in cases {
        let want = UnpackError::Conflict(conflict::Error {
            path: String::new(),
            offset: *offset,
        });
        assert_eq!(unpack(data.as_bytes()), Err(want), "{name}");
    }
    let members = BTreeMap::from([(
        "out/echo/merge.txt".to_owned(),
        b"<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> main\n".to_vec(),
    )]);
    let data = pack(&members).expect("a packed file");
    let ms = unpack(&data).expect("the members");
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].data, members["out/echo/merge.txt"]);
}

/// TestPackRoundTrip: members made at random, from a fixed seed, with the
/// names and bytes most likely to trip a reader, read back from their
/// packed form as they were, and that form is the one [`pack`] writes of
/// them again. Go's test uses Go's generator, so the two languages make
/// other members.
#[test]
fn test_pack_round_trip() {
    // splitmix64, from a fixed seed.
    let mut state: u64 = 0x2b7e_1516_28ae_d2a6;
    let mut next = |n: usize| {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    };
    let pieces: [&[u8]; 20] = [
        b"== ",
        b" ==",
        b"-- ",
        b" --",
        b"\n",
        b"\r",
        b"\r\n",
        b" ",
        b"=",
        b"-",
        b"/",
        b"a",
        b"Z",
        b"0",
        b"7 ==\n",
        b"== out/x 3 ==\n",
        b"-- out/x 3 --\n",
        b"\x00",
        b"\xff",
        "é".as_bytes(),
    ];
    for _ in 0..2000 {
        let mut members = BTreeMap::new();
        for _ in 0..next(6) {
            let mut name = Vec::new();
            for _ in 0..next(6) {
                name.extend_from_slice(pieces[next(pieces.len())]);
            }
            name.retain(|&b| b != b'\n');
            let Ok(name) = String::from_utf8(name) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let mut data = Vec::new();
            for _ in 0..next(10) {
                data.extend_from_slice(pieces[next(pieces.len())]);
            }
            members.insert(name, data);
        }
        let data = pack(&members).unwrap_or_else(|err| panic!("pack({members:?}): {err}"));
        check_round_trip(&data, &members);
    }
}

/// That `data`, a packed file, reads back as `members`, and is what
/// [`pack`] writes of them. Go: checkRoundTrip.
fn check_round_trip(data: &[u8], members: &BTreeMap<String, Vec<u8>>) {
    let again = pack(members).unwrap_or_else(|err| panic!("pack({members:?}): {err}"));
    assert_eq!(again, data, "pack({members:?})");
    let ms = unpack(data).unwrap_or_else(|err| panic!("unpack({data:?}): {err}"));
    let back: BTreeMap<String, Vec<u8>> = ms
        .iter()
        .map(|m| (m.name.clone(), m.data.clone()))
        .collect();
    let names: Vec<&str> = ms.iter().map(|m| m.name.as_str()).collect();
    let sorted: Vec<&str> = members.keys().map(String::as_str).collect();
    assert_eq!(
        names, sorted,
        "unpack({data:?}) gives the members in order of name"
    );
    assert_eq!(&back, members, "unpack({data:?})");
}
