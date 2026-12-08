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
