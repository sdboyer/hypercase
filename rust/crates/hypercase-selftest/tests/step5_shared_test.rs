// Ported from github.com/sdboyer/hypercase/step5_shared_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 5: shared corpora. In the fixture shared, the root package, ., runs
//! echo, and ./b runs shout, over one corpus, testdata/script/.

mod common;

use common::*;

const TWICE: &str = "testdata/script/twice.txtar";

/// twice with neither package's sections.
fn stripped(s: &Sandbox) -> Vec<u8> {
    let data = s.read(TWICE);
    let at = find(&data, b"-- out/").expect("the archive's outputs");
    data[..at].to_vec()
}

fn text(data: Vec<u8>) -> String {
    String::from_utf8(data).expect("a UTF-8 archive")
}

#[test]
fn test_shared_corpus() {
    run("TestSharedCorpus", || {
        let mut s = sandbox("TestSharedCorpus", "shared");
        // A normal run only reads: it takes no lock and writes nothing.
        let before = s.snapshot();
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", false, &[]);
        s.passes(&r);
        s.unchanged(&before);

        // Each package judges only its own sections.
        let edited = text(s.read(TWICE))
            .replacen(
                "-- out/shout/rust/values.txt --\nA1 SIX\n",
                "-- out/shout/rust/values.txt --\nA1 SIX?\n",
                1,
            )
            .replacen(
                "-- in/do/out/values.txt --\nA1 6\n",
                "-- in/do/out/values.txt --\nA1 7\n",
                1,
            );
        s.write(
            TWICE,
            edited.as_bytes(),
            "edit b's section by hand, and change what echo prints",
        );
        let r = s.run("b", "pkg-b", false, &[]);
        s.fails(&r, &["out/shout/rust/values.txt differs"]);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        let got = s.read(TWICE);
        if !holds(&got, "-- out/echo/rust/values.txt --\nA1 7\n")
            || !holds(&got, "-- out/shout/rust/values.txt --\nA1 SIX?\n")
        {
            s.error(format!(
                "a's update should write its own section and leave b's as edited:\n{}",
                String::from_utf8_lossy(&got)
            ));
        }
        s.write(
            TWICE,
            text(got).replacen("A1 SIX?\n", "A1 SIX\n", 1).as_bytes(),
            "restore b's section",
        );

        // Two packages' updates give the same archive in either order, and
        // run at once, as cargo test --workspace runs them.
        let bare = stripped(&s);
        s.write(TWICE, &bare, "strip both packages' sections");
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        let ab = s.read(TWICE);
        s.write(TWICE, &bare, "strip both packages' sections");
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.same(TWICE, &ab);
        s.write(TWICE, &bare, "strip both packages' sections");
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
        s.same(TWICE, &ab);
        s.cat(TWICE);
        if !s.exists("testdata/.hypercase.lock") {
            s.error("the updates left no lock file at testdata/.hypercase.lock");
        }

        // One package's update puts another's section in its place, and never
        // changes its bytes.
        let mut moved = text(ab.clone()).replacen("-- out/echo/rust/values.txt --\nA1 7\n", "", 1)
            + "-- out/echo/rust/values.txt --\nA1 7\n";
        moved = moved.replacen("-- out/shout/rust/values.txt --\nA1 SIX\n", "", 1);
        moved = moved.replacen(
            "-- out/echo/",
            "-- out/shout/rust/values.txt --\nA1 SIX\n-- out/echo/",
            1,
        );
        s.write(TWICE, moved.as_bytes(), "move b's section before a's");
        let r = s.run("b", "pkg-b", false, &[]);
        s.passes(&r);
        let r = s.normal("pkg-a", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar has update-written sections out of their place.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to put them in place."],
        );
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.same(TWICE, &ab);
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// An update re-reads each archive under the lock, and writes nothing to
/// one whose hand-written sections changed since its cases ran on them.
#[test]
fn test_update_rereads() {
    run("TestUpdateRereads", || {
        let mut s = sandbox("TestUpdateRereads", "shared");
        let bare = text(stripped(&s));
        // A gap names a test, so the edit keeps the section well
        // formed.
        for edit in [
            "in/note/text",
            "comment",
            "flaws",
            "gaps\nformat/rust A1 prints as =6. Waits on sheets#8.",
        ] {
            let section = edit.split_once('\n').map_or(edit, |(a, _)| a);
            let archive = format!("{bare}-- in/do/edit --\n{edit}\n").replacen(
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
            let r = s.update("pkg-a", &[]);
            s.fails(
                &r,
                &["testdata/script/twice.txtar changed while the update ran: its comment or hand-written sections differ from those its cases ran on, so the update wrote nothing to it.\nRun FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace again."],
            );
            if holds(&s.read(TWICE), "-- out/echo/") {
                s.error(format!(
                    "the update wrote to an archive whose {section} changed"
                ));
            }
            // The edit is made once, so the next update completes.
            let r = s.update("pkg-a", &[]);
            s.passes(&r);
        }
        s.cat(TWICE);

        // A change to another package's sections doesn't stop the update.
        s.write(
            TWICE,
            format!(
                "{bare}-- in/do/edit --\nout/shout/rust/values.txt\n-- out/shout/rust/values.txt --\nA1 SIX\n"
            )
            .as_bytes(),
            "echo's run adds a line to b's section",
        );
        let r = s.update("pkg-a", &[]);
        s.passes(&r);
        s.cat(TWICE);
        let got = s.read(TWICE);
        if !holds(&got, "-- out/echo/rust/values.txt --\nA1 6\n")
            || !holds(&got, "-- out/shout/rust/values.txt --\nA1 SIX\nedited\n")
        {
            s.error(format!(
                "the update should write a's section, and keep b's as edited:\n{}",
                String::from_utf8_lossy(&got)
            ));
        }
        s.done();
    });
}
