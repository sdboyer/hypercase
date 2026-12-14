package step10

import (
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest"
	"github.com/sdboyer/hypercase/walkthrough/sheets/tutorial"
)

// step is this corpus root.
var step = reporttest.Step{
	Dir:       "tutorial/step10",
	UpdateVar: tutorial.Project.UpdateVar,
	Packages:  "./tutorial/step10",
}

// TestDiffers: with the second evaluator reporting every cell it can't
// compute as the cycle, where the first reports the cells on the cycle, a
// normal run fails the cases of by-passes whose sheets have a cell off the
// cycle that refers to one on it, each on its own committed error.txt; and
// an update, which rewrites those files, fails on evaluators-agree, which
// names each input the two tests then differ on. testdata/differs-run.txt
// is what the normal run reports, and testdata/differs-update.txt the
// update.
func TestDiffers(t *testing.T) {
	step.Fails(t, "testdata/differs-run.txt", "testdata/differs-update.txt", []reporttest.Edit{{
		Path: "sheet/passes.go",
		Old:  "\treturn nil, cycleError(walk[slices.Index(walk, c):])\n",
		New:  "\treturn nil, cycleError(slices.DeleteFunc(slices.Clone(p.cells), func(c *cell) bool { return valued(c.name) }))\n",
	}})
}
