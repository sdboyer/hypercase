// Ported from github.com/sdboyer/hypercase/internal/report/findings.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;

use super::links::Linker;
use super::load::{Found, Revision, Snapshot, path_join};
use super::{Problem, Text};
use crate::archive::CHECKS_DIR;
use crate::internal::{bytepath, diff};

/// What changed in one corpus check's findings between the revisions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindingsChange {
    /// The directory of the package that registers the check, from the top
    /// of the repository.
    pub package: String,
    /// The check's name.
    pub check: String,
    /// The check's description, as the package's registry lists it at B,
    /// or at A where B's doesn't.
    pub description: Text,
    /// The findings only at A, in its findings file's order, each as a diff
    /// shows a line.
    pub disappeared: Vec<String>,
    /// The findings only at B, as `disappeared` holds A's.
    pub appeared: Vec<String>,
}

/// Names a corpus check: the directory of the package that registers it,
/// from the top of the repository, and its name, which is unique per
/// package. Checks order by package, then name: the fields' order, which
/// the derived Ord compares in. Go: checkKey, and checkKey.compare.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CheckKey {
    pub(super) pkg: String,
    pub(super) name: String,
}

impl Snapshot {
    /// What a command shows of a check's findings that it can't read, whose
    /// findings are `its`: no change in them, for a command that compares
    /// two revisions, and none of them, for one that compares none. Go:
    /// snapshot.noFindings.
    fn no_findings(&self, its: &str) -> String {
        if self.compares {
            return format!("no change in {its} findings");
        }
        format!("none of {its} findings")
    }

    /// Reads the findings files of each package whose registry the
    /// snapshot reads, in its `testdata/checks/`. A registry lists its
    /// package's checks, each with its description, and the report reads
    /// each listed check's findings, and lists as a problem a listed check
    /// with no findings file, one with something other than a regular file
    /// in its findings file's place, and each other file there, which is
    /// no listed check's findings. A findings file that isn't as an update
    /// writes it is a problem, and the report shows no change in its
    /// check's findings at this revision. A package's problems are listed
    /// by path. Go: snapshot.readFindings.
    pub(super) fn read_findings(
        &mut self,
        tree: &dyn Revision,
        regs: &[Found],
    ) -> Result<(), jenny::Error> {
        for f in regs {
            let pkg = bytepath::dir(&bytepath::dir(f.path.as_bytes()));
            let dir = bytepath::join(&[&pkg, b"testdata", CHECKS_DIR.as_bytes()]);
            // The registry's path is UTF-8, and so are the paths under it.
            let pkg = String::from_utf8(pkg).expect("a registry's path is UTF-8");
            let dir = String::from_utf8(dir).expect("a registry's path is UTF-8");
            let entries = match tree.read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) if err.is_not_exist() => Vec::new(),
                Err(err) => {
                    return Err(jenny::Error::wrap(
                        format!("reading {dir} at {}: {err}", self.rev.name),
                        err,
                    ));
                }
            };
            let mut problems: Vec<Problem> = Vec::new();
            let at = self.rev.name.clone();
            let mut problem = |r#where: String, msg: String| {
                problems.push(Problem {
                    at: at.clone(),
                    r#where,
                    msg,
                    ..Problem::default()
                });
            };
            let checks = f.reg.checks.as_deref().unwrap_or_default();
            let mut owns = BTreeSet::new();
            for c in checks {
                owns.insert(c.name.as_bytes());
                self.checks.insert(
                    CheckKey {
                        pkg: pkg.clone(),
                        name: c.name.clone(),
                    },
                    c.description.clone(),
                );
            }
            let mut files = BTreeSet::new(); // by check name
            let mut irregular = BTreeSet::new(); // by check name, where no regular file is in its findings file's place
            for e in &entries {
                let (name, txt) = match e.name.strip_suffix(b".txt") {
                    Some(name) => (name, true),
                    None => (e.name.as_slice(), false),
                };
                let ok = txt && e.r#type.is_regular();
                let shown = || {
                    String::from_utf8_lossy(&bytepath::join(&[dir.as_bytes(), &e.name]))
                        .into_owned()
                };
                if ok && owns.contains(name) {
                    // A listed check's name is UTF-8, as a registry's names
                    // are.
                    files
                        .insert(String::from_utf8(name.to_vec()).expect("a check's name is UTF-8"));
                } else if txt && owns.contains(name) {
                    let name = String::from_utf8_lossy(name).into_owned();
                    problem(
                        shown(),
                        format!(
                            "{} lists the corpus check {name}, and this isn't a regular file, as the findings file an update writes for it is. So the {} shows {} here.",
                            f.path,
                            self.cmd,
                            self.no_findings("its")
                        ),
                    );
                    irregular.insert(name);
                } else {
                    problem(
                        shown(),
                        format!(
                            "the file is the findings of no corpus check {} lists, so the {} leaves it out.",
                            f.path, self.cmd
                        ),
                    );
                }
            }
            for c in checks {
                if files.contains(&c.name) {
                    continue;
                }
                self.unread.insert(CheckKey {
                    pkg: pkg.clone(),
                    name: c.name.clone(),
                });
                if !irregular.contains(&c.name) {
                    problem(
                        path_join(&[&dir, &format!("{}.txt", c.name)]),
                        format!(
                            "{} lists the corpus check {}, and the package has no findings file for it, which an update writes for each check it lists. So the {} shows {} here.",
                            f.path,
                            c.name,
                            self.cmd,
                            self.no_findings("its")
                        ),
                    );
                }
            }
            for name in files {
                let p = path_join(&[&dir, &format!("{name}.txt")]);
                let k = CheckKey {
                    pkg: pkg.clone(),
                    name,
                };
                let data = tree.read_file(&p).map_err(|err| {
                    jenny::Error::wrap(format!("reading {p} at {}: {err}", self.rev.name), err)
                })?;
                match parse_findings(&data) {
                    Err(why) => {
                        self.unread.insert(k);
                        problem(
                            p,
                            format!(
                                "the findings file isn't as an update writes it: {why}. So the {} shows {} here.",
                                self.cmd,
                                self.no_findings("the check's")
                            ),
                        );
                    }
                    Ok(findings) => {
                        self.findings.insert(k, findings);
                    }
                }
            }
            problems.sort_by(|x, y| x.r#where.cmp(&y.r#where));
            self.problems.extend(problems);
        }
        Ok(())
    }
}

/// Reads a findings file as an update writes it: one finding per line,
/// none empty, sorted byte by byte, each once, every line ending with a
/// newline, and no findings as an empty file. Otherwise it says why the
/// file isn't. A finding is bytes, as the file holds it. Go:
/// parseFindings, whose `why` is the error here.
fn parse_findings(data: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let Some(text) = data.strip_suffix(b"\n") else {
        return Err("its last line has no newline".to_owned());
    };
    let findings: Vec<Vec<u8>> = text.split(|&c| c == b'\n').map(<[u8]>::to_vec).collect();
    for (i, f) in findings.iter().enumerate() {
        if f.is_empty() {
            return Err(format!("line {} is empty", i + 1));
        } else if i > 0 && *f == findings[i - 1] {
            return Err(format!("line {} repeats line {i}", i + 1));
        } else if i > 0 && *f < findings[i - 1] {
            return Err(format!("line {} sorts before line {i}", i + 1));
        }
    }
    Ok(findings)
}

/// What changed in each corpus check's findings, by package, then check:
/// the findings only at A, and only at B, as sets. A check with no findings
/// file at a revision has no findings there, except where its registry
/// lists it, or where its file isn't as an update writes it, each a
/// problem, and where the report shows no change in it. Go:
/// findingsChanges.
pub(super) fn findings_changes(a: &Snapshot, b: &Snapshot, links: &Linker) -> Vec<FindingsChange> {
    let mut keys = BTreeSet::new();
    for s in [a, b] {
        keys.extend(s.findings.keys());
        keys.extend(s.checks.keys());
    }
    let none = Vec::new();
    let mut out = Vec::new();
    for k in keys {
        if a.unread.contains(k) || b.unread.contains(k) {
            continue;
        }
        let fa = a.findings.get(k).unwrap_or(&none);
        let fb = b.findings.get(k).unwrap_or(&none);
        let disappeared = displayed(&only(fa, fb));
        let appeared = displayed(&only(fb, fa));
        if appeared.is_empty() && disappeared.is_empty() {
            continue;
        }
        let desc = b
            .checks
            .get(k)
            .or_else(|| a.checks.get(k))
            .map_or("", String::as_str);
        out.push(FindingsChange {
            package: k.pkg.clone(),
            check: k.name.clone(),
            description: links.text(desc.as_bytes()),
            disappeared,
            appeared,
        });
    }
    out
}

/// The lines of one list that the other lacks, in order. Go: only.
pub(super) fn only<T: Ord + Clone>(lines: &[T], other: &[T]) -> Vec<T> {
    let other: BTreeSet<&T> = other.iter().collect();
    lines
        .iter()
        .filter(|l| !other.contains(l))
        .cloned()
        .collect()
}

/// Lines as a diff shows them. Go: displayed.
fn displayed(lines: &[Vec<u8>]) -> Vec<String> {
    lines.iter().map(|l| diff::display_bytes(l)).collect()
}
