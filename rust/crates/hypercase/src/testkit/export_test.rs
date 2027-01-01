// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! An Observed's JSON is Go's json.Marshal of export_test.go's Observed,
//! and reads back as Go's json.Unmarshal reads it, but for the case of
//! members' names. Go has no test of its own for the encoding: Go's
//! encoding/json gives it, from the struct's tags, where here serde's
//! derive does, from the struct's attributes.

use std::collections::BTreeMap;

use super::{Claims, Observed, strs};

#[test]
fn a_record_holds_the_first_six_fields_and_what_else_is_set() {
    let o = Observed {
        record: "morphism".to_owned(),
        ..Observed::default()
    };
    assert_eq!(
        String::from_utf8(o.marshal()).unwrap(),
        r#"{"record":"morphism","update":false,"pkg":"","input":"","prefix":"","test":""}"#
    );
    let o = Observed {
        record: "morphism".to_owned(),
        update: true,
        pkg: "p".to_owned(),
        input: "corpus/a".to_owned(),
        prefix: "perturbation/t/".to_owned(),
        morphism: "l".to_owned(),
        as_update: true,
        ..Observed::default()
    };
    assert_eq!(
        String::from_utf8(o.marshal()).unwrap(),
        r#"{"record":"morphism","update":true,"pkg":"p","input":"corpus/a","prefix":"perturbation/t/","test":"","morphism":"l","asUpdate":true}"#
    );
}

#[test]
fn fields_are_in_go_order_by_their_tags() {
    let m = |k: &str, v: &str| BTreeMap::from([(k.to_owned(), v.to_owned())]);
    let o = Observed {
        record: "hypercase".to_owned(),
        update: true,
        pkg: "p".to_owned(),
        input: "c".to_owned(),
        prefix: "x/".to_owned(),
        test: "echo".to_owned(),
        fate: "runs".to_owned(),
        ran: true,
        writable: true,
        files: m("f", "1"),
        via: true,
        product: m("sheet/p", "2"),
        marked_with_files: true,
        on_value: true,
        view: m("sheet/v", "3"),
        root: m("sheet/r", "4"),
        path: vec!["b".to_owned(), "a".to_owned()],
        failed: true,
        kind: 2,
        file: "out/echo/f".to_owned(),
        body: "b".to_owned(),
        closing: "c".to_owned(),
        default: "d".to_owned(),
        form: "staged".to_owned(),
        this: "runs".to_owned(),
        claims: Some(Claims {
            does: "runs".to_owned(),
            ..Claims::default()
        }),
        declined: true,
        morphism: "l".to_owned(),
        as_update: true,
    };
    assert_eq!(
        String::from_utf8(o.marshal()).unwrap(),
        concat!(
            r#"{"record":"hypercase","update":true,"pkg":"p","input":"c","prefix":"x/","test":"echo","#,
            r#""fate":"runs","ran":true,"writable":true,"files":{"f":"1"},"via":true,"#,
            r#""product":{"sheet/p":"2"},"markedWithFiles":true,"onValue":true,"view":{"sheet/v":"3"},"#,
            r#""root":{"sheet/r":"4"},"path":["b","a"],"failed":true,"kind":2,"file":"out/echo/f","#,
            r#""body":"b","closing":"c","default":"d","form":"staged","this":"runs","#,
            r#""claims":{"does":"runs"},"declined":true,"morphism":"l","asUpdate":true}"#,
        )
    );
    assert_eq!(Observed::parse(&o.marshal()).unwrap(), o, "the round trip");
}

#[test]
fn claims_are_held_whole_and_empty_claims_are_kept() {
    let o = Observed {
        record: "note".to_owned(),
        claims: Some(Claims::default()),
        ..Observed::default()
    };
    let line = String::from_utf8(o.marshal()).unwrap();
    assert!(line.ends_with(r#""test":"","claims":{}}"#), "{line}");
    assert_eq!(Observed::parse(line.as_bytes()).unwrap(), o);

    let cl = Claims {
        does: "broken l".to_owned(),
        another: true,
        variant: "a".to_owned(),
        reruns: "b".to_owned(),
        reads: "c".to_owned(),
        unwritten: "d".to_owned(),
        cant_tell: "e".to_owned(),
        past_fresh: true,
        run_writes: true,
        may_write: "f".to_owned(),
        outcome: "g".to_owned(),
        differs: true,
        panic: true,
        nothing: true,
        marked_with_files: true,
        writes: "h".to_owned(),
        only_adds: vec!["i".to_owned(), "j".to_owned()],
        leaves: "k".to_owned(),
        removes: "l".to_owned(),
        removes_inputs: "m".to_owned(),
        writes_inputs: "n".to_owned(),
        rewrites_inputs: "o".to_owned(),
        owner_rewrites_inputs: "p".to_owned(),
    };
    let o = Observed {
        record: "note".to_owned(),
        claims: Some(cl),
        ..Observed::default()
    };
    let line = String::from_utf8(o.marshal()).unwrap();
    let want = concat!(
        r#""claims":{"does":"broken l","another":true,"variant":"a","reruns":"b","reads":"c","#,
        r#""unwritten":"d","cantTell":"e","pastFresh":true,"runWrites":true,"mayWrite":"f","#,
        r#""outcome":"g","differs":true,"panic":true,"nothing":true,"markedWithFiles":true,"writes":"h","#,
        r#""onlyAdds":["i","j"],"leaves":"k","removes":"l","removesInputs":"m","#,
        r#""writesInputs":"n","rewritesInputs":"o","ownerRewritesInputs":"p"}}"#,
    );
    assert!(line.ends_with(want), "{line}");
    assert_eq!(
        Observed::parse(line.as_bytes()).unwrap(),
        o,
        "the round trip"
    );
}

#[test]
fn maps_are_sorted_and_strings_escaped_as_go_escapes_them() {
    let o = Observed {
        record: "hypercase".to_owned(),
        files: BTreeMap::from([
            ("b".to_owned(), "<&>".to_owned()),
            ("a".to_owned(), "\"\n\u{2028}".to_owned()),
        ]),
        ..Observed::default()
    };
    let line = String::from_utf8(o.marshal()).unwrap();
    assert!(
        line.ends_with(r#""files":{"a":"\"\n\u2028","b":"\u003c\u0026\u003e"}}"#),
        "{line}"
    );
    assert_eq!(
        Observed::parse(line.as_bytes()).unwrap(),
        o,
        "the round trip"
    );
}

#[test]
fn bytes_that_are_no_utf8_are_each_u_fffd() {
    // A lone continuation byte, a sequence cut short, and an overlong
    // encoding: Go's json gives each byte of them its own U+FFFD, as
    // utf8.DecodeRune reads them, where from_utf8_lossy gives the cut
    // sequence one.
    let m = BTreeMap::from([("f".to_owned(), b"a\x80b\xe2\x82c\xc0\xafd".to_vec())]);
    assert_eq!(
        strs(&m)["f"],
        "a\u{fffd}b\u{fffd}\u{fffd}c\u{fffd}\u{fffd}d",
        "the file's text"
    );
    // U+FFFD itself, written whole, is kept.
    let m = BTreeMap::from([("f".to_owned(), "\u{fffd}".as_bytes().to_vec())]);
    assert_eq!(strs(&m)["f"], "\u{fffd}");
}

#[test]
fn a_record_reads_back_as_go_reads_it() {
    // As Go's json.Unmarshal does, serde_json leaves a field no member
    // names as it was, and skips a member that names no field. A member
    // names a field by its name exactly: Go's matches a tag case-blind,
    // where serde_json skips "Record", as a member that names no field.
    let o = Observed::parse(
        br#"{"record":"note","kind":3,"claims":{"does":"runs"},"extra":1,"Record":"hypercase"}"#,
    )
    .unwrap();
    assert_eq!(
        o,
        Observed {
            record: "note".to_owned(),
            kind: 3,
            claims: Some(Claims {
                does: "runs".to_owned(),
                ..Claims::default()
            }),
            ..Observed::default()
        }
    );
    assert!(
        Observed::parse(br#"{"kind":"x"}"#).is_err(),
        "a string kind"
    );
}
