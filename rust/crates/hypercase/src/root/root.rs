// Ported from github.com/sdboyer/hypercase/root/root.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use crate::internal::root::{self, CorpusRoot, parse_corpus_root};

/// A corpus root, as [`find`] finds it: the workspace root, and the corpus
/// root's path under it. The default Corpus is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Corpus {
    /// The workspace root, an absolute path. Go: module.
    workspace: String,
    /// The corpus root, relative to the workspace root.
    rel: CorpusRoot,
}

/// The corpus root of a package in `dir` whose corpus root is `rel`: the
/// path the package passes to [`root`](crate::root()), a slash path
/// relative to the workspace root, or "." for a package that passes none.
/// The workspace root is found as
/// [`toolchain::MANIFEST`](crate::toolchain::MANIFEST) says. A corpus root
/// that lies inside a workspace nested in that one is refused: the report,
/// the view and hypercase strip read a corpus root's registries in the
/// workspace it lies in, and the package's registry is in another. A
/// command that writes an archive under the corpus root find returns
/// writes where the package's tests read.
pub fn find(dir: &str, rel: &str) -> Result<Corpus, jenny::Error> {
    let c = parse_corpus_root(rel)?;
    let workspace = root::find(dir, &c)?;
    Ok(Corpus { workspace, rel: c })
}

impl Corpus {
    /// The corpus root's directory.
    pub fn dir(&self) -> String {
        // Go's filepath.FromSlash, the identity on Unix.
        jenny::fs::join(&[self.workspace.as_str(), self.rel.as_str()])
    }

    /// The workspace root. Go: Module.
    pub fn workspace(&self) -> &str {
        &self.workspace
    }

    /// The corpus root's path relative to the workspace root, as a package
    /// passes it to [`root`](crate::root()): "." for the workspace root
    /// itself.
    pub fn rel(&self) -> &str {
        self.rel.as_str()
    }

    /// The corpus root, relative to the workspace root. Go has none: its
    /// snapshot package parses Rel again, which a typed value needs not.
    pub fn corpus_root(&self) -> &CorpusRoot {
        &self.rel
    }
}

#[cfg(test)]
mod root_test;
