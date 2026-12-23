// Ported from github.com/sdboyer/hypercase/regfile.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::FileMode;

use crate::archive;
use crate::decl::{Flaw, Output};
use crate::harness::NodeRun;
use crate::inputs::{Statement, stated};
use crate::internal::{diff, osfs, registry};
use crate::perturbations::trim_newline;
use crate::run::Runner;
use crate::suite::Ty;
use crate::toolchain::LANG;

impl Runner {
    /// What the package registered, as its registry records it. Go:
    /// ownRegistry.
    pub(crate) fn own_registry(&self) -> registry::Registry {
        let mut g = registry::Registry {
            lang: LANG.rust.to_owned(),
            harness: self.pkg.clone(),
            test_files: self.test_files.clone(),
            update_var: self.update_var.clone(),
            corpus_root: self.root.clone(),
            root_package: self.root_package,
            codes: self.hooks.codes.is_some(),
            positions: self.hooks.positions.is_some(),
            ..registry::Registry::default()
        };
        for l in &self.issue_links {
            g.issue_links.push(registry::IssueLink {
                pattern: l.pattern().to_owned(),
                url: l.url().to_owned(),
            });
        }
        for p in &self.flaws {
            g.flaws.push(registry::Flaw {
                name: p.name.as_str().to_owned(),
                description: p.description.clone(),
            });
        }
        for p in &self.properties {
            g.properties.push(registry::Property {
                name: p.name.as_str().to_owned(),
                description: p.description.clone(),
            });
        }
        for ct in &self.types {
            let mut rt = registry::Type {
                dir: ct.dir.clone(),
                description: ct.description.clone(),
                go_type: go_type_name(ct.go_type),
                perturbations: Vec::new(),
            };
            for tr in &ct.perturbations {
                rt.perturbations.push(registry::Perturbation {
                    name: tr.name.clone(),
                    description: tr.description.clone(),
                    gives: flaw_names(&tr.gives),
                    keeps: flaw_names(&tr.keeps),
                    probe: tr.probe.is_some(),
                    owned: self.owns(tr),
                });
            }
            g.types.push(rt);
        }
        for l in &self.converters {
            g.converters.push(registry::Converter {
                name: l.name.clone(),
                description: l.description.clone(),
                input: go_type_name(l.input),
                product: go_type_name(l.output),
                owned: l.owned,
                file: l.file,
                corpora: self.corpora.get(&l.name).cloned().unwrap_or_default(),
                paths: self.paths.get(&l.name).cloned().unwrap_or_default(),
                outputs: registry_outputs(&l.outputs),
                product_files: registry_outputs(&l.product),
            });
        }
        for c in &self.tests {
            if c.converter.is_some() {
                continue;
            }
            let mut consumes = go_type_name(c.consumes);
            if !c.corpus.is_empty() {
                consumes = registry::RAW_INPUT.to_owned();
            }
            g.suites.push(registry::Suite {
                name: c.name.clone(),
                description: c.description.clone(),
                consumes,
                corpora: self.corpora.get(&c.name).cloned().unwrap_or_default(),
                paths: self.paths.get(&c.name).cloned().unwrap_or_default(),
                probe: Some(c.probe.is_some()),
                outputs: registry_outputs(&c.outputs),
                classifier: c.classifier.as_ref().map(|cl| registry::Classifier {
                    name: cl.name.clone(),
                    description: cl.description.clone(),
                }),
            });
        }
        let checks: Vec<registry::Check> = self
            .checks
            .iter()
            .map(|c| registry::Check {
                name: c.name.as_str().to_owned(),
                description: c.description.clone(),
                hypothesis: c.hypothesis().map(|h| h.entry(self)),
                cross_check: c.cross_check().map(|cl| registry::CrossCheck {
                    tests: cl.tests.clone(),
                    files: cl.files.clone(),
                }),
            })
            .collect();
        // Go: a nil slice when the package registers none.
        g.checks = (!checks.is_empty()).then_some(checks);
        g
    }
}

/// A test's output declarations, as its registry records them. Go:
/// registryOutputs.
fn registry_outputs(os: &[Output]) -> Vec<registry::Output> {
    os.iter()
        .map(|o| registry::Output {
            pattern: o.pattern.clone(),
            description: o.description.clone(),
            inputs: recorded_inputs(stated(o.inputs.as_ref())).to_owned(),
        })
        .collect()
}

/// What a registry records of each statement an Inputs makes. Go:
/// recordedInputs, whose statesOther, which registration refuses, has no
/// counterpart.
fn recorded_inputs(s: Statement) -> &'static str {
    match s {
        Statement::None => registry::INPUTS_NONE,
        Statement::Func => registry::INPUTS_FUNC,
        Statement::All => registry::INPUTS_ALL,
        Statement::Positions => registry::INPUTS_POSITIONS,
    }
}

/// The names of flaws, in order. Go: flawNames.
pub(crate) fn flaw_names(ps: &[Flaw]) -> Vec<String> {
    ps.iter().map(|p| p.name.as_str().to_owned()).collect()
}

/// A type's name in a registry: [`std::any::type_name`]'s, which names
/// the type by its crate's path and its name, so two crates' types of one
/// name differ. Go: goTypeName, which names a Go type by its package's
/// import path and its name.
fn go_type_name(t: Ty) -> String {
    t.name.to_owned()
}

impl Runner {
    /// Whether the package's registry, testdata/hypercase.json, is another
    /// language's hypercase's, or may be, and fails the run if so: a
    /// directory has one language's registry, so the run writes nothing. A
    /// registry whose head [`registry::peek`] can't read may be another
    /// language's, so the run refuses it too. A registry that is missing, or
    /// whose file can't be read, is [`check_registry`]'s to report. Go:
    /// refuseOther.
    ///
    /// [`check_registry`]: Runner::check_registry
    pub(crate) fn refuse_other(&self, t: &mut NodeRun<'_>) -> bool {
        let p = self.abs(&registry::path_of(&self.pkg));
        let Ok(data) = osfs::read_file(&p) else {
            return false;
        };
        let h = match registry::peek(&data) {
            Ok(h) => h,
            Err(err) => {
                t.error(format_args!(
                    "{} can't be read: {err}. The run can't tell which language's hypercase wrote it, so it writes nothing.\nIf it is the package's own registry, damaged, delete it, then run {} to write it again.",
                    self.rel(&p),
                    self.update_cmd()
                ));
                return true;
            }
        };
        if h.lang.is_empty() || h.lang == LANG.rust {
            return false;
        }
        t.error(format_args!(
            "{} is a {} registry, and a directory has one language's registry, so the run writes nothing.\nMove the package, or the {} harness, to a directory of its own.",
            self.rel(&p),
            h.lang,
            h.lang
        ));
        true
    }

    /// Compares the package's registry, testdata/hypercase.json, with what
    /// it registered, like a golden, and an update writes it. A temp file
    /// beside it, left by a write that was cut short, fails every run. Go:
    /// checkRegistry.
    pub(crate) fn check_registry(&self, t: &mut NodeRun<'_>) {
        let dir = self.abs(&self.pkg.testdata());
        let entries = match osfs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => {
                if !err.is_not_exist() {
                    t.error(format_args!("reading {}: {}", self.rel(&dir), err));
                }
                Vec::new()
            }
        };
        for e in &entries {
            if archive::is_temp(e.name()) {
                t.error(format_args!(
                    "{} is a temp file left by a write that was cut short.\nDelete it.",
                    self.rel(&jenny::fs::join(&[dir.as_str(), e.name()]))
                ));
            }
        }
        let p = self.abs(&registry::path_of(&self.pkg));
        let want = self.own_registry().marshal();
        let got = match osfs::read_file(&p) {
            Ok(got) => Some(got),
            Err(err) if err.is_not_exist() => None,
            Err(err) => {
                t.error(format_args!("reading {}: {}", self.rel(&p), err));
                return;
            }
        };
        if self.update {
            if got.as_ref() == Some(&want) {
                return;
            }
            if let Err(err) = osfs::mkdir_all(&dir, FileMode(0o755)) {
                t.error(format_args!("writing {}: {}", self.rel(&p), err));
                return;
            }
            if let Err(err) = archive::write_file(&p, &want) {
                t.error(format_args!("writing {}: {}", self.rel(&p), err));
            }
            return;
        }
        match got {
            None => t.error(format_args!(
                "{} is missing. It records what the package registers, for tools and for the root-package check.\nRun {} to write it.",
                self.rel(&p),
                self.update_cmd()
            )),
            Some(got) if got != want => t.error(format_args!(
                "{} differs from what the package registers (-committed +registered):\n{}\nRun {} to write it, and read the diff before committing.",
                self.rel(&p),
                trim_newline(&diff::lines(&got, &want)),
                self.update_cmd()
            )),
            Some(_) => {}
        }
    }
}
