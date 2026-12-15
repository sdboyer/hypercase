# hypercase in Rust

A Rust implementation of hypercase, ported from the Go implementation at
commit `38d7609`, whose registries are format 12. The Go implementation on
main is ahead of it. Where the two read the same corpus, they are meant to
write the same bytes: the same registries, records, archives, transcripts
and reports.

## Layout

`rust/` is a Cargo workspace of its own:

- `crates/hypercase`: the framework, the `hypercase` crate.
- `crates/hypercase-cli`: the `hypercase` command, with `report` and
  `strip`.
- `crates/hypercase-selftest`: hypercase's self-tests. They run the Go
  implementation's test fixtures and compare each run with the transcript
  of the same test's run in Go.
- `crates/jenny`: the code generators, and the file-system interface,
  error type and quoting that hypercase shares with them.
- `crates/hypercase/walkthrough/sheets`: the sheets toy and the
  walkthrough's steps, in Rust, as a workspace of their own.
- `third_party/hypercase`: the Go implementation's goldens at `38d7609`,
  which the tests compare with. Its [README](third_party/hypercase/README.md)
  says what is there and how it is checked.

## Running the tests

In `rust/`:

```
cargo test --workspace
```

In `rust/crates/hypercase/walkthrough/sheets`:

```
cargo test
```

The self-tests build the `hypercase` command, and some run it, so the first
run takes a while.

## Tests that can't pass

`pending.txt` lists the tests that can't pass in Rust, one per line, as
`<suite> <test> <reason>`. The suite `.` is hypercase's root package. The
reason `form` marks a Go case that Rust's types make impossible to write,
or that they write differently. The self-tests expect a listed test to
fail, and fail it when it passes, so that its line is removed.

## Matching Go's output

Where the bytes must be Go's, the code that writes them is a module named
for the format, not a copy of a Go package's API: Go's `%q` quoting in
`jenny::quote`, Go's file-system error text in `jenny::fs::OsError`,
encoding/json's output in `hypercase::internal::json`, and the txtar format
in `hypercase::internal::txtar`. Where one differs from Go, its
documentation says how.
