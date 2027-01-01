// Ported from github.com/sdboyer/hypercase/subtree.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use jenny::fs::Fs;

use crate::archive::{
    self, Archive, DECLINED, DELETE, IN, InputId, InputKind, Member, OUT, Problem, Section, VIA,
    is_temp, is_temp_of, parse_member, valid_corpus_dir, valid_name,
};
use crate::harness::NodeRun;
use crate::internal::registry::Declared;
use crate::internal::root::{self as introot, RepoDir};
use crate::internal::{osfs, registry, rootlock, subtree};
use crate::run::{ReadArchive, ReadCorpora, Runner};
use crate::stages::CorpusPlan;
use crate::suite::test_id;
use crate::toolchain::LANG;

/// Reads the members of archives' packed files in the harness directories
/// of the repository on disk, as [`subtree::read`] reads them. It reads an
/// archive's packed file in the run's own harness directory once, and
/// keeps what it read: a run reads it for the root-package check, its stale
/// step, its hypercases' inputs and its corpus checks, so without it the run
/// would read each packed file once for each. It reads an archive's packed
/// file in another package's harness directory afresh each time, as that
/// package's update may write it whenever the run lets go of the corpus
/// root's lock: what it kept would be older than that write.
/// [`HarnessFs::forget`] forgets what it kept, once the run writes in its
/// own directory.
///
/// It keeps the run's own members for the whole run, though the run lets
/// go of the lock between its reads, on the assumption that only the
/// package's own update writes the package's harness directory. A strip,
/// or a second update of the same package, run at the same time breaks
/// that assumption: what it kept is then older than the packed file, and
/// the run can leave a member missing. The next normal run reports the
/// member, and an update writes it again. Go: harnessFS.
pub(crate) struct HarnessFs {
    fsys: Box<dyn Fs + Send + Sync>,
    /// The run's own harness directory, a slash path.
    dir: String,
    /// By corpus and archive. Go: kept.
    kept: Mutex<HashMap<(String, String), Arc<KeptArchive>>>,
}

/// What reading one archive's packed file in the run's own harness
/// directory gave, once it is set: its members, or an error, which a
/// [`HarnessFs`] keeps too. Go: keptArchive.
type KeptArchive = OnceLock<Result<subtree::Files, jenny::Error>>;

impl HarnessFs {
    /// The tree `fsys`, whose harness directory `dir`, a slash path, is the
    /// run's own.
    pub(crate) fn new(fsys: Box<dyn Fs + Send + Sync>, dir: &str) -> HarnessFs {
        HarnessFs {
            fsys,
            dir: dir.to_owned(),
            kept: Mutex::new(HashMap::new()),
        }
    }

    /// The members of the archive of the given name in the corpus, in the
    /// harness directory `dir` of the language `lang`, as
    /// [`subtree::read`] reads them, each caller its own copy. Go: read.
    pub(crate) fn read(
        &self,
        dir: &str,
        lang: &str,
        corpus: &str,
        name: &str,
    ) -> Result<subtree::Files, jenny::Error> {
        if dir != self.dir {
            return subtree::read(&*self.fsys, dir, lang, corpus, name);
        }
        let ka = Arc::clone(
            self.kept
                .lock()
                .expect("what a harness reader kept")
                .entry((corpus.to_owned(), name.to_owned()))
                .or_default(),
        );
        ka.get_or_init(|| subtree::read(&*self.fsys, dir, lang, corpus, name))
            .clone()
    }

    /// Reads the packed file of each archive of `names` in the corpus, in
    /// the run's own harness directory, as [`HarnessFs::read`] does, several
    /// archives at once, and returns once it has read them all, so the
    /// reads of them that follow find them kept. Each read is a few system
    /// calls, which reads one after another would wait on in turn. Go:
    /// prefetch.
    pub(crate) fn prefetch(&self, corpus: &str, names: &[String]) {
        let workers = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(names.len());
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| {
                    while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                        // What it read is kept, error or not, for the read
                        // that follows.
                        let _ = self.read(&self.dir, LANG.rust, corpus, name);
                    }
                });
            }
        });
    }

    /// Forgets everything it kept.
    pub(crate) fn forget(&self) {
        self.kept.lock().expect("what a harness reader kept").clear();
    }
}

/// The packages that own the file morphisms and the perturbations a
/// package uses, by their directories from the top of the repository: a run
/// reads those files from their harness directories. Go: owners.
#[derive(Default)]
pub(crate) struct Owners {
    /// By morphism.
    morphisms: HashMap<String, RepoDir>,
    /// By corpus directory, then perturbation.
    perturbations: HashMap<String, HashMap<String, RepoDir>>,
}

/// What the package's update writes in its harness directory for one
/// corpus: the tests whose files it writes under `out/<test>/`, the file
/// morphisms whose products it writes under `via/<morphism>/`, the
/// perturbations the corpus's type lists, under each of which it writes its
/// tests' files, and those it owns, whose variants' inputs it writes. Go:
/// written.
#[derive(Clone)]
struct Written {
    /// The corpus's directory from the workspace root, with a final slash,
    /// as a message names it. Go: shown.
    shown: String,
    tests: HashSet<String>,
    files: HashSet<String>,
    listed: HashSet<String>,
    perturbs: HashSet<String>,
    /// The archive's hand-written variants, or none to judge none.
    variants: Option<HashSet<String>>,
}

impl Written {
    /// This, for one archive of the corpus, `a`, whose hand-written
    /// variants it judges where `form_ok` says its check passed. Go:
    /// forArchive.
    fn for_archive(&self, a: &Archive, form_ok: bool) -> Written {
        let mut w = self.clone();
        w.variants = form_ok.then(|| {
            archive::variants(a)
                .into_iter()
                .filter(|v| v.id.kind() == Some(InputKind::Variant))
                .map(|v| v.id.name().to_owned())
                .collect()
        });
        w
    }

    /// The member of an archive's packed file in the package's harness
    /// directory that is `m`, or the prefix, with a final slash, of the
    /// members' names it is one of, where no update of the package writes
    /// it any longer, and why; or none where one does. Go: stale.
    fn stale(&self, m: &Member) -> Option<(String, String)> {
        let input = m.input();
        let prefix = input.harness_prefix();
        let not_owned = || {
            format!(
                "the package doesn't own the perturbation {}, so its update writes none of its variants' inputs",
                input.name()
            )
        };
        match input.kind() {
            Some(InputKind::Variant) => {
                if let Some(vs) = &self.variants
                    && !vs.contains(input.name())
                {
                    return Some((
                        prefix,
                        format!("the archive lists no hand-written variant {}", input.name()),
                    ));
                }
            }
            Some(InputKind::Perturbation) => {
                if !self.listed.contains(input.name()) {
                    return Some((
                        prefix,
                        format!(
                            "the corpus type of {} lists no perturbation {}",
                            self.shown,
                            input.name()
                        ),
                    ));
                }
                if m.top() == IN && !self.perturbs.contains(input.name()) {
                    return Some((format!("{prefix}{IN}/"), not_owned()));
                }
                if (m.top() == DELETE || m.top() == DECLINED)
                    && !self.perturbs.contains(input.name())
                {
                    return Some((m.harness_path(), not_owned()));
                }
            }
            _ => {}
        }
        if m.top() == OUT && !self.tests.contains(m.test().name()) {
            let name = m.test().name();
            return Some((
                format!("{prefix}{OUT}/{name}/"),
                format!("the package owns no test {name} over {}", self.shown),
            ));
        }
        if m.top() == VIA && !self.files.contains(m.test().name()) {
            let name = m.test().name();
            return Some((
                format!("{prefix}{VIA}/{name}/"),
                format!(
                    "the package owns no file morphism {name} over {}",
                    self.shown
                ),
            ));
        }
        None
    }
}

/// A file or directory of the package's harness directory, or members of a
/// packed file there, that no update of the package writes any longer, and
/// why. `path` is its slash path from the harness directory, a directory's
/// with a final slash, and members' their packed file's path, a slash, and
/// the member's name or the prefix, with a final slash, of the members'
/// names; `file` is the packed file's path of members, and "" for a file or
/// directory. Go: staleEntry.
struct StaleEntry {
    path: String,
    why: String,
    file: String,
}

/// What a walk of a harness directory finds, as
/// [`Runner::stale_files`] says: the stale entries, the files the layout
/// has no place for, the members it has no place for, and the temp files
/// writes left.
#[derive(Default)]
struct Found {
    stale: Vec<StaleEntry>,
    unknown: Vec<String>,
    members: Vec<String>,
    temps: Vec<String>,
}

impl Found {
    fn extend(&mut self, f: Found) {
        self.stale.extend(f.stale);
        self.unknown.extend(f.unknown);
        self.members.extend(f.members);
        self.temps.extend(f.temps);
    }
}

/// Whether `name`, a member's name in a packed file in the package's
/// harness directory, is a perturbation's declined member, by
/// [`archive::parse_harness_path`]. Go: declined.
fn declined(name: &str) -> bool {
    archive::parse_harness_path(LANG.rust, name).is_ok_and(|m| m.top() == DECLINED)
}

/// Says what a harness directory has, in a message about a file it has no
/// place for. Go: noPlace.
const NO_PLACE: &str = "a harness directory has registry.json, checks/<check>.txt for each corpus check, and the members of each archive's hypercases in its packed file, <corpus>/<archive>.hypercase";

impl Runner {
    /// Finds, in `d`, the corpus root's registries merged, the package in
    /// this language that owns each file morphism and each perturbation
    /// the package uses. Where `d` is none, as where the registries can't be
    /// read, it finds none, and the run reads its own harness directory
    /// alone. Go: setOwners.
    pub(crate) fn set_owners(&mut self, d: Option<&registry::Declared>) {
        self.owners = Owners::default();
        let Some(d) = d else {
            return;
        };
        for l in &self.morphisms {
            if l.owned || !l.file {
                continue;
            }
            if let Some(owner) = d.test(&test_id(&l.name)).and_then(|t| t.owner.as_ref()) {
                self.owners
                    .morphisms
                    .insert(l.name.clone(), owner.dir.clone());
            }
        }
        for p in &self.plans {
            let Some(c) = d.corpus(&p.root.dir) else {
                continue;
            };
            for tr in &p.root.perturbations {
                if self.owns(tr) {
                    continue;
                }
                let id = InputId::perturbation(&tr.name, LANG.rust);
                for cp in &c.perturbations {
                    if cp.id == id {
                        self.owners
                            .perturbations
                            .entry(p.root.dir.clone())
                            .or_default()
                            .insert(tr.name.clone(), cp.owner.dir.clone());
                    }
                }
            }
        }
    }

    /// What the package's update writes for the corpus of the plan `p`. Go:
    /// writtenFor.
    fn written_for(&self, p: &CorpusPlan) -> Written {
        let mut w = Written {
            shown: format!("{}/", self.root.corpus(&p.root.dir)),
            tests: HashSet::new(),
            files: HashSet::new(),
            listed: HashSet::new(),
            perturbs: HashSet::new(),
            variants: None,
        };
        for test in &p.tests {
            w.tests.insert(test.name.clone());
            if test.morphism.as_ref().is_some_and(|l| l.file) {
                w.files.insert(test.name.clone());
            }
        }
        for tr in &p.root.perturbations {
            w.listed.insert(tr.name.clone());
            if self.owns(tr) {
                w.perturbs.insert(tr.name.clone());
            }
        }
        w
    }

    /// The tree the run reads harness directories from, which
    /// [`Runner::find_repo`] makes.
    pub(crate) fn harness_fs(&self) -> &HarnessFs {
        self.harness_fs
            .as_ref()
            .expect("a run that found its repository")
    }

    /// The archive `a`, of the given name in the corpus, merged with the
    /// files the run reads of it: those of the package's harness directory
    /// that its update still writes, and those of each file morphism and
    /// perturbation it uses, from the harness directory of the package that
    /// owns it, but for those of a hand-written variant the archive no
    /// longer lists. It returns the package's own files too, by their
    /// members' names. What else a harness directory has is the business of
    /// the stale check of the package whose directory it is. Where it reads
    /// another package's directory, it takes the corpus root's lock shared
    /// around its reads, as [`rootlock`] says. Go: readInput.
    pub(crate) fn read_input(
        &self,
        p: &CorpusPlan,
        name: &str,
        a: &Archive,
        form_ok: bool,
    ) -> Result<(Archive, BTreeMap<String, Vec<u8>>), jenny::Error> {
        let fsys = self.harness_fs();
        let corpus = &p.root.dir;
        let owners = self.owners_of(corpus);
        let _lock = if owners.is_empty() {
            None
        } else {
            Some(rootlock::shared(&self.lock_path()).map_err(|err| {
                jenny::Error::new(format!("taking the lock of {}: {err}", self.root_name()))
            })?)
        };
        let own = fsys.read(&self.harness, LANG.rust, corpus, name)?;
        let w = self.written_for(p).for_archive(a, form_ok);
        let mut own_files = BTreeMap::new();
        let mut mine = Vec::new();
        for s in own.sections {
            let m = parse_member(&s.name).expect("a member subtree::read named");
            if w.stale(&m).is_none() {
                own_files.insert(s.name.clone(), s.data.clone());
                mine.push(s);
            }
        }
        let mut files = vec![mine];
        let variants: HashSet<InputId> = archive::variants(a).into_iter().map(|v| v.id).collect();
        for o in owners {
            let f = fsys.read(&registry::dir_of(LANG.rust, &o), LANG.rust, corpus, name)?;
            let theirs: Vec<Section> = f
                .sections
                .into_iter()
                .filter(|s| {
                    let m = parse_member(&s.name).expect("a member subtree::read named");
                    let r#in = m.input();
                    if r#in.kind() == Some(InputKind::Variant) && !variants.contains(r#in) {
                        return false;
                    }
                    self.owned_by(corpus, &m, &o)
                })
                .collect();
            files.push(theirs);
        }
        let merged = subtree::merge(a, &files)?;
        Ok((merged, own_files))
    }

    /// The archive `a`, of the given name in the corpus, merged with the
    /// files of every package's harness directory that `d` declares, as
    /// [`subtree::read_declared`] reads them, under the corpus root's lock,
    /// shared, as [`rootlock`] says. Go: readMerged.
    pub(crate) fn read_merged(
        &self,
        d: &Declared,
        corpus: &str,
        name: &str,
        a: &Archive,
    ) -> Result<Archive, jenny::Error> {
        let _lock = rootlock::shared(&self.lock_path()).map_err(|err| {
            jenny::Error::new(format!("taking the lock of {}: {err}", self.root_name()))
        })?;
        subtree::read_declared_with(
            &mut |dir, lang| self.harness_fs().read(dir, lang, corpus, name),
            d,
            corpus,
            name,
            a,
        )
        .map(|(merged, _)| merged)
    }

    /// The packages whose harness directories the run reads the files of
    /// the corpus's file morphisms and perturbations from, each once, in
    /// order. Go: ownersOf.
    fn owners_of(&self, corpus: &str) -> Vec<RepoDir> {
        let mut ds: Vec<RepoDir> = Vec::new();
        let others = self.owners.morphisms.values().chain(
            self.owners
                .perturbations
                .get(corpus)
                .into_iter()
                .flat_map(|m| m.values()),
        );
        for d in others {
            if *d != self.pkg_at && !ds.contains(d) {
                ds.push(d.clone());
            }
        }
        ds.sort_by(|a, b| a.dir().cmp(b.dir()));
        ds
    }

    /// Whether the package in `o` owns what the member `m`, of the corpus,
    /// is a file of, for the run to read: a hypercase's file or a product's of a
    /// file morphism the package uses, or the inputs of the variant of a
    /// perturbation it uses. Go: ownedBy.
    fn owned_by(&self, corpus: &str, m: &Member, o: &RepoDir) -> bool {
        match m.top() {
            OUT | VIA => self.owners.morphisms.get(m.test().name()) == Some(o),
            IN | DELETE | DECLINED => {
                let input = m.input();
                input.kind() == Some(InputKind::Perturbation)
                    && self
                        .owners
                        .perturbations
                        .get(corpus)
                        .and_then(|ps| ps.get(input.name()))
                        == Some(o)
            }
            _ => false,
        }
    }

    /// Finds what the package's harness directory has that no update of
    /// the package writes any longer, from what the package registers and
    /// the archives `read` lists, which no filter of the harness changes: a
    /// corpus the package reads no longer, as it registers no type of it or
    /// none of its tests, hypotheses and perturbations reads it, a packed
    /// file whose archive is gone, or that has no members, the members of a
    /// hand-written variant the archive no longer lists, and of a test, file
    /// morphism or perturbation the package no longer registers or owns,
    /// and a corpus check it no longer registers. An update deletes each
    /// such stale entry, and a normal run fails on each, naming the update.
    /// Both fail on a file or a member the layout has no place for, and on a
    /// perturbation's declined member that isn't UTF-8, which only a person
    /// deletes, as hypercase strip does, and on a temp file a write left. A
    /// directory or packed file it can't read fails the run too, and it goes
    /// on with the rest, so an update still deletes what else is stale.
    ///
    /// It runs before any hypercase does, so no write of the update is in flight
    /// in the harness directory while it deletes. Go: staleFiles.
    pub(crate) fn stale_files(&self, t: &mut NodeRun<'_>, read: &ReadCorpora) {
        let dir = jenny::fs::join(&[self.top.as_str(), &self.harness]);
        let entries = match osfs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.is_not_exist() => return,
            Err(err) => {
                t.error(format_args!(
                    "reading {}: {}",
                    self.in_top(&self.harness),
                    err
                ));
                return;
            }
        };
        let mut found = Found::default();
        for e in entries {
            let name = e.name();
            if name == introot::REGISTRY_FILE || is_temp_of(name, introot::REGISTRY_FILE) {
                // The registry's check judges it.
            } else if is_temp(name) {
                found.temps.push(name.to_owned());
            } else if name == subtree::CHECKS_DIR && e.is_dir() {
                match self.stale_findings(&dir) {
                    Ok(f) => found.extend(f),
                    Err(err) => t.error(format_args!(
                        "reading {}: {}",
                        self.in_top(&jenny::fs::join(&[self.harness.as_str(), name])),
                        err
                    )),
                }
            } else if !e.is_dir() || !valid_corpus_dir(name) {
                found.unknown.push(name.to_owned());
            } else if let Some(archives) = read.get(name) {
                let p = self
                    .plans
                    .iter()
                    .find(|p| p.root.dir == name)
                    .expect("the plan of a corpus read");
                let (f, errs) = self.stale_archives(&dir, p, archives);
                for err in errs {
                    t.error(format_args!(
                        "reading {}: {}",
                        self.in_top(&jenny::fs::join(&[self.harness.as_str(), name])),
                        err
                    ));
                }
                found.extend(f);
            } else if self.plans.iter().any(|p| p.root.dir == name) {
                found.stale.push(StaleEntry {
                    path: format!("{name}/"),
                    why: format!(
                        "none of the package's tests and hypotheses, and none of the perturbations it owns, reads {}/",
                        self.root.corpus(name)
                    ),
                    file: String::new(),
                });
            } else {
                found.stale.push(StaleEntry {
                    path: format!("{name}/"),
                    why: format!(
                        "the package registers no corpus type of {}/",
                        self.root.corpus(name)
                    ),
                    file: String::new(),
                });
            }
        }
        let shown = |p: &str| {
            let mut s = self.in_top(&jenny::fs::join(&[self.harness.as_str(), p]));
            if p.ends_with('/') {
                s.push('/');
            }
            s
        };
        for p in &found.temps {
            t.error(format_args!(
                "{} is a temp file left by a write that was cut short.\nDelete it.",
                shown(p)
            ));
        }
        for p in &found.unknown {
            t.error(format_args!(
                "{} is a file a harness directory has no place for: {NO_PLACE}.\nDelete it, or run hypercase strip, which removes it.",
                shown(p)
            ));
        }
        for p in &found.members {
            // subtree::read places every declined member but one that isn't
            // UTF-8.
            if subtree::split_member(p).is_some_and(|(_, name)| declined(name)) {
                t.error(format_args!(
                    "{} is a perturbation's declined member, and its bytes aren't UTF-8: a declined member says, in text, why the perturbation declines the base.\nDelete it, or run hypercase strip, which removes it.",
                    shown(p)
                ));
                continue;
            }
            t.error(format_args!(
                "{} is a member a packed file has no place for: {}.\nDelete it, or run hypercase strip, which removes it.",
                shown(p),
                archive::NO_PLACE
            ));
        }
        if !self.update {
            for e in &found.stale {
                t.error(format_args!(
                    "{} is left by an update, and no update of the package writes it any longer: {}.\nRun {} to delete it.",
                    shown(&e.path),
                    e.why,
                    self.update_cmd()
                ));
            }
            return;
        }
        if found.stale.is_empty() {
            return;
        }
        'delete: {
            // The lock is in the corpus root's testdata/. Where that is
            // missing, the root has no archive whose files anyone reads, and
            // the deletions take no lock.
            let lock = self.lock_path();
            let _lock = match osfs::stat(&jenny::fs::dir(&lock)) {
                Err(err) if err.is_not_exist() => None,
                _ => match rootlock::exclusive(&lock) {
                    Ok(l) => Some(l),
                    Err(err) => {
                        t.error(format_args!(
                            "taking the lock of {} to delete what no update writes: {}",
                            self.root_name(),
                            err
                        ));
                        break 'delete;
                    }
                },
            };
            let mut emptied = BTreeSet::new();
            // By packed file: the members, and the prefixes of members'
            // names, to delete.
            let mut gone: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
            for e in &found.stale {
                if !e.file.is_empty() {
                    gone.entry(e.file.as_str()).or_default().push(
                        e.path
                            .strip_prefix(&format!("{}/", e.file))
                            .unwrap_or(&e.path),
                    );
                    continue;
                }
                if let Err(err) = osfs::remove_all(&jenny::fs::join(&[dir.as_str(), &e.path])) {
                    t.error(format_args!("deleting {}: {}", shown(&e.path), err));
                    break 'delete;
                }
                let mut d = jenny::fs::dir(e.path.trim_end_matches('/'));
                while d != "." {
                    emptied.insert(d.clone());
                    d = jenny::fs::dir(&d);
                }
            }
            for (file, names) in &gone {
                let deleted = |name: &str| {
                    names
                        .iter()
                        .any(|g| name == *g || g.ends_with('/') && name.starts_with(g))
                };
                if let Err(err) = subtree::rewrite(&jenny::fs::join(&[dir.as_str(), file]), |m| {
                    m.retain(|name, _| !deleted(name));
                }) {
                    t.error(format_args!(
                        "deleting the members of {} that no update writes: {}",
                        shown(file),
                        err
                    ));
                    break 'delete;
                }
            }
            if let Err(err) = subtree::prune(&dir, &emptied) {
                t.error(format_args!(
                    "deleting the directories it emptied in {}: {}",
                    self.in_top(&self.harness),
                    err
                ));
            }
        }
        self.harness_fs().forget();
    }

    /// Finds the stale entries, the files the layout has no place for, the
    /// members it has no place for and the temp files under the directory
    /// of one corpus, that of the plan `p`, in the harness directory `dir`,
    /// on disk, as [`Runner::stale_files`] says, where `read` are the
    /// corpus's archives, and the errors of reading the directory, or of
    /// each packed file it couldn't read, whose entries it passes over. Go:
    /// staleArchives.
    fn stale_archives(
        &self,
        dir: &str,
        p: &CorpusPlan,
        read: &[ReadArchive],
    ) -> (Found, Vec<jenny::Error>) {
        let corpus = &p.root.dir;
        let entries = match osfs::read_dir(&jenny::fs::join(&[dir, corpus])) {
            Ok(entries) => entries,
            Err(err) => return (Found::default(), vec![err]),
        };
        let mut errs = Vec::new();
        let listed: HashMap<&str, &ReadArchive> =
            read.iter().map(|ra| (ra.name.as_str(), ra)).collect();
        let names: Vec<String> = entries
            .iter()
            .filter(|e| e.type_bits().is_regular())
            .filter_map(|e| subtree::archive_of(e.name()))
            .filter(|name| listed.get(name).is_some_and(|ra| ra.a.is_some()))
            .map(str::to_owned)
            .collect();
        self.harness_fs().prefetch(corpus, &names);
        let w = self.written_for(p);
        let mut found = Found::default();
        for e in entries {
            let rel = format!("{corpus}/{}", e.name());
            if is_temp(e.name()) {
                found.temps.push(rel);
                continue;
            }
            let Some(name) = subtree::archive_of(e.name()).filter(|_| e.type_bits().is_regular())
            else {
                found.unknown.push(rel);
                continue;
            };
            let Some(ra) = listed.get(name) else {
                found.stale.push(StaleEntry {
                    path: rel,
                    why: format!("{} is gone", self.root.archive(corpus, name)),
                    file: String::new(),
                });
                continue;
            };
            let Some(a) = &ra.a else {
                continue;
            };
            let f = match self.harness_fs().read(&self.harness, LANG.rust, corpus, name) {
                Ok(f) => f,
                Err(err) => {
                    errs.push(err);
                    continue;
                }
            };
            if f.sections.is_empty() && f.unknown.is_empty() {
                found.stale.push(StaleEntry {
                    path: rel,
                    why: "it has no members".to_owned(),
                    file: String::new(),
                });
                continue;
            }
            found
                .members
                .extend(f.unknown.iter().map(|u| format!("{rel}/{u}")));
            let wa = w.for_archive(a, ra.form_ok);
            let mut seen = HashSet::new();
            for s in &f.sections {
                let m = parse_member(&s.name).expect("a member subtree::read named");
                let Some((entry, why)) = wa.stale(&m) else {
                    continue;
                };
                if !seen.insert(entry.clone()) {
                    continue;
                }
                found.stale.push(StaleEntry {
                    path: format!("{rel}/{entry}"),
                    why,
                    file: rel.clone(),
                });
            }
        }
        (found, errs)
    }

    /// Finds the stale entries, the files the layout has no place for and
    /// the temp files under the harness directory `dir`'s checks/, on disk:
    /// the findings of a corpus check the package no longer registers are
    /// stale. Go: staleFindings.
    fn stale_findings(&self, dir: &str) -> Result<Found, jenny::Error> {
        let entries = osfs::read_dir(&jenny::fs::join(&[dir, subtree::CHECKS_DIR]))?;
        let mut found = Found::default();
        for e in entries {
            let rel = format!("{}/{}", subtree::CHECKS_DIR, e.name());
            let name = e.name().strip_suffix(".txt");
            if is_temp(e.name()) {
                found.temps.push(rel);
            } else if !e.type_bits().is_regular() || !name.is_some_and(valid_name) {
                found.unknown.push(rel);
            } else if let Some(name) = name
                && !self.checks.iter().any(|c| c.name.as_str() == name)
            {
                found.stale.push(StaleEntry {
                    path: rel,
                    why: format!(
                        "the package registers no corpus check, hypothesis or cross-check {name}"
                    ),
                    file: String::new(),
                });
            }
        }
        Ok(found)
    }
}

/// A section of a merged input, in a message: one an update writes by its
/// member's name in the archive's packed file in a harness directory, and
/// any other by its name. Go: shown.
pub(crate) fn shown(name: &str) -> String {
    match parse_member(name) {
        Ok(m) if !m.hand_written() => m.harness_path(),
        _ => name.to_owned(),
    }
}

/// A problem of form of a merged input, in a message, its section shown as
/// [`shown`] names it. Go: shownProblem.
pub(crate) fn shown_problem(p: &Problem) -> String {
    let mut p = p.clone();
    p.section = shown(&p.section);
    p.to_string()
}

/// Problems of form of a merged input, one a line, each indented, as
/// [`shown_problem`] shows it. Go: shownProblems.
pub(crate) fn shown_problems(ps: &[Problem]) -> String {
    ps.iter()
        .map(|p| format!("  {}", shown_problem(p)))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod harnessfs_test;
