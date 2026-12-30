// Ported from github.com/sdboyer/hypercase/internal/conflict/conflict.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Finds git's conflict markers in a file an update writes, and says how
//! to end the conflict. A merge of two branches that each changed such a
//! file leaves the markers in it where the repository's `.gitattributes`
//! doesn't unset merge for `testdata/hypercase/`, as the line
//! `testdata/hypercase/** -text -merge linguist-generated` does.

#[allow(clippy::module_inception)]
mod conflict;

pub use conflict::*;
