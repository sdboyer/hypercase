// Ported from github.com/sdboyer/hypercase/root/root.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::valid_path;
use jenny::quote::quote;

use crate::internal::root;
use crate::toolchain::ROOT;

/// A corpus root, as [`find`] finds it: the workspace root, and the corpus
/// root's path under it. The default Corpus is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Corpus {
    /// The workspace root, an absolute path. Go: module.
    workspace: String,
    /// The corpus root, a slash path relative to the workspace root.
    rel: String,
}

/// The corpus root of a package in `dir` whose corpus root is `rel`: the
/// path the package passes to [`root`](crate::root()), a slash path
/// relative to the workspace root, or "." for a package that passes none.
/// The workspace root is found as
/// [`toolchain::MANIFEST`](crate::toolchain::MANIFEST) says. A command
/// that writes an archive under the corpus root find returns writes where
/// the package's tests read.
pub fn find(dir: &str, rel: &str) -> Result<Corpus, jenny::Error> {
    if !valid_path(rel) {
        return Err(jenny::Error::new(format!(
            "the corpus root {} isn't a slash path relative to the {}, such as walkthrough/step05",
            quote(rel),
            ROOT.rust
        )));
    }
    let workspace = root::workspace(dir)?;
    Ok(Corpus {
        workspace,
        rel: rel.to_owned(),
    })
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
        &self.rel
    }
}

#[cfg(test)]
mod root_test;
