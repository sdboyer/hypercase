// Ported from github.com/sdboyer/hypercase/snapshot/snapshot.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

use jenny::fs::{FileMode, Fs, valid_path};
use jenny::quote::quote;

use crate::archive::{
    self, Archive, CheckedArchive, DECLINED, IN, InputId, InputKind, Member, NAME_RULE,
    PARAMS_TREE, Problem, Section, TreeError, VariantInput, View, holds, holds_name, parse_member,
    placed, split_input, valid_corpus_dir, valid_name,
};
use crate::decl::{CorpusType, Project, Type, new_corpus};
use crate::internal::{hooks, osfs, registry, root as introot, walk};
use crate::root::Corpus;
use crate::toolchain::{ROOT, TEST_COMMAND, TEST_FILE};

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
/// missing. A registry under the workspace root, in a package with tests,
/// records `c` as its package's corpus root and declares `typ.dir`, as a
/// corpus type's directory or the corpus of a suite over the raw input, so
/// that package's tests read the archive: the path a package passes to
/// [`root`](crate::root()) and the one a command passes to `root::find` are
/// written apart, and create checks one against the other. Of `typ`, it
/// checks the directory alone, not the Rust type: the package's tests read
/// its input as the corpus type they register with that directory. Every
/// update writes the package's registry, so create works once the
/// package's first update has run. With no archive yet, that update fails
/// for each suite the package registers, since the suite applies to no
/// input, and writes the registry still. Create reads every registry under
/// the workspace root, and each must be valid JSON. Of another corpus
/// root's registry it uses only the head's fields, which name the corpus
/// root; each registry of `c` it parses whole, in a package with tests or
/// not. While one of those reads fails, create writes nothing. `project` is
/// the project's declaration, as the project registers it: no update
/// creates an archive, so while the variable its update variable names is
/// set, create fails, naming it, and writes nothing.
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
/// [`rewrite_inputs`] and every update take too. Under the lock, an archive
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
    recorded(c, typ.dir.as_str(), project.update_var.as_str())?;
    let dir = c.dir();
    match osfs::stat(&dir) {
        Err(err) if err.is_not_exist() => {
            return Err(jenny::Error::new(format!(
                "the corpus root {dir} doesn't exist, and a registry records it, so its package's tests read inputs under it.\nMake the directory, and create the input again."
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
            "the sections for the input {name} have problems of form, so none of its cases would run:\n{}\nFix the sections.",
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

/// The path of the lock of the corpus root `c`, which [`create`],
/// [`rewrite_inputs`] and every update take.
fn lock_path(c: &Corpus) -> String {
    under(c, &c.corpus_root().lock())
}

/// `rel`, a slash path from `c`'s workspace root, on disk.
fn under(c: &Corpus, rel: &str) -> String {
    // Go's filepath.FromSlash, the identity on Unix.
    jenny::fs::join(&[c.workspace(), rel])
}

/// Refuses a corpus root that no registry under its workspace root, in a
/// package with tests, records as its package's corpus root, and a corpus
/// directory, `dir`, that none of those registries declares, as a corpus
/// type's directory or the corpus of a suite over the raw input, by
/// [`Registry::declarations`](registry::Registry::declarations). A registry
/// in a package with no tests records what no test runs, so it counts for
/// neither. Those are the kinds of declaration the root-package check
/// counts, by the same rule, and create is the stricter: the check counts
/// what every registry of the corpus root declares, those in packages with
/// no tests included, and create counts only what those in packages with
/// tests declare. Each refusal names what the registries do record, or
/// declare, and the registries in packages with no tests that alone record
/// the root, or declare `dir`. It names each registry and each directory
/// by its path from the workspace root, and says the paths are from there:
/// the root-package check names a registry so, and a directory so in its
/// refusal of an undeclared directory.
///
/// It reads every registry under the workspace root, each of which must be
/// valid JSON: of another corpus root's, only the head's fields, which name
/// the registry's corpus root, and each registry of `c` whole, whether its
/// package has tests or not. One it can't read fails create before it
/// writes anything.
fn recorded(c: &Corpus, dir: &str, update_var: &str) -> Result<(), jenny::Error> {
    let workspace = c.workspace();
    let (found, err) = registry::find(workspace);
    if let Some(err) = err {
        return Err(jenny::Error::new(format!(
            "finding the registries under the {} {workspace}: {err}.\nFix what stopped the walk, and create the input again.",
            ROOT.rust
        )));
    }
    // Names a registry by its slash path from the workspace root. Find
    // joins each registry's path under the workspace root, so Rel can't
    // fail. Go's filepath.ToSlash is the identity on Unix.
    let rel = |p: &str| osfs::rel(workspace, p).unwrap_or_default();
    // Says the paths a refusal names are from the workspace root.
    let from_module = format!(" Each path is from the {}, {workspace}.", ROOT.rust);
    let unreadable = |reg: &str, tested: bool, err: &jenny::Error| {
        let fix = if tested {
            format!(
                "Run the update, {update_var}=1 {}, to write it again.",
                TEST_COMMAND.rust
            )
        } else {
            format!(
                "Its package holds no {}: delete it, or restore the package's tests and run the update, {update_var}=1 {}, to write it again.",
                TEST_FILE.rust, TEST_COMMAND.rust
            )
        };
        jenny::Error::new(format!(
            "{reg} can't be read: {err}, and Create writes nothing while a registry under the {} can't be read.{from_module}\n{fix}",
            ROOT.rust
        ))
    };
    // The corpus roots tested packages' registries record.
    let mut roots = BTreeSet::new();
    // The directories the root's tested registries declare.
    let mut declared = BTreeSet::new();
    // The root's registries in packages with no tests.
    let mut stale = Vec::new();
    // Each directory, with those of stale that declare it.
    let mut stale_dirs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // Each registry is read by its path from the workspace root, so a
    // read's error names it as the refusal does.
    let module = osfs::dir_fs(workspace);
    for f in &found {
        let reg = rel(&f.path);
        let data = module.read_file(&reg).map_err(|err| {
            jenny::Error::new(format!(
                "reading {reg}: {err}.{from_module}\nFix what stopped the read, and create the input again."
            ))
        })?;
        let tested = registry::has_test_file(&f.pkg);
        let h = registry::peek(&data).map_err(|err| unreadable(&reg, tested, &err))?;
        if tested {
            roots.insert(h.corpus_root.as_str().to_owned());
        }
        if h.corpus_root != *c.corpus_root() {
            continue;
        }
        let g = registry::parse(&data).map_err(|err| unreadable(&reg, tested, &err))?;
        // A set: two suites over the raw input may share a corpus.
        let dirs: BTreeSet<String> = g.declarations().into_iter().map(|d| d.dir).collect();
        if !tested {
            stale.push(reg.clone());
        }
        for d in dirs {
            if tested {
                declared.insert(d);
            } else {
                stale_dirs.entry(d).or_default().push(reg.clone());
            }
        }
    }
    // Names a corpus directory as the root-package check's refusal of an
    // undeclared directory does, by its path from the workspace root.
    let dir_path = |d: &str| format!("{}/", c.corpus_root().corpus(d));
    let mut tested_declare = "the registries in packages with tests declare none".to_owned();
    if !declared.is_empty() {
        let ds: Vec<String> = declared.iter().map(|d| dir_path(d)).collect();
        tested_declare = format!(
            "the registries in packages with tests declare {}",
            ds.join(", ")
        );
    }
    let stale_here = stale_dirs.get(dir).map_or(&[][..], Vec::as_slice);
    if !roots.contains(c.rel()) && !stale.is_empty() {
        let (who, restore) = stale_only(&stale);
        return Err(jenny::Error::new(format!(
            "the corpus root {} is recorded only by {who}, so no test reads inputs under it.{from_module}\n{restore}, or pass root.Find the corpus root of a package that has them.",
            quote(c.rel())
        )));
    }
    if !roots.contains(c.rel()) {
        let have = if roots.is_empty() {
            "no registry of a package with tests is under it".to_owned()
        } else {
            format!("its registries record {}", quoted_list(&roots))
        };
        return Err(jenny::Error::new(format!(
            "no registry under the {} {workspace} records the corpus root {}, so no package's tests would read the input: {have}.\nPass root.Find the path a package passes to hypercase.Root, or . for one that passes none. A new package's first update, {update_var}=1 {}, writes its registry: with no input yet, it fails for each suite the package registers, which applies to no input, and writes the registry still.",
            ROOT.rust,
            quote(c.rel()),
            TEST_COMMAND.rust
        )));
    }
    if !declared.contains(dir) && !stale_here.is_empty() {
        let (who, restore) = stale_only(stale_here);
        return Err(jenny::Error::new(format!(
            "the directory {}, of the corpus root {}, is declared only by {who}, so no test would read the input: {tested_declare}.{from_module}\n{restore}, or pass the corpus type a package with tests registers.",
            dir_path(dir),
            quote(c.rel())
        )));
    }
    if !declared.contains(dir) {
        return Err(jenny::Error::new(format!(
            "no registry of the corpus root {} declares the directory {}, as a corpus type's directory or the corpus of a suite over the raw input, so no package's tests would read the input: {tested_declare}.{from_module}\nPass the corpus type a package of the corpus root registers.",
            quote(c.rel()),
            dir_path(dir)
        )));
    }
    Ok(())
}

/// Names the registries in packages with no tests that alone record a
/// corpus root, or declare a directory, and says what restoring their
/// tests takes: one registry's package's, or, of several packages, one's,
/// with the others' registries restored or deleted. Go: staleOnly,
/// returning `(who, restore string)`.
fn stale_only(paths: &[String]) -> (String, &'static str) {
    if paths.len() == 1 {
        return (
            format!(
                "a registry in a package with no {}, {}",
                TEST_FILE.rust, paths[0]
            ),
            "Restore the package's tests",
        );
    }
    (
        format!(
            "registries in packages with no {}, {}",
            TEST_FILE.rust,
            paths.join(", ")
        ),
        "Restore the tests of one of those packages and restore or delete the others' registries",
    )
}

/// A set's members, sorted and quoted.
fn quoted_list(set: &BTreeSet<String>) -> String {
    set.iter().map(|s| quote(s)).collect::<Vec<_>>().join(", ")
}

/// Refuses a corpus type's directory that no corpus type can declare, as
/// registration does: the directory of corpus checks' findings. Go first
/// refuses one the naming rule rejects, which a path is: "the corpus
/// type's directory, %q, breaks the naming rule: %s.\nPass the corpus type
/// the project registers." A [`Name`](crate::archive::Name) follows the
/// rule.
fn check_dir<T: CorpusType>(typ: &Type<T>) -> Result<(), jenny::Error> {
    if !valid_corpus_dir(typ.dir.as_str()) {
        return Err(jenny::Error::new(format!(
            "the corpus type's directory, {}, is reserved for the findings of corpus checks.\nPass the corpus type the project registers.",
            typ.dir
        )));
    }
    Ok(())
}

/// Reads the archive at `path` back through its corpus type, `typ`: it
/// reads the archive as the runner does, makes the base's input view from
/// its in/ sections as the runner does, and makes the value of the type
/// from it. So what a project checks after load is what its tests see.
/// Running converters on the result is the project's choice.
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
/// of a corpus root, [`walk::archive_path`]: a file
/// `testdata/<corpus>/<name>.txtar`, where the corpus's directory isn't
/// testdata/checks/ and each name follows the naming rule. It isn't given
/// the corpus root, so it judges the path's last three elements when the
/// first of them is testdata, as an input's are, corpus testdata/'s among
/// them, and otherwise the path from its nearest directory named testdata,
/// whose refusal says where the archive is. It returns the path made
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
    // Go's filepath.ToSlash, the identity on Unix.
    let slashed = &abs;
    let parts: Vec<&str> = slashed.split('/').collect();
    let n = parts.len();
    let mut rel = parts[n - 1].to_owned();
    if n >= 3 && introot::is_testdata(parts[n - 3]) {
        rel = parts[n - 3..].join("/");
    } else if let Some(i) = parts.iter().rposition(|&p| introot::is_testdata(p)) {
        rel = parts[i..].join("/");
    }
    if let Some(e) = walk::archive_path(&rel) {
        return Err(jenny::Error::new(format!(
            "{path}: {}, so no run reads it as an input.\n{}.",
            e.reason, e.fix
        )));
    }
    Ok(abs)
}

fn form_error(path: &str, ps: &[Problem]) -> jenny::Error {
    jenny::Error::new(format!(
        "{path} has problems of form, so none of its cases run:\n{}\nFix the archive by hand.",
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
/// makes, which an update writes.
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
/// none. Go: handWritten.
fn hand_written(
    path: &str,
    a: &CheckedArchive,
    variant: &str,
) -> Result<VariantInput, jenny::Error> {
    let mut names = Vec::new();
    let (mut perturbation, mut inputs) = (false, false);
    for v in a.variants() {
        if v.id == InputId::variant(variant) {
            return Ok(v);
        } else if v.id.kind() == Some(InputKind::Variant) {
            names.push(v.id.name().to_owned());
        } else if v.id.name() == variant {
            (perturbation, inputs) = (true, v.inputs);
        }
    }
    let (hand, made) = (InputId::variant(variant), InputId::perturbation(variant));
    let declined_at = made.section(DECLINED).to_string();
    let declined = a.archive().section(&declined_at).is_some();
    if perturbation && declined && !inputs {
        return Err(jenny::Error::new(format!(
            "{path} has no {}, and {declined_at} records that the perturbation declines the base, so the archive holds no variant of it.\nName the base, with no variant, or a hand-written variant.",
            hand.prefix()
        )));
    }
    if perturbation {
        return Err(jenny::Error::new(format!(
            "{path} has no {}, only {}, and a perturbation's variant isn't extracted: its inputs are what the perturbation makes, which an update writes.\nExtract the base, or name a hand-written variant.",
            hand.prefix(),
            made.prefix()
        )));
    }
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
/// It writes as an update does: it takes the corpus root's lock,
/// `testdata/.hypercase.lock` under the corpus root, re-reads the archive,
/// replaces the sections, writes the result to a temp file beside the
/// archive, renames it over the archive, and releases the lock. Each
/// refusal writes nothing: no corpus root; a section outside in/, named
/// twice, or that an archive can't hold; an archive outside
/// `testdata/<dir>/` under the corpus root, a path there with no archive to
/// read, or an archive with a problem of form, before or after the
/// rewrite; one that isn't in the form an update writes, since rewriting it
/// would change other bytes; a variant it lacks, and a perturbation's variant,
/// whose inputs are update-written; and a section it lacks. A write that
/// fails leaves the archive as it was.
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
        if !placed(read) {
            return refuse(jenny::Error::new(format!(
                "{path} isn't in the form an update writes, so rewriting its inputs would change other bytes too.\nRun the update, {}=1 {}, then rewrite the inputs.",
                project.update_var.as_str(),
                TEST_COMMAND.rust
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
                "{path} would have problems of form once rewritten, so none of its cases would run:\n{}\nChange what the sections hold.",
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

/// Refuses an archive that isn't in a corpus directory of the corpus root
/// `c`, `testdata/<corpus>/` under it, since `c`'s lock covers no other,
/// and a path where no archive can be read.
fn check_under(c: &Corpus, path: &str) -> Result<(), jenny::Error> {
    let abs = check_path(path)?;
    if !same_file(
        &under(c, &c.corpus_root().testdata()),
        &jenny::fs::dir(&jenny::fs::dir(&abs)),
    ) {
        return Err(jenny::Error::new(format!(
            "{path} isn't in a corpus's directory under {}, testdata/<dir>/, so the corpus root's lock doesn't cover it.\nPass the corpus root the archive is under.",
            c.dir()
        )));
    }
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
mod rewrite_test;
#[cfg(test)]
mod serialize_test;
