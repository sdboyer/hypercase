// Ported from github.com/sdboyer/jenny/tree_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use jenny::{
    Error, File, FileMapper, Files, Jenny, bytes_mapper, bytes_of, r#move, new_file, new_tree,
    tree_mapper, tree_of,
};

use crate::common::{
    Type, Words, ab, contents, describe, is, must_gen, o2o, render_words, src, strmap, tree_name,
    ty, words,
};

/// Go: TestTreeIsNotRenderedUntilNeeded.
#[test]
fn test_tree_is_not_rendered_until_needed() {
    let renders = Arc::new(AtomicUsize::new(0));
    let render = {
        let renders = renders.clone();
        move |w: &Words| {
            renders.fetch_add(1, Ordering::Relaxed);
            render_words(w)
        }
    };
    let j = ty()
        .new("Words", move |t: &Type| -> Result<Option<File>, Error> {
            Ok(Some(
                new_tree(
                    format!("{}.txt", t.name),
                    words(&["hello", &t.name]),
                    render.clone(),
                    &[],
                )
                .into(),
            ))
        })
        .prefix("out");

    let fl = must_gen(&j, &ab());
    assert_eq!(
        renders.load(Ordering::Relaxed),
        0,
        "Generate rendered Trees"
    );
    assert!(
        tree_of::<Words>(&fl[0]).is_some(),
        "got {:?}, want a Tree of Words",
        fl[0]
    );
    assert!(
        fl[0].path() == "out/a.txt" && fl[0].from_string() == "Words",
        "Tree not placed and stamped: {} ({})",
        fl[0].path(),
        fl[0].from_string()
    );

    let jfs = j.generate_fs(&ab()).unwrap();
    assert_eq!(
        renders.load(Ordering::Relaxed),
        2,
        "GenerateFS rendered Trees"
    );
    assert_eq!(
        contents(&jfs.as_files()),
        strmap(&[("out/a.txt", "hello a"), ("out/b.txt", "hello b")])
    );
}

/// Go: TestTreeMapper.
#[test]
fn test_tree_mapper() {
    let shout = tree_mapper(|_: &File, w: &Words| {
        Ok(Words(w.0.iter().map(|s| s.to_uppercase()).collect()))
    });
    let j = ty().new("Mixed", |t: &Type| -> Result<Files, Error> {
        Ok(Files(vec![
            new_tree(
                format!("{}.words", t.name),
                words(&["hi", &t.name]),
                render_words,
                &[],
            )
            .into(),
            new_tree(
                format!("{}.num", t.name),
                42i64,
                |_: &i64| Ok(b"n".to_vec()),
                &[],
            )
            .into(),
            new_file(format!("{}.bytes", t.name), "bytes", &[]).into(),
        ]))
    });

    let fl = must_gen(&j.map(shout), &ab()[..1]);
    let want = [
        format!(r#"a.words (Mixed) {} "HI A""#, tree_name::<Words>()),
        format!(r#"a.num (Mixed) {} "n""#, tree_name::<i64>()),
        r#"a.bytes (Mixed) jenny::Bytes "bytes""#.to_owned(),
    ];
    assert_eq!(describe(&fl), want);
}

/// A TreeMapper after a BytesMapper is an error for a file that was a Tree
/// of its type, and only for that file: the BytesMapper rendered away the
/// tree the TreeMapper was meant for. Go: TestTreeMapperAfterBytesMapper.
#[test]
fn test_tree_mapper_after_bytes_mapper() {
    let exclaim = bytes_mapper(|_: &File, mut b: Vec<u8>| {
        b.push(b'!');
        Ok(b)
    });
    let shout = tree_mapper(|_: &File, w: &Words| {
        let mut w = w.clone();
        w.0.push("SHOUT".to_owned());
        Ok(w)
    });
    let r#gen = |fl: Vec<File>| -> Jenny<'static, Type> {
        ty().new("Mixed", move |_: &Type| -> Result<Files, Error> {
            Ok(Files(fl.clone()))
        })
    };
    let num: File = new_tree("a.num", 42i64, |_: &i64| Ok(b"n".to_vec()), &[]).into();
    let word_tree: File = new_tree("a.words", words(&["hi"]), render_words, &[]).into();

    // Files that were never a Tree of Words pass through, rendered or not.
    let fl = must_gen(
        &r#gen(vec![num, new_file("a.bytes", "bytes", &[]).into()])
            .map(exclaim.clone())
            .map(exclaim.clone())
            .map(shout.clone()),
        &ab()[..1],
    );
    assert_eq!(
        describe(&fl),
        [
            r#"a.num (Mixed) jenny::Bytes "n!!""#,
            r#"a.bytes (Mixed) jenny::Bytes "bytes!!""#
        ]
    );

    // A Tree of Words rendered by a BytesMapper is an error naming the
    // file, however many BytesMappers, Moves and Prefixes it went through
    // since.
    let moved = FileMapper::new(|f: File| {
        let p = format!("moved/{}", f.path());
        Ok(r#move(f, &p))
    });
    let err = r#gen(vec![word_tree.clone()])
        .map(exclaim.clone())
        .map(exclaim.clone())
        .map(moved)
        .prefix("out")
        .map(shout.clone())
        .generate(&ab()[..1])
        .expect_err("expected an error for a TreeMapper after a BytesMapper rendered its Tree");
    for s in [
        "out/moved/a.words",
        "BytesMapper",
        "TreeMapper",
        &tree_name::<Words>(),
    ] {
        assert!(
            err.to_string().contains(s),
            "error doesn't mention {s:?}: {err}"
        );
    }

    // In the right order, it's fine.
    let fl = must_gen(
        &r#gen(vec![word_tree.clone()])
            .map(shout.clone())
            .map(exclaim.clone()),
        &ab()[..1],
    );
    assert_eq!(
        describe(&fl),
        [r#"a.words (Mixed) jenny::Bytes "hi SHOUT!""#]
    );

    // A file rebuilt from the bytes is new content, with no record of a
    // Tree.
    let rebuilt = FileMapper::new(|f: File| {
        let data = f.render()?;
        Ok(new_file(f.path(), data, f.from()).into())
    });
    if let Err(err) = r#gen(vec![word_tree])
        .map(exclaim)
        .map(rebuilt)
        .map(shout)
        .generate(&ab()[..1])
    {
        panic!("unexpected error for a file rebuilt from bytes: {err}");
    }
}

/// The helpers that ask what a File holds. Go: TestFileHelpers, whose
/// cases of nil Files, nil pointers and pointers have no counterpart; nor
/// has IsNil.
#[test]
fn test_file_helpers() {
    let b: File = new_file("b", "data", &[]).into();
    let tr: File = new_tree("t", words(&["w"]), render_words, &[]).into();
    let other: File = new_tree("n", 1i64, |_: &i64| Ok(Vec::new()), &[]).into();

    let tests: [(&str, &File, Option<&str>, Option<Words>); 3] = [
        ("Bytes", &b, Some("data"), None),
        ("Tree", &tr, None, Some(words(&["w"]))),
        ("Tree, other T", &other, None, None),
    ];
    for (name, f, data, tree) in tests {
        assert_eq!(bytes_of(f), data.map(str::as_bytes), "{name}: BytesOf");
        assert_eq!(tree_of::<Words>(f), tree.as_ref(), "{name}: TreeOf");
    }
}

/// FileMappers made by jenny can be called directly, as ExampleFileMapper's
/// go_header does. Go: TestMakersNormalize, which calls them with a pointer
/// to a Tree, and with a nil one.
#[test]
fn test_makers_normalize() {
    let shout = tree_mapper(|_: &File, w: &Words| {
        let mut w = w.clone();
        w.0.push("!".to_owned());
        Ok(w)
    });
    let exclaim = bytes_mapper(|_: &File, mut b: Vec<u8>| {
        b.push(b'!');
        Ok(b)
    });
    let tr: File = new_tree("t", words(&["w"]), render_words, &[src("j")]).into();

    let got = shout.call(tr.clone()).unwrap();
    assert_eq!(
        tree_of::<Words>(&got),
        Some(&words(&["w", "!"])),
        "TreeMapper of a Tree"
    );
    let got = exclaim.call(tr).unwrap();
    assert_eq!(bytes_of(&got), Some(&b"w!"[..]), "BytesMapper of a Tree");
}

/// Go: TestTreeErrors, whose Tree with no render func has no counterpart.
#[test]
fn test_tree_errors() {
    let boom = Error::new("boom");
    let failing = ty().new("Bad", |t: &Type| -> Result<Option<File>, Error> {
        let boom = boom.clone();
        Ok(Some(
            new_tree(
                format!("{}.txt", t.name),
                words(&[]),
                move |_: &Words| Err(boom.clone()),
                &[],
            )
            .into(),
        ))
    });

    let err = failing.generate_fs(&ab()[..1]).unwrap_err();
    assert!(
        is(&err, &boom) && err.to_string().contains("a.txt"),
        "render error not reported with its path: {err}"
    );
}

/// Go: TestMove.
#[test]
fn test_move() {
    let renders = Arc::new(AtomicUsize::new(0));
    let render = {
        let renders = renders.clone();
        move |w: &Words| {
            renders.fetch_add(1, Ordering::Relaxed);
            render_words(w)
        }
    };
    let move_tests = FileMapper::new(|f: File| {
        let p = format!("tests/{}", f.path());
        Ok(r#move(f, &p))
    });
    let j = ty()
        .new("Words", move |t: &Type| -> Result<Option<File>, Error> {
            Ok(Some(
                new_tree(
                    format!("{}.txt", t.name),
                    words(&[&t.name]),
                    render.clone(),
                    &[],
                )
                .into(),
            ))
        })
        .map(move_tests)
        .prefix("out");

    let fl = must_gen(&j, &ab()[..1]);
    assert_eq!(renders.load(Ordering::Relaxed), 0, "Move rendered the Tree");
    assert!(
        tree_of::<Words>(&fl[0]).is_some()
            && fl[0].path() == "out/tests/a.txt"
            && fl[0].from_string() == "Words",
        "got {:?}, want out/tests/a.txt (Words) as a Tree",
        fl[0]
    );

    // Moved paths are validated like any other.
    let bad = ty()
        .new("O2O", o2o)
        .map(|f: File| -> Result<File, Error> { Ok(r#move(f, "../x")) });
    assert!(
        bad.generate(&ab()[..1]).is_err(),
        "expected error for a File moved outside the root"
    );
}
