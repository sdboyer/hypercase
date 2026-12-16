# Vendored hypercase files

The files under this directory are copied unchanged from
[hypercase](https://github.com/sdboyer/hypercase) at commit
`95db1046a4e23641fbb4a3a64b1747034468b203`, at the same paths as in that
repository. They are what the Rust port reads from hypercase:

- every `testdata/` tree of the Go module and of its walkthrough: the
  root package's fixtures, `testdata/fixtures/`, and the transcripts of
  their runs, `testdata/transcripts/`; `snapshot/testdata/`;
  `internal/registry/testdata/`; `cmd/hypercase/testdata/`, which holds
  the command's goldens; and the
  `testdata/` of each package of `walkthrough/sheets/`. The one file left
  out is the transcript of TestTRunOffGoroutine, a Go test with no
  counterpart here;
- `WALKTHROUGH.md`, hypercase's specification;
- `LICENSE`. hypercase has no NOTICE file at that commit.

One file is from a later commit: `cmd/hypercase/testdata/sheets-view.html`,
the page `hypercase view` writes for the sheets toy, which hypercase added
after that commit, is copied from commit
`8d9b1da94cd5d0cc58c9e21fa2f36530e2beb138`, on hypercase's main branch.
Every other file here is the same at both commits.

They are licensed under Apache-2.0, as hypercase is; see `LICENSE`.

`MANIFEST` lists every vendored file with its SHA-256, one per line, sorted
by path, in the format of `shasum -a 256`:

```
<sha256>  <path>
```

The `third_party_manifest` test of the `hypercase` crate checks that the
files here are exactly those `MANIFEST` lists, with those hashes. The files
are goldens of the Go implementation: never edit or regenerate them. The
self-tests compare with them through the audited rewrite table of
`hypercase-selftest`, never by changing them. To vendor another file, copy
it from the same commit, or, for a file hypercase added after it, from a
later commit of hypercase's main branch, which this README names, and add
its line to `MANIFEST`.
