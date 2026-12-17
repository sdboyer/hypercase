# Vendored hypercase files

The files under this directory are copied unchanged from
[hypercase](https://github.com/sdboyer/hypercase) at commit
`95db1046a4e23641fbb4a3a64b1747034468b203`, at the same paths as in that
repository. They are what the Rust port reads from hypercase:

- every `testdata/` tree of the Go module and of its walkthrough: the
  root package's fixtures, `testdata/fixtures/`, and the transcripts of
  their runs, `testdata/transcripts/`; `snapshot/testdata/`;
  `cmd/hypercase/testdata/`, which holds the command's goldens; and the
  `testdata/` of each package of `walkthrough/sheets/`. Left out are the
  transcript of TestTRunOffGoroutine, a Go test with no counterpart here,
  and the files the port reads from the Go tree instead:
  `internal/registry/testdata/`, and the view's
  `cmd/hypercase/testdata/sheets-view.json` and `sheets-view.html`;
- `WALKTHROUGH.md`, hypercase's specification;
- `LICENSE`. hypercase has no NOTICE file at that commit.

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
it from the same commit and add its line to `MANIFEST`.
