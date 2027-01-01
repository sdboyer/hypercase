// Ported from github.com/sdboyer/hypercase/decl/erase.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's init, which hands erase.Of to internal/erase to break an import
// cycle, has no counterpart: a module may name its parent's items, so
// internal::erase calls these directly.

use std::any::{Any, TypeId, type_name};
use std::rc::Rc;
use std::sync::Arc;

use super::{CorpusType, Perturbation, Type};
use crate::archive::View;
use crate::internal::erase;

pub use choke::CorpusView;
pub(crate) use choke::new_corpus;

/// The one place a value of a corpus type is made, from an input view
/// hypercase read: the module holds the [`CorpusView`] a corpus type's
/// value must hold, and the one function that makes one.
mod choke {
    use crate::archive::View;

    use super::CorpusType;

    /// An input view, as a value of a corpus type holds it. Only hypercase
    /// makes one, from an archive it read, so a value of a corpus type
    /// always wraps an archive's input view. Go has no counterpart: any
    /// package can build a `struct{ fs.FS }`.
    #[derive(Clone, Debug)]
    pub struct CorpusView {
        view: View,
    }

    impl CorpusView {
        /// The input view.
        pub fn view(&self) -> &View {
            &self.view
        }
    }

    /// The value of corpus type `T` whose input view is `view`. Go: the New
    /// of an erased Type, `func(view fs.FS) any { return T{view} }`.
    pub(crate) fn new_corpus<T: CorpusType>(view: View) -> T {
        T::from_view(CorpusView { view })
    }
}

// Go's erasable interface and of, which hand internal/erase any value and
// erase it if it is one of the generic declarations, have no counterpart:
// the registration's conversions call these methods on the types they
// take.

impl<T: CorpusType> Type<T> {
    /// The type's erased declaration.
    pub(crate) fn erase(&self) -> erase::Type {
        erase::Type {
            dir: self.dir.clone(),
            description: self.description.clone(),
            type_id: TypeId::of::<T>(),
            type_name: type_name::<T>(),
            new: Arc::new(|view: View| Rc::new(new_corpus::<T>(view)) as Rc<dyn Any>),
            perturbations: self.perturbations.iter().map(Perturbation::erase).collect(),
        }
    }
}

impl<T: CorpusType> Perturbation<T> {
    /// The perturbation's erased declaration.
    pub(crate) fn erase(&self) -> erase::Perturbation {
        let probe = self.probe.clone().map(|probe| {
            Arc::new(move |view: &View| probe(&new_corpus::<T>(view.clone()))) as erase::ProbeFn
        });
        let generate = (!self.jenny.is_zero()).then(|| {
            let j = self.jenny.clone();
            Arc::new(move |view: &View| j.generate_fs(&[new_corpus::<T>(view.clone())]))
                as erase::GenerateFn
        });
        erase::Perturbation {
            name: self.name.clone(),
            description: self.description.clone(),
            gives: self.gives.clone(),
            keeps: self.keeps.clone(),
            type_id: TypeId::of::<T>(),
            type_name: type_name::<T>(),
            probe,
            generate,
        }
    }
}

// Go's Output.erased, which hands an Output to internal/erase with its
// Inputs as an opaque value, has no counterpart: the erased forms hold
// decl's Output.

#[cfg(test)]
mod erase_test;
