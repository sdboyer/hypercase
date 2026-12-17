// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The sheets toy's declarations at step 8, which the step's three packages
//! share: its project, with the codes of its errors, its flaws, its corpus
//! type with its perturbations, the converters from it, and the maps of a
//! sheet's outputs to the cells they come from. Go: the package
//! step08/sheetcorpus.

mod inputs;
mod project;
mod types;

pub use inputs::*;
pub use project::*;
pub use types::*;
