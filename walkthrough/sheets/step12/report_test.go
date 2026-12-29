package step12

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step12/sheetcorpus"
)

// step is this corpus root, and the branch's change: six changes. Each of the
// first three moves cases of one rank or two, as at step 9. The last three
// move what step 11 adds to the report: input lines, ranges alone, and
// findings. Two updates write the corpus root, for the toy as copied and
// for the change, as the normal run after them shows: the hypothesis
// circular predicts format's outcomes, which step12/format writes, so its
// findings can take the second.
var step = reporttest.Step{
	Dir:       "step12",
	UpdateVar: sheetcorpus.Project.UpdateVar,
	Read: []string{
		":(glob)testdata/hypercase/*/step12/**",
		":(glob)testdata/hypercase/*/step12~*/**",
		":(glob)step12/**/*_test.go",
		":(glob)step12/testdata/*/*.txtar",
	},
	Packages: "./step12/...",
	Updates:  2,
	Prepare:  stale,
	Change: []reporttest.Edit{
		// calc gains a classifier, which refines the outcome of each case
		// where calc warns: outcome changed.
		{Path: "step12/cli/corpus_test.go", Old: calcRun, New: calcRun + warned},
		// blank is renamed empty, and its files in the harness
		// directories go: the cases of blank disappear, and the cases of
		// empty appear.
		{Path: "step12/testdata/sheet/blank.txtar", To: "step12/testdata/sheet/empty.txtar"},
		{Path: "testdata/hypercase/go/step12/sheet/blank", Delete: true},
		{Path: "testdata/hypercase/go/step12~cli/sheet/blank", Delete: true},
		{Path: "testdata/hypercase/go/step12~format/sheet/blank", Delete: true},
		// A file that is not a cell is worded otherwise, under the same
		// outcome: bytes changed.
		{Path: "sheet/sheet.go", Old: `"%s: not a cell name"`, New: `"%s: not the name of a cell"`},
		// wrapped's A1 becomes a formula the export wraps onto a second
		// line, as it wraps B1: import's A1 and the CSV lines it comes from
		// change, and B1 moves down a line while its file doesn't. The
		// sheet's first cell of more than one line is A1 now, so each error
		// points there.
		{Path: "step12/testdata/csv/wrapped.txtar",
			Old: "A price and a formula the export wrapped onto a second line, in a quoted field.\n-- in/csv/wrapped.csv --\n4,\"=A1*\n2\"\n",
			New: "Two formulas the export wrapped onto a second line each, in quoted fields.\n-- in/csv/wrapped.csv --\n\"=1+\n3\",\"=A1*\n2\"\n"},
		// twice's variant cycle writes out A1 too, as the base has it: its
		// cases' files don't change, and each range that named the base's
		// A1 names the variant's, so they change their ranges alone.
		{Path: "step12/testdata/sheet/twice.txtar", Old: "-- variant/cycle/in/sheet/B1 --\n", New: "-- variant/cycle/in/sheet/A1 --\n=B1*2\n-- variant/cycle/in/sheet/B1 --\n"},
		// The importer's code for a field past the last column or row is
		// renumbered: past-xfd's import errs under the new code, and the
		// findings of codes trade the old code for the new.
		{Path: "sheet/error.go", Old: `codeTooLarge     = "C103"`, New: `codeTooLarge     = "C104"`},
	},
}

// TestReport runs hypercase report over the change, as reporttest.Step's
// Report describes. The scratch commits also contain the corpus root's
// archives and its packages' harness directories: their registries, their
// cases' files and their corpus checks' findings.
// The test makes a case of the copy stale, to show that main's update
// rewrites it.
func TestReport(t *testing.T) { step.Report(t) }

// stale makes a case of the copy differ from what the code writes for it:
// it writes prices' calc stdout.txt, in the harness directory of
// step12/cli, the package whose update writes it, as the line stale alone,
// as a run before can leave a file. The update before main's commit
// rewrites it, so the report shows no change in it.
func stale(t *testing.T, repo string) {
	t.Helper()
	p := filepath.Join(repo, "testdata", "hypercase", "go", "step12~cli", "sheet", "prices", "out", "calc", "stdout.txt")
	if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(p, []byte("stale\n"), 0o644); err != nil {
		t.Fatal(err)
	}
}

const calcRun = `	Run: func(t *hypercase.T, in sheetcorpus.Sheet) {
		err := sheet.Calc(in, t.Stdout(), t.Stderr())
		if err != nil {
			t.WriteError(err)
		}
		switch bad := t.Has(sheetcorpus.Malformed, sheetcorpus.Circular, sheetcorpus.Dangling); {
		case err != nil && !bad:
			t.Errorf("calc failed: %v", err)
		case err == nil && bad:
			t.Error("calc ran a sheet it can't compute")
		}
	},
`

const warned = `	Classifier: hypercase.Classifier[sheetcorpus.Sheet]{
		Name:        "warned",
		Description: "Adds warned when calc writes a warning.",
		Classify: func(in sheetcorpus.Sheet, got hypercase.Result) (string, error) {
			if len(got.File("stderr.txt")) > 0 {
				return "warned", nil
			}
			return "", nil
		},
	},
`

// TestCommit: a commit contains go.mod, the packages' harness directories,
// with their registries, their cases' files and the corpus checks'
// findings, the packages' _test.go files and the archives, and none of the
// rest of the toy: its other Go source and the report's own goldens.
func TestCommit(t *testing.T) {
	step.Commit(t, []string{
		"go.mod",
		"sheet/sheet.go",
		"internal/reporttest/reporttest.go",
		"step12/corpus_test.go",
		"step12/cli/corpus_test.go",
		"testdata/hypercase/go/step12/registry.json",
		"testdata/hypercase/go/step12~cli/registry.json",
		"testdata/hypercase/go/step12/checks/circular.txt",
		"testdata/hypercase/go/step12/checks/codes.txt",
		"testdata/hypercase/go/step12~cli/sheet/notes/out/calc/outcome",
		"step12/testdata/report.txt",
		"step12/testdata/sheet/notes.txtar",
	}, "go.mod\nstep12/cli/corpus_test.go\nstep12/corpus_test.go\nstep12/testdata/sheet/notes.txtar\ntestdata/hypercase/go/step12/checks/circular.txt\ntestdata/hypercase/go/step12/checks/codes.txt\ntestdata/hypercase/go/step12/registry.json\ntestdata/hypercase/go/step12~cli/registry.json\ntestdata/hypercase/go/step12~cli/sheet/notes/out/calc/outcome\n")
}
