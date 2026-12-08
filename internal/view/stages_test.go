package view

import (
	"fmt"
	"reflect"
	"slices"
	"testing"
)

// The archive of the layouts model.
const layoutA = "testdata/sheet/divide.txtar"

// layouts is a model of a sheets project whose paths pass each kind of
// stage. parse is a value lift from Sheet to Parsed, which writes a
// rendering of its product, parsed.txt; layout a file lift from Parsed to
// Grid, whose product is grid.txt; render a suite of Grid, through layout
// and parse, and format one of Parsed, through parse. divide has a
// hand-written variant, wide, which replaces B1 and adds D1.
func layouts() *Model {
	cell := func(col string, files []string, product []string, maps ...Map) Cell {
		return Cell{Column: col, Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: files, Product: product, Inputs: maps}
	}
	in := func(section string, start, end int) Range { return Range{Section: section, Start: start, End: end} }
	path := func(lifts ...string) []Path { return []Path{{Corpus: "sheet", Lifts: append([]string{}, lifts...)}} }
	return &Model{
		Format:   12,
		Packages: []Package{{Dir: "sheets", Format: 12}},
		Types:    []Type{{ID: "Sheet", Corpus: "sheet"}, {ID: "Parsed", Depth: 1}, {ID: "Grid", Depth: 2}},
		Columns: []Column{
			{Name: "format", Kind: Suite, Consumes: "Parsed", Corpora: []string{"sheet"}, Paths: path("parse")},
			{Name: "layout", Kind: Lift, From: "Parsed", To: "Grid", File: true, Corpora: []string{"sheet"}, Paths: path("parse")},
			{Name: "parse", Kind: Lift, From: "Sheet", To: "Parsed", Corpora: []string{"sheet"}, Paths: path()},
			{Name: "render", Kind: Suite, Consumes: "Grid", Corpora: []string{"sheet"}, Paths: path("layout", "parse")},
		},
		Corpora: []Corpus{{
			Name: "sheet", Type: "Sheet", Perturbations: []Perturbation{},
			Columns: []string{"parse", "layout", "format", "render"},
			Rows: []Row{
				{Case: "sheet/divide", Archive: layoutA, Kind: Base, Properties: []Stated{}, Cells: []Cell{
					cell("parse", []string{"parsed.txt"}, []string{}, Map{Path: "parsed.txt", Ranges: []Range{in("in/sheet/A1", 1, 1), in("in/sheet/B1", 1, 1), in("in/sheet/C1", 1, 1)}}),
					cell("layout", []string{}, []string{"grid.txt"}, Map{Path: "via/layout/grid.txt", Ranges: []Range{in("in/sheet/A1", 1, 1), in("in/sheet/B1", 0, 0)}}),
					cell("format", []string{"formulas.txt"}, []string{}, Map{Path: "formulas.txt", Ranges: []Range{in("in/sheet/A1", 1, 1), {Section: "in/sheet/A1", Start: 4, End: 4, Bad: "the section has 1 line"}}}),
					cell("render", []string{"page.txt"}, []string{}, Map{Path: "page.txt", Ranges: []Range{in("via/layout/grid.txt", 2, 2)}}),
				}},
				{Case: "sheet/divide/variant/wide", Archive: layoutA, Prefix: "variant/wide/", Kind: HandVariant, Name: "wide", Properties: []Stated{}, Cells: []Cell{
					cell("parse", []string{"error.txt"}, []string{}, Map{Path: "error.txt", All: true}),
					cell("format", []string{"formulas.txt"}, []string{}, Map{Path: "formulas.txt", Ranges: []Range{in("in/sheet/A1", 1, 1), in("variant/wide/in/sheet/B1", 1, 1)}}),
				}},
			},
		}},
		Archives: []Archive{{Path: layoutA, Sections: []Section{
			{Name: "in/sheet/A1", Data: "=B1/C1\n"},
			{Name: "in/sheet/B1", Data: "4\n"},
			{Name: "in/sheet/C1", Data: "2\n"},
			{Name: "out/parse/parsed.txt", Data: "A1 = B1 / C1\nB1 = 4\nC1 = 2\n"},
			{Name: "via/layout/grid.txt", Data: "A1\nB1\n"},
			{Name: "out/format/formulas.txt", Data: "A1 =B1 / C1\n"},
			{Name: "out/render/page.txt", Data: "page\n"},
			{Name: "variant/wide/in/sheet/B1", Data: "5\n"},
			{Name: "variant/wide/in/sheet/D1", Data: "7\n"},
			{Name: "variant/wide/out/parse/error.txt", Data: "D1: no formula\n"},
			{Name: "variant/wide/out/format/formulas.txt", Data: "A1 =B1 / C1\n"},
		}}},
	}
}

// stageOf returns a row's stage by ID, failing the test where it has none.
func stageOf(t *testing.T, r Row, id string) Stage {
	t.Helper()
	for _, s := range r.Stages {
		if s.ID == id {
			return s
		}
	}
	t.Fatalf("%s has no stage %s", r.Case, id)
	return Stage{}
}

// fromOf returns a stage's file's sources at each earlier stage.
func fromOf(t *testing.T, s Stage, path string) map[string][]Source {
	t.Helper()
	for _, f := range s.Files {
		if f.Path == path {
			return f.From
		}
	}
	t.Fatalf("the stage %s has no file %s", s.ID, path)
	return nil
}

// TestStagePaths: a case's path is its row's stages from the archive's
// input to its column's own: the variant's, then each lift's on the
// column's path, farthest first, a file lift's product and a value lift's
// own files; a file lift's own case ends with its product, then its own
// files.
func TestStagePaths(t *testing.T) {
	t.Parallel()
	m := layouts()
	m.AddStages()
	rows := m.Corpora[0].Rows
	got := map[string][][]string{}
	for _, r := range rows {
		for _, c := range r.Cells {
			got[c.Address] = c.Paths
		}
	}
	want := map[string][][]string{
		"sheet/divide#parse":               {{"in", "out/parse"}},
		"sheet/divide#layout":              {{"in", "out/parse", "via/layout", "out/layout"}},
		"sheet/divide#format":              {{"in", "out/parse", "out/format"}},
		"sheet/divide#render":              {{"in", "out/parse", "via/layout", "out/render"}},
		"sheet/divide/variant/wide#parse":  {{"in", "variant/wide", "out/parse"}},
		"sheet/divide/variant/wide#format": {{"in", "variant/wide", "out/parse", "out/format"}},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the cases' paths\n got %v\nwant %v", got, want)
	}
	var kinds []string
	for _, s := range rows[0].Stages {
		kinds = append(kinds, s.ID+" "+s.Kind)
	}
	if want := []string{"in input", "out/parse lift", "via/layout product", "out/layout lift", "out/format test", "out/render test"}; !slices.Equal(kinds, want) {
		t.Errorf("divide's stages %v, want %v", kinds, want)
	}
	// A value lift's stage whose case wrote nothing of its own is opaque,
	// as is one that wrote only its error, which the stage names. A file
	// lift's own files' stage isn't, though it has none: its product is
	// the stage before it.
	for _, tt := range []struct {
		row          Row
		id           string
		opaque       bool
		error, files string
	}{
		{rows[0], "out/parse", false, "", "[parsed.txt]"},
		{rows[0], "out/layout", false, "", "[]"},
		{rows[0], "via/layout", false, "", "[grid.txt]"},
		{rows[1], "out/parse", true, "variant/wide/out/parse/error.txt", "[error.txt]"},
		{rows[1], "variant/wide", false, "", "[sheet/A1 sheet/B1 sheet/C1 sheet/D1]"},
	} {
		s := stageOf(t, tt.row, tt.id)
		var files []string
		for _, f := range s.Files {
			files = append(files, f.Path)
		}
		if s.Opaque != tt.opaque || s.Error != tt.error || fmt.Sprint(files) != tt.files {
			t.Errorf("%s's %s: opaque %v, error %q, files %v; want %v, %q, %s", tt.row.Case, tt.id, s.Opaque, s.Error, files, tt.opaque, tt.error, tt.files)
		}
	}
}

// TestStageSources: a file comes from the lines its inputs map names of
// each earlier stage's files, composed through the stages between, a whole
// file where its source there is one; a range the view shows no lines of
// is no source; a value lift's files, which no inputs map names, are
// sources where they meet a later file at the lift's input; and a file
// that comes from all of its case's input comes from each file of the
// input view its column reads.
func TestStageSources(t *testing.T) {
	t.Parallel()
	m := layouts()
	m.AddStages()
	base, wide := m.Corpora[0].Rows[0], m.Corpora[0].Rows[1]
	for _, tt := range []struct {
		row   Row
		stage string
		file  string
		want  map[string][]Source
	}{
		// in's files: sheet/A1, sheet/B1, sheet/C1.
		{base, "out/parse", "parsed.txt", map[string][]Source{"in": {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1, Lines: [][2]int{{1, 1}}}, {File: 2, Lines: [][2]int{{1, 1}}}}}},
		{base, "via/layout", "grid.txt", map[string][]Source{
			"in":        {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1}},
			"out/parse": {{File: 0, At: "in"}},
		}},
		{base, "out/render", "page.txt", map[string][]Source{
			"in":         {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1}},
			"out/parse":  {{File: 0, At: "in"}},
			"via/layout": {{File: 0, Lines: [][2]int{{2, 2}}}},
		}},
		{base, "out/format", "formulas.txt", map[string][]Source{
			"in":        {{File: 0, Lines: [][2]int{{1, 1}}}},
			"out/parse": {{File: 0, At: "in"}},
		}},
		// wide's files: sheet/A1, sheet/B1 its own, sheet/C1, sheet/D1 its
		// own, which the input lacks.
		{wide, "variant/wide", "sheet/B1", map[string][]Source{"in": {{File: 1}}}},
		{wide, "variant/wide", "sheet/D1", map[string][]Source{}},
		{wide, "out/parse", "error.txt", map[string][]Source{
			"in":           {{File: 0}, {File: 1}, {File: 2}},
			"variant/wide": {{File: 0}, {File: 1}, {File: 2}, {File: 3}},
		}},
		{wide, "out/format", "formulas.txt", map[string][]Source{
			"in":           {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1}},
			"variant/wide": {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1, Lines: [][2]int{{1, 1}}}},
			"out/parse":    {{File: 0, At: "variant/wide"}},
		}},
	} {
		if got := fromOf(t, stageOf(t, tt.row, tt.stage), tt.file); !reflect.DeepEqual(got, tt.want) {
			t.Errorf("%s's %s %s comes from\n got %+v\nwant %+v", tt.row.Case, tt.stage, tt.file, got, tt.want)
		}
	}
}

// TestStageSame: a stage records how its files differ from each earlier
// stage's of its layout, an input view's with the archive's input, and
// none from a stage of another. A file that isn't text, whose bytes
// differ, or that one stage alone has, differs with no line diff.
func TestStageSame(t *testing.T) {
	t.Parallel()
	m := layouts()
	m.Archives[0].Sections = append(m.Archives[0].Sections,
		Section{Name: "in/bin", Data: "AAE=", Base64: true}, Section{Name: "variant/wide/in/bin", Data: "AAI=", Base64: true},
		Section{Name: "variant/wide/in/new.bin", Data: "AAM=", Base64: true})
	m.AddStages()
	wide := m.Corpora[0].Rows[1]
	got := stageOf(t, wide, "variant/wide").Same
	none := LineDiff{Added: [][2]int{}, Removed: []Removed{}}
	want := []StageDiff{{Stage: "in", Files: []FileDiff{
		{Path: "bin", How: "changed", Diff: none},
		{Path: "new.bin", How: "added", Diff: none},
		{Path: "sheet/B1", How: "changed", Diff: LineDiff{Added: [][2]int{{1, 1}}, Removed: []Removed{{At: 1, From: 1, Lines: []string{"4"}}}}},
		{Path: "sheet/D1", How: "added", Diff: LineDiff{Added: [][2]int{{1, 1}}, Removed: []Removed{}}},
	}}}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("wide's diff from the input\n got %+v\nwant %+v", got, want)
	}
	for _, s := range m.Corpora[0].Rows[0].Stages {
		if len(s.Same) != 0 {
			t.Errorf("divide's %s has diffs %+v, and no earlier stage on its paths has its layout", s.ID, s.Same)
		}
	}
}

// TestStagesWithoutCells: a row with no cells has its input view's stages
// still, the input's and its variant's, as a page shows its input view.
// A value lift's stage whose case's only file is an inputs file the run
// doesn't run beside it is opaque, as the lift wrote none.
func TestStagesWithoutCells(t *testing.T) {
	m := layouts()
	m.Corpora[0].Rows[1].Cells = []Cell{}
	m.Corpora[0].Rows[0].Cells[0].Files = []string{"inputs"}
	m.AddStages()
	var ids []string
	for _, s := range m.Corpora[0].Rows[1].Stages {
		ids = append(ids, s.ID)
	}
	if want := []string{"in", "variant/wide"}; !slices.Equal(ids, want) {
		t.Errorf("wide's stages %v, want %v", ids, want)
	}
	if s := stageOf(t, m.Corpora[0].Rows[0], "out/parse"); !s.Opaque || len(s.Files) != 1 {
		t.Errorf("divide's out/parse: opaque %v, files %v; want opaque, with its inputs file", s.Opaque, s.Files)
	}
}

// TestStageSince: each file of a stage records how it differs from the
// file of its path in the same stage at the base, as the stage shows it:
// a variant's input view's file by the bytes its view takes, whichever
// section commits them, so one an overlay now commits with the bytes it
// had is unchanged, and one whose overlay is gone changed. A file that
// isn't text at either revision changed with no line diff. Each stage
// lists the files it had at the base and lacks at the head, each removed
// with its lines; a stage the base's row lacks, or a row the base lacks,
// had no files.
func TestStageSince(t *testing.T) {
	t.Parallel()
	base, head := layouts(), layouts()
	divide := &head.Corpora[0].Rows[0]
	divide.Cells[2].Files = []string{}                        // format's formulas.txt, gone
	divide.Cells[3].Files = []string{"extra.txt", "page.txt"} // render's extra.txt, added
	secs := []Section{}
	for _, sec := range head.Archives[0].Sections {
		switch sec.Name {
		case "out/parse/parsed.txt":
			sec.Data = "A1 = B1 / C1\nB1 = 4\nC1 = 3\n"
		case "out/format/formulas.txt", "variant/wide/in/sheet/B1":
			continue
		case "out/render/page.txt":
			sec.Data, sec.Base64 = "AAE=", true
		}
		secs = append(secs, sec)
	}
	head.Archives[0].Sections = append(secs,
		Section{Name: "out/render/extra.txt", Data: "x\n"},
		Section{Name: "variant/wide/in/sheet/C1", Data: "2\n"},
		Section{Name: "variant/wide/delete", Data: "sheet/A1\n"})
	for i := range base.Archives[0].Sections {
		if sec := &base.Archives[0].Sections[i]; sec.Name == "out/render/page.txt" {
			sec.Data, sec.Base64 = "AAI=", true
		}
	}
	base.AddStages()
	head.AddStages()
	head.AddSince(base)
	none := LineDiff{Added: [][2]int{}, Removed: []Removed{}}
	for _, tt := range []struct {
		row   int
		id    string
		since map[string]FileDiff
		gone  []FileDiff
	}{
		{0, "in", nil, nil},
		{0, "out/parse", map[string]FileDiff{"parsed.txt": {Path: "parsed.txt", How: "changed", Diff: LineDiff{Added: [][2]int{{3, 3}}, Removed: []Removed{{At: 3, From: 3, Lines: []string{"C1 = 2"}}}}}}, nil},
		{0, "out/format", nil, []FileDiff{{Path: "formulas.txt", How: "removed", Diff: LineDiff{Added: [][2]int{}, Removed: []Removed{{At: 1, From: 1, Lines: []string{"A1 =B1 / C1"}}}}}}},
		{0, "out/render", map[string]FileDiff{
			"extra.txt": {Path: "extra.txt", How: "added", Diff: LineDiff{Added: [][2]int{{1, 1}}, Removed: []Removed{}}},
			"page.txt":  {Path: "page.txt", How: "changed", Diff: none},
		}, nil},
		{1, "in", nil, nil},
		{1, "variant/wide", map[string]FileDiff{
			"sheet/B1": {Path: "sheet/B1", How: "changed", Diff: LineDiff{Added: [][2]int{{1, 1}}, Removed: []Removed{{At: 1, From: 1, Lines: []string{"5"}}}}},
		}, []FileDiff{{Path: "sheet/A1", How: "removed", Diff: LineDiff{Added: [][2]int{}, Removed: []Removed{{At: 1, From: 1, Lines: []string{"=B1/C1"}}}}}}},
		{1, "out/format", nil, nil},
	} {
		s := stageOf(t, head.Corpora[0].Rows[tt.row], tt.id)
		got := map[string]FileDiff{}
		for _, f := range s.Files {
			if f.Since != nil {
				got[f.Path] = *f.Since
			}
		}
		if len(got) == 0 {
			got = nil
		}
		if !reflect.DeepEqual(got, tt.since) {
			t.Errorf("%s's %s: since\n got %+v\nwant %+v", head.Corpora[0].Rows[tt.row].Case, tt.id, got, tt.since)
		}
		if !reflect.DeepEqual(s.Gone, tt.gone) {
			t.Errorf("%s's %s: gone\n got %+v\nwant %+v", head.Corpora[0].Rows[tt.row].Case, tt.id, s.Gone, tt.gone)
		}
	}
	// A row the base lacks: each of its stages' files is added.
	base, head = layouts(), layouts()
	base.Corpora[0].Rows = base.Corpora[0].Rows[:1]
	base.AddStages()
	head.AddStages()
	head.AddSince(base)
	for _, s := range head.Corpora[0].Rows[1].Stages {
		for _, f := range s.Files {
			if f.Since == nil || f.Since.How != "added" {
				t.Errorf("wide's %s's %s: since %+v, want added", s.ID, f.Path, f.Since)
			}
		}
	}
}

// TestLineDiff: a line diff marks the later file's added lines by number,
// and gives each run of the earlier's removed lines with its text and the
// later's line it comes before.
func TestLineDiff(t *testing.T) {
	t.Parallel()
	got := NewLineDiff([]byte("a\nb\nc\nd\n"), []byte("a\nB\nc\n"))
	want := LineDiff{Added: [][2]int{{2, 2}}, Removed: []Removed{{At: 2, From: 2, Lines: []string{"b"}}, {At: 4, From: 4, Lines: []string{"d"}}}}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("NewLineDiff = %+v, want %+v", got, want)
	}
	if got := NewLineDiff([]byte("a\n"), []byte("a\n")); len(got.Added)+len(got.Removed) != 0 {
		t.Errorf("NewLineDiff of equal files = %+v, want nothing", got)
	}
}

// grid is a model of one corpus whose cases open in some of three suites'
// columns: x's base opens in a and c, its variant v in a and b, and y's
// base in b and c.
func grid() *Model {
	cell := func(col string) Cell {
		return Cell{Column: col, Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}}
	}
	suite := func(name string) Column {
		return Column{Name: name, Kind: Suite, Consumes: "Sheet", Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Lifts: []string{}}}}
	}
	return &Model{
		Format: 12, Packages: []Package{{Dir: "sheets", Format: 12}},
		Types:   []Type{{ID: "Sheet", Corpus: "sheet"}},
		Columns: []Column{suite("a"), suite("b"), suite("c")},
		Corpora: []Corpus{{
			Name: "sheet", Type: "Sheet", Perturbations: []Perturbation{}, Columns: []string{"a", "b", "c"},
			Rows: []Row{
				{Case: "sheet/x", Archive: "testdata/sheet/x.txtar", Kind: Base, Properties: []Stated{}, Cells: []Cell{cell("a"), cell("c")}},
				{Case: "sheet/x/variant/v", Archive: "testdata/sheet/x.txtar", Prefix: "variant/v/", Kind: HandVariant, Name: "v", Properties: []Stated{}, Cells: []Cell{cell("a"), cell("b")}},
				{Case: "sheet/y", Archive: "testdata/sheet/y.txtar", Kind: Base, Properties: []Stated{}, Cells: []Cell{cell("b"), cell("c")}},
			},
		}},
		Archives: []Archive{
			{Path: "testdata/sheet/x.txtar", Sections: []Section{{Name: "in/sheet/A1", Data: "1\n"}}},
			{Path: "testdata/sheet/y.txtar", Sections: []Section{{Name: "in/sheet/A1", Data: "2\n"}}},
		},
	}
}

// TestNavigate: a case's neighbours are the nearest cases a page opens
// above it, below it, before it and after it, past those it doesn't, in
// the matrix's order, or, given changes, in theirs.
func TestNavigate(t *testing.T) {
	t.Parallel()
	neighbours := func(m *Model) map[string][]string {
		m.Matrix = NewMatrix(m)
		m.AddStages()
		m.Navigate()
		got := map[string][]string{}
		for _, r := range m.Corpora[0].Rows {
			for _, c := range r.Cells {
				got[c.Address] = c.Neighbours
			}
		}
		return got
	}
	want := map[string][]string{
		"sheet/x#a":           {"", "sheet/x/variant/v#a", "", "sheet/x#c"},
		"sheet/x#c":           {"", "sheet/y#c", "sheet/x#a", ""},
		"sheet/x/variant/v#a": {"sheet/x#a", "", "", "sheet/x/variant/v#b"},
		"sheet/x/variant/v#b": {"", "sheet/y#b", "sheet/x/variant/v#a", ""},
		"sheet/y#b":           {"sheet/x/variant/v#b", "", "", "sheet/y#c"},
		"sheet/y#c":           {"sheet/x#c", "", "sheet/y#b", ""},
	}
	if got := neighbours(grid()); !reflect.DeepEqual(got, want) {
		t.Errorf("the neighbours\n got %v\nwant %v", got, want)
	}
	// Given changes, y comes first, then x's variant v, which changed,
	// then x's base; and the tests c, a, b.
	m := grid()
	m.Changes = &Changes{
		Rows: []RowOrder{{Group: 0, Inputs: []InputOrder{
			{Archive: "testdata/sheet/y.txtar"},
			{Archive: "testdata/sheet/x.txtar", Variants: []string{"sheet/x/variant/v"}},
			{Archive: "testdata/sheet/gone.txtar", Gone: true},
		}}},
		Columns: []ColumnOrder{{Group: 0, Tests: []TestOrder{{Name: "c"}, {Name: "a"}, {Name: "gone", Gone: true}, {Name: "b"}}}},
	}
	want = map[string][]string{
		"sheet/y#c":           {"", "sheet/x#c", "", "sheet/y#b"},
		"sheet/y#b":           {"", "sheet/x/variant/v#b", "sheet/y#c", ""},
		"sheet/x/variant/v#a": {"", "sheet/x#a", "", "sheet/x/variant/v#b"},
		"sheet/x/variant/v#b": {"sheet/y#b", "", "sheet/x/variant/v#a", ""},
		"sheet/x#c":           {"sheet/y#c", "", "", "sheet/x#a"},
		"sheet/x#a":           {"sheet/x/variant/v#a", "", "sheet/x#c", ""},
	}
	if got := neighbours(m); !reflect.DeepEqual(got, want) {
		t.Errorf("the neighbours given changes\n got %v\nwant %v", got, want)
	}
}
