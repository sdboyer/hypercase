// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The facts of Go's toolchain that hypercase's Go implementation is built
//! on, each with what stands for it here, on Cargo's: the files that mark a
//! workspace and its packages' tests, the directories a walk skips, the
//! command that runs the tests, and the words for them. hypercase's code
//! reads the [`Fact::rust`] side. The self-tests' rewrite table reads both
//! sides, so that a message of Go's transcripts that names a Go-toolchain
//! fact reads as the message hypercase prints. No other module writes one
//! of these facts down.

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

/// [`WORKSPACE`] with its toolchain's name, as in a corpus root inside a
/// Cargo workspace. Like [`WORKSPACE`], no transcript of Go's names it.
pub const NAMED_WORKSPACE: Fact = Fact {
    go: "Go module",
    rust: "Cargo workspace",
};

/// What a package holds when it has tests, in words: the registry of a
/// package without one records what no test runs. The rule is
/// [`TESTS_DIR`] and [`TEST_SOURCE`].
pub const TEST_FILE: Fact = Fact {
    go: "_test.go file",
    rust: "tests/*.rs file",
};

/// The directory of a package whose files hold its tests. Go has none: a
/// test file sits beside the package's other files.
pub const TESTS_DIR: &str = "tests";

/// The end of the name of a file that holds tests, in [`TESTS_DIR`] here.
/// Go's also must not start with any of [`IGNORED_PREFIXES`]' Go side.
pub const TEST_SOURCE: Fact = Fact {
    go: "_test.go",
    rust: ".rs",
};

/// The names of the directories that hypercase skips, beside nested
/// workspaces, when it looks for packages under the root: no package is in
/// one or below one, so none has a registry there. Go's are the
/// directories go test ./... skips. cargo test --workspace runs a member
/// wherever it is, so Rust's are the directories of hypercase's own files
/// and of Cargo's build output.
pub const IGNORED_DIRS: ListFact = ListFact {
    go: &["testdata", "vendor"],
    rust: &["testdata", "target"],
};

/// The starts of the names of the directories and test files that the Go
/// toolchain ignores. Cargo ignores none by its name's start.
pub const IGNORED_PREFIXES: ListFact = ListFact {
    go: &[".", "_"],
    rust: &[],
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
/// that a package in it is no longer below a directory that the readers of
/// registries skip, as a refusal of such a package tells a person. No transcript
/// of Go's names it.
pub const OWN_ROOT: Fact = Fact {
    go: "a module of its own, with a go.mod",
    rust: "a workspace of its own, with a workspace table in its Cargo.toml",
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
/// other packages' updates may yet write the registries a run refuses, or
/// that keep a corpus check from its cases: [`UPDATE_ORDER`] without what
/// follows from it.
pub const UPDATE_RUNS: Fact = Fact {
    go: "runs packages at once",
    rust: "runs packages one after another",
};
