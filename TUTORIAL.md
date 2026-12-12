# Tutorial

This tutorial follows one Go test, `evaluate`, through ten steps, in two
parts. It starts as a table test, and each step of part 1 adds one thing
to it. Each step's code change is that thing alone. Part 2 reads the
matrix those steps build. The exact behavior of each mechanism is in
[WALKTHROUGH.md](WALKTHROUGH.md).

A project grows more tests than anyone reads. A reader keeps hold of what
they test by a few names, those of its corpora, its tests and its
hypotheses, and each step whose code first registers such a name with
hypercase opens with a note of the names to keep.

The code under test is `sheet`, a toy spreadsheet package in
`walkthrough/sheets/sheet`. A sheet is a directory with one file per
spreadsheet cell, named for the cell (`A1`, `B1`), containing a number or a
formula such as `=B1*2`. `sheet.Eval` parses every cell, resolves the
references between cells, and evaluates them.

Each step's code is a package under `walkthrough/sheets/tutorial/`, from
`step01` to `step10`. Each step says what it changes, and shows the files
it changes as they are after it. From `walkthrough/sheets`,
`go test ./tutorial/step03` runs a step's tests.

# Part 1: Building the matrix

Each step changes what is tested or recorded.

## 1. A table test

`evaluate` starts as a table test. Each row names a sheet, gives its cells,
and wants its values.

<!-- source: walkthrough/sheets/tutorial/step01/evaluate_test.go -->
```go
package step01

import (
	"maps"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

func TestEvaluate(t *testing.T) {
	tests := []struct {
		name  string
		cells map[string]string
		want  sheet.Values
	}{
		{
			name:  "twice",
			cells: map[string]string{"A1": "=B1*2", "B1": "3"},
			want:  sheet.Values{"A1": 6, "B1": 3},
		},
		{
			name:  "prices",
			cells: map[string]string{"A1": "4", "B1": "6", "C1": "=A1+B1"},
			want:  sheet.Values{"A1": 4, "B1": 6, "C1": 10},
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := sheet.EvalCells(tt.cells)
			if err != nil {
				t.Fatal(err)
			}
			if !maps.Equal(got, tt.want) {
				t.Errorf("got %v, want %v", got, tt.want)
			}
		})
	}
}
```

`go test -v ./tutorial/step01` lists each row, a subtest of its name.

## 2. Goldens

A want written in Go is hard to read once outputs grow, and a change of
behavior means editing the wants row by row. So each row's want moves to a
file, its **golden**, which the test compares with the output byte for
byte. The **update** is the run that writes the goldens instead of
comparing them: here, a run with `SHEETS_UPDATE_GOLDEN=1`.

The rows lose their wants. Each subtest writes its output to its golden,
`testdata/<name>.golden`, in the update, and compares the two otherwise:

<!-- source: walkthrough/sheets/tutorial/step02/evaluate_test.go -->
```go
package step02

import (
	"bytes"
	"os"
	"path/filepath"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

var update = os.Getenv("SHEETS_UPDATE_GOLDEN") == "1"

func TestEvaluate(t *testing.T) {
	tests := []struct {
		name  string
		cells map[string]string
	}{
		{
			name:  "twice",
			cells: map[string]string{"A1": "=B1*2", "B1": "3"},
		},
		{
			name:  "prices",
			cells: map[string]string{"A1": "4", "B1": "6", "C1": "=A1+B1"},
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := sheet.EvalCells(tt.cells)
			if err != nil {
				t.Fatal(err)
			}
			golden := filepath.Join("testdata", tt.name+".golden")
			if update {
				if err := os.WriteFile(golden, got.Format(), 0o644); err != nil {
					t.Fatal(err)
				}
				return
			}
			want, err := os.ReadFile(golden)
			if err != nil {
				t.Fatal(err)
			}
			if !bytes.Equal(got.Format(), want) {
				t.Errorf("%s differs:\ngot:\n%s\nwant:\n%s", golden, got.Format(), want)
			}
		})
	}
}
```

`SHEETS_UPDATE_GOLDEN=1 go test ./tutorial/step02` writes
`testdata/twice.golden`:

<!-- source: walkthrough/sheets/tutorial/step02/testdata/twice.golden -->
```
A1 6
B1 3
```

A change of behavior shows as a diff of the goldens, and accepting it is
one command.

## 3. Inputs

> [!NOTE]
> Names to keep: the corpus `sheet` and the test `evaluate`. Every case
> is named by its input, under its corpus, and by its test, so a report of
> a change is read by these names.

A row's cells are in Go and its golden is in a file, tied together by a
name, and a new row means editing the test. hypercase puts each row in one
file, an **archive**: a [txtar](https://pkg.go.dev/golang.org/x/tools/txtar)
file whose comment describes the row, whose `in/` sections are its
**input**, and whose `out/` sections are its goldens. The archives under
`testdata/sheet/` are the **corpus** `sheet`.

The loop becomes a **test** in hypercase's sense: a `hypercase.Suite`,
which hypercase runs on every input of its corpus. One input run through
one test is a **case**. The test receives the input as an `fs.FS`, and a
`*hypercase.T`: a `testing.TB` that also writes the case's goldens.
`t.WriteFile` writes `values.txt` under the test's directory,
`out/evaluate/`. The test is rewritten whole:

<!-- source: walkthrough/sheets/tutorial/step03/evaluate_test.go -->
```go
package step03

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

var project = decl.Project{UpdateVar: "SHEETS_UPDATE_GOLDEN"}

func init() {
	hypercase.Register(project, hypercase.Root("tutorial/step03"), hypercase.RootPackage(), evaluate)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		values, err := sheet.Eval(in)
		if err != nil {
			t.Fatal(err)
		}
		t.WriteFile("values.txt", values.Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

- `decl.Project` names the update's variable.
- `hypercase.Root` makes the step's directory its **corpus root**, the
  directory whose `testdata/` has the corpora.
- `hypercase.RootPackage` makes this package the one that checks the whole
  corpus root: it reports an archive no test runs on, and a section no
  test writes.
- Each output declares its `Inputs`, the input files it comes from:
  `decl.AllInputs` says all of them.
- `TestCorpus` runs every case.

The archive's comment and `in/` sections are written by hand. The update
writes the rest:

<!-- source: walkthrough/sheets/tutorial/step03/testdata/sheet/twice.txtar -->
```
A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- out/evaluate/inputs --
values.txt
  all inputs
-- out/evaluate/outcome --
passed
-- out/evaluate/values.txt --
A1 6
B1 3
```

`values.txt` is the golden. `outcome` is the test's verdict on the case,
and `inputs` lists, for each file, the inputs its declaration states. The
update also writes the registry, `testdata/hypercase.json`, which records
what the package registers.

## 4. Expected errors

`sheet.Eval` must refuse a sheet whose formulas refer to each other in a
cycle, and the test has to know which inputs those are. A **flaw** is a
named fact about an input that the code should refuse it for: it is
declared in Go, and an archive states it in its `flaws` section.
`t.Has(circular)` reports whether the input states `circular`. The test
fails the case when the code errs on an input that doesn't state
`circular`, or doesn't err on one that does. It writes the code's error as
`error.txt`, with `t.WriteError`.

The step declares `circular` and registers it, declares `error.txt`, and
replaces `t.Fatal` with those checks:

<!-- source: walkthrough/sheets/tutorial/step04/evaluate_test.go -->
```go
package step04

import (
	"io/fs"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

var project = decl.Project{UpdateVar: "SHEETS_UPDATE_GOLDEN"}

var circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

func init() {
	hypercase.Register(project, hypercase.Root("tutorial/step04"), hypercase.RootPackage(), circular, evaluate)
}

var evaluate = hypercase.Suite[fs.FS]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Corpus:      "sheet",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in fs.FS) {
		values, err := sheet.Eval(in)
		if err != nil {
			if !t.Has(circular) {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if t.Has(circular) {
			t.Error("evaluated a circular sheet")
		}
		t.WriteFile("values.txt", values.Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

`testdata/sheet/loop.txtar`, after the update:

<!-- source: walkthrough/sheets/tutorial/step04/testdata/sheet/loop.txtar -->
```
A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- out/evaluate/error.txt --
A1 -> B1 -> A1: cycle
-- out/evaluate/inputs --
error.txt
  all inputs
-- out/evaluate/outcome --
passed
reads circular
```

The case passed: the code erred, and the input states `circular`. The
outcome's `reads` line lists the flaws the test read.

## 5. Known gaps

`sheet.Eval` has a bug: it refuses a cell containing `-3`, which is a
number. An input that shows the bug fails its case, and the update writes
nothing for a failing case. To commit the input before the bug is fixed,
its archive marks the case as a **known gap**, with a **gaps line**: the
test's name, then what is right and the issue it waits on.

The step changes no code. `testdata/sheet/negative.txtar`, after the
update:

<!-- source: walkthrough/sheets/tutorial/step05/testdata/sheet/negative.txtar -->
```
A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
evaluate A negative number is valid, and evaluates to itself. Waits on sheets#3.
-- out/evaluate/error.txt --
A1: unexpected "-"
-- out/evaluate/failure --
can't evaluate the sheet: A1: unexpected "-"
-- out/evaluate/inputs --
error.txt
  all inputs
-- out/evaluate/outcome --
failed
reads circular
```

A gaps line marks its case as a known gap. The update writes the case's
files only when the archive has none, and never changes them. The case
passes while its test fails as committed: the same files, and the same
text of the failure, in `failure`. When its test passes, the case fails,
saying to remove the line.

## 6. A value lift

> [!NOTE]
> Names to keep: the value lift `parse`. A lift's name says where the code
> splits into stages, and a test stopped at the lift names it in its
> outcome.

`evaluate` tests two things at once: parsing the sheet, and evaluating it.
`negative` fails in parsing, but its gap is recorded against `evaluate`.
The front of `evaluate` splits off into a **value lift**, `parse`: a test
whose `Run` returns a Go value, the `*sheet.Parsed`, which the tests past
it consume. A lift has a case per input, as any test does. When its `Run`
returns an error, the input has no value, and each test past the lift is
**stopped** there: it doesn't run, and its outcome names the lift.

`parse` consumes a **corpus type**, a Go type for the inputs of one corpus:
`Sheet`, for those under `testdata/sheet/`. It judges its own case through
`t`, as `evaluate` does, and `hypercase.Own` registers it as this
package's test. `evaluate` consumes the parsed sheet in place of the
files, and resolves and evaluates it.

`parse_test.go` is new:

<!-- source: walkthrough/sheets/tutorial/step06/parse_test.go -->
```go
package step06

import (
	"io/fs"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

type Sheet struct{ fs.FS }

var sheetType = decl.Type[Sheet]{
	Dir:         "sheet",
	Description: "A spreadsheet: one file per cell under in/sheet/, containing a number or a formula.",
}

var parse = hypercase.Lift[Sheet, *sheet.Parsed]{
	Name:        "parse",
	Description: "Parses every cell.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "Why some cell can't be parsed.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in Sheet) (*sheet.Parsed, error) {
		p, err := sheet.Parse(in)
		if err != nil {
			t.Errorf("can't parse the sheet: %v", err)
		}
		return p, err
	},
}
```

`evaluate` drops its `Corpus` and takes a `*sheet.Parsed`, and `init`
registers `sheetType` and `parse`:

<!-- source: walkthrough/sheets/tutorial/step06/evaluate_test.go -->
```go
package step06

import (
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

var project = decl.Project{UpdateVar: "SHEETS_UPDATE_GOLDEN"}

var circular = decl.Flaw{
	Name:        "circular",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

func init() {
	hypercase.Register(project, hypercase.Root("tutorial/step06"), hypercase.RootPackage(), circular, sheetType, hypercase.Own(parse), evaluate)
}

var evaluate = hypercase.Suite[*sheet.Parsed]{
	Name:        "evaluate",
	Description: "Evaluates every cell of the sheet.",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Each cell's value, one per line, in cell order.", Inputs: decl.AllInputs},
		{Pattern: "error.txt", Description: "Why the sheet can't be evaluated.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in *sheet.Parsed) {
		g, err := sheet.Resolve(in)
		if err != nil {
			if !t.Has(circular) {
				t.Errorf("can't evaluate the sheet: %v", err)
			}
			t.WriteError(err)
			return
		}
		if t.Has(circular) {
			t.Error("evaluated a circular sheet")
		}
		t.WriteFile("values.txt", g.Evaluate().Format())
	},
}

func TestCorpus(t *testing.T) { hypercase.Test(t) }
```

`negative`'s gaps line moves to `parse`, whose case is the one that fails.
`evaluate` is stopped, so it writes only its outcome, and its old sections
are deleted by hand, since an update deletes no section. After the update:

<!-- source: walkthrough/sheets/tutorial/step06/testdata/sheet/negative.txtar -->
```
A1 is a negative number.
-- in/sheet/A1 --
-3
-- gaps --
parse A negative number is valid, and parses as a number. Waits on sheets#3.
-- out/evaluate/outcome --
stopped parse
-- out/parse/error.txt --
A1: unexpected "-"
-- out/parse/failure --
can't parse the sheet: A1: unexpected "-"
-- out/parse/inputs --
error.txt
  all inputs
-- out/parse/outcome --
failed
```

With two tests, the cases form the **matrix**: one row per input, and one
outcome per test.

<!-- matrix: walkthrough/sheets/tutorial/step06 parse evaluate -->
```
input           parse               evaluate
sheet/loop      passed              passed
sheet/negative  failed (known gap)  stopped parse
sheet/prices    passed              passed
sheet/twice     passed              passed
```

## 7. Variants

Many useful inputs are a small change to another, but each input so far is
a whole archive. A **variant** is an input written as a change to another
input, its base, inside the base's archive under `variant/<name>/`: its
`in/` sections replace or add the base's files. A variant has its own
cases, and states its own flaws.

A **perturbation** makes a variant of the base input of each archive of a
corpus type, by one mechanical change. `looped` replaces a sheet's first
cell with a reference to itself, and so gives each of its variants the
flaw `circular`. Its `Jenny` makes the variant's files, through
[jenny](https://github.com/sdboyer/jenny), a library of file generators,
and its `Probe` declines an input that the change can't apply to. The
corpus type lists it, and `hypercase.Own` registers it as this package's.

`looped_test.go` is new:

<!-- source: walkthrough/sheets/tutorial/step07/looped_test.go -->
```go
package step07

import (
	"io/fs"

	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/jenny"
)

var looped = decl.Perturbation[Sheet]{
	Name:        "looped",
	Description: "The first cell, in cell order, replaced by a reference to itself, so the sheet has a cycle.",
	Gives:       []decl.Flaw{circular},
	Probe:       func(base Sheet) (why string, ok bool) { return sheet.Loopable(base) },
	Jenny: jenny.For[Sheet]().New("looped", func(base Sheet) (jenny.Files, error) {
		return files(sheet.Loop(base))
	}),
}

// files lists every file of fsys, by its path, as a jenny returns them.
func files(fsys fs.FS, err error) (jenny.Files, error) {
	if err != nil {
		return nil, err
	}
	var fl jenny.Files
	err = fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := fs.ReadFile(fsys, p)
		fl = append(fl, jenny.NewFile(p, data))
		return err
	})
	return fl, err
}
```

`sheetType`, in `parse_test.go`, lists `looped`:

<!-- source: walkthrough/sheets/tutorial/step07/parse_test.go#type -->
```go
var sheetType = decl.Type[Sheet]{
	Dir:           "sheet",
	Description:   "A spreadsheet: one file per cell under in/sheet/, containing a number or a formula.",
	Perturbations: []decl.Perturbation[Sheet]{looped},
}
```

`init`, in `evaluate_test.go`, registers it:

<!-- source: walkthrough/sheets/tutorial/step07/evaluate_test.go#register -->
```go
func init() {
	hypercase.Register(project, hypercase.Root("tutorial/step07"), hypercase.RootPackage(), circular, sheetType, hypercase.Own(parse, looped), evaluate)
}
```

`twice.txtar` gains the variant `cycle` by hand: its `about`, which
describes it, and its `flaws` and `in/` sections. The update writes
each archive's `looped` variant under `perturbation/looped/`, or, for an
archive the perturbation declines, only a `declined` section there, with
the reason. It writes each variant's cases under its prefix, such as
`variant/cycle/out/`. In `twice.txtar`:

<!-- sections: walkthrough/sheets/tutorial/step07/testdata/sheet/twice.txtar variant/cycle/about variant/cycle/flaws variant/cycle/in/ perturbation/looped/in/ -->
```
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
-- perturbation/looped/in/sheet/A1 --
=A1
```

<!-- matrix: walkthrough/sheets/tutorial/step07 parse evaluate -->
```
input                               parse               evaluate
sheet/loop                          passed              passed
sheet/loop/perturbation/looped      passed              passed
sheet/negative                      failed (known gap)  stopped parse
sheet/negative/perturbation/looped  passed              passed
sheet/prices                        passed              passed
sheet/prices/perturbation/looped    passed              passed
sheet/twice                         passed              passed
sheet/twice/variant/cycle           passed              passed
sheet/twice/perturbation/looped     passed              passed
```

## 8. A file lift

> [!NOTE]
> Names to keep: the file lift `import` and the corpus `csv`. A file
> lift's name marks where the inputs of one corpus become another's, and
> the tests past it run on both.

Sheets also come as CSV exports, and `evaluate` should run on those too,
with no sheet archive written for each. A **file lift** is a lift whose
value is files: an input of another corpus type. `import` turns the corpus
type `CSV` into a `Sheet`. Its `Run` calls a jenny with
`GenerateWith(t.Calls, in)`, which records on the case each call the jenny
makes. The update writes the lift's files into the archive under
`via/import/`, and the tests past the lift run on them. `parse` and
`evaluate` are unchanged.

`import_test.go` is new:

<!-- source: walkthrough/sheets/tutorial/step08/import_test.go -->
```go
package step08

import (
	"io/fs"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
	"github.com/sdboyer/jenny"
)

type CSV struct{ fs.FS }

var csvType = decl.Type[CSV]{
	Dir:         "csv",
	Description: "A sheet exported as CSV: one file, in/csv/sheet.csv, with one record per row of the sheet.",
}

var importer = jenny.For[CSV]().New("import", func(in CSV) (jenny.Files, error) {
	return files(sheet.ImportCSV(in, "csv/sheet.csv"))
})

var importCSV = hypercase.FileLift[CSV, Sheet]{
	Name:        "import",
	Description: "Turns each CSV field into a cell: record 1's field 2 is B1.",
	Outputs: []decl.Output{
		{Pattern: "error.txt", Description: "Why the CSV can't be imported.", Inputs: decl.AllInputs},
	},
	Product: []decl.Output{
		{Pattern: "sheet/*", Description: "One file per cell, as in a sheet's in/sheet/.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in CSV) (jenny.Files, error) {
		fl, err := importer.GenerateWith(t.Calls, in)
		if err != nil {
			t.Errorf("can't import the CSV: %v", err)
		}
		return fl, err
	},
}
```

`init`, in `evaluate_test.go`, registers `csvType` and `importCSV`:

<!-- source: walkthrough/sheets/tutorial/step08/evaluate_test.go#register -->
```go
func init() {
	hypercase.Register(project, hypercase.Root("tutorial/step08"), hypercase.RootPackage(), circular, sheetType, csvType, hypercase.Own(importCSV, parse, looped), evaluate)
}
```

`testdata/csv/prices.txtar`'s comment and `in/csv/sheet.csv` are written
by hand. The update writes the lift's files, and `evaluate`'s values from
them:

<!-- sections: walkthrough/sheets/tutorial/step08/testdata/csv/prices.txtar in/csv/sheet.csv via/import/ out/evaluate/values.txt -->
```
-- in/csv/sheet.csv --
4,6,=A1+B1
-- via/import/sheet/A1 --
4
-- via/import/sheet/B1 --
6
-- via/import/sheet/C1 --
=A1+B1
-- out/evaluate/values.txt --
A1 4
B1 6
C1 10
```

`csv/loop.txtar` states `circular`, as `sheet/loop.txtar` does. `import`
consumes CSV inputs alone, so a sheet input has no `import` case, shown as
`-`:

<!-- matrix: walkthrough/sheets/tutorial/step08 import parse evaluate -->
```
input                               import  parse               evaluate
csv/loop                            passed  passed              passed
csv/prices                          passed  passed              passed
sheet/loop                          -       passed              passed
sheet/loop/perturbation/looped      -       passed              passed
sheet/negative                      -       failed (known gap)  stopped parse
sheet/negative/perturbation/looped  -       passed              passed
sheet/prices                        -       passed              passed
sheet/prices/perturbation/looped    -       passed              passed
sheet/twice                         -       passed              passed
sheet/twice/variant/cycle           -       passed              passed
sheet/twice/perturbation/looped     -       passed              passed
```

# Part 2: Reading the matrix

Each step reads the matrix, or a change to it.

## 9. Reading a change

A change to the code can move many cases at once, across many archives,
and a diff of the archives lists them by path. `hypercase report` reads
the corpus at two git revisions, and lists what changed in ranks: cases
whose outcome changed first, then cases that disappeared, then cases whose
files changed alone, then cases that appeared. It writes an HTML page, or
with `--format text`, plain text, or with `--format markdown`, a comment
for a pull or merge request.

The change fixes the known gap of step 5. `sheet.Parse` reads `-3` as a
number, and `negative.txtar` loses its gaps line. It loses `parse`'s
`error.txt` and `failure` too, by hand, since an update deletes no
section. On the branch, after the update and a commit, from
`walkthrough/sheets/tutorial/step09`:

```sh
hypercase report "$(git merge-base main HEAD)" HEAD > report.html
hypercase report --format text "$(git merge-base main HEAD)" HEAD
```

The text:

<!-- source: walkthrough/sheets/tutorial/step09/testdata/report.txt -->
```
outcome changed
  sheet/negative evaluate: stopped parse -> passed; reads circular
    values.txt added
  sheet/negative parse: failed -> passed
    error.txt removed
    failure removed
```

The page shows the same changes, and under `parse`'s, the gaps line the
change removed, as the known gap it closed.

Its `report_test.go` makes the two revisions in a scratch repository and
runs the report, so the text above and the page, `testdata/report.html`,
come from real revisions.

## 10. A hypothesis

> [!NOTE]
> Names to keep: the hypothesis `parse-ignores-cycles`. A hypothesis
> states a claim about many cases at once, and a change that breaks it
> shows under its name.

A test checks each case on its own. Some claims are about many cases at
once: parse accepts a sheet with a cycle as it accepts one without, since
finding a cycle is `evaluate`'s work. A **hypothesis** states such a
claim. It names a **property**, a fact about an input, and predicts the
outcome of a test's cases for the inputs that have the property, which
are P, and for those that have its opposite, which are anti-P.

A property is not a flaw. A flaw is what a test reads with `t.Has`, to
know what to expect of a case; a property is what a hypothesis classifies
inputs by, and no test reads it. `cyclic_test.go` is new:

<!-- source: walkthrough/sheets/tutorial/step10/cyclic_test.go -->
```go
package step10

import (
	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
)

var cyclic = decl.Property{
	Name:        "cyclic",
	Description: "Some cell's formula refers back to itself, directly or through other cells.",
}

var parseIgnoresCycles = hypercase.Hypothesis{
	Name:        "parse-ignores-cycles",
	Description: "parse accepts a sheet with a cycle as it accepts one without: finding a cycle is evaluate's work.",
	Property:    cyclic,
	Predictions: []hypercase.Prediction{
		{Test: "parse", P: "passed", AntiP: "passed"},
	},
}
```

An outcome is written as the outcome file's lines joined by `; `, with no
`reads` line. `init` registers `cyclic` and owns the hypothesis:

<!-- source: walkthrough/sheets/tutorial/step10/evaluate_test.go#register -->
```go
func init() {
	hypercase.Register(project, hypercase.Root("tutorial/step10"), hypercase.RootPackage(), circular, cyclic, sheetType, csvType, hypercase.Own(importCSV, parse, looped, parseIgnoresCycles), evaluate)
}
```

An archive states the property by hand in a `properties` section: `cyclic`
for P, `anti cyclic` for anti-P. `loop.txtar` states `cyclic`,
`negative.txtar` states `anti cyclic`, and `twice.txtar` states `anti
cyclic`, which its variant `cycle` replaces with its own:

<!-- sections: walkthrough/sheets/tutorial/step10/testdata/sheet/twice.txtar properties variant/cycle/properties -->
```
-- properties --
anti cyclic
-- variant/cycle/properties --
cyclic
```

The update evaluates the hypothesis once the cases have run, and writes
its findings to `testdata/checks/parse-ignores-cycles.txt`: one line for
each input, with its polarity and where it came from, and one for each case
that breaks a prediction. An input that states nothing is unclassified,
and nothing is predicted of it. `negative`'s parse still fails, the known
gap of step 5, which breaks the prediction:

<!-- source: walkthrough/sheets/tutorial/step10/testdata/checks/parse-ignores-cycles.txt -->
```
polarity csv/loop: unclassified
polarity csv/prices: unclassified
polarity sheet/loop/perturbation/looped: unclassified
polarity sheet/loop: P, stated
polarity sheet/negative/perturbation/looped: unclassified
polarity sheet/negative: anti-P, stated
polarity sheet/prices/perturbation/looped: unclassified
polarity sheet/prices: unclassified
polarity sheet/twice/perturbation/looped: unclassified
polarity sheet/twice/variant/cycle: P, stated
polarity sheet/twice: anti-P, stated
violation sheet/negative parse: predicted "passed" for anti-P, stated; committed "failed" (known gap: sheet/negative parse)
```

The findings are a golden. A change that breaks the claim shows as lines
added to the file. Step 9's report lists the checks whose findings
changed, a hypothesis among them, under `findings changed`, before the
ranked cases. Over step 9's change, which closes the known gap, the
violation goes:

<!-- source: walkthrough/sheets/tutorial/step10/testdata/report.txt -->
```
findings changed
  tutorial/step10 parse-ignores-cycles
    - violation sheet/negative parse: predicted "passed" for anti-P, stated; committed "failed" (known gap: sheet/negative parse)
outcome changed
  sheet/negative evaluate: stopped parse -> passed; reads circular
    values.txt added
  sheet/negative parse: failed -> passed
    error.txt removed
    failure removed
```
