// Ported from github.com/sdboyer/hypercase/cmd/hypercase/strip.go (b3764b40).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use hypercase::archive::{
    self, Archive, InputKind, OUT, VIA, parse_member, parse_perturbation_id, parse_test_id,
    valid_corpus_dir,
};
use hypercase::internal::registry::{self, Reg};
use hypercase::internal::strip::{self, Selection};
use hypercase::internal::{osfs, root, rootlock, shell, subtree, walk};
use jenny::Error;
use jenny::fs::{FileMode, Step, is_abs, join};

use crate::cobra::{Cmd, Command, Flag, Kind, Parsed, Refusal, Tree};
use crate::{Context, Failure, Runner, usagef};

/// The strip command. Go: stripCommand.
pub(crate) const STRIP: Command<Runner> = Command {
    use_line: "strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]",
    short: "Remove the files updates wrote for a corpus root",
    flags: &[
        Flag {
            name: "root",
            usage: "the corpus root, at `dir` relative to the current directory, or absolute",
            kind: Kind::Once,
        },
        Flag {
            name: "test",
            usage: "remove only the files of the test `name/lang`, by its name and the language of the hypercase that ran it, at every level, in the harness directory of the package that owns it",
            kind: Kind::Once,
        },
        Flag {
            name: "perturbation",
            usage: "remove only the files under the variant of the perturbation `name/lang`, by its name and the language of the hypercase that made it, in every harness directory of that language",
            kind: Kind::Once,
        },
        Flag {
            name: "gaps",
            usage: "remove the files of hypercases and variants a gap marks too",
            kind: Kind::OnceBool,
        },
    ],
    args: strip_args,
    run: run_strip,
};

/// Checks strip's command line: it takes no arguments. Go:
/// stripCommand.args.
fn strip_args(tree: &Tree<Runner>, cmd: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    if parsed.args.is_empty() {
        return Ok(());
    }
    Err(Refusal::Usage(format!(
        "{} takes no arguments, and was given {}: {}.",
        tree.path(cmd),
        parsed.args.len(),
        parsed.args.join(" ")
    )))
}

/// Runs `hypercase strip`, refusing an empty name and an ill-formed test or
/// perturbation. Go: stripCommand.run.
fn run_strip(ctx: &mut Context<'_>, path: &str, parsed: &Parsed) -> Result<(), Failure> {
    for (name, what) in [
        ("root", "the corpus root"),
        ("test", "a test"),
        ("perturbation", "a perturbation"),
    ] {
        if parsed.changed(name) && parsed.string(name).is_empty() {
            return Err(usagef(
                path,
                &format!("--{name} names {what}, and was given an empty name."),
            ));
        }
    }
    let mut sel = Selection {
        gaps: parsed.bool("gaps"),
        ..Selection::default()
    };
    let v = parsed.string("test");
    if !v.is_empty() {
        sel.test = parse_test_id(&v).map_err(|err| usagef(path, &format!("--test {err}.")))?;
    }
    let v = parsed.string("perturbation");
    if !v.is_empty() {
        sel.perturbation = parse_perturbation_id(&v)
            .map_err(|err| usagef(path, &format!("--perturbation {err}.")))?;
    }
    if strip_root(
        ctx.dir,
        &parsed.string("root"),
        &sel,
        ctx.stdout,
        ctx.stderr,
    ) != 0
    {
        return Err(Failure::Silent);
    }
    Ok(())
}

/// What strip did to one file or directory: a line of its output, which
/// names it by its path relative to the corpus root. Go: stripped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stripped {
    pub(crate) path: String,
    pub(crate) text: String,
    pub(crate) problem: bool,
}

/// An archive whose files strip leaves as they are, in every harness
/// directory, since it can't tell which of them a gap marks, and why. Go:
/// leftArchive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct LeftArchive {
    /// Its path on disk.
    path: String,
    /// Why, ending in its fix.
    why: String,
}

/// Writes strip's failure to stderr, and returns its exit code, 1. Go: the
/// fail closure of stripRoot.
fn fail(stderr: &mut dyn Write, msg: String) -> i32 {
    let _ = writeln!(stderr, "hypercase strip: {msg}");
    1
}

/// Whether a file mode is a symbolic link's.
fn is_link(mode: FileMode) -> bool {
    (mode & FileMode::SYMLINK).0 != 0
}

/// [`walk::LINK_FIX`] with the word `it` that [`walk::link_reason`] gave.
fn link_fix(it: &str) -> String {
    walk::LINK_FIX.replacen("%s", it, 1)
}

/// Strips the corpus root `given`, relative to `dir`, or else the one found
/// from `dir`, and returns the exit code. Go: stripRoot.
///
/// It takes the corpus root's lock, as an update does around its writes of
/// harness directories: shared around each archive's read of them, as it
/// decides what to remove, so it reads an archive's files as one update
/// left them, and exclusively around its removals, so a run that reads an
/// archive's files reads them before strip removes any or after it removed
/// them all. It never takes the lock while it has it.
pub(crate) fn strip_root(
    dir: &str,
    given: &str,
    sel: &Selection,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    let dir = match osfs::abs(dir) {
        Ok(dir) => dir,
        Err(err) => {
            return fail(
                stderr,
                format!(
                    "finding the current directory failed: {err}.\nRun strip from a directory that exists."
                ),
            );
        }
    };
    let corpus_root = match find_corpus_root(&dir, given, &rerun(&dir, "", false, sel)) {
        Ok(c) => c,
        Err(err) => return fail(stderr, err.to_string()),
    };
    // A symbolic link in place of the corpus root's testdata/ is refused
    // below.
    let td = root::testdata_in(&corpus_root);
    let td_info = match osfs::lstat(&td) {
        Ok(fi) if fi.is_dir() || is_link(fi.mode()) => fi,
        _ => {
            return fail(
                stderr,
                format!(
                    "{corpus_root} holds no testdata/ directory, so it is no corpus root.\nName the corpus root with --root, relative to the current directory or by an absolute path."
                ),
            );
        }
    };
    let root_name = format!("the corpus root {}", root::rel(&dir, &corpus_root));
    let rel = |p: &str| root::rel(&corpus_root, p);
    // A line that says to run strip again names the root with --root,
    // unless strip run again from dir with no --root finds the same root.
    // Strip leaves every registry of the root while it leaves anything else
    // in the root's harness directories, so strip run again after a run
    // that left anything finds the same root as this run.
    let bare = find_corpus_root(&dir, "", "");
    let named = !bare.is_ok_and(|b| b == corpus_root);
    let again = rerun(&dir, &corpus_root, named, sel);
    let every = sel.test.is_zero() && sel.perturbation.is_base();
    if is_link(td_info.mode()) {
        let (reason, it) = walk::link_reason(&td, std::slice::from_ref(&td), &rel);
        return fail(
            stderr,
            format!(
                "{reason}. Nothing was removed.\n{}, then run {again} again.",
                link_fix(it)
            ),
        );
    }

    // The corpus root's registries, read and merged before anything is
    // removed, from the top of the git repository the corpus root is in,
    // as a reader of the repository's tree reads them. A file the set
    // can't take fails strip, since strip can't tell which package's
    // update writes which files, and so do registries that disagree, and a
    // language none of whose registries records the root-package check, as
    // every other reader of the corpus root's registries but an update
    // refuses them.
    let (top, at) = match repo_of(&corpus_root) {
        Ok(found) => found,
        Err(err) => {
            return fail(
                stderr,
                format!(
                    "finding the corpus root {corpus_root} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again."
                ),
            );
        }
    };
    let d = match registry::read_declared(&osfs::dir_fs(&top), &at, false) {
        Ok(d) => d,
        Err(registry::DeclaredFailure::Set(registry::SetFailure::Refused(errs))) => {
            return fail(
                stderr,
                format!(
                    "{} Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run {again} again.",
                    refused_lines(&errs)
                ),
            );
        }
        Err(registry::DeclaredFailure::Disagree(disagree)) => {
            return fail(
                stderr,
                format!(
                    "the registries of {root_name} disagree: {disagree}\nNothing was removed. End each disagreement as it says, then run {again} again."
                ),
            );
        }
        Err(registry::DeclaredFailure::Set(registry::SetFailure::Reading(err))) => {
            return fail(
                stderr,
                format!(
                    "reading the registries of {root_name} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again."
                ),
            );
        }
    };
    let unchecked = d.unchecked();
    if !unchecked.is_empty() {
        let each: Vec<String> = unchecked
            .iter()
            .map(|e| format!("for {root_name}, {e}.\n{}", e.fix()))
            .collect();
        return fail(
            stderr,
            format!(
                "{}\nNothing was removed. Register each check as it says, then run {again} again.",
                each.join("\n")
            ),
        );
    }
    let on_top = |p: &str| join(&[top.as_str(), p]);

    // Symbolic links, refused before anything else is read: under the
    // corpus root's testdata/, as the root-package check walks it, passing
    // over the repository's testdata/hypercase/, other corpus roots and
    // nested repositories, so strip refuses each link the check refuses,
    // with its reason; and in each harness directory, as every reader of
    // one refuses a link, since a revision's tree has no files under one.
    let others = walk::others(&top, &at, &d.roots);
    let (mut links, err) = walk::testdata(&td, &others, &mut |_, _| {});
    if let Some(err) = err {
        return fail(
            stderr,
            format!(
                "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                rel(&td)
            ),
        );
    }
    for g in &d.regs {
        let hd = on_top(&registry::dir_of(&g.lang, &g.dir));
        let walked = osfs::walk_dir(&hd, &mut |p, e, err| {
            if let Some(err) = err {
                return Err(err);
            }
            if e.is_some_and(|e| is_link(e.type_bits())) {
                links.push(p.to_owned());
            }
            Ok(Step::Continue)
        });
        if let Err(err) = walked {
            return fail(
                stderr,
                format!(
                    "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                    rel(&hd)
                ),
            );
        }
    }
    if !links.is_empty() {
        let (reason, it) = walk::link_reason(&td, &links, &rel);
        return fail(
            stderr,
            format!(
                "{reason}. Nothing was removed.\n{}, then run {again} again.",
                link_fix(it)
            ),
        );
    }

    // The archives: the inputs of each corpus the registries declare, as
    // walk::inputs lists them. An entry of a corpus's directory that is no
    // input fails strip, as it fails every reader of the corpus.
    // By corpus, then archive: the archive's path on disk.
    let mut inputs: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for c in &d.corpora {
        let dir = root::corpus(&c.dir);
        match walk::inputs(&walk::OsDir(&corpus_root), &dir, false) {
            Ok(ins) => {
                let each = inputs.entry(c.dir.clone()).or_default();
                for input in ins {
                    each.insert(input.name, join(&[corpus_root.as_str(), &input.path]));
                }
            }
            Err(err) => {
                let msg = match err.find::<walk::EntryError>() {
                    Some(e) => format!(
                        "{}. Nothing was removed.\n{}, then run {again} again.",
                        e.what(&e.path),
                        e.fix
                    ),
                    None => format!(
                        "reading {dir} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again."
                    ),
                };
                return fail(stderr, msg);
            }
        }
    }

    // What to remove, as slash paths from the top: with no flag, every
    // file of a harness directory that is no archive's packed file, and of
    // each archive's packed file, the members no hypercase a gap marks keeps,
    // each by its packed file's path, a slash and its name, which members
    // says is a member.
    let mut remove: Vec<String> = Vec::new();
    // By path: each of remove that is a member.
    let mut members: BTreeMap<String, Member> = BTreeMap::new();
    // By corpus and archive: the registries whose harness directories have
    // its packed file.
    let mut archives: BTreeMap<(String, String), Vec<&Reg>> = BTreeMap::new();
    for g in &d.regs {
        let hd = registry::dir_of(&g.lang, &g.dir);
        let entries = match osfs::read_dir(&on_top(&hd)) {
            Ok(entries) => entries,
            Err(err) => {
                return fail(
                    stderr,
                    format!(
                        "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                        rel(&on_top(&hd))
                    ),
                );
            }
        };
        for e in &entries {
            let name = e.name();
            if name == root::REGISTRY_FILE {
                continue;
            }
            let p = format!("{hd}/{name}");
            if name == subtree::CHECKS_DIR || !e.is_dir() || !valid_corpus_dir(name) {
                if every {
                    match files_under(&top, &p) {
                        Ok(ps) => remove.extend(ps),
                        Err(err) => {
                            return fail(
                                stderr,
                                format!(
                                    "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                                    rel(&on_top(&p))
                                ),
                            );
                        }
                    }
                }
                continue;
            }
            let archs = match osfs::read_dir(&on_top(&p)) {
                Ok(archs) => archs,
                Err(err) => {
                    return fail(
                        stderr,
                        format!(
                            "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                            rel(&on_top(&p))
                        ),
                    );
                }
            };
            for a in &archs {
                let ap = format!("{p}/{}", a.name());
                if let Some(an) = subtree::archive_of(a.name())
                    && a.type_bits().is_regular()
                {
                    archives
                        .entry((name.to_owned(), an.to_owned()))
                        .or_default()
                        .push(g);
                    continue;
                }
                if every {
                    match files_under(&top, &ap) {
                        Ok(ps) => remove.extend(ps),
                        Err(err) => {
                            return fail(
                                stderr,
                                format!(
                                    "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                                    rel(&on_top(&ap))
                                ),
                            );
                        }
                    }
                }
            }
        }
    }
    // --test limits strip to the harness directory of the package that
    // owns the test.
    let mut owner: Option<&Reg> = None;
    if !sel.test.is_zero() {
        owner = d.test(&sel.test).and_then(|t| t.owner.as_ref());
        if owner.is_none() {
            return fail(
                stderr,
                format!(
                    "{} matches no file under {root_name}: no registry of it lists {} as its package's own, so no harness directory has its files.\nName a test a package over the corpus root owns.",
                    flags(sel),
                    sel.test
                ),
            );
        }
    }
    let mut lines: Vec<Stripped> = Vec::new();
    let add = |lines: &mut Vec<Stripped>, p: &str, text: String, problem: bool| {
        lines.push(Stripped {
            path: rel(p),
            text,
            problem,
        });
    };
    let mut left: Vec<LeftArchive> = Vec::new();
    let mut matched = !remove.is_empty();
    let lock = root::lock_in(&corpus_root);
    for ((corpus, name), regs) in &archives {
        // The archive's files are read under the lock, shared, released on
        // each way out of the read.
        let shared = match rootlock::shared(&lock) {
            Ok(l) => l,
            Err(err) => {
                return fail(
                    stderr,
                    format!(
                        "taking the lock {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                        rel(&lock)
                    ),
                );
            }
        };
        let mut files: Vec<strip::File> = Vec::new();
        // The members the layout has no place for.
        let mut others: Vec<String> = Vec::new();
        for g in regs {
            if owner.is_some_and(|o| g.lang != o.lang || g.dir != o.dir) {
                continue;
            }
            let hd = registry::dir_of(&g.lang, &g.dir);
            let pf = format!("{hd}/{}", subtree::packed_file(corpus, name));
            let f = match subtree::read(&osfs::dir_fs(&top), &hd, &g.lang, corpus, name) {
                Ok(f) => f,
                Err(err) => {
                    drop(shared);
                    return fail(
                        stderr,
                        format!(
                            "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                            rel(&on_top(&pf))
                        ),
                    );
                }
            };
            for s in &f.sections {
                let Ok(m) = parse_member(&s.name) else {
                    continue;
                };
                if !sel.selects(&m) {
                    continue;
                }
                let p = format!("{pf}/{}", m.harness_path());
                members.insert(
                    p.clone(),
                    Member {
                        file: pf.clone(),
                        name: m.harness_path(),
                    },
                );
                files.push(strip::File {
                    path: p,
                    member: m,
                    read: false,
                });
            }
            if every {
                for u in &f.unknown {
                    let p = format!("{pf}/{u}");
                    members.insert(
                        p.clone(),
                        Member {
                            file: pf.clone(),
                            name: u.clone(),
                        },
                    );
                    others.push(p);
                }
            }
        }
        if files.is_empty() && others.is_empty() {
            drop(shared);
            continue;
        }
        matched = true;
        // The archive merged with the files its readers read, whose gaps
        // say which hypercases a gap marks, or, for an archive that's gone or of
        // a corpus no registry declares, none.
        let mut merged = Archive::default();
        let mut read: BTreeSet<String> = BTreeSet::new();
        let path = inputs.get(corpus).and_then(|each| each.get(name));
        if let Some(ap) = path {
            let why = match read_hand_written(ap) {
                Err(why) => why,
                Ok(a) => match subtree::read_declared(&osfs::dir_fs(&top), &d, corpus, name, &a) {
                    Err(err) => format!(
                        "reading its files in the harness directories failed: {err}. Fix what failed"
                    ),
                    Ok((m, left_out)) => {
                        merged = m;
                        read.extend(files.iter().map(|f| f.path.clone()));
                        for p in &left_out {
                            read.remove(p);
                        }
                        String::new()
                    }
                },
            };
            if !why.is_empty() {
                drop(shared);
                left.push(LeftArchive {
                    path: ap.clone(),
                    why,
                });
                continue;
            }
        }
        drop(shared);
        for f in &mut files {
            f.read = read.contains(&f.path);
        }
        let r = strip::plan(&merged, &files, sel);
        remove.extend(r.removed);
        remove.extend(others);
        let p = path.map_or("", String::as_str);
        for g in &r.gaps {
            if g.test.is_zero() {
                // A perturbation's variant a gap marks: the command that
                // strips it strips every file under it, in every archive's
                // packed file, the variants a gap marks among them.
                let gap_sel = Selection {
                    perturbation: g.input.clone(),
                    gaps: true,
                    ..Selection::default()
                };
                add(
                    &mut lines,
                    p,
                    format!(
                        "left the variant {}, which the gap on line {} of {} marks; {} strips it, with every other file under {}, and {}'s variants of the other archives under the corpus root, those a gap marks among them",
                        g.input,
                        g.line,
                        g.gaps,
                        rerun(&dir, &corpus_root, named, &gap_sel),
                        g.input.harness_prefix(),
                        g.input.name_and_lang()
                    ),
                    false,
                );
                continue;
            }
            // The command that strips the hypercase: its test's files, under its
            // perturbation for a perturbation's variant's hypercase. No flag
            // limits strip to one archive or to a hand-written variant, so
            // it strips the test's other marked hypercases too.
            let hypercase_name = format!("{}{}", g.input.prefix(), g.test);
            let mut gap_sel = Selection {
                test: g.test.clone(),
                gaps: true,
                ..Selection::default()
            };
            let mut reach = format!("{}'s other marked hypercases", g.test);
            if g.input.kind() == Some(InputKind::Perturbation) {
                gap_sel.perturbation = g.input.clone();
                reach.push_str(&format!(" under {}", g.input.prefix()));
            }
            add(
                &mut lines,
                p,
                format!(
                    "left the hypercase {hypercase_name}, which the gap on line {} of {} marks; {} strips it, and {reach}",
                    g.line,
                    g.gaps,
                    rerun(&dir, &corpus_root, named, &gap_sel)
                ),
                false,
            );
        }
    }
    if !every && !matched {
        return fail(
            stderr,
            format!(
                "{} matches no file under {root_name}: no harness directory of it has {}.\nName a test or perturbation whose files a harness directory has.",
                flags(sel),
                what(sel)
            ),
        );
    }
    for l in &left {
        add(
            &mut lines,
            &l.path,
            format!(
                "left its files in the harness directories as they are: {}, then run {again} again.",
                l.why
            ),
            true,
        );
    }

    // The removal, and each directory it empties, below each harness
    // directory: with no flag, each directory below one that is empty once
    // the removal is done. A member goes as its packed file is rewritten
    // without it, and a packed file left with no member goes with it. It
    // goes under the lock, exclusive, to the last registry strip removes.
    let exclusive = match rootlock::exclusive(&lock) {
        Ok(l) => l,
        Err(err) => {
            return fail(
                stderr,
                format!(
                    "taking the lock {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                    rel(&lock)
                ),
            );
        }
    };
    // By harness directory: how many files and members went.
    let mut removed: BTreeMap<String, usize> = BTreeMap::new();
    // By harness directory: the directories below it to remove where empty.
    let mut emptied: BTreeMap<String, BTreeSet<String>> = d
        .regs
        .iter()
        .map(|g| (registry::dir_of(&g.lang, &g.dir), BTreeSet::new()))
        .collect();
    // By packed file: the names of the members to remove.
    let mut gone: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in &remove {
        if let Some(m) = members.get(p) {
            gone.entry(m.file.clone()).or_default().push(m.name.clone());
            continue;
        }
        let (hd, rest) = harness_of(&d.regs, p);
        if let Err(err) = osfs::remove(&on_top(p)) {
            add(
                &mut lines,
                &on_top(p),
                format!(
                    "left in place: removing it failed: {err}. Fix what failed, then run {again} again."
                ),
                true,
            );
            continue;
        }
        *removed.entry(hd.clone()).or_default() += 1;
        let below = emptied.entry(hd).or_default();
        let mut dir = jenny::fs::dir(&rest);
        while dir != "." {
            below.insert(dir.clone());
            dir = jenny::fs::dir(&dir);
        }
    }
    for (pf, names) in &gone {
        let (hd, rest) = harness_of(&d.regs, pf);
        let rewritten = subtree::rewrite(&on_top(pf), |m| {
            for n in names {
                m.remove(n);
            }
        });
        if let Err(err) = rewritten {
            add(
                &mut lines,
                &on_top(pf),
                format!(
                    "left its members in place: rewriting it without those to remove failed: {err}. Fix what failed, then run {again} again."
                ),
                true,
            );
            continue;
        }
        *removed.entry(hd.clone()).or_default() += names.len();
        emptied.entry(hd).or_default().insert(jenny::fs::dir(&rest));
    }
    for g in &d.regs {
        let hd = registry::dir_of(&g.lang, &g.dir);
        let hd_on_top = on_top(&hd);
        let below = emptied.entry(hd.clone()).or_default();
        if every {
            let walked = osfs::walk_dir(&hd_on_top, &mut |p, e, err| {
                if let Some(err) = err {
                    return Err(err);
                }
                if e.is_some_and(|e| e.is_dir()) && p != hd_on_top {
                    below.insert(root::rel(&hd_on_top, p));
                }
                Ok(Step::Continue)
            });
            if let Err(err) = walked {
                add(
                    &mut lines,
                    &hd_on_top,
                    format!(
                        "left the directories below it as they are: reading them failed: {err}. Fix what failed, then run {again} again."
                    ),
                    true,
                );
                continue;
            }
        }
        if let Err(err) = subtree::prune(&hd_on_top, below) {
            add(
                &mut lines,
                &hd_on_top,
                format!(
                    "left the directories below it that this run emptied: removing them failed: {err}. Fix what failed, then run {again} again."
                ),
                true,
            );
        }
        // A member of a packed file is a file of a hypercase, and goes in the
        // count as a file does.
        match removed.get(&hd).copied().unwrap_or(0) {
            0 => {}
            1 => lines.push(Stripped {
                path: format!("{}/", rel(&hd_on_top)),
                text: "removed 1 file".to_owned(),
                problem: false,
            }),
            n => lines.push(Stripped {
                path: format!("{}/", rel(&hd_on_top)),
                text: format!("removed {n} files"),
                problem: false,
            }),
        }
    }

    if every {
        // The registries go last, and only once nothing else is left in any
        // harness directory of the corpus root, so that strip run again, as
        // a line says, reads the registries as this run did. Those that
        // record no root-package check go first, then those that do, and
        // one that does goes only once each registry of its language that
        // records none has, so that a strip run again, which refuses a
        // language none of whose registries records the check, finds the
        // check this one records.
        let mut kept: Vec<String> = Vec::new();
        for g in &d.regs {
            let hd_on_top = on_top(&registry::dir_of(&g.lang, &g.dir));
            let left = osfs::read_dir(&hd_on_top).map_or(true, |es| {
                es.iter().any(|e| e.name() != root::REGISTRY_FILE)
            });
            if left {
                kept.push(format!("{}/", rel(&hd_on_top)));
            }
        }
        // Go: slices.SortStableFunc with cmpBool, false before true.
        let mut regs: Vec<&Reg> = d.regs.iter().collect();
        regs.sort_by_key(|g| g.registry.root_package);
        // The languages this run left a registry of.
        let mut left_in: BTreeSet<&str> = BTreeSet::new();
        for g in regs {
            let p = on_top(&g.path());
            if !kept.is_empty() {
                add(
                    &mut lines,
                    &p,
                    format!(
                        "left in place, since this run left files in {}, so that strip run again reads the registries as this run did.",
                        and_list(&kept)
                    ),
                    false,
                );
                continue;
            }
            if g.registry.root_package && left_in.contains(g.lang.as_str()) {
                add(
                    &mut lines,
                    &p,
                    format!(
                        "left in place, since this run left another {} registry, so that strip run again finds the root-package check this one records.",
                        g.lang
                    ),
                    false,
                );
                continue;
            }
            if let Err(err) = osfs::remove(&p) {
                add(
                    &mut lines,
                    &p,
                    format!(
                        "left in place: removing it failed: {err}. Fix what failed, then run {again} again."
                    ),
                    true,
                );
                left_in.insert(&g.lang);
                continue;
            }
            let hd_on_top = on_top(&registry::dir_of(&g.lang, &g.dir));
            if let Err(err) = subtree::prune(&hd_on_top, &BTreeSet::from([".".to_owned()])) {
                add(
                    &mut lines,
                    &hd_on_top,
                    format!("left in place, once empty: removing it failed: {err}."),
                    true,
                );
            }
        }
    }

    drop(exclusive);

    // A stable sort by the paths' bytes, as Go's SortStableFunc with
    // strings.Compare.
    lines.sort_by(|a, b| a.path.cmp(&b.path));
    let mut code = 0;
    for l in &lines {
        let _ = writeln!(stdout, "{}: {}", l.path, l.text);
        if l.problem {
            code = 1;
        }
    }
    if !d.regs.is_empty() {
        let _ = writeln!(
            stdout,
            "Next, {}, and again until nothing changes.",
            registry::run_updates(&registry::updates(&d.regs))
        );
    } else {
        let _ = writeln!(
            stdout,
            "Next, run the update of each package whose tests run over {root_name}, and again until nothing changes: no registry names {root_name}, so strip can't name the updates."
        );
    }
    code
}

/// A member of a packed file that strip removes: the packed file's slash
/// path from the top, and the member's name. Go: member.
struct Member {
    file: String,
    name: String,
}

/// The archive at `path`, or why strip can't read which of its hypercases a gap
/// marks, ending in the fix: it can't be read, or it has problems of form,
/// so that no update writes its files. Go: readHandWritten.
fn read_hand_written(path: &str) -> Result<Archive, String> {
    let data = osfs::read_file(path)
        .map_err(|err| format!("reading the archive failed: {err}. Fix what failed"))?;
    let a = archive::parse(&data);
    match a.check() {
        Ok(_) => Ok(a),
        Err(ps) => {
            let each: Vec<String> = ps.iter().map(ToString::to_string).collect();
            Err(format!(
                "the archive has problems of form, so no update writes its files: {}. Fix the archive by hand",
                each.join("; ")
            ))
        }
    }
}

/// The harness directory of a registry of `regs` that has the file at `p`,
/// both slash paths from the top, and `p`'s path below it. Go: harnessOf.
fn harness_of(regs: &[Reg], p: &str) -> (String, String) {
    for g in regs {
        let hd = registry::dir_of(&g.lang, &g.dir);
        if let Some(rest) = p.strip_prefix(&format!("{hd}/")) {
            let rest = rest.to_owned();
            return (hd, rest);
        }
    }
    panic!("strip: {p} is in no registry's harness directory")
}

/// The files at `p`, a slash path from `top`, a file or a directory on
/// disk, by their slash paths from `top`: `p`'s for a file, and every file
/// below it for a directory, in lexical order. Go: filesUnder.
fn files_under(top: &str, p: &str) -> Result<Vec<String>, Error> {
    let mut ps = Vec::new();
    osfs::walk_dir(&join(&[top, p]), &mut |f, e, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if !e.is_some_and(|e| e.is_dir()) {
            ps.push(root::rel(top, f));
        }
        Ok(Step::Continue)
    })?;
    Ok(ps)
}

/// The names joined into a list, the last after "and". Go: andList.
fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The command that strips `sel` from the corpus root again, run from
/// `dir`, naming the root with `--root` when `named` says to. It quotes the
/// root's path for a shell where the path needs it. Go: rerun.
pub(crate) fn rerun(dir: &str, corpus_root: &str, named: bool, sel: &Selection) -> String {
    let mut cmd = vec!["hypercase".to_owned(), "strip".to_owned()];
    if named {
        cmd.push("--root".to_owned());
        cmd.push(shell::quote(&root::rel(dir, corpus_root)));
    }
    let f = flags(sel);
    if !f.is_empty() {
        cmd.push(f);
    }
    if sel.gaps {
        cmd.push("--gaps".to_owned());
    }
    cmd.join(" ")
}

/// The corpus root, from `dir`, an absolute path: `given`, relative to `dir`;
/// or else the nearest directory, from `dir` upward, that a registry of `dir`'s
/// repository names as its corpus root, as every command finds it, refusing a
/// directory on the way, below the top, that is another repository's top.
/// `again` is the command that runs strip again, as an error that fixes what
/// failed says to. Go: findCorpusRoot.
pub(crate) fn find_corpus_root(dir: &str, given: &str, again: &str) -> Result<String, Error> {
    if !given.is_empty() {
        let mut p = given.to_owned();
        if !is_abs(&p) {
            p = join(&[dir, &p]);
        }
        if !osfs::stat(&p).is_ok_and(|fi| fi.is_dir()) {
            return Err(Error::new(format!(
                "--root {given} names no directory.\nName the corpus root relative to the current directory or by an absolute path."
            )));
        }
        return Ok(p);
    }
    const NAME: &str = "Name the corpus root with --root, relative to the current directory or by an absolute path.";
    let (top, at) = repo_of(dir)
        .map_err(|err| Error::new(format!("finding the corpus root failed: {err}.\n{NAME}")))?;
    let roots = match registry::read_roots(&osfs::dir_fs(&top)) {
        Ok(roots) => roots,
        Err(registry::SetFailure::Refused(errs)) => {
            return Err(Error::new(format!(
                "{} Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run {again} again.",
                refused_lines(&errs)
            )));
        }
        Err(registry::SetFailure::Reading(err)) => {
            return Err(Error::new(format!(
                "reading the repository's registries failed: {err}. Nothing was removed.\nFix what failed, then run {again} again."
            )));
        }
    };
    match root::nearest_root(&osfs::dir_fs(&top), &roots, &at) {
        Err(err) => Err(Error::new(format!(
            "finding the corpus root failed: {err}. Nothing was removed.\nRun strip in that repository, or name a corpus root of this one with --root, relative to the current directory or by an absolute path."
        ))),
        Ok(Some(c)) => Ok(join(&[top.as_str(), c.dir()])),
        Ok(None) => Err(Error::new(format!(
            "no registry in {}/, at the top of the repository, names a directory from the current one upward as its corpus root.\nRun strip inside a corpus root, or name one with --root, relative to the current directory or by an absolute path.",
            root::REGISTRIES
        ))),
    }
}

/// `dir`, on disk, as the top of its repository, on disk, and its path from
/// there. Go: repoOf.
fn repo_of(dir: &str) -> Result<(String, root::RepoDir), Error> {
    let (top, rel) = root::repo_on_disk(dir)?;
    let at = root::parse_repo_dir(&rel)?;
    Ok((top, at))
}

/// Why strip can't read each file a set of registries refuses, a line for
/// each. Go: refusedLines.
fn refused_lines(refused: &[registry::SetError]) -> String {
    let lines: Vec<String> = refused
        .iter()
        .map(|e| match e.why {
            registry::Refusal::Stale(_) => format!("{} is a registry, and {}.", e.path, e.why),
            _ => format!("{} can't be read as a registry: {}.", e.path, e.why),
        })
        .collect();
    lines.join("\n")
}

/// A selection as the flags that limit it. Go: flags.
pub(crate) fn flags(sel: &Selection) -> String {
    let mut given = Vec::new();
    if !sel.test.is_zero() {
        given.push(format!("--test {}", sel.test));
    }
    if !sel.perturbation.is_base() {
        given.push(format!(
            "--perturbation {}",
            sel.perturbation.name_and_lang()
        ));
    }
    given.join(" ")
}

/// Which members a limited selection selects in an archive's packed file in
/// a harness directory. Go: what.
pub(crate) fn what(sel: &Selection) -> String {
    let input = &sel.perturbation;
    let prefix = input.harness_prefix();
    let name = sel.test.name();
    if input.is_base() {
        return format!("{prefix}{OUT}/{name}/… or {prefix}{VIA}/{name}/…, at any level");
    }
    if sel.test.is_zero() {
        return format!("{prefix}…");
    }
    format!("{prefix}{OUT}/{name}/… or {prefix}{VIA}/{name}/…")
}
