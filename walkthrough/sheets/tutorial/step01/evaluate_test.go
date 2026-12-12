package step01

import (
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/walkthrough/sheets/sheet"
)

func TestEvaluate(t *testing.T) {
	tests := []struct {
		name string
		in   string
		out  string
	}{
		{
			name: "twice",
			in: `
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
`,
			out: `
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |
`,
		},
		{
			name: "prices",
			in: `
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | =A1+B1  |         |
`,
			out: `
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | 10      |         |
`,
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := sheet.EvalTable(tt.in)
			if err != nil {
				t.Fatal(err)
			}
			want := strings.TrimPrefix(tt.out, "\n")
			if got != want {
				t.Errorf("got:\n%s\nwant:\n%s", got, want)
			}
		})
	}
}
