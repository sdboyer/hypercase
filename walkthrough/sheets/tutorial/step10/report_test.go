package step10

import (
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/internal/reporttest"
)

// step is this corpus root, and the branch's change, which closes the known
// gap of negative's parse case: the sheet package parses a negative number,
// and the gaps line that marks the case goes, with the error.txt and failure
// the case no longer writes, which no update deletes. One update writes the
// corpus root, since one package writes it.
var step = reporttest.Step{
	Dir:       "tutorial/step10",
	UpdateVar: project.UpdateVar,
	Read: []string{
		"tutorial/step10/testdata/hypercase.json",
		":(glob)tutorial/step10/testdata/*/*.txtar",
		":(glob)tutorial/step10/testdata/checks/*",
	},
	Packages: "./tutorial/step10",
	Change: []reporttest.Edit{
		{
			Path: "sheet/sheet.go",
			Old:  "\tcase toks[0].kind != tNumber:\n",
			New: "\tcase len(toks) == 2 && toks[0].text == \"-\" && toks[1].kind == tNumber:\n" +
				"\t\tc.value, bad = parseNumber(\"-\" + toks[1].text)\n" +
				"\tcase toks[0].kind != tNumber:\n",
		},
		{
			Path: "tutorial/step10/testdata/sheet/negative.txtar",
			Old:  "-- gaps --\nparse A negative number is valid, and parses as a number. Waits on sheets#3.\n",
		},
		{
			Path: "tutorial/step10/testdata/sheet/negative.txtar",
			Old:  "-- out/parse/error.txt --\nA1: unexpected \"-\"\n-- out/parse/failure --\ncan't parse the sheet: A1: unexpected \"-\"\n",
		},
	},
}

// TestReport runs hypercase report over the change, as reporttest.Step's
// Report describes.
func TestReport(t *testing.T) { step.Report(t) }

// TestCommit: a commit contains go.mod, the registry, the archives and the
// hypothesis's findings, and none of the rest of the toy: its Go source and
// the report's own goldens.
func TestCommit(t *testing.T) {
	step.Commit(t, []string{
		"go.mod",
		"sheet/sheet.go",
		"tutorial/step10/evaluate_test.go",
		"tutorial/step10/testdata/checks/parse-ignores-cycles.txt",
		"tutorial/step10/testdata/csv/prices.txtar",
		"tutorial/step10/testdata/hypercase.json",
		"tutorial/step10/testdata/report.txt",
		"tutorial/step10/testdata/sheet/negative.txtar",
	}, "go.mod\ntutorial/step10/testdata/checks/parse-ignores-cycles.txt\ntutorial/step10/testdata/csv/prices.txtar\ntutorial/step10/testdata/hypercase.json\ntutorial/step10/testdata/sheet/negative.txtar\n")
}
