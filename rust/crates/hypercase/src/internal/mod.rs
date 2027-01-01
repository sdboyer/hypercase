//! hypercase's internal packages. They are public so that the hypercase
//! command can use them, as Go's internal packages are importable from
//! anywhere in hypercase's module; they are not a stable API.

pub mod base64;
pub mod brand;
pub mod bytepath;
pub mod conflict;
pub mod crosscheck;
pub mod diff;
pub mod dirs;
pub(crate) mod erase;
pub(crate) mod exec;
pub mod gitfs;
#[cfg(any(test, feature = "testkit"))]
pub mod gittest;
pub mod hooks;
pub mod hypercases;
pub mod json;
pub mod osfs;
pub(crate) mod pattern;
pub mod registry;
#[cfg(any(test, feature = "testkit"))]
pub mod registrytest;
pub mod report;
pub mod revmap;
pub mod root;
pub mod rootlock;
pub mod shell;
pub mod strip;
pub mod subtree;
pub mod tempwrite;
#[cfg(test)]
pub(crate) mod testutil;
pub mod txtar;
pub(crate) mod utf8;
pub mod view;
pub mod walk;
