// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Compile-fail checks that, outside this crate, a [`Jenny`](crate::Jenny)
//! that runs anything can be made only through its choke point, `new_jenny`,
//! by way of the crate's constructors. Go's thresh seam `jenny-ctor` asks
//! the same of Go's newJenny. A default Jenny, which runs nothing, is Go's
//! zero value.
//!
//! Each block names the one error it fails with. Only a nightly rustdoc
//! checks the code, so each block is written to fail with that error alone.
//!
//! A Jenny has private fields:
//!
//! ```compile_fail,E0451
//! let _ = jenny::Jenny::<u8> { run: None, desc: None };
//! ```
//!
//! Its constructor is private to the crate:
//!
//! ```compile_fail,E0603
//! let _ = jenny::jenny::new_jenny(|_, _: &[u8]| Ok(jenny::Files::default()), unreachable!());
//! ```
