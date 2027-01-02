package registry

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/internal/conflict"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gitfs"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/hooks"
	"github.com/sdboyer/hypercase/internal/registrytest"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/tempwrite"
)

// olderData is a registry of an older version, of which Peek reads only
// the version.
const olderData = `{"version": 1, "updateVar": "X", "corpusRoot": "step05", "rootPackage": true,
	"suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet",
		"outputs": [{"pattern": "stdout.txt", "description": "What it prints."}], "rejects": []}]}`

// TestParse: a registry of this hypercase's version reads back as what was
// marshaled; one of another version, older or newer, is a VersionError that
// names it; and what is no registry is refused as none. Marshal sorts a
// test's paths by corpus, and keeps each path's morphisms in their order,
// the nearest to the test first, writing none as [], sorts the corpus
// checks by name, keeps a cross-check's tests, by name or by pattern, in
// their order and sorts its files, and records whether each suite has a
// probe. A registry the update couldn't have written is refused: one
// that records no corpus root, or test file patterns the update couldn't
// have written, one that records no update, or one with no directory, no
// command or a command of more than one line, one whose paths it couldn't
// have planned, that records an Inputs registration refuses, that lists a corpus check twice, that
// names a corpus's directory registration refuses, or that doesn't say
// whether a suite has a probe.
func TestParse(t *testing.T) {
	now := parseNow()
	got, err := Parse(now.Marshal())
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got.Marshal(), now.Marshal()) {
		t.Errorf("version %d read back as\n%s\nwant\n%s", Version, got.Marshal(), now.Marshal())
	}
	// Marshal sorts the perturbations by name, and their flaws.
	if trs := got.Formats[0].Perturbations; trs[0].Name != "looped" || !slices.Equal(trs[1].Keeps, []string{"circular", "dangling"}) || trs[0].Keeps == nil {
		t.Errorf("the perturbations are written as %+v", trs)
	}
	var names []string
	for _, c := range got.Checks {
		names = append(names, c.Name)
	}
	if want := []string{"circular", "codes", "failed", "same"}; !slices.Equal(names, want) || got.Checks[1].Hypothesis != nil || got.Checks[2].Hypothesis != nil || got.Checks[3].Hypothesis != nil {
		t.Errorf("the corpus checks, hypotheses and cross-checks are written as %+v, want %q, the last three with no hypothesis", got.Checks, want)
	}
	// Marshal keeps a cross-check's tests in the order declared, and sorts the
	// files it compares. No other check has a cross-check.
	if c := got.Checks[3].CrossCheck; c == nil || !slices.Equal(c.Tests, []string{"evaluate", "calc"}) || !slices.Equal(c.Files, []string{"error.txt", "values.txt"}) || got.Checks[0].CrossCheck != nil || got.Checks[1].CrossCheck != nil {
		t.Errorf("the cross-check same is written as %+v, and the checks as %+v", c, got.Checks)
	}
	// A cross-check that gives its tests by pattern reads back as written.
	patterned := parseNow()
	patterned.Checks[3].CrossCheck.Tests = []string{"*-iterative", "*", "go-*"}
	if p, err := Parse(patterned.Marshal()); err != nil || !slices.Equal(p.Checks[3].CrossCheck.Tests, []string{"*-iterative", "*", "go-*"}) {
		t.Errorf("a cross-check by pattern reads back as %+v, %v; want its patterns in their order", p, err)
	}
	// Marshal sorts a hypothesis's predictions by test, and its
	// predicate's corpora and paths by corpus.
	if h := got.Checks[0].Hypothesis; h == nil || h.Predictions[0].Test != "evaluate" || !slices.Equal(h.Predicate.Corpora, []string{"csv", "sheet"}) || h.Predicate.Paths[0].Corpus != "csv" {
		t.Errorf("the hypothesis circular is written as %+v", h)
	}
	if p, q := got.Suites[0].Probe, got.Suites[1].Probe; p == nil || !*p || q == nil || *q || !bytes.Contains(now.Marshal(), []byte(`"probe": true,`)) || !bytes.Contains(now.Marshal(), []byte(`"probe": false,`)) {
		t.Errorf("the suites' probes are written as %v and %v, and the registry as\n%s", p, q, now.Marshal())
	}
	wantPaths := []Path{{Corpus: "csv", Morphisms: []string{"resolve", "parse", "import"}}, {Corpus: "sheet", Morphisms: []string{"resolve", "parse"}}}
	if ps := got.Suites[1].Paths; !reflect.DeepEqual(ps, wantPaths) {
		t.Errorf("evaluate's paths are written as %+v, want %+v", ps, wantPaths)
	}
	if ps := got.Morphisms[1].Paths; len(ps) != 1 || ps[0].Morphisms == nil || !bytes.Contains(now.Marshal(), []byte(`"corpus": "sheet",
          "morphisms": []`)) {
		t.Errorf("parse's path is written as %+v, and the registry as\n%s", ps, now.Marshal())
	}

	// Each of byHand's edits breaks one of Parse's checks, and each check
	// is broken by one of them, so every check is tried.
	broken := make([]bool, len(parseChecks))
	for _, e := range byHand {
		r, err := Parse(now.Marshal())
		if err != nil {
			t.Fatal(err)
		}
		e.edit(r)
		var by []int
		for i, check := range parseChecks {
			if check(r) != nil {
				by = append(by, i)
			}
		}
		if len(by) != 1 {
			t.Errorf("the registry edited by hand that Parse refuses with %q breaks %d of Parse's checks, where each of byHand's edits breaks one", e.want, len(by))
			continue
		}
		broken[by[0]] = true
	}
	for i, check := range parseChecks {
		if !broken[i] {
			t.Errorf("none of byHand's edits breaks %s: give byHand an edit that breaks it alone.", runtime.FuncForPC(reflect.ValueOf(check).Pointer()).Name())
		}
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
	// A registry without "corpusRoot" is refused, as one whose corpus root
	// is null is.
	var noRoot map[string]any
	if err := json.Unmarshal(now.Marshal(), &noRoot); err != nil {
		t.Fatal(err)
	}
	for _, null := range []bool{false, true} {
		delete(noRoot, "corpusRoot")
		if null {
			noRoot["corpusRoot"] = nil
		}
		if data, err := json.Marshal(noRoot); err != nil {
			t.Fatal(err)
		} else if _, err := Parse(data); err == nil || err.Error() != noCorpusRoot {
			t.Errorf("a registry without a corpus root, null %t: got %v", null, err)
		}
	}
	// A registry without "update" is refused, as one whose update is null
	// or records nothing is, and one whose update lacks its directory, or
	// its command, is refused for that, each key absent or null alike. One
	// whose update's directory isn't a clean slash path from the
	// repository's top is no registry.
	const (
		noUpdate  = "the registry records no update, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command"
		noDir     = "the registry records its update with no directory, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command"
		noCommand = "the registry records its update with no command, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command"
	)
	for _, tt := range []struct {
		update any
		want   string
	}{
		{"absent", noUpdate},
		{nil, noUpdate},
		{map[string]any{}, noUpdate},
		{map[string]any{"dir": nil, "command": nil}, noUpdate},
		{map[string]any{"command": "X=1 go test ./..."}, noDir},
		{map[string]any{"dir": nil, "command": "X=1 go test ./..."}, noDir},
		{map[string]any{"dir": "m"}, noCommand},
		{map[string]any{"dir": "m", "command": nil}, noCommand},
	} {
		var m map[string]any
		if err := json.Unmarshal(now.Marshal(), &m); err != nil {
			t.Fatal(err)
		}
		delete(m, "update")
		if tt.update != "absent" {
			m["update"] = tt.update
		}
		if data, err := json.Marshal(m); err != nil {
			t.Fatal(err)
		} else if _, err := Parse(data); err == nil || err.Error() != tt.want {
			t.Errorf("a registry whose update is %v: got %v, want %q", tt.update, err, tt.want)
		}
	}
	for _, dir := range []string{"", "../m", "/m", "m/"} {
		var m map[string]any
		if err := json.Unmarshal(now.Marshal(), &m); err != nil {
			t.Fatal(err)
		}
		m["update"] = map[string]any{"dir": dir, "command": "X=1 go test ./..."}
		if data, err := json.Marshal(m); err != nil {
			t.Fatal(err)
		} else if _, err := Parse(data); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry: ") || !strings.Contains(err.Error(), "is no clean slash path from the repository's top") {
			t.Errorf("a registry whose update's directory is %q: got %v, want it refused as no registry", dir, err)
		}
	}
	// A registry without "checks" is refused, as one whose checks are null
	// is: a registry with no checks lists none.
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

	for _, data := range []string{olderData, fmt.Sprintf(`{"version": %d}`, Version+1)} {
		_, err = Parse([]byte(data))
		var fe *VersionError
		want := 1
		if data != olderData {
			want = Version + 1
		}
		if !errors.As(err, &fe) || fe.Version != want {
			t.Errorf("version %d: got %v, want a VersionError", want, err)
		}
	}

	for _, bad := range []string{
		`{"version": 0}`,
		`{"updateVar": "X"}`,
		`{"version": "3"}`,
		`[]`,
	} {
		if _, err := Parse([]byte(bad)); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry") {
			t.Errorf("%s: got %v, want it refused as no registry", bad, err)
		}
	}
	// A registry of today's version that has a key the version doesn't
	// is no registry: its path gives its language and its package, so one
	// that records either, as older versions did, is refused, and so is one
	// that records an update variable, as older versions did in place of the
	// update.
	for _, key := range []string{"lang", "harness", "updateVar", "a field this hypercase doesn't know"} {
		var m map[string]any
		if err := json.Unmarshal(now.Marshal(), &m); err != nil {
			t.Fatal(err)
		}
		m[key] = "."
		data, err := json.Marshal(m)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := Parse(data); err == nil || err.Error() != fmt.Sprintf("it is not a registry: json: unknown field %q", key) {
			t.Errorf("a registry with the key %s: got %v, want it refused as no registry", key, err)
		}
	}
	// A registry that gives no version is no registry, and no
	// VersionError, whatever else it records.
	for _, bad := range []string{`{"version": 0, "corpusRoot": "."}`, `{"version": -1, "corpusRoot": "."}`, `{"corpusRoot": "."}`} {
		if _, err := Parse([]byte(bad)); err == nil || err.Error() != "it is not a registry: it records no version" {
			t.Errorf("%s: got %v, want it refused as no registry, for no version", bad, err)
		}
	}
}

// noCorpusRoot is why Peek refuses a registry that records no corpus root.
const noCorpusRoot = "it is not a registry: it records no corpus root, where a registry records its package's corpus root, from the repository's top"

// parseNow is a registry of today's version that the update could have written,
// over the corpus root at the repository's top, with a test of each kind, and
// paths and output declarations of each kind Parse checks.
func parseNow() Registry {
	return Registry{
		CorpusRoot: root.TopDir(), TestFiles: []string{"[^._]*_test.go"},
		Update: Update{Dir: dirAt("m"), Command: "X=1 go test ./..."}, Positions: true,
		IssueLinks: []IssueLink{{Pattern: `sheets#(\d+)`, URL: "https://example.com/$1"}},
		Formats: []Format{{Dir: "sheet", Description: "A sheet.", Type: TypeName{"m.Sheet", "example.com/m.Sheet"}, Perturbations: []Perturbation{
			{Name: "renamed", Description: "Moves.", Gives: []string{}, Keeps: []string{"dangling", "circular"}, Probe: true},
			{Name: "looped", Description: "Loops.", Gives: []string{"circular"}, Owned: true},
		}}},
		Suites: []Suite{{
			Name: "calc", Description: "Runs calc.", Consumes: rawGo, Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet"}}, Probe: new(true),
			Outputs: []Output{
				{Pattern: "stdout.txt", Description: "What it prints.", Inputs: InputsFunc},
				{Pattern: "error.txt", Description: "Why it fails.", Inputs: InputsPositions},
			},
		}, {
			Name: "evaluate", Description: "Evaluates.", Consumes: TypeName{"*m.Graph", "*example.com/m.Graph"}, Corpora: []string{"sheet", "csv"},
			Paths: []Path{{Corpus: "sheet", Morphisms: []string{"resolve", "parse"}}, {Corpus: "csv", Morphisms: []string{"resolve", "parse", "import"}}}, Probe: new(false),
			Outputs: []Output{
				{Pattern: "values.txt", Description: "The values.", Inputs: InputsNone},
				{Pattern: "e*", Description: "Its e files.", Inputs: InputsAll},
			},
		}},
		Morphisms: []Morphism{
			{Name: "parse", Input: TypeName{"m.Sheet", "example.com/m.Sheet"}, Product: TypeName{"*m.Parsed", "*example.com/m.Parsed"}, Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet"}},
				Outputs: []Output{{Pattern: "error.txt", Description: "Why it fails.", Inputs: InputsAll}}},
			{Name: "resolve", Input: TypeName{"*m.Parsed", "*example.com/m.Parsed"}, Product: TypeName{"*m.Graph", "*example.com/m.Graph"}, Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Morphisms: []string{"parse"}}}},
			// A product file's pattern may match error.txt: no product file
			// is a hypercase's error.txt.
			{Name: "import", Input: TypeName{"m.CSV", "example.com/m.CSV"}, Product: TypeName{"m.Sheet", "example.com/m.Sheet"}, Corpora: []string{"csv"}, Paths: []Path{{Corpus: "csv"}}, File: true,
				ProductFiles: []Output{{Pattern: "*", Description: "A file.", Inputs: InputsFunc}}},
		},
		Properties: []Property{{Name: "circular", Description: "A cycle."}},
		Checks: []Check{{Name: "failed", Description: "Lists the failed hypercases."}, {Name: "codes", Description: "Lists the codes."}, {Name: "circular", Description: "Cycles stop evaluate.", Hypothesis: &Hypothesis{
			Property: "circular",
			Predicate: &Predicate{Description: "Finds a cycle.", Consumes: TypeName{"*m.Parsed", "*example.com/m.Parsed"}, Corpora: []string{"sheet", "csv"},
				Paths: []Path{{Corpus: "sheet", Morphisms: []string{"parse"}}, {Corpus: "csv", Morphisms: []string{"parse", "import"}}}},
			Predictions: []Prediction{{Test: "resolve", P: "passed; codes S201", AntiP: "passed"}, {Test: "evaluate", P: "stopped resolve"}},
		}}, {Name: "same", Description: "evaluate and calc give the same files.", CrossCheck: &CrossCheck{Tests: []string{"evaluate", "calc"}, Files: []string{"values.txt", "error.txt"}}}},
	}
}

// dirAt is the directory dir of a repository, which root.ParseRepoDir
// accepts.
func dirAt(dir string) root.RepoDir {
	d, err := root.ParseRepoDir(dir)
	if err != nil {
		panic(err)
	}
	return d
}

// byHand are edits of parseNow's registry, read back by Parse, that the
// update couldn't have written, each with what Parse's error says. Each is
// written by hand, as Marshal, which sorts, doesn't write it.
var byHand = []struct {
	edit func(r *Registry)
	want string
}{
	{func(r *Registry) { r.Update.Command = "" }, "the registry records its update with no command, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command"},
	{func(r *Registry) { r.Update.Command = "X=1 go test ./...\ngo vet ./..." }, `the registry records its update with the command "X=1 go test ./...\ngo vet ./...", of more than one line, where an update's command is one line`},
	{func(r *Registry) { r.Formats[0].Dir = "Sheet" }, `the format m.Sheet (example.com/m.Sheet) declares the directory "Sheet", where a corpus's directory has a name that follows the naming rule, lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than checks, the directory of corpus checks' findings, and hypercase, that of the repository's registries`},
	{func(r *Registry) { r.Formats[0].Dir = "checks" }, `the format m.Sheet (example.com/m.Sheet) declares the directory "checks", where a corpus's directory has a name that follows the naming rule,`},
	{func(r *Registry) { r.Formats[0].Dir = "hypercase" }, `the format m.Sheet (example.com/m.Sheet) declares the directory "hypercase", where a corpus's directory has a name that follows the naming rule,`},
	{func(r *Registry) { r.Morphisms[1].Product.Path = "" }, `the registry records the product of the morphism parse with the spelling "*m.Parsed" and the path "", where a registry records each type by its spelling and its path`},
	{func(r *Registry) { r.Morphisms[0].Input.Spelling = RawInput }, "the registry records the input of the morphism import as raw, where only a suite consumes the raw input view"},
	{func(r *Registry) {
		r.Suites[0].Corpora[0], r.Suites[0].Paths[0].Corpus = "sheet/x", "sheet/x"
	}, `the suite calc runs over the corpus "sheet/x", where a corpus's directory has a name that follows the naming rule,`},
	{func(r *Registry) {
		r.Morphisms[0].Corpora[0], r.Morphisms[0].Paths[0].Corpus = "checks", "checks"
	}, `the morphism import runs over the corpus "checks", where`},
	{func(r *Registry) {
		p := r.Checks[0].Hypothesis.Predicate
		p.Corpora[0], p.Paths[0].Corpus = "", ""
	}, `the predicate of the hypothesis circular runs over the corpus "", where`},
	{func(r *Registry) { r.Suites[1].Paths = r.Suites[1].Paths[1:] }, "the suite evaluate runs over testdata/csv/ and testdata/sheet/, and has paths from testdata/sheet/, where a registry gives each test one path from each corpus it runs over, in the same order"},
	{func(r *Registry) { slices.Reverse(r.Suites[1].Paths) }, "the suite evaluate runs over testdata/csv/ and testdata/sheet/, and has paths from testdata/sheet/ and testdata/csv/,"},
	{func(r *Registry) { r.Suites[1].Paths = append(r.Suites[1].Paths, r.Suites[1].Paths[1]) }, "has paths from testdata/csv/, testdata/sheet/ and testdata/sheet/,"},
	{func(r *Registry) { r.Suites[0].Paths = nil }, "the suite calc runs over testdata/sheet/, and has paths from none,"},
	{func(r *Registry) { r.Morphisms[2].Paths = nil }, "the morphism resolve runs over testdata/sheet/, and has paths from none,"},
	{func(r *Registry) { r.Suites[1].Paths[0].Morphisms[2] = "nosuch" }, "the suite evaluate's path from testdata/csv/ names nosuch, and the registry lists no morphism of that name, where every morphism on a test's path is one its package registers"},
	{func(r *Registry) { r.Morphisms[2].Paths[0].Morphisms = []string{"resolve"} }, "the morphism resolve's path from testdata/sheet/ names the morphism itself, where a test's path names the morphisms before it"},
	{func(r *Registry) {
		r.Morphisms[2].Corpora = []string{"sheet", "sheet"}
		r.Morphisms[2].Paths = append(r.Morphisms[2].Paths, r.Morphisms[2].Paths[0])
	}, "the morphism resolve runs over testdata/sheet/ twice, where a registry lists each corpus a test runs over once"},
	{func(r *Registry) { r.Suites[0].Paths[0].Morphisms = []string{"parse"} }, "the suite calc consumes the raw input view, and its path from testdata/sheet/ names parse, where a suite over the raw input view passes through no morphism"},
	{func(r *Registry) { r.Suites[1].Paths[1].Morphisms = []string{"resolve", "parse", "parse"} }, "the suite evaluate's path from testdata/sheet/ names parse twice, where a test's path names each morphism before it once"},
	{func(r *Registry) { r.Morphisms = append(r.Morphisms, r.Morphisms[2]) }, "the registry lists the morphism resolve twice, where each suite and morphism a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites = append(r.Suites, r.Suites[0]) }, "the registry lists the suite calc twice, where each suite and morphism a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites[0].Name = "parse" }, "the registry lists a suite and a morphism named parse, where each suite and morphism a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites[0].Outputs[1].Inputs = "" }, `the suite calc declares the output stdout.txt with inputs "", where a registry records "func", "positions", "all" or "none"`},
	{func(r *Registry) { r.Morphisms[0].ProductFiles[0].Inputs = "lines" }, `the morphism import declares the product file * with inputs "lines", where a registry records "func", "positions", "all" or "none"`},
	{func(r *Registry) { r.Suites[1].Outputs[1].Inputs = InputsPositions }, `the suite evaluate declares the output values.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions`},
	{func(r *Registry) {
		r.Morphisms[0].ProductFiles[0] = Output{Pattern: "error.txt", Inputs: InputsPositions}
	}, `the morphism import declares the product file error.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions`},
	{func(r *Registry) { r.Suites[1].Outputs[0].Inputs = InputsFunc }, `the suite evaluate declares the output e* with inputs "func", and the pattern matches error.txt, where error.txt's ranges come from Positions or the whole input view, never from a function`},
	{func(r *Registry) { r.Morphisms[1].Outputs[0].Inputs = InputsFunc }, `the morphism parse declares the output error.txt with inputs "func", and the pattern matches error.txt,`},
	{func(r *Registry) { r.Checks = nil }, "the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none"},
	{func(r *Registry) { r.Checks = append(r.Checks, Check{Name: "codes", Description: "Lists them again."}) }, "the registry lists the corpus check codes twice, where each corpus check a package registers has a name of its own"},
	{func(r *Registry) { r.Suites[1].Probe = nil }, "the registry doesn't say whether the suite evaluate has a probe, where a registry records it for each suite"},
	{func(r *Registry) { r.Properties = append(r.Properties, r.Properties[0]) }, "the registry lists the property circular twice, where a package registers each property once"},
	{func(r *Registry) { r.Properties = nil }, "the hypothesis circular classifies inputs by the property circular, which the registry doesn't list, where a package registers the property of each hypothesis it registers"},
	{func(r *Registry) { r.Checks[0].Hypothesis.Predictions = nil }, "the hypothesis circular has no predictions, where registration refuses a hypothesis that predicts nothing"},
	{func(r *Registry) { r.Checks[0].Hypothesis.Predictions[0].Test = "" }, "the hypothesis circular has a prediction of no test, where each prediction names its test"},
	{func(r *Registry) { r.Checks[0].Hypothesis.Predictions[0].Test = "resolve" }, "the hypothesis circular has two predictions of resolve, where a hypothesis has one prediction per test"},
	{func(r *Registry) { r.Checks[0].Hypothesis.Predictions[0].P = "" }, "the hypothesis circular's prediction of evaluate predicts nothing, where registration refuses one that does"},
	{func(r *Registry) {
		h := *r.Checks[0].Hypothesis
		r.Checks = append(r.Checks, Check{Name: "loops", Description: "Loops.", Hypothesis: &h})
	}, "the hypotheses circular and loops both classify inputs by a predicate for the property circular, where a corpus root has one predicate per property"},
	{func(r *Registry) {
		p := r.Checks[0].Hypothesis.Predicate
		p.Corpora = append(p.Corpora, "sheet")
		p.Paths = append(p.Paths, p.Paths[1])
	}, "the predicate of the hypothesis circular runs over testdata/sheet/ twice, where a registry lists each corpus a predicate runs over once"},
	{func(r *Registry) { r.Checks[0].Hypothesis.Predicate.Paths = nil }, "the predicate of the hypothesis circular runs over testdata/csv/ and testdata/sheet/, and has paths from none, where a registry gives each predicate one path from each corpus it runs over, in the same order"},
	{func(r *Registry) { r.Checks[0].Hypothesis.Predicate.Paths[1].Morphisms = []string{"nosuch"} }, "the predicate of the hypothesis circular's path from testdata/sheet/ names nosuch, and the registry lists no morphism of that name, where every morphism on a predicate's path is one its package registers"},
	{func(r *Registry) { r.Checks[0].Hypothesis.Predicate.Paths[1].Morphisms = []string{"parse", "parse"} }, "the predicate of the hypothesis circular's path from testdata/sheet/ names parse twice, where a predicate's path names each morphism before it once"},
	{func(r *Registry) { r.Checks[0].CrossCheck = r.Checks[3].CrossCheck }, "the check circular is both a hypothesis and a cross-check, where a check is one or the other, or neither"},
	{func(r *Registry) { r.Checks[3].CrossCheck.Tests = r.Checks[3].CrossCheck.Tests[:1] }, "the cross-check same names fewer than two tests, where a cross-check relates two tests or more"},
	{func(r *Registry) { r.Checks[3].CrossCheck.Tests[1] = "" }, `the cross-check same gives the test "", which is neither a test's name nor a pattern, where a cross-check gives each of its tests by one or the other`},
	{func(r *Registry) { r.Checks[3].CrossCheck.Tests[1] = "ca*" }, `the cross-check same gives the test "ca*", which is neither a test's name nor a pattern, where a cross-check gives each of its tests by one or the other`},
	{func(r *Registry) { r.Checks[3].CrossCheck.Tests[1] = "evaluate" }, "the cross-check same gives the test evaluate twice, where a cross-check gives each of its tests once"},
	{func(r *Registry) { r.Checks[3].CrossCheck.Tests[1] = "*-iterative" }, "the cross-check same gives evaluate and *-iterative, a name and a pattern, where a cross-check gives every test by name or every test by pattern"},
	{func(r *Registry) { r.Checks[3].CrossCheck.Tests = []string{"*", "*-iterative"} }, "the cross-check same gives * first, where the first pattern picks the tests the cross-check pairs and * would pick every test"},
	{func(r *Registry) { r.Checks[3].CrossCheck.Files[1] = "" }, "the cross-check same lists a file with no name, where each file a cross-check compares has a path"},
	{func(r *Registry) { r.Checks[3].CrossCheck.Files[1] = "error.txt" }, "the cross-check same lists the file error.txt twice, where a cross-check lists each file it compares once"},
}

// TestUpdates: an update is named by its command, then the directory it
// runs in, from the repository's top, or the top named as such. Updates
// gives each update registries record once, in the order of the first
// registry that records it, and RunUpdates says to run them, in their
// order. Rewrite says to run each registry's own update, to rewrite a
// stale one.
func TestUpdates(t *testing.T) {
	top := Update{Dir: root.TopDir(), Command: "M_UPDATE_GOLDEN=1 go test ./..."}
	rust := Update{Dir: root.TopDir(), Command: "M_UPDATE_GOLDEN=1 cargo test --workspace"}
	toy := Update{Dir: dirAt("walkthrough/sheets"), Command: "SHEETS_UPDATE_GOLDEN=1 go test ./..."}
	for _, tt := range []struct {
		u    Update
		want string
	}{
		{top, "M_UPDATE_GOLDEN=1 go test ./... at the repository's top"},
		{toy, "SHEETS_UPDATE_GOLDEN=1 go test ./... in walkthrough/sheets"},
	} {
		if got := tt.u.String(); got != tt.want {
			t.Errorf("%#v names itself %q, want %q", tt.u, got, tt.want)
		}
	}
	reg := func(u Update) Reg { return Reg{Lang: "go", Registry: &Registry{Update: u}} }
	regs := []Reg{reg(toy), reg(top), reg(toy), reg(rust), reg(top)}
	if got, want := Updates(regs), []Update{toy, top, rust}; !slices.Equal(got, want) {
		t.Errorf("Updates gives %v, want %v", got, want)
	}
	for _, tt := range []struct {
		regs []Reg
		want string
	}{
		{regs[:1], "run SHEETS_UPDATE_GOLDEN=1 go test ./... in walkthrough/sheets"},
		{regs[:3], "run SHEETS_UPDATE_GOLDEN=1 go test ./... in walkthrough/sheets and M_UPDATE_GOLDEN=1 go test ./... at the repository's top"},
		{regs, "run SHEETS_UPDATE_GOLDEN=1 go test ./... in walkthrough/sheets, M_UPDATE_GOLDEN=1 go test ./... at the repository's top and M_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top"},
	} {
		if got := RunUpdates(Updates(tt.regs)); got != tt.want {
			t.Errorf("RunUpdates gives %q, want %q", got, tt.want)
		}
	}
	if got, want := Rewrite(regs[1:2]), "Each registry's update rewrites it: run M_UPDATE_GOLDEN=1 go test ./... at the repository's top."; got != want {
		t.Errorf("Rewrite gives %q, want %q", got, want)
	}
}

// keysFile is the file that holds the key paths of today's version.
var keysFile = filepath.Join("testdata", fmt.Sprintf("keys-%d.txt", Version))

// keysVar writes today's version's keys, as it writes the module's other
// goldens.
const keysVar = "HYPERCASE_UPDATE_GOLDEN"

// keysSum is the SHA-256 sum of keysFile. Today's keys change only with
// it, by hand: once a commit of main holds today's version, a change to its
// keys is a new version, which only the person changing them knows, so no
// update rewrites the sum.
const keysSum = "2ba5956b5458574b2853816a256dc513ae3b8008a317fa0c89e4075918905151"

// TestVersionKeys: testdata/keys-<N>.txt holds the key paths of a registry
// of today's version, N, as encoding/json writes them, recorded by its sum
// in keysSum, so a change to a registry's keys is a new version, and a
// registry that holds every key reads. HYPERCASE_UPDATE_GOLDEN=1 writes
// the keys.
func TestVersionKeys(t *testing.T) {
	now := []byte(strings.Join(registrytest.KeyPaths(t, reflect.TypeFor[Registry]()), "\n") + "\n")
	if os.Getenv(keysVar) == "1" {
		if err := os.WriteFile(keysFile, now, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	data, err := os.ReadFile(keysFile)
	if err != nil {
		t.Fatalf("%v\nRun %s=1 go test ./... to write version %d's keys.", err, keysVar, Version)
	}
	if !bytes.Equal(data, now) {
		t.Errorf("a registry's keys are not those of version %d (-%s +today):\n%s\nA change to them is a new version, unless no commit of main records version %d: bump Version if one does, and run %s=1 go test ./... to write the keys.", Version, keysFile, diff.Lines(data, now), Version, keysVar)
	}
	if sum := fmt.Sprintf("%x", sha256.Sum256(data)); sum != keysSum {
		t.Errorf("%s changed: keysSum is %s, the sum of today's version's keys, where the file's is %s.\nIf a commit of main records version %d, the change is a new version: restore the keys, bump Version, and run %s=1 go test ./... to write the new version's keys. If none does, make keysSum %q.", keysFile, keysSum, sum, Version, keysVar, sum)
	}

	// A registry that holds every key, and that the update could have
	// written, so that Parse's checks of what it holds pass: its morphism
	// is named apart from its suite, the suite's path and the hypothesis's
	// predicate's pass through the morphism, each output declaration
	// records one of the statements of Inputs, and the cross-check is a
	// check of its own, of two tests, since no check is both a hypothesis
	// and a cross-check.
	g := registrytest.Populated(t, reflect.TypeFor[Registry]()).Interface().(Registry)
	g.Morphisms[0].Name = "y"
	g.Morphisms[0].Paths[0].Morphisms = []string{}
	g.Suites[0].Paths[0].Morphisms = []string{"y"}
	g.Checks[0].Hypothesis.Predicate.Paths[0].Morphisms = []string{"y"}
	for _, o := range []*Output{&g.Suites[0].Outputs[0], &g.Morphisms[0].Outputs[0], &g.Morphisms[0].ProductFiles[0]} {
		o.Inputs = InputsAll
	}
	g.Checks[0].CrossCheck = nil
	g.Checks = append(g.Checks, Check{Name: "z", Description: "x", CrossCheck: &CrossCheck{Tests: []string{"x", "y"}, Files: []string{"x"}}})
	if _, err := Parse(g.Marshal()); err != nil {
		t.Errorf("a registry that holds every key of version %d: %v", Version, err)
	}
}

// TestPeek: a registry's head, its corpus root and the patterns of its
// test files, is read once its version is today's, a corpus root with a ~
// included. One that gives no version is no registry, and one of
// another version, older or newer, is a VersionError that names it,
// whatever else it records, since another version may record its head
// otherwise. Of today's version, one that records no corpus root, a corpus
// root that isn't a clean slash path from the repository's top or that
// starts with .., or test file patterns the update couldn't have written,
// is refused as no registry, by Peek and Parse alike.
func TestPeek(t *testing.T) {
	rust := parseNow()
	rust.CorpusRoot, rust.TestFiles = dirAt("a/b~c"), []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}
	if h, err := Peek(rust.Marshal()); err != nil || h.CorpusRoot != dirAt("a/b~c") || !slices.Equal(h.TestFiles, rust.TestFiles) {
		t.Errorf("Peek of a registry over a/b~c = %+v, %v; want the corpus root a/b~c and the test file patterns %q", h, err, rust.TestFiles)
	}

	for _, tt := range []struct {
		data    string
		version int
	}{
		{olderData, 1},
		{fmt.Sprintf(`{"version": %d, "harness": "a", "testFiles": ["[^._]*_test.go"]}`, Version-1), Version - 1},
		{fmt.Sprintf(`{"version": %d}`, Version+1), Version + 1},
		{fmt.Sprintf(`{"version": %d, "corpusRoot": 7, "testFiles": "x"}`, Version+1), Version + 1},
		{fmt.Sprintf(`{"version": %d, "corpusRoot": "../a", "a field of a later hypercase": {}}`, Version+1), Version + 1},
	} {
		var fe *VersionError
		if _, err := Peek([]byte(tt.data)); !errors.As(err, &fe) || fe.Version != tt.version {
			t.Errorf("Peek(%.50s…): got %v, want a VersionError of version %d", tt.data, err, tt.version)
		}
	}
	// A registry written before version 25 records its version under
	// format, and reads as no registry too, which hypercase#341 asks about.
	for _, bad := range []string{`{"version": 0, "corpusRoot": "."}`, `{"version": -1}`, `{"corpusRoot": "."}`, `{"format": 24, "corpusRoot": ".", "testFiles": ["[^._]*_test.go"]}`} {
		if _, err := Peek([]byte(bad)); err == nil || err.Error() != "it is not a registry: it records no version" {
			t.Errorf("Peek(%s): got %v, want it refused as no registry, for no version", bad, err)
		}
	}
	for _, bad := range []string{`not json`, `[]`, `{"version": "18"}`} {
		if _, err := Peek([]byte(bad)); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry: ") {
			t.Errorf("Peek(%s): got %v, want it refused as no registry", bad, err)
		}
	}

	// Each edit is of parseNow's registry, which Parse reads: it sets a
	// key of the head to a JSON value, or removes it where the value is
	// "".
	const pattern = "where each is a slash path relative to the package's directory, other than ., each of whose elements is a pattern in the syntax of path.Match"
	const unclean = "is no clean slash path from the repository's top, such as walkthrough/sheets or ."
	for _, tt := range []struct {
		key, value, want string
	}{
		{"corpusRoot", "", noCorpusRoot},
		{"corpusRoot", `null`, noCorpusRoot},
		{"corpusRoot", `""`, `it is not a registry: the corpus root "" ` + unclean},
		{"corpusRoot", `"./a"`, `it is not a registry: the corpus root "./a" ` + unclean},
		{"corpusRoot", `"a/"`, `it is not a registry: the corpus root "a/" ` + unclean},
		{"corpusRoot", `"/a"`, `it is not a registry: the corpus root "/a" ` + unclean},
		{"corpusRoot", `"a/../b"`, `it is not a registry: the corpus root "a/../b" ` + unclean},
		{"corpusRoot", `".."`, `it is not a registry: the corpus root ".." ` + unclean},
		{"corpusRoot", `"../go"`, `it is not a registry: the corpus root "../go" ` + unclean},
		{"testFiles", "", "it is not a registry: the registry records no test file patterns, where a registry records the patterns of its package's test files"},
		{"testFiles", `null`, "it is not a registry: the registry records no test file patterns, where a registry records the patterns of its package's test files"},
		{"testFiles", `[]`, "it is not a registry: the registry records no test file patterns, where a registry records the patterns of its package's test files"},
		{"testFiles", `["../x_test.go"]`, `it is not a registry: the registry records the test file pattern "../x_test.go", ` + pattern},
		{"testFiles", `["tests/"]`, `it is not a registry: the registry records the test file pattern "tests/", ` + pattern},
		{"testFiles", `["."]`, `it is not a registry: the registry records the test file pattern ".", ` + pattern},
		{"testFiles", `["tests/[a-.rs"]`, `it is not a registry: the registry records the test file pattern "tests/[a-.rs", ` + pattern},
		// An element of a pattern is a pattern of its own, so an escaped
		// slash is none.
		{"testFiles", `["a\\/b_test.go"]`, `it is not a registry: the registry records the test file pattern "a\\/b_test.go", ` + pattern},
		{"testFiles", `["x_test.go", "x_test.go"]`, "it is not a registry: the registry records the test file pattern x_test.go twice, where it records each once"},
	} {
		var m map[string]json.RawMessage
		if err := json.Unmarshal(parseNow().Marshal(), &m); err != nil {
			t.Fatal(err)
		}
		delete(m, tt.key)
		if tt.value != "" {
			m[tt.key] = json.RawMessage(tt.value)
		}
		data, err := json.Marshal(m)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := Peek(data); err == nil || err.Error() != tt.want {
			t.Errorf("Peek with %s %s: got %v, want %s", tt.key, tt.value, err, tt.want)
		}
		if _, err := Parse(data); err == nil || err.Error() != tt.want {
			t.Errorf("Parse with %s %s: got %v, want %s", tt.key, tt.value, err, tt.want)
		}
	}
}

// TestPeekHandEdited records how Peek reads three heads a person might
// write by hand, which Go and Rust read differently, until hypercase#243
// settles how both read them. Go reads "version": null as no
// version, a key that differs from a field's name only in case,
// "CorpusRoot", as that field, and the last of two keys of one field.
func TestPeekHandEdited(t *testing.T) {
	const files = `"testFiles": ["[^._]*_test.go"]`
	head := func(corpusRoot string) Head {
		return Head{CorpusRoot: dirAt(corpusRoot), TestFiles: []string{root.TestFiles}}
	}
	for _, tt := range []struct {
		name, data string
		want       Head
		err        string
	}{
		{"a null version", fmt.Sprintf(`{"version": null, "corpusRoot": "p", %s}`, files), Head{}, "it is not a registry: it records no version"},
		{"a key in another case", fmt.Sprintf(`{"version": %d, "CorpusRoot": "p", %s}`, Version, files), head("p"), ""},
		{"a key twice", fmt.Sprintf(`{"version": %d, "corpusRoot": "p", "corpusRoot": "q", %s}`, Version, files), head("q"), ""},
	} {
		got, err := Peek([]byte(tt.data))
		var gotErr string
		if err != nil {
			gotErr = err.Error()
		}
		if gotErr != tt.err || !reflect.DeepEqual(got, tt.want) {
			t.Errorf("%s: Peek(%s) = %+v, %q; want %+v, %q", tt.name, tt.data, got, gotErr, tt.want, tt.err)
		}
	}
}

// TestParseHandEdited records how Parse reads a registry a person might
// edit by hand, with a key that differs from a field's name only in case,
// "SPELLING" for a type's spelling, which Go and Rust read differently,
// until hypercase#243 settles how both read it. Go reads it as that field.
func TestParseHandEdited(t *testing.T) {
	now := parseNow()
	data := strings.Replace(string(now.Marshal()), `"spelling": "m.Sheet"`, `"SPELLING": "m.Sheet"`, 1)
	if !strings.Contains(data, `"SPELLING": "m.Sheet"`) {
		t.Fatalf("parseNow's registry spells no type m.Sheet:\n%s", data)
	}
	got, err := Parse([]byte(data))
	if err != nil {
		t.Fatalf("Parse gave %v, want the registry read as parseNow's", err)
	}
	if !bytes.Equal(got.Marshal(), now.Marshal()) {
		t.Errorf("read as\n%s\nwant\n%s", got.Marshal(), now.Marshal())
	}
}

// TestDeclarations: a registry declares the corpora of each suite over the
// raw input, in the suites' order, then each format's Dir, with its
// type. A suite over a format declares nothing.
func TestDeclarations(t *testing.T) {
	r := Registry{
		Formats: []Format{{Dir: "sheet"}, {Dir: "grid"}},
		Suites: []Suite{
			{Name: "count", Consumes: rawGo, Corpora: []string{"csv"}},
			{Name: "evaluate", Consumes: TypeName{"m.Sheet", "example.com/m.Sheet"}, Corpora: []string{"sheet", "book"}},
			{Name: "tally", Consumes: rawGo, Corpora: []string{"loose"}},
		},
	}
	var got []string
	for _, d := range r.Declarations() {
		if d.Format == nil {
			got = append(got, d.Dir+" (raw)")
			continue
		}
		i := slices.IndexFunc(r.Formats, func(ct Format) bool { return ct.Dir == d.Dir })
		switch {
		case i < 0:
			t.Fatalf("the declaration of %s has a type, and no format of the registry has that Dir", d.Dir)
		case d.Format != &r.Formats[i]:
			t.Errorf("the declaration of %s points at another type than the registry's %s", d.Dir, d.Dir)
		default:
			got = append(got, d.Dir)
		}
	}
	if want := []string{"csv (raw)", "loose (raw)", "sheet", "grid"}; !slices.Equal(got, want) {
		t.Errorf("Declarations = %q, want %q", got, want)
	}
}

// at is parseNow's registry, of the corpus root c, with the test file
// patterns given.
func at(c string, testFiles ...string) *fstest.MapFile {
	r := parseNow()
	r.CorpusRoot, r.TestFiles = dirAt(c), testFiles
	return &fstest.MapFile{Data: r.Marshal()}
}

// goTests and rustTests are the test file patterns of Go's packages and
// of Rust's, as each language's update writes them.
const goTests = "[^._]*_test.go"

var rustTests = []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}

// TestReadSet: a corpus root's set is the registries in the repository's
// testdata/hypercase/ that name it, read whole, in their harnesses' order,
// and by language for one harness: every language's, in a directory named
// by the language, a language neither port writes among them, each the
// registry.json of a harness directory named by its package's path from
// the repository's top, one of whose test file patterns matches a test file in the package's directory, the
// top's own package and one beside the corpus root among them. The set's
// Roots are the corpus roots every registry names, each once. ReadSet walks
// no tree: a file elsewhere, in a corpus root's testdata/hypercase/ or a
// nested repository's, isn't read. A temp file a write left is passed over
// where writes may be in flight, as in an update, and refused as a write
// cut short, whatever package it was of, where none may be. A corpus root
// no registry names has none, and so has every corpus root of a repository
// with no testdata/hypercase/.
func TestReadSet(t *testing.T) {
	test := &fstest.MapFile{Data: []byte("package x\n")}
	fsys := fstest.MapFS{
		"c/x_test.go":                                test,
		"testdata/hypercase/go/c/registry.json":      at("c", goTests),
		"c/a/x_test.go":                              test,
		"testdata/hypercase/go/c~a/registry.json":    at("c", goTests),
		"c/a/b/x_test.go":                            test,
		"testdata/hypercase/go/c~a~b/registry.json":  at("c", goTests),
		"c/a/tests/t/main.rs":                        test,
		"testdata/hypercase/rust/c~a/registry.json":  at("c", rustTests...),
		"c/py/test_x.py":                             test,
		"testdata/hypercase/py/c~py/registry.json":   at("c", "test_*.py"),
		"go/x_test.go":                               test,
		"testdata/hypercase/go/go/registry.json":     at("c", goTests),
		"x_test.go":                                  test,
		"testdata/hypercase/go/_top/registry.json":   at("c", goTests),
		"d/x_test.go":                                test,
		"testdata/hypercase/go/d/registry.json":      at("d", goTests),
		"testdata/hypercase/go/.hypercase-tmp-1":     {Data: []byte("{")},
		"c/testdata/hypercase/go/_top/registry.json": {Data: []byte("not json\n")},
		"n/testdata/hypercase/go/_top/registry.json": {Data: []byte("not json\n")},
		"testdata/hypercase.json":                    {Data: []byte("not json\n")},
	}
	s, err := ReadSet(fsys, dirAt("c"), true)
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, g := range s.Regs {
		got = append(got, g.Lang+" "+g.Package.Dir()+" "+g.Path())
		if g.Registry.CorpusRoot != dirAt("c") || g.Package != root.HarnessOf(dirAt("c"), g.Dir) {
			t.Errorf("the registry at %s records the corpus root %s, and is taken as the harness %s", g.Path(), g.Registry.CorpusRoot, g.Package)
		}
	}
	want := []string{
		"go . testdata/hypercase/go/c/registry.json",
		"go .. testdata/hypercase/go/_top/registry.json",
		"go ../go testdata/hypercase/go/go/registry.json",
		"go a testdata/hypercase/go/c~a/registry.json",
		"rust a testdata/hypercase/rust/c~a/registry.json",
		"go a/b testdata/hypercase/go/c~a~b/registry.json",
		"py py testdata/hypercase/py/c~py/registry.json",
	}
	if !slices.Equal(got, want) {
		t.Errorf("the set of c is\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
	if want := []root.RepoDir{dirAt("c"), dirAt("d")}; !slices.Equal(s.Roots, want) {
		t.Errorf("the set's Roots are %v, want %v", s.Roots, want)
	}
	const temp = "testdata/hypercase/go/.hypercase-tmp-1: it is a temp file left by a write that was cut short"
	var temps SetErrors
	if s, err := ReadSet(fsys, dirAt("c"), false); s != nil || !errors.As(err, &temps) || err.Error() != temp || !temps[0].Unowned || !errors.As(temps[0], new(*TempError)) {
		t.Errorf("ReadSet with no write in flight gave the set %v and the error %v; want the temp file refused alone, as no registry's file:\n%s", s, err, temp)
	}
	if s, err := ReadSet(fsys, dirAt("c/a"), true); err != nil || len(s.Regs) != 0 {
		t.Errorf("ReadSet of a corpus root no registry names = %+v, %v; want no registry", s, err)
	}
	if s, err := ReadSet(fstest.MapFS{"c/x_test.go": test}, dirAt("c"), false); err != nil || len(s.Regs) != 0 || len(s.Roots) != 0 {
		t.Errorf("ReadSet of a repository with no testdata/hypercase/ = %+v, %v; want no registry", s, err)
	}

	edited, err := Parse(parseNow().Marshal())
	if err != nil {
		t.Fatal(err)
	}
	byHand[0].edit(edited)
	parseRefuses, err := json.Marshal(edited)
	if err != nil {
		t.Fatal(err)
	}
	outside := bytes.Replace(at(".", goTests).Data, []byte(`"corpusRoot": "."`), []byte(`"corpusRoot": "../o"`), 1)
	if bytes.Equal(outside, at(".", goTests).Data) {
		t.Fatal("the registry records no corpus root to edit")
	}
	old := bytes.Replace(at(".", goTests).Data, []byte(fmt.Sprintf(`"version": %d`, Version)), []byte(`"version": 22`), 1)
	if bytes.Equal(old, at(".", goTests).Data) {
		t.Fatal("the registry records no version to edit")
	}
	s, err = ReadSet(fstest.MapFS{
		"x_test.go": test,
		"testdata/hypercase/go/_top/registry.json": at(".", goTests),
		"testdata/hypercase/notes.txt":             test,
		"testdata/hypercase/Go/..json":             at(".", goTests),
		"testdata/hypercase/go/x.txt":              test,
		"testdata/hypercase/go/a~~b/registry.json": at(".", goTests),
		"testdata/hypercase/go/x~/registry.json":   at(".", goTests),
		"testdata/hypercase/go/h/checks/x.txt":     test,
		// A write of i's registry, its first, was cut short.
		"testdata/hypercase/go/i/" + tempwrite.Prefix + "registry.json-123": test,
		"testdata/hypercase/go/k":                 {Mode: fs.ModeSymlink, Data: []byte("_top")},
		"testdata/hypercase/go/old.json":          {Data: old},
		"testdata/hypercase/go/d/registry.json/x": test,
		"testdata/hypercase/go/l/registry.json":   {Mode: fs.ModeSymlink, Data: []byte("..json")},
		"testdata/hypercase/go/n/registry.json":   {Data: []byte("not json\n")},
		"testdata/hypercase/go/f/registry.json":   {Data: []byte(`{"version": 1, "corpusRoot": "."}`)},
		"o/x_test.go":                             test,
		"testdata/hypercase/go/o/registry.json":   {Data: outside},
		"testdata/hypercase/go/s/registry.json":   at(".", goTests),
		"t":                                       test,
		"testdata/hypercase/go/t/registry.json":   at(".", goTests),
		// Rust's test file is a directory, which matches no pattern.
		"r/tests/a.rs/x": test,
		"testdata/hypercase/rust/r/registry.json": at(".", rustTests...),
		"e/x_test.go":                                 test,
		"testdata/hypercase/go/e/registry.json":       {Data: parseRefuses},
		"testdata/hypercase/go/..~..~x/registry.json": at(".", goTests),
		// The registry of another corpus root fails the reader of this one.
		"g/x_test.go":                           test,
		"testdata/hypercase/go/g/registry.json": at("g", "x"),
	}, root.TopDir(), false)
	var errs SetErrors
	if s != nil || !errors.As(err, &errs) {
		t.Fatalf("ReadSet of a repository with registries it can't take gave the set %v and the error %v", s, err)
	}
	var fe *VersionError
	is := func(want string) func(error) bool {
		return func(err error) bool { return err.Error() == want }
	}
	notDir := is("it is no harness directory: a package's harness directory is a directory, named by its package's path from the repository's top, each / written ~, or _top for the package at the top")
	notFile := is("it is no registry: a registry is a regular file")
	flat := is("it is no registry's file: a language's directory has only a harness directory for each package, with the package's registry, registry.json, in it")
	stale := func(patterns ...string) func(error) bool {
		return func(err error) bool {
			var se *StaleError
			return errors.As(err, &se) && slices.Equal(se.Patterns, patterns)
		}
	}
	wantErrs := []struct {
		path    string
		is      func(error) bool
		unowned bool
	}{
		{"testdata/hypercase/Go", is(`its name, "Go", breaks the naming rule, lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, which a language's directory of registries follows`), true},
		{"testdata/hypercase/go/..~..~x", notDir, true},
		{"testdata/hypercase/go/a~~b", notDir, true},
		{"testdata/hypercase/go/d/registry.json", notFile, true},
		{"testdata/hypercase/go/e/registry.json", func(err error) bool { return strings.Contains(err.Error(), byHand[0].want) }, false},
		{"testdata/hypercase/go/f/registry.json", func(err error) bool { return errors.As(err, &fe) && fe.Version == 1 }, false},
		{"testdata/hypercase/go/g/registry.json", stale("x"), false},
		{"testdata/hypercase/go/h", func(err error) bool {
			return errors.As(err, new(*NoRegistryError)) && err.Error() == "it has no registry.json, the package's registry"
		}, true},
		{"testdata/hypercase/go/i", is("it has no registry.json, the package's registry, only a temp file a write of it left"), true},
		{"testdata/hypercase/go/k", notDir, true},
		{"testdata/hypercase/go/l/registry.json", notFile, true},
		{"testdata/hypercase/go/n/registry.json", func(err error) bool { return strings.HasPrefix(err.Error(), "it is not a registry: ") }, true},
		{"testdata/hypercase/go/o/registry.json", is(`it is not a registry: the corpus root "../o" is no clean slash path from the repository's top, such as walkthrough/sheets or .`), true},
		{"testdata/hypercase/go/old.json", func(err error) bool {
			var flat *FlatError
			return errors.As(err, &flat) && errors.As(err, &fe) && fe.Version == 22 && strings.HasPrefix(err.Error(), "it is a registry, of another version: ")
		}, true},
		{"testdata/hypercase/go/s/registry.json", stale(goTests), false},
		{"testdata/hypercase/go/t/registry.json", stale(goTests), false},
		{"testdata/hypercase/go/x.txt", flat, true},
		{"testdata/hypercase/go/x~", notDir, true},
		{"testdata/hypercase/notes.txt", is("it is no registry's file: testdata/hypercase has a directory for each language, of its registries"), true},
		{"testdata/hypercase/rust/r/registry.json", stale(rustTests...), false},
	}
	if len(errs) != len(wantErrs) {
		t.Fatalf("ReadSet refused %d files, want %d:\n%v", len(errs), len(wantErrs), errs)
	}
	for i, tt := range wantErrs {
		if e := errs[i]; e.Path != tt.path || !tt.is(e.Err) || e.Unowned != tt.unowned {
			t.Errorf("refusal %d is of %s, for %v, with Unowned %t; want one of %s, with Unowned %t", i, e.Path, e.Err, e.Unowned, tt.path, tt.unowned)
		}
	}
	const wantStale = "testdata/hypercase/rust/r/registry.json: its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers"
	if got := errs[len(errs)-1].Error(); got != wantStale {
		t.Errorf("the stale registry's refusal reads\n%s\nwant\n%s", got, wantStale)
	}

	// A file, or a directory, the tree can't read fails ReadSet at once, as
	// no registry it refuses: the tree's reading is what is wrong. What fails
	// is named by its path from the repository's top, whatever corpus root
	// is read.
	good := fstest.MapFS{
		"c/x_test.go":                             test,
		"testdata/hypercase/go/c/registry.json":   at("c", goTests),
		"c/a/x_test.go":                           test,
		"testdata/hypercase/go/c~a/registry.json": at("c", goTests),
	}
	for _, tt := range []struct {
		name, want string
	}{
		{"testdata", "reading testdata: permission denied"},
		{"testdata/hypercase", "reading testdata/hypercase: permission denied"},
		{"testdata/hypercase/go", "reading testdata/hypercase/go: permission denied"},
		{"testdata/hypercase/go/c~a/registry.json", "reading testdata/hypercase/go/c~a/registry.json: permission denied"},
		{"c/a", "reading c/a: permission denied"},
	} {
		s, err := ReadSet(&failing{FS: good, name: tt.name, from: 1}, dirAt("c"), false)
		if s != nil || err == nil || errors.As(err, &errs) || err.Error() != tt.want {
			t.Errorf("ReadSet of a tree that can't read %s gave the set %v and the error %v, want %q alone", tt.name, s, err, tt.want)
		}
	}
	// testdata/, or testdata/hypercase/, as a symbolic link fails ReadSet
	// and ReadRoots at once, whatever it leads to: a revision's tree has
	// no files under it.
	for _, link := range []string{"testdata", "testdata/hypercase"} {
		linked := fstest.MapFS{
			"c/x_test.go":                test,
			link:                         {Mode: fs.ModeSymlink, Data: []byte(strings.Repeat("../", strings.Count(link, "/")) + "shared")},
			"shared/hypercase/go/c.json": at("c", goTests),
			"shared/go/c.json":           at("c", goTests),
		}
		want := link + " is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it"
		if s, err := ReadSet(linked, dirAt("c"), false); s != nil || err == nil || errors.As(err, &errs) || err.Error() != want {
			t.Errorf("ReadSet with %s a link gave the set %v and the error %v, want %q alone", link, s, err, want)
		}
		if roots, err := ReadRoots(linked); roots != nil || err == nil || err.Error() != want {
			t.Errorf("ReadRoots with %s a link gave %v and the error %v, want %q alone", link, roots, err, want)
		}
	}
}

// TestReadRoots: the corpus roots a repository's registries name, each
// root once, in order. ReadRoots checks every registry as ReadSet does, so
// each file ReadSet refuses fails it, with the same SetErrors: one whose
// head can't be read, whose corpus root can't be told, and one that is
// stale, though its head names a corpus root. A repository with no
// testdata/hypercase/ names none.
func TestReadRoots(t *testing.T) {
	test := &fstest.MapFile{Data: []byte("package x\n")}
	fsys := fstest.MapFS{
		"x_test.go":                                test,
		"a/x/x_test.go":                            test,
		"b/x_test.go":                              test,
		"b/tests/corpus.rs":                        test,
		"c/py/test_x.py":                           test,
		"testdata/hypercase/go/b/registry.json":    at("b", goTests),
		"testdata/hypercase/rust/b/registry.json":  at("b", rustTests...),
		"testdata/hypercase/go/a~x/registry.json":  at("a/x", goTests),
		"testdata/hypercase/go/_top/registry.json": at("a", goTests),
		"testdata/hypercase/py/c~py/registry.json": at(".", "test_*.py"),
	}
	roots, err := ReadRoots(fsys)
	if want := []root.RepoDir{root.TopDir(), dirAt("a"), dirAt("a/x"), dirAt("b")}; err != nil || !slices.Equal(roots, want) {
		t.Errorf("ReadRoots = %v, %v; want %v", roots, err, want)
	}
	fsys["testdata/hypercase/go/n/registry.json"] = &fstest.MapFile{Data: []byte("not json\n")}
	fsys["testdata/hypercase/go/.hypercase-tmp-1"] = &fstest.MapFile{Data: []byte("{")}
	delete(fsys, "a/x/x_test.go")
	const want = "testdata/hypercase/go/.hypercase-tmp-1: it is a temp file left by a write that was cut short\n" +
		"testdata/hypercase/go/a~x/registry.json: its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers\n" +
		"testdata/hypercase/go/n/registry.json: it is not a registry: invalid character 'o' in literal null (expecting 'u')"
	var errs SetErrors
	if roots, err := ReadRoots(fsys); roots != nil || !errors.As(err, &errs) || err.Error() != want {
		t.Errorf("ReadRoots of a repository with files ReadSet refuses = %v, %v; want\n%s", roots, err, want)
	}
	if roots, err := ReadRoots(fstest.MapFS{"x_test.go": test}); roots != nil || err != nil {
		t.Errorf("ReadRoots of a repository with no testdata/hypercase/ = %v, %v; want none", roots, err)
	}
}

// TestReadSetConflict: a registry a merge left git's conflict markers in
// is refused, by Peek and so by ReadSet, with a message that names it, the
// byte of the first marker and how to end the conflict, and is the
// registry of its package, which its update writes.
func TestReadSetConflict(t *testing.T) {
	data := string(at("c", goTests).Data)
	i := strings.Index(data, "  \"corpusRoot\"")
	if i < 0 {
		t.Fatalf("the registry records no corpusRoot:\n%s", data)
	}
	line := data[i : i+strings.IndexByte(data[i:], '\n')+1]
	conflicted := data[:i] + "<<<<<<< HEAD\n" + line + "=======\n" + strings.Replace(line, `"c"`, `"d"`, 1) + ">>>>>>> main\n" + data[i+len(line):]
	var ce *conflict.Error
	if _, err := Peek([]byte(conflicted)); !errors.As(err, &ce) || ce.Offset != i || ce.Path != "" {
		t.Errorf("Peek of a registry with conflict markers gives %v; want a *conflict.Error at byte %d, with no path", err, i)
	}
	fsys := fstest.MapFS{
		"c/x_test.go":                           {Data: []byte("package x\n")},
		"testdata/hypercase/go/c/registry.json": {Data: []byte(conflicted)},
	}
	_, err := ReadSet(fsys, dirAt("c"), false)
	want := fmt.Sprintf("testdata/hypercase/go/c/registry.json has git's conflict markers at byte %d. %s", i, conflict.Procedure)
	var errs SetErrors
	if !errors.As(err, &errs) || err.Error() != want || errs[0].Unowned || errs[0].Lang != "go" || errs[0].Package != dirAt("c") {
		t.Errorf("ReadSet of a registry with conflict markers gives %#v; want it refused as go's registry of c:\n%s", err, want)
	}
}

// TestFirstRegistryWrite: a package's first update makes its harness
// directory with its registry already in it, by
// tempwrite.UnsyncedWithDir, so ReadSet, reading the registries while
// writes may be in flight, as another package's update reads them, finds
// the harness directory with its registry or no harness directory, and
// refuses nothing, at the moment before the rename too. With no write in
// flight, as in a normal run, ReadSet refuses the temp directory, as a
// first update cut short at that moment leaves it.
func TestFirstRegistryWrite(t *testing.T) {
	top := t.TempDir()
	write := func(p string, data []byte) {
		t.Helper()
		p = filepath.Join(top, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, data, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	// The packages a, whose registry is there, and b, whose first update
	// writes its registry, over the corpus root c.
	write("a/x_test.go", []byte("package x\n"))
	write("b/x_test.go", []byte("package x\n"))
	write("c/sheet/one.txtar", []byte("One sheet.\n"))
	write(PathOf("go", dirAt("a")), at("c", goTests).Data)
	var during, normal []error
	hooks.AfterTemp = func(tmp string) error {
		_, err := ReadSet(os.DirFS(top), dirAt("c"), true)
		during = append(during, err)
		_, err = ReadSet(os.DirFS(top), dirAt("c"), false)
		rel, _ := filepath.Rel(top, tmp)
		var errs SetErrors
		if !errors.As(err, &errs) || len(errs) != 1 || errs[0].Path != filepath.ToSlash(rel) || !errs[0].Unowned || !errors.As(errs[0], new(*TempError)) {
			normal = append(normal, fmt.Errorf("%s: %v", filepath.ToSlash(rel), err))
		}
		return nil
	}
	err := tempwrite.UnsyncedWithDir(filepath.Join(top, filepath.FromSlash(PathOf("go", dirAt("b")))), at("c", goTests).Data)
	hooks.AfterTemp = nil
	if err != nil {
		t.Fatal(err)
	}
	if len(during) == 0 {
		t.Fatal("the write made no temp file or directory")
	}
	for _, err := range during {
		if err != nil {
			t.Errorf("ReadSet, in flight, before the registry's rename, refuses the registries:\n%v", err)
		}
	}
	for _, err := range normal {
		t.Errorf("ReadSet, with no write in flight, before the registry's rename, gives %v; want the temp directory refused alone, as a temp file a write left", err)
	}
	if s, err := ReadSet(os.DirFS(top), dirAt("c"), false); err != nil || len(s.Regs) != 2 {
		t.Errorf("ReadSet after the write gives %v; want a's registry and b's", err)
	}
}

// TestReadSetLinks: ReadSet matches each package's test files within the
// tree it reads, the repository's top, so a symbolic link to a test file
// counts where it resolves within the repository, though into another
// package's directory, and a link that leaves the repository counts for no
// test file, though where it leads has one on disk.
func TestReadSetLinks(t *testing.T) {
	test := &fstest.MapFile{Data: []byte("package x\n")}
	link := func(target string) *fstest.MapFile {
		return &fstest.MapFile{Mode: fs.ModeSymlink, Data: []byte(target)}
	}
	// Each tree's repository is w, which ReadSet reads.
	for _, tt := range []struct {
		name  string
		files fstest.MapFS
		// stale is the one registry ReadSet refuses, as stale, or "" for
		// none.
		stale string
	}{
		{"a link out of the repository", fstest.MapFS{
			"w/c/x_test.go": link("../../shared/x_test.go"),
			"w/testdata/hypercase/go/c/registry.json": at("c", goTests),
			"shared/x_test.go":                        test,
		}, "testdata/hypercase/go/c/registry.json"},
		{"a link out of the repository, from a package below the corpus root", fstest.MapFS{
			"w/c/a/x_test.go": link("../../../shared/x_test.go"),
			"w/testdata/hypercase/go/c~a/registry.json": at("c", goTests),
			"shared/x_test.go":                          test,
		}, "testdata/hypercase/go/c~a/registry.json"},
		{"a link out of the corpus root, into another package's directory", fstest.MapFS{
			"w/c/x_test.go": link("../g/x_test.go"),
			"w/testdata/hypercase/go/c/registry.json": at("c", goTests),
			"w/g/x_test.go": test,
			"w/testdata/hypercase/go/g/registry.json": at("c", goTests),
		}, ""},
		{"a link within the corpus root", fstest.MapFS{
			"w/c/x_test.go":                           link("shared/x_test.go"),
			"w/c/shared/x_test.go":                    test,
			"w/testdata/hypercase/go/c/registry.json": at("c", goTests),
		}, ""},
	} {
		fsys, err := fs.Sub(tt.files, "w")
		if err != nil {
			t.Fatal(err)
		}
		s, err := ReadSet(fsys, dirAt("c"), false)
		var errs SetErrors
		var se *StaleError
		stale := ""
		if errors.As(err, &errs) && len(errs) == 1 && errors.As(errs[0], &se) {
			stale = errs[0].Path
		}
		if stale != tt.stale || tt.stale == "" && err != nil {
			t.Errorf("%s: got %+v, %v; want stale %q", tt.name, s, err, tt.stale)
		}
	}
}

// TestReadSetPackageLinks: a package whose path from the repository's top
// goes through a symbolic link, its own directory or one above it, under
// the corpus root or beside it, has its test files under the link on disk,
// and none in a revision's tree, which has no files under a link. So every
// reader refuses its registry alike, on disk, in the working tree and in a
// commit, naming the link, as one no update writes. The registry of the
// package by its real path, where the same test files are, each takes.
func TestReadSetPackageLinks(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{
		"c/real/x_test.go":                               "package x\n",
		"c/real/sub/x_test.go":                           "package x\n",
		"testdata/hypercase/go/c~real/registry.json":     string(at("c", goTests).Data),
		"testdata/hypercase/go/c~link/registry.json":     string(at("c", goTests).Data),
		"testdata/hypercase/go/c~link~sub/registry.json": string(at("c", goTests).Data),
		"testdata/hypercase/go/g/registry.json":          string(at("c", goTests).Data),
	})
	for _, l := range [][2]string{{"c/link", "real"}, {"g", "c/real"}} {
		if err := os.Symlink(l[1], filepath.Join(g.Dir, filepath.FromSlash(l[0]))); err != nil {
			t.Skipf("no symbolic links here: %v", err)
		}
	}
	commit := g.Commit("links")
	repo, err := gitfs.Open(g.Dir, gittest.Env())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := repo.Close(); err != nil {
			t.Error(err)
		}
	})
	tree, err := repo.Tree(commit)
	if err != nil {
		t.Fatal(err)
	}
	const why = ", and a revision's tree has no files under a link, so only a reader of the files on disk would find the package's test files"
	const want = "testdata/hypercase/go/c~link/registry.json: its package's path, c/link, goes through the symbolic link c/link" + why + "\n" +
		"testdata/hypercase/go/c~link~sub/registry.json: its package's path, c/link/sub, goes through the symbolic link c/link" + why + "\n" +
		"testdata/hypercase/go/g/registry.json: its package's path, g, goes through the symbolic link g" + why
	for _, tree := range []struct {
		name string
		fsys fs.FS
	}{
		{"on disk", os.DirFS(g.Dir)},
		{"in the working tree", gitfs.WorkTree(g.Dir)},
		{"in a commit", tree},
	} {
		s, err := ReadSet(tree.fsys, dirAt("c"), false)
		var errs SetErrors
		ok := s == nil && errors.As(err, &errs) && err.Error() == want
		for _, e := range errs {
			ok = ok && e.Unowned && errors.As(e.Err, new(*LinkError))
		}
		if !ok {
			t.Errorf("ReadSet %s of a corpus root with packages through symbolic links gave the set %+v and the error\n%v\nwant their registries refused alone, as ones no update writes:\n%s", tree.name, s, err, want)
		}
	}
}

// TestReadSetNestedRepository: a package whose path from the repository's
// top goes into a git repository nested in it, as a submodule is, its own
// directory or one above it, has its test files on disk and in the working
// tree, and none in a commit, which records only the nested repository's
// commit. So every reader refuses its registry alike, on disk, in the
// working tree and in a commit, naming the nested repository, as one no
// update writes. A symbolic link in the nested repository is in no commit
// either, and each reader names the repository, the first of the two on
// the package's path.
func TestReadSetNestedRepository(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{
		"x_test.go":         "package x\n",
		"sub/x_test.go":     "package x\n",
		"sub/pkg/x_test.go": "package x\n",
		"testdata/hypercase/go/_top/registry.json":     string(at(".", goTests).Data),
		"testdata/hypercase/go/sub/registry.json":      string(at("sub", goTests).Data),
		"testdata/hypercase/go/sub~pkg/registry.json":  string(at("sub/pkg", goTests).Data),
		"testdata/hypercase/go/sub~link/registry.json": string(at("sub/link", goTests).Data),
	})
	if err := os.Symlink("pkg", filepath.Join(g.Dir, "sub", "link")); err != nil {
		t.Skipf("no symbolic links here: %v", err)
	}
	g.Git("-C", "sub", "init", "-q", "-b", "main", "--object-format=sha1")
	g.Git("-C", "sub", "add", "-A")
	g.Git("-C", "sub", "commit", "-q", "-m", "sub")
	commit := g.Commit("a submodule")
	repo, err := gitfs.Open(g.Dir, gittest.Env())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := repo.Close(); err != nil {
			t.Error(err)
		}
	})
	tree, err := repo.Tree(commit)
	if err != nil {
		t.Fatal(err)
	}
	const why = ", is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files"
	const want = "testdata/hypercase/go/sub/registry.json: its package's directory, sub" + why + "\n" +
		"testdata/hypercase/go/sub~link/registry.json: its package's directory, sub/link" + why + "\n" +
		"testdata/hypercase/go/sub~pkg/registry.json: its package's directory, sub/pkg" + why
	for _, tree := range []struct {
		name string
		fsys fs.FS
	}{
		{"on disk", os.DirFS(g.Dir)},
		{"in the working tree", gitfs.WorkTree(g.Dir)},
		{"in a commit", tree},
	} {
		s, err := ReadSet(tree.fsys, dirAt("."), false)
		var errs SetErrors
		ok := s == nil && errors.As(err, &errs) && err.Error() == want
		for _, e := range errs {
			ok = ok && e.Unowned && errors.As(e.Err, new(*OutsideError))
		}
		if !ok {
			t.Errorf("ReadSet %s of a repository with packages in a nested repository gave the set %+v and the error\n%v\nwant their registries refused alone, as ones no update writes:\n%s", tree.name, s, err, want)
		}
	}
}

// TestReadSetCorpusRoots: a registry whose corpus root's path from the
// repository's top goes through a symbolic link has the corpus root's
// inputs under the link on disk, and none in a revision's tree, which has
// no files under a link; one whose corpus root is in a git repository
// nested in the tree, as a submodule is, has them on disk and in the
// working tree, and none in a commit. So every reader refuses each alike,
// on disk, in the working tree and in a commit, naming the link or the
// repository, as one no update writes. A registry whose corpus root is the
// link's target each takes, and so one whose corpus root is gone: a
// commit has no directory of a corpus root with no files, so every
// reader finds no inputs there.
func TestReadSetCorpusRoots(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{
		"p/x_test.go":                           "package x\n",
		"q/x_test.go":                           "package x\n",
		"r/x_test.go":                           "package x\n",
		"s/x_test.go":                           "package x\n",
		"real/testdata/sheet/x.txtar":           "An input.\n",
		"sub/corp/testdata/sheet/x.txtar":       "An input.\n",
		"testdata/hypercase/go/p/registry.json": string(at("real", goTests).Data),
		"testdata/hypercase/go/q/registry.json": string(at("link", goTests).Data),
		"testdata/hypercase/go/r/registry.json": string(at("sub/corp", goTests).Data),
		"testdata/hypercase/go/s/registry.json": string(at("gone", goTests).Data),
	})
	if err := os.Symlink("real", filepath.Join(g.Dir, "link")); err != nil {
		t.Skipf("no symbolic links here: %v", err)
	}
	g.Git("-C", "sub", "init", "-q", "-b", "main", "--object-format=sha1")
	g.Git("-C", "sub", "add", "-A")
	g.Git("-C", "sub", "commit", "-q", "-m", "sub")
	commit := g.Commit("corpus roots")
	repo, err := gitfs.Open(g.Dir, gittest.Env())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := repo.Close(); err != nil {
			t.Error(err)
		}
	})
	tree, err := repo.Tree(commit)
	if err != nil {
		t.Fatal(err)
	}
	const want = "testdata/hypercase/go/q/registry.json: its corpus root's path, link, goes through the symbolic link link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the corpus root's inputs\n" +
		"testdata/hypercase/go/r/registry.json: its corpus root, sub/corp, is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files"
	for _, tree := range []struct {
		name string
		fsys fs.FS
	}{
		{"on disk", os.DirFS(g.Dir)},
		{"in the working tree", gitfs.WorkTree(g.Dir)},
		{"in a commit", tree},
	} {
		s, err := ReadSet(tree.fsys, dirAt("real"), false)
		var errs SetErrors
		ok := s == nil && errors.As(err, &errs) && err.Error() == want
		for _, e := range errs {
			ok = ok && e.Unowned && errors.As(e.Err, new(*RootError))
		}
		if !ok {
			t.Errorf("ReadSet %s of a repository with corpus roots through a symbolic link and in a nested repository gave the set %+v and the error\n%v\nwant their registries refused alone, as ones no update writes:\n%s", tree.name, s, err, want)
		}
	}
}

// TestReadSetFinderFiles records that a file the system leaves in a
// directory, as Finder leaves .DS_Store, is no registry's file, in the
// repository's testdata/hypercase/ and in a language's directory there,
// so ReadSet refuses the set, on disk and in the working tree alike, and
// every reader with it. A registry's file may start with a dot, as the
// top's own package's, ..json, does, so ReadSet can't pass over a file for
// its dot. How a registry's file is named waits on hypercase#246.
func TestReadSetFinderFiles(t *testing.T) {
	t.Parallel()
	dir := t.TempDir()
	for _, f := range []struct{ name, data string }{
		{"x_test.go", "package x\n"},
		{"testdata/hypercase/go/_top/registry.json", string(at(".", goTests).Data)},
		{"testdata/hypercase/.DS_Store", ""},
		{"testdata/hypercase/go/.DS_Store", ""},
	} {
		p := filepath.Join(dir, filepath.FromSlash(f.name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(f.data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	const want = "testdata/hypercase/.DS_Store: it is no registry's file: testdata/hypercase has a directory for each language, of its registries\n" +
		"testdata/hypercase/go/.DS_Store: it is no registry's file: a language's directory has only a harness directory for each package, with the package's registry, registry.json, in it"
	for _, tree := range []struct {
		name string
		fsys fs.FS
	}{
		{"on disk", os.DirFS(dir)},
		{"in the working tree", gitfs.WorkTree(dir)},
	} {
		s, err := ReadSet(tree.fsys, root.TopDir(), false)
		var errs SetErrors
		if s != nil || !errors.As(err, &errs) || err.Error() != want || !errs[0].Unowned || !errs[1].Unowned {
			t.Errorf("ReadSet %s of a corpus root with .DS_Store files gave the set %v and the error\n%v\nwant the files refused as no registry's\n%s", tree.name, s, err, want)
		}
	}
}

// TestHasTestFile: a test file pattern matches a test file under the
// package's directory, an element at a time, each by path.Match, through
// directories, as the directories list each entry, so no symbolic link to
// a directory is followed on the way. A test file is a regular file, or a
// symbolic link that resolves to one in the tree, as each toolchain
// compiles it: not a link to a directory, to nothing, to an absolute
// path, out of the tree, or in a loop. A * matches no slash, and an
// escaped meta character matches itself. Go's patterns and Rust's are
// matched by the same rule, with no knowledge of either toolchain. Each
// tree is on disk, and has the regular file shared/f and the directory
// shared/d, which has a.rs and main.rs; beside it, outside it, is the
// regular file f, which an absolute target names.
func TestHasTestFile(t *testing.T) {
	t.Parallel()
	for _, tt := range []struct {
		pattern string
		files   []string
		links   [][2]string // each link's path, then its target
		want    bool
	}{
		{"[^._]*_test.go", []string{"p/x_test.go"}, nil, true},
		{"[^._]*_test.go", []string{"p/_x_test.go", "p/.x_test.go", "p/x_test.go/a", "p/a/x_test.go", "p/x.go"}, nil, false},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "../shared/f"}}, true},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "y"}, {"p/y", "../shared/f"}}, true},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "../d/a.rs"}, {"d", "shared/d"}}, true},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "../shared/d"}}, false},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "../shared/missing"}}, false},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "../shared/f/"}}, false},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "../../f"}}, false},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "/f"}}, false},
		{"[^._]*_test.go", nil, [][2]string{{"p/x_test.go", "y"}, {"p/y", "x_test.go"}}, false},
		{"tests/[^.]*.rs", []string{"p/tests/a.rs"}, nil, true},
		{"tests/[^.]*.rs", []string{"p/tests/.a.rs", "p/tests/a.rs/x", "p/tests/b/a.rs", "p/a.rs"}, nil, false},
		{"tests/[^.]*.rs", nil, [][2]string{{"p/tests/a.rs", "../../shared/f"}}, true},
		{"tests/[^.]*.rs", nil, [][2]string{{"p/tests", "../shared/d"}}, false},
		{"tests/[^.]*/main.rs", []string{"p/tests/a/main.rs"}, nil, true},
		{"tests/[^.]*/main.rs", []string{"p/tests/.a/main.rs", "p/tests/a/b/main.rs"}, nil, false},
		{"tests/[^.]*/main.rs", nil, [][2]string{{"p/tests/a", "../../shared/d"}}, false},
		{"*", []string{"p/a/b"}, nil, false},
		{"*/*", []string{"p/a/b"}, nil, true},
		{"src/t.rs", []string{"p/src/t.rs"}, nil, true},
		{`a\*.rs`, []string{"p/a*.rs"}, nil, true},
		{`a\*.rs`, []string{"p/ab.rs"}, nil, false},
		{"test_*.py", []string{"p/test_x.py"}, nil, true},
	} {
		dir := t.TempDir()
		tree := filepath.Join(dir, "tree")
		write := func(name string) {
			p := filepath.Join(dir, filepath.FromSlash(name))
			if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(p, nil, 0o644); err != nil {
				t.Fatal(err)
			}
		}
		for _, f := range []string{"f", "tree/shared/f", "tree/shared/d/a.rs", "tree/shared/d/main.rs"} {
			write(f)
		}
		for _, f := range tt.files {
			write("tree/" + f)
		}
		for _, l := range tt.links {
			link, target := filepath.Join(tree, filepath.FromSlash(l[0])), filepath.FromSlash(l[1])
			if path.IsAbs(l[1]) {
				target = filepath.Join(dir, target)
			}
			if err := os.MkdirAll(filepath.Dir(link), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.Symlink(target, link); err != nil {
				t.Skipf("no symbolic links here: %v", err)
			}
		}
		got, err := hasTestFile(os.DirFS(tree), "p", []string{tt.pattern})
		if err != nil || got != tt.want {
			t.Errorf("%s over %q and the links %q: got %t, %v; want %t", tt.pattern, tt.files, tt.links, got, err, tt.want)
		}
	}
	// One pattern that matches is enough.
	file := &fstest.MapFile{}
	fsys := fstest.MapFS{"p/tests/a/main.rs": file, "f": file}
	if got, err := hasTestFile(fsys, "p", []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}); err != nil || !got {
		t.Errorf("Rust's patterns over tests/a/main.rs: got %t, %v; want true", got, err)
	}
	// A harness's directory that is gone, or is a file, has no test file.
	for _, dir := range []string{"gone", "f"} {
		if got, err := hasTestFile(fsys, dir, []string{"*"}); err != nil || got {
			t.Errorf("the pattern * in %s: got %t, %v; want false", dir, got, err)
		}
	}
	// A directory the tree can't read is the error.
	if _, err := hasTestFile(&failing{FS: fsys, name: "p/tests", from: 1}, "p", []string{"tests/[^.]*.rs"}); err == nil || err.Error() != "open p/tests: permission denied" {
		t.Errorf("a directory the tree can't read: got %v", err)
	}
	// So is a link the tree can't read.
	linked := fstest.MapFS{"p/x_test.go": &fstest.MapFile{Mode: fs.ModeSymlink, Data: []byte("../shared/f")}, "shared/f": file}
	if _, err := hasTestFile(&failing{FS: linked, name: "p/x_test.go", from: 1}, "p", []string{"[^._]*_test.go"}); err == nil || err.Error() != "open p/x_test.go: permission denied" {
		t.Errorf("a link the tree can't read: got %v", err)
	}
}

// failing is a tree whose Open of name fails from its from'th open on,
// with fs.ErrPermission.
type failing struct {
	fs.FS
	name  string
	from  int
	opens int
}

func (f *failing) Open(name string) (fs.File, error) {
	if name == f.name {
		if f.opens++; f.opens >= f.from {
			return nil, &fs.PathError{Op: "open", Path: name, Err: fs.ErrPermission}
		}
	}
	return f.FS.Open(name)
}

// TestVariantFlaws: a perturbation's variant states what the perturbation
// gives, then what it keeps that the base states, in the base's order; a
// base that states a flaw the perturbation neither gives nor keeps is
// declined, and its variant states nothing.
func TestVariantFlaws(t *testing.T) {
	for _, c := range []struct {
		name                   string
		gives, keeps, base     []string
		wantFlaws, wantNeither []string
	}{
		{name: "gives", gives: []string{"circular"}, wantFlaws: []string{"circular"}},
		{name: "keeps in the base's order", gives: []string{"x"}, keeps: []string{"b", "a", "c"}, base: []string{"a", "b"}, wantFlaws: []string{"x", "a", "b"}},
		{name: "a given flaw the base states", gives: []string{"a"}, keeps: []string{"b"}, base: []string{"b", "a"}, wantFlaws: []string{"a", "b"}},
		{name: "declines", gives: []string{"circular"}, keeps: []string{"a"}, base: []string{"a", "dangling", "z"}, wantNeither: []string{"dangling", "z"}},
	} {
		flaws, neither := VariantFlaws(c.gives, c.keeps, c.base)
		if !slices.Equal(flaws, c.wantFlaws) || !slices.Equal(neither, c.wantNeither) {
			t.Errorf("%s: VariantFlaws = %q, %q, want %q, %q", c.name, flaws, neither, c.wantFlaws, c.wantNeither)
		}
	}
}

// TestOneMatch: the one pattern that matches a path is the one that
// decides it; with none, or more than one, none does. A pattern that
// isn't one in the syntax of path.Match matches nothing.
func TestOneMatch(t *testing.T) {
	t.Parallel()
	for _, tc := range []struct {
		patterns []string
		path     string
		want     int
	}{
		{nil, "values.txt", -1},
		{[]string{"values.txt"}, "values.txt", 0},
		{[]string{"error.txt", "values.txt"}, "values.txt", 1},
		{[]string{"error.txt"}, "values.txt", -1},
		{[]string{"values.txt", "*.txt"}, "values.txt", -1},
		{[]string{"*.txt"}, "tables/a.txt", -1},
		{[]string{"tables/*.csv", "*.txt"}, "tables/a.csv", 0},
		{[]string{"[", "values.txt"}, "values.txt", 1},
	} {
		if got := OneMatch(tc.patterns, tc.path); got != tc.want {
			t.Errorf("OneMatch(%q, %q) = %d, want %d", tc.patterns, tc.path, got, tc.want)
		}
	}
}
