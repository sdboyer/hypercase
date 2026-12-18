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
	"github.com/sdboyer/hypercase/internal/root"
)

// olderData is a registry of an older format, which only Peek reads.
const olderData = `{"format": 1, "updateVar": "X", "corpusRoot": "step05", "rootPackage": true,
	"suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet",
		"outputs": [{"pattern": "stdout.txt", "description": "What it prints."}], "rejects": []}]}`

// TestParse: a registry of this hypercase's format reads back as what was
// marshaled; one of another format, older or newer, is a FormatError that
// names it; and what is no registry is refused as none. Marshal sorts a
// test's paths by corpus, and keeps each path's converters in their order,
// the nearest to the test first, writing none as [], sorts the corpus
// checks by name, keeps a cross-check's tests, by name or by pattern, in
// their order and sorts its files, and records whether each suite has a probe. A registry
// the update couldn't have written is refused: one whose paths it
// couldn't have planned, that records an Inputs registration refuses,
// that lists a corpus check twice, that names a corpus's directory
// registration refuses, or that doesn't say whether a suite has a probe.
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
		fmt.Sprintf(`{"format": %d, "a field this hypercase doesn't know": []}`, Format),
		`[]`,
	} {
		if _, err := Parse([]byte(bad)); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry") {
			t.Errorf("%s: got %v, want it refused as no registry", bad, err)
		}
	}
}

// parseNow is a registry of today's format that the update could have
// written, with a test of each kind, and paths and output declarations
// of each kind Parse checks.
func parseNow() Registry {
	return Registry{
		UpdateVar: "X", CorpusRoot: root.ModuleRoot(), Positions: true,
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
		}, {
			Name: "evaluate", Description: "Evaluates.", Consumes: "*example.com/m.Graph", Corpora: []string{"sheet", "csv"},
			Paths: []Path{{Corpus: "sheet", Converters: []string{"resolve", "parse"}}, {Corpus: "csv", Converters: []string{"resolve", "parse", "import"}}}, Probe: new(false),
			Outputs: []Output{
				{Pattern: "values.txt", Description: "The values.", Inputs: InputsNone},
				{Pattern: "e*", Description: "Its e files.", Inputs: InputsAll},
			},
		}},
		Converters: []Converter{
			{Name: "parse", Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet"}},
				Outputs: []Output{{Pattern: "error.txt", Description: "Why it fails.", Inputs: InputsAll}}},
			{Name: "resolve", Corpora: []string{"sheet"}, Paths: []Path{{Corpus: "sheet", Converters: []string{"parse"}}}},
			// A product file's pattern may match error.txt: no product file
			// is a case's error.txt.
			{Name: "import", Corpora: []string{"csv"}, Paths: []Path{{Corpus: "csv"}}, File: true,
				ProductFiles: []Output{{Pattern: "*", Description: "A file.", Inputs: InputsFunc}}},
		},
		Properties: []Property{{Name: "circular", Description: "A cycle."}},
		Checks: []Check{{Name: "failed", Description: "Lists the failed cases."}, {Name: "codes", Description: "Lists the codes."}, {Name: "circular", Description: "Cycles stop evaluate.", Hypothesis: &Hypothesis{
			Property: "circular",
			Predicate: &Predicate{Description: "Finds a cycle.", Consumes: "*example.com/m.Parsed", Corpora: []string{"sheet", "csv"},
				Paths: []Path{{Corpus: "sheet", Converters: []string{"parse"}}, {Corpus: "csv", Converters: []string{"parse", "import"}}}},
			Predictions: []Prediction{{Test: "resolve", P: "passed; codes S201", AntiP: "passed"}, {Test: "evaluate", P: "stopped resolve"}},
		}}, {Name: "same", Description: "evaluate and calc give the same files.", CrossCheck: &CrossCheck{Tests: []string{"evaluate", "calc"}, Files: []string{"values.txt", "error.txt"}}}},
	}
}

// byHand are edits of parseNow's registry, read back by Parse, that the
// update couldn't have written, each with what Parse's error says. Each is
// written by hand, as Marshal, which sorts, doesn't write it.
var byHand = []struct {
	edit func(r *Registry)
	want string
}{
	{func(r *Registry) { r.Types[0].Dir = "Sheet" }, `the corpus type example.com/m.Sheet declares the directory "Sheet", where a corpus's directory has a name that follows the naming rule, lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than checks, the directory of corpus checks' findings`},
	{func(r *Registry) { r.Types[0].Dir = "checks" }, `the corpus type example.com/m.Sheet declares the directory "checks", where a corpus's directory has a name that follows the naming rule,`},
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

// TestParseAny: a registry of today's format reads in today's form; one
// with a key no format has, without a corpus root or with a null one, is
// no registry; and a format older than Oldest or newer than Format is a
// FormatError that names it. Oldest is Format, so no test here gives
// ParseAny a registry of an older format it reads, with or without a key
// a later format added: none exists until a format after Oldest adds one.
// Parse still reads Format alone. ParseAny refuses what Parse refuses:
// each of byHand's edits breaks one of Parse's checks, each check is
// broken by one of them, and an edited registry, given at each format that
// has the key the check reads, is refused with the check's error.
func TestParseAny(t *testing.T) {
	now := Registry{CorpusRoot: root.ModuleRoot(), Codes: true, Positions: true, Suites: []Suite{{Name: "evaluate", Classifier: &Classifier{Name: "div-zero", Description: "Divides by zero."},
		Corpora: []string{"csv"}, Paths: []Path{{Corpus: "csv", Converters: []string{"import"}}}, Probe: new(true),
		Outputs: []Output{{Pattern: "error.txt", Description: "Why it fails.", Inputs: InputsPositions}}}},
		Converters: []Converter{{Name: "import", File: true, ProductFiles: []Output{{Pattern: "sheet/*", Description: "A cell.", Inputs: InputsFunc}}, Corpora: []string{"csv"}, Paths: []Path{{Corpus: "csv"}}}},
		Checks:     []Check{{Name: "codes", Description: "Lists the codes."}}}
	if g, err := ParseAny(now.Marshal()); err != nil || !bytes.Equal(g.Marshal(), now.Marshal()) || len(g.Checks) != 1 || g.Suites[0].Probe == nil || !*g.Suites[0].Probe {
		t.Errorf("format %d: got %+v, %v", Format, g, err)
	}

	for _, tt := range []struct{ data, want string }{
		{strings.Replace(string(now.Marshal()), `"corpusRoot": ".",`, `"corpusRoot": ".", "later": 1,`, 1), `it is not a registry: json: unknown field "later"`},
		// A registry names its corpus root, as Peek requires.
		{strings.Replace(string(now.Marshal()), `"corpusRoot": ".",`, ``, 1), "it is not a registry: it names no corpus root"},
		{strings.Replace(string(now.Marshal()), `"corpusRoot": ".",`, `"corpusRoot": null,`, 1), "it is not a registry: it names no corpus root"},
		{fmt.Sprintf(`{"format": %d, "corpusRoot": null}`, Format), "it is not a registry: it names no corpus root"},
		{`{"format": 0}`, "it is not a registry: it holds no format version"},
		{`[]`, "it is not a registry"},
	} {
		if _, err := ParseAny([]byte(tt.data)); err == nil || !strings.HasPrefix(err.Error(), tt.want) {
			t.Errorf("%.60s…: got %v, want %q", tt.data, err, tt.want)
		}
	}
	// A format outside those ParseAny reads is a FormatError, whatever
	// else the registry has, a format one below Oldest included.
	for _, format := range []int{1, Oldest - 1, Format + 1} {
		data := strings.Replace(string(now.Marshal()), fmt.Sprintf(`"format": %d`, Format), fmt.Sprintf(`"format": %d`, format), 1)
		for _, data := range []string{data, fmt.Sprintf(`{"format": %d}`, format)} {
			_, err := ParseAny([]byte(data))
			var fe *FormatError
			if !errors.As(err, &fe) || fe.Format != format {
				t.Errorf("format %d: got %v, want a FormatError", format, err)
			}
		}
	}

	// ParseAny refuses what Parse refuses. parseNow's registry, and each
	// of byHand's edits of it, is given at each format, with only the keys
	// of that format.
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
	// format.
	broken := make([]bool, len(parseChecks))
	for _, e := range byHand {
		r, err := Parse(base.Marshal())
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
		check := parseChecks[by[0]]
		broken[by[0]] = true
		want := check(r).Error()
		for f := max(Oldest, checkSince[checkName(check)]); f <= Format; f++ {
			if _, err := ParseAny(at(r, f)); err == nil || err.Error() != want {
				t.Errorf("a format %d registry, edited by hand to break %s: got %v, want %q", f, checkName(check), err, want)
			}
		}
	}
	for i, check := range parseChecks {
		if !broken[i] {
			t.Errorf("none of byHand's edits breaks %s: give byHand an edit that breaks it alone.", checkName(check))
		}
	}
}

// checkSince is the format that added the key one of Parse's checks reads,
// for each check of a key a format after Oldest added. A registry of an
// older format has no such key, so no edit of it breaks the check. No
// format after Oldest adds a key yet.
var checkSince = map[string]int{}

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

// keySums stores the SHA-256 sum of testdata/keys-<N>.txt for each format
// N from Oldest to today's. A format that is no longer today's is history:
// some commit of main holds registries of it, and its keys never change.
// Today's keys change only with its sum, by hand: once a commit of main
// holds today's format, a change to its keys is a new format, which only
// the person changing them knows, so no update rewrites the sum.
var keySums = map[int]string{
	16: "2cab0b66139de7935b49b4f8142acc38c00843f89b3ff2c8fbf50d544eb5923f",
}

// TestFormatKeys: testdata/keys-<N>.txt holds the key paths of a registry
// of format N, as encoding/json writes them, each written while its format
// was today's, and recorded by its sum in keySums, today's too. ParseAny's
// added table is what they say each format added. No format drops a key
// an older one holds. A key a format adds, whose parent the format before
// it holds, is in added, at that format. A registry of each format, holding
// every key its format holds, reads, and with any key a later format
// added, null or not, is refused as no registry, by that key and the
// format that added it. Oldest is Format, so added is empty and that last
// refusal runs for no key, until a format after Oldest adds one.
// HYPERCASE_UPDATE_GOLDEN=1 writes today's format's keys.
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
		case keySums[f] == "" && f < Format:
			t.Errorf("format %d is below today's, %d, and keySums has no sum of its keys, %s.\nGive keySums %d: %q, the sum of the keys format %d held while it was today's.", f, Format, keysFile(f), f, sum, f)
		case keySums[f] == "":
			t.Errorf("keySums has no sum of today's format's keys, %s.\nGive keySums %d: %q, once the keys are those format %d holds.", keysFile(f), f, sum, f)
		case sum != keySums[f] && f < Format:
			t.Errorf("%s changed: format %d is below today's, %d, so its keys are history, and keySums has the sum %s, where the file's is %s.\nRestore the keys whose sum keySums records. A change to a registry's keys is a new format.", keysFile(f), f, Format, keySums[f], sum)
		case sum != keySums[f]:
			t.Errorf("%s changed: keySums has the sum %s of today's format's keys, where the file's is %s.\nIf a commit of main holds format %d, the change is a new format: restore the keys, bump Format, give added what the change adds, and run %s=1 go test ./... to write the new format's keys. If none does, give keySums %d: %q.", keysFile(f), keySums[f], sum, f, keysVar, f, sum)
		}
		keys[f] = strings.Fields(string(data))
	}
	for _, f := range slices.Sorted(maps.Keys(keySums)) {
		if f > Format || f < Oldest {
			t.Errorf("keySums has a sum for format %d, and records sums only for the formats from Oldest, %d, to today's, %d.", f, Oldest, Format)
		}
	}

	type newKey struct {
		format int
		key    string
	}
	var adds []newKey
	for f := Oldest + 1; f <= Format; f++ {
		for _, k := range keys[f-1] {
			if !slices.Contains(keys[f], k) {
				t.Errorf("format %d drops %s, which format %d holds: ParseAny reads format %d in today's form, which refuses it.", f, k, f-1, f-1)
			}
		}
		for _, k := range keys[f] {
			if p := parentKey(k); !slices.Contains(keys[f-1], k) && (p == "" || slices.Contains(keys[f-1], p)) {
				adds = append(adds, newKey{f, k})
			}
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
	// written, so that ParseAny's checks of what it holds pass: its converter is
	// named apart from its suite, the suite's path and the hypothesis's
	// predicate's pass through the converter, each output declaration records
	// one of the statements of Inputs, and the cross-check is a check of its own,
	// of two tests, since no check is both a hypothesis and a cross-check.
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
		reg := func(more, null string) []byte {
			m := shape(full, "", holds(more), null).(map[string]any)
			m["format"] = f
			data, err := json.Marshal(m)
			if err != nil {
				t.Fatal(err)
			}
			return data
		}
		if g, err := ParseAny(reg("", "")); err != nil || g.Format != f {
			t.Errorf("a format %d registry that holds every key of its format: got %+v, %v", f, g, err)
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
		{string(Registry{CorpusRoot: root.ModuleRoot(), UpdateVar: "Y"}.Marshal()), ".", "Y"},
		{newer, "step09", ""},
	} {
		h, err := Peek([]byte(tt.data))
		if err != nil || h.CorpusRoot.String() != tt.root || h.UpdateVar != tt.updateVar {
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
	null := fmt.Sprintf(`{"format": %d, "corpusRoot": null}`, Format)
	for _, bad := range []string{`{"format": 1}`, `{"format": 3, "corpusRoot": 7}`, null, `not json`} {
		if _, err := Peek([]byte(bad)); err == nil || !strings.HasPrefix(err.Error(), "it is not a registry") {
			t.Errorf("%s: got %v, want it refused as no registry", bad, err)
		}
	}
}

// TestCorpusRoot: a registry whose corpus root isn't a slash path
// relative to the module root that fs.ValidPath accepts, "" or "./" or
// "sheets/", is refused as no registry by Parse, ParseAny and Peek, so no
// reader takes it for another corpus root's (sdboyer/hypercase#105). So is
// one that names no corpus root (sdboyer/hypercase#106), and one of a
// newer format whose corpus root Peek can't read is a FormatError, as one
// that names none is.
func TestCorpusRoot(t *testing.T) {
	now := string(parseNow().Marshal())
	for _, bad := range []string{"", "./", "sheets/"} {
		data := []byte(strings.Replace(now, `"corpusRoot": "."`, fmt.Sprintf(`"corpusRoot": %q`, bad), 1))
		want := fmt.Sprintf(`it is not a registry: the corpus root %q isn't a slash path relative to the module root, such as walkthrough/step05`, bad)
		for name, parse := range map[string]func([]byte) (*Registry, error){"Parse": Parse, "ParseAny": ParseAny} {
			if _, err := parse(data); err == nil || err.Error() != want {
				t.Errorf("%s with the corpus root %q: got %v, want it refused: %s", name, bad, err, want)
			}
		}
		if _, err := Peek(data); err == nil || err.Error() != want {
			t.Errorf("Peek with the corpus root %q: got %v, want it refused: %s", bad, err, want)
		}
		newer := fmt.Sprintf(`{"format": %d, "corpusRoot": %q}`, Format+1, bad)
		var fe *FormatError
		if _, err := Peek([]byte(newer)); !errors.As(err, &fe) {
			t.Errorf("Peek of a newer format with the corpus root %q: got %v, want a FormatError", bad, err)
		}
	}
	rootless := strings.Replace(now, `"corpusRoot": ".",`, "", 1)
	if rootless == now {
		t.Fatal("the registry names no corpus root to remove")
	}
	for name, parse := range map[string]func([]byte) (*Registry, error){"Parse": Parse, "ParseAny": ParseAny} {
		if _, err := parse([]byte(rootless)); err == nil || err.Error() != "it is not a registry: it names no corpus root" {
			t.Errorf("%s with no corpusRoot: got %v, want it refused", name, err)
		}
	}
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
	pkgs, err := FindFS(fsys)
	if err != nil {
		t.Fatal(err)
	}
	var got, paths []string
	for _, p := range pkgs {
		got, paths = append(got, p.Dir()), append(paths, PathOf(p))
	}
	if want := []string{".", "a", "a/b"}; !slices.Equal(got, want) {
		t.Errorf("FindFS = %q, want %q", got, want)
	}
	if want := []string{"testdata/hypercase.json", "a/testdata/hypercase.json", "a/b/testdata/hypercase.json"}; !slices.Equal(paths, want) {
		t.Errorf("the registries' paths are %q, want %q", paths, want)
	}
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
