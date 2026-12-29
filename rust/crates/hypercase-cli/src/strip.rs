// Ported from github.com/sdboyer/hypercase/cmd/hypercase/strip.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;
use std::io::Write;

use hypercase::archive::{self, InputKind, parse_perturbation_id, parse_test_id, valid_name};
use hypercase::internal::registry;
use hypercase::internal::{osfs, root, shell, walk};
use hypercase::internal::strip::{self, Selection};
use jenny::Error;
use jenny::fs::{FileMode, is_abs, join};

use crate::cobra::{Cmd, Command, Flag, Kind, Parsed, Refusal, Tree};
use crate::{Context, Failure, Runner, usagef};

/// The strip command. Go: stripCommand.
pub(crate) const STRIP: Command<Runner> = Command {
    use_line: "strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]",
    short: "Remove update-written sections from a corpus root's archives",
    flags: &[
        Flag {
            name: "root",
            usage: "the corpus root, at `dir` relative to the current directory, or absolute",
            kind: Kind::Once,
        },
        Flag {
            name: "test",
            usage: "strip only the sections of the test `name/lang`, by its name and the language of the hypercase that ran it, at every level",
            kind: Kind::Once,
        },
        Flag {
            name: "perturbation",
            usage: "strip only the sections under the variant of the perturbation `name/lang`, by its name and the language of the hypercase that made it",
            kind: Kind::Once,
        },
        Flag {
            name: "gaps",
            usage: "strip the sections of cases and variants a gap marks too",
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

/// What strip did to one file: a line of its output, which names the file
/// by its path relative to the corpus root. Go: stripped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stripped {
    pub(crate) path: String,
    pub(crate) text: String,
    pub(crate) problem: bool,
}

/// A registry of the corpus root being stripped, in the repository's
/// `testdata/hypercase/`, and its package's findings directory. Go:
/// ownRegistry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OwnRegistry {
    pub(crate) path: String,
    pub(crate) findings: String,
    /// The registry's language.
    pub(crate) lang: String,
    /// Whether it records the root-package check.
    pub(crate) checked: bool,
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
    // Strip leaves the registries where it leaves anything else as it was,
    // so strip run again after a failure finds the same root as this run.
    // A strip of every section removes the registries, so the commands it
    // prints for marked cases, run after it, name the root.
    let bare = find_corpus_root(&dir, "", "");
    let named = !bare.is_ok_and(|b| b == corpus_root);
    let again = rerun(&dir, &corpus_root, named, sel);
    let removes_registries = sel.test.is_zero() && sel.perturbation.is_base();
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
    // can't take fails strip, since strip can't tell which of the tests it
    // registers are file converters, and so do registries that disagree,
    // and a language none of whose registries records the root-package
    // check, as every other reader of the corpus root's registries but an
    // update refuses them.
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
    let on_disk = |p: &str| join(&[corpus_root.as_str(), p]);
    // The registries that record no root-package check, then those that
    // do, as their removal below goes.
    let (checked, mut own): (Vec<OwnRegistry>, Vec<OwnRegistry>) = d
        .regs
        .iter()
        .map(|g| OwnRegistry {
            path: join(&[top.as_str(), &g.path()]),
            findings: join(&[top.as_str(), &registry::findings_of(&g.lang, &g.dir)]),
            lang: g.lang.clone(),
            checked: g.registry.root_package,
        })
        .partition(|r| r.checked);
    own.extend(checked);

    // The archives: the inputs of each corpus the registries declare, as
    // walk::inputs lists them, and every other *.txtar under the root's
    // testdata/, as the root-package check walks it, past the registries,
    // other corpus roots and other repositories' tops, in the walk's
    // order. A symbolic link under testdata/ fails strip, and so does an
    // entry of a corpus's directory that is no input.
    let declared: BTreeSet<String> = d.corpora.iter().map(|c| c.dir.clone()).collect();
    let others = walk::others(&top, &at, &d.roots);
    let (mut paths, links, err) = walk::archives_outside(&td, &others, &declared);
    if let Some(err) = err {
        return fail(
            stderr,
            format!(
                "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                rel(&td)
            ),
        );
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
    for corpus in &declared {
        let dir = root::corpus(corpus);
        match walk::inputs(&walk::OsDir(&corpus_root), &dir, false) {
            Ok(inputs) => paths.extend(inputs.iter().map(|input| on_disk(&input.path))),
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
    // Go: slices.SortFunc, comparing the paths' elements.
    paths.sort_by(|a, b| a.split('/').cmp(b.split('/')));
    if !sel.test.is_zero() || !sel.perturbation.is_base() {
        let (ok, left) = matches(&corpus_root, &paths, sel);
        if !ok && left.is_empty() {
            return fail(
                stderr,
                format!(
                    "{} matches no section under {root_name}: no archive holds {}.\nName a test or perturbation whose sections an archive holds.",
                    flags(sel),
                    what(sel)
                ),
            );
        } else if !ok {
            let each: Vec<String> = left
                .iter()
                .map(|l| format!("{}: {}", l.path, l.text))
                .collect();
            return fail(
                stderr,
                format!(
                    "{} matches no section that strip removes under {root_name}. Only archives that it leaves as they are hold {}, or can't be read:\n{}\nFix them, then run {again} again.",
                    flags(sel),
                    what(sel),
                    each.join("\n")
                ),
            );
        }
    }

    let mut lines: Vec<Stripped> = Vec::new();
    let mut add = |p: &str, text: String, problem: bool| {
        lines.push(Stripped {
            path: rel(p),
            text,
            problem,
        });
    };
    // Whether a *.txtar file was left as it was, so that strip must run
    // again: one that Archive refuses, as no archive of the corpus root by
    // its path or for problems of form, or one whose write failed.
    let mut left_archive = false;
    for p in &paths {
        // What the registries say of the file converters over the corpus.
        let mut each = sel.clone();
        let in_td = root::rel(&td, p);
        let corpus = in_td.split_once('/').map_or(in_td.as_str(), |(c, _)| c);
        each.file_converters = Some(d.file_converters(corpus));
        let r = match strip::archive(&corpus_root, p, &each) {
            Ok(r) => r,
            Err(err) => {
                add(
                    p,
                    format!("left as it was: {err}, then run {again} again."),
                    true,
                );
                left_archive = true;
                continue;
            }
        };
        match r.removed.len() {
            0 => {}
            1 => add(p, "removed 1 section".to_owned(), false),
            n => add(p, format!("removed {n} sections"), false),
        }
        for g in &r.gaps {
            if g.test.is_zero() {
                // A perturbation's variant a gap marks: the command that
                // strips it strips every section under it, in every
                // archive, the variants a gap marks among them.
                let gap_sel = Selection {
                    perturbation: g.input.clone(),
                    gaps: true,
                    ..Selection::default()
                };
                add(
                    p,
                    format!(
                        "left the variant {}, which the gap on line {} of {} marks; {} strips it, with every other section under {}, and {}'s variants of the other archives under the corpus root, those a gap marks among them",
                        g.input,
                        g.line,
                        g.gaps,
                        rerun(&dir, &corpus_root, named || removes_registries, &gap_sel),
                        g.input.prefix(),
                        g.input.name_and_lang()
                    ),
                    false,
                );
                continue;
            }
            // The command that strips the case: its test's sections,
            // under its perturbation for a perturbation's variant's case.
            // No flag limits strip to one archive or to a hand-written
            // variant, so it strips the test's other marked cases too.
            let name = format!("{}{}", g.input.prefix(), g.test);
            let mut gap_sel = Selection {
                test: g.test.clone(),
                gaps: true,
                ..Selection::default()
            };
            let mut reach = format!("{}'s other marked cases", g.test);
            if g.input.kind() == Some(InputKind::Perturbation) {
                gap_sel.perturbation = g.input.clone();
                reach.push_str(&format!(" under {}", g.input.prefix()));
            }
            add(
                p,
                format!(
                    "left the case {name}, which the gap on line {} of {} marks; {} strips it, and {reach}",
                    g.line,
                    g.gaps,
                    rerun(&dir, &corpus_root, named || removes_registries, &gap_sel)
                ),
                false,
            );
        }
    }
    if removes_registries {
        // A registry goes only once its package's findings files have, so
        // that a strip run again finds those left, and only once no
        // *.txtar file is left as it was, so that a strip run again, once
        // it is fixed, moved into a corpus's directory or deleted, reads
        // the registries as this one did. One that records the
        // root-package check goes only once each registry of its language
        // that records none has, so that a strip run again, which refuses
        // a language none of whose registries records the check, finds the
        // check this one records.
        let lock = root::lock_in(&corpus_root);
        // The languages this run left a registry of.
        let mut left_in: BTreeSet<&str> = BTreeSet::new();
        for g in &own {
            let mut left = false;
            let ps = match findings(&g.findings) {
                Ok(ps) => ps,
                Err(err) => {
                    add(
                        &g.findings,
                        format!(
                            "left as it was: reading it failed: {err}. Fix what failed, then run {again} again."
                        ),
                        true,
                    );
                    left = true;
                    Vec::new()
                }
            };
            for p in &ps {
                if let Err(err) = archive::remove_file(&lock, p) {
                    add(
                        p,
                        format!(
                            "left in place: removing it failed: {err}. Fix what failed, then run {again} again."
                        ),
                        true,
                    );
                    left = true;
                }
            }
            if left {
                add(
                    &g.path,
                    "left in place, so that strip run again finds the findings files of its package that this run left.".to_owned(),
                    false,
                );
                left_in.insert(&g.lang);
                continue;
            }
            if left_archive {
                add(
                    &g.path,
                    "left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.".to_owned(),
                    false,
                );
                left_in.insert(&g.lang);
                continue;
            }
            if g.checked && left_in.contains(g.lang.as_str()) {
                add(
                    &g.path,
                    format!(
                        "left in place, since this run left another {} registry, so that strip run again finds the root-package check this one records.",
                        g.lang
                    ),
                    false,
                );
                continue;
            }
            if let Err(err) = archive::remove_file(&lock, &g.path) {
                add(
                    &g.path,
                    format!(
                        "left in place: removing it failed: {err}. Fix what failed, then run {again} again."
                    ),
                    true,
                );
                left_in.insert(&g.lang);
            }
        }
    }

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

/// Whether `sel` selects a section of an archive of the corpus root that
/// strip strips. When it selects none, also each archive that strip leaves
/// as it is and that holds a section `sel` selects, or that it can't read,
/// with why. Go: matches.
pub(crate) fn matches(
    corpus_root: &str,
    paths: &[String],
    sel: &Selection,
) -> (bool, Vec<Stripped>) {
    let mut left = Vec::new();
    for p in paths {
        let rel = root::rel(corpus_root, p);
        let data = match osfs::read_file(p) {
            Ok(data) => data,
            Err(err) => {
                left.push(Stripped {
                    path: rel,
                    text: format!("reading it failed: {err}."),
                    problem: false,
                });
                continue;
            }
        };
        let a = archive::parse(&data);
        if !a.sections.iter().any(|s| sel.selects(&s.name)) {
            continue;
        }
        match strip::check_path(corpus_root, p).and_then(|()| strip::check_form(&a)) {
            Ok(()) => return (true, Vec::new()),
            Err(why) => left.push(Stripped {
                path: rel,
                text: format!("{why}."),
                problem: false,
            }),
        }
    }
    (false, left)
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

/// Which sections a limited selection selects. Go: what.
pub(crate) fn what(sel: &Selection) -> String {
    let (c, input) = (&sel.test, &sel.perturbation);
    if input.is_base() {
        return format!(
            "{}… or {}…, at any level",
            input.out_dir(c),
            input.via_dir(c)
        );
    }
    if c.is_zero() {
        return format!("{}…", input.prefix());
    }
    format!("{}… or {}…", input.out_dir(c), input.via_dir(c))
}

/// The findings files in `dir`, a harness's findings directory,
/// `testdata/checks/`: each regular file whose name is a check's, under the
/// naming rule, then `.txt`. A harness with no `testdata/checks/` has none.
/// Go: findings, which returns the files of the entries read before an
/// error with the error; [`osfs::read_dir`] returns no entries with its
/// error, so this returns the error alone.
pub(crate) fn findings(dir: &str) -> Result<Vec<String>, Error> {
    let entries = match osfs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.is_not_exist() => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let mut ps = Vec::new();
    for e in &entries {
        if let Some(name) = e.name().strip_suffix(".txt")
            && e.type_bits().is_regular()
            && valid_name(name)
        {
            ps.push(join(&[dir, e.name()]));
        }
    }
    Ok(ps)
}
