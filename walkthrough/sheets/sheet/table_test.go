package sheet

import (
	"io/fs"
	"strings"
	"testing"
	"testing/fstest"
)

func TestEvalTable(t *testing.T) {
	in := `
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
`
	want := strings.TrimPrefix(`
  |    A    |    B    |
--+---------+---------+
1 | 6       | 3       |
2 |         |         |
`, "\n")
	got, err := EvalTable(in)
	if err != nil {
		t.Fatal(err)
	}
	if got != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
}

func TestParseAndEvalCellsFS(t *testing.T) {
	table := strings.TrimPrefix(`
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | =A1+B1  |         |
`, "\n")
	src := fstest.MapFS{"sheet/table.txt": &fstest.MapFile{Data: []byte(table)}}
	cells, err := ParseTableFS(src)
	if err != nil {
		t.Fatal(err)
	}
	for name, want := range map[string]string{
		"cells/A1": "4\n",
		"cells/B1": "6\n",
		"cells/A2": "=A1+B1\n",
	} {
		got, err := fs.ReadFile(cells, name)
		if err != nil {
			t.Fatalf("%s: %v", name, err)
		}
		if string(got) != want {
			t.Errorf("%s = %q, want %q", name, got, want)
		}
	}
	got, err := EvalCellsFS(cells)
	if err != nil {
		t.Fatal(err)
	}
	want := strings.TrimPrefix(`
  |    A    |    B    |
--+---------+---------+
1 | 4       | 6       |
2 | 10      |         |
`, "\n")
	if string(got) != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
}

func TestLoopTable(t *testing.T) {
	table := strings.TrimPrefix(`
  |    A    |    B    |
--+---------+---------+
1 | =B1*2   | 3       |
2 |         |         |
`, "\n")
	src := fstest.MapFS{"sheet/table.txt": &fstest.MapFile{Data: []byte(table)}}
	if why, ok := LoopableTable(src); !ok {
		t.Fatalf("LoopableTable declined: %s", why)
	}
	looped, err := LoopTable(src)
	if err != nil {
		t.Fatal(err)
	}
	got, err := fs.ReadFile(looped, "sheet/table.txt")
	if err != nil {
		t.Fatal(err)
	}
	want := strings.TrimPrefix(`
  |    A    |    B    |
--+---------+---------+
1 | =A1     | 3       |
2 |         |         |
`, "\n")
	if string(got) != want {
		t.Errorf("got:\n%s\nwant:\n%s", got, want)
	}
	if why, ok := LoopableTable(looped); ok || why != "A1 already refers to itself" {
		t.Errorf("LoopableTable(looped) = (%q, %v), want declined", why, ok)
	}
}

func TestEmptyTableRoundTrip(t *testing.T) {
	empty := strings.TrimPrefix(`
  |    A    |    B    |
--+---------+---------+
1 |         |         |
2 |         |         |
`, "\n")
	src := fstest.MapFS{"sheet/table.txt": &fstest.MapFile{Data: []byte(empty)}}
	got, err := EvalTableFS(src)
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != empty {
		t.Errorf("EvalTableFS(empty) =\n%s\nwant:\n%s", got, empty)
	}
	cells, err := ParseTableFS(src)
	if err != nil {
		t.Fatal(err)
	}
	got, err = EvalCellsFS(cells)
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != empty {
		t.Errorf("EvalCellsFS(empty) =\n%s\nwant:\n%s", got, empty)
	}
}

func TestTableErrors(t *testing.T) {
	for _, tc := range []struct {
		name  string
		table string
	}{
		{"too short", "  | A | B |\n--+---+---+\n"},
		{"missing separator", "  | A | B |\n1 | 1 | 2 |\n2 |   |   |\n"},
		{"duplicate column", "  | A | A |\n--+---+---+\n1 | 1 | 2 |\n"},
		{"duplicate row", "  | A | B |\n--+---+---+\n1 | 1 | 2 |\n1 | 3 | 4 |\n"},
		{"wrong column count", "  | A | B |\n--+---+---+\n1 | 1 |\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, err := EvalTable(tc.table); err == nil {
				t.Errorf("EvalTable(%s) succeeded, want error", tc.name)
			}
		})
	}
	// Trailing whitespace and CRLF are accepted.
	crlf := "  |    A    |    B    |  \r\n--+---------+---------+\r\n1 | 3       | =A1*2   | \r\n2 |         |         |\r\n"
	got, err := EvalTable(crlf)
	if err != nil {
		t.Fatalf("CRLF table failed: %v", err)
	}
	if !strings.Contains(got, "1 | 3       | 6       |") {
		t.Errorf("unexpected CRLF output:\n%s", got)
	}
}
