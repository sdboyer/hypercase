package step11

import (
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
)

// step describes this step's corpus root to reporttest.
var step = reporttest.Step{
	Dir:       "tutorial/step11",
	UpdateVar: tutorial.Project.UpdateVar,
	Packages:  "./tutorial/step11",
}

// TestDiffers shows what happens when the two evaluators disagree. It
// copies the toy into a temporary directory and changes the second
// evaluator so that, for a sheet with a cycle, it reports every cell it
// could not evaluate instead of only the cells on the cycle. It then
// records the output of two test runs in that copy:
//
//   - a normal run, where two evaluate-iterative hypercases fail because their
//     error.txt no longer matches the committed one
//     (testdata/differs-run.txt);
//   - an update, which rewrites those files and then fails on the cross-check
//     evaluators-agree (testdata/differs-update.txt).
func TestDiffers(t *testing.T) {
	step.Fails(t, "testdata/differs-run.txt", "testdata/differs-update.txt", []reporttest.Edit{{
		Path: "sheet/iterative.go",
		Old:  "\treturn nil, cycleError(walk[slices.Index(walk, c):])\n",
		New:  "\treturn nil, cycleError(slices.DeleteFunc(slices.Clone(p.cells), func(c *cell) bool { return valued(c.name) }))\n",
	}})
}
