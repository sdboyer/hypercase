// Ported from github.com/sdboyer/hypercase/subtree_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Where an update writes: everything it writes is under
//! testdata/hypercase/<lang>/<harness>/ at the top of the repository, its
//! package's harness directory, and people write the rest, the archives
//! included. Each test here is one of the things that layout is for.
//!
//! A test whose Go form skips, as when a directory with no write
//! permission can still be written, ends there and passes: libtest has no
//! skip a test can take once it runs.

mod common;

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use common::*;
use hypercase::archive::{self, LOCK_FILE};
use hypercase::internal::rootlock::{self, Lock};
use hypercase_selftest::fixtures::FIXTURE_UPDATE;
use hypercase_selftest::sandbox::{insert, rust_harness, set, show};

/// The fixture strip's export archive, which both its packages read.
const PRICES: &str = "testdata/export/prices.txtar";

/// The fixture strip's script archive. Go: plain.
const PLAIN: &str = "testdata/script/plain.txtar";

/// The fixture shared's archive. Go: twice.
const TWICE: &str = "testdata/script/twice.txtar";

/// The fixture chain's archive of an export whose files are named as a
/// case's files are. Go: names.
const NAMES: &str = "testdata/export/names.txtar";

const fn child(pkg: &'static str, registration: &'static str) -> ChildRun<'static> {
    ChildRun {
        pkg,
        registration,
        update: true,
    }
}

/// The update over the whole fixture strip, as cargo test --workspace runs
/// it: both packages at once. Go: stripModule.
const STRIP_MODULE: [ChildRun<'static>; 2] = [child("", "strip-a"), child("b", "strip-b")];

/// The sandbox's files that differ from a snapshot: added, removed or
/// changed, sorted, outside .git/. Go: changedSince.
fn changed_since(s: &Sandbox, before: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let after = s.snapshot();
    let mut changed: Vec<String> = before
        .iter()
        .filter(|(p, data)| after.get(*p) != Some(*data))
        .map(|(p, _)| p.clone())
        .chain(after.keys().filter(|p| !before.contains_key(*p)).cloned())
        .filter(|p| !p.starts_with(".git/"))
        .collect();
    changed.sort();
    changed
}

/// Checks every file that differs from a snapshot is below one of the
/// directories, or is one of the files, `prefixes` names, and that some
/// file does, and notes them. Go: changesOnlyUnder.
fn changes_only_under(
    s: &mut Sandbox,
    before: &BTreeMap<String, Vec<u8>>,
    what: &str,
    prefixes: &[&str],
) -> Vec<String> {
    let changed = changed_since(s, before);
    if changed.is_empty() {
        s.error(format!("{what} changed no file"));
    }
    for p in &changed {
        if !prefixes.iter().any(|pre| p.starts_with(pre)) {
            s.error(format!(
                "{what} changed {p}, which is under none of {}",
                prefixes.join(", ")
            ));
        }
    }
    s.note(&format!("{what} changed:"));
    for p in &changed {
        s.note(&format!("  {p}"));
    }
    changed
}

/// Runs one child, and records nothing: the output of a package that runs
/// its inputs at once is in no fixed order. Go: quiet, which records that
/// the child ran in a sandbox whose transcript no test compares.
fn quiet(s: &mut Sandbox, c: ChildRun<'static>) {
    let env = if c.update {
        vec![format!("{FIXTURE_UPDATE}=1")]
    } else {
        Vec::new()
    };
    let env: Vec<&str> = env.iter().map(String::as_str).collect();
    let r = s.exec(c.pkg, c.registration, &env, &[]);
    if !r.ok() {
        s.error(format!(
            "the run of {} failed:\n{}",
            c.registration, r.output
        ));
    }
}

/// Runs the update as [`Sandbox::settle`] does, and records only that it
/// ran. Go: settleQuiet.
fn settle_quiet(s: &mut Sandbox, runs: &[ChildRun<'_>]) {
    for pass in 1.. {
        let before = s.snapshot();
        s.exec_parallel(runs);
        if before == s.snapshot() {
            s.note("the update, run until a pass changes nothing");
            return;
        }
        if pass == 5 {
            s.error(format!(
                "the update still changes files after {pass} passes"
            ));
            return;
        }
    }
}

/// The .gitattributes of a repository that runs hypercase: neither an
/// archive nor what an update writes is text whose line ends git changes,
/// and what an update writes is generated. Go: attributes.
const ATTRIBUTES: &str =
    "* text=auto eol=lf\n*.txtar -text\ntestdata/hypercase/** -text linguist-generated\n";

/// The input of the merge tests: three trees of instructions, which echo
/// follows one at a time, at each revision of the package's code. Go:
/// mergeArchive and mergeInput.
const MERGE_ARCHIVE: &str = "testdata/script/twice.txtar";
const MERGE_INPUT: &str = "A1 is twice B1, which each tree of instructions says another way.\n-- in/alt/out/values.txt --\nA1 6.0\n-- in/do/out/values.txt --\nA1 6\n-- in/other/out/values.txt --\nA1 six\n";

/// The paths git left unmerged. Go: conflicts.
fn conflicts(s: &mut Sandbox) -> Vec<String> {
    let out = s.git(&["diff", "--name-only", "--diff-filter=U"]);
    out.split_whitespace().map(str::to_owned).collect()
}

/// The names of the sections of an archive that a conflict of git's merge
/// is in: for each region between <<<<<<< and >>>>>>>, the section the
/// region starts in and each section a marker inside it begins. Go:
/// conflictedSections.
fn conflicted_sections(data: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = String::new();
    let mut inside = false;
    for line in String::from_utf8_lossy(data).split('\n') {
        if line.starts_with("<<<<<<< ") {
            inside = true;
            names.push(current.clone());
        } else if line.starts_with(">>>>>>> ") {
            inside = false;
        } else if let Some(name) = line.strip_prefix("-- ").and_then(|l| l.strip_suffix(" --")) {
            current = name.to_owned();
            if inside {
                names.push(current.clone());
            }
        }
    }
    names
}

/// A merge conflict under testdata/hypercase/ is over what an update
/// wrote, and is resolved by taking main's side and running the update; a
/// conflict in an archive is over an input. A branch is one revision of
/// the code under test or of the input, and the update at it; main is
/// merged into the branch, as a person brings a branch up to date. `why`
/// says what each side changes; `main_code` and `branch_code` are the
/// registrations at main's and the branch's tips; `main_input` and
/// `branch_edit` are the input's do/ line at each tip, or "" for the
/// base's.
fn merge_conflicts(
    name: &str,
    why: &str,
    main_code: &str,
    branch_code: &str,
    main_input: &str,
    branch_edit: &str,
) {
    let test = format!("TestMergeConflictsSortByPath/{name}");
    run(&test, || {
        let mut s = sandbox(&test, "empty");
        s.note(why);
        s.write(
            ".gitattributes",
            ATTRIBUTES.as_bytes(),
            "what the repository says of its files",
        );
        s.write(MERGE_ARCHIVE, MERGE_INPUT.as_bytes(), "an input");
        let r = s.update("merge-do", &[]);
        s.passes(&r);
        s.commit("the base");
        s.git(&["checkout", "-q", "-b", "branch"]);
        if !branch_edit.is_empty() {
            s.edit(
                MERGE_ARCHIVE,
                "change the input on the branch",
                set("in/do/out/values.txt", branch_edit),
            );
        }
        let r = s.update(branch_code, &[]);
        s.passes(&r);
        s.commit("the branch");
        s.git(&["checkout", "-q", "main"]);
        if !main_input.is_empty() {
            s.edit(
                MERGE_ARCHIVE,
                "change the input on main",
                set("in/do/out/values.txt", main_input),
            );
        }
        let r = s.update(main_code, &[]);
        s.passes(&r);
        s.commit("main");
        s.git(&["checkout", "-q", "branch"]);

        let (_, ok) = s.git_may(&["merge", "-q", "main"]);
        assert!(!ok, "main merged into the branch with no conflict");
        let mut in_archives = Vec::new();
        for p in conflicts(&mut s) {
            if p.starts_with("testdata/hypercase/") {
            } else if p.ends_with(".txtar") {
                for name in conflicted_sections(&s.read(&p)) {
                    if !archive::hand_written(&name) {
                        s.error(format!(
                            "{p} has a conflict in {name}, which an update writes"
                        ));
                    }
                }
                in_archives.push(p);
            } else {
                s.error(format!(
                    "{p} has a conflict, and is neither an archive nor under testdata/hypercase/"
                ));
            }
        }
        let want_archive = !main_input.is_empty();
        if !in_archives.is_empty() != want_archive {
            s.error(format!("the archives with a conflict are {in_archives:?}; want a conflict in an archive only where both sides changed the input"));
        }

        // A person resolves the input, takes main's side of everything an
        // update writes, and runs the update.
        if !in_archives.is_empty() {
            s.git(&["checkout", "--ours", "--", MERGE_ARCHIVE]);
        }
        s.git(&["checkout", "--theirs", "--", "testdata/hypercase"]);
        let r = s.update(main_code, &[]);
        s.passes(&r);
        s.commit("merge main");
        let r = s.normal(main_code, &[]);
        s.passes(&r);
        s.done();
    });
}

#[test]
fn test_merge_conflicts_sort_by_path_outputs() {
    merge_conflicts(
        "outputs",
        "main and the branch each change the code, and so the outputs",
        "merge-alt",
        "merge-other",
        "",
        "",
    );
}

#[test]
fn test_merge_conflicts_sort_by_path_input_on_branch() {
    merge_conflicts(
        "input-on-branch",
        "main changes the code; the branch changes the input",
        "merge-alt",
        "merge-do",
        "",
        "A1 7\n",
    );
}

#[test]
fn test_merge_conflicts_sort_by_path_input_on_both() {
    merge_conflicts(
        "input-on-both",
        "main and the branch each change the input",
        "merge-do",
        "merge-do",
        "A1 8\n",
        "A1 7\n",
    );
}

/// An update rewrites no file a person edits. After an input changes, the
/// workspace's update changes only files under testdata/hypercase/, and
/// every archive is as the person left it.
#[test]
fn test_update_writes_only_its_directory() {
    run("TestUpdateWritesOnlyItsDirectory", || {
        let mut s = sandbox("TestUpdateWritesOnlyItsDirectory", "strip");
        s.settle(&STRIP_MODULE);
        s.edit(
            PRICES,
            "change an input both packages read",
            set("in/import/out/quote/A1", "4\n"),
        );
        let before = s.snapshot();
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        changes_only_under(
            &mut s,
            &before,
            "the workspace's update",
            &["testdata/hypercase/"],
        );
        s.done();
    });
}

/// What an update writes is stored as the code made it, byte for byte: a
/// file with no final newline, one with a line shaped like an archive's
/// section marker, and one with CRLF line ends. This is a case's outputs.
#[test]
fn test_outputs_byte_for_byte_outputs() {
    run("TestOutputsByteForByte/outputs", || {
        let mut s = sandbox("TestOutputsByteForByte/outputs", "cant-hold");
        s.write(
            "testdata/script/crlf.txtar",
            b"The output has CRLF line ends.\n-- in/do/crlf/values.txt --\nA1 6\nB1 3\n",
            "an output with CRLF line ends",
        );
        let r = s.update("echo", &[]);
        s.passes(&r);
        let dir = format!("{}script/", rust_harness("."));
        s.bytes_are(&format!("{dir}no-newline/out/echo/values.txt"), "A1 6");
        s.bytes_are(
            &format!("{dir}marker/out/echo/values.txt"),
            "A1 6\n-- x --\n",
        );
        s.bytes_are(
            &format!("{dir}crlf/out/echo/values.txt"),
            "A1 6\r\nB1 3\r\n",
        );
        let r = s.normal("echo", &[]);
        s.passes(&r);
        s.done();
    });
}

/// What an update writes is stored byte for byte: a file converter's
/// product.
#[test]
fn test_outputs_byte_for_byte_product() {
    run("TestOutputsByteForByte/product", || {
        let mut s = sandbox("TestOutputsByteForByte/product", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        s.edit(
            NAMES,
            "import makes a file with no final newline",
            insert("in/import/nonl/quote/x", "x\n", "via/"),
        );
        s.edit(
            NAMES,
            "import makes a file with a line shaped like a section marker",
            insert("in/import/marker/quote/y", "y\n", "via/"),
        );
        let r = s.update("chain", &[]);
        s.passes(&r);
        let dir = format!("{}export/names/via/import/quote/", rust_harness("."));
        s.bytes_are(&format!("{dir}x"), "x");
        s.bytes_are(&format!("{dir}y"), "y\n-- x --\n");
        let r = s.normal("chain", &[]);
        s.passes(&r);
        s.done();
    });
}

/// What an update writes is stored byte for byte: the inputs a
/// perturbation makes, and its case's outputs.
#[test]
fn test_outputs_byte_for_byte_perturbation() {
    run("TestOutputsByteForByte/perturbation", || {
        let mut s = sandbox(
            "TestOutputsByteForByte/perturbation",
            "perturbation-failures",
        );
        // Go's -test.run=^TestCorpus$/^script$/^marker$.
        let only = ["script/marker/"];
        let r = s.update("poke", &only);
        s.passes(&r);
        let dir = format!("{}script/marker/perturbation/poke/", rust_harness("."));
        s.bytes_are(&format!("{dir}in/do/out/m.txt"), "a\n-- x --\n");
        s.bytes_are(&format!("{dir}out/echo/m.txt"), "a\n-- x --\n");
        let r = s.normal("poke", &only);
        s.passes(&r);
        s.done();
    });
}

/// Removing a package that registers with hypercase, or adding one,
/// changes only its test file and its harness directory. In the fixture
/// shared, ./b runs shout over the root package's corpus.
#[test]
fn test_harness_touches_only_its_directory() {
    run("TestHarnessTouchesOnlyItsDirectory", || {
        let mut s = sandbox("TestHarnessTouchesOnlyItsDirectory", "shared");
        s.settle(&[child("", "pkg-a"), child("b", "pkg-b")]);
        let b_dir = rust_harness("b");
        let test_file = "b/tests/corpus.rs";
        let test = s.read(test_file);

        let before = s.snapshot();
        s.remove(test_file, "remove the package b");
        let r = s.normal("pkg-a", &[]);
        s.fails(&r, &[&b_dir]);
        s.remove_all(&b_dir, "delete its harness directory, as the run says");
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        // The root package's normal run makes the corpus root's lock file,
        // to read b's files in its root-package check, before b is gone.
        let lock = format!("testdata/{LOCK_FILE}");
        changes_only_under(&mut s, &before, "removing b", &[test_file, &b_dir, &lock]);

        let before = s.snapshot();
        s.write(test_file, &test, "add the package b again");
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        changes_only_under(
            &mut s,
            &before,
            "adding b, and its update",
            &[test_file, &b_dir],
        );
        let r = s.normal("pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// Drops prices's hand-written variant doubled: each of its hand-written
/// sections.
fn drop_doubled(a: &mut archive::Archive) {
    a.sections.retain(|sec| {
        !(archive::parse_member(&sec.name).is_ok_and(|m| m.hand_written())
            && sec.name.starts_with("variant/doubled/"))
    });
}

/// prices drops its hand-written variant doubled, whose files of import
/// the root package's harness directory has until the root package's
/// update deletes them. ./b reads import's files from there, and leaves
/// out those of a variant the archive no longer lists, so its update, run
/// before the root package's, runs no case of doubled and writes none of
/// its files, and its normal run then runs none either and passes. The
/// root package's normal run fails on its stale entry, and once its update
/// deletes it, both normal runs pass.
#[test]
fn test_stale_variant_of_owner() {
    run("TestStaleVariantOfOwner", || {
        let mut s = sandbox("TestStaleVariantOfOwner", "strip");
        s.settle(&STRIP_MODULE);
        s.edit(PRICES, "drop the variant doubled", drop_doubled);
        let r = s.run("b", "strip-b", true, &[]);
        s.passes(&r);
        s.lacks(&r, &["variant/doubled"]);
        s.none_match(
            "rust/b/export/prices/variant/doubled/",
            "./b's update should write nothing of a variant the archive no longer lists",
        );
        s.some_match(
            "rust/~/export/prices/variant/doubled/",
            "only the root package's update deletes its files",
        );
        let nb = s.run("b", "strip-b", false, &[]);
        s.passes(&nb);
        s.lacks(&nb, &["variant/doubled"]);
        let r = s.normal("strip-a", &[]);
        s.fails(
            &r,
            &[&format!(
                "{}export/prices/variant/doubled/ is left by an update",
                rust_harness(".")
            )],
        );
        let r = s.update("strip-a", &[]);
        s.passes(&r);
        s.none_match(
            "/variant/doubled/",
            "the root package's update should have deleted its files of doubled",
        );
        let r = s.normal("strip-a", &[]);
        s.passes(&r);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        s.done();
    });
}

/// What [`stale_entries`] says of each stale entry, after naming it: the
/// update that deletes it.
const DELETE_IT: &str = "Run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to delete it.";

/// What [`stale_entries`] checks of a change: why it leaves what it does,
/// and what the update deletes and keeps, as parts of paths under
/// testdata/hypercase/. Go: TestStaleEntries's table.
struct StaleCase {
    why: &'static str,
    gone: &'static [&'static str],
    kept: &'static [&'static str],
}

/// What [`stale_entries`] checks of the change `name` names.
fn stale_case(name: &str) -> StaleCase {
    match name {
        "archive" => StaleCase {
            why: "the archive plain is deleted",
            gone: &["/script/plain/"],
            kept: &["/export/prices/"],
        },
        "test" => StaleCase {
            why: "./b no longer registers list",
            gone: &["/out/list/"],
            kept: &["/out/evaluate/"],
        },
        "owner" => StaleCase {
            why: "list moves from ./b to the root package",
            gone: &[
                "rust/b/export/prices/out/list/",
                "rust/b/script/plain/out/list/",
            ],
            kept: &["rust/b/export/prices/out/evaluate/"],
        },
        "perturbation" => StaleCase {
            why: "both packages drop louder from the export type",
            gone: &["/perturbation/louder/"],
            kept: &["/export/prices/out/"],
        },
        "variant" => StaleCase {
            why: "prices no longer lists the variant doubled",
            gone: &["/variant/doubled/"],
            kept: &["/variant/more/"],
        },
        "check" => StaleCase {
            why: "./b no longer registers the check products",
            gone: &["rust/b/checks/products.txt"],
            kept: &["rust/~/checks/cases.txt"],
        },
        "left" => StaleCase {
            why: "files a converter, a test, a perturbation and a corpus no longer registered left",
            gone: &[
                "/via/gone/",
                "/out/nutrition/",
                "/perturbation/gone/",
                "/recipes/",
            ],
            kept: &["/export/prices/via/import/"],
        },
        _ => panic!("no change {name}"),
    }
}

/// Makes the change `name` names, and returns the workspace's packages after
/// it. Go: TestStaleEntries's change.
fn stale_change(s: &mut Sandbox, name: &str) -> [ChildRun<'static>; 2] {
    let (a, b) = (rust_harness("."), rust_harness("b"));
    match name {
        "archive" => {
            s.remove(PLAIN, "delete an archive");
            STRIP_MODULE
        }
        "test" => {
            s.note("b's code drops list");
            [child("", "strip-a"), child("b", "strip-b-nolist")]
        }
        "owner" => {
            s.note("list moves from b to the root package");
            [child("", "strip-a-list"), child("b", "strip-b-nolist")]
        }
        "perturbation" => {
            s.note("both packages' code drops louder");
            [child("", "strip-a-plain"), child("b", "strip-b-plain")]
        }
        "variant" => {
            s.edit(PRICES, "drop the variant doubled", drop_doubled);
            STRIP_MODULE
        }
        "check" => {
            s.note("b's code drops the check products");
            [child("", "strip-a"), child("b", "strip-b-nocheck")]
        }
        "left" => {
            s.write(
                &format!("{a}export/prices/via/gone/quote/A1"),
                b"3\n",
                "a dropped file converter's product",
            );
            s.write(
                &format!("{b}export/prices/out/nutrition/outcome"),
                b"passed\n",
                "a dropped test's outcome",
            );
            s.write(
                &format!("{b}export/prices/variant/doubled/out/nutrition/outcome"),
                b"passed\n",
                "a dropped test's outcome in a variant",
            );
            s.write(
                &format!("{b}export/prices/perturbation/gone/in/import/out/quote/A1"),
                b"3\n",
                "a dropped perturbation's input",
            );
            s.write(
                &format!("{a}recipes/soup/out/parse/outcome"),
                b"passed\n",
                "the outcome of a corpus no type is of",
            );
            STRIP_MODULE
        }
        _ => panic!("no change {name}"),
    }
}

/// An update deletes what it wrote that nothing it registers or reads
/// would write again: the files of an input whose archive is gone, of a
/// test or file converter or perturbation the package no longer registers,
/// of a hand-written variant the archive no longer lists, of a corpus check
/// the package no longer registers, and of a corpus the package registers
/// no type of. A normal run fails on each, naming the update. What decides
/// is registration and the archives on disk, so an update filtered to no
/// input deletes the same.
fn stale_entries(name: &str, filtered: bool) {
    let test = format!(
        "TestStaleEntries/{name}/{}",
        if filtered { "filtered" } else { "whole" }
    );
    run(&test, || {
        let tt = stale_case(name);
        let mut s = sandbox(&test, "strip");
        s.note(tt.why);
        s.settle(&STRIP_MODULE);
        let runs = stale_change(&mut s, name);
        let n = s.run(runs[0].pkg, runs[0].registration, false, &[]);
        let nb = s.run(runs[1].pkg, runs[1].registration, false, &[]);
        if n.ok() && nb.ok() {
            s.error(format!(
                "the normal runs pass, and should fail on what is left now that {}",
                tt.why
            ));
        }
        if !format!("{}\n{}", n.text(), nb.text()).contains(DELETE_IT) {
            s.error(format!(
                "the normal runs' output doesn't have {DELETE_IT:?}:\n{}\n{}",
                show(&n),
                show(&nb)
            ));
        }
        let mut args: Vec<&str> = Vec::new();
        if filtered {
            s.note("an update filtered to no input");
            // Go's -test.run=^TestCorpus$/^none$.
            args = vec!["none"];
        }
        for r in runs {
            s.run(r.pkg, r.registration, true, &args);
        }
        for g in tt.gone {
            s.none_match(
                g,
                &format!("the update should have deleted it, since {}", tt.why),
            );
        }
        for k in tt.kept {
            s.some_match(k, "the update should have kept it");
        }
        for r in s.settle(&runs) {
            s.passes(&r);
        }
        s.done();
    });
}

#[test]
fn test_stale_entries_archive_whole() {
    stale_entries("archive", false);
}

#[test]
fn test_stale_entries_archive_filtered() {
    stale_entries("archive", true);
}

#[test]
fn test_stale_entries_test_whole() {
    stale_entries("test", false);
}

#[test]
fn test_stale_entries_test_filtered() {
    stale_entries("test", true);
}

#[test]
fn test_stale_entries_owner_whole() {
    stale_entries("owner", false);
}

#[test]
fn test_stale_entries_owner_filtered() {
    stale_entries("owner", true);
}

#[test]
fn test_stale_entries_perturbation_whole() {
    stale_entries("perturbation", false);
}

#[test]
fn test_stale_entries_perturbation_filtered() {
    stale_entries("perturbation", true);
}

#[test]
fn test_stale_entries_variant_whole() {
    stale_entries("variant", false);
}

#[test]
fn test_stale_entries_variant_filtered() {
    stale_entries("variant", true);
}

#[test]
fn test_stale_entries_check_whole() {
    stale_entries("check", false);
}

#[test]
fn test_stale_entries_check_filtered() {
    stale_entries("check", true);
}

#[test]
fn test_stale_entries_left_whole() {
    stale_entries("left", false);
}

#[test]
fn test_stale_entries_left_filtered() {
    stale_entries("left", true);
}

/// A file a case no longer makes is no stale entry: the update leaves it,
/// a normal run reports it, and strip removes it.
#[test]
fn test_stale_entries_unmade() {
    run("TestStaleEntries/unmade", || {
        let mut s = sandbox("TestStaleEntries/unmade", "strip");
        s.settle(&STRIP_MODULE);
        let old = format!("{}export/prices/out/list/old.txt", rust_harness("b"));
        s.write(&old, b"stale\n", "an output list no longer makes");
        s.run("b", "strip-b", true, &[]);
        if !s.exists(&old) {
            s.error(format!(
                "the update deleted {old}, a file of a case that ran, which it leaves"
            ));
        }
        let r = s.run("b", "strip-b", false, &[]);
        s.fails(&r, &["old.txt"]);
        let r = s.strip(&[]);
        s.passes(&r);
        if s.exists(&old) {
            s.error(format!("strip left {old}"));
        }
        s.done();
    });
}

/// An archive with a problem of form still exists, so the update keeps
/// its files.
#[test]
fn test_stale_entries_form() {
    run("TestStaleEntries/form", || {
        let mut s = sandbox("TestStaleEntries/form", "strip");
        s.settle(&STRIP_MODULE);
        s.edit(PRICES, "give prices a problem of form", set("bogus", "x\n"));
        for r in STRIP_MODULE {
            s.run(r.pkg, r.registration, true, &[]);
        }
        s.some_match(
            "rust/b/export/prices/out/list/",
            "an archive with a problem of form still exists, so its files are kept",
        );
        s.done();
    });
}

/// Under a corpus root below the workspace root, corp, a normal run's
/// reasons for each stale entry name the corpus and the archive by their
/// paths from the workspace root, where a person finds them, and the
/// update deletes the entries.
#[test]
fn test_stale_under_corpus_root() {
    run("TestStaleUnderCorpusRoot", || {
        let mut s = sandbox("TestStaleUnderCorpusRoot", "shared");
        let a = rust_harness(".");
        let twice = s.read(TWICE);
        s.write(
            "corp/testdata/script/twice.txtar",
            &twice,
            "a corpus under the root corp",
        );
        s.write(
            "corp/testdata/script/again.txtar",
            &twice,
            "a second archive",
        );
        let r = s.update("corp-a", &[]);
        s.passes(&r);
        s.remove(
            "corp/testdata/script/again.txtar",
            "delete the second archive",
        );
        s.write(
            &format!("{a}script/twice/out/gone/outcome"),
            b"passed\n",
            "a dropped test's outcome",
        );
        s.write(
            &format!("{a}script/twice/perturbation/gone/out/echo/outcome"),
            b"passed\n",
            "the outcome of a perturbation no corpus type lists",
        );
        s.write(
            &format!("{a}grid/x/out/echo/outcome"),
            b"passed\n",
            "the outcome of a corpus no type is of",
        );
        let r = s.normal("corp-a", &[]);
        s.fails(
            &r,
            &[
                &format!("{a}script/again/ is left by an update, and no update of the package writes it any longer: corp/testdata/script/again.txtar is gone.\n{DELETE_IT}"),
                &format!("{a}script/twice/out/gone/ is left by an update, and no update of the package writes it any longer: the package owns no test gone over corp/testdata/script/.\n{DELETE_IT}"),
                &format!("{a}script/twice/perturbation/gone/ is left by an update, and no update of the package writes it any longer: the corpus type of corp/testdata/script/ lists no perturbation gone.\n{DELETE_IT}"),
                &format!("{a}grid/ is left by an update, and no update of the package writes it any longer: the package registers no corpus type of corp/testdata/grid/.\n{DELETE_IT}"),
            ],
        );
        let r = s.update("corp-a", &[]);
        s.passes(&r);
        s.none_match(
            "/script/again/",
            "the update deletes the files of an archive that is gone",
        );
        s.none_match("/out/gone/", "the update deletes a dropped test's files");
        s.none_match(
            "/perturbation/gone/",
            "the update deletes the files of a perturbation no corpus type lists",
        );
        s.none_match(
            "/grid/",
            "the update deletes the files of a corpus no type is of",
        );
        let r = s.normal("corp-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// Checks a diff adds and removes exactly the lines given, in any order.
/// Go: step12_test.go's diffHas.
fn diff_has(s: &mut Sandbox, d: &str, added: &[&str], removed: &[&str]) {
    let (mut got_added, mut got_removed) = (Vec::new(), Vec::new());
    for l in d.split('\n') {
        if l.starts_with("+++") || l.starts_with("---") {
        } else if let Some(l) = l.strip_prefix('+') {
            got_added.push(l.to_owned());
        } else if let Some(l) = l.strip_prefix('-') {
            got_removed.push(l.to_owned());
        }
    }
    let (mut added, mut removed): (Vec<String>, Vec<String>) = (
        added.iter().map(|s| s.to_string()).collect(),
        removed.iter().map(|s| s.to_string()).collect(),
    );
    added.sort();
    removed.sort();
    got_added.sort();
    got_removed.sort();
    if got_added != added || got_removed != removed {
        s.error(format!(
            "the diff adds {got_added:?} and removes {got_removed:?}, and should add {added:?} and remove {removed:?}:\n{d}"
        ));
    }
}

/// After a person changes an input and runs the update, the archive's diff
/// is the input's change alone, everything else that changed is under
/// testdata/hypercase/, and the one line of .gitattributes marks all of
/// that as generated.
#[test]
fn test_diff_separates_inputs() {
    run("TestDiffSeparatesInputs", || {
        let mut s = sandbox("TestDiffSeparatesInputs", "strip");
        s.write(
            ".gitattributes",
            ATTRIBUTES.as_bytes(),
            "what the repository says of its files",
        );
        s.settle(&STRIP_MODULE);
        s.commit("the base");
        s.edit(
            PRICES,
            "change an input both packages read",
            set("in/import/out/quote/A1", "4\n"),
        );
        for r in s.settle(&STRIP_MODULE) {
            s.passes(&r);
        }
        s.commit("the change");
        let names = s.git(&["diff", "--name-only", "HEAD~1", "HEAD"]);
        for p in names.split_whitespace() {
            if p != PRICES && !p.starts_with("testdata/hypercase/") {
                s.error(format!(
                    "{p} changed, and is neither the archive changed nor under testdata/hypercase/"
                ));
            }
        }
        let d = s.git(&["diff", "-U0", "HEAD~1", "HEAD", "--", PRICES]);
        diff_has(&mut s, &d, &["4"], &["3"]);
        let mut written = s.files_under(rust_harness(".").trim_end_matches('/'));
        written.sort();
        let Some(first) = written.first().cloned() else {
            panic!("the update wrote nothing under {}", rust_harness("."));
        };
        let got = s.git(&["check-attr", "linguist-generated", "text", "--", &first]);
        let want = format!("{first}: linguist-generated: set\n{first}: text: unset\n");
        if got != want {
            s.error(format!("git check-attr says:\n{got}\nwant:\n{want}"));
        }
        s.done();
    });
}

/// No two updates write one file. Each of the fixture strip's packages,
/// running its inputs at once, changes only files under its own harness
/// directory, and none the other does; the two run at once, and then again
/// until a pass changes nothing, leave the files each alone leaves. The
/// passes after the first are there because b's check reads a's files: run
/// at once with a, it can find them as they were before a's update wrote
/// them.
#[test]
fn test_no_shared_files() {
    run("TestNoSharedFiles", || {
        let (a, b) = (
            child("", "strip-a-concurrent"),
            child("b", "strip-b-concurrent"),
        );
        let start = |s: &mut Sandbox| {
            settle_quiet(s, &[a, b]);
            s.edit(
                PRICES,
                "change an input both packages read",
                set("in/import/out/quote/A1", "4\n"),
            );
            s.edit(
                PLAIN,
                "change an input b reads",
                set("in/evaluate/out/values.txt", "a1 2\n"),
            );
        };
        // The packages' updates one after the other, in a sandbox whose
        // steps no transcript has.
        let mut alone = sandbox("TestNoSharedFiles", "strip");
        start(&mut alone);
        let before = alone.snapshot();
        quiet(&mut alone, a);
        let changed_a = changes_only_under(
            &mut alone,
            &before,
            "the root package's update",
            &[&rust_harness(".")],
        );
        let before = alone.snapshot();
        quiet(&mut alone, b);
        let changed_b =
            changes_only_under(&mut alone, &before, "b's update", &[&rust_harness("b")]);
        for p in &changed_a {
            if changed_b.contains(p) {
                alone.error(format!("both packages' updates wrote {p}"));
            }
        }
        for pass in 1.. {
            let before = alone.snapshot();
            quiet(&mut alone, a);
            quiet(&mut alone, b);
            if before == alone.snapshot() {
                break;
            }
            assert!(
                pass < 5,
                "the updates one after the other still change files after {pass} passes"
            );
        }
        let want = alone.snapshot();

        let mut s = sandbox("TestNoSharedFiles", "strip");
        start(&mut s);
        for (r, c) in s.exec_parallel(&[a, b]).iter().zip([a, b]) {
            if !r.ok() {
                s.error(format!("{}'s update failed:\n{}", c.pkg, r.output));
            }
        }
        s.note("the two packages' updates, run at once");
        settle_quiet(&mut s, &[a, b]);
        let got = s.snapshot();
        for (p, data) in &want {
            if got.get(p) != Some(data) {
                s.error(format!(
                    "{p} differs between the packages' updates run at once and one after the other"
                ));
            }
        }
        for p in got.keys() {
            if !want.contains_key(p) {
                s.error(format!(
                    "{p} is left by the packages' updates run at once, and not by each alone"
                ));
            }
        }
        alone.reset();
        s.take_steps(alone);
        s.done();
    });
}

/// How the test takes the corpus root's lock: Go's rootlock.Exclusive or
/// rootlock.Shared.
type Take = fn(&str) -> Result<Lock, jenny::Error>;

/// A run takes the corpus root's lock shared to read another package's
/// harness directory, and an update takes it exclusively to write in its
/// own, so neither comes between the other's files. While the test has the
/// lock exclusively, b's normal run, which reads the root package's files
/// of import, waits for it; while the test has it shared, the root
/// package's update, which has files to write, waits for it. A wait is
/// shown by a run that hasn't exited after a pause: a run that waits
/// passes, however long the pause, and one that took no lock fails, unless
/// it took longer than the pause.
#[test]
fn test_harness_lock() {
    run("TestHarnessLock", || {
        let mut s = sandbox("TestHarnessLock", "strip");
        s.settle(&STRIP_MODULE);
        let lock = s.path(&format!("testdata/{LOCK_FILE}"));
        let lock = lock.to_str().expect("a UTF-8 path").to_owned();
        let waits = |s: &mut Sandbox, what: &str, how: &str, take: Take, c: ChildRun<'static>| {
            let taken = take(&lock).unwrap_or_else(|e| panic!("taking the lock {how}: {e}"));
            s.note(&format!("the test takes the lock {how}"));
            let env = if c.update {
                vec![format!("{FIXTURE_UPDATE}=1")]
            } else {
                Vec::new()
            };
            let (early, r) = std::thread::scope(|scope| {
                let sandbox: &Sandbox = s;
                let (tx, rx) = mpsc::channel();
                scope.spawn(move || {
                    let env: Vec<&str> = env.iter().map(String::as_str).collect();
                    let _ = tx.send(sandbox.exec(c.pkg, c.registration, &env, &[]));
                });
                match rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(r) => {
                        drop(taken);
                        (true, r)
                    }
                    Err(_) => {
                        drop(taken);
                        (false, rx.recv().expect("the run's result"))
                    }
                }
            });
            if early {
                s.error(format!(
                    "{what} ran to its end while the test had the lock {how}:\n{}",
                    r.output
                ));
                return;
            }
            s.note(&format!(
                "a second later, {what} is still running; the test releases the lock"
            ));
            if !r.ok() {
                s.error(format!(
                    "{what} failed once the test released the lock:\n{}",
                    r.output
                ));
            }
        };
        let b = ChildRun {
            pkg: "b",
            registration: "strip-b",
            update: false,
        };
        waits(
            &mut s,
            "b's normal run",
            "exclusively",
            rootlock::exclusive,
            b,
        );
        s.edit(
            PRICES,
            "change an input whose files the root package's update writes",
            set("in/import/out/quote/A1", "4\n"),
        );
        waits(
            &mut s,
            "the root package's update",
            "shared",
            rootlock::shared,
            child("", "strip-a"),
        );
        let quote = format!("{}export/prices/via/import/quote/A1", rust_harness("."));
        let got = s.read(&quote);
        if got != b"4\n" {
            s.error(format!(
                "the root package's update wrote import's product quote/A1 as {:?}, not \"4\\n\"",
                String::from_utf8_lossy(&got)
            ));
        }
        s.done();
    });
}

/// Restores a directory's permissions when dropped, so the sandbox can
/// remove it: Go's t.Cleanup of os.Chmod.
struct Restore(std::path::PathBuf);

impl Drop for Restore {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

/// A run that reads another package's harness directory makes the corpus
/// root's lock where it is missing, to take it shared. A checkout has no
/// lock, since git ignores it, so where testdata/ can't be written, b's
/// normal run, which reads the root package's files of import, fails,
/// saying it can't take the lock, and changes nothing. Once a run has made
/// the lock, it is there whether testdata/ can be written or not, and b's
/// normal run takes it and passes.
#[test]
fn test_harness_lock_read_only() {
    use std::os::unix::fs::PermissionsExt;
    run("TestHarnessLockReadOnly", || {
        let mut s = sandbox("TestHarnessLockReadOnly", "strip");
        s.settle(&STRIP_MODULE);
        let lock = format!("testdata/{LOCK_FILE}");
        if s.exists(&lock) {
            s.remove(
                &lock,
                "the lock, which a checkout has not, since git ignores it",
            );
        }
        let testdata = s.path("testdata");
        let writable = |s: &mut Sandbox, ok: bool| {
            let (mode, says) = if ok {
                (0o755, "testdata/ can be written")
            } else {
                (0o555, "testdata/ can't be written")
            };
            std::fs::set_permissions(&testdata, std::fs::Permissions::from_mode(mode))
                .unwrap_or_else(|e| panic!("changing the mode of testdata/: {e}"));
            s.note(says);
        };
        let _restore = Restore(testdata.clone());
        writable(&mut s, false);
        let probe = testdata.join("probe");
        if std::fs::write(&probe, b"").is_ok() {
            let _ = std::fs::remove_file(&probe);
            eprintln!("a directory with no write permission can still be written here");
            s.finish();
            return;
        }
        let before = s.snapshot();
        let r = s.run("b", "strip-b", false, &[]);
        s.fails(
            &r,
            &[
                "taking the lock of the workspace-root corpus: ",
                "permission denied",
            ],
        );
        s.unchanged(&before);
        writable(&mut s, true);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        if !s.exists(&lock) {
            s.error(format!("b's normal run made no lock at {lock}"));
        }
        writable(&mut s, false);
        let r = s.run("b", "strip-b", false, &[]);
        s.passes(&r);
        writable(&mut s, true);
        s.done();
    });
}
