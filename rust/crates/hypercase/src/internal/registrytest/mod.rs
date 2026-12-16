// Ported from github.com/sdboyer/hypercase/internal/registrytest/registrytest.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What a registry type's encoding writes with every field set, for the
//! tests that read a registry's keys from the encoder rather than from a
//! list kept by hand.

#[allow(clippy::module_inception)]
mod registrytest;

pub use registrytest::*;
