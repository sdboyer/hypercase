// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The facts of Go's toolchain that hypercase's Go implementation is built
//! on, each with what stands for it here, on Cargo's: the language, the
//! files that mark a workspace and its packages' tests, the directories a
//! walk skips, the command that runs the tests, and the words for them.
//! hypercase's code reads the [`Fact::rust`] side. The self-tests' rewrite
//! table reads both sides, so that a message of Go's transcripts that names
//! a Go-toolchain fact reads as the message hypercase prints. No other
//! module writes one of these facts down.

/// A fact of Go's toolchain, as hypercase's Go implementation states it,
/// and what stands for it on Cargo's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fact {
    /// The fact as Go's hypercase states it.
    pub go: &'static str,
    /// What stands for it here.
    pub rust: &'static str,
}

/// A list-valued [`Fact`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListFact {
    /// The fact as Go's hypercase states it.
    pub go: &'static [&'static str],
    /// What stands for it here.
    pub rust: &'static [&'static str],
}

/// The language of the hypercase that runs a test or makes a
/// perturbation's variant, which an archive writes after the test's name
/// and the perturbation's, as `out/<test>/<lang>/`, and a registry
/// records as the language of the hypercase that wrote it. A test of one
/// name in both languages is one test, which each language's hypercase
/// runs.
pub const LANG: Fact = Fact {
    go: "go",
    rust: "rust",
};

/// The manifest whose directory is a package, and whose nearest instance
/// at or above a directory marks the root it runs under. The workspace
/// root of a directory is the nearest directory at or above it whose
/// manifest has a [`WORKSPACE_TABLE`], or else the nearest that holds a
/// manifest. A directory below the workspace root whose manifest has a
/// [`WORKSPACE_TABLE`] is a nested workspace, which every walk of the
/// workspace skips, as Go's skips a nested module.
pub const MANIFEST: Fact = Fact {
    go: "go.mod",
    rust: "Cargo.toml",
};

/// The table that makes a [`MANIFEST`] a workspace's root manifest. Go's
/// go.mod has no counterpart: every go.mod is a module root.
pub const WORKSPACE_TABLE: &str = "workspace";

/// The name of the root a test runs under, which holds the corpus roots
/// and every registry of the project.
pub const ROOT: Fact = Fact {
    go: "module root",
    rust: "workspace root",
};

/// [`ROOT`] as a modifier: the corpus root that is the root itself.
pub const ROOT_MODIFIER: Fact = Fact {
    go: "module-root",
    rust: "workspace-root",
};

/// The root's possessive, as in the root's update or the root's root
/// package.
pub const ROOT_POSSESSIVE: Fact = Fact {
    go: "module's",
    rust: "workspace's",
};

/// The tree the root heads, as a noun: the whole workspace, the workspace
/// at a path, a corpus root of that workspace. No transcript of Go's
/// holds a message that names it, so the rewrite table has no rule for
/// it.
pub const WORKSPACE: Fact = Fact {
    go: "module",
    rust: "workspace",
};

/// The patterns of a package's test files, relative to its directory, in
/// the syntax of Go's path.Match, as a run's registry records them, so
/// that a reader, which knows no toolchain, tells a stale registry, none
/// of whose patterns matches a test file. Go's is each file whose name
/// ends in _test.go, but those the go command ignores. Rust's are each
/// file of the package's tests directory whose name ends in .rs, and each
/// main.rs of a directory of it, whose names don't start with a dot, as
/// Cargo makes a test target of each, unless [`AUTOTESTS`] turns them off,
/// beside which a registry records the file each [`TEST_TABLE`] gives.
pub const TEST_FILES: ListFact = ListFact {
    go: &["[^._]*_test.go"],
    rust: &["tests/[^.]*.rs", "tests/[^.]*/main.rs"],
};

/// The array of tables of a [`MANIFEST`] that names its test targets, each
/// a `[[test]]` table, whose [`TEST_PATH`] key gives the target's file,
/// relative to the package's directory. Go has none.
pub const TEST_TABLE: &str = "test";

/// The key of a [`TEST_TABLE`] that gives its target's file.
pub const TEST_PATH: &str = "path";

/// The key of a [`TEST_TABLE`] that names its target. Where the table
/// gives no [`TEST_PATH`], Cargo finds the target's file by its name, in
/// the package's tests directory, as [`TEST_FILES`] lays the directory out.
pub const TEST_NAME: &str = "name";

/// The table of a [`MANIFEST`] that describes its package, and, under the
/// [`WORKSPACE_TABLE`], what the workspace's packages may inherit.
pub const PACKAGE_TABLE: &str = "package";

/// The key of the [`PACKAGE_TABLE`] that turns on or off Cargo's test
/// targets of the files of the package's tests directory that
/// [`TEST_FILES`] matches. Where the table has none, they are on, but in
/// [`EDITION_2015`] where the manifest declares a [`TEST_TABLE`].
pub const AUTOTESTS: &str = "autotests";

/// The key of the [`PACKAGE_TABLE`] that gives the package's edition, or
/// inherits the workspace's, the same key of the workspace's
/// [`PACKAGE_TABLE`].
pub const EDITION: &str = "edition";

/// The edition in which a manifest that declares a [`TEST_TABLE`], and has
/// no [`AUTOTESTS`] key, turns off the test targets of its tests
/// directory. A package whose manifest has no [`EDITION`] key has it.
pub const EDITION_2015: &str = "2015";

/// The key of the [`PACKAGE_TABLE`] that gives the path of the package's
/// workspace root, whose [`EDITION`] the package inherits. Where the table
/// has none, it is the nearest directory, from the package's upward, whose
/// manifest has a [`WORKSPACE_TABLE`].
pub const PACKAGE_WORKSPACE: &str = "workspace";

/// The names of the directories where a run registers no package, in one
/// or below one, beside nested workspaces: it refuses a package there, and
/// writes nothing. Go's are the directories go test ./... skips. cargo test
/// --workspace runs a member wherever it is, so Rust's are the directories
/// of hypercase's own files, which the readers of registries don't walk,
/// and of Cargo's build output.
pub const IGNORED_DIRS: ListFact = ListFact {
    go: &["testdata", "vendor"],
    rust: &["testdata", "target"],
};

/// The starts of the names of the directories where a run registers no
/// package, in one or below one, beside [`IGNORED_DIRS`] and nested
/// workspaces. Go's are those go test ./... skips, and a corpus's listing
/// passes over the same names in both ports. cargo test --workspace runs a
/// member whatever its directory's name, so Rust's is the start of those
/// the readers of registries don't walk.
pub const IGNORED_PREFIXES: ListFact = ListFact {
    go: &[".", "_"],
    rust: &["."],
};

/// Why [`TEST_COMMAND`], run at the root, skips a nested workspace below
/// it, as a refusal of a directory there says it. No transcript of Go's
/// has a message that names it, so the rewrite table has no rule for
/// it.
pub const NESTED_WHY: Fact = Fact {
    go: "it has a go.mod, so it is a module of its own",
    rust: "its Cargo.toml has a workspace table, so it is a workspace of its own",
};

/// What a directory below the root needs to be the root of its own, so
/// that a package in it is no longer below a directory where a run
/// registers no package, as a refusal of such a package tells a person. No
/// transcript of Go's names it.
pub const OWN_ROOT: Fact = Fact {
    go: "a module of its own, with a go.mod",
    rust: "a workspace of its own, with a workspace table in its Cargo.toml",
};

/// Why a run from a download of a project's code finds no corpus root
/// outside what was downloaded, as a refusal of a run that can't find its
/// corpus root tells a person: a module download has no files outside its
/// module, and a package Cargo downloads has none outside its package.
pub const DOWNLOAD: Fact = Fact {
    go: "A module download has no files outside its module, so a run from one finds no corpus root outside it.",
    rust: "A package download has no files outside its package, so a run from one finds no corpus root outside it.",
};

/// The command, run at the root, that runs every test of the workspace.
/// Run with the project's update variable set to 1, as
/// `<UpdateVar>=1 cargo test --workspace`, it is the update. Plain
/// `cargo test` at a root that is also a package runs only that package.
pub const TEST_COMMAND: Fact = Fact {
    go: "go test ./...",
    rust: "cargo test --workspace",
};

/// The command that runs hypercase's own command at the version a checkout
/// depends on, as a report that can't read a revision's registry tells its
/// reader to run it. Go's runs it with no workspace's go.work to pick
/// another version.
pub const RUN_HYPERCASE: Fact = Fact {
    go: "go run github.com/sdboyer/hypercase/cmd/hypercase, with GOWORK=off",
    rust: "cargo run -p hypercase-cli --",
};

/// Where a package registers what it declares, in words.
pub const REGISTRATION_SITE: Fact = Fact {
    go: "from an init function",
    rust: "in the registration the test target passes to hypercase::main",
};

/// How the root's update, [`TEST_COMMAND`] with the update variable set,
/// runs its packages, and so when another package may write the registry
/// a package's hypothesis reads, or the files a package's cross-check
/// compares: `go test ./...` runs packages at once, and
/// `cargo test --workspace` runs their test targets one after another, so
/// a package whose tests run later writes its registry and its cases'
/// files after this one reads them.
pub const UPDATE_ORDER: Fact = Fact {
    go: "runs packages at once, so another package's update may yet write",
    rust: "runs packages one after another, so a later package's update may yet write",
};

/// How the root's update runs its packages, as a message gives it for why
/// [`LATER_UPDATES`] may yet write the registries a run refuses, or that
/// keep a corpus check from its cases: [`UPDATE_ORDER`] without what
/// follows from it.
pub const UPDATE_RUNS: Fact = Fact {
    go: "runs packages at once",
    rust: "runs packages one after another",
};

/// The updates that may yet write the registries a run refuses, or that
/// keep a corpus check from its cases, as a message gives them after
/// [`UPDATE_RUNS`]: Go's packages' updates run at once, so any other
/// package's may, and Rust's run one after another, so only a later
/// package's may, as [`UPDATE_ORDER`] says it.
pub const LATER_UPDATES: Fact = Fact {
    go: "other packages' updates",
    rust: "a later package's update",
};
