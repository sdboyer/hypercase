package registry

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/registrytest"
)

// olderData is a registry of an older format, which only Peek reads.
const olderData = `{"format": 1, "updateVar": "X", "corpusRoot": "step05", "rootPackage": true,
	"properties": [{"name": "circular", "description": "A loop."}],
	"suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet",
		"outputs": [{"pattern": "stdout.txt", "description": "What it prints."}], "rejects": ["circular"]}]}`

// TestParse: a registry of this hypercase's format reads back as what was
// marshaled; one of another format, older or newer, is a FormatError that
// names it; and what is no registry is refused as none. Marshal sorts a
// column's paths by corpus, and keeps each path's lifts in their order,
// the nearest to the column first, writing none as [], sorts the corpus
// checks by name, and records whether each suite has a probe. A registry
// the update couldn't have written is refused: one whose paths it
// couldn't have planned, that records an Inputs registration refuses,
// that lists a corpus check twice, or that doesn't say whether a suite
// has a probe.
func TestParse(t *testing.T) {
	now := parseNow()
	got, err := Parse(now.Marshal())
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got.Marshal(), now.Marshal()) {
		t.Errorf("format %d read back as\n%s\nwant\n%s", Format, got.Marshal(), now.Marshal())
	}
	// Marshal sorts the perturbations by name, and their properties.
	if trs := got.Types[0].Perturbations; trs[0].Name != "looped" || !slices.Equal(trs[1].Keeps, []string{"circular", "dangling"}) || trs[0].Keeps == nil {
		t.Errorf("the perturbations are written as %+v", trs)
	}
	if want := []Check{{Name: "codes", Description: "Lists the codes."}, {Name: "rejected", Description: "Lists the rejected cells."}}; !slices.Equal(got.Checks, want) {
		t.Errorf("the corpus checks are written as %+v, want %+v", got.Checks, want)
	}
	if p, q := got.Suites[0].Probe, got.Suites[1].Probe; p == nil || !*p || q == nil || *q || !bytes.Contains(now.Marshal(), []byte(`"probe": true,`)) || !bytes.Contains(now.Marshal(), []byte(`"probe": false,`)) {
		t.Errorf("the suites' probes are written as %v and %v, and the registry as\n%s", p, q, now.Marshal())
	}
	wantPaths := []Path{{Corpus: "csv", Lifts: []string{"resolve", "parse", "import"}}, {Corpus: "sheet", Lifts: []string{"resolve", "parse"}}}
	if ps := got.Suites[1].Paths; !reflect.DeepEqual(ps, wantPaths) {
		t.Errorf("evaluate's paths are written as %+v, want %+v", ps, wantPaths)
	}
	if ps := got.Lifts[1].Paths; len(ps) != 1 || ps[0].Lifts == nil || !bytes.Contains(now.Marshal(), []byte(`"corpus": "sheet",
          "lifts": []`)) {
		t.Errorf("parse's path is written as %+v, and the registry as\n%s", ps, now.Marshal())
	}

	// A registry the update couldn't have written is refused.
	for _, tt := range byHand {
		r, err := Parse(now.Marshal())
		if err != nil {
			t.Fatal(err)
		}
		tt.edit(r)
		data, err := json.MarshalIndent(r, "", "  ")
		if err != nil {
			t.Fatal(err)
		}
		if _, err := Parse(data); err == nil || !strings.Contains(err.Error(), tt.want) {
			t.Errorf("a registry edited by hand: got %v, want %q", err, tt.want)
		}
	}
	// A registry without "checks" is refused, as one whose checks are null
	// is: from format 9, a registry with no checks lists none.
	var m map[string]any
	if err := json.Unmarshal(now.Marshal(), &m); err != nil {
		t.Fatal(err)
	}
	delete(m, "checks")
	if data, err := json.Marshal(m); err != nil {
		t.Fatal(err)
	} else if _, err := Parse(data); err == nil || err.Error() != "the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none" {
		t.Errorf("a registry without checks: got %v", err)
	}

	for _, data := range []string{olderData, fmt.Sprintf(`{"format": %d}`, Format+1)} {
		_, err = Parse([]byte(data))
		var fe *FormatError
		want := 1
		if data != olderData {
			want = Format + 1
		}
		if !errors.As(err, &fe) || fe.Format != want {
			t.Errorf("format %d: got %v, want a FormatError", want, err)
		}
	}

	for _, bad := range []string{
		`{"format": 0}`,
		`{"updateVar": "X"}`,
		`{"format": "3"}`,
		fmt.Sprintf(`{"format": %d, "a field this hypercase doesn't know": []}`, Format),
		`[]`,
	} {
		if _, err := Parse([]byte(bad)); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry") {
			t.Errorf("%s: got %v, want it refused as no registry", bad, err)
		}
	}
}

// parseNow is a registry of today's format that the update could have
// written, with a column of each kind, and paths and output declarations
// of each kind Parse checks.
func parseNow() Registry {
	return Registry{
		UpdateVar: "X", CorpusRoot: ".", Positions: true,
		IssueLinks: []IssueLink{{Pattern: `sheets#(\d+)`, URL: "https://example.com/$1"}},
		Types: []Type{{Dir: "sheet", Description: "A sheet.", GoType: "example.com/m.Sheet", Perturbations: []Perturbation{
			{Name: "renamed", Description: "Moves.", Gives: []string{}, Keeps: []string{"dangling", "circular"}, Probe: true},
			{Name: "looped", Description: "Loops.", Gives: []string{"circular"}, Owned: true},
		}}},
		Suites: []Suite{{
			Name: "calc", Description: "Runs calc.", Consumes: RawInput, Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet"}}, Probe: new(true),
			Outputs: []Output{
				{Pattern: "stdout.txt", Description: "What it prints.", Inputs: InputsFunc},
				{Pattern: "error.txt", Description: "Why it fails.", Inputs: InputsPositions},
			},
			Rejects: []string{"circular"},
		}, {
			Name: "evaluate", Description: "Evaluates.", Consumes: "*example.com/m.Graph", Corpora: []string{"sheet", "csv"},
			Paths: []Path{{Corpus: "sheet", Lifts: []string{"resolve", "parse"}}, {Corpus: "csv", Lifts: []string{"resolve", "parse", "import"}}}, Probe: new(false),
			Outputs: []Output{
				{Pattern: "values.txt", Description: "The values.", Inputs: InputsNone},
				{Pattern: "e*", Description: "Its e files.", Inputs: InputsAll},
			},
		}},
		Lifts: []Lift{
			{Name: "parse", Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet"}},
				Outputs: []Output{{Pattern: "error.txt", Description: "Why it fails.", Inputs: InputsAll}}},
			{Name: "resolve", Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Lifts: []string{"parse"}}}},
			// A product file's pattern may match error.txt: no product file
			// is a cell's error.txt.
			{Name: "import", Corpora: []string{"csv"}, Paths: []Path{{Corpus: "csv"}}, Bytes: true,
				ProductFiles: []Output{{Pattern: "*", Description: "A file.", Inputs: InputsFunc}}},
		},
		Checks: []Check{{Name: "rejected", Description: "Lists the rejected cells."}, {Name: "codes", Description: "Lists the codes."}},
	}
}

// byHand are edits of parseNow's registry, read back by Parse, that the
// update couldn't have written, each with what Parse's error says. Each is
// written by hand, as Marshal, which sorts, doesn't write it.
var byHand = []struct {
	edit func(r *Registry)
	want string
}{
	{func(r *Registry) { r.Suites[1].Paths = r.Suites[1].Paths[1:] }, "the suite evaluate runs over testdata/csv/ and testdata/sheet/, and has paths from testdata/sheet/, where a registry gives each column one path from each corpus it runs over, in the same order"},
	{func(r *Registry) { slices.Reverse(r.Suites[1].Paths) }, "the suite evaluate runs over testdata/csv/ and testdata/sheet/, and has paths from testdata/sheet/ and testdata/csv/,"},
	{func(r *Registry) { r.Suites[1].Paths = append(r.Suites[1].Paths, r.Suites[1].Paths[1]) }, "has paths from testdata/csv/, testdata/sheet/ and testdata/sheet/,"},
	{func(r *Registry) { r.Suites[0].Paths = nil }, "the suite calc runs over testdata/sheet/, and has paths from none,"},
	{func(r *Registry) { r.Lifts[2].Paths = nil }, "the lift resolve runs over testdata/sheet/, and has paths from none,"},
	{func(r *Registry) { r.Suites[1].Paths[0].Lifts[2] = "nosuch" }, "the suite evaluate's path from testdata/csv/ names nosuch, and the registry lists no lift of that name, where every lift on a column's path is one its package registers"},
	{func(r *Registry) { r.Lifts[2].Paths[0].Lifts = []string{"resolve"} }, "the lift resolve's path from testdata/sheet/ names the lift itself, where a column's path names the lifts before it"},
	{func(r *Registry) {
		r.Lifts[2].Corpora = []string{"sheet", "sheet"}
		r.Lifts[2].Paths = append(r.Lifts[2].Paths, r.Lifts[2].Paths[0])
	}, "the lift resolve runs over testdata/sheet/ twice, where a registry lists each corpus a column runs over once"},
	{func(r *Registry) { r.Suites[0].Paths[0].Lifts = []string{"parse"} }, "the suite calc consumes the raw input view, and its path from testdata/sheet/ names parse, where a suite over the raw input view passes through no lift"},
	{func(r *Registry) { r.Suites[1].Paths[1].Lifts = []string{"resolve", "parse", "parse"} }, "the suite evaluate's path from testdata/sheet/ names parse twice, where a column's path names each lift before it once"},
	{func(r *Registry) { r.Lifts = append(r.Lifts, r.Lifts[2]) }, "the registry lists the lift resolve twice, where each suite and lift a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites = append(r.Suites, r.Suites[0]) }, "the registry lists the suite calc twice, where each suite and lift a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites[0].Name = "parse" }, "the registry lists a suite and a lift named parse, where each suite and lift a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites[0].Outputs[1].Inputs = "" }, `the suite calc declares the output stdout.txt with inputs "", where a registry records "func", "positions", "all" or "none"`},
	{func(r *Registry) { r.Lifts[0].ProductFiles[0].Inputs = "lines" }, `the lift import declares the product file * with inputs "lines", where a registry records "func", "positions", "all" or "none"`},
	{func(r *Registry) { r.Suites[1].Outputs[1].Inputs = InputsPositions }, `the suite evaluate declares the output values.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions`},
	{func(r *Registry) { r.Lifts[0].ProductFiles[0] = Output{Pattern: "error.txt", Inputs: InputsPositions} }, `the lift import declares the product file error.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions`},
	{func(r *Registry) { r.Suites[1].Outputs[0].Inputs = InputsFunc }, `the suite evaluate declares the output e* with inputs "func", and the pattern matches error.txt, where error.txt's ranges come from Positions or the whole input view, never from a function`},
	{func(r *Registry) { r.Lifts[1].Outputs[0].Inputs = InputsFunc }, `the lift parse declares the output error.txt with inputs "func", and the pattern matches error.txt,`},
	{func(r *Registry) { r.Checks = nil }, "the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none"},
	{func(r *Registry) { r.Checks = append(r.Checks, Check{Name: "codes", Description: "Lists them again."}) }, "the registry lists the corpus check codes twice, where each corpus check a package registers has a name of its own"},
	{func(r *Registry) { r.Suites[1].Probe = nil }, "the registry doesn't say whether the suite evaluate has a probe, where a registry records it for each suite"},
}

// TestParseAny: a registry of each format from Oldest to Format reads in
// today's form, holding what its format holds; one that holds a key a
// later format added is no registry; and a format older than Oldest or
// newer than Format is a FormatError that names it. Parse still reads
// Format alone. ParseAny refuses what Parse would refuse at the registry's
// format: each of byHand's edits breaks one of Parse's checks, each check
// is broken by one of them, and an edited registry, given at each format,
// is refused with the check's error from the format the check holds from,
// and read before it. A check holds from the first format that can show
// what breaks it: a format before it can't show one of its edits.
func TestParseAny(t *testing.T) {
	// A format 3 registry, as hypercase's main branch wrote it: corpus
	// types with no transforms, as perturbations were named until format
	// 11, no codes, and suites with no classifier.
	const v3 = `{"format": 3, "updateVar": "X", "corpusRoot": ".", "rootPackage": true,
	"issueLinks": [{"pattern": "sheets#(\\d+)", "url": "https://example.com/$1"}],
	"properties": [{"name": "circular", "description": "A loop."}],
	"types": [{"dir": "sheet", "description": "A sheet.", "goType": "example.com/m.Sheet"}],
	"lifts": [],
	"suites": [{"name": "calc", "description": "Runs calc.", "consumes": "io/fs.FS", "corpora": ["sheet"],
		"outputs": [{"pattern": "stdout.txt", "description": "What it prints."}], "rejects": ["circular"]}]}`
	v4 := strings.Replace(v3, `"format": 3`, `"format": 4`, 1)
	v4 = strings.Replace(v4, `"goType": "example.com/m.Sheet"}`, `"goType": "example.com/m.Sheet",
		"transforms": [{"name": "looped", "description": "Loops.", "gives": ["circular"], "keeps": [], "probe": false, "owned": true}]}`, 1)
	// A format 5 registry, which says whether the project supplies Codes
	// and gives each suite's classifier, with a lift that says nothing of
	// bytes or a product's files.
	v5 := strings.Replace(v4, `"format": 4`, `"format": 5`, 1)
	v5 = strings.Replace(v5, `"rootPackage": true,`, `"rootPackage": true, "codes": false,`, 1)
	v5 = strings.Replace(v5, `"rejects": ["circular"]}`, `"rejects": ["circular"], "classifier": null}`, 1)
	v5 = strings.Replace(v5, `"lifts": []`, `"lifts": [{"name": "parse", "description": "Parses.", "input": "example.com/m.Sheet",
		"product": "example.com/m.Parsed", "owned": true, "corpora": ["sheet"], "outputs": [], "rejects": []}]`, 1)
	// A format 6 registry, whose lift says whether it is a bytes lift and
	// declares its product's files, and whose columns give no paths.
	v6 := strings.Replace(v5, `"format": 5`, `"format": 6`, 1)
	v6 = strings.Replace(v6, `"owned": true, "corpora"`, `"owned": true, "bytes": false, "corpora"`, 1)
	v6 = strings.Replace(v6, `"rejects": []}]`, `"rejects": [], "productFiles": []}]`, 1)
	// A format 7 registry, whose columns give their paths, and whose output
	// declarations say nothing of Inputs, nor the registry of Positions.
	v7 := strings.Replace(v6, `"format": 6`, `"format": 7`, 1)
	v7 = strings.Replace(v7, `"corpora": ["sheet"], "outputs": []`, `"corpora": ["sheet"], "paths": [{"corpus": "sheet", "lifts": []}], "outputs": [{"pattern": "error.txt", "description": "Why it fails."}]`, 1)
	v7 = strings.Replace(v7, `"productFiles": []`, `"productFiles": [{"pattern": "sheet/*", "description": "A cell."}]`, 1)
	v7 = strings.Replace(v7, `"consumes": "io/fs.FS", "corpora": ["sheet"],`, `"consumes": "io/fs.FS", "corpora": ["sheet"], "paths": [{"corpus": "sheet", "lifts": []}],`, 1)
	// A format 8 registry, whose output declarations say what their Inputs
	// state, and which says whether the project supplies Positions, but
	// lists no corpus checks.
	v8 := strings.Replace(v7, `"format": 7`, `"format": 8`, 1)
	v8 = strings.Replace(v8, `"rootPackage": true,`, `"rootPackage": true, "positions": false,`, 1)
	v8 = strings.Replace(v8, `"description": "Why it fails."}`, `"description": "Why it fails.", "inputs": "all"}`, 1)
	v8 = strings.Replace(v8, `"description": "A cell."}`, `"description": "A cell.", "inputs": "func"}`, 1)
	v8 = strings.Replace(v8, `"description": "What it prints."}`, `"description": "What it prints.", "inputs": "all"}`, 1)
	// A format 9 registry, which lists its corpus checks, but doesn't say
	// whether its suite has a probe.
	v9 := strings.Replace(v8, `"format": 8`, `"format": 9`, 1)
	v9 = strings.Replace(v9, `"rootPackage": true,`, `"rootPackage": true, "checks": [],`, 1)
	// A format 10 registry, which says whether its suite has a probe, and
	// still names its corpus type's perturbations transforms.
	v10 := strings.Replace(v9, `"format": 9`, `"format": 10`, 1)
	v10 = strings.Replace(v10, `"rejects": ["circular"], "classifier": null}`, `"rejects": ["circular"], "classifier": null, "probe": false}`, 1)
	for _, tt := range []struct {
		data                 string
		format               int
		perturbations, lifts int
	}{
		{v3, 3, 0, 0},
		{v4, 4, 1, 0},
		{v5, 5, 1, 1},
		{v6, 6, 1, 1},
		{v7, 7, 1, 1},
		{v8, 8, 1, 1},
		{v9, 9, 1, 1},
		{v10, 10, 1, 1},
		// Decoding matches keys without regard to case, and so does the
		// rename.
		{strings.NewReplacer(`"transforms":`, `"Transforms":`, `"types":`, `"Types":`).Replace(v10), 10, 1, 1},
	} {
		g, err := ParseAny([]byte(tt.data))
		if err != nil {
			t.Errorf("format %d: %v", tt.format, err)
			continue
		}
		var outputs []Output
		for _, l := range g.Lifts {
			outputs = slices.Concat(outputs, l.Outputs, l.ProductFiles)
		}
		if g.Format != tt.format || g.CorpusRoot != "." || !g.RootPackage || len(g.IssueLinks) != 1 ||
			len(g.Properties) != 1 || len(g.Suites) != 1 || g.Suites[0].Outputs[0].Pattern != "stdout.txt" ||
			len(g.Types) != 1 || len(g.Types[0].Perturbations) != tt.perturbations || g.Codes || g.Suites[0].Classifier != nil ||
			len(g.Lifts) != tt.lifts || slices.ContainsFunc(g.Lifts, func(l Lift) bool { return l.Bytes }) ||
			tt.format < 6 && slices.ContainsFunc(g.Lifts, func(l Lift) bool { return l.ProductFiles != nil }) ||
			tt.format < 7 && (g.Suites[0].Paths != nil || slices.ContainsFunc(g.Lifts, func(l Lift) bool { return l.Paths != nil })) ||
			tt.format >= 7 && (len(g.Suites[0].Paths) != 1 || len(outputs) != 2) ||
			g.Positions || slices.ContainsFunc(append(outputs, g.Suites[0].Outputs...), func(o Output) bool { return (o.Inputs != "") != (tt.format >= 8) }) ||
			(g.Checks != nil) != (tt.format >= 9) ||
			(g.Suites[0].Probe != nil) != (tt.format >= 10) ||
			tt.perturbations > 0 && g.Types[0].Perturbations[0].Name != "looped" {
			t.Errorf("format %d reads as %+v", tt.format, g)
		}
		if _, err := Parse([]byte(tt.data)); !errors.As(err, new(*FormatError)) {
			t.Errorf("Parse of format %d: got %v, want a FormatError", tt.format, err)
		}
	}
	now := Registry{CorpusRoot: ".", Codes: true, Positions: true, Suites: []Suite{{Name: "evaluate", Classifier: &Classifier{Name: "div-zero", Description: "Divides by zero."},
		Corpora: []string{"csv"}, Paths: []Path{{Corpus: "csv", Lifts: []string{"import"}}}, Probe: new(true),
		Outputs: []Output{{Pattern: "error.txt", Description: "Why it fails.", Inputs: InputsPositions}}}},
		Lifts:  []Lift{{Name: "import", Bytes: true, ProductFiles: []Output{{Pattern: "sheet/*", Description: "A cell.", Inputs: InputsFunc}}, Corpora: []string{"csv"}, Paths: []Path{{Corpus: "csv"}}}},
		Checks: []Check{{Name: "codes", Description: "Lists the codes."}}}
	if g, err := ParseAny(now.Marshal()); err != nil || !bytes.Equal(g.Marshal(), now.Marshal()) || len(g.Checks) != 1 || g.Suites[0].Probe == nil || !*g.Suites[0].Probe {
		t.Errorf("format %d: got %+v, %v", Format, g, err)
	}
	// Today's behavior: Marshal writes today's format whatever the
	// registry holds, so a format 9 registry, which records no probe,
	// marshals to bytes Parse refuses. Waits on sdboyer/hypercase#96.
	if g, err := ParseAny([]byte(v9)); err != nil {
		t.Errorf("format 9: %v", err)
	} else if _, err := Parse(g.Marshal()); err == nil || !strings.Contains(err.Error(), "the registry doesn't say whether the suite calc has a probe") {
		t.Errorf("Parse of a format 9 registry, marshaled: got %v, want a refusal of its suite's null probe", err)
	}

	for _, tt := range []struct{ data, want string }{
		{strings.Replace(v3, `"goType": "example.com/m.Sheet"}`, `"goType": "example.com/m.Sheet", "transforms": []}`, 1), "it is not a registry: it holds format 3, and types[].transforms, which format 4 added"},
		{strings.Replace(v3, `"rootPackage": true,`, `"rootPackage": true, "codes": false,`, 1), "it is not a registry: it holds format 3, and codes, which format 5 added"},
		{strings.Replace(v4, `"rootPackage": true,`, `"rootPackage": true, "codes": null,`, 1), "it is not a registry: it holds format 4, and codes, which format 5 added"},
		{strings.Replace(v4, `"rejects": ["circular"]}`, `"rejects": ["circular"], "classifier": null}`, 1), "it is not a registry: it holds format 4, and suites[].classifier, which format 5 added"},
		{strings.Replace(v5, `"owned": true, "corpora"`, `"owned": true, "bytes": false, "corpora"`, 1), "it is not a registry: it holds format 5, and lifts[].bytes, which format 6 added"},
		{strings.Replace(v5, `"rejects": []}]`, `"rejects": [], "productFiles": null}]`, 1), "it is not a registry: it holds format 5, and lifts[].productFiles, which format 6 added"},
		{strings.Replace(v6, `"corpora": ["sheet"], "outputs": []`, `"corpora": ["sheet"], "paths": [], "outputs": []`, 1), "it is not a registry: it holds format 6, and lifts[].paths, which format 7 added"},
		{strings.Replace(v6, `"consumes": "io/fs.FS", "corpora": ["sheet"],`, `"consumes": "io/fs.FS", "corpora": ["sheet"], "paths": [{"corpus": "sheet", "lifts": []}],`, 1), "it is not a registry: it holds format 6, and suites[].paths, which format 7 added"},
		{strings.Replace(v7, `"description": "Why it fails."}`, `"description": "Why it fails.", "inputs": null}`, 1), "it is not a registry: it holds format 7, and lifts[].outputs[].inputs, which format 8 added"},
		{strings.Replace(v7, `"description": "A cell."}`, `"description": "A cell.", "inputs": "func"}`, 1), "it is not a registry: it holds format 7, and lifts[].productFiles[].inputs, which format 8 added"},
		{strings.Replace(v7, `"rootPackage": true,`, `"rootPackage": true, "positions": false,`, 1), "it is not a registry: it holds format 7, and positions, which format 8 added"},
		{strings.Replace(v7, `"description": "What it prints."}`, `"description": "What it prints.", "inputs": "all"}`, 1), "it is not a registry: it holds format 7, and suites[].outputs[].inputs, which format 8 added"},
		{strings.Replace(v8, `"rootPackage": true,`, `"rootPackage": true, "checks": [],`, 1), "it is not a registry: it holds format 8, and checks, which format 9 added"},
		{strings.Replace(v8, `"rootPackage": true,`, `"rootPackage": true, "checks": null,`, 1), "it is not a registry: it holds format 8, and checks, which format 9 added"},
		// v8, at format 9, holds no "checks" key.
		{strings.Replace(v8, `"format": 8`, `"format": 9`, 1), "the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none"},
		{strings.Replace(v9, `"consumes": "io/fs.FS",`, `"consumes": "io/fs.FS", "probe": false,`, 1), "it is not a registry: it holds format 9, and suites[].probe, which format 10 added"},
		{strings.Replace(v9, `"consumes": "io/fs.FS",`, `"consumes": "io/fs.FS", "probe": null,`, 1), "it is not a registry: it holds format 9, and suites[].probe, which format 10 added"},
		// v9, at format 10, doesn't say whether its suite has a probe.
		{strings.Replace(v9, `"format": 9`, `"format": 10`, 1), "the registry doesn't say whether the suite calc has a probe, where a registry records it for each suite"},
		{strings.Replace(v4, `"rejects": ["circular"]}`, `"rejects": ["circular"], "later": 1}`, 1), `it is not a registry: json: unknown field "later"`},
		// Format 11 renamed types[].transforms types[].perturbations.
		{strings.Replace(v10, `"transforms":`, `"perturbations":`, 1), "it is not a registry: it holds format 10, and types[].perturbations, the name format 11 gave types[].transforms"},
		{strings.Replace(v3, `"goType": "example.com/m.Sheet"}`, `"goType": "example.com/m.Sheet", "perturbations": []}`, 1), "it is not a registry: it holds format 3, and types[].perturbations, which format 4 added as types[].transforms, and format 11 renamed"},
		{strings.Replace(v10, `"format": 10`, `"format": 11`, 1), `it is not a registry: json: unknown field "transforms"`},
		{strings.Replace(v10, `"transforms":`, `"Perturbations":`, 1), "it is not a registry: it holds format 10, and types[].perturbations, the name format 11 gave types[].transforms"},
		// An object of an older format with two keys that match, exactly or
		// but for case, is refused, since what the checks of what a later
		// format added or renamed see of them turns on their order: an
		// empty types beside types hides their perturbations, or their
		// transforms, and an empty Suites after suites hides their probes.
		{strings.Replace(v10, `"transforms":`, `"Transforms": [], "transforms":`, 1), `it is not a registry: it has the keys "Transforms" and "transforms" in one object at types[0], which decoding doesn't tell apart`},
		{strings.Replace(v10, `"types":`, `"Types": [], "types":`, 1), `it is not a registry: it has the keys "Types" and "types" in one object, which decoding doesn't tell apart`},
		{strings.Replace(v3, `"types":`, `"Types": [], "types":`, 1), `it is not a registry: it has the keys "Types" and "types" in one object, which decoding doesn't tell apart`},
		{strings.Replace(strings.Replace(v10, `"transforms":`, `"perturbations":`, 1), `"lifts":`, `"Types": [], "lifts":`, 1), `it is not a registry: it has the keys "types" and "Types" in one object, which decoding doesn't tell apart`},
		{strings.Replace(v10, `"lifts":`, `"Types": [], "lifts":`, 1), `it is not a registry: it has the keys "types" and "Types" in one object, which decoding doesn't tell apart`},
		{strings.Replace(strings.Replace(v10, `"transforms":`, `"perturbations":`, 1), `"lifts":`, `"types": [], "lifts":`, 1), `it is not a registry: it has the keys "types" and "types" in one object, which decoding doesn't tell apart`},
		{strings.Replace(v10, `"lifts":`, `"types": [], "lifts":`, 1), `it is not a registry: it has the keys "types" and "types" in one object, which decoding doesn't tell apart`},
		{strings.TrimSuffix(strings.Replace(v9, `"consumes": "io/fs.FS",`, `"consumes": "io/fs.FS", "probe": false,`, 1), "}") + `, "Suites": []}`, `it is not a registry: it has the keys "suites" and "Suites" in one object, which decoding doesn't tell apart`},
		// Registration has refused a second column of one name, and
		// listed each corpus a column runs over once, since format 3.
		{strings.Replace(v3, `"suites": [{"name": "calc"`, `"suites": [{"name": "calc", "description": "Runs calc again.", "consumes": "io/fs.FS", "corpora": ["sheet"], "outputs": [], "rejects": []}, {"name": "calc"`, 1), "the registry lists the suite calc twice,"},
		{strings.Replace(v3, `"corpora": ["sheet"]`, `"corpora": ["sheet", "sheet"]`, 1), "the suite calc runs over testdata/sheet/ twice,"},
		{`{"format": 0}`, "it is not a registry: it holds no format version"},
		// A registry of any format names its corpus root, as Peek requires.
		{strings.Replace(v10, `"corpusRoot": ".",`, ``, 1), "it is not a registry: it names no corpus root"},
		{strings.Replace(v10, `"corpusRoot": "."`, `"corpusRoot": null`, 1), "it is not a registry: it names no corpus root"},
		// One of an older format whose twin keys would leave it no corpus
		// root is refused for its twin keys.
		{strings.Replace(v10, `"corpusRoot": ".",`, `"corpusRoot": ".", "CorpusRoot": null,`, 1), `it is not a registry: it has the keys "corpusRoot" and "CorpusRoot" in one object, which decoding doesn't tell apart`},
		{strings.Replace(string(now.Marshal()), `"corpusRoot": ".",`, ``, 1), "it is not a registry: it names no corpus root"},
		{`[]`, "it is not a registry"},
	} {
		if _, err := ParseAny([]byte(tt.data)); err == nil || !strings.HasPrefix(err.Error(), tt.want) {
			t.Errorf("%.60s…: got %v, want %q", tt.data, err, tt.want)
		}
	}
	// A decoding error of a registry it renamed nothing of is decoding's
	// own, of the registry's bytes.
	{
		data := []byte(strings.Replace(v3, `"description": "A sheet."`, `"description": 5`, 1))
		_, err := ParseAny(data)
		_, want := decode(data)
		var got, own *json.UnmarshalTypeError
		if !errors.As(err, &got) || !errors.As(want, &own) || got.Offset != own.Offset {
			t.Errorf("format 3 with a number for a description: got %v, want the error of decoding it, %v", err, want)
		}
	}
	// A value of the wrong type for one of the lists of objects that the
	// checks of what a later format added or renamed read is reported as
	// decoding reports it, against Registry, at today's format and at an
	// older one, where it says which keys it renamed.
	for _, path := range objectLists(reflect.TypeFor[presence](), "") {
		for _, wrong := range []any{map[string]any{}, []any{5}} {
			for _, base := range [][]byte{now.Marshal(), []byte(v10)} {
				var v any
				if err := json.Unmarshal(base, &v); err != nil {
					t.Fatal(err)
				}
				if setAt(v, strings.Split(path, "."), wrong) == 0 {
					t.Fatalf("the registry has no %s to give a value of the wrong type", path)
				}
				data, err := json.Marshal(v)
				if err != nil {
					t.Fatal(err)
				}
				renamed, did, err := renameKey(data, "types[].transforms", "types[].perturbations")
				if err != nil {
					t.Fatal(err)
				}
				_, derr := decode(renamed)
				if derr == nil {
					t.Fatalf("%s as %v: decoding it succeeds", path, wrong)
				}
				want := derr.Error()
				if did {
					want += " (it reads types[].transforms as types[].perturbations)"
				}
				if _, err := ParseAny(data); err == nil || err.Error() != want {
					t.Errorf("%s as %v, at %.13s: got %v, want %s", path, wrong, base, err, want)
				}
			}
		}
	}
	// A decoding error says which keys it renamed, since its paths are of
	// the renamed registry.
	for _, data := range []string{
		strings.Replace(v10, `"transforms": [{"name": "looped", "description": "Loops.", "gives": ["circular"], "keeps": [], "probe": false, "owned": true}]`, `"transforms": "looped"`, 1),
		strings.Replace(v10, `"gives": ["circular"]`, `"gives": "circular"`, 1),
	} {
		_, err := ParseAny([]byte(data))
		if err == nil || !strings.HasPrefix(err.Error(), "it is not a registry: json: cannot unmarshal string") || !strings.HasSuffix(err.Error(), " (it reads types[].transforms as types[].perturbations)") {
			t.Errorf("%.60s…: got %v, want a decoding error that says it reads types[].transforms as types[].perturbations", data, err)
		}
	}
	for _, format := range []int{1, 2, Format + 1} {
		_, err := ParseAny(fmt.Appendf(nil, `{"format": %d}`, format))
		var fe *FormatError
		if !errors.As(err, &fe) || fe.Format != format {
			t.Errorf("format %d: got %v, want a FormatError", format, err)
		}
	}

	// ParseAny refuses what Parse would refuse at the registry's format.
	// parseNow's registry, and each of byHand's edits of it, is given at
	// each format, holding only the keys of that format.
	keys := formatKeys(t)
	at := func(r *Registry, f int) []byte {
		t.Helper()
		data, err := json.Marshal(r)
		if err != nil {
			t.Fatal(err)
		}
		var v any
		if err := json.Unmarshal(data, &v); err != nil {
			t.Fatal(err)
		}
		m := shape(v, "", func(k string) bool { return slices.Contains(keys[f], k) }, "").(map[string]any)
		m["format"] = f
		if data, err = json.Marshal(m); err != nil {
			t.Fatal(err)
		}
		return data
	}
	base := parseNow()
	for f := Oldest; f <= Format; f++ {
		if _, err := ParseAny(at(&base, f)); err != nil {
			t.Errorf("parseNow's registry, at format %d: %v", f, err)
		}
	}
	// Each of byHand's edits breaks one of Parse's checks, and each check
	// is broken by one of them, so that every check is tried at every
	// format. A check holds from the format that added what it checks, so
	// the format before it reads one of its edits as the unedited registry:
	// that holds each check's format in parseChecks to the formats' keys.
	unedited, err := Parse(base.Marshal())
	if err != nil {
		t.Fatal(err)
	}
	broken := make([]bool, len(parseChecks))
	hidden := make([]bool, len(parseChecks))
	for _, e := range byHand {
		r, err := Parse(base.Marshal())
		if err != nil {
			t.Fatal(err)
		}
		e.edit(r)
		var by []int
		for i, c := range parseChecks {
			if c.check(r) != nil {
				by = append(by, i)
			}
		}
		if len(by) != 1 {
			t.Errorf("the registry edited by hand that Parse refuses with %q breaks %d of Parse's checks, where each of byHand's edits breaks one", e.want, len(by))
			continue
		}
		c := parseChecks[by[0]]
		broken[by[0]] = true
		if c.format > Oldest && bytes.Equal(at(r, c.format-1), at(unedited, c.format-1)) {
			hidden[by[0]] = true
		}
		want := c.check(r).Error()
		for f := Oldest; f <= Format; f++ {
			switch _, err := ParseAny(at(r, f)); {
			case f >= c.format && (err == nil || err.Error() != want):
				t.Errorf("a format %d registry, edited by hand to break %s, which holds from format %d: got %v, want %q", f, checkName(c.check), c.format, err, want)
			case f < c.format && err != nil:
				t.Errorf("a format %d registry, edited by hand to break %s, which holds from format %d: got %v, want it read", f, checkName(c.check), c.format, err)
			}
		}
	}
	for i, c := range parseChecks {
		switch {
		case !broken[i]:
			t.Errorf("none of byHand's edits breaks %s, which holds from format %d: give byHand an edit that breaks it alone.", checkName(c.check), c.format)
		case c.format > Oldest && !hidden[i]:
			t.Errorf("each of byHand's edits that breaks %s shows at format %d, before the format %d it holds from, where a check holds from the first format that can show what breaks it", checkName(c.check), c.format-1, c.format)
		}
	}
}

// checkName names one of Parse's checks.
func checkName(check func(*Registry) error) string {
	name := runtime.FuncForPC(reflect.ValueOf(check).Pointer()).Name()
	return name[strings.LastIndex(name, ".")+1:]
}

// formatKeys returns the key paths of each format from Oldest to Format,
// as testdata/keys-<N>.txt holds them.
func formatKeys(t *testing.T) map[int][]string {
	t.Helper()
	keys := map[int][]string{}
	for f := Oldest; f <= Format; f++ {
		data, err := os.ReadFile(keysFile(f))
		if err != nil {
			t.Fatal(err)
		}
		keys[f] = strings.Fields(string(data))
	}
	return keys
}

// keysFile is the file that holds format f's key paths.
func keysFile(f int) string {
	return filepath.Join("testdata", fmt.Sprintf("keys-%d.txt", f))
}

// keysVar writes today's format's keys, as it writes the module's other
// goldens.
const keysVar = "HYPERCASE_UPDATE_GOLDEN"

// frozenKeys holds the SHA-256 sum of testdata/keys-<N>.txt for each format
// N from Oldest to today's. A format that is no longer today's is history:
// some commit of main holds registries of it, and its keys never change.
// Today's keys change only with its sum, by hand: once a commit of main
// holds today's format, a change to its keys is a new format, which only
// the person changing them knows, so no update rewrites the sum.
var frozenKeys = map[int]string{
	3:  "5de45696f0737fd8e97d96e72ad6d26e45ab1daac642f49933226e152e590760",
	4:  "504994ef22efd44b15d7ac406d4f8d1be76d1c6c4ebc07a8451d89fd9f1c1e95",
	5:  "ee647b477b5596ed4f4377538de3840c72a76c139300f735db39d12b15b2f3ed",
	6:  "8296bfb2da3b7ab45e4e249079e81a8f51cc23de8fb2a204e4632029c3e662e4",
	7:  "10ed6d7e887c1f6afc455f8de8f6cbdc4c1184ee7e34ba900faced74b4fbcd3f",
	8:  "814db4c29a8ee83244465ac6dcda61e31eb7609e36400a01c96c9b71e740790e",
	9:  "ca550388eaeffc7e48d45af5036c875b605122fe53c7a1edf9abcf166e1e9fb6",
	10: "a7e1ef0aecee6137901956bde5192323ed111a67859c8eb751abb12a074e94b9",
	11: "9e88eda38202b2622a075075d564fcfc2883a79dcc2d134b80de64425c0fe96c",
}

// TestFormatKeys: testdata/keys-<N>.txt holds the key paths of a registry
// of format N, as encoding/json writes them, each written while its format
// was today's, and frozen by its sum in frozenKeys, today's too. ParseAny's
// added and renamed tables are what they say each format added and
// renamed. No format drops a key an older one holds, unless renamed gives
// it a new name at that format, which the format has, below which it has
// each key the old name had. A key a format adds, whose parent the
// format before it holds, is in added, at that format. A registry of each
// format, holding every key its format holds, by the names it gives them,
// reads, with its corpus type's perturbations; with any key a later format
// added, null or not, is refused as no registry, by that key and the
// format that added it; and with a key by the name a later format gave it,
// null or not, is refused as no registry, by that name, the format and the
// old name. One of a format that renamed a key, with the key by its old
// name, is refused. HYPERCASE_UPDATE_GOLDEN=1 writes today's format's
// keys.
func TestFormatKeys(t *testing.T) {
	now := []byte(strings.Join(registrytest.KeyPaths(t, reflect.TypeFor[Registry]()), "\n") + "\n")
	if os.Getenv(keysVar) == "1" {
		if err := os.WriteFile(keysFile(Format), now, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	keys := map[int][]string{}
	for f := Oldest; f <= Format; f++ {
		data, err := os.ReadFile(keysFile(f))
		if err != nil {
			t.Fatalf("%v\nRun %s=1 go test ./... to write format %d's keys.", err, keysVar, Format)
		}
		if f == Format && !bytes.Equal(data, now) {
			t.Errorf("a registry's keys are not those of format %d (-%s +today):\n%s\nA change to them is a new format, unless no commit of main holds format %d: bump Format if one does, give added what the change adds, and run %s=1 go test ./... to write the keys.", Format, keysFile(f), diff.Lines(data, now), Format, keysVar)
		}
		switch sum := fmt.Sprintf("%x", sha256.Sum256(data)); {
		case frozenKeys[f] == "" && f < Format:
			t.Errorf("format %d is below today's, %d, and frozenKeys has no sum of its keys, %s.\nGive frozenKeys %d: %q, the sum of the keys format %d held while it was today's.", f, Format, keysFile(f), f, sum, f)
		case frozenKeys[f] == "":
			t.Errorf("frozenKeys has no sum of today's format's keys, %s.\nGive frozenKeys %d: %q, once the keys are those format %d holds.", keysFile(f), f, sum, f)
		case sum != frozenKeys[f] && f < Format:
			t.Errorf("%s changed: format %d is below today's, %d, so its keys are history, and frozenKeys has the sum %s, where the file's is %s.\nRestore the keys whose sum frozenKeys holds. A change to a registry's keys is a new format.", keysFile(f), f, Format, frozenKeys[f], sum)
		case sum != frozenKeys[f]:
			t.Errorf("%s changed: frozenKeys has the sum %s of today's format's keys, where the file's is %s.\nIf a commit of main holds format %d, the change is a new format: restore the keys, bump Format, give added what the change adds, and run %s=1 go test ./... to write the new format's keys. If none does, give frozenKeys %d: %q.", keysFile(f), frozenKeys[f], sum, f, keysVar, f, sum)
		}
		keys[f] = strings.Fields(string(data))
	}
	for _, f := range slices.Sorted(maps.Keys(frozenKeys)) {
		if f > Format || f < Oldest {
			t.Errorf("frozenKeys has a sum for format %d, and freezes only the formats from Oldest, %d, to today's, %d.", f, Oldest, Format)
		}
	}

	type newKey struct {
		format int
		key    string
	}
	var adds []newKey
	for f := Oldest + 1; f <= Format; f++ {
		for _, k := range keys[f-1] {
			if n := renamedAt(f, k, false); !slices.Contains(keys[f], n) {
				t.Errorf("format %d drops %s, which format %d holds: ParseAny reads format %d in today's form, which refuses it.", f, n, f-1, f-1)
			}
		}
		for _, k := range keys[f] {
			if slices.Contains(keys[f-1], renamedAt(f, k, true)) {
				continue // the key, or the key by its old name
			}
			if p := parentKey(k); p == "" || slices.Contains(keys[f-1], renamedAt(f, p, true)) {
				adds = append(adds, newKey{f, k})
			}
		}
	}
	for _, rn := range renamed {
		if rn.format <= Oldest || rn.format > Format || parentKey(rn.from) != parentKey(rn.to) ||
			!slices.Contains(keys[rn.format-1], rn.from) || slices.Contains(keys[rn.format], rn.from) ||
			!slices.Contains(keys[rn.format], rn.to) || slices.Contains(keys[rn.format-1], rn.to) {
			t.Errorf("renamed gives %s the name %s at format %d, and the formats' keys don't say so: format %d holds %s and not %s, and format %d holds %s and not %s, under one parent.", rn.from, rn.to, rn.format, rn.format-1, rn.from, rn.to, rn.format, rn.to, rn.from)
		}
	}
	var table []newKey
	for _, a := range added {
		table = append(table, newKey{a.format, a.key})
	}
	if !slices.Equal(table, adds) {
		t.Errorf("added holds %v, and the formats' keys say each format added %v, in format order.\nGive added each key a format adds, whose parent the format before it holds, at that format. A key added at today's format, %d, is a new format if a commit of main holds format %d: then bump Format, give added the key at the new format, and run %s=1 go test ./... to write its keys.", table, adds, Format, Format, keysVar)
	}

	// A registry that holds every key, and that the update could have
	// written, so that ParseAny's checks of what it holds pass: its lift is
	// named apart from its suite, the suite's path passes through the lift,
	// and each output declaration records one of the statements of Inputs.
	g := registrytest.Populated(t, reflect.TypeFor[Registry]()).Interface().(Registry)
	g.Lifts[0].Name = "y"
	g.Lifts[0].Paths[0].Lifts = []string{}
	g.Suites[0].Paths[0].Lifts = []string{"y"}
	for _, o := range []*Output{&g.Suites[0].Outputs[0], &g.Lifts[0].Outputs[0], &g.Lifts[0].ProductFiles[0]} {
		o.Inputs = InputsAll
	}
	var full any
	if err := json.Unmarshal(g.Marshal(), &full); err != nil {
		t.Fatal(err)
	}
	for f := Oldest; f <= Format; f++ {
		holds := func(more string) func(string) bool {
			return func(k string) bool {
				return slices.Contains(keys[f], k) || more != "" && (k == more || strings.HasPrefix(k, more+".") || strings.HasPrefix(k, more+"[]."))
			}
		}
		// named is the registry with every key, each by the name format f
		// gives it.
		named := clone(t, full)
		for _, rn := range renamed {
			if f < rn.format {
				renameAt(named, strings.Split(rn.to, "."), rn.from[strings.LastIndex(rn.from, ".")+1:])
			}
		}
		reg := func(more, null string) []byte {
			m := shape(named, "", holds(more), null).(map[string]any)
			m["format"] = f
			data, err := json.Marshal(m)
			if err != nil {
				t.Fatal(err)
			}
			return data
		}
		if g, err := ParseAny(reg("", "")); err != nil || g.Format != f || f >= 4 && len(g.Types[0].Perturbations) == 0 {
			t.Errorf("a format %d registry that holds every key of its format: got %+v, %v", f, g, err)
		}
		for _, rn := range renamed {
			if f >= rn.format {
				m := clone(t, full)
				renameAt(m, strings.Split(rn.to, "."), rn.from[strings.LastIndex(rn.from, ".")+1:])
				m.(map[string]any)["format"] = f
				data, err := json.Marshal(m)
				if err != nil {
					t.Fatal(err)
				}
				old := rn.from[strings.LastIndex(rn.from, ".")+1:]
				if _, err := ParseAny(data); err == nil || !strings.Contains(err.Error(), fmt.Sprintf("unknown field %q", old)) {
					t.Errorf("a format %d registry that holds %s, which format %d renamed %s: got %v, want it refused for the field %s", f, rn.from, rn.format, rn.to, err, old)
				}
				continue
			}
			if p := parentKey(rn.to); p != "" && !slices.Contains(keys[f], p) {
				continue
			}
			want := fmt.Sprintf("it is not a registry: it holds format %d, and %s, the name format %d gave %s", f, rn.to, rn.format, rn.from)
			for _, a := range added {
				if a.key == rn.from && f < a.format {
					want = fmt.Sprintf("it is not a registry: it holds format %d, and %s, which format %d added as %s, and format %d renamed", f, rn.to, a.format, rn.from, rn.format)
				}
			}
			for _, null := range []string{"", rn.to} {
				// full names the key by its new name, which the format's
				// keys don't, so the registry holds it by that name alone.
				m := shape(full, "", holds(rn.to), null).(map[string]any)
				m["format"] = f
				data, err := json.Marshal(m)
				if err != nil {
					t.Fatal(err)
				}
				if _, err := ParseAny(data); err == nil || err.Error() != want {
					t.Errorf("a format %d registry that holds %s (null: %v): got %v, want %q", f, rn.to, null != "", err, want)
				}
			}
		}
		for _, a := range adds {
			if p := parentKey(a.key); a.format <= f || p != "" && !slices.Contains(keys[f], p) {
				continue
			}
			want := fmt.Sprintf("it is not a registry: it holds format %d, and %s, which format %d added", f, a.key, a.format)
			for _, null := range []string{"", a.key} {
				if _, err := ParseAny(reg(a.key, null)); err == nil || err.Error() != want {
					t.Errorf("a format %d registry that holds %s (null: %v): got %v, want %q", f, a.key, null != "", err, want)
				}
			}
		}
	}
}

// renamedAt returns k as format f names it, where a renamed key's path,
// or its parent's, is k's prefix, or as the format before f names it, when
// back is true. Another k is returned as it is.
func renamedAt(f int, k string, back bool) string {
	for _, rn := range renamed {
		from, to := rn.from, rn.to
		if back {
			from, to = to, from
		}
		if rn.format != f {
			continue
		}
		if k == from || strings.HasPrefix(k, from+".") || strings.HasPrefix(k, from+"[].") {
			return to + strings.TrimPrefix(k, from)
		}
	}
	return k
}

// clone returns a copy of a registry decoded into v, sharing nothing with
// it.
func clone(t *testing.T, v any) any {
	t.Helper()
	data, err := json.Marshal(v)
	if err != nil {
		t.Fatal(err)
	}
	var c any
	if err := json.Unmarshal(data, &c); err != nil {
		t.Fatal(err)
	}
	return c
}

// parentKey returns the key path of the key that holds k, or "" for a key
// of the registry itself.
func parentKey(k string) string {
	i := strings.LastIndex(k, ".")
	if i < 0 {
		return ""
	}
	return strings.TrimSuffix(k[:i], "[]")
}

// shape returns v holding only the keys that holds holds, and null for the
// key null names. A list keeps its length, an empty one included, and a
// key that holds null keeps it.
func shape(v any, prefix string, holds func(string) bool, null string) any {
	switch v := v.(type) {
	case map[string]any:
		m := map[string]any{}
		for k, c := range v {
			switch p := prefix + k; {
			case !holds(p):
			case p == null, c == nil:
				m[k] = nil
			case reflect.TypeOf(c).Kind() == reflect.Slice:
				m[k] = shape(c, p+"[].", holds, null)
			default:
				m[k] = shape(c, p+".", holds, null)
			}
		}
		return m
	case []any:
		l := []any{}
		for _, c := range v {
			l = append(l, shape(c, prefix, holds, null))
		}
		return l
	}
	return v
}

// TestPeek: a registry's corpus root is read whatever its format, an older
// or a newer one's included, so a reader can leave another root's registry
// unread. Its update variable is read too, and is "" when it holds none.
func TestPeek(t *testing.T) {
	newer := fmt.Sprintf(`{"format": %d, "corpusRoot": "step09", "rootPackage": true, "a field of a later hypercase": {}}`, Format+1)
	for _, tt := range []struct{ data, root, updateVar string }{
		{olderData, "step05", "X"},
		{string(Registry{CorpusRoot: ".", UpdateVar: "Y"}.Marshal()), ".", "Y"},
		{newer, "step09", ""},
	} {
		h, err := Peek([]byte(tt.data))
		if err != nil || h.CorpusRoot != tt.root || h.UpdateVar != tt.updateVar {
			t.Errorf("Peek(%.40s…) = %+v, %v; want the corpus root %s and the update variable %q", tt.data, h, err, tt.root, tt.updateVar)
		}
	}
	if h, _ := Peek([]byte(newer)); h.Format != Format+1 || !h.RootPackage {
		t.Errorf("Peek of a newer format = %+v", h)
	}

	_, err := Peek(fmt.Appendf(nil, `{"format": %d}`, Format+1))
	var fe *FormatError
	if !errors.As(err, &fe) || fe.Format != Format+1 {
		t.Errorf("a newer format that names no corpus root: got %v, want a FormatError", err)
	}
	for _, bad := range []string{`{"format": 1}`, `{"format": 3, "corpusRoot": 7}`, `not json`} {
		if _, err := Peek([]byte(bad)); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry") {
			t.Errorf("%s: got %v, want it refused as no registry", bad, err)
		}
	}
}

// TestCorpusRootKnownGaps records today's behavior with a corpus root the
// update never writes. Parse and ParseAny read one that isn't clean, "" or
// "./" or "sheets/", which waits on sdboyer/hypercase#105, and Parse reads
// a registry with no corpusRoot key, which ParseAny refuses, which waits
// on sdboyer/hypercase#106.
func TestCorpusRootKnownGaps(t *testing.T) {
	now := string(parseNow().Marshal())
	for _, root := range []string{"", "./", "sheets/"} {
		data := []byte(strings.Replace(now, `"corpusRoot": "."`, fmt.Sprintf(`"corpusRoot": %q`, root), 1))
		for name, parse := range map[string]func([]byte) (*Registry, error){"Parse": Parse, "ParseAny": ParseAny} {
			if g, err := parse(data); err != nil || g.CorpusRoot != root {
				t.Errorf("%s with the corpus root %q: got %v, want it read, as today (sdboyer/hypercase#105)", name, root, err)
			}
		}
	}
	rootless := strings.Replace(now, `"corpusRoot": ".",`, "", 1)
	if rootless == now {
		t.Fatal("the registry names no corpus root to remove")
	}
	if g, err := Parse([]byte(rootless)); err != nil || g.CorpusRoot != "" {
		t.Errorf("Parse with no corpusRoot: got %v, want it read with no corpus root, as today (sdboyer/hypercase#106)", err)
	}
	if _, err := ParseAny([]byte(rootless)); err == nil || err.Error() != "it is not a registry: it names no corpus root" {
		t.Errorf("ParseAny with no corpusRoot: got %v, want it refused", err)
	}
}

// TestPeekAny: PeekAny reads a head as Peek does, but refuses one of an
// older format with an object that has two keys that match, exactly or but
// for case, wherever the object is, whichever corpus root the registry
// names. Today's format, a newer one, and one older than ParseAny reads,
// it reads as Peek does.
func TestPeekAny(t *testing.T) {
	for _, tt := range []struct{ data, want string }{
		{`{"format": 10, "corpusRoot": ".", "CorpusRoot": "other"}`, `it is not a registry: it has the keys "corpusRoot" and "CorpusRoot" in one object, which decoding doesn't tell apart`},
		{`{"format": 10, "corpusRoot": ".", "corpusRoot": "other"}`, `it is not a registry: it has the keys "corpusRoot" and "corpusRoot" in one object, which decoding doesn't tell apart`},
		{`{"format": 10, "corpusRoot": ".", "CorpusRoot": null}`, `it is not a registry: it has the keys "corpusRoot" and "CorpusRoot" in one object, which decoding doesn't tell apart`},
		{`{"format": 11, "corpusRoot": ".", "Format": 10}`, `it is not a registry: it has the keys "format" and "Format" in one object, which decoding doesn't tell apart`},
		{`{"format": 10, "corpusRoot": "other", "types": [{"dir": "sheet", "Dir": "sheet"}]}`, `it is not a registry: it has the keys "dir" and "Dir" in one object at types[0], which decoding doesn't tell apart`},
	} {
		if h, err := PeekAny([]byte(tt.data)); err == nil || err.Error() != tt.want {
			t.Errorf("PeekAny(%s) = %+v, %v; want %s", tt.data, h, err, tt.want)
		}
	}
	for _, data := range []string{
		`{"format": 10, "corpusRoot": "other", "types": []}`,
		fmt.Sprintf(`{"format": %d, "corpusRoot": ".", "CorpusRoot": "other"}`, Format),
		fmt.Sprintf(`{"format": %d, "corpusRoot": ".", "CorpusRoot": "other"}`, Format+1),
		fmt.Sprintf(`{"format": %d}`, Format+1),
		`{"format": 3, "corpusRoot": 7}`,
		fmt.Sprintf(`{"format": %d, "corpusRoot": ".", "CorpusRoot": "other"}`, Oldest-1),
	} {
		h, err := PeekAny([]byte(data))
		ph, perr := Peek([]byte(data))
		if h != ph || fmt.Sprint(err) != fmt.Sprint(perr) {
			t.Errorf("PeekAny(%s) = %+v, %v; want Peek's %+v, %v", data, h, err, ph, perr)
		}
	}
}

// objectLists returns the path of each list of objects in values of t, a
// struct type, by its fields' JSON names, as the renamed table names keys.
func objectLists(t reflect.Type, prefix string) []string {
	var paths []string
	for i := range t.NumField() {
		f := t.Field(i)
		if f.Type.Kind() != reflect.Slice || f.Type.Elem().Kind() != reflect.Struct {
			continue
		}
		name, _, _ := strings.Cut(f.Tag.Get("json"), ",")
		paths = append(paths, prefix+name)
		paths = append(paths, objectLists(f.Type.Elem(), prefix+name+"[].")...)
	}
	return paths
}

// setAt sets the value at a path of decoded JSON, in the form objectLists
// returns, to val, in each object it reaches, and returns how many it set.
func setAt(v any, parts []string, val any) int {
	m, ok := v.(map[string]any)
	if !ok {
		return 0
	}
	key, list := strings.CutSuffix(parts[0], "[]")
	c, ok := m[key]
	switch {
	case !ok:
		return 0
	case len(parts) == 1:
		m[key] = val
		return 1
	case list:
		l, _ := c.([]any)
		n := 0
		for _, e := range l {
			n += setAt(e, parts[1:], val)
		}
		return n
	}
	return setAt(c, parts[1:], val)
}

// TestDeclarations: a registry declares the corpora of each suite over the
// raw input, in the suites' order, then each corpus type's Dir, with its
// type. A suite over a corpus type declares nothing.
func TestDeclarations(t *testing.T) {
	r := Registry{
		Types: []Type{{Dir: "sheet"}, {Dir: "grid"}},
		Suites: []Suite{
			{Name: "count", Consumes: RawInput, Corpora: []string{"csv"}},
			{Name: "evaluate", Consumes: "example.com/m.Sheet", Corpora: []string{"sheet", "book"}},
			{Name: "tally", Consumes: RawInput, Corpora: []string{"loose"}},
		},
	}
	var got []string
	for _, d := range r.Declarations() {
		if d.Type == nil {
			got = append(got, d.Dir+" (raw)")
			continue
		}
		i := slices.IndexFunc(r.Types, func(ct Type) bool { return ct.Dir == d.Dir })
		switch {
		case i < 0:
			t.Fatalf("the declaration of %s has a type, and no corpus type of the registry has that Dir", d.Dir)
		case d.Type != &r.Types[i]:
			t.Errorf("the declaration of %s points at another type than the registry's %s", d.Dir, d.Dir)
		default:
			got = append(got, d.Dir)
		}
	}
	if want := []string{"csv (raw)", "loose (raw)", "sheet", "grid"}; !slices.Equal(got, want) {
		t.Errorf("Declarations = %q, want %q", got, want)
	}
}

// TestFindFS: registries are found where go list ./... looks, and nowhere
// else.
func TestFindFS(t *testing.T) {
	reg := &fstest.MapFile{Data: []byte("{}\n")}
	fsys := fstest.MapFS{
		"go.mod":                             {Data: []byte("module x\n")},
		"testdata/hypercase.json":            reg,
		"a/testdata/hypercase.json":          reg,
		"a/b/testdata/hypercase.json":        reg,
		"testdata/c/testdata/hypercase.json": reg,
		"vendor/v/testdata/hypercase.json":   reg,
		".hidden/testdata/hypercase.json":    reg,
		"_skip/testdata/hypercase.json":      reg,
		"nested/go.mod":                      {Data: []byte("module y\n")},
		"nested/testdata/hypercase.json":     reg,
		"dir/testdata/hypercase.json/x":      reg, // a directory, not a registry
	}
	got, err := FindFS(fsys)
	if err != nil {
		t.Fatal(err)
	}
	if want := []string{".", "a", "a/b"}; !slices.Equal(got, want) {
		t.Errorf("FindFS = %q, want %q", got, want)
	}
}

// TestVariantProperties: a perturbation's variant states what the perturbation
// gives, then what it keeps that the base states, in the base's order; a
// base that states a property the perturbation neither gives nor keeps is
// declined, and its variant states nothing.
func TestVariantProperties(t *testing.T) {
	for _, c := range []struct {
		name                   string
		gives, keeps, base     []string
		wantProps, wantNeither []string
	}{
		{name: "gives", gives: []string{"circular"}, wantProps: []string{"circular"}},
		{name: "keeps in the base's order", gives: []string{"x"}, keeps: []string{"b", "a", "c"}, base: []string{"a", "b"}, wantProps: []string{"x", "a", "b"}},
		{name: "a given property the base states", gives: []string{"a"}, keeps: []string{"b"}, base: []string{"b", "a"}, wantProps: []string{"a", "b"}},
		{name: "declines", gives: []string{"circular"}, keeps: []string{"a"}, base: []string{"a", "dangling", "z"}, wantNeither: []string{"dangling", "z"}},
	} {
		props, neither := VariantProperties(c.gives, c.keeps, c.base)
		if !slices.Equal(props, c.wantProps) || !slices.Equal(neither, c.wantNeither) {
			t.Errorf("%s: VariantProperties = %q, %q, want %q, %q", c.name, props, neither, c.wantProps, c.wantNeither)
		}
	}
}
