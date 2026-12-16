// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The markers that tell the four shapes of a [`GenFunc`](crate::GenFunc)
//! and an [`AdaptFunc`](crate::AdaptFunc) apart. The compiler infers them
//! from a func's signature; they are never written, and have no values.
//! Go has no counterpart: its GenFunc and AdaptFunc are type unions.

/// One input in, one output out.
pub enum OneToOne {}

/// One input in, many outputs out.
pub enum OneToMany {}

/// Many inputs in, one output out.
pub enum ManyToOne {}

/// Many inputs in, many outputs out.
pub enum ManyToMany {}
