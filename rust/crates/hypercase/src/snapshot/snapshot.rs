// Ported from github.com/sdboyer/hypercase/snapshot/snapshot.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

use jenny::fs::{FileMode, Fs, valid_path};
use jenny::quote::quote;

use crate::archive::{
    self, Archive, CheckedArchive, IN, InputId, Member, NAME_RULE, PARAMS_TREE, Problem, Section,
    TreeError, VariantInput, View, holds, holds_name, parse_member, reserved_for, split_input,
    valid_corpus_dir, valid_name,
};
use crate::decl::{CorpusType, Project, Type, new_corpus};
use crate::internal::{hooks, osfs, registry, root as introot, subtree, walk};
use crate::root::Corpus;
use crate::toolchain::{ROOT, TEST_COMMAND};

/// Turns each tree's files into the sections `in/<tree>/<path>`, with each
/// file's bytes exactly as read, through the walk
/// [`tree_sections`](crate::archive::tree_sections). The sections are
/// sorted by name, so the same trees always serialize to the same bytes.
///
/// A tree's name is one path element, not params, which is reserved, and
/// one an archive's section names can hold, so no newline. Each tree holds
/// at least one file. What the walk refuses, an empty directory, a file
/// that isn't regular or one that wouldn't read back as written, fails
/// serialize, and so does an error reading any path. Each failure names the
/// tree and the path, and returns no sections. The project's command
/// filters out what it doesn't take before it calls serialize.
pub fn serialize(trees: &BTreeMap<String, &dyn Fs>) -> Result<Vec<Section>, jenny::Error> {
    if trees.is_empty() {
        return Err(jenny::Error::new(
            "there are no trees to serialize, and an input holds at least one.\nPass the input's trees, by name.",
        ));
    }
    let mut ss = Vec::new();
    // Go ranges over the names sorted, as a BTreeMap holds them.
    for (name, tree) in trees {
        check_tree(name)?;
        // Go refuses a nil tree here: "the tree %s is nil.\nPass the tree's
        // files as an fs.FS." A &dyn Fs is never nil.
        let got = match archive::tree_sections(&tree_dir(name), *tree) {
            Ok(got) => got,
            Err(err) => {
                let (at, err) = match err.find::<TreeError>() {
                    Some(te) => (format!(", at {}", te.path), te.err.clone()),
                    None => (String::new(), err),
                };
                return Err(jenny::Error::new(format!(
                    "the tree {name}{at}: {err}.\nFix the file, or leave it out of the tree: the project's command chooses which files make the input."
                )));
            }
        };
        if got.is_empty() {
            return Err(jenny::Error::new(format!(
                "the tree {name} holds no files, and an archive holds a tree only as its files.\nGive the tree its files, or leave it out."
            )));
        }
        ss.extend(got);
    }
    ss.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(ss)
}

/// Checks a tree's name: one path element, not params, and one a section's
/// name holds. Every section of the tree is named `in/<name>/<path>`, so
/// the name holds where `in/<name>/` does.
fn check_tree(name: &str) -> Result<(), jenny::Error> {
    if name == "." || !valid_path(name) || name.contains('/') {
        return Err(jenny::Error::new(format!(
            "the tree name {} isn't one path element: a tree is the directory under in/ that holds it, such as sheet for in/sheet/.\nName the tree with one element.",
            quote(name)
        )));
    }
    if name == PARAMS_TREE {
        return Err(jenny::Error::new(
            "the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none.\nName the tree otherwise.",
        ));
    }
    if let Err(err) = holds_name(&tree_dir(name)) {
        return Err(jenny::Error::new(format!(
            "the tree name {} can't be held in an archive, in the names of its sections: {err}.\nName the tree otherwise.",
            quote(name)
        )));
    }
    Ok(())
}

/// What the names of the base's sections of a tree's files start with:
/// `in/<name>/`. Go: treeDir.
fn tree_dir(name: &str) -> String {
    format!("{}{name}/", InputId::BASE.in_dir())
}

/// Whether a section is one of the base's in/. Go: baseInput.
fn base_input(m: &Member) -> bool {
    m.input().is_base() && m.top() == IN
}

/// Refuses to run a primitive that writes an archive's inputs while the
/// variable the project's update variable names is set: no update writes an
/// archive's inputs. `what` is what the primitive does, as "creates an input",
/// and `fix` how a person does it otherwise.
///
/// Go first refuses a project whose UpdateVar is empty: "%s has no update
/// variable to check: the project's UpdateVar is empty, and %s refuses
/// during an update.\nPass the decl.Project the project registers.", naming
/// the primitive. An [`UpdateVar`](crate::decl::UpdateVar) is never empty,
/// so the primitive's name, which only that refusal used, isn't passed.
fn not_during_update(project: &Project, what: &str, fix: &str) -> Result<(), jenny::Error> {
    let update_var = project.update_var.as_str();
    if !osfs::getenv(update_var).is_empty() {
        return Err(jenny::Error::new(format!(
            "{update_var} is set, so this may be an update, and no update {what}.\n{fix} from the project's command, or from a test run without {update_var}."
        )));
    }
    Ok(())
}

/// The refusal of the default [`Corpus`], which names no corpus root.
fn no_corpus(func: &str) -> jenny::Error {
    jenny::Error::new(format!(
        "{func} was given no corpus root.\nFind it with root.Find, from the command's directory and the path the package passes to hypercase.Root."
    ))
}

/// Writes `sections`, under an empty comment, as the new archive
/// `testdata/<typ.dir>/<name>.txtar` under the corpus root `c`, and returns
/// its path. `c` is as [`root::find`](crate::root::find) finds it, and its
/// directory exists; create makes `testdata/<typ.dir>/` under it if it is
/// missing. A registry that names `c` as its corpus root, at the top of
/// `c`'s git repository, declares `typ.dir`, as a corpus type's directory
/// or the corpus of a suite over the raw input, so that its package's tests
/// read the archive: the path a package passes to [`root`](crate::root())
/// and the one a command passes to `root::find` are written apart, and
/// create checks one against the other. Of `typ`, it checks the directory
/// alone, not the Rust type: the package's tests read its input as the
/// corpus type they register with that directory. Every update writes the
/// package's registry, so create works once the package's first update has
/// run. With no archive yet, that update fails for each suite the package
/// registers, since the suite applies to no input, and writes the registry
/// still. Create reads the repository's registries as a [`registry::Set`]:
/// each it parses whole, and one of its test file patterns matches a file.
/// While the set refuses one, `c`'s registries disagree, as
/// [`registry::declare`] finds, or none of a language's registries records
/// the root-package check, create writes nothing. `project` is the
/// project's declaration, as the project registers it: no update creates an
/// archive, so while the variable its update variable names is set, create
/// fails, naming it, and writes nothing.
///
/// `name` is the archive's name, without .txtar, and follows the naming
/// rule, which no path does. A new archive has only its base's in/ files,
/// so every section is under in/, and there is at least one. The sections
/// are an archive with no problem of form, and they read back as written.
/// When any of these fails, nothing is written, and the error names what
/// failed.
///
/// The archive is written with
/// [`create_file`](crate::archive::create_file), under the corpus root's
/// lock, `testdata/.hypercase.lock` under the corpus root, which
/// [`rewrite_inputs`] takes too. Under the lock, an archive
/// that exists is refused, and otherwise the archive is written to a temp
/// file beside it and renamed to its name. So create never replaces an
/// archive that is there when it takes the lock, one another create made
/// while it waited included, and no reader sees part of one. A writer that
/// takes no lock, such as a person's editor, is outside that order: an
/// archive it writes after create looked is replaced. A write cut short
/// leaves only a temp file, which blocks no later create, and which the
/// root-package check reports. A write that fails leaves no file, and keeps
/// the directories create made for it: a concurrent create may have found
/// one, and removing it would fail that write. A run reads an empty
/// `testdata/<typ.dir>/` as it reads a missing one.
///
/// The comment is left empty, since the description is for a person to
/// write: until they do, the root-package check fails on the archive, and
/// an update still writes its outputs. Nor does the new input state any
/// flaw: an input states its flaws by hand.
pub fn create<T: CorpusType>(
    c: &Corpus,
    project: &Project,
    typ: &Type<T>,
    name: &str,
    sections: &[Section],
) -> Result<String, jenny::Error> {
    not_during_update(project, "creates an input", "Create the input")?;
    if *c == Corpus::default() {
        return Err(no_corpus("Create"));
    }
    if !valid_name(name) {
        return Err(jenny::Error::new(format!(
            "the input's name, {}, breaks the naming rule: {NAME_RULE}. An input's name is its archive's file name, less .txtar, and never a path.\nName the input by the rule.",
            quote(name)
        )));
    }
    check_dir(typ)?;
    let dir = c.dir();
    match osfs::stat(&dir) {
        Err(err) if err.is_not_exist() => {
            return Err(jenny::Error::new(format!(
                "the corpus root {dir} doesn't exist, so no package's tests would read the input.\nPass the corpus root: the {}, or the directory a package passes to hypercase.Root.",
                ROOT.rust
            )));
        }
        Err(err) => {
            return Err(jenny::Error::new(format!(
                "finding the corpus root {dir}: {err}.\nPass the corpus root: the {}, or the directory a package passes to hypercase.Root.",
                ROOT.rust
            )));
        }
        Ok(fi) if !fi.is_dir() => {
            return Err(jenny::Error::new(format!(
                "the corpus root {dir} isn't a directory.\nPass the corpus root: the {}, or the directory a package passes to hypercase.Root.",
                ROOT.rust
            )));
        }
        Ok(_) => {}
    }
    recorded(c, typ.dir.as_str(), project.update_var.as_str())?;
    if sections.is_empty() {
        return Err(jenny::Error::new(format!(
            "there are no sections for the input {name}, and a new archive holds its inputs.\nPass the sections Serialize makes from the input's trees."
        )));
    }
    for s in sections {
        // A name the grammar refuses is a problem of form, which the
        // archive's check below reports.
        if parse_member(&s.name).is_ok_and(|m| !base_input(&m)) {
            return Err(jenny::Error::new(format!(
                "the section {} isn't under in/, and a new archive holds only inputs: the update writes its outputs, and a person its other sections.\nPass the archive's inputs alone.",
                s.name
            )));
        }
    }
    let a = Archive {
        comment: Vec::new(),
        sections: sections.to_vec(),
    };
    if let Err(ps) = a.check() {
        return Err(jenny::Error::new(format!(
            "the sections for the input {name} have problems of form, so no test would run on it:\n{}\nFix the sections.",
            problem_list(&ps)
        )));
    }
    let data = a.read_back().map_err(|err| {
        jenny::Error::new(format!(
            "the sections for the input {name} can't be written: {err}.\nFix the section, or leave it out."
        ))
    })?;
    let corpus_dir = under(c, &c.corpus_root().corpus(typ.dir.as_str()));
    if let Err(err) = osfs::mkdir_all(&corpus_dir, FileMode(0o755)) {
        return Err(jenny::Error::new(format!(
            "creating {corpus_dir}: {err}.\nFix what stopped it, and create the input again."
        )));
    }
    let after_mkdir = hooks::AFTER_MKDIR.with(|h| h.borrow().clone());
    if let Some(after_mkdir) = after_mkdir {
        after_mkdir(&corpus_dir);
    }
    let file = under(c, &c.corpus_root().archive(typ.dir.as_str(), name));
    if let Err(err) = archive::create_file(&lock_path(c), &file, &data) {
        if err.is_exist() {
            return Err(jenny::Error::new(format!(
                "{file} exists, and Create never replaces an input.\nName the new input otherwise, or remove the archive first."
            )));
        }
        return Err(jenny::Error::new(format!(
            "creating {file}: {err}.\nFix what stopped the write, and create the input again."
        )));
    }
    Ok(file)
}

/// The path of the lock of the corpus root `c`, which [`create`] and
/// [`rewrite_inputs`] take.
fn lock_path(c: &Corpus) -> String {
    under(c, &c.corpus_root().lock())
}

/// `rel`, a slash path from `c`'s workspace root, on disk.
fn under(c: &Corpus, rel: &str) -> String {
    // Go's filepath.FromSlash, the identity on Unix.
    jenny::fs::join(&[c.workspace(), rel])
}

/// Refuses a corpus root that has no registry, and a corpus directory,
/// `dir`, that none of its registries declares, as a corpus type's
/// directory or the corpus of a suite over the raw input, by
/// [`Registry::declarations`](registry::Registry::declarations): the kinds
/// of declaration the root-package check counts, by the same rule. A
/// refusal of the directory names what the registries do declare. It
/// names each registry and each directory by its path from the workspace
/// root, and says the paths are from there: the root-package check names a
/// registry so, and a directory so in its refusal of an undeclared
/// directory.
///
/// It reads the corpus root's registries as a [`registry::Declared`], from
/// the top of the git repository the corpus root is in, as a reader of the
/// repository's tree reads them, and each file the set refuses fails create
/// before it writes anything: one whose corpus root can't be told, one
/// [`registry::parse`] refuses, a stale one, whose test file patterns match
/// no file, one whose package's path goes through a symbolic link, and one
/// whose corpus root [`registry::check_root`] refuses. So
/// do registries that disagree, a language none of whose registries records
/// the root-package check, as every other reader of the corpus root's
/// registries but an update refuses them, and a registry, or a directory,
/// that can't be read. A corpus root in no git repository has no registry.
/// Go: recorded.
fn recorded(c: &Corpus, dir: &str, update_var: &str) -> Result<(), jenny::Error> {
    let workspace = c.workspace();
    // Says the paths a refusal names are from the workspace root.
    let from_module = format!(" Each path is from the {}, {workspace}.", ROOT.rust);
    let (top, rel) = match introot::repo_on_disk(&c.dir()) {
        Ok(found) => found,
        Err(err) if err.find::<introot::NoRepoError>().is_some() => {
            return Err(jenny::Error::new(format!(
                "the corpus root {} has no registry: {err}, and a repository's registries are at its top, so no package's tests would read the input.\nCreate the input in a git checkout of the corpus root's repository.",
                quote(c.rel())
            )));
        }
        Err(err) => {
            return Err(jenny::Error::new(format!(
                "finding the corpus root {}: {err}.\nFix what stopped it, and create the input again.",
                c.dir()
            )));
        }
    };
    // A slash path from the top of the repository, on disk.
    let from_top = |p: &str| jenny::fs::join(&[top.as_str(), p]);
    let at = introot::parse_repo_dir(&rel).map_err(|err| {
        jenny::Error::new(format!(
            "finding the corpus root {}: {err}.\nFix what stopped it, and create the input again.",
            c.dir()
        ))
    })?;
    let d = match registry::read_declared(&osfs::dir_fs(&top), &at, false) {
        Ok(d) => d,
        Err(registry::DeclaredFailure::Set(registry::SetFailure::Refused(errs))) => {
            let mut lines = Vec::new();
            let (mut unread, mut unowned, mut untested, mut linked, mut nested, mut rooted) =
                (false, false, false, false, false, false);
            for e in &errs {
                let p = introot::rel(workspace, &from_top(&e.path));
                match &e.why {
                    registry::Refusal::Stale(_) => {
                        lines.push(format!("{p} is a registry, and {}.", e.why));
                        untested = true;
                    }
                    registry::Refusal::Unowned(err)
                        if err.find::<registry::LinkError>().is_some() =>
                    {
                        lines.push(format!("{p} is a registry, and {err}."));
                        linked = true;
                    }
                    registry::Refusal::Unowned(err)
                        if err.find::<registry::OutsideError>().is_some() =>
                    {
                        lines.push(format!("{p} is a registry, and {err}."));
                        nested = true;
                    }
                    registry::Refusal::Unowned(err)
                        if err.find::<registry::RootError>().is_some() =>
                    {
                        lines.push(format!("{p} is a registry, and {err}."));
                        rooted = true;
                    }
                    registry::Refusal::Unowned(err) => {
                        lines.push(format!(
                            "{p} can't be read: {err}, so Create can't tell what corpus root it names."
                        ));
                        unowned = true;
                    }
                    registry::Refusal::Parse(err) => {
                        lines.push(format!(
                            "{p} can't be read: {err}. The update of the {} package in {} writes it.",
                            e.lang,
                            introot::rel(workspace, &from_top(e.package.dir()))
                        ));
                        unread = true;
                    }
                }
            }
            let mut fixes = Vec::new();
            if unread {
                fixes.push(
                    "Run the update of each package whose registry can't be read, as its line names it, to write the registry again."
                        .to_owned(),
                );
            }
            if unowned {
                fixes.push("Fix or delete each file whose corpus root can't be told.".to_owned());
            }
            if untested {
                fixes.push(
                    "Delete each registry whose test file patterns match no file, or restore its package's tests."
                        .to_owned(),
                );
            }
            if linked {
                fixes.push(
                    "Delete each registry whose package's path goes through a symbolic link, and run the package's tests by its real path."
                        .to_owned(),
                );
            }
            if nested {
                fixes.push(
                    "Delete each registry whose package is in a repository nested in this one, and pass hypercase.Root, in the package, a corpus root in the package's repository."
                        .to_owned(),
                );
            }
            if rooted {
                fixes.push(
                    "Delete each registry whose corpus root's path goes through a symbolic link, or into a repository nested in this one, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository."
                        .to_owned(),
                );
            }
            return Err(jenny::Error::new(format!(
                "{}\nCreate writes nothing until each is fixed.{from_module}\n{}",
                lines.join("\n"),
                fixes.join(" ")
            )));
        }
        Err(registry::DeclaredFailure::Disagree(disagree)) => {
            return Err(jenny::Error::new(format!(
                "the registries of the corpus root {} disagree: {disagree}\nCreate writes nothing until each disagreement is ended, as it says.{from_module}",
                quote(c.rel())
            )));
        }
        Err(registry::DeclaredFailure::Set(registry::SetFailure::Reading(err))) => {
            return Err(jenny::Error::new(format!(
                "reading the registries of the corpus root {}: {err}.\nFix what stopped it, and create the input again.",
                quote(c.rel())
            )));
        }
    };
    if d.regs.is_empty() {
        return Err(jenny::Error::new(format!(
            "the corpus root {} has no registry: none in {}/, from the {} {workspace}, names it, so no package's tests would read the input.\nPass root.Find the path a package passes to hypercase.Root, or . for one that passes none. A new package's first update, {update_var}=1 {}, writes its registry: with no input yet, it fails for each suite the package registers, which applies to no input, and writes the registry still.",
            quote(c.rel()),
            introot::rel(workspace, &from_top(introot::REGISTRIES)),
            ROOT.rust,
            TEST_COMMAND.rust
        )));
    }
    let unchecked = d.unchecked();
    if !unchecked.is_empty() {
        let each: Vec<String> = unchecked
            .iter()
            .map(|e| format!("for the corpus root {}, {e}.\n{}", quote(c.rel()), e.fix()))
            .collect();
        return Err(jenny::Error::new(format!(
            "{}\nCreate writes nothing until each check is registered, as it says.",
            each.join("\n")
        )));
    }
    // The directories the root's registries declare.
    let declared: BTreeSet<&str> = d.corpora.iter().map(|cp| cp.dir.as_str()).collect();
    if !declared.contains(dir) {
        // Names a corpus directory as the root-package check's refusal of
        // an undeclared directory does, by its path from the workspace
        // root.
        let dir_path = |d: &str| format!("{}/", c.corpus_root().corpus(d));
        let have = if declared.is_empty() {
            "the registries declare none".to_owned()
        } else {
            let ds: Vec<String> = declared.iter().map(|d| dir_path(d)).collect();
            format!("the registries declare {}", ds.join(", "))
        };
        return Err(jenny::Error::new(format!(
            "no registry of the corpus root {} declares the directory {}, as a corpus type's directory or the corpus of a suite over the raw input, so no package's tests would read the input: {have}.{from_module}\nPass the corpus type a package of the corpus root registers.",
            quote(c.rel()),
            dir_path(dir)
        )));
    }
    Ok(())
}

/// Refuses a corpus type's directory that no corpus type can declare, as
/// registration does: one reserved for corpus checks' findings or the
/// corpus root's registries, by [`valid_corpus_dir`]. Go first
/// refuses one the naming rule rejects, which a path is: "the corpus
/// type's directory, %q, breaks the naming rule: %s.\nPass the corpus type
/// the project registers." A [`Name`](crate::archive::Name) follows the
/// rule.
fn check_dir<T: CorpusType>(typ: &Type<T>) -> Result<(), jenny::Error> {
    if !valid_corpus_dir(typ.dir.as_str()) {
        return Err(jenny::Error::new(format!(
            "the corpus type's directory, {}, is reserved for {}.\nPass the corpus type the project registers.",
            typ.dir,
            reserved_for(typ.dir.as_str())
        )));
    }
    Ok(())
}

/// Reads the archive at `path` back through its corpus type, `typ`: it
/// reads the archive as the runner does, makes the base's input view from
/// its in/ sections as the runner does, and makes the value of the type
/// from it. So what a project checks after load is what its tests see.
/// Running morphisms on the result is the project's choice.
///
/// A read error fails load, and so does an archive the runner doesn't run
/// as an archive of `typ`: one outside `testdata/<typ.dir>/`, a file name
/// that isn't `<name>.txtar` by the naming rule, and an archive with a
/// problem of form, such as an in/params/ tree or a top-level name outside
/// the closed set. Each failure names the path. Load isn't given the corpus
/// root, so it takes an archive at `testdata/<typ.dir>/<name>.txtar` under
/// any directory, whether or not a package's corpus root is that directory.
pub fn load<T: CorpusType>(typ: &Type<T>, path: &str) -> Result<T, jenny::Error> {
    check_dir(typ)?;
    let (a, abs) = read(path)?;
    let a = a.map_err(|ps| form_error(path, &ps))?;
    let parent = jenny::fs::dir(&abs);
    let dir = jenny::fs::base(&parent);
    if dir != typ.dir.as_str() {
        return Err(jenny::Error::new(format!(
            "{path} is in testdata/{dir}/, and the corpus type's directory is {}, so no run reads it as an input of that type.\nLoad it through the corpus type of its directory.",
            typ.dir
        )));
    }
    Ok(new_corpus::<T>(a.archive().view()))
}

/// Reads the archive at `path`, as the runner reads one: a file
/// `testdata/<dir>/<name>.txtar`, whose name follows the naming rule. It
/// returns the archive, checked, or its problems of form, and the path made
/// absolute, or why it can't read it. Go: read, which returns the archive
/// and its problems apart.
fn read(path: &str) -> Result<(Result<CheckedArchive, Vec<Problem>>, String), jenny::Error> {
    let abs = check_path(path)?;
    let data = osfs::read_file(path).map_err(|err| {
        jenny::Error::new(format!(
            "reading {path}: {err}.\nName an archive that exists, and that can be read."
        ))
    })?;
    Ok((archive::parse(&data).check(), abs))
}

/// Refuses a path the runner reads no input from, by the rule of an archive
/// of a corpus root, as [`walk::check_file`] judges it: a file
/// `testdata/<corpus>/<name>.txtar`, where the corpus's directory isn't
/// checks and each name follows the naming rule. It returns the path made
/// absolute, which names the directories a relative path, such as a bare
/// file name, leaves out.
fn check_path(path: &str) -> Result<String, jenny::Error> {
    if path.is_empty() {
        return Err(jenny::Error::new(
            "the archive's path is empty.\nPass the path of the input's archive.",
        ));
    }
    let abs = osfs::abs(path).map_err(|err| {
        jenny::Error::new(format!("finding {path}: {err}.\nName the input's archive."))
    })?;
    walk::check_file(path, &abs)?;
    Ok(abs)
}

fn form_error(path: &str, ps: &[Problem]) -> jenny::Error {
    jenny::Error::new(format!(
        "{path} has problems of form, so no test runs on it:\n{}\nFix the archive by hand.",
        problem_list(ps)
    ))
}

fn problem_list(ps: &[Problem]) -> String {
    ps.iter()
        .map(|p| format!("  {p}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes the input view of the archive at `path` under `dir`, which it
/// creates: each file of the view at `<dir>/<tree>/<path>`, with its bytes
/// exactly as read. The view is made as [`load`] makes it. A non-empty
/// `variant` names the hand-written variant `variant/<variant>/`, whose
/// overlay and deletions extract lays over the base, as the runner does. A
/// perturbation's variant isn't extracted: its inputs are what the perturbation
/// makes, which an update writes in a harness directory, and the archive
/// hasn't. [`read_merged`] reads the archive with them.
///
/// `dir` must not exist, and its parent must. Each of these fails before
/// `dir` is created, naming the path or the variant: what load refuses, a
/// variant the archive doesn't have, and one that defines no input. Extract
/// reads back what it wrote, and a write that fails part-way, or files that
/// read back otherwise, as on a filesystem that folds names, remove `dir`.
pub fn extract(path: &str, variant: &str, dir: &str) -> Result<(), jenny::Error> {
    let (a, _) = read(path)?;
    let a = match a {
        Ok(a) => a,
        Err(ps) => {
            if !variant.is_empty() && ps.iter().any(|p| in_variant(&p.section, variant)) {
                return Err(jenny::Error::new(format!(
                    "{path}: the variant {variant} defines no input, and the archive has problems of form:\n{}\nFix the archive by hand.",
                    problem_list(&ps)
                )));
            }
            return Err(form_error(path, &ps));
        }
    };
    let base = a.archive().base();
    let mut view = base.view();
    if !variant.is_empty() {
        let v = hand_written(path, &a, variant)?;
        view = base.variant_view(&v);
    }
    if let Err(err) = osfs::mkdir(dir, FileMode(0o755)) {
        if err.is_exist() {
            return Err(jenny::Error::new(format!(
                "{dir} exists, and Extract writes a directory of its own.\nName a directory that doesn't exist yet."
            )));
        }
        return Err(jenny::Error::new(format!(
            "creating {dir}: {err}.\nName a directory whose parent exists."
        )));
    }
    if let Err(err) = write_view(&view, dir) {
        let fix = if err.find::<ReadBack>().is_some() {
            "Extract to a filesystem that keeps each name and each byte as written."
        } else {
            "Fix what stopped the write, and extract the input again."
        };
        if let Err(rerr) = osfs::remove_all(dir) {
            return Err(jenny::Error::new(format!(
                "{err}, and removing {dir}: {rerr}.\nRemove the directory. {fix}"
            )));
        }
        return Err(jenny::Error::new(format!(
            "{err}, so {dir} is removed.\n{fix}"
        )));
    }
    Ok(())
}

/// Marks the failure of what [`extract`] wrote to read back as the
/// input's view. Go: errReadBack.
#[derive(Debug)]
struct ReadBack;

impl fmt::Display for ReadBack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("what was written doesn't read back as the input's view")
    }
}

impl std::error::Error for ReadBack {}

/// Whether a problem's section is a hand-written variant's, or the variant
/// as a whole.
fn in_variant(section: &str, variant: &str) -> bool {
    split_input(section).0 == InputId::variant(variant)
}

/// The archive's hand-written variant of the given name, or why it has
/// none. An archive has no perturbation's variant, whose inputs are what the
/// perturbation makes, in a harness directory. Go: handWritten.
fn hand_written(
    path: &str,
    a: &CheckedArchive,
    variant: &str,
) -> Result<VariantInput, jenny::Error> {
    let mut names = Vec::new();
    for v in a.variants() {
        if v.id == InputId::variant(variant) {
            return Ok(v);
        }
        names.push(v.id.name().to_owned());
    }
    let hand = InputId::variant(variant);
    if names.is_empty() {
        return Err(jenny::Error::new(format!(
            "{path} has no {}, and no hand-written variant at all.\nExtract the base, with no variant named.",
            hand.prefix()
        )));
    }
    Err(jenny::Error::new(format!(
        "{path} has no {}.\nName one of its hand-written variants: {}.",
        hand.prefix(),
        names.join(", ")
    )))
}

/// Writes a view's files under `dir`, then reads them back.
fn write_view(view: &View, dir: &str) -> Result<(), jenny::Error> {
    // Go's Paths, which can't fail for a view.
    let paths = view.paths();
    for p in &paths {
        let data = view
            .read_file(p)
            .map_err(|err| jenny::Error::new(format!("reading {p} of the input's view: {err}")))?;
        // Go's filepath.FromSlash, the identity on Unix.
        let dst = jenny::fs::join(&[dir, p.as_str()]);
        let writing = |err: jenny::Error| jenny::Error::new(format!("writing {dst}: {err}"));
        osfs::mkdir_all(&jenny::fs::dir(&dst), FileMode(0o755)).map_err(writing)?;
        osfs::write_file(&dst, &data, FileMode(0o644)).map_err(writing)?;
        let extract_file = hooks::EXTRACT_FILE.with(|h| h.borrow().clone());
        if let Some(extract_file) = extract_file {
            extract_file(&dst).map_err(writing)?;
        }
    }
    let written = osfs::dir_fs(dir);
    let got = archive::paths(&written)
        .map_err(|err| jenny::Error::new(format!("reading back {dir}: {err}")))?;
    if got != paths {
        return Err(jenny::Error::wrap(
            format!(
                "{ReadBack}: the files under {dir} are {}, and the view's are {}, as when a filesystem folds names",
                got.join(", "),
                paths.join(", ")
            ),
            jenny::Error::typed(ReadBack),
        ));
    }
    for p in &paths {
        // Go drops the error: the view read the path above.
        let want = view.read_file(p).unwrap_or_default();
        let full = jenny::fs::join(&[dir, p.as_str()]);
        let data = written
            .read_file(p)
            .map_err(|err| jenny::Error::new(format!("reading back {full}: {err}")))?;
        if data != want {
            return Err(jenny::Error::wrap(
                format!("{ReadBack}: {full} holds other bytes than the view's {p}"),
                jenny::Error::typed(ReadBack),
            ));
        }
    }
    Ok(())
}

/// Replaces named in/ sections of the archive at `path`, under the corpus
/// root `c`: the base's `in/<tree>/<path>`, or, with a non-empty `variant`,
/// those of the overlay of `variant/<variant>/`. Each section is passed by
/// its in/ name either way, and each must be in the archive already. Every
/// other byte of the archive comes back as it was, and a replaced section
/// keeps its place.
///
/// No update changes an archive's in/ sections, and rewrite_inputs is the
/// explicit way to change them. It refuses during an update, so who writes
/// a section stays readable from its name: `project` is the project's
/// declaration, and while the variable its update variable names is set,
/// rewrite_inputs fails, naming it, before it takes any lock, and writes
/// nothing. It reads no registry, so it works before a project's first
/// update.
///
/// It takes the corpus root's lock, `testdata/.hypercase.lock` under the
/// corpus root, which [`create`] takes too, re-reads the archive, replaces
/// the sections, writes the result to a temp file beside the archive,
/// renames it over the archive, and releases the lock. Each refusal writes
/// nothing: no corpus root; a section outside in/, named twice, or that an
/// archive can't hold; an archive outside `testdata/<dir>/` under the
/// corpus root, a path there with no archive to read, or an archive with a
/// problem of form, before or after the rewrite; one that isn't in txtar's
/// canonical form, since rewriting it would change other bytes; a variant
/// it lacks, a perturbation's among them, whose inputs are update-written;
/// and a section it lacks. A write that fails leaves the archive as it was.
pub fn rewrite_inputs(
    c: &Corpus,
    project: &Project,
    path: &str,
    variant: &str,
    sections: &[Section],
) -> Result<(), jenny::Error> {
    not_during_update(project, "changes an archive's inputs", "Rewrite the inputs")?;
    if *c == Corpus::default() {
        return Err(no_corpus("RewriteInputs"));
    }
    if sections.is_empty() {
        return Err(jenny::Error::new(format!(
            "there are no sections to rewrite in {path}.\nPass the in/ sections to replace."
        )));
    }
    let mut seen = HashSet::new();
    // Each section's path in the input view, by its name.
    let mut paths: BTreeMap<&str, String> = BTreeMap::new();
    for s in sections {
        let m = match parse_member(&s.name) {
            Ok(m) => m,
            Err(err) => {
                return Err(jenny::Error::new(format!(
                    "the section {} is no input's: {err}.\nPass in/ sections alone, a variant's by their in/ names too.",
                    s.name
                )));
            }
        };
        if !base_input(&m) {
            return Err(jenny::Error::new(format!(
                "the section {} isn't under in/, and RewriteInputs rewrites only an archive's inputs.\nPass in/ sections alone, a variant's by their in/ names too.",
                s.name
            )));
        }
        if !seen.insert(s.name.as_str()) {
            return Err(jenny::Error::new(format!(
                "the section {} is passed twice.\nPass each section once.",
                s.name
            )));
        }
        paths.insert(&s.name, m.path().to_owned());
        if let Err(err) = holds(&s.data) {
            return Err(jenny::Error::new(format!(
                "the section {} can't be held in an archive: {err}.\nChange its content.",
                s.name
            )));
        }
    }
    check_under(c, path)?;
    let input = if variant.is_empty() {
        InputId::BASE
    } else {
        InputId::variant(variant)
    };
    // The refusal the rewrite returns, which modify returns as it is:
    // anything else modify returns stopped the write.
    let mut refused: Option<jenny::Error> = None;
    let mut refuse = |err: jenny::Error| -> Result<Option<Archive>, jenny::Error> {
        refused = Some(err.clone());
        Err(err)
    };
    let err = archive::modify(&lock_path(c), path, |current, read| {
        let checked = match current.check() {
            Ok(checked) => checked,
            Err(ps) => return refuse(form_error(path, &ps)),
        };
        // The form judged is that of the bytes current was parsed from.
        if current.format() != read {
            return refuse(jenny::Error::new(format!(
                "{path} isn't in txtar's canonical form, so rewriting its inputs would change other bytes too.\nCorrect its form by hand, so that each section's name line reads -- <name> -- and the comment and each section end in a newline, then rewrite the inputs."
            )));
        }
        if !variant.is_empty()
            && let Err(err) = hand_written(path, &checked, variant)
        {
            return refuse(err);
        }
        let mut next = current.clone();
        for s in sections {
            let name = input.r#in(&paths[s.name.as_str()]).to_string();
            let Some(i) = next.sections.iter().position(|x| x.name == name) else {
                return refuse(jenny::Error::new(format!(
                    "{path} has no section {name}, and RewriteInputs replaces only inputs the archive has.\nName a section the archive has, or add the input by hand."
                )));
            };
            next.sections[i].data = s.data.clone();
        }
        if let Err(ps) = next.check() {
            return refuse(jenny::Error::new(format!(
                "{path} would have problems of form once rewritten, so no test would run on it:\n{}\nChange what the sections hold.",
                problem_list(&ps)
            )));
        }
        Ok(Some(next))
    });
    match err {
        Err(err) if !refused.as_ref().is_some_and(|r| err.same(r)) => {
            Err(jenny::Error::new(format!(
                "rewriting {path}: {err}.\nThe archive is as it was. Fix what stopped the write, and rewrite again."
            )))
        }
        err => err,
    }
}

/// Reads the archive at `path`, under the corpus root `c`, merged with its
/// packed files: the archive the root-package check, the corpus checks and
/// the report read. An archive's file has only what people write, and so
/// has what [`archive::parse`] makes of it: each section an update writes,
/// a hypercase's out/ and via/ files and a perturbation's variant's in/, delete
/// and declined, is a member of the archive's packed file,
/// `testdata/hypercase/<lang>/<harness>/<corpus>/<archive>.hypercase` at
/// the top of the repository, in the harness directory of the package
/// whose update writes it. read_merged puts each member back in its place,
/// from every harness directory whose package's update writes it, by the
/// registries, in every language, so that [`Archive::section`] finds a
/// hypercase's committed files and [`CheckedArchive::variants`] lists each
/// perturbation's variants, as if the archive had them. Each section's
/// bytes are the member's, exactly as the update wrote them: one may have
/// no final newline, lines shaped like txtar's markers, or bytes that
/// aren't UTF-8, which [`Archive::format`] doesn't write back as they are.
/// [`marks`] says which of the archive's hypercases its gaps mark.
///
/// `c` is as [`root::find`](crate::root::find) finds it, and `path` is an
/// archive in a corpus's directory under it,
/// `testdata/<corpus>/<name>.txtar`: one whose directory two up is `c`'s
/// `testdata/`, through symbolic links or not, or, where that directory
/// doesn't exist, whose directory three up is `c`'s directory, through
/// symbolic links or not. A path through a link to `c`'s `testdata/`, or to
/// a directory above it, names an archive in it, and read_merged reads that
/// archive as it reads it by its path under `c`, and names it the same way.
/// Where `c` has no `testdata/`, a link in `testdata/`'s place to `c`'s
/// `testdata/` dangles, and a path through it has no archive, as opening it
/// would say: read_merged names it by the path through the link, from `c`'s
/// workspace root, before it checks `c`'s repository and registries.
/// read_merged reads the registries from the top of `c`'s git repository,
/// then the archive's corpus directory, the archive and its packed files,
/// all under the corpus root's lock, `testdata/.hypercase.lock` under `c`,
/// shared, as a run takes it to read them, so that it reads the packed files
/// as one update left them; it checks `c`'s `testdata/`, and reads the
/// registries, once before it takes the lock too, so that a corpus root
/// whose `testdata/` is a symbolic link or no directory, or that the
/// registries refuse, or don't name, or whose registries don't declare the
/// corpus, gets no lock file. An update writes its package's registry
/// outside the lock, by a temp file it then renames, before it takes the
/// lock to rewrite the packed files, so a read while an update runs can fail
/// on that temp file, or on members that update is about to remove. A caller
/// that has the corpus root's lock, as the function
/// [`archive::modify`](crate::archive::modify) calls with that lock has it,
/// waits forever in read_merged, which waits for the lock to be released.
///
/// It returns no archive where a run would fail, and fails with the run's
/// message: on a registry the run refuses; on registries that disagree; on
/// a language none of whose registries records the root-package check; on
/// a symbolic link in place of `c`'s `testdata/` or of the archive's corpus
/// directory, or anywhere in that directory, the archive among them, and on
/// an entry of the directory the run refuses as no archive; on a packed
/// file that can't be read, one with git's conflict markers among them; and
/// on a symbolic link in a harness directory. It fails too where a run
/// fails in another way: on a member of a packed file no update writes, by
/// the registries, and on an archive that, merged with its packed files,
/// has problems of form, as where one member's file is another's directory.
/// And it fails on an archive outside `testdata/<dir>/` under `c`, through
/// links or not, a path with no archive to read, a corpus root no registry
/// names, a corpus no registry declares, and an archive with problems of
/// form: no update writes the files of any of them, so the archive alone
/// would pass for one with no outputs. Where `c`'s `testdata/`, or the
/// corpus's directory, is no directory, it fails with a message of its own,
/// which the run, whose message there is the error alone, doesn't give:
/// hypercase#323. Where it fails because there is no archive at `path`,
/// its error wraps the reason, and [`jenny::Error::is_not_exist`] is true
/// of it, and neither its message nor any error it wraps names a path on
/// disk.
///
/// It checks in this order, and fails on the first check that fails: `path`'s
/// name, by the rule of an archive's path; that `path` is in a corpus's
/// directory under `c`, which it doesn't check where `c`'s `testdata/` is a
/// symbolic link or no directory, since a later check refuses that `testdata/`
/// whatever `path` is, and where `path`'s directory two up doesn't exist and
/// isn't `c`'s `testdata/`, `path` has no archive, as opening it would say;
/// `c`'s git repository; `c`'s `testdata/`, which is no symbolic link, exists,
/// and is a directory; the registries, which name `c`, record the root-package
/// check, and declare the corpus; then, under the lock, the registries again;
/// the corpus's directory, which is no symbolic link, has none in it, and,
/// where it exists, is a directory of entries a run reads; and the archive,
/// which exists, then its form and its packed files. So a corpus no registry
/// declares fails as one, whatever its directory and the archive are, and a `c`
/// with no `testdata/` fails as a missing archive, whatever the registries say.
/// `hypercase sections` checks in the same order, but for whether `path` is
/// under `c`: it reads the corpus root `path` gives. A message names the
/// archive, a registry and a member by its path from `c`'s workspace root, as a
/// run's does, and a packed file that can't be read by its path from the top of
/// the repository. Go: ReadMerged, which returns the `*archive.Archive` whose
/// Variants lists the variants, and whose error wraps fs.ErrNotExist where
/// is_not_exist is true of this one's.
pub fn read_merged(c: &Corpus, path: &str) -> Result<CheckedArchive, jenny::Error> {
    if *c == Corpus::default() {
        return Err(no_corpus("ReadMerged"));
    }
    let abs = check_path(path)?;
    // Where c's testdata/ is a symbolic link, dangling or not, or is no
    // directory, read_archive refuses it, so in_corpus, whose stat follows
    // the link or fails on it, doesn't judge the path. Whatever is at path,
    // a link, an entry that isn't a regular file or nothing, is
    // read_archive's to refuse too, as is a corpus's directory that is
    // missing, a link or no directory: in_corpus looks at neither. Where
    // path's testdata/ doesn't exist, path names the archive under c where
    // the directory above that testdata/ is c's, through links or not, as
    // where c has no testdata/, which read_archive refuses as a missing
    // archive; and otherwise path has no archive, as opening it would say.
    let td = under(c, &c.corpus_root().testdata());
    if !osfs::lstat(&td).is_ok_and(|fi| !fi.is_dir()) {
        let ptd = jenny::fs::dir(&jenny::fs::dir(&abs));
        match osfs::stat(&ptd) {
            Err(err) if err.is_not_exist() => {
                let up = jenny::fs::dir(&ptd);
                if up != c.dir() && !same_file(&up, &c.dir()) {
                    return Err(subtree::missing(&introot::rel(c.workspace(), &abs), err));
                }
            }
            _ => in_corpus(c, path, &abs)?,
        }
    }
    // read_archive reads the archive of path's name in the corpus of path's
    // directory, under c, so that every message names it by its path under
    // c, as the run does, whatever links path goes through.
    let corpus_dir = jenny::fs::dir(&abs);
    let corpus = jenny::fs::base(&corpus_dir);
    let file = jenny::fs::base(&abs);
    let name = introot::archive_name(file).unwrap_or(file);
    subtree::read_archive(
        &c.dir(),
        corpus,
        name,
        &c.corpus_root().named(),
        c.workspace(),
    )
}

pub use crate::internal::hypercases::{Hypercase, Mark};

/// The hypercases the gaps of `a`, an archive [`read_merged`] reads, mark, with
/// the gap that marks each, as a run reads them: the base's gaps mark the
/// base's hypercases and, by entries that name a perturbation, its variant's, or
/// the variant itself, for an entry whose test is `*`; a hand-written
/// variant's gaps mark its own. A `variant/*` gap of the base's marks each
/// hand-written variant's hypercase of its test that the variant's own gaps
/// don't mark, and whose committed failure file is the base's hypercase's, byte
/// for byte, but for a hypercase whose committed outcome says panicked. A hypercase
/// with no committed failure file has none to match, so over an archive
/// that isn't merged, which has none, a `variant/*` gap marks nothing. The
/// root-package check, the corpus checks, the report and `hypercase strip`
/// read the marks with the same code. Go: Marks.
pub fn marks(a: &CheckedArchive) -> BTreeMap<Hypercase, Mark> {
    crate::internal::hypercases::marks(a)
}

/// Refuses an archive that isn't in a corpus directory of the corpus root
/// `c`, `testdata/<corpus>/` under it, since `c`'s lock covers no other,
/// and a path where no archive can be read.
fn check_under(c: &Corpus, path: &str) -> Result<(), jenny::Error> {
    let abs = check_path(path)?;
    in_corpus(c, path, &abs)?;
    match osfs::stat(&abs) {
        Err(err) => Err(jenny::Error::new(format!(
            "reading {path}: {err}.\nName an archive that exists, and that can be read."
        ))),
        Ok(fi) if !fi.mode().is_regular() => Err(jenny::Error::new(format!(
            "{path} isn't a file, and an archive is one.\nName the input's archive."
        ))),
        Ok(_) => Ok(()),
    }
}

/// Refuses `path`, `abs` on disk, where it isn't in a corpus directory of
/// the corpus root `c`, `testdata/<corpus>/` under it, since `c`'s lock
/// covers no other: where `c`'s `testdata/` and the directory two up from
/// `abs` aren't one directory, by stat, which follows links, so that a path
/// through a link to `c`'s `testdata/` is in it. Go: inCorpus.
fn in_corpus(c: &Corpus, path: &str, abs: &str) -> Result<(), jenny::Error> {
    if !same_file(
        &under(c, &c.corpus_root().testdata()),
        &jenny::fs::dir(&jenny::fs::dir(abs)),
    ) {
        return Err(jenny::Error::new(format!(
            "{path} isn't in a corpus's directory under {}, testdata/<dir>/, so the corpus root's lock doesn't cover it.\nPass the corpus root the archive is under.",
            c.dir()
        )));
    }
    Ok(())
}

/// Whether `a` and `b` name one file, which each can be stated.
fn same_file(a: &str, b: &str) -> bool {
    let Ok((_, fa)) = osfs::stat_id(a) else {
        return false;
    };
    osfs::stat_id(b).is_ok_and(|(_, fb)| osfs::same_file(&fa, &fb))
}

#[cfg(test)]
mod create_test;
#[cfg(test)]
mod helpers_test;
#[cfg(test)]
mod load_test;
#[cfg(test)]
mod read_test;
#[cfg(test)]
mod rewrite_test;
#[cfg(test)]
mod serialize_test;
