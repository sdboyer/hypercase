// Ported from github.com/sdboyer/hypercase/cmd/hypercase/strip.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use hypercase::archive::{self, InputId, InputKind, NAME_RULE, valid_name};
use hypercase::internal::registry::{self, FormatError};
use hypercase::internal::root::{CorpusRoot, NestedError, SkippedError, parse_corpus_root};
use hypercase::internal::{osfs, root, shell, walk};
use hypercase::strip::{self, Selection};
use hypercase::toolchain::{
    NAMED_WORKSPACE, ROOT, ROOT_MODIFIER, ROOT_POSSESSIVE, TEST_COMMAND, WORKSPACE,
};
use jenny::Error;
use jenny::fs::{FileMode, is_abs, join};

use crate::cobra::{Cmd, Command, Flag, Kind, Parsed, Refusal, Tree};
use crate::{Context, Failure, Runner, usagef};

/// The strip command. Go: stripCommand.
pub(crate) const STRIP: Command<Runner> = Command {
    use_line: "strip [--root dir] [--test name] [--perturbation name] [--gaps]",
    short: "Remove update-written sections from a corpus root's archives",
    flags: &[
        Flag {
            name: "root",
            usage: "the corpus root, at `dir` relative to the current directory, or absolute",
            kind: Kind::Once,
        },
        Flag {
            name: "test",
            usage: "strip only the sections of test `name`, at every level",
            kind: Kind::Once,
        },
        Flag {
            name: "perturbation",
            usage: "strip only the sections under the variant of perturbation `name`",
            kind: Kind::Once,
        },
        Flag {
            name: "gaps",
            usage: "strip the sections of cases a gap marks too",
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
        let value = parsed.string(name);
        if parsed.changed(name) && value.is_empty() {
            return Err(usagef(
                path,
                &format!("--{name} names {what}, and was given an empty name."),
            ));
        }
        if name != "root" && !value.is_empty() && !valid_name(&value) {
            return Err(usagef(
                path,
                &format!("--{name} {value} is no {name}'s name, which is {NAME_RULE}."),
            ));
        }
    }
    let sel = Selection {
        test: parsed.string("test"),
        perturbation: parsed.string("perturbation"),
        gaps: parsed.bool("gaps"),
        file_converters: None,
    };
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

/// A registry that records the corpus root being stripped, and its
/// package's findings directory. Go: ownRegistry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OwnRegistry {
    pub(crate) path: String,
    pub(crate) findings: String,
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
    // The testdata/ strip reads first, --root's or else the current
    // directory's, where it finds the registry that records the corpus
    // root: a symbolic link there fails strip before it reads anything
    // through it. With --root, the current directory's is a package's
    // testdata/ like any other, which strip reads for its registry, through
    // a link too.
    let mut first = dir.clone();
    if !given.is_empty() {
        first = given.to_owned();
        if !is_abs(&first) {
            first = join(&[dir.as_str(), &first]);
        }
    }
    let link = root::testdata_in(&first);
    if osfs::lstat(&link).is_ok_and(|fi| is_link(fi.mode())) {
        let (reason, it) = walk::link_reason(&link, std::slice::from_ref(&link), &|p| {
            root::rel(&first, p)
        });
        // Run again with no --root inside a workspace, away from its root,
        // strip finds the corpus root only by a registry in testdata/,
        // which the fix may leave out. Outside a workspace, a registry is
        // no help, and strip run again says what is.
        let mut more = String::new();
        if given.is_empty() && root::workspace(&dir).is_ok_and(|m| m != dir) {
            more = format!(
                " If the current directory then holds no registry, testdata/{}, name the corpus root with --root, relative to the current directory or by an absolute path.",
                registry::NAME
            );
        }
        return fail(
            stderr,
            format!(
                "{reason}. Nothing was removed.\n{}, then run {} again.{more}",
                link_fix(it),
                rerun(&dir, &first, !given.is_empty(), sel)
            ),
        );
    }
    let corpus_root = match find_corpus_root(&dir, given) {
        Ok(c) => c,
        Err(err) => return fail(stderr, err.to_string()),
    };
    // A symbolic link in place of the corpus root's testdata/, which the
    // registry read first may name, is refused below, whatever it names.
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
    let module = match root::workspace(&corpus_root) {
        Ok(m) => m,
        Err(err) => {
            return fail(
                stderr,
                format!(
                    "finding the {} of {corpus_root} failed: {err}.\nName a corpus root inside a {} with --root, relative to the current directory or by an absolute path.",
                    ROOT.rust, NAMED_WORKSPACE.rust
                ),
            );
        }
    };
    // corpus_root is below module, which root::workspace found from it, so
    // its path from there is a corpus root.
    let root_rel = match parse_corpus_root(&root::rel(&module, &corpus_root)) {
        Ok(c) => c,
        Err(err) => return fail(stderr, err.to_string()),
    };
    let root_name = if root_rel == CorpusRoot::workspace_root() {
        format!("the {} corpus", ROOT_MODIFIER.rust)
    } else {
        format!("the corpus root {root_rel}")
    };
    let rel = |p: &str| root::rel(&corpus_root, p);
    // A line that says to run strip again names the root with --root,
    // unless strip run again from dir with no --root finds the same root
    // whether or not this run removes the registry there: dir is the
    // workspace root, the corpus root the workspace-root corpus, and the
    // registry there, if any, records it.
    let bare = find_corpus_root(&dir, "");
    let named = dir != module || corpus_root != module || !bare.is_ok_and(|b| b == corpus_root);
    let again = rerun(&dir, &corpus_root, named, sel);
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

    // The registries, read before anything is removed: those that record
    // the corpus root, and the corpus roots the others record.
    let (found, err) = registry::find(&module);
    if let Some(err) = err {
        return fail(
            stderr,
            format!(
                "finding the {} registries failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                ROOT_POSSESSIVE.rust
            ),
        );
    }
    let mut own: Vec<OwnRegistry> = Vec::new();
    let mut others: BTreeSet<String> = BTreeSet::new();
    // update variable → the registries that record it
    let mut vars: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // those that record the corpus root, read whole
    let mut regs: Vec<registry::Registry> = Vec::new();
    for f in &found {
        let data = match osfs::read_file(&f.path) {
            Ok(data) => data,
            Err(err) => {
                return fail(
                    stderr,
                    format!(
                        "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                        rel(&f.path)
                    ),
                );
            }
        };
        let h = match registry::peek(&data) {
            Ok(h) => h,
            Err(err) => {
                return fail(
                    stderr,
                    format!(
                        "{} can't be read as a registry: {err}. So strip can't tell which corpus root it records, or the update to run. Nothing was removed.\nFix the file or delete it, then run {again} again.",
                        rel(&f.path)
                    ),
                );
            }
        };
        if h.corpus_root != root_rel {
            others.insert(join(&[module.as_str(), h.corpus_root.as_str()]));
            continue;
        }
        own.push(OwnRegistry {
            path: f.path.clone(),
            findings: join(&[module.as_str(), &f.package.findings()]),
        });
        if !h.update_var.is_empty() {
            vars.entry(h.update_var).or_default().push(rel(&f.path));
        }
        // The tests it registers over each corpus, so that strip can tell a
        // file converter's via/ from a section of no case. A registry of
        // another format stores them in a form this strip doesn't read, and
        // tells it of no test.
        match registry::parse(&data) {
            Ok(reg) => regs.push(reg),
            Err(err) if err.find::<FormatError>().is_some() => continue,
            Err(err) => {
                return fail(
                    stderr,
                    format!(
                        "{} can't be read as a registry: {err}. So strip can't tell which of the tests it registers are file converters. Nothing was removed.\nFix the file or delete it, then run {again} again.",
                        rel(&f.path)
                    ),
                );
            }
        }
    }
    let converters = registry::file_converters(&regs); // corpus → test → whether it is a file converter
    if vars.len() > 1 {
        let each: Vec<String> = vars
            .iter()
            .map(|(v, paths)| format!("{v}, in {}", paths.join(" and ")))
            .collect();
        return fail(
            stderr,
            format!(
                "the registries that record {root_name} record different update variables: {}. Nothing was removed.\nOne project's registries record its one update variable: give every package over the corpus root the same decl.Project, run its update, then run {again} again.",
                each.join("; ")
            ),
        );
    }

    // The archives: the inputs of each corpus the registries declare, as
    // walk::inputs lists them, and every other *.txtar under the root's
    // testdata/, as the root-package check walks it, past nested
    // workspaces and other corpus roots, in the walk's order. A symbolic
    // link under testdata/ fails strip, and so does an entry of a corpus's
    // directory that is no input.
    let mut declared: BTreeSet<String> = BTreeSet::new();
    for g in &regs {
        for d in g.declarations() {
            declared.insert(d.dir);
        }
    }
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
    let on_disk = |p: &str| join(&[module.as_str(), p]);
    for corpus in &declared {
        let dir = root_rel.corpus(corpus);
        match walk::inputs(&walk::OsDir(&module), &dir, false) {
            Ok(inputs) => paths.extend(inputs.iter().map(|input| on_disk(&input.path))),
            Err(err) => {
                let msg = match err.find::<walk::EntryError>() {
                    Some(e) => format!(
                        "{}. Nothing was removed.\n{}, then run {again} again.",
                        e.what(&rel(&on_disk(&e.path))),
                        e.fix
                    ),
                    None => format!(
                        "reading {} failed: {err}. Nothing was removed.\nFix what failed, then run {again} again.",
                        rel(&on_disk(&dir))
                    ),
                };
                return fail(stderr, msg);
            }
        }
    }
    // Go: slices.SortFunc, comparing the paths' elements.
    paths.sort_by(|a, b| a.split('/').cmp(b.split('/')));
    if !sel.test.is_empty() || !sel.perturbation.is_empty() {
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
        each.file_converters = converters.get(corpus).cloned();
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
                gap_sel.perturbation = g.input.name().to_owned();
                reach.push_str(&format!(" under {}", g.input.prefix()));
            }
            add(
                p,
                format!(
                    "left the case {name}, which the gap on line {} of {} marks; {} strips it, and {reach}",
                    g.line,
                    g.gaps,
                    rerun(&dir, &corpus_root, named, &gap_sel)
                ),
                false,
            );
        }
    }
    if sel.test.is_empty() && sel.perturbation.is_empty() {
        // A registry goes only once its package's findings files have, so
        // that a strip run again finds those left, and only once no
        // *.txtar file is left as it was, so that a strip run again, once
        // it is fixed, moved into a corpus's directory or deleted, reads
        // the registries as this one did.
        let lock = root::lock_in(&corpus_root);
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
                continue;
            }
            if left_archive {
                add(
                    &g.path,
                    "left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.".to_owned(),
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
    if vars.len() == 1 {
        for v in vars.keys() {
            let _ = writeln!(
                stdout,
                "Next, run {v}=1 {} at the {}, and again until it changes nothing.",
                TEST_COMMAND.rust, ROOT.rust
            );
        }
    } else {
        let _ = writeln!(
            stdout,
            "Next, run the project's update over the whole {}, at its root, and again until it changes nothing: no registry records {root_name}, so strip can't name its update variable.",
            WORKSPACE.rust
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
/// or else the one that the registry of the package in `dir` records; or else,
/// when `dir` is the workspace root, the workspace root. A directory the test
/// command skips is no package's, and has no registry: strip says so of a
/// registry file there. Anywhere else with no registry, strip can't tell the
/// package's corpus root, and asks for `--root`. A registry's corpus root
/// inside another workspace, one nested in the package's, is refused, by
/// [`CorpusRoot::within`]: strip reads a corpus root's registries in its own
/// workspace, and the package's is another. Go: findCorpusRoot.
pub(crate) fn find_corpus_root(dir: &str, given: &str) -> Result<String, Error> {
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
    let module = root::workspace(dir).map_err(|err| {
        Error::new(format!(
            "finding the {} failed: {err}.\nRun strip inside a {}, or name the corpus root with --root, relative to the current directory or by an absolute path.",
            ROOT.rust, NAMED_WORKSPACE.rust
        ))
    })?;
    let mod_fs = osfs::dir_fs(&module);
    let (p, read) = match root::package_of(&mod_fs, &root::rel(&module, dir)) {
        Ok(pkg) => {
            let p = join(&[module.as_str(), &registry::path_of(&pkg)]);
            let read = osfs::read_file(&p);
            (p, Some(read))
        }
        Err(err) => {
            let Some(skipped) = err.find::<SkippedError>() else {
                return Err(err);
            };
            let (stray, ok) = registry::stray(&mod_fs, skipped);
            match ok {
                Err(serr) => {
                    return Err(Error::new(format!(
                        "reading {} failed: {serr}, so strip can't tell whether it is a registry.\nFix what failed, or name the corpus root with --root, relative to the current directory or by an absolute path.",
                        root::rel(dir, &join(&[module.as_str(), &stray]))
                    )));
                }
                Ok(true) => {
                    return Err(Error::new(format!(
                        "{skipped}, so the current directory is no package's, and testdata/{} in it is no registry a run writes or strip reads.\nName the corpus root with --root, relative to the current directory or by an absolute path, or run strip at the {}.",
                        registry::NAME,
                        ROOT.rust
                    )));
                }
                Ok(false) => (String::new(), None),
            }
        }
    };
    // A directory hypercase skips has no registry to read.
    let data = match read {
        Some(Ok(data)) => data,
        Some(Err(err)) if !err.is_not_exist() => {
            return Err(Error::new(format!(
                "reading {} failed: {err}, so strip can't tell which corpus root it records.\nFix what failed, or name the corpus root with --root, relative to the current directory or by an absolute path.",
                root::rel(dir, &p)
            )));
        }
        _ if dir == module => return Ok(module),
        _ => {
            return Err(Error::new(format!(
                "the current directory holds no registry, testdata/{}, to say which corpus root its package's tests read, and it isn't the {}, {}, where strip finds the {} corpus.\nName the corpus root with --root, relative to the current directory or by an absolute path, or run strip at the {}.",
                registry::NAME,
                ROOT.rust,
                root::rel(dir, &module),
                ROOT_MODIFIER.rust,
                ROOT.rust
            )));
        }
    };
    let h = registry::peek(&data).map_err(|err| {
        Error::new(format!(
            "{} can't be read as a registry: {err}, so strip can't tell which corpus root it records.\nName the corpus root with --root, relative to the current directory or by an absolute path.",
            root::rel(dir, &p)
        ))
    })?;
    if let Err(err) = h.corpus_root.within(&mod_fs)
        && let Some(nested) = err.find::<NestedError>()
    {
        let m = join(&[module.as_str(), &nested.nested]);
        let w = WORKSPACE.rust;
        return Err(Error::new(format!(
            "{} records the corpus root {}, which lies inside the {w} at {}, and not in the {w} at {}, the package's.\nMove the corpus root out of the {w} at {}, or name it with --root, relative to the current directory or by an absolute path, to strip it as a corpus root of that {w}.",
            root::rel(dir, &p),
            h.corpus_root,
            root::rel(dir, &m),
            root::rel(dir, &module),
            root::rel(dir, &m)
        )));
    }
    Ok(join(&[module.as_str(), h.corpus_root.as_str()]))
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
    if !sel.test.is_empty() {
        given.push(format!("--test {}", sel.test));
    }
    if !sel.perturbation.is_empty() {
        given.push(format!("--perturbation {}", sel.perturbation));
    }
    given.join(" ")
}

/// Which sections a limited selection selects. Go: what.
pub(crate) fn what(sel: &Selection) -> String {
    let c = &sel.test;
    if sel.perturbation.is_empty() {
        let input = InputId::BASE;
        return format!(
            "{}… or {}…, at any level",
            input.out_dir(c),
            input.via_dir(c)
        );
    }
    let input = InputId::perturbation(&sel.perturbation);
    if c.is_empty() {
        return format!("{}…", input.prefix());
    }
    format!("{}… or {}…", input.out_dir(c), input.via_dir(c))
}

/// The findings files in `dir`, a package's findings directory,
/// `testdata/checks/`: each regular file whose name is a check's, under the
/// naming rule, then `.txt`. A package with no `testdata/checks/` has none.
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
