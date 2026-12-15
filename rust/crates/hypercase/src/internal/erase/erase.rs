// Ported from github.com/sdboyer/hypercase/internal/erase/erase.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's Of, a hook decl sets from its init function to break an import
// cycle, has no counterpart: the runner calls decl's erase methods
// directly.

use std::any::{Any, TypeId};
use std::rc::Rc;

use crate::archive::{Name, View};
use crate::decl::Property;

/// A corpus type, erased. Go: Type, whose GoType is a reflect.Type; here
/// the type is its TypeId, and its name in messages
/// [`std::any::type_name`]'s.
pub(crate) struct Type {
    pub(crate) dir: Name,
    pub(crate) description: String,
    pub(crate) type_id: TypeId,
    pub(crate) type_name: &'static str,
    /// Makes a value of the type from its input view.
    pub(crate) new: Rc<dyn Fn(View) -> Rc<dyn Any>>,
    pub(crate) perturbations: Vec<Perturbation>,
}

/// A perturbation, erased.
pub(crate) struct Perturbation {
    pub(crate) name: Name,
    pub(crate) description: String,
    pub(crate) gives: Vec<Property>,
    pub(crate) keeps: Vec<Property>,
    /// The corpus type the perturbation is of.
    pub(crate) type_id: TypeId,
    pub(crate) type_name: &'static str,
    /// The probe, run on a value of the type made from the base's view.
    pub(crate) probe: Option<ProbeFn>,
    /// The jenny's files, made from a value of the type made from the
    /// base's view, or `None` when the perturbation's jenny is the zero
    /// Jenny, which registration refuses as no Jenny. Go: Generate, nil when the Jenny
    /// is the zero value.
    pub(crate) generate: Option<GenerateFn>,
}

/// An erased perturbation's probe.
pub(crate) type ProbeFn = Rc<dyn Fn(&View) -> Result<(), String>>;

/// An erased perturbation's jenny.
pub(crate) type GenerateFn = Rc<dyn Fn(&View) -> Result<jenny::FS, jenny::Error>>;

// Go's Property mirrors decl's, since erase can't import decl; here the
// erased forms hold decl's own.
