// Ported from github.com/sdboyer/hypercase/classify.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::Error;
use crate::archive::Name;
use crate::run::SharedError;
use crate::suite::typed;

/// Refines a suite's outcomes: it reads what a hypercase's run produced, and
/// gives a detail that follows the outcome's state, as in passed div-zero.
/// It can't change the state, and runs only on hypercases whose test ran and
/// returned, passed or failed. A suite has at most one.
///
/// A classifier has its function. Go's Register refuses a classifier with
/// no Classify, "the suite echo's classifier kind has no Classify"; here
/// it doesn't compile:
///
/// ```compile_fail,E0063
/// # use hypercase::archive::Name;
/// # use hypercase::Classifier;
/// let kind: Classifier<String> = Classifier {
///     name: Name::new("kind"),
///     description: "The kind of error.".to_owned(),
/// };
/// ```
pub struct Classifier<In: 'static> {
    /// The classifier's name, under the naming rule.
    pub name: Name,
    /// What the classifier's details mean. It is required.
    pub description: String,
    /// The hypercase's detail, or `None` for none, from the value the suite
    /// consumed and what its run produced. A detail is one line, with no
    /// space at either end, and has no semicolon; an empty one is none, as
    /// Go's "" is. An error, or a panic, fails the hypercase, and an update then
    /// writes nothing for it.
    pub classify: ClassifyFn<In>,
}

/// A classifier's function: [`Classifier::classify`].
pub type ClassifyFn<In> =
    Arc<dyn Fn(&In, &RunResult) -> Result<Option<String>, Error> + Send + Sync>;

/// What a hypercase's run produced, as a classifier reads it: the hypercase's files,
/// the framework's among them, the error its test wrote, and whether its
/// test failed. Go: Result.
pub struct RunResult {
    files: BTreeMap<String, Vec<u8>>,
    err: Option<SharedError>,
    failed: bool,
}

impl RunResult {
    /// The hypercase's file at a path under `out/<test>/<lang>/`, such as values.txt
    /// or stdout.txt, or `None` when the run produced none there. Go returns a
    /// copy; here the classifier reads the result's own bytes, which are a copy
    /// of the hypercase's.
    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }

    /// The paths of the hypercase's files, sorted.
    pub fn paths(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    /// The error the test wrote with [`T::write_error`](crate::T::write_error),
    /// or `None` where it wrote none. Go: the Result's Err.
    pub fn err(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.err.as_deref().map(|err| err as _)
    }

    /// Whether the test failed on the input. Go: the Result's Failed.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// A hypercase's result, from its files, which it copies. Go: newResult.
    pub(crate) fn new(
        files: &BTreeMap<String, Vec<u8>>,
        err: Option<SharedError>,
        failed: bool,
    ) -> RunResult {
        RunResult {
            files: files.clone(),
            err,
            failed,
        }
    }
}

/// A classifier with its type erased. Go: classifier.
pub(crate) struct ErasedClassifier {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) classify: ErasedClassifyFn,
}

/// An erased classifier's function.
pub(crate) type ErasedClassifyFn =
    Arc<dyn Fn(&dyn Any, &RunResult) -> Result<Option<String>, Error> + Send + Sync>;

impl<In: 'static> Classifier<In> {
    /// The classifier with its type erased. Go: Classifier.erase, which
    /// returns nil for the zero Classifier, a suite's having none; here a
    /// suite's classifier is an Option.
    pub(crate) fn erase(self) -> ErasedClassifier {
        let classify = self.classify;
        ErasedClassifier {
            name: self.name.as_str().to_owned(),
            description: self.description,
            classify: Arc::new(move |input: &dyn Any, got: &RunResult| {
                classify(typed::<In>(input), got)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_reads_its_own_copy() {
        let mut files = BTreeMap::new();
        files.insert("b.txt".to_owned(), b"b".to_vec());
        files.insert("a.txt".to_owned(), b"a".to_vec());
        let r = RunResult::new(&files, None, false);
        files.insert("a.txt".to_owned(), b"changed".to_vec());
        assert_eq!(r.file("a.txt"), Some(&b"a"[..]));
        assert_eq!(r.file("c.txt"), None);
        assert_eq!(r.paths(), ["a.txt", "b.txt"]);
    }
}
