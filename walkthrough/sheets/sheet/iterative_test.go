package sheet_test

import (
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

// The two evaluators give the same table for every sheet, and the same
// error: EvalCellsFS orders the cells and then computes them, and
// EvalCellsIterativeFS computes them in passes.
func TestEvalCellsIterative(t *testing.T) {
	table := func(a1, b1, a2, b2 string) string {
		row := func(name, a, b string) string {
			return name + " | " + a + strings.Repeat(" ", 7-len(a)) + " | " + b + strings.Repeat(" ", 7-len(b)) + " |\n"
		}
		return "  |    A    |    B    |\n--+---------+---------+\n" + row("1", a1, b1) + row("2", a2, b2)
	}
	tests := []struct {
		name  string
		cells map[string]string
		want  string // the table, or describe when the sheet has no values
	}{
		{"empty", map[string]string{}, table("", "", "", "")},
		{"numbers", map[string]string{"A1": "4", "B2": "2.50"}, table("4", "", "", "2.5")},
		{"twice", map[string]string{"A1": "=B1*2", "B1": "3"}, table("6", "3", "", "")},
		{"a pass per cell", map[string]string{"A1": "=B1+1", "B1": "=A2+1", "A2": "=B2+1", "B2": "1"}, table("4", "3", "2", "1")},
		{"one pass", map[string]string{"A1": "1", "B1": "=A1+1", "A2": "=B1+1", "B2": "=A2+1"}, table("1", "2", "3", "4")},
		{"shared", map[string]string{"A1": "=B2", "B1": "=B2", "A2": "=A1+B1", "B2": "1"}, table("1", "1", "2", "1")},
		{"repeated reference", map[string]string{"A1": "=B1*B1", "B1": "3"}, table("9", "3", "", "")},
		{"a cell off the table", map[string]string{"A1": "=C1+1", "C1": "=D1*2", "D1": "5"}, table("11", "", "", "")},
		{"division by zero passes through", map[string]string{"A1": "=1/0", "B1": "=A1*0+1"}, table("#DIV/0!", "#DIV/0!", "", "")},
		{"left fault wins", map[string]string{"A1": "=1/0", "B1": "=" + bigNumber + "*10", "A2": "=A1+B1", "B2": "=B1+A1"},
			table("#DIV/0!", "#NUM!", "#DIV/0!", "#NUM!")},
		{"negative zero", map[string]string{"A1": "=(0-1)*0"}, table("0", "", "", "")},

		{"loop", map[string]string{"A1": "=B1", "B1": "=A1"},
			"S201 A1 -> B1 -> A1: cycle @A1 cells/A1:1 @B1 cells/B1:1"},
		{"self", map[string]string{"A1": "=A1"}, "S201 A1 -> A1: cycle @A1 cells/A1:1"},
		{"cycle past a cell", map[string]string{"A1": "=B1", "B1": "=A2", "A2": "=B1*2"},
			"S201 B1 -> A2 -> B1: cycle @B1 cells/B1:1 @A2 cells/A2:1"},
		{"cycle starts at its first cell", map[string]string{"A1": "=A2", "A2": "=B1", "B1": "=A2"},
			"S201 B1 -> A2 -> B1: cycle @B1 cells/B1:1 @A2 cells/A2:1"},
		{"the first of two cycles", map[string]string{"A1": "=B1", "B1": "=A1", "A2": "=B2", "B2": "=A2"},
			"S201 A1 -> B1 -> A1: cycle @A1 cells/A1:1 @B1 cells/B1:1"},
		{"cycle past a reference with a value", map[string]string{"A1": "=B2+B1", "B1": "=B1", "B2": "1"},
			"S201 B1 -> B1: cycle @B1 cells/B1:1"},
		{"the cycle of the first reference", map[string]string{"A1": "=A2+B1", "B1": "=B1", "A2": "=A2"},
			"S201 A2 -> A2: cycle @A2 cells/A2:1"},
		{"cycle with cells that have values", map[string]string{"A1": "1", "B1": "=A1+A2", "A2": "=B2", "B2": "=B1"},
			"S201 B1 -> A2 -> B2 -> B1: cycle @B1 cells/B1:1 @A2 cells/A2:1 @B2 cells/B2:1"},
		{"dangling", map[string]string{"A1": "=B1*2"}, "S202 A1: B1 doesn't exist @A1 cells/A1:1"},
		{"dangling before cycle", map[string]string{"A1": "=A1", "B1": "=A2"}, "S202 B1: A2 doesn't exist @B1 cells/B1:1"},
		{"malformed", map[string]string{"A1": "=B1 +"}, "S101 A1: unexpected end of formula @A1 cells/A1:1"},
	}
	evaluators := []struct {
		name string
		eval func(fsys fstest.MapFS) ([]byte, error)
	}{
		{"EvalCellsFS", func(fsys fstest.MapFS) ([]byte, error) { return sheet.EvalCellsFS(fsys) }},
		{"EvalCellsIterativeFS", func(fsys fstest.MapFS) ([]byte, error) { return sheet.EvalCellsIterativeFS(fsys) }},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			fsys := fstest.MapFS{}
			for name, data := range tt.cells {
				fsys["cells/"+name] = &fstest.MapFile{Data: []byte(data)}
			}
			for _, e := range evaluators {
				out, err := e.eval(fsys)
				got := string(out)
				if err != nil {
					got = describe(t, fsys, err)
				}
				if got != tt.want {
					t.Errorf("%s:\ngot:\n%s\nwant:\n%s", e.name, got, tt.want)
				}
			}
		})
	}
}
