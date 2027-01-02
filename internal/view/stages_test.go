package view

import (
	"fmt"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// The archive of the layouts model.
const layoutA = "testdata/sheet/divide.txtar"

// layouts is a model of a sheets project whose paths pass each kind of
// stage. parse is a value morphism from Sheet to Parsed, which writes a
// rendering of its product, parsed.txt; layout a file morphism from Parsed
// to Grid, whose product is grid.txt; render a suite of Grid, through
// layout and parse, and print one of Parsed, through parse. divide has a
// hand-written variant, wide, which replaces B1 and adds D1.
func layouts() *Model {
	hc := func(test string, files []string, product []string, maps ...Map) Hypercase {
		return goHypercase(Hypercase{Test: test, Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: files, Product: product, Inputs: maps})
	}
	in := func(section string, start, end int) Range { return Range{Section: section, Start: start, End: end} }
	path := func(morphisms ...string) []Path {
		return []Path{{Corpus: "sheet", Morphisms: append([]string{}, morphisms...)}}
	}
	return &Model{
		RegistryVersion: 12,
		Packages:        []Package{{Dir: "sheets", RegistryVersion: 12}},
		Types:           []Type{{ID: "Sheet", Corpus: "sheet"}, {ID: "Parsed", Depth: 1}, {ID: "Grid", Depth: 2}},
		Tests: []Test{
			goTest(Test{Name: "print", Kind: Suite, Consumes: "Parsed", Corpora: []string{"sheet"}, Paths: path("parse")}),
			goTest(Test{Name: "layout", Kind: Morphism, From: "Parsed", To: "Grid", File: true, Corpora: []string{"sheet"}, Paths: path("parse")}),
			goTest(Test{Name: "parse", Kind: Morphism, From: "Sheet", To: "Parsed", Corpora: []string{"sheet"}, Paths: path()}),
			goTest(Test{Name: "render", Kind: Suite, Consumes: "Grid", Corpora: []string{"sheet"}, Paths: path("layout", "parse")}),
		},
		Corpora: []Corpus{{
			Name: "sheet", Type: "Sheet", Perturbations: []Perturbation{},
			Tests: goNames("parse", "layout", "print", "render"),
			Rows: []Row{
				{Input: "sheet/divide", ID: address("sheet/divide"), Archive: layoutA, Kind: Base, Flaws: []Stated{}, Hypercases: []Hypercase{
					hc("parse", []string{"parsed.txt"}, []string{}, Map{Path: "parsed.txt", Ranges: []Range{in("in/sheet/A1", 1, 1), in("in/sheet/B1", 1, 1), in("in/sheet/C1", 1, 1)}}),
					hc("layout", []string{}, []string{"grid.txt"}, Map{Path: "via/layout/grid.txt", Ranges: []Range{in("in/sheet/A1", 1, 1), in("in/sheet/B1", 0, 0)}}),
					hc("print", []string{"formulas.txt"}, []string{}, Map{Path: "formulas.txt", Ranges: []Range{in("in/sheet/A1", 1, 1), {Section: "in/sheet/A1", Start: 4, End: 4, Bad: "the section has 1 line"}}}),
					hc("render", []string{"page.txt"}, []string{}, Map{Path: "page.txt", Ranges: []Range{in("via/layout/go/grid.txt", 2, 2)}}),
				}},
				{Input: "sheet/divide/variant/wide", ID: address("sheet/divide/variant/wide"), Archive: layoutA, Prefix: "variant/wide/", Kind: HandVariant, Name: "wide", Flaws: []Stated{}, Hypercases: []Hypercase{
					hc("parse", []string{"error.txt"}, []string{}, Map{Path: "error.txt", All: true}),
					hc("print", []string{"formulas.txt"}, []string{}, Map{Path: "formulas.txt", Ranges: []Range{in("in/sheet/A1", 1, 1), in("variant/wide/in/sheet/B1", 1, 1)}}),
				}},
			},
		}},
		Archives: []Archive{{Path: layoutA, Sections: []Section{
			{Name: "in/sheet/A1", Data: "=B1/C1\n"},
			{Name: "in/sheet/B1", Data: "4\n"},
			{Name: "in/sheet/C1", Data: "2\n"},
			{Name: "out/parse/go/parsed.txt", Data: "A1 = B1 / C1\nB1 = 4\nC1 = 2\n"},
			{Name: "via/layout/go/grid.txt", Data: "A1\nB1\n"},
			{Name: "out/print/go/formulas.txt", Data: "A1 =B1 / C1\n"},
			{Name: "out/render/go/page.txt", Data: "page\n"},
			{Name: "variant/wide/in/sheet/B1", Data: "5\n"},
			{Name: "variant/wide/in/sheet/D1", Data: "7\n"},
			{Name: "variant/wide/out/parse/go/error.txt", Data: "D1: no formula\n"},
			{Name: "variant/wide/out/print/go/formulas.txt", Data: "A1 =B1 / C1\n"},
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
	t.Fatalf("%s has no stage %s", r.Input, id)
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

// TestStagePaths: a hypercase's path is its row's stages from the archive's
// input to its test's: the variant's, then each morphism's on the test's
// path, farthest first, one stage to each morphism, a file morphism's
// with its product and its hypercase's own files alike, as one run writes them.
func TestStagePaths(t *testing.T) {
	t.Parallel()
	m := layouts()
	m.AddStages()
	rows := m.Corpora[0].Rows
	got := map[string][][]string{}
	for _, r := range rows {
		for _, c := range r.Hypercases {
			got[c.Address] = c.Paths
		}
	}
	want := map[string][][]string{
		"sheet/divide#parse/go":              {{"in", "out/parse/go"}},
		"sheet/divide#layout/go":             {{"in", "out/parse/go", "out/layout/go"}},
		"sheet/divide#print/go":              {{"in", "out/parse/go", "out/print/go"}},
		"sheet/divide#render/go":             {{"in", "out/parse/go", "out/layout/go", "out/render/go"}},
		"sheet/divide/variant/wide#parse/go": {{"in", "variant/wide", "out/parse/go"}},
		"sheet/divide/variant/wide#print/go": {{"in", "variant/wide", "out/parse/go", "out/print/go"}},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the hypercases' paths\n got %v\nwant %v", got, want)
	}
	var kinds []string
	for _, s := range rows[0].Stages {
		kinds = append(kinds, s.ID+" "+s.Kind)
	}
	if want := []string{"in input", "out/parse/go morphism", "out/layout/go morphism", "out/print/go test", "out/render/go test"}; !slices.Equal(kinds, want) {
		t.Errorf("divide's stages %v, want %v", kinds, want)
	}
	// A value morphism's stage whose hypercase wrote nothing of its own is
	// opaque, as is one that wrote only its error, which the stage names. A
	// file morphism's stage isn't, as its product is its files: those of
	// its product first, marked so, then those its hypercase wrote, as an
	// error.txt.
	m = layouts()
	layout := &m.Corpora[0].Rows[0].Hypercases[1]
	layout.Files = []string{"stderr.txt"}
	m.Archives[0].Sections = append(m.Archives[0].Sections, Section{Name: "out/layout/go/stderr.txt", Data: "laid out\n"})
	m.AddStages()
	rows = m.Corpora[0].Rows
	for _, tt := range []struct {
		row          Row
		id           string
		opaque       bool
		error, files string
	}{
		{rows[0], "out/parse/go", false, "", "[out/parse/go/parsed.txt]"},
		{rows[0], "out/layout/go", false, "", "[via/layout/go/grid.txt out/layout/go/stderr.txt]"},
		{rows[1], "out/parse/go", true, "variant/wide/out/parse/go/error.txt", "[variant/wide/out/parse/go/error.txt]"},
		{rows[1], "variant/wide", false, "", "[sheet/A1 sheet/B1 sheet/C1 sheet/D1]"},
	} {
		s := stageOf(t, tt.row, tt.id)
		var files []string
		for _, f := range s.Files {
			if f.Product != strings.HasPrefix(f.Section, "via/") {
				t.Errorf("%s's %s's file %s, of the section %s, is marked a product's %v", tt.row.Input, tt.id, f.Path, f.Section, f.Product)
			}
			if s.Kind == StageMorphism || s.Kind == StageTest {
				files = append(files, f.Section)
			} else {
				files = append(files, f.Path)
			}
		}
		if s.Opaque != tt.opaque || s.Error != tt.error || fmt.Sprint(files) != tt.files {
			t.Errorf("%s's %s: opaque %v, error %q, files %v; want %v, %q, %s", tt.row.Input, tt.id, s.Opaque, s.Error, files, tt.opaque, tt.error, tt.files)
		}
	}
}

// TestStageSources: a file comes from the lines its inputs map names of
// each earlier stage's files, composed through the stages between, a whole
// file where its source there is one; a range the view shows no lines of
// is no source; a value morphism's files, which no inputs map names, are
// sources where they meet a later file at the morphism's input; and a file
// that comes from all of its hypercase's input comes from each file of the
// input view its test reads.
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
		{base, "out/parse/go", "parsed.txt", map[string][]Source{"in": {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1, Lines: [][2]int{{1, 1}}}, {File: 2, Lines: [][2]int{{1, 1}}}}}},
		{base, "out/layout/go", "grid.txt", map[string][]Source{
			"in":           {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1}},
			"out/parse/go": {{File: 0, At: "in"}},
		}},
		{base, "out/render/go", "page.txt", map[string][]Source{
			"in":            {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1}},
			"out/parse/go":  {{File: 0, At: "in"}},
			"out/layout/go": {{File: 0, Lines: [][2]int{{2, 2}}}},
		}},
		{base, "out/print/go", "formulas.txt", map[string][]Source{
			"in":           {{File: 0, Lines: [][2]int{{1, 1}}}},
			"out/parse/go": {{File: 0, At: "in"}},
		}},
		// wide's files: sheet/A1, sheet/B1 its own, sheet/C1, sheet/D1 its
		// own, which the input lacks.
		{wide, "variant/wide", "sheet/B1", map[string][]Source{"in": {{File: 1}}}},
		{wide, "variant/wide", "sheet/D1", map[string][]Source{}},
		{wide, "out/parse/go", "error.txt", map[string][]Source{
			"in":           {{File: 0}, {File: 1}, {File: 2}},
			"variant/wide": {{File: 0}, {File: 1}, {File: 2}, {File: 3}},
		}},
		{wide, "out/print/go", "formulas.txt", map[string][]Source{
			"in":           {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1}},
			"variant/wide": {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1, Lines: [][2]int{{1, 1}}}},
			"out/parse/go": {{File: 0, At: "variant/wide"}},
		}},
	} {
		if got := fromOf(t, stageOf(t, tt.row, tt.stage), tt.file); !reflect.DeepEqual(got, tt.want) {
			t.Errorf("%s's %s %s comes from\n got %+v\nwant %+v", tt.row.Input, tt.stage, tt.file, got, tt.want)
		}
	}
}

// TestStageFileMorphism: a file morphism's stage has its product and
// its hypercase's own files, a product's file and an own file of one path being
// two, each compared apart since the base. A test past the morphism reads
// the product alone, so a file of its hypercase that comes from all of its
// input comes from each of the product's files, and from none of the
// morphism's hypercase's own.
func TestStageFileMorphism(t *testing.T) {
	t.Parallel()
	model := func(own string) *Model {
		m := layouts()
		r := &m.Corpora[0].Rows[0]
		r.Hypercases[1].Files = []string{"grid.txt"}
		r.Hypercases[3].Inputs = []Map{{Path: "page.txt", All: true}}
		m.Archives[0].Sections = append(m.Archives[0].Sections, Section{Name: "out/layout/go/grid.txt", Data: own})
		m.AddStages()
		return m
	}
	base, head := model("laid out\n"), model("laid out again\n")
	head.AddSince(base)
	r := head.Corpora[0].Rows[0]
	layout := stageOf(t, r, "out/layout/go")
	var files []string
	for _, f := range layout.Files {
		since := "unchanged"
		if f.Since != nil {
			since = fmt.Sprintf("%s, product %v", f.Since.How, f.Since.Product)
		}
		files = append(files, fmt.Sprintf("%s %s product %v: %s", f.Path, f.Section, f.Product, since))
	}
	want := []string{
		"grid.txt via/layout/go/grid.txt product true: unchanged",
		"grid.txt out/layout/go/grid.txt product false: changed, product false",
	}
	if !slices.Equal(files, want) {
		t.Errorf("layout's stage's files\n got %q\nwant %q", files, want)
	}
	got := fromOf(t, stageOf(t, r, "out/render/go"), "page.txt")
	if want := map[string][]Source{
		"in":            {{File: 0, Lines: [][2]int{{1, 1}}}, {File: 1}},
		"out/parse/go":  {{File: 0, At: "in"}},
		"out/layout/go": {{File: 0}},
	}; !reflect.DeepEqual(got, want) {
		t.Errorf("render's page.txt, from all of its input, comes from\n got %+v\nwant %+v", got, want)
	}
}

// TestStageFileMorphismMeets: a later file that comes from a file
// morphism's product also comes from each of the morphism's hypercase's own
// files whose sources at the morphism's input view overlap its own there.
// Here layout also wrote warnings.txt, from A1's line 1, and stderr.txt,
// from C1's; render's page.txt comes from grid.txt's line 2, so from A1's
// line 1 and B1, and meets warnings.txt there, but not stderr.txt.
func TestStageFileMorphismMeets(t *testing.T) {
	t.Parallel()
	m := layouts()
	layout := &m.Corpora[0].Rows[0].Hypercases[1]
	layout.Files = []string{"stderr.txt", "warnings.txt"}
	layout.Inputs = append(layout.Inputs,
		Map{Path: "stderr.txt", Ranges: []Range{{Section: "in/sheet/C1", Start: 1, End: 1}}},
		Map{Path: "warnings.txt", Ranges: []Range{{Section: "in/sheet/A1", Start: 1, End: 1}}})
	m.Archives[0].Sections = append(m.Archives[0].Sections,
		Section{Name: "out/layout/go/stderr.txt", Data: "laid out\n"},
		Section{Name: "out/layout/go/warnings.txt", Data: "A1 is wide\n"})
	m.AddStages()
	r := m.Corpora[0].Rows[0]
	var files []string
	for _, f := range stageOf(t, r, "out/layout/go").Files {
		files = append(files, f.Section)
	}
	if want := []string{"via/layout/go/grid.txt", "out/layout/go/stderr.txt", "out/layout/go/warnings.txt"}; !slices.Equal(files, want) {
		t.Fatalf("layout's stage has the files %q, want %q", files, want)
	}
	got := fromOf(t, stageOf(t, r, "out/render/go"), "page.txt")["out/layout/go"]
	if want := []Source{{File: 0, Lines: [][2]int{{2, 2}}}, {File: 2, At: "in"}}; !reflect.DeepEqual(got, want) {
		t.Errorf("render's page.txt comes from layout's stage's files %+v, want grid.txt's line 2 and warnings.txt, where both come from in", got)
	}
}

// TestStageProductsSame: of two file morphisms' stages on a path, each
// with its product, the later records how its files differ from the
// earlier's where their products' files have the same paths, whatever else
// each hypercase wrote, and the diff has every file of either. Here relayout, a
// file morphism from Grid to Grid on render's path past layout, makes
// grid.txt as layout does, a line of it otherwise, and writes stderr.txt
// besides, which layout's hypercase doesn't.
func TestStageProductsSame(t *testing.T) {
	t.Parallel()
	m := layouts()
	m.Tests = append(m.Tests, goTest(Test{Name: "relayout", Kind: Morphism, From: "Grid", To: "Grid", File: true, Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Morphisms: []string{"layout", "parse"}}}}))
	render := slices.IndexFunc(m.Tests, func(c Test) bool { return c.Name == goName("render") })
	m.Tests[render].Paths[0].Morphisms = goNames("relayout", "layout", "parse")
	m.Corpora[0].Tests = append(m.Corpora[0].Tests, goName("relayout"))
	r := &m.Corpora[0].Rows[0]
	r.Hypercases = append(r.Hypercases, goHypercase(Hypercase{Test: "relayout", Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: []string{"stderr.txt"}, Product: []string{"grid.txt"}}))
	m.Archives[0].Sections = append(m.Archives[0].Sections,
		Section{Name: "via/relayout/go/grid.txt", Data: "A1\nB2\n"},
		Section{Name: "out/relayout/go/stderr.txt", Data: "relaid\n"})
	m.AddStages()
	got := stageOf(t, m.Corpora[0].Rows[0], "out/relayout/go").Same
	want := []StageDiff{{Stage: "out/layout/go", Files: []FileDiff{
		{Path: "grid.txt", Product: true, How: "changed", Diff: LineDiff{Added: [][2]int{{2, 2}}, Removed: []Removed{{At: 2, From: 2, Lines: []string{"B1"}}}}},
		{Path: "stderr.txt", How: "added", Diff: LineDiff{Added: [][2]int{{1, 1}}, Removed: []Removed{}}},
	}}}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("relayout's diffs\n got %+v\nwant %+v", got, want)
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
		Section{Name: "in/bin/a", Data: "AAE=", Base64: true}, Section{Name: "variant/wide/in/bin/a", Data: "AAI=", Base64: true},
		Section{Name: "variant/wide/in/bin/new", Data: "AAM=", Base64: true})
	m.AddStages()
	wide := m.Corpora[0].Rows[1]
	got := stageOf(t, wide, "variant/wide").Same
	none := LineDiff{Added: [][2]int{}, Removed: []Removed{}}
	want := []StageDiff{{Stage: "in", Files: []FileDiff{
		{Path: "bin/a", How: "changed", Diff: none},
		{Path: "bin/new", How: "added", Diff: none},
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

// TestStageLayouts: a stage of a test's files is never laid out as an
// input view, even where its only file is named input, so it records no
// diff from one; and a stage with no files records no diff from an
// earlier stage on its path that has none either, though it does from one
// that has some, and the other way round: a variant that deletes every
// file of the input's, one that adds files to an input of none, and one
// of no files over an input of none.
func TestStageLayouts(t *testing.T) {
	t.Parallel()
	m := layouts()
	parse := &m.Corpora[0].Rows[0].Hypercases[0]
	parse.Files, parse.Inputs = []string{"input"}, []Map{{Path: "input", All: true}}
	m.Archives[0].Sections = append(m.Archives[0].Sections, Section{Name: "out/parse/go/input", Data: "A1\n"})
	m.AddStages()
	s := stageOf(t, m.Corpora[0].Rows[0], "out/parse/go")
	if s.Layout == stageOf(t, m.Corpora[0].Rows[0], "in").Layout || len(s.Same) != 0 {
		t.Errorf("parse's stage, whose only file is input, has the layout %q and the diffs %+v, want no input view's layout and none", s.Layout, s.Same)
	}

	// parse's stage and layout's, after it on layout's path, have no
	// files: layout's hypercase has no product.
	m = layouts()
	parse = &m.Corpora[0].Rows[0].Hypercases[0]
	parse.Files, parse.Inputs = []string{}, nil
	m.Corpora[0].Rows[0].Hypercases[1].Product = []string{}
	m.AddStages()
	r := m.Corpora[0].Rows[0]
	if n := len(stageOf(t, r, "out/parse/go").Files) + len(stageOf(t, r, "out/layout/go").Files); n != 0 {
		t.Fatalf("parse's stage and layout's have %d files, and the test needs none", n)
	}
	if same := stageOf(t, r, "out/layout/go").Same; len(same) != 0 {
		t.Errorf("layout's stage, with no files, has the diffs %+v, want none", same)
	}

	// wide deletes each of the input's files, and adds none.
	m = layouts()
	m.Archives[0].Sections = slices.DeleteFunc(m.Archives[0].Sections, func(s Section) bool { return strings.HasPrefix(s.Name, "variant/wide/in/") })
	m.Archives[0].Sections = append(m.Archives[0].Sections, Section{Name: "variant/wide/delete", Data: "sheet/A1\nsheet/B1\nsheet/C1\n"})
	m.AddStages()
	wide := stageOf(t, m.Corpora[0].Rows[1], "variant/wide")
	var removed []string
	for _, d := range wide.Same {
		for _, f := range d.Files {
			removed = append(removed, d.Stage+" "+f.Path+" "+f.How)
		}
	}
	if want := []string{"in sheet/A1 removed", "in sheet/B1 removed", "in sheet/C1 removed"}; len(wide.Files) != 0 || !slices.Equal(removed, want) {
		t.Errorf("wide, with %d files, differs from the input as %q, want no files and %q", len(wide.Files), removed, want)
	}

	// The input has no files; wide adds its own, or has none either.
	for _, tt := range []struct {
		name string
		keep func(Section) bool
		want []string
	}{
		{"adds", func(s Section) bool { return !strings.HasPrefix(s.Name, "in/") }, []string{"in sheet/B1 added", "in sheet/D1 added"}},
		{"has none", func(s Section) bool { return !strings.Contains(s.Name, "in/") }, nil},
	} {
		m = layouts()
		m.Archives[0].Sections = slices.DeleteFunc(m.Archives[0].Sections, func(s Section) bool { return !tt.keep(s) })
		m.AddStages()
		var got []string
		for _, d := range stageOf(t, m.Corpora[0].Rows[1], "variant/wide").Same {
			if len(d.Files) == 0 {
				got = append(got, d.Stage+" with no file")
			}
			for _, f := range d.Files {
				got = append(got, d.Stage+" "+f.Path+" "+f.How)
			}
		}
		if !slices.Equal(got, tt.want) {
			t.Errorf("wide, which %s, differs from the input of no files as %q, want %q", tt.name, got, tt.want)
		}
	}
}

// TestStagesWithoutHypercases: a row with no hypercases has its input view's stages
// still, the input's and its variant's, as a page shows its input view. A
// value morphism's stage whose hypercase's only file is an inputs file the run
// doesn't run beside it is opaque, as the morphism wrote none.
func TestStagesWithoutHypercases(t *testing.T) {
	m := layouts()
	m.Corpora[0].Rows[1].Hypercases = []Hypercase{}
	m.Corpora[0].Rows[0].Hypercases[0].Files = []string{"inputs"}
	m.AddStages()
	var ids []string
	for _, s := range m.Corpora[0].Rows[1].Stages {
		ids = append(ids, s.ID)
	}
	if want := []string{"in", "variant/wide"}; !slices.Equal(ids, want) {
		t.Errorf("wide's stages %v, want %v", ids, want)
	}
	if s := stageOf(t, m.Corpora[0].Rows[0], "out/parse/go"); !s.Opaque || len(s.Files) != 1 {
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
	divide.Hypercases[2].Files = []string{}                        // print's formulas.txt, gone
	divide.Hypercases[3].Files = []string{"extra.txt", "page.txt"} // render's extra.txt, added
	secs := []Section{}
	for _, sec := range head.Archives[0].Sections {
		switch sec.Name {
		case "out/parse/go/parsed.txt":
			sec.Data = "A1 = B1 / C1\nB1 = 4\nC1 = 3\n"
		case "out/print/go/formulas.txt", "variant/wide/in/sheet/B1":
			continue
		case "out/render/go/page.txt":
			sec.Data, sec.Base64 = "AAE=", true
		}
		secs = append(secs, sec)
	}
	head.Archives[0].Sections = append(secs,
		Section{Name: "out/render/go/extra.txt", Data: "x\n"},
		Section{Name: "variant/wide/in/sheet/C1", Data: "2\n"},
		Section{Name: "variant/wide/delete", Data: "sheet/A1\n"})
	for i := range base.Archives[0].Sections {
		if sec := &base.Archives[0].Sections[i]; sec.Name == "out/render/go/page.txt" {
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
		{0, "out/parse/go", map[string]FileDiff{"parsed.txt": {Path: "parsed.txt", How: "changed", Diff: LineDiff{Added: [][2]int{{3, 3}}, Removed: []Removed{{At: 3, From: 3, Lines: []string{"C1 = 2"}}}}}}, nil},
		{0, "out/print/go", nil, []FileDiff{{Path: "formulas.txt", How: "removed", Diff: LineDiff{Added: [][2]int{}, Removed: []Removed{{At: 1, From: 1, Lines: []string{"A1 =B1 / C1"}}}}}}},
		{0, "out/render/go", map[string]FileDiff{
			"extra.txt": {Path: "extra.txt", How: "added", Diff: LineDiff{Added: [][2]int{{1, 1}}, Removed: []Removed{}}},
			"page.txt":  {Path: "page.txt", How: "changed", Diff: none},
		}, nil},
		{1, "in", nil, nil},
		{1, "variant/wide", map[string]FileDiff{
			"sheet/B1": {Path: "sheet/B1", How: "changed", Diff: LineDiff{Added: [][2]int{{1, 1}}, Removed: []Removed{{At: 1, From: 1, Lines: []string{"5"}}}}},
		}, []FileDiff{{Path: "sheet/A1", How: "removed", Diff: LineDiff{Added: [][2]int{}, Removed: []Removed{{At: 1, From: 1, Lines: []string{"=B1/C1"}}}}}}},
		{1, "out/print/go", nil, nil},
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
			t.Errorf("%s's %s: since\n got %+v\nwant %+v", head.Corpora[0].Rows[tt.row].Input, tt.id, got, tt.since)
		}
		if !reflect.DeepEqual(s.Gone, tt.gone) {
			t.Errorf("%s's %s: gone\n got %+v\nwant %+v", head.Corpora[0].Rows[tt.row].Input, tt.id, s.Gone, tt.gone)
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

// grid is a model of one corpus whose hypercases open in some of three suites'
// tests: x's base opens in a and c, its variant v in a and b, and y's
// base in b and c.
func grid() *Model {
	hc := func(test string) Hypercase {
		return goHypercase(Hypercase{Test: test, Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}})
	}
	suite := func(name string) Test {
		return goTest(Test{Name: name, Kind: Suite, Consumes: "Sheet", Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Morphisms: []string{}}}})
	}
	return &Model{
		RegistryVersion: 12, Packages: []Package{{Dir: "sheets", RegistryVersion: 12}},
		Types: []Type{{ID: "Sheet", Corpus: "sheet"}},
		Tests: []Test{suite("a"), suite("b"), suite("c")},
		Corpora: []Corpus{{
			Name: "sheet", Type: "Sheet", Perturbations: []Perturbation{}, Tests: goNames("a", "b", "c"),
			Rows: []Row{
				{Input: "sheet/x", ID: address("sheet/x"), Archive: "testdata/sheet/x.txtar", Kind: Base, Flaws: []Stated{}, Hypercases: []Hypercase{hc("a"), hc("c")}},
				{Input: "sheet/x/variant/v", ID: address("sheet/x/variant/v"), Archive: "testdata/sheet/x.txtar", Prefix: "variant/v/", Kind: HandVariant, Name: "v", Flaws: []Stated{}, Hypercases: []Hypercase{hc("a"), hc("b")}},
				{Input: "sheet/y", ID: address("sheet/y"), Archive: "testdata/sheet/y.txtar", Kind: Base, Flaws: []Stated{}, Hypercases: []Hypercase{hc("b"), hc("c")}},
			},
		}},
		Archives: []Archive{
			{Path: "testdata/sheet/x.txtar", Sections: []Section{{Name: "in/sheet/A1", Data: "1\n"}}},
			{Path: "testdata/sheet/y.txtar", Sections: []Section{{Name: "in/sheet/A1", Data: "2\n"}}},
		},
	}
}

// TestNavigate: a hypercase's neighbours are the nearest hypercases a page opens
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
			for _, c := range r.Hypercases {
				got[c.Address] = c.Neighbours
			}
		}
		return got
	}
	want := map[string][]string{
		"sheet/x#a/go":           {"", "sheet/x/variant/v#a/go", "", "sheet/x#c/go"},
		"sheet/x#c/go":           {"", "sheet/y#c/go", "sheet/x#a/go", ""},
		"sheet/x/variant/v#a/go": {"sheet/x#a/go", "", "", "sheet/x/variant/v#b/go"},
		"sheet/x/variant/v#b/go": {"", "sheet/y#b/go", "sheet/x/variant/v#a/go", ""},
		"sheet/y#b/go":           {"sheet/x/variant/v#b/go", "", "", "sheet/y#c/go"},
		"sheet/y#c/go":           {"sheet/x#c/go", "", "sheet/y#b/go", ""},
	}
	if got := neighbours(grid()); !reflect.DeepEqual(got, want) {
		t.Errorf("the neighbours\n got %v\nwant %v", got, want)
	}
	// Given changes, y comes first, then x's variant v, which changed,
	// then x's base; and the tests c, a, b. Only y's c and b and v's b
	// changed, so the neighbours are only those, the nearest that changed;
	// a hypercase that didn't change has them too.
	// order is the layout of a test of Go alone, by its name.
	order := func(name string, gone bool) TestOrder {
		return TestOrder{Name: name, Langs: []TestLangOrder{{TestLang: TestLang{Lang: "go", Test: goName(name)}, Gone: gone}}, Gone: gone}
	}
	m := grid()
	m.Changes = &Changes{
		Cases: []CaseChange{
			{Archive: "testdata/sheet/y.txtar", Test: goName("c"), Members: []MemberChange{{Input: "sheet/y", Kinds: []string{KindBytes}}}},
			{Archive: "testdata/sheet/y.txtar", Test: goName("b"), Members: []MemberChange{{Input: "sheet/y", Kinds: []string{KindBytes}}}},
			{Archive: "testdata/sheet/x.txtar", Test: goName("b"), Members: []MemberChange{{Input: "sheet/x/variant/v", Kinds: []string{KindBytes}}}},
		},
		Rows: []RowOrder{{Group: 0, Inputs: []InputOrder{
			{Archive: "testdata/sheet/y.txtar"},
			{Archive: "testdata/sheet/x.txtar", Variants: []string{"sheet/x/variant/v"}},
			{Archive: "testdata/sheet/gone.txtar", Gone: true},
		}}},
		TestGroups: []TestGroupOrder{{Group: 0, Tests: []TestOrder{order("c", false), order("a", false), order("gone", true), order("b", false)}}},
	}
	want = map[string][]string{
		"sheet/y#c/go":           {"", "", "", "sheet/y#b/go"},
		"sheet/y#b/go":           {"", "sheet/x/variant/v#b/go", "sheet/y#c/go", ""},
		"sheet/x/variant/v#a/go": {"", "", "", "sheet/x/variant/v#b/go"},
		"sheet/x/variant/v#b/go": {"sheet/y#b/go", "", "", ""},
		"sheet/x#c/go":           {"sheet/y#c/go", "", "", ""},
		"sheet/x#a/go":           {"", "", "", ""},
	}
	if got := neighbours(m); !reflect.DeepEqual(got, want) {
		t.Errorf("the neighbours given changes\n got %v\nwant %v", got, want)
	}
	// Given changes, each language's test of one name is next to the
	// others, in the order of their languages: Rust's b is between Go's b
	// and c.
	m = grid()
	rb := archive.NewTestID("b", "rust")
	m.Tests = append(m.Tests, Test{Name: rb.String(), ID: rb, Kind: Suite, Consumes: "Sheet", Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Morphisms: []string{}}}})
	m.Corpora[0].Tests = append(m.Corpora[0].Tests, rb.String())
	y := &m.Corpora[0].Rows[2]
	y.Hypercases = append(y.Hypercases, Hypercase{Test: rb.String(), TestID: rb, Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}})
	m.Changes = &Changes{
		Cases: []CaseChange{
			{Archive: "testdata/sheet/y.txtar", Test: goName("b"), Members: []MemberChange{{Input: "sheet/y", Kinds: []string{KindBytes}}}},
			{Archive: "testdata/sheet/y.txtar", Test: rb.String(), Members: []MemberChange{{Input: "sheet/y", Kinds: []string{KindBytes}}}},
			{Archive: "testdata/sheet/y.txtar", Test: goName("c"), Members: []MemberChange{{Input: "sheet/y", Kinds: []string{KindBytes}}}},
		},
		Rows: []RowOrder{{Group: 0, Inputs: []InputOrder{{Archive: "testdata/sheet/y.txtar"}, {Archive: "testdata/sheet/x.txtar"}}}},
		TestGroups: []TestGroupOrder{{Group: 0, Tests: []TestOrder{
			{Name: "b", Langs: []TestLangOrder{{TestLang: TestLang{Lang: "go", Test: goName("b")}}, {TestLang: TestLang{Lang: "rust", Test: rb.String()}}}},
			order("c", false), order("a", false),
		}}},
	}
	got := neighbours(m)
	for address, want := range map[string][]string{
		"sheet/y#b/go":   {"", "", "", "sheet/y#b/rust"},
		"sheet/y#b/rust": {"", "", "sheet/y#b/go", "sheet/y#c/go"},
		"sheet/y#c/go":   {"", "", "sheet/y#b/rust", ""},
	} {
		if !slices.Equal(got[address], want) {
			t.Errorf("given changes of a test in two languages, %s has the neighbours %q, want %q", address, got[address], want)
		}
	}
	// Given changes where no Case changed, no hypercase has a neighbour.
	m = grid()
	m.Changes = &Changes{Rows: []RowOrder{{Group: 0, Inputs: []InputOrder{{Archive: "testdata/sheet/x.txtar"}, {Archive: "testdata/sheet/y.txtar"}}}}, TestGroups: []TestGroupOrder{{Group: 0, Tests: []TestOrder{order("a", false), order("b", false), order("c", false)}}}}
	for address, n := range neighbours(m) {
		if !slices.Equal(n, []string{"", "", "", ""}) {
			t.Errorf("given changes where nothing changed, %s has the neighbours %q, want none", address, n)
		}
	}
}

// TestNavigateLanguages: a perturbation's variants of every language are
// one row, as a page draws them, so before and after a hypercase of one
// language's variant is the hypercase of another language's variant beside it,
// as on the base's row. Here y's perturbation p made a variant in Go, which
// a and c have hypercases of, and one in Rust, which Rust's b has a hypercase of, and
// the matrix orders Rust's b between Go's b and c.
func TestNavigateLanguages(t *testing.T) {
	t.Parallel()
	m := grid()
	rb := archive.NewTestID("b", "rust")
	m.Tests = append(m.Tests, Test{Name: rb.String(), ID: rb, Kind: Suite, Consumes: "Sheet", Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Morphisms: []string{}}}})
	cp := &m.Corpora[0]
	cp.Tests = append(cp.Tests, rb.String())
	variant := func(lang string, tests ...archive.TestID) Row {
		in := "sheet/y/perturbation/p/" + lang
		r := Row{Input: in, ID: address(in), Archive: "testdata/sheet/y.txtar", Prefix: "perturbation/p/" + lang + "/", Kind: PerturbationVariant, Name: "p", Flaws: []Stated{}, Hypercases: []Hypercase{}}
		for _, id := range tests {
			r.Hypercases = append(r.Hypercases, Hypercase{Test: id.String(), TestID: id, Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}})
		}
		return r
	}
	cp.Rows = append(cp.Rows, variant("go", goID("a"), goID("c")), variant("rust", rb))
	m.Matrix = NewMatrix(m)
	m.AddStages()
	m.Navigate()
	got := map[string][]string{}
	for _, r := range cp.Rows {
		for _, c := range r.Hypercases {
			got[c.Address] = c.Neighbours
		}
	}
	for address, want := range map[string][]string{
		"sheet/y/perturbation/p/go#a/go":     {"sheet/x/variant/v#a/go", "", "", "sheet/y/perturbation/p/rust#b/rust"},
		"sheet/y/perturbation/p/rust#b/rust": {"", "", "sheet/y/perturbation/p/go#a/go", "sheet/y/perturbation/p/go#c/go"},
		"sheet/y/perturbation/p/go#c/go":     {"sheet/y#c/go", "", "sheet/y/perturbation/p/rust#b/rust", ""},
	} {
		if !slices.Equal(got[address], want) {
			t.Errorf("%s has the neighbours %q, want %q", address, got[address], want)
		}
	}
}

// TestNavigateGoneVariant: given Changes, an input's rows of variants are
// in the order of their first variant that changed, as a page draws them,
// one only the base has included. Here y's perturbation p made a variant
// in Go, at both revisions, and one in Rust only the base has; Rust's
// disappeared, the most significant change, then y's c and Go's variant's
// c changed. So p's row is above y's own, though y changed before Go's
// variant did.
func TestNavigateGoneVariant(t *testing.T) {
	t.Parallel()
	m := grid()
	const in, archive = "sheet/y/perturbation/p/go", "testdata/sheet/y.txtar"
	m.Corpora[0].Rows = append(m.Corpora[0].Rows, Row{Input: in, ID: address(in), Archive: archive, Prefix: "perturbation/p/go/", Kind: PerturbationVariant, Name: "p", Flaws: []Stated{}, Hypercases: []Hypercase{
		{Test: goName("c"), TestID: goID("c"), Present: true, Outcome: "passed", State: "passed", Codes: []string{}, Reads: []string{}, Files: []string{}, Product: []string{}},
	}})
	order := func(name string) TestOrder {
		return TestOrder{Name: name, Langs: []TestLangOrder{{TestLang: TestLang{Lang: "go", Test: goName(name)}}}}
	}
	m.Changes = &Changes{
		Cases: []CaseChange{
			{Archive: archive, Test: goName("c"), Members: []MemberChange{{Input: "sheet/y", Kinds: []string{KindBytes}}, {Input: in, Kinds: []string{KindBytes}}}},
		},
		Rows: []RowOrder{{Group: 0, Inputs: []InputOrder{
			{Archive: archive, Variants: []string{"sheet/y/perturbation/p/rust", "sheet/y", in}},
			{Archive: "testdata/sheet/x.txtar"},
		}}},
		TestGroups: []TestGroupOrder{{Group: 0, Tests: []TestOrder{order("c"), order("a"), order("b")}}},
		Gone:       []GoneVariant{{Archive: archive, Input: "sheet/y/perturbation/p/rust", Kind: PerturbationVariant, Name: "p", Lang: "rust"}},
	}
	m.Matrix = NewMatrix(m)
	m.AddStages()
	m.Navigate()
	got := map[string][]string{}
	for _, r := range m.Corpora[0].Rows {
		for _, c := range r.Hypercases {
			got[c.Address] = c.Neighbours
		}
	}
	for address, want := range map[string][]string{
		in + "#c/go":   {"", "sheet/y#c/go", "", ""},
		"sheet/y#c/go": {in + "#c/go", "", "", ""},
	} {
		if !slices.Equal(got[address], want) {
			t.Errorf("%s has the neighbours %q, want %q", address, got[address], want)
		}
	}
}

// TestNavigateChanged: given a base, every neighbour of every hypercase is a
// hypercase that changed, over the sheets' matrix and changes of four of the
// report's ranks; and a hypercase that didn't change has neighbours too,
// those that did. TestNavigate tests that each is the nearest.
func TestNavigateChanged(t *testing.T) {
	t.Parallel()
	base, head := sheets(), sheets()
	head.Changes = Compare(base, head, slices.Concat(
		ranked(KindBytes, "csv/prices", "calc"),
		ranked(KindOutcome, "sheet/loop", "calc"),
		ranked(KindAppeared, "sheet/divide", "parse"),
		ranked(KindRanges, "sheet/divide/perturbation/looped/go", "print"),
	))
	head.Matrix = NewMatrix(head)
	head.AddStages()
	head.Navigate()
	changed := map[string]bool{}
	for _, cc := range head.Changes.Cases {
		for _, mc := range cc.Members {
			changed[mc.Input+"#"+cc.Test] = true
		}
	}
	reached, fromUnchanged := 0, 0
	for _, cp := range head.Corpora {
		for _, r := range cp.Rows {
			for _, c := range r.Hypercases {
				for _, n := range c.Neighbours {
					if n == "" {
						continue
					}
					if !changed[n] {
						t.Errorf("%s has the neighbour %s, which didn't change", c.Address, n)
					}
					reached++
					if !changed[c.Address] {
						fromUnchanged++
					}
				}
			}
		}
	}
	if reached == 0 || fromUnchanged == 0 {
		t.Errorf("the neighbours reach %d hypercases, %d of them from a hypercase that didn't change; the test needs some of each", reached, fromUnchanged)
	}
}

// TestStageDescriptions: each file of a test's own stage has the
// description of the one output declaration of the test whose pattern
// matches its path, and each file of a file morphism's product that of the
// one product declaration that matches it. A file no declaration
// matches, or more than one does, has none, and so does each file of an
// input view.
func TestStageDescriptions(t *testing.T) {
	t.Parallel()
	m := layouts()
	text := func(s string) Text { return Text{{Text: s}} }
	for i := range m.Tests {
		switch c := &m.Tests[i]; c.ID {
		case goID("parse"):
			c.Outputs = []Output{{Pattern: "parsed.txt", Description: text("Each formula, parsed.")}, {Pattern: "error.txt", Description: text("What doesn't parse.")}}
		case goID("layout"):
			// A product declaration describes a product's file, and an
			// output declaration of the same pattern none of it.
			c.Outputs = []Output{{Pattern: "grid.txt", Description: text("Not the product's.")}}
			c.ProductFiles = []Output{{Pattern: "grid.txt", Description: text("The grid, a name a line.")}}
		case goID("print"):
			// Two patterns match formulas.txt, so no declaration decides it.
			c.Outputs = []Output{{Pattern: "formulas.txt", Description: text("The formulas.")}, {Pattern: "*.txt", Description: text("Any text.")}}
		}
	}
	m.AddStages()
	got := map[string]string{}
	for _, r := range m.Corpora[0].Rows {
		for _, s := range r.Stages {
			for _, f := range s.Files {
				got[r.Input+" "+s.ID+" "+f.Path] = plainText(f.Description)
			}
		}
	}
	want := map[string]string{
		"sheet/divide in sheet/A1":                            "",
		"sheet/divide in sheet/B1":                            "",
		"sheet/divide in sheet/C1":                            "",
		"sheet/divide out/parse/go parsed.txt":                "Each formula, parsed.",
		"sheet/divide out/layout/go grid.txt":                 "The grid, a name a line.",
		"sheet/divide out/print/go formulas.txt":              "",
		"sheet/divide out/render/go page.txt":                 "",
		"sheet/divide/variant/wide in sheet/A1":               "",
		"sheet/divide/variant/wide in sheet/B1":               "",
		"sheet/divide/variant/wide in sheet/C1":               "",
		"sheet/divide/variant/wide variant/wide sheet/A1":     "",
		"sheet/divide/variant/wide variant/wide sheet/B1":     "",
		"sheet/divide/variant/wide variant/wide sheet/C1":     "",
		"sheet/divide/variant/wide variant/wide sheet/D1":     "",
		"sheet/divide/variant/wide out/parse/go error.txt":    "What doesn't parse.",
		"sheet/divide/variant/wide out/print/go formulas.txt": "",
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("the stages' files' descriptions\n got %v\nwant %v", got, want)
	}
}
