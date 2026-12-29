package step10

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step10/sheetcorpus"
)

// step is this corpus root, and the branch's change: three changes, each of
// which moves cases of one rank or two. Two updates write the corpus root:
// stale writes a file in step10/cli's harness directory before the first,
// which has no registry until step10/cli's update writes one, so the corpus
// check codes can find the registries refused, and skip, in the first.
var step = reporttest.Step{
	Dir:       "step10",
	UpdateVar: sheetcorpus.Project.UpdateVar,
	Read: []string{
		":(glob)testdata/hypercase/*/step10/**",
		":(glob)testdata/hypercase/*/step10~*/**",
		":(glob)step10/**/*_test.go",
		":(glob)step10/testdata/*/*.txtar",
	},
	Packages: "./step10/...",
	Updates:  2,
	Prepare:  stale,
	Change: []reporttest.Edit{
		// calc gains a classifier, which refines the outcome of each case
		// where calc warns: outcome changed.
		{Path: "step10/cli/corpus_test.go", Old: calcRun, New: calcRun + warned},
		// blank is renamed empty, and its files in the harness
		// directories go: the cases of blank disappear, and the cases of
		// empty appear.
		{Path: "step10/testdata/sheet/blank.txtar", To: "step10/testdata/sheet/empty.txtar"},
		{Path: "testdata/hypercase/go/step10/sheet/blank", Delete: true},
		{Path: "testdata/hypercase/go/step10~cli/sheet/blank", Delete: true},
		{Path: "testdata/hypercase/go/step10~format/sheet/blank", Delete: true},
		// A file that is not a cell is worded otherwise, under the same
		// outcome: bytes changed.
		{Path: "sheet/sheet.go", Old: `"%s: not a cell name"`, New: `"%s: not the name of a cell"`},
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
// step10/cli, the package whose update writes it, as the line stale alone,
// as a run before can leave a file. The update before main's commit
// rewrites it, so the report shows no change in it.
func stale(t *testing.T, repo string) {
	t.Helper()
	p := filepath.Join(repo, "testdata", "hypercase", "go", "step10~cli", "sheet", "prices", "out", "calc", "stdout.txt")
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
		"step10/corpus_test.go",
		"step10/cli/corpus_test.go",
		"testdata/hypercase/go/step10/registry.json",
		"testdata/hypercase/go/step10~cli/registry.json",
		"testdata/hypercase/go/step10/checks/codes.txt",
		"testdata/hypercase/go/step10~cli/sheet/notes/out/calc/outcome",
		"step10/testdata/report.txt",
		"step10/testdata/sheet/notes.txtar",
	}, "go.mod\nstep10/cli/corpus_test.go\nstep10/corpus_test.go\nstep10/testdata/sheet/notes.txtar\ntestdata/hypercase/go/step10/checks/codes.txt\ntestdata/hypercase/go/step10/registry.json\ntestdata/hypercase/go/step10~cli/registry.json\ntestdata/hypercase/go/step10~cli/sheet/notes/out/calc/outcome\n")
}
