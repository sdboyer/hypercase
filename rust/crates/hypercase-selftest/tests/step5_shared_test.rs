// Ported from github.com/sdboyer/hypercase/step5_shared_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 5: shared corpora. In the fixture shared, the root package, ., runs
//! echo, and ./b runs shout, over one corpus, testdata/script/. Each
//! package's update writes its files of twice in its own harness directory.

mod common;

use common::*;

const TWICE: &str = "testdata/script/twice.txtar";

/// The files of twice that the fixture shared's packages' updates write:
/// the root package's echo and b's shout, in their harness directories.
const ECHO_VALUES: &str = "testdata/hypercase/rust/_top/script/twice.hypercase/out/echo/values.txt";
const SHOUT_VALUES: &str = "testdata/hypercase/rust/b/script/twice.hypercase/out/shout/values.txt";

/// Removes the files of twice that both of the fixture shared's packages'
/// updates write. Go: stripShared.
fn strip_shared(s: &mut Sandbox) {
    s.remove_all(
        "testdata/hypercase/rust/_top/script",
        "remove the root package's files",
    );
    s.remove_all("testdata/hypercase/rust/b/script", "remove b's files");
}

fn text(data: Vec<u8>) -> String {
    String::from_utf8(data).expect("a UTF-8 archive")
}

#[test]
fn test_shared_corpus() {
    run("TestSharedCorpus", || {
        let mut s = sandbox("TestSharedCorpus", "shared");
        // A normal run only reads. To read the other package's files, it
        // takes the corpus root's lock shared, making the lock's file, which
        // git ignores, and it writes nothing else.
        let before = s.snapshot();
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", false, &[]);
        s.passes(&r);
        if !s.exists("testdata/.hypercase.lock") {
            s.error("the normal runs made no lock file at testdata/.hypercase.lock");
        }
        s.remove(
            "testdata/.hypercase.lock",
            "the lock, which the normal runs take to read each other's files",
        );
        s.unchanged(&before);

        // Each package judges only the files of its own harness directory,
        // and its update writes only those.
        s.write(SHOUT_VALUES, b"A1 SIX?\n", "edit b's file by hand");
        let edited = text(s.read(TWICE)).replacen(
            "-- in/do/out/values.txt --\nA1 6\n",
            "-- in/do/out/values.txt --\nA1 7\n",
            1,
        );
        s.write(TWICE, edited.as_bytes(), "change what echo prints");
        let r = s.run("b", "pkg-b", false, &[]);
        s.fails(&r, &["out/shout/values.txt differs"]);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.bytes_are(ECHO_VALUES, "A1 7\n");
        s.bytes_are(SHOUT_VALUES, "A1 SIX?\n");
        s.write(SHOUT_VALUES, b"A1 SIX\n", "restore b's file");

        // Two packages' updates write the same files in either order, and
        // run at once, as cargo test --workspace runs them, and neither
        // changes the archive or takes a lock.
        let archive = s.read(TWICE);
        strip_shared(&mut s);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        let ab = s.snapshot();
        strip_shared(&mut s);
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.unchanged(&ab);
        strip_shared(&mut s);
        let runs = s.parallel(&[
            ChildRun {
                pkg: ".",
                registration: "pkg-a",
                update: true,
            },
            ChildRun {
                pkg: "b",
                registration: "pkg-b",
                update: true,
            },
        ]);
        for r in &runs {
            s.passes(r);
        }
        s.unchanged(&ab);
        s.same(TWICE, &archive);
        s.cat_input(TWICE);
        if !s.exists("testdata/.hypercase.lock") {
            s.error("the updates left no lock file at testdata/.hypercase.lock");
        }
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// An update reads each archive again before it writes its hypercases' files,
/// and writes nothing for one whose bytes changed since its hypercases ran on
/// them. A change to another package's files doesn't stop it.
#[test]
fn test_update_rereads() {
    run("TestUpdateRereads", || {
        let mut s = sandbox("TestUpdateRereads", "shared");
        let base = text(s.read(TWICE));
        // A gap names a test, so the edit keeps the section well
        // formed.
        for edit in [
            "in/note/text",
            "comment",
            "flaws",
            "gaps\nformat/rust A1 prints as =6. Waits on sheets#8.",
        ] {
            let section = edit.split_once('\n').map_or(edit, |(a, _)| a);
            let archive = format!("{base}-- in/do/edit --\n{edit}\n").replacen(
                "-- in/do/out/",
                "-- in/note/text --\nA note.\n-- flaws --\ncircular\n-- gaps --\nshout/rust A1 is SIX. Waits on sheets#14.\n-- in/do/out/",
                1,
            );
            s.write(
                TWICE,
                archive.as_bytes(),
                &format!(
                    "echo's run adds a line to {section}, as a person's edit during the update would"
                ),
            );
            s.remove_all(
                "testdata/hypercase/rust/_top/script",
                "remove the root package's files",
            );
            let r = s.update("pkg-a", &[]);
            s.fails(
                &r,
                &["testdata/script/twice.txtar changed while the update ran: its bytes differ from those its hypercases ran on, so the update wrote nothing for it.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again."],
            );
            if s.exists(ECHO_VALUES) {
                s.error(format!(
                    "the update wrote the files of an archive whose {section} changed"
                ));
            }
            // The edit is made once, so the next update completes.
            let r = s.update("pkg-a", &[]);
            s.passes(&r);
            s.some_match(
                "/_top/script/twice.hypercase/out/echo/",
                "the update after the edit writes echo's files",
            );
        }
        s.cat_input(TWICE);

        // A change to another package's files doesn't stop the update.
        s.write(
            TWICE,
            format!("{base}-- in/do/edit --\n{SHOUT_VALUES}\n").as_bytes(),
            "echo's run adds a line to b's file",
        );
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.cat_input(TWICE);
        s.bytes_are(ECHO_VALUES, "A1 6\n");
        s.bytes_are(SHOUT_VALUES, "A1 SIX\nedited\n");
        s.done();
    });
}
