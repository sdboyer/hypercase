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

	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gitfs"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registrytest"
	"github.com/sdboyer/hypercase/internal/root"
)

// olderData is a registry of an older format, of which Peek reads only
// the format.
const olderData = `{"format": 1, "updateVar": "X", "corpusRoot": "step05", "rootPackage": true,
	"suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet",
		"outputs": [{"pattern": "stdout.txt", "description": "What it prints."}], "rejects": []}]}`

// TestParse: a registry of this hypercase's format reads back as what was
// marshaled; one of another format, older or newer, is a FormatError that
// names it; and what is no registry is refused as none. Marshal sorts a
// test's paths by corpus, and keeps each path's converters in their order,
// the nearest to the test first, writing none as [], sorts the corpus
// checks by name, keeps a cross-check's tests, by name or by pattern, in
// their order and sorts its files, and records whether each suite has a
// probe. A registry the update couldn't have written is refused: one
// that records no harness, or test file patterns the update couldn't have
// written, one whose paths it couldn't have planned, that records an
// Inputs registration refuses, that lists a corpus check twice, that
// names a corpus's directory registration refuses, or that doesn't say
// whether a suite has a probe.
func TestParse(t *testing.T) {
	now := parseNow()
	got, err := Parse(now.Marshal())
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got.Marshal(), now.Marshal()) {
		t.Errorf("format %d read back as\n%s\nwant\n%s", Format, got.Marshal(), now.Marshal())
	}
	// Marshal sorts the perturbations by name, and their flaws.
	if trs := got.Types[0].Perturbations; trs[0].Name != "looped" || !slices.Equal(trs[1].Keeps, []string{"circular", "dangling"}) || trs[0].Keeps == nil {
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
	wantPaths := []Path{{Corpus: "csv", Converters: []string{"resolve", "parse", "import"}}, {Corpus: "sheet", Converters: []string{"resolve", "parse"}}}
	if ps := got.Suites[1].Paths; !reflect.DeepEqual(ps, wantPaths) {
		t.Errorf("evaluate's paths are written as %+v, want %+v", ps, wantPaths)
	}
	if ps := got.Converters[1].Paths; len(ps) != 1 || ps[0].Converters == nil || !bytes.Contains(now.Marshal(), []byte(`"corpus": "sheet",
          "converters": []`)) {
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
	// A registry without "harness" is refused, as one whose harness is
	// null is.
	var noHarness map[string]any
	if err := json.Unmarshal(now.Marshal(), &noHarness); err != nil {
		t.Fatal(err)
	}
	for _, null := range []bool{false, true} {
		delete(noHarness, "harness")
		if null {
			noHarness["harness"] = nil
		}
		if data, err := json.Marshal(noHarness); err != nil {
			t.Fatal(err)
		} else if _, err := Parse(data); err == nil || err.Error() != "it is not a registry: it records no harness, where a registry records its harness's directory, from the corpus root" {
			t.Errorf("a registry without a harness, null %t: got %v", null, err)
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
		`[]`,
	} {
		if _, err := Parse([]byte(bad)); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry") {
			t.Errorf("%s: got %v, want it refused as no registry", bad, err)
		}
	}
	// A registry of today's format that has a key the format doesn't
	// is no registry: its path gives its language and its corpus root, so
	// one that records either, as older formats did, is refused.
	for _, key := range []string{"lang", "corpusRoot", "a field this hypercase doesn't know"} {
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
	// A registry that gives no format version is no registry, and no
	// FormatError, whatever else it records.
	for _, bad := range []string{`{"format": 0, "harness": "."}`, `{"format": -1, "harness": "."}`, `{"harness": "."}`} {
		if _, err := Parse([]byte(bad)); err == nil || err.Error() != "it is not a registry: it holds no format version" {
			t.Errorf("%s: got %v, want it refused as no registry, for no format version", bad, err)
		}
	}
}

// parseNow is a registry of today's format that the update could have
// written, of the module's root package, with a test of each kind, and
// paths and output declarations of each kind Parse checks.
func parseNow() Registry {
	return Registry{
		Harness: root.RootHarness(), TestFiles: []string{"[^._]*_test.go"},
		UpdateVar: "X", Positions: true,
		IssueLinks: []IssueLink{{Pattern: `sheets#(\d+)`, URL: "https://example.com/$1"}},
		Types: []Type{{Dir: "sheet", Description: "A sheet.", Type: TypeName{"m.Sheet", "example.com/m.Sheet"}, Perturbations: []Perturbation{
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
			Paths: []Path{{Corpus: "sheet", Converters: []string{"resolve", "parse"}}, {Corpus: "csv", Converters: []string{"resolve", "parse", "import"}}}, Probe: new(false),
			Outputs: []Output{
				{Pattern: "values.txt", Description: "The values.", Inputs: InputsNone},
				{Pattern: "e*", Description: "Its e files.", Inputs: InputsAll},
			},
		}},
		Converters: []Converter{
			{Name: "parse", Input: TypeName{"m.Sheet", "example.com/m.Sheet"}, Product: TypeName{"*m.Parsed", "*example.com/m.Parsed"}, Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet"}},
				Outputs: []Output{{Pattern: "error.txt", Description: "Why it fails.", Inputs: InputsAll}}},
			{Name: "resolve", Input: TypeName{"*m.Parsed", "*example.com/m.Parsed"}, Product: TypeName{"*m.Graph", "*example.com/m.Graph"}, Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Converters: []string{"parse"}}}},
			// A product file's pattern may match error.txt: no product file
			// is a case's error.txt.
			{Name: "import", Input: TypeName{"m.CSV", "example.com/m.CSV"}, Product: TypeName{"m.Sheet", "example.com/m.Sheet"}, Corpora: []string{"csv"}, Paths: []Path{{Corpus: "csv"}}, File: true,
				ProductFiles: []Output{{Pattern: "*", Description: "A file.", Inputs: InputsFunc}}},
		},
		Properties: []Property{{Name: "circular", Description: "A cycle."}},
		Checks: []Check{{Name: "failed", Description: "Lists the failed cases."}, {Name: "codes", Description: "Lists the codes."}, {Name: "circular", Description: "Cycles stop evaluate.", Hypothesis: &Hypothesis{
			Property: "circular",
			Predicate: &Predicate{Description: "Finds a cycle.", Consumes: TypeName{"*m.Parsed", "*example.com/m.Parsed"}, Corpora: []string{"sheet", "csv"},
				Paths: []Path{{Corpus: "sheet", Converters: []string{"parse"}}, {Corpus: "csv", Converters: []string{"parse", "import"}}}},
			Predictions: []Prediction{{Test: "resolve", P: "passed; codes S201", AntiP: "passed"}, {Test: "evaluate", P: "stopped resolve"}},
		}}, {Name: "same", Description: "evaluate and calc give the same files.", CrossCheck: &CrossCheck{Tests: []string{"evaluate", "calc"}, Files: []string{"values.txt", "error.txt"}}}},
	}
}

// harnessAt is the harness directory dir, which root.ParseHarness
// accepts.
func harnessAt(dir string) root.Harness {
	h, err := root.ParseHarness(dir)
	if err != nil {
		panic(err)
	}
	return h
}

// byHand are edits of parseNow's registry, read back by Parse, that the
// update couldn't have written, each with what Parse's error says. Each is
// written by hand, as Marshal, which sorts, doesn't write it.
var byHand = []struct {
	edit func(r *Registry)
	want string
}{
	{func(r *Registry) { r.Types[0].Dir = "Sheet" }, `the corpus type m.Sheet (example.com/m.Sheet) declares the directory "Sheet", where a corpus's directory has a name that follows the naming rule, lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than checks, the directory of corpus checks' findings, and hypercase, that of the corpus root's registries`},
	{func(r *Registry) { r.Types[0].Dir = "checks" }, `the corpus type m.Sheet (example.com/m.Sheet) declares the directory "checks", where a corpus's directory has a name that follows the naming rule,`},
	{func(r *Registry) { r.Types[0].Dir = "hypercase" }, `the corpus type m.Sheet (example.com/m.Sheet) declares the directory "hypercase", where a corpus's directory has a name that follows the naming rule,`},
	{func(r *Registry) { r.Converters[1].Product.Path = "" }, `the registry records the product of the converter parse with the spelling "*m.Parsed" and the path "", where a registry records each type by its spelling and its path`},
	{func(r *Registry) { r.Converters[0].Input.Spelling = RawInput }, "the registry records the input of the converter import as raw, where only a suite consumes the raw input view"},
	{func(r *Registry) {
		r.Suites[0].Corpora[0], r.Suites[0].Paths[0].Corpus = "sheet/x", "sheet/x"
	}, `the suite calc runs over the corpus "sheet/x", where a corpus's directory has a name that follows the naming rule,`},
	{func(r *Registry) {
		r.Converters[0].Corpora[0], r.Converters[0].Paths[0].Corpus = "checks", "checks"
	}, `the converter import runs over the corpus "checks", where`},
	{func(r *Registry) {
		p := r.Checks[0].Hypothesis.Predicate
		p.Corpora[0], p.Paths[0].Corpus = "", ""
	}, `the predicate of the hypothesis circular runs over the corpus "", where`},
	{func(r *Registry) { r.Suites[1].Paths = r.Suites[1].Paths[1:] }, "the suite evaluate runs over testdata/csv/ and testdata/sheet/, and has paths from testdata/sheet/, where a registry gives each test one path from each corpus it runs over, in the same order"},
	{func(r *Registry) { slices.Reverse(r.Suites[1].Paths) }, "the suite evaluate runs over testdata/csv/ and testdata/sheet/, and has paths from testdata/sheet/ and testdata/csv/,"},
	{func(r *Registry) { r.Suites[1].Paths = append(r.Suites[1].Paths, r.Suites[1].Paths[1]) }, "has paths from testdata/csv/, testdata/sheet/ and testdata/sheet/,"},
	{func(r *Registry) { r.Suites[0].Paths = nil }, "the suite calc runs over testdata/sheet/, and has paths from none,"},
	{func(r *Registry) { r.Converters[2].Paths = nil }, "the converter resolve runs over testdata/sheet/, and has paths from none,"},
	{func(r *Registry) { r.Suites[1].Paths[0].Converters[2] = "nosuch" }, "the suite evaluate's path from testdata/csv/ names nosuch, and the registry lists no converter of that name, where every converter on a test's path is one its package registers"},
	{func(r *Registry) { r.Converters[2].Paths[0].Converters = []string{"resolve"} }, "the converter resolve's path from testdata/sheet/ names the converter itself, where a test's path names the converters before it"},
	{func(r *Registry) {
		r.Converters[2].Corpora = []string{"sheet", "sheet"}
		r.Converters[2].Paths = append(r.Converters[2].Paths, r.Converters[2].Paths[0])
	}, "the converter resolve runs over testdata/sheet/ twice, where a registry lists each corpus a test runs over once"},
	{func(r *Registry) { r.Suites[0].Paths[0].Converters = []string{"parse"} }, "the suite calc consumes the raw input view, and its path from testdata/sheet/ names parse, where a suite over the raw input view passes through no converter"},
	{func(r *Registry) { r.Suites[1].Paths[1].Converters = []string{"resolve", "parse", "parse"} }, "the suite evaluate's path from testdata/sheet/ names parse twice, where a test's path names each converter before it once"},
	{func(r *Registry) { r.Converters = append(r.Converters, r.Converters[2]) }, "the registry lists the converter resolve twice, where each suite and converter a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites = append(r.Suites, r.Suites[0]) }, "the registry lists the suite calc twice, where each suite and converter a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites[0].Name = "parse" }, "the registry lists a suite and a converter named parse, where each suite and converter a package registers, owned or used, has a name of its own"},
	{func(r *Registry) { r.Suites[0].Outputs[1].Inputs = "" }, `the suite calc declares the output stdout.txt with inputs "", where a registry records "func", "positions", "all" or "none"`},
	{func(r *Registry) { r.Converters[0].ProductFiles[0].Inputs = "lines" }, `the converter import declares the product file * with inputs "lines", where a registry records "func", "positions", "all" or "none"`},
	{func(r *Registry) { r.Suites[1].Outputs[1].Inputs = InputsPositions }, `the suite evaluate declares the output values.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions`},
	{func(r *Registry) {
		r.Converters[0].ProductFiles[0] = Output{Pattern: "error.txt", Inputs: InputsPositions}
	}, `the converter import declares the product file error.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions`},
	{func(r *Registry) { r.Suites[1].Outputs[0].Inputs = InputsFunc }, `the suite evaluate declares the output e* with inputs "func", and the pattern matches error.txt, where error.txt's ranges come from Positions or the whole input view, never from a function`},
	{func(r *Registry) { r.Converters[1].Outputs[0].Inputs = InputsFunc }, `the converter parse declares the output error.txt with inputs "func", and the pattern matches error.txt,`},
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
	{func(r *Registry) { r.Checks[0].Hypothesis.Predicate.Paths[1].Converters = []string{"nosuch"} }, "the predicate of the hypothesis circular's path from testdata/sheet/ names nosuch, and the registry lists no converter of that name, where every converter on a predicate's path is one its package registers"},
	{func(r *Registry) { r.Checks[0].Hypothesis.Predicate.Paths[1].Converters = []string{"parse", "parse"} }, "the predicate of the hypothesis circular's path from testdata/sheet/ names parse twice, where a predicate's path names each converter before it once"},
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

// keysFile is the file that holds the key paths of today's format.
var keysFile = filepath.Join("testdata", fmt.Sprintf("keys-%d.txt", Format))

// keysVar writes today's format's keys, as it writes the module's other
// goldens.
const keysVar = "HYPERCASE_UPDATE_GOLDEN"

// keysSum is the SHA-256 sum of keysFile. Today's keys change only with
// it, by hand: once a commit of main holds today's format, a change to its
// keys is a new format, which only the person changing them knows, so no
// update rewrites the sum.
const keysSum = "815cfb33473b3100a942c8a0254f481a498e86717537854795c742f48827c124"

// TestFormatKeys: testdata/keys-<N>.txt holds the key paths of a registry
// of today's format, N, as encoding/json writes them, recorded by its sum
// in keysSum, so a change to a registry's keys is a new format, and a
// registry that holds every key reads. HYPERCASE_UPDATE_GOLDEN=1 writes
// the keys.
func TestFormatKeys(t *testing.T) {
	now := []byte(strings.Join(registrytest.KeyPaths(t, reflect.TypeFor[Registry]()), "\n") + "\n")
	if os.Getenv(keysVar) == "1" {
		if err := os.WriteFile(keysFile, now, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	data, err := os.ReadFile(keysFile)
	if err != nil {
		t.Fatalf("%v\nRun %s=1 go test ./... to write format %d's keys.", err, keysVar, Format)
	}
	if !bytes.Equal(data, now) {
		t.Errorf("a registry's keys are not those of format %d (-%s +today):\n%s\nA change to them is a new format, unless no commit of main holds format %d: bump Format if one does, and run %s=1 go test ./... to write the keys.", Format, keysFile, diff.Lines(data, now), Format, keysVar)
	}
	if sum := fmt.Sprintf("%x", sha256.Sum256(data)); sum != keysSum {
		t.Errorf("%s changed: keysSum is %s, the sum of today's format's keys, where the file's is %s.\nIf a commit of main holds format %d, the change is a new format: restore the keys, bump Format, and run %s=1 go test ./... to write the new format's keys. If none does, make keysSum %q.", keysFile, keysSum, sum, Format, keysVar, sum)
	}

	// A registry that holds every key, and that the update could have
	// written, so that Parse's checks of what it holds pass: its converter
	// is named apart from its suite, the suite's path and the hypothesis's
	// predicate's pass through the converter, each output declaration
	// records one of the statements of Inputs, and the cross-check is a
	// check of its own, of two tests, since no check is both a hypothesis
	// and a cross-check.
	g := registrytest.Populated(t, reflect.TypeFor[Registry]()).Interface().(Registry)
	g.Converters[0].Name = "y"
	g.Converters[0].Paths[0].Converters = []string{}
	g.Suites[0].Paths[0].Converters = []string{"y"}
	g.Checks[0].Hypothesis.Predicate.Paths[0].Converters = []string{"y"}
	for _, o := range []*Output{&g.Suites[0].Outputs[0], &g.Converters[0].Outputs[0], &g.Converters[0].ProductFiles[0]} {
		o.Inputs = InputsAll
	}
	g.Checks[0].CrossCheck = nil
	g.Checks = append(g.Checks, Check{Name: "z", Description: "x", CrossCheck: &CrossCheck{Tests: []string{"x", "y"}, Files: []string{"x"}}})
	if _, err := Parse(g.Marshal()); err != nil {
		t.Errorf("a registry that holds every key of format %d: %v", Format, err)
	}
}

// TestPeek: a registry's head, its harness and the patterns of its test
// files, is read once its format is today's, a harness outside the corpus
// root included. One that gives no format version is no registry, and one
// of another format, older or newer, is a FormatError that names it,
// whatever else it records, since its format may record its head
// otherwise. Of today's format, one that records no harness, a harness
// that isn't a clean slash path from the corpus root or that has a ~, or
// test file patterns the update couldn't have written, is refused as no
// registry, by Peek and Parse alike.
func TestPeek(t *testing.T) {
	rust := parseNow()
	rust.Harness, rust.TestFiles = harnessAt("../a/b"), []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}
	if h, err := Peek(rust.Marshal()); err != nil || h.Harness != harnessAt("../a/b") || !slices.Equal(h.TestFiles, rust.TestFiles) {
		t.Errorf("Peek of a registry of ../a/b = %+v, %v; want the harness ../a/b and the test file patterns %q", h, err, rust.TestFiles)
	}

	for _, tt := range []struct {
		data   string
		format int
	}{
		{olderData, 1},
		{fmt.Sprintf(`{"format": %d, "lang": "go", "harness": "a", "corpusRoot": "."}`, Format-1), Format - 1},
		{fmt.Sprintf(`{"format": %d}`, Format+1), Format + 1},
		{fmt.Sprintf(`{"format": %d, "harness": 7, "testFiles": "x"}`, Format+1), Format + 1},
		{fmt.Sprintf(`{"format": %d, "harness": "./a", "a field of a later hypercase": {}}`, Format+1), Format + 1},
	} {
		var fe *FormatError
		if _, err := Peek([]byte(tt.data)); !errors.As(err, &fe) || fe.Format != tt.format {
			t.Errorf("Peek(%.50s…): got %v, want a FormatError of format %d", tt.data, err, tt.format)
		}
	}
	for _, bad := range []string{`{"format": 0, "harness": "."}`, `{"format": -1}`, `{"harness": "."}`} {
		if _, err := Peek([]byte(bad)); err == nil || err.Error() != "it is not a registry: it holds no format version" {
			t.Errorf("Peek(%s): got %v, want it refused as no registry, for no format version", bad, err)
		}
	}
	for _, bad := range []string{`not json`, `[]`, `{"format": "18"}`} {
		if _, err := Peek([]byte(bad)); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry: ") {
			t.Errorf("Peek(%s): got %v, want it refused as no registry", bad, err)
		}
	}

	// Each edit is of parseNow's registry, which Parse reads: it sets a
	// key of the head to a JSON value, or removes it where the value is
	// "".
	const pattern = "where each is a slash path relative to the harness's directory, other than ., each of whose elements is a pattern in the syntax of path.Match"
	for _, tt := range []struct {
		key, value, want string
	}{
		{"harness", "", "it is not a registry: it records no harness, where a registry records its harness's directory, from the corpus root"},
		{"harness", `null`, "it is not a registry: it records no harness, where a registry records its harness's directory, from the corpus root"},
		{"harness", `""`, `it is not a registry: the harness "" is no clean slash path from the corpus root, such as cmd/sheet or ../go`},
		{"harness", `"./a"`, `it is not a registry: the harness "./a" is no clean slash path from the corpus root, such as cmd/sheet or ../go`},
		{"harness", `"a/"`, `it is not a registry: the harness "a/" is no clean slash path from the corpus root, such as cmd/sheet or ../go`},
		{"harness", `"/a"`, `it is not a registry: the harness "/a" is no clean slash path from the corpus root, such as cmd/sheet or ../go`},
		{"harness", `"a/../b"`, `it is not a registry: the harness "a/../b" is no clean slash path from the corpus root, such as cmd/sheet or ../go`},
		{"harness", `"a~b"`, `it is not a registry: the harness "a~b" has a ~, which the name of a registry's file writes for each /`},
		{"testFiles", "", "it is not a registry: the registry records no test file patterns, where a registry records the patterns of its harness's test files"},
		{"testFiles", `null`, "it is not a registry: the registry records no test file patterns, where a registry records the patterns of its harness's test files"},
		{"testFiles", `[]`, "it is not a registry: the registry records no test file patterns, where a registry records the patterns of its harness's test files"},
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
// settles how both read them. Go reads "format": null as no format
// version, a key that differs from a field's name only in case,
// "Harness", as that field, and the last of two keys of one field.
func TestPeekHandEdited(t *testing.T) {
	const files = `"testFiles": ["[^._]*_test.go"]`
	head := func(harness string) Head {
		return Head{Harness: harnessAt(harness), TestFiles: []string{root.TestFiles}}
	}
	for _, tt := range []struct {
		name, data string
		want       Head
		err        string
	}{
		{"a null format", fmt.Sprintf(`{"format": null, "harness": "p", %s}`, files), Head{}, "it is not a registry: it holds no format version"},
		{"a key in another case", fmt.Sprintf(`{"format": %d, "Harness": "p", %s}`, Format, files), head("p"), ""},
		{"a key twice", fmt.Sprintf(`{"format": %d, "harness": "p", "harness": "q", %s}`, Format, files), head("q"), ""},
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
// raw input, in the suites' order, then each corpus type's Dir, with its
// type. A suite over a corpus type declares nothing.
func TestDeclarations(t *testing.T) {
	r := Registry{
		Types: []Type{{Dir: "sheet"}, {Dir: "grid"}},
		Suites: []Suite{
			{Name: "count", Consumes: rawGo, Corpora: []string{"csv"}},
			{Name: "evaluate", Consumes: TypeName{"m.Sheet", "example.com/m.Sheet"}, Corpora: []string{"sheet", "book"}},
			{Name: "tally", Consumes: rawGo, Corpora: []string{"loose"}},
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

// at is parseNow's registry, as the harness h writes it, with the test
// file patterns given.
func at(h string, testFiles ...string) *fstest.MapFile {
	r := parseNow()
	r.Harness, r.TestFiles = harnessAt(h), testFiles
	return &fstest.MapFile{Data: r.Marshal()}
}

// goTests and rustTests are the test file patterns of Go's harnesses and
// of Rust's, as each language's update writes them.
const goTests = "[^._]*_test.go"

var rustTests = []string{"tests/[^.]*.rs", "tests/[^.]*/main.rs"}

// TestReadSet: a corpus root's set is the registries in its
// testdata/hypercase/, read whole, in their harnesses' order, and by
// language for one harness: every language's, in a directory named by
// the language, a language neither port writes among them, each in a file
// named by its harness, one of whose test file patterns matches a test
// file in the harness's directory, a harness above the corpus root too.
// ReadSet walks no tree: a registry elsewhere, in a nested corpus root or
// where an older format kept it, isn't read. A temp file a write left is
// passed over where writes may be in flight, as in an update, and refused
// as a write cut short, whatever harness it was of, where none may be. A
// corpus root with no testdata/hypercase/ has no registry.
func TestReadSet(t *testing.T) {
	test := &fstest.MapFile{Data: []byte("package x\n")}
	fsys := fstest.MapFS{
		"c/x_test.go":                              test,
		"c/testdata/hypercase/go/..json":           at(".", goTests),
		"c/a/x_test.go":                            test,
		"c/testdata/hypercase/go/a.json":           at("a", goTests),
		"c/a/b/x_test.go":                          test,
		"c/testdata/hypercase/go/a~b.json":         at("a/b", goTests),
		"c/a/tests/t/main.rs":                      test,
		"c/testdata/hypercase/rust/a.json":         at("a", rustTests...),
		"c/py/test_x.py":                           test,
		"c/testdata/hypercase/py/py.json":          at("py", "test_*.py"),
		"go/x_test.go":                             test,
		"c/testdata/hypercase/go/..~go.json":       at("../go", goTests),
		"c/testdata/hypercase/go/.hypercase-tmp-1": {Data: []byte("{")},
		"c/n/testdata/hypercase/go/..json":         {Data: []byte("not json\n")},
		"c/testdata/hypercase.json":                {Data: []byte("not json\n")},
		"c/a/testdata/hypercase.json":              {Data: []byte("not json\n")},
	}
	s, err := ReadSet(fsys, "c", true)
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, g := range s.Regs {
		got = append(got, g.Lang+" "+g.Package.Dir()+" "+g.Path())
		if g.Registry.Harness != g.Package {
			t.Errorf("the registry at %s records the harness %s", g.Path(), g.Registry.Harness)
		}
	}
	want := []string{
		"go . testdata/hypercase/go/..json",
		"go ../go testdata/hypercase/go/..~go.json",
		"go a testdata/hypercase/go/a.json",
		"rust a testdata/hypercase/rust/a.json",
		"go a/b testdata/hypercase/go/a~b.json",
		"py py testdata/hypercase/py/py.json",
	}
	if !slices.Equal(got, want) {
		t.Errorf("the set of c is\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
	const temp = "testdata/hypercase/go/.hypercase-tmp-1: it is a temp file left by a write that was cut short"
	var temps SetErrors
	if s, err := ReadSet(fsys, "c", false); s != nil || !errors.As(err, &temps) || err.Error() != temp || !temps[0].Unowned || !errors.As(temps[0], new(*TempError)) {
		t.Errorf("ReadSet with no write in flight gave the set %v and the error %v; want the temp file refused alone, as no registry's file:\n%s", s, err, temp)
	}
	if s, err := ReadSet(fsys, "c/a", false); err != nil || len(s.Regs) != 0 {
		t.Errorf("ReadSet of a corpus root with no testdata/hypercase/ = %+v, %v; want no registry", s, err)
	}

	edited, err := Parse(parseNow().Marshal())
	if err != nil {
		t.Fatal(err)
	}
	byHand[0].edit(edited)
	edited.Harness = harnessAt("e")
	parseRefuses, err := json.Marshal(edited)
	if err != nil {
		t.Fatal(err)
	}
	s, err = ReadSet(fstest.MapFS{
		"x_test.go":                       test,
		"testdata/hypercase/go/..json":    at(".", goTests),
		"testdata/hypercase/notes.txt":    test,
		"testdata/hypercase/Go/..json":    at(".", goTests),
		"testdata/hypercase/go/x.txt":     test,
		"testdata/hypercase/go/a~~b.json": at(".", goTests),
		"testdata/hypercase/go/d.json/x":  test,
		"testdata/hypercase/go/l.json":    {Mode: fs.ModeSymlink, Data: []byte("..json")},
		"testdata/hypercase/go/n.json":    {Data: []byte("not json\n")},
		"testdata/hypercase/go/f.json":    {Data: []byte(`{"format": 1, "corpusRoot": "."}`)},
		"testdata/hypercase/go/m.json":    at("a", goTests),
		"testdata/hypercase/go/s.json":    at("s", goTests),
		"t":                               test,
		"testdata/hypercase/go/t.json":    at("t", goTests),
		// Rust's test file is a directory, which matches no pattern.
		"r/tests/a.rs/x":                     test,
		"testdata/hypercase/rust/r.json":     at("r", rustTests...),
		"e/x_test.go":                        test,
		"testdata/hypercase/go/e.json":       {Data: parseRefuses},
		"testdata/hypercase/go/..~..~x.json": at("../../x", goTests),
	}, ".", false)
	var errs SetErrors
	if s != nil || !errors.As(err, &errs) {
		t.Fatalf("ReadSet of a corpus root with registries it can't take gave the set %v and the error %v", s, err)
	}
	var fe *FormatError
	is := func(want string) func(error) bool {
		return func(err error) bool { return err.Error() == want }
	}
	notFile := is("it is no registry's file: a registry is a regular file, named by its harness's path from the corpus root, each / written ~, then .json")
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
		{"testdata/hypercase/go/..~..~x.json", is("its harness's directory, ../../x, is outside the tree it is read from"), true},
		{"testdata/hypercase/go/a~~b.json", notFile, true},
		{"testdata/hypercase/go/d.json", notFile, true},
		{"testdata/hypercase/go/e.json", func(err error) bool { return strings.Contains(err.Error(), byHand[0].want) }, false},
		{"testdata/hypercase/go/f.json", func(err error) bool { return errors.As(err, &fe) && fe.Format == 1 }, false},
		{"testdata/hypercase/go/l.json", notFile, true},
		{"testdata/hypercase/go/m.json", is("it records the harness a, whose registry is testdata/hypercase/go/a.json, so its file's name isn't its harness's path"), true},
		{"testdata/hypercase/go/n.json", func(err error) bool { return strings.HasPrefix(err.Error(), "it is not a registry: ") }, true},
		{"testdata/hypercase/go/s.json", stale(goTests), false},
		{"testdata/hypercase/go/t.json", stale(goTests), false},
		{"testdata/hypercase/go/x.txt", notFile, true},
		{"testdata/hypercase/notes.txt", is("it is no registry's file: testdata/hypercase has a directory for each language, of its registries"), true},
		{"testdata/hypercase/rust/r.json", stale(rustTests...), false},
	}
	if len(errs) != len(wantErrs) {
		t.Fatalf("ReadSet refused %d files, want %d:\n%v", len(errs), len(wantErrs), errs)
	}
	for i, tt := range wantErrs {
		if e := errs[i]; e.Path != tt.path || !tt.is(e.Err) || e.Unowned != tt.unowned {
			t.Errorf("refusal %d is of %s, for %v, with Unowned %t; want one of %s, with Unowned %t", i, e.Path, e.Err, e.Unowned, tt.path, tt.unowned)
		}
	}
	const wantStale = "testdata/hypercase/rust/r.json: its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its harness's directory, so no test compares it with what the harness registers"
	if got := errs[13].Error(); got != wantStale {
		t.Errorf("the stale registry's refusal reads\n%s\nwant\n%s", got, wantStale)
	}

	// A file, or a directory, the tree can't read fails ReadSet at once, as
	// no registry it refuses: the tree's reading is what is wrong.
	good := fstest.MapFS{
		"x_test.go":                    test,
		"testdata/hypercase/go/..json": at(".", goTests),
		"a/x_test.go":                  test,
		"testdata/hypercase/go/a.json": at("a", goTests),
	}
	for _, tt := range []struct {
		name, want string
	}{
		{"testdata/hypercase", "reading testdata/hypercase: permission denied"},
		{"testdata/hypercase/go", "reading testdata/hypercase/go: permission denied"},
		{"testdata/hypercase/go/a.json", "reading testdata/hypercase/go/a.json: permission denied"},
		{"a", "reading a: permission denied"},
	} {
		s, err := ReadSet(&failing{FS: good, name: tt.name, from: 1}, ".", false)
		if s != nil || err == nil || errors.As(err, &errs) || err.Error() != tt.want {
			t.Errorf("ReadSet of a tree that can't read %s gave the set %v and the error %v, want %q alone", tt.name, s, err, tt.want)
		}
	}
	// What fails is named by its path from the corpus root, whatever tree
	// it is read from: here a harness above the corpus root.
	above := fstest.MapFS{"w/c/testdata/hypercase/go/..~g.json": at("../g", goTests), "w/g/x_test.go": test}
	if s, err := ReadSet(&failing{FS: above, name: "w/g", from: 1}, "w/c", false); s != nil || err == nil || err.Error() != "reading ../g: permission denied" {
		t.Errorf("ReadSet of a tree that can't read the harness ../g gave the set %v and the error %v", s, err)
	}
}

// TestReadSetLinks: ReadSet matches each harness's test files in the
// directory its own path reaches, the corpus root, or the directory above
// it that the harness's path starts at, so a symbolic link to a test file
// resolves alike whatever tree a reader reads the corpus root from, the
// corpus root's own or one above it, that has the harness under it, and
// whatever other harnesses the corpus root has. A link that leaves that
// directory counts for no test file, though another harness's path reaches
// where it leads.
func TestReadSetLinks(t *testing.T) {
	test := &fstest.MapFile{Data: []byte("package x\n")}
	link := func(target string) *fstest.MapFile {
		return &fstest.MapFile{Mode: fs.ModeSymlink, Data: []byte(target)}
	}
	// reads are the trees a reader reads the corpus root w/c from, each by
	// its path in the files and the corpus root's path in it.
	type read struct{ from, dir string }
	all := []read{{".", "w/c"}, {"w", "c"}, {"w/c", "."}}
	above := []read{{".", "w/c"}, {"w", "c"}}
	for _, tt := range []struct {
		name  string
		files fstest.MapFS
		reads []read
		// stale is the one registry ReadSet refuses, as stale, or "" for
		// none.
		stale string
	}{
		{"a link out of the corpus root", fstest.MapFS{
			"w/c/x_test.go":                    link("../shared/x_test.go"),
			"w/c/testdata/hypercase/go/..json": at(".", goTests),
			"w/shared/x_test.go":               test,
		}, all, "testdata/hypercase/go/..json"},
		{"a link out of the corpus root, beside a harness above it", fstest.MapFS{
			"w/c/x_test.go":                       link("../shared/x_test.go"),
			"w/c/testdata/hypercase/go/..json":    at(".", goTests),
			"w/c/testdata/hypercase/go/..~g.json": at("../g", goTests),
			"w/g/x_test.go":                       test,
			"w/shared/x_test.go":                  test,
		}, above, "testdata/hypercase/go/..json"},
		{"a link out of the corpus root, from a harness in it", fstest.MapFS{
			"w/c/a/x_test.go":                  link("../../shared/x_test.go"),
			"w/c/testdata/hypercase/go/a.json": at("a", goTests),
			"w/shared/x_test.go":               test,
		}, all, "testdata/hypercase/go/a.json"},
		{"a link out of the corpus root, from a harness in it, beside a harness above it", fstest.MapFS{
			"w/c/a/x_test.go":                     link("../../shared/x_test.go"),
			"w/c/testdata/hypercase/go/a.json":    at("a", goTests),
			"w/c/testdata/hypercase/go/..~b.json": at("../b", goTests),
			"w/b/x_test.go":                       test,
			"w/shared/x_test.go":                  test,
		}, above, "testdata/hypercase/go/a.json"},
		{"a link of a harness above the corpus root, within the directory its path reaches", fstest.MapFS{
			"w/c/x_test.go":                       test,
			"w/c/testdata/hypercase/go/..json":    at(".", goTests),
			"w/g/x_test.go":                       link("../shared/x_test.go"),
			"w/c/testdata/hypercase/go/..~g.json": at("../g", goTests),
			"w/shared/x_test.go":                  test,
		}, above, ""},
		{"a link within the corpus root", fstest.MapFS{
			"w/c/x_test.go":                    link("shared/x_test.go"),
			"w/c/shared/x_test.go":             test,
			"w/c/testdata/hypercase/go/..json": at(".", goTests),
		}, all, ""},
	} {
		for _, r := range tt.reads {
			fsys, err := fs.Sub(tt.files, r.from)
			if err != nil {
				t.Fatal(err)
			}
			s, err := ReadSet(fsys, r.dir, false)
			var errs SetErrors
			var se *StaleError
			stale := ""
			if errors.As(err, &errs) && len(errs) == 1 && errors.As(errs[0], &se) {
				stale = errs[0].Path
			}
			if stale != tt.stale || tt.stale == "" && err != nil {
				t.Errorf("%s, read from %s: got %+v, %v; want stale %q", tt.name, r.from, s, err, tt.stale)
			}
		}
	}
}

// TestReadSetOutsideRepository: a harness outside the git repository its
// corpus root is in is outside the tree every reader reads the corpus root
// from, the repository's working tree, and on disk, the repository's top,
// as root.RepoOnDisk gives it. So each refuses its registry alike, as one
// it can't tell the owner of, and takes the registry of a harness above
// the corpus root but in the repository.
func TestReadSetOutsideRepository(t *testing.T) {
	t.Parallel()
	dir := t.TempDir()
	for _, f := range []struct{ name, data string }{
		{"r/.git/HEAD", "ref: refs/heads/main\n"},
		{"r/c/x_test.go", "package x\n"},
		{"r/c/testdata/hypercase/go/..json", string(at(".", goTests).Data)},
		{"r/g/x_test.go", "package x\n"},
		{"r/c/testdata/hypercase/go/..~g.json", string(at("../g", goTests).Data)},
		{"o/x_test.go", "package x\n"},
		{"r/c/testdata/hypercase/go/..~..~o.json", string(at("../../o", goTests).Data)},
	} {
		p := filepath.Join(dir, filepath.FromSlash(f.name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(f.data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	top, rel, err := root.RepoOnDisk(filepath.Join(dir, "r", "c"))
	if err != nil {
		t.Fatal(err)
	}
	const want = "testdata/hypercase/go/..~..~o.json: its harness's directory, ../../o, is outside the tree it is read from"
	for _, tree := range []struct {
		name string
		fsys fs.FS
		dir  string
	}{
		{"on disk", os.DirFS(top), rel},
		{"in the working tree", gitfs.WorkTree(filepath.Join(dir, "r")), "c"},
	} {
		s, err := ReadSet(tree.fsys, tree.dir, false)
		var errs SetErrors
		if s != nil || !errors.As(err, &errs) || err.Error() != want || !errs[0].Unowned {
			t.Errorf("ReadSet %s of a corpus root with a harness outside its repository gave the set %v and the error\n%v\nwant the harness's registry refused alone, as one no update writes:\n%s", tree.name, s, err, want)
		}
	}
}

// TestReadSetHarnessLinks: a harness whose path from the corpus root goes
// through a symbolic link, its own directory or one above it, in the
// corpus root or beside it, has its test files under the link on disk,
// and none in a revision's tree, which has no files under a link. So every
// reader refuses its registry alike, on disk, in the working tree and in a
// commit, naming the link, as one no update writes. The registry of the
// harness by its real path, where the same test files are, each takes.
func TestReadSetHarnessLinks(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{
		"c/real/x_test.go":                      "package x\n",
		"c/real/sub/x_test.go":                  "package x\n",
		"c/testdata/hypercase/go/real.json":     string(at("real", goTests).Data),
		"c/testdata/hypercase/go/link.json":     string(at("link", goTests).Data),
		"c/testdata/hypercase/go/link~sub.json": string(at("link/sub", goTests).Data),
		"c/testdata/hypercase/go/..~g.json":     string(at("../g", goTests).Data),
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
	const why = ", and a revision's tree has no files under a link, so only a reader of the files on disk would find the harness's test files"
	const want = "testdata/hypercase/go/..~g.json: its harness's path, ../g, goes through the symbolic link ../g" + why + "\n" +
		"testdata/hypercase/go/link.json: its harness's path, link, goes through the symbolic link link" + why + "\n" +
		"testdata/hypercase/go/link~sub.json: its harness's path, link/sub, goes through the symbolic link link" + why
	for _, tree := range []struct {
		name string
		fsys fs.FS
	}{
		{"on disk", os.DirFS(g.Dir)},
		{"in the working tree", gitfs.WorkTree(g.Dir)},
		{"in a commit", tree},
	} {
		s, err := ReadSet(tree.fsys, "c", false)
		var errs SetErrors
		ok := s == nil && errors.As(err, &errs) && err.Error() == want
		for _, e := range errs {
			ok = ok && e.Unowned && errors.As(e.Err, new(*LinkError))
		}
		if !ok {
			t.Errorf("ReadSet %s of a corpus root with harnesses through symbolic links gave the set %+v and the error\n%v\nwant their registries refused alone, as ones no update writes:\n%s", tree.name, s, err, want)
		}
	}
}

// TestReadSetNestedRepository: a harness whose path from the corpus root
// goes into a git repository nested in the corpus root's, as a submodule
// is, its own directory or one above it, has its test files on disk and in
// the working tree, and none in a commit, which records only the nested
// repository's commit. So every reader refuses its registry alike, on
// disk, in the working tree and in a commit, naming the nested repository,
// as one no update writes. A symbolic link in the nested repository is in
// no commit either, and each reader names the repository, the first of
// the two on the harness's path.
func TestReadSetNestedRepository(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{
		"x_test.go":                           "package x\n",
		"sub/x_test.go":                       "package x\n",
		"sub/pkg/x_test.go":                   "package x\n",
		"testdata/hypercase/go/..json":        string(at(".", goTests).Data),
		"testdata/hypercase/go/sub.json":      string(at("sub", goTests).Data),
		"testdata/hypercase/go/sub~pkg.json":  string(at("sub/pkg", goTests).Data),
		"testdata/hypercase/go/sub~link.json": string(at("sub/link", goTests).Data),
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
	const want = "testdata/hypercase/go/sub.json: its harness's directory, sub" + why + "\n" +
		"testdata/hypercase/go/sub~link.json: its harness's directory, sub/link" + why + "\n" +
		"testdata/hypercase/go/sub~pkg.json: its harness's directory, sub/pkg" + why
	for _, tree := range []struct {
		name string
		fsys fs.FS
	}{
		{"on disk", os.DirFS(g.Dir)},
		{"in the working tree", gitfs.WorkTree(g.Dir)},
		{"in a commit", tree},
	} {
		s, err := ReadSet(tree.fsys, ".", false)
		var errs SetErrors
		ok := s == nil && errors.As(err, &errs) && err.Error() == want
		for _, e := range errs {
			ok = ok && e.Unowned && errors.As(e.Err, new(*OutsideError))
		}
		if !ok {
			t.Errorf("ReadSet %s of a corpus root with harnesses in a nested repository gave the set %+v and the error\n%v\nwant their registries refused alone, as ones no update writes:\n%s", tree.name, s, err, want)
		}
	}
}

// TestReadSetFinderFiles records that a file the system leaves in a
// directory, as Finder leaves .DS_Store, is no registry's file, in the
// corpus root's testdata/hypercase/ and in a language's directory there,
// so ReadSet refuses the set, on disk and in the working tree alike, and
// every reader with it. A registry's file may start with a dot, as the
// corpus root's own, ..json, does, so ReadSet can't pass over a file for
// its dot. How a registry's file is named waits on hypercase#246.
func TestReadSetFinderFiles(t *testing.T) {
	t.Parallel()
	dir := t.TempDir()
	for _, f := range []struct{ name, data string }{
		{"x_test.go", "package x\n"},
		{"testdata/hypercase/go/..json", string(at(".", goTests).Data)},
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
		"testdata/hypercase/go/.DS_Store: it is no registry's file: a registry is a regular file, named by its harness's path from the corpus root, each / written ~, then .json"
	for _, tree := range []struct {
		name string
		fsys fs.FS
	}{
		{"on disk", os.DirFS(dir)},
		{"in the working tree", gitfs.WorkTree(dir)},
	} {
		s, err := ReadSet(tree.fsys, ".", false)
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
