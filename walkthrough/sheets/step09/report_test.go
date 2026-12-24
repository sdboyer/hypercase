package step09

import (
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest"
	"github.com/sdboyer/hypercase/walkthrough/sheets/step09/sheetcorpus"
)

// step is this corpus root, and the branch's change: three edits, each of
// which moves cases of one rank or two. One update writes the corpus root,
// since neither the toy as copied nor the change moves a code that the
// corpus check codes counts, so its findings don't depend on which package
// writes first.
var step = reporttest.Step{
	Dir:       "step09",
	UpdateVar: sheetcorpus.Project.UpdateVar,
	Read: []string{
		":(glob)testdata/hypercase/*/step09.json",
		":(glob)testdata/hypercase/*/step09~*.json",
		":(glob)step09/**/*_test.go",
		":(glob)step09/testdata/*/*.txtar",
		":(glob)step09/**/testdata/checks/*",
	},
	Packages: "./step09/...",
	Prepare:  stale,
	Change: []reporttest.Edit{
		// calc gains a classifier, which refines the outcome of each case
		// where calc warns: outcome changed.
		{Path: "step09/cli/corpus_test.go", Old: calcRun, New: calcRun + warned},
		// blank is renamed empty: the cases of blank disappear, and the
		// cases of empty appear.
		{Path: "step09/testdata/sheet/blank.txtar", To: "step09/testdata/sheet/empty.txtar"},
		// A file that is not a cell is worded otherwise, under the same
		// outcome: bytes changed.
		{Path: "sheet/sheet.go", Old: `"%s: not a cell name"`, New: `"%s: not the name of a cell"`},
	},
}

// TestReport runs hypercase report over the change, as reporttest.Step's
// Report describes. The scratch commits also contain the corpus root's
// archives, its packages' registries and their corpus checks' findings.
// The test makes a case of the copy stale, as a copy taken in the module's
// update can find it, to show that main's update rewrites it.
func TestReport(t *testing.T) { step.Report(t) }

// stale makes a case of the copy differ from what the code writes for it, as
// a copy taken in the module's update can find a case the update has yet to
// rewrite: it puts a line before whatever prices' calc stdout.txt contains.
// In the update after a strip, the copy can be taken before step09/cli, the
// package that writes the section, has written it back, so where the copy
// has no such section, stale adds it in its place, with that line alone.
// The update before main's commit rewrites it, so the report shows no change
// in it.
func stale(t *testing.T, repo string) {
	t.Helper()
	const section = "out/calc/go/stdout.txt"
	p := filepath.Join(repo, "step09", "testdata", "sheet", "prices.txtar")
	data, err := os.ReadFile(p)
	if err != nil {
		t.Fatal(err)
	}
	a := archive.Parse(data)
	i := slices.IndexFunc(a.Sections, func(s archive.Section) bool { return s.Name == section })
	if i < 0 {
		a.Sections = append(a.Sections, archive.Section{Name: section})
		i = len(a.Sections) - 1
	}
	a.Sections[i].Data = append([]byte("stale\n"), a.Sections[i].Data...)
	if err := archive.Write(p, a.Place()); err != nil {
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

// TestCommit: a commit contains go.mod, the registries, their packages'
// _test.go files, the archives and the corpus check's findings, and none
// of the rest of the toy: its other Go source and the report's own
// goldens.
func TestCommit(t *testing.T) {
	step.Commit(t, []string{
		"go.mod",
		"sheet/sheet.go",
		"internal/reporttest/reporttest.go",
		"step09/corpus_test.go",
		"step09/cli/corpus_test.go",
		"testdata/hypercase/go/step09.json",
		"testdata/hypercase/go/step09~cli.json",
		"step09/testdata/checks/codes.txt",
		"step09/testdata/report.txt",
		"step09/testdata/sheet/notes.txtar",
	}, "go.mod\nstep09/cli/corpus_test.go\nstep09/corpus_test.go\nstep09/testdata/checks/codes.txt\nstep09/testdata/sheet/notes.txtar\ntestdata/hypercase/go/step09.json\ntestdata/hypercase/go/step09~cli.json\n")
}
