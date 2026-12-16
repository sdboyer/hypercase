// Ported from github.com/sdboyer/jenny/nil_test.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's tests here are of the nil-interface trap: a nil *Bytes returned as a
// File is not == nil, and jenny treats a nil pointer exactly as a nil File
// wherever user code hands it Files. A Rust File is never a pointer, and
// Option<File> stands where Go has a File that may be nil. What remains is
// that None is nothing generated, for every shape that returns one File,
// and that a File returned in place of another is the File it is.
//
// TestNilPointersInFiles is not ported: a Files cannot hold a nil, nor a
// FileMapper return one, nor Move be given one. Nor are the cases of
// TestFileMapperNilPointers in which a FileMapper returns a nil File.

use jenny::{Bytes, Error, File, Files, Jenny, Tree, new_file, new_tree, tree_mapper};

use crate::common::{Type, Words, ab, describe, must_gen, o2o, render_words, tree_name, ty, words};

/// maybe returns no Bytes unless yes, the "maybe nil" pattern. Go: a nil
/// *Bytes unless yes.
fn maybe(name: &str, yes: bool) -> Option<Bytes> {
    yes.then(|| new_file(name, name, &[]))
}

/// Go: maybeTree, a nil *Tree[words] unless yes.
fn maybe_tree(name: &str, yes: bool) -> Option<Tree<Words>> {
    yes.then(|| new_tree(name, words(&[name]), render_words, &[]))
}

/// Go: TestNilPointersAreNilFiles, with None for a nil pointer.
#[test]
fn test_nil_pointers_are_nil_files() {
    let yes = |t: &Type| t.name == "a";
    let words_tree = tree_name::<Words>();

    let tests: Vec<(&str, Jenny<'_, Type>, Vec<String>)> = vec![
        (
            "one to one, Bytes",
            ty().new("P", move |t: &Type| -> Result<Option<File>, Error> {
                Ok(maybe(&format!("{}.txt", t.name), yes(t)).map(Into::into))
            }),
            vec![r#"a.txt (P) jenny::Bytes "a.txt""#.to_owned()],
        ),
        (
            "one to one, Tree",
            ty().new("P", move |t: &Type| -> Result<Option<File>, Error> {
                Ok(maybe_tree(&format!("{}.txt", t.name), yes(t)).map(Into::into))
            }),
            vec![format!(r#"a.txt (P) {words_tree} "a.txt""#)],
        ),
        (
            "many to one, nil",
            ty().new("P", |_: &[Type]| -> Result<Option<File>, Error> {
                Ok(maybe("x", false).map(Into::into))
            }),
            vec![],
        ),
        (
            "many to one, non-nil",
            ty().new("P", |_: &[Type]| -> Result<Option<File>, Error> {
                Ok(maybe("x", true).map(Into::into))
            }),
            vec![r#"x (P) jenny::Bytes "x""#.to_owned()],
        ),
        (
            "one to many",
            ty().new("P", |t: &Type| -> Result<Files, Error> {
                Ok(Files(vec![
                    new_file(format!("{}.1", t.name), format!("{}.1", t.name), &[]).into(),
                    new_tree(
                        format!("{}.2", t.name),
                        words(&[&format!("{}.2", t.name)]),
                        render_words,
                        &[],
                    )
                    .into(),
                ]))
            }),
            vec![
                r#"a.1 (P) jenny::Bytes "a.1""#.to_owned(),
                format!(r#"a.2 (P) {words_tree} "a.2""#),
                r#"b.1 (P) jenny::Bytes "b.1""#.to_owned(),
                format!(r#"b.2 (P) {words_tree} "b.2""#),
            ],
        ),
        (
            "many to many",
            ty().new("P", |_: &[Type]| -> Result<Files, Error> {
                Ok(Files(vec![new_file("x", "x", &[]).into()]))
            }),
            vec![r#"x (P) jenny::Bytes "x""#.to_owned()],
        ),
    ];
    for (name, j, want) in tests {
        assert_eq!(describe(&must_gen(&j, &ab())), want, "{name}");
    }
}

/// Go: TestFileMapperNilPointers, of a FileMapper that returns a File
/// other than the one it is given: a TreeMapper after it still finds its
/// Tree. Go's returns a pointer to the Tree.
#[test]
fn test_file_mapper_nil_pointers() {
    let to_tree = |f: File| -> Result<File, Error> {
        Ok(new_tree(
            f.path(),
            words(&["from", "pointer"]),
            render_words,
            f.from(),
        )
        .into())
    };
    let shout = tree_mapper(|_: &File, w: &Words| {
        let mut w = w.clone();
        w.0.push("!".to_owned());
        Ok(w)
    });
    let fl = must_gen(&ty().new("O2O", o2o).map(to_tree).map(shout), &ab()[..1]);
    assert_eq!(
        describe(&fl),
        [format!(
            r#"a.o2o (O2O) {} "from pointer !""#,
            tree_name::<Words>()
        )]
    );
}
