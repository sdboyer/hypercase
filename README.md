<img src="internal/brand/hypercase.svg" alt="" width="120" height="120">

# hypercase

Without a structure to work in, agents writing tests keep inventing new
micro-patterns. People can't keep up, and neither can the agents that come
later. hypercase is a way of organizing tests that aims to close that gap,
by moving the discussion up a level: from single tests to what groups of
them say together.

## The tutorial

The tutorial follows one Go test, from inputs written in its code to a
matrix, in eleven steps, on the API as built. Read it
at <https://sdboyer.github.io/hypercase/>, where each step stands beside
its files as they are at that step and the page `hypercase view` writes of
them, or as one document, [TUTORIAL.md](TUTORIAL.md).

`walkthrough/site`, a module of its own, writes the site from
`TUTORIAL.md` and the steps' packages, and CI publishes it from main. Its
reference is its package documentation, `go doc` in `walkthrough/site`.

## The name

`hyper` is for higher dimensions, and for hyperproperties: claims that
relate several runs, where an ordinary test's claim is about one. An input
and a test name a base case, which belongs to no language and so has no
result. A hypercase is a base case taken into more dimensions, such as a
language or one of the input's variants. Only a hypercase has a result, and
it exists only where a run made one.

## The principle

Take conventional testing techniques, then group and slice them so they
yield higher-order information people can think in, while they can still
drop down to the lower-order detail.

Both ends matter. hypercase starts from tests familiar in conventional
practice and ends at hyperproperties. Each step's idea is useful without the
later ones, and the framework is worth having even if the last step never
pans out.

A matrix of inputs × tests shows, in the change that causes it, how that
change moves other parts' outputs. txtar is only how inputs are stored, and
`testdata/hypercase/` only where updates write their files; the matrix is
what matters.

## Commands

`cmd/hypercase` is the command line a person runs over a project's corpus:

- `hypercase find` answers whether a corpus root already knows about a
  failure. It lists the gaps and the inputs that match an error code, an
  issue, a test or words: each gap with its hypercase's outcome, or the
  perturbation's variant it marks, its text and the issues the text links
  to, and each input with the first sentence of its description and the
  flaws it states. Then it lists the problems `hypercase view` shows, such
  as a gap that names a test no package claims. It writes plain text, or,
  with `--json`, the same for a program. It reads the working tree, and
  runs no test. A project names it in its agent instructions, with when to
  run it, such as before filing an issue about a failure or proposing a
  fix for one.
- `hypercase report <a> <b>` compares two git revisions of a corpus root,
  and writes what changed, ranked, as one HTML page, or, with
  `--format markdown`, as a comment for a pull or merge request: the state
  first, in one line, then, with `--view-url`, a link to the page of
  `hypercase view` it names and the revisions, or, without it, the
  revisions and the details, folded.
- `hypercase sections <archive>` writes the sections of one archive
  merged with what updates wrote for it: the archive's own, which people
  write, and each hypercase's outputs and each perturbation's variant, in their
  places. It writes their names, or, with `--json`, the archive's comment
  and each section's name and bytes for a program, as text, or as base64
  where the bytes aren't UTF-8. A test that isn't written in Go or Rust
  reads an archive's committed files through it; a Go or Rust one reads
  them with the snapshot package's merged reader.
- `hypercase strip` removes the files updates wrote for a corpus root, in
  its harness directories under `testdata/hypercase/`, for the next update
  to write again.
- `hypercase view --base <a>` writes one HTML page of what changed in a corpus
  root since revision `<a>`: a matrix of the inputs against the tests, grouped
  by type, that keeps only the inputs and the tests with a change, and those
  only one revision has, most significant first, and folds the rest, or, at a
  switch, shows the whole matrix, with what only the earlier revision has, and
  the changes marked. Each base case with a change shows how its variants
  changed, and each changed hypercase its files' diffs and the input lines they
  come from. Its inputs expand into their variants and its tests into theirs,
  where there is more than one, and every variant with no hypercase says why. A
  test of one name is one test, whichever languages run it, and where the
  matrix's tests are in more than one language, each test's header names its
  languages. Where a test's languages' hypercases of an input agree, and the
  cross-checks each language registers mark them alike, the input's entry shows
  them once, and where they don't, it shows each language's hypercase on a line
  of its own. Under each test's name are its cross-checks: those the project
  registers, and, for a test whose name more than one language runs, the one
  hypercase has built in, which compares the test's hypercases in each language,
  as a normal run does. A cross-check the project registers marks each hypercase
  it compares = where the tests' hypercases commit the same files, ≠ where some
  file differs, and ? where only some of the tests have a hypercase, and the
  built-in one marks a hypercase only ≠ or ?, as an entry that shows the
  languages' hypercases once says they agree. The variants a perturbation of one
  name makes in more than one language share a row, whose entries show each
  language's hypercase of its own variant as an input's entries do, marked =, ≠
  or ? in the same way, by whether the languages' variants are alike. A
  hypercase opens to the stages of its path, from its input through each
  morphism's hypercase to its test's outputs, two side by side, each
  file on the right marked by the files and lines on the left it comes from. A
  switch shows instead lists of what the change leaves a person to do, one line
  to each item: the hypercases to approve, new ones first, and the changed
  hypercases the matrix doesn't show; the corpus checks whose findings changed;
  the hypercases the run fails, the gaps to remove or fix, and what an update
  has yet to write; the problems hypercase found with the corpus; and the known
  gaps by their issue. A hypercase opened from the lists starts at what its test
  received and what it wrote. Without `--base`, it shows one revision as it is.

Each one's reference is the command's package documentation,
`go doc ./cmd/hypercase`, and `hypercase <command> --help` lists its flags.

## The Rust implementation

`rust/` holds a Rust implementation of hypercase, ported from an earlier
revision of this one. Its [README](rust/README.md) says how far it has come
and how to run its tests.

## Status

In design. [WALKTHROUGH.md](WALKTHROUGH.md) is a longer account of the
design, with features the tutorial doesn't reach. It is kept for its
material, and is no spec. Its snippets come from runnable examples, which CI
runs.

## License

Apache-2.0. See [LICENSE](LICENSE).
