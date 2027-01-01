package hypercase_test

import (
	"bytes"
	"fmt"
	"os"
	"os/exec"
	"path"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
)

// Step 12: hypotheses, over the fixtures of fixtures_hypotheses_test.go.

const (
	circularFindings = "testdata/hypercase/go/_top/checks/circular.txt"
	statedFindings   = "testdata/hypercase/go/_top/checks/circular-stated.txt"
	twiceSheet       = "testdata/cells/twice.txtar"
	interest         = "testdata/cells/interest.txtar"
)

// git runs git in the sandbox, with none of the machine's configuration,
// and records the command and what it wrote.
func (s *sandbox) git(args ...string) string {
	s.t.Helper()
	cmd := exec.Command("git", args...)
	cmd.Dir = s.dir
	cmd.Env = gittest.Env()
	out, err := cmd.CombinedOutput()
	if err != nil {
		s.t.Fatalf("git %s: %v\n%s", strings.Join(args, " "), err, out)
	}
	fmt.Fprintf(&s.transcript, "$ git %s\n%s", strings.Join(args, " "), out)
	return string(out)
}

// commit commits everything in the sandbox, in a repository it makes on
// the first commit, in the sandbox's .git.
func (s *sandbox) commit(msg string) {
	s.t.Helper()
	if !s.exists(".git/HEAD") {
		s.git("init", "-q", "-b", "main", "--object-format=sha1")
	}
	s.git("add", "-A")
	s.git("commit", "-q", "-m", msg)
}

// findingsDiff is the diff of the findings between the last two commits.
func (s *sandbox) findingsDiff() string {
	s.t.Helper()
	return s.git("diff", "HEAD~1", "HEAD", "--", "testdata/hypercase/go/_top/checks")
}

// diffHas checks a diff adds each line in added and removes each in
// removed, and changes no other line.
func diffHas(t *testing.T, d string, added, removed []string) {
	t.Helper()
	var gotAdded, gotRemoved []string
	for _, l := range strings.Split(d, "\n") {
		switch {
		case strings.HasPrefix(l, "+++"), strings.HasPrefix(l, "---"):
		case strings.HasPrefix(l, "+"):
			gotAdded = append(gotAdded, l[1:])
		case strings.HasPrefix(l, "-"):
			gotRemoved = append(gotRemoved, l[1:])
		}
	}
	slices.Sort(added)
	slices.Sort(removed)
	slices.Sort(gotAdded)
	slices.Sort(gotRemoved)
	if !slices.Equal(gotAdded, added) || !slices.Equal(gotRemoved, removed) {
		t.Errorf("the diff adds %q and removes %q, and should add %q and remove %q:\n%s", gotAdded, gotRemoved, added, removed, d)
	}
}

// TestHypothesis: an update evaluates each hypothesis as the subtest
// checks/<name>, once the package's hypercases have run, and writes its
// findings: the polarity of every input under the corpus root, with where
// it came from, and each hypercase that breaks a prediction. circular
// classifies by statements and by its predicate over parse's product, and
// each polarity the predicate gave names parse; circular-stated classifies
// by statements alone. negative's parse fails, a known gap, so the
// predicate classifies neither it nor its looped variant, and its resolve
// is stopped at parse, which breaks the prediction of an anti-P input's
// resolve: a violation whose line names the gap. The registry records the
// property, each hypothesis's predictions, and circular's predicate with
// its path. A normal run passes.
func TestHypothesis(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	u := s.update("hyp")
	s.passes(u)
	s.contains(u, "--- PASS: TestCorpus/checks/circular", "--- PASS: TestCorpus/checks/circular-stated")
	s.cat(circularFindings)
	s.cat(statedFindings)
	if got, want := string(s.read(circularFindings)), `polarity cells/interest/perturbation/looped/go: P, by the predicate through parse
polarity cells/interest: P, by the predicate through parse
polarity cells/loop/perturbation/looped/go: P, by the predicate through parse
polarity cells/loop: P, stated and by the predicate through parse
polarity cells/missing/perturbation/looped/go: P, by the predicate through parse
polarity cells/missing: neither, by the predicate through parse
polarity cells/negative/perturbation/looped/go: unclassified; the input stopped at parse before the predicate (known gap: cells/negative/perturbation/looped/go parse)
polarity cells/negative: anti-P, stated; the input stopped at parse before the predicate (known gap: cells/negative parse)
polarity cells/twice/perturbation/looped/go: P, by the predicate through parse
polarity cells/twice/variant/cycle: P, stated and by the predicate through parse
polarity cells/twice: anti-P, stated and by the predicate through parse
violation cells/negative resolve: predicted "passed" for anti-P, stated; committed "stopped parse" (known gap: cells/negative parse)
`; got != want {
		t.Errorf("circular's findings are:\n%s\nwant:\n%s", got, want)
	}
	if got, want := string(s.read(statedFindings)), `polarity cells/interest/perturbation/looped/go: unclassified
polarity cells/interest: unclassified
polarity cells/loop/perturbation/looped/go: unclassified
polarity cells/loop: P, stated
polarity cells/missing/perturbation/looped/go: unclassified
polarity cells/missing: unclassified
polarity cells/negative/perturbation/looped/go: unclassified
polarity cells/negative: anti-P, stated
polarity cells/twice/perturbation/looped/go: unclassified
polarity cells/twice/variant/cycle: P, stated
polarity cells/twice: anti-P, stated
violation cells/negative resolve: predicted "passed" for anti-P, stated; committed "stopped parse" (known gap: cells/negative parse)
`; got != want {
		t.Errorf("circular-stated's findings are:\n%s\nwant:\n%s", got, want)
	}
	reg := string(s.read("testdata/hypercase/go/_top/registry.json"))
	for _, want := range []string{
		"\"properties\": [\n    {\n      \"name\": \"circular\",\n      \"description\": \"Some cell refers back to itself, directly or through other cells.\"\n    }\n  ],",
		"\"hypothesis\": {\n        \"property\": \"circular\",\n        \"predicate\": {\n          \"description\": \"P where the parsed formulas make a cycle; neither where they make none and refer to a missing cell; anti-P otherwise.\",\n          \"consumes\": {\n            \"spelling\": \"*hypercase_test.hypParsed\",\n            \"path\": \"*github.com/sdboyer/hypercase_test.hypParsed\"\n          },\n          \"corpora\": [\n            \"cells\"\n          ],\n          \"paths\": [\n            {\n              \"corpus\": \"cells\",\n              \"morphisms\": [\n                \"parse\"\n              ]\n            }\n          ]\n        },",
		"{\n            \"test\": \"resolve\",\n            \"p\": \"passed; codes S201\",\n            \"antiP\": \"passed\",\n            \"sameOutcome\": false\n          }",
		"{\n            \"test\": \"format\",\n            \"p\": \"\",\n            \"antiP\": \"\",\n            \"sameOutcome\": true\n          }",
		"\"hypothesis\": {\n        \"property\": \"circular\",\n        \"predicate\": null,",
	} {
		if !strings.Contains(reg, want) {
			t.Errorf("the registry lacks %q:\n%s", want, reg)
		}
	}
	s.passes(s.normal("hyp"))
	s.done()
}

// TestHypothesisViolation: resolve accepts a sheet with a cycle, a break
// no test's own check sees once an update has written its outcomes. The
// update fails only over the errors it no longer writes, which it leaves
// for a person to delete; once they are, it passes, and so does the
// normal run after it. Between the commit before the break and the commit
// after it, each findings file gains a violation of resolve's and of
// evaluate's predictions for each input with a cycle that each classifies
// P, and nothing else moves: each line names the input, the test, the
// outcome predicted, the polarity it was predicted for and where that
// came from, and the outcome committed.
func TestHypothesisViolation(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	s.commit("the corpus, with resolve refusing a sheet with a cycle")
	s.fails(s.update("hyp-resolve-accepts"), "out/resolve/error.txt records an error, but the run has none.")
	for _, f := range []string{"loop", "interest", "missing", "twice"} {
		s.edit("testdata/cells/"+f+".txtar", "delete the errors resolve no longer gives", func(a *archive.Archive) {
			var kept []archive.Section
			for _, sec := range a.Sections {
				if !strings.HasSuffix(sec.Name, "out/resolve/go/error.txt") || strings.Contains(string(sec.Data), "lacks") {
					kept = append(kept, sec)
				}
			}
			a.Sections = kept
		})
	}
	s.passes(s.update("hyp-resolve-accepts"))
	s.passes(s.normal("hyp-resolve-accepts"))
	s.commit("resolve accepts a sheet with a cycle")
	var added []string
	for _, v := range []struct{ in, sources string }{
		{"cells/interest", "by the predicate through parse"},
		{"cells/interest/perturbation/looped/go", "by the predicate through parse"},
		{"cells/loop", "stated and by the predicate through parse"},
		{"cells/loop/perturbation/looped/go", "by the predicate through parse"},
		{"cells/missing/perturbation/looped/go", "by the predicate through parse"},
		{"cells/twice/perturbation/looped/go", "by the predicate through parse"},
		{"cells/twice/variant/cycle", "stated and by the predicate through parse"},
	} {
		added = append(added,
			fmt.Sprintf(`violation %s evaluate: predicted "stopped resolve" for P, %s; committed "passed"`, v.in, v.sources),
			fmt.Sprintf(`violation %s resolve: predicted "passed; codes S201" for P, %s; committed "passed"`, v.in, v.sources))
	}
	for _, in := range []string{"cells/loop", "cells/twice/variant/cycle"} {
		added = append(added,
			fmt.Sprintf(`violation %s evaluate: predicted "stopped resolve" for P, stated; committed "passed"`, in),
			fmt.Sprintf(`violation %s resolve: predicted "passed; codes S201" for P, stated; committed "passed"`, in))
	}
	diffHas(t, s.findingsDiff(), added, nil)
	s.done()
}

// TestHypothesisPair: format's probe says no to a sheet whose first
// formula refers only to its own cell, which looped makes of each base
// with a formula. Over the pair of twice, anti-P, and its looped variant,
// P, format's outcome is no longer the same, which breaks circular's
// SameOutcome; over loop's, both P, it predicts nothing. The violation's
// line gives both polarities, where each came from, and both committed
// outcomes.
func TestHypothesisPair(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	s.commit("the corpus, with format running on every sheet with a formula")
	s.fails(s.update("hyp-format-skips"), "perturbation/looped/out/format/formulas.txt is recorded, and format's probe says the input isn't for it: a cell refers to itself")
	for _, f := range []string{"loop", "interest", "missing", "twice"} {
		s.edit("testdata/cells/"+f+".txtar", "delete what format no longer writes", drop("perturbation/looped/go/out/format/go/"))
	}
	s.passes(s.update("hyp-format-skips"))
	s.commit("format skips a sheet whose first formula refers to itself")
	diffHas(t, s.findingsDiff(), []string{
		`violation cells/twice/perturbation/looped/go format: predicted the base's outcome over a pair, the base anti-P, stated and by the predicate through parse, and this input P, by the predicate through parse; the base committed "passed", and this input "skipped a cell refers to itself"`,
	}, nil)
	s.done()
}

// TestHypothesisVariantGap: a hypercase on a perturbation's variant that a gap
// marks is a known gap to a hypothesis, whose line names the variant. Here
// a gap marks twice's looped variant, and format's probe says no to it, as
// in TestHypothesisPair, so the violation of circular's SameOutcome names
// the gap.
func TestHypothesisVariantGap(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	s.edit("testdata/cells/twice.txtar", "a gap marks twice's looped variant", insert("gaps", "perturbation/looped/go * looped makes a cycle of one formula, which no sheet of twice's has. Waits on sheets#14.\n", "out/"))
	s.passes(s.normal("hyp"))
	s.commit("the corpus, with a gap that marks twice's looped variant")
	s.fails(s.update("hyp-format-skips"), "perturbation/looped/out/format/formulas.txt is recorded, and format's probe says the input isn't for it: a cell refers to itself")
	for _, f := range []string{"loop", "interest", "missing", "twice"} {
		s.edit("testdata/cells/"+f+".txtar", "delete what format no longer writes", drop("perturbation/looped/go/out/format/go/"))
	}
	s.passes(s.update("hyp-format-skips"))
	s.commit("format skips a sheet whose first formula refers to itself")
	diffHas(t, s.findingsDiff(), []string{
		`violation cells/twice/perturbation/looped/go format: predicted the base's outcome over a pair, the base anti-P, stated and by the predicate through parse, and this input P, by the predicate through parse; the base committed "passed", and this input "skipped a cell refers to itself" (known gap: cells/twice/perturbation/looped/go)`,
	}, nil)
	s.done()
}

// TestHypothesisProvenance is question 2's scenario: parse drops a
// reference a * follows, so interest's cycle, through B1's product, is
// gone, and resolve accepts the sheet. The predicate reads parse's product,
// so it follows the bug: interest is anti-P to it, and resolve's outcome is
// what circular predicts of an anti-P input, so no violation moves. The
// polarity line moves, naming parse, which is where the diff between the
// two commits shows the bug. circular-stated, which reads no morphism,
// doesn't move. Where interest states circular, the statement and the
// predicate disagree, and the hypothesis fails every run, naming parse.
func TestHypothesisProvenance(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	s.commit("the corpus, with parse reading every reference")
	stated := s.read(statedFindings)
	s.fails(s.update("hyp-parse-drops"), "out/resolve/error.txt records an error, but the run has none.")
	s.edit(interest, "delete the error resolve no longer gives", drop("out/resolve/go/error.txt"))
	s.passes(s.update("hyp-parse-drops"))
	s.commit("parse drops a reference a * follows")
	diffHas(t, s.findingsDiff(),
		[]string{"polarity cells/interest: anti-P, by the predicate through parse"},
		[]string{"polarity cells/interest: P, by the predicate through parse"})
	s.same(statedFindings, stated)

	s.edit(interest, "state what the sheet has", insert(archive.Properties, "circular\n", "out/"))
	disagree := "the hypothesis circular fails: its sources disagree:\n  cells/interest states circular, and the predicate through parse says anti-P\nA statement and the predicate are two ways of knowing one fact about an input. Fix the code on the predicate's path, the predicate, or the statement.\nAn update writes no findings."
	s.fails(s.normal("hyp-parse-drops"), disagree)
	findings := s.read(circularFindings)
	u := s.update("hyp-parse-drops")
	s.fails(u, disagree)
	s.contains(u, "--- PASS: TestCorpus/checks/circular-stated")
	s.same(circularFindings, findings)
	s.done()
}

// TestNoTestPolarity: nothing labels a test P, anti-P or neutral. A
// prediction names its test and what it predicts of the hypercases of P inputs,
// of anti-P inputs, and of pairs, and the registry records just that: a
// test polarity has no field to be written in.
func TestNoTestPolarity(t *testing.T) {
	t.Parallel()
	fields := func(v any) []string {
		var names []string
		typ := reflect.TypeOf(v)
		for i := range typ.NumField() {
			names = append(names, typ.Field(i).Name)
		}
		return names
	}
	for _, c := range []struct {
		what string
		v    any
		want []string
	}{
		{"hypercase.Hypothesis", hypercase.Hypothesis{}, []string{"Name", "Description", "Property", "Predicate", "Predictions"}},
		{"hypercase.Prediction", hypercase.Prediction{}, []string{"Test", "P", "AntiP", "SameOutcome"}},
		{"registry.Hypothesis", registry.Hypothesis{}, []string{"Property", "Predicate", "Predictions"}},
		{"registry.Prediction", registry.Prediction{}, []string{"Test", "P", "AntiP", "SameOutcome"}},
	} {
		if got := fields(c.v); !slices.Equal(got, c.want) {
			t.Errorf("%s has the fields %q, want %q", c.what, got, c.want)
		}
	}
}

// TestHypothesisRefusals: registration refuses a property or a hypothesis
// that can't be evaluated, naming it and what to change.
func TestHypothesisRefusals(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	for _, tt := range []struct{ reg, want string }{
		{"hyp-property-bad-name", `panic: hypercase: the property name "Circular" breaks the naming rule`},
		{"hyp-property-twice", "panic: hypercase: two properties are named circular. Register each property once."},
		{"hyp-bad-name", `panic: hypercase: the hypothesis name "Circular" breaks the naming rule`},
		{"hyp-no-property", "panic: hypercase: the hypothesis circular-stated names no property. Give it the decl.Property it classifies inputs by."},
		{"hyp-no-predictions", "panic: hypercase: the hypothesis circular has no predictions, so it predicts nothing. Give it a Prediction for each test it makes a claim about."},
		{"hyp-no-classify", "panic: hypercase: the hypothesis circular-stated's predicate has no Classify. Give it the function that gives an input's polarity."},
		{"hyp-bad-test", `panic: hypercase: the hypothesis circular has a prediction whose test, "", is no test's name`},
		{"hyp-test-twice", "panic: hypercase: the hypothesis circular has two predictions of resolve. Give it one Prediction per test, with all it predicts of that test's hypercases."},
		{"hyp-predicts-none", "panic: hypercase: the hypothesis circular's prediction of resolve predicts nothing. Give it the outcome of a P input's hypercase, of an anti-P input's, or SameOutcome."},
		{"hyp-no-outcome", `panic: hypercase: the hypothesis circular's prediction of resolve has the P outcome "accepted", which is no outcome: `},
		{"hyp-reads", `panic: hypercase: the hypothesis circular's prediction of resolve has the AntiP outcome "passed; reads circular", which is no outcome: it predicts the flaws the test reads, circular, and a prediction is of the state, detail and codes alone.`},
		{"hyp-contradicts", `panic: hypercase: the hypothesis circular's prediction of format predicts "passed" of a P input's hypercase and "skipped no formulas" of an anti-P input's, and SameOutcome, which contradicts them on every pair. Drop SameOutcome, or predict one outcome of both.`},
		{"hyp-twice", "panic: hypercase: two hypotheses are named circular-stated. Hypothesis names are unique per package; rename one."},
		{"hyp-check-and-hypothesis", "panic: hypercase: a corpus check and a hypothesis are named circular-stated. Their findings share checks/ in the package's harness directory, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one."},
		{"hyp-two-predicates", "panic: hypercase: the hypotheses circular and loops both classify inputs by a predicate for the property circular. A corpus root has one predicate per property, so an input's polarity is one fact: give the predicate to one hypothesis, and let the other classify by statements."},
	} {
		r := s.normal(tt.reg)
		s.fails(r, tt.want)
		s.lacks(r, "--- ")
	}
	s.done()
}

// TestHypothesisRelations: once registration is over, a run fails before
// any hypercase runs on a hypothesis whose property the package doesn't
// register, or registers with another description, and on a hypothesis,
// predicate or property with no description, beside the check of
// descriptions.
func TestHypothesisRelations(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.fails(s.normal("hyp-unregistered-property"), "the hypothesis circular-stated classifies inputs by the property circular, and the package registers no property of that name.\nRegister the property.")
	s.fails(s.normal("hyp-other-description"), "the hypothesis circular-stated classifies inputs by a property named circular, which the package registers with another description.\nKeep one declaration of circular, with one description: register it, and give it to the hypothesis.")
	r := s.normal("hyp-no-descriptions")
	s.fails(r,
		"the hypothesis circular has no description.",
		"the hypothesis circular's predicate has no description.",
		"the property circular has no description.")
	s.lacks(r, "--- PASS: TestCorpus/cells")
	s.done()
}

// TestHypothesisFailures: a hypothesis that can't be evaluated fails every
// run, updates included, and an update then writes no findings for it: a
// predicate that errs, panics or gives no polarity, naming each input and
// the morphisms it followed; a hypothesis that classifies no input P or
// anti-P; a predicted stopped morphism on none of the predicted test's
// paths, where the package registers the test. So does a statement the
// predicate's neither disagrees with, and an input whose subtest ran and
// ended before the predicate. A prediction of a test no hypercase under the
// corpus root is of, and no package registers, fails a normal run, and an
// update skips it, unless the hypothesis fails otherwise too. The
// findings of a hypothesis the package no longer registers are a stale
// entry, which a normal run fails on, and an update deletes. A predicate
// over a type nothing reaches fails the run before any hypercase runs. A
// predicate over the corpus type follows no morphism, and its polarities
// say so.
func TestHypothesisFailures(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	findings := s.read(circularFindings)
	// An input whose subtest ran and ended before the predicate fails the
	// hypothesis, which -run and -skip, keeping the subtest from running,
	// don't.
	r := s.normal("hyp-looped-fails")
	s.fails(r,
		"looped failed on the base: looped: can't loop",
		"the hypothesis circular fails: the predicate didn't classify cells/interest/perturbation/looped/go, cells/loop/perturbation/looped/go, cells/missing/perturbation/looped/go, cells/negative/perturbation/looped/go and cells/twice/perturbation/looped/go: their subtests ran, and ended before the predicate could. Fix what the subtests report.\nAn update writes no findings.")
	s.lacks(r, "--- SKIP: TestCorpus/checks/circular")
	for _, tt := range []struct{ reg, want string }{
		{"hyp-predicate-errs", "the hypothesis circular fails: its predicate can't classify every input:\n  on cells/interest, the predicate through parse failed: can't follow the cycle\n"},
		{"hyp-predicate-panics", "the hypothesis circular fails: its predicate can't classify every input:\n  on cells/interest, the predicate through parse panicked: predicate boom\n"},
		{"hyp-predicate-no-polarity", "the hypothesis circular fails: its predicate can't classify every input:\n  on cells/interest, the predicate through parse gave Polarity(0), which is no polarity: P, AntiP or Neither\n"},
		// The package registers resolve and wrote its registry, so no
		// other package's update can settle this. P and anti-P predict
		// alike, and the message says it once.
		{"hyp-stopped-off-path", "the hypothesis circular fails: it predicts \"stopped format\" of resolve, and format is on none of resolve's paths.\nAn update writes no findings."},
		// Nor can it settle a test the package registers that no hypercase is
		// of, here over a corpus with no archive.
		{"hyp-own-unknown", "the hypothesis circular fails: it predicts the outcomes of tally, and no go hypercase under the corpus root is of a test of that name.\nAn update writes no findings."},
		// A fault another package can settle doesn't spare one it can't.
		{"hyp-mixed", "the hypothesis circular fails: it predicts the outcomes of calc, and no go hypercase under the corpus root is of a test of that name; it predicts \"stopped format\" of resolve, and format is on none of resolve's paths.\nAn update writes no findings."},
	} {
		for _, update := range []bool{false, true} {
			s.fails(s.run("", tt.reg, update), tt.want)
		}
		s.same(circularFindings, findings)
	}
	// A registration without circular leaves its findings a stale entry,
	// which the normal run fails on, and the update deletes.
	none := "the hypothesis first-row-empty fails: it classifies no input as P or anti-P for first-row-empty, so it predicts nothing. State the property in some input's properties section, or give the hypothesis a predicate.\nAn update writes no findings."
	s.fails(s.normal("hyp-classifies-none"), none, "testdata/hypercase/go/_top/checks/circular.txt is left by an update, and no update of the package writes it any longer: the package registers no corpus check, hypothesis or cross-check circular.")
	s.fails(s.update("hyp-classifies-none"), none)
	if s.exists(circularFindings) {
		t.Errorf("the update left %s", circularFindings)
	}
	s.passes(s.update("hyp"))
	s.same(circularFindings, findings)
	// A predicted test no hypercase is of, and no package registers, fails a
	// normal run. An update skips the hypothesis, since another package
	// may write the test's registry later in the update, but not when the
	// hypothesis fails otherwise too.
	refused := "it predicts the outcomes of calc, and no go hypercase under the corpus root is of a test of that name"
	s.fails(s.normal("hyp-unknown-test"), "the hypothesis circular fails: "+refused+".\nAn update writes no findings.")
	r = s.update("hyp-unknown-test")
	s.passes(r)
	s.contains(r, "--- SKIP: TestCorpus/checks/circular", "the hypothesis circular can't be evaluated yet: "+refused+".\nThe module's update runs packages at once, so another package's update may yet write the registry that settles it, and this update writes no findings for the hypothesis. An update evaluates it once the registries settle it, and until then a normal run fails on it.")
	s.same(circularFindings, findings)
	s.fails(s.update("hyp-unknown-test-panics"), "the hypothesis circular fails: its predicate can't classify every input:\n  on cells/interest, the predicate through parse panicked: predicate boom\n")
	s.edit("testdata/cells/missing.txtar", "state circular of a sheet whose formulas make no cycle", insert(archive.Properties, "circular\n", "out/"))
	s.fails(s.normal("hyp"), "the hypothesis circular fails: its sources disagree:\n  cells/missing states circular, and the predicate through parse says neither\n")
	s.edit("testdata/cells/missing.txtar", "take the statement back", drop(archive.Properties))
	s.fails(s.normal("hyp-predicate-unreached"), "the predicate of the hypothesis circular consumes *hypercase_test.hypError, which no registered corpus type reaches.")

	s.passes(s.update("hyp-predicate-cells"))
	s.cat(circularFindings)
	got := string(s.read(circularFindings))
	for _, want := range []string{
		"polarity cells/loop/perturbation/looped/go: P, by the predicate\n",
		"polarity cells/twice: anti-P, stated and by the predicate\n",
		// The predicate over the corpus type reads negative, where parse stops.
		"polarity cells/negative: anti-P, stated and by the predicate\n",
	} {
		if !strings.Contains(got, want) {
			t.Errorf("the findings lack %q:\n%s", want, got)
		}
	}
	s.done()
}

// TestHypothesisRunFilter: under -run or -skip, a hypothesis whose
// predicate didn't classify every input, since their hypercases didn't run, is
// skipped, saying why, and leaves its findings as they are. One that
// classifies by statements alone is evaluated from the committed files.
func TestHypothesisRunFilter(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	findings := s.read(circularFindings)
	r := s.normal("hyp", "-test.run=TestCorpus/(cells|checks)/(twice|circular)")
	s.passes(r)
	s.contains(r,
		"--- SKIP: TestCorpus/checks/circular",
		"the hypothesis circular classifies inputs by its predicate, and the hypercases of cells/interest, cells/interest/perturbation/looped/go, cells/loop, cells/loop/perturbation/looped/go, cells/missing, cells/missing/perturbation/looped/go, cells/negative and cells/negative/perturbation/looped/go didn't run, so the predicate didn't classify them. A run that runs every hypercase evaluates it.",
		"--- PASS: TestCorpus/checks/circular-stated")
	s.passes(s.update("hyp", "-test.run=TestCorpus/(cells|checks)/(twice|circular)"))
	s.same(circularFindings, findings)
	r = s.normal("hyp", "-test.skip=TestCorpus/cells/negative")
	s.passes(r)
	s.contains(r,
		"--- SKIP: TestCorpus/checks/circular",
		"the hypothesis circular classifies inputs by its predicate, and the hypercases of cells/negative and cells/negative/perturbation/looped/go didn't run, so the predicate didn't classify them. A run that runs every hypercase evaluates it.",
		"--- PASS: TestCorpus/checks/circular-stated")
	s.passes(s.update("hyp", "-test.skip=TestCorpus/cells/negative"))
	s.same(circularFindings, findings)
	s.done()
}

// TestHypothesisRootCheck: the root-package check refuses a statement of
// a property no registry under the corpus root lists.
func TestHypothesisRootCheck(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	s.edit(twiceSheet, "state a property nothing registers", set("variant/cycle/properties", "circular\nanti dangling\n"))
	s.fails(s.normal("hyp"), "testdata/cells/twice.txtar: variant/cycle/properties states anti dangling, and no registry under the module-root corpus lists a property of that name.\nDeclare the property, or correct the line.")
	s.done()
}

// TestHypothesisUnsettled: the module's update runs packages at once, so
// the root package's hypotheses can read ./b's registry before ./b's update
// writes it. An update skips a hypothesis whose every fault a registry yet
// to be written may settle, and once ./b's update writes it, an update
// evaluates the hypothesis. shown predicts show, which no hypercase is of while
// ./b's registry is missing. rowed classifies only rows/two, which states
// it, in testdata/rows/, which only ./b's count tests, so it classifies
// none while no registry has a test over that corpus: ./b's is missing,
// then stale, from when count ran over cells. shown-parsed predicts show
// stopped at parse, which the stale registry has on none of show's paths.
// A hypothesis that classifies no input fails an update where no input of
// no hypercase would be classified, and the update skips it, and a normal run
// fails on it, where one would be. An archive below the directory of a
// corpus a test runs over is none of these: the run refuses its
// directory, and no check runs.
func TestHypothesisUnsettled(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses-shared")
	s.write("testdata/rows/two.txtar", []byte("Two rows, and the input states rowed.\n-- in/rows/r1 --\n1\n-- in/rows/r2 --\n2\n-- properties --\nrowed\n"), "a corpus only ./b tests")
	s.passes(s.run("b", "hyp-b-rows", true))
	reg := s.read("testdata/hypercase/go/b/registry.json")
	s.removeAll("testdata/hypercase/go/b", "./b's update hasn't written its harness directory yet")
	later := ".\nThe module's update runs packages at once, so another package's update may yet write the registry that settles it, and this update writes no findings for the hypothesis. An update evaluates it once the registries settle it, and until then a normal run fails on it."
	noRows := "it classifies no input as P or anti-P for rowed, so it predicts nothing, and rows/two, which it would classify, is an input no go test runs over, since no go registry has a test over testdata/rows/. Register a test over the corpus, or run the update that writes its registry"
	r := s.update("hyp-unsettled")
	s.passes(r)
	s.contains(r,
		"--- SKIP: TestCorpus/checks/shown", "the hypothesis shown can't be evaluated yet: it predicts the outcomes of show, and no go hypercase under the corpus root is of a test of that name"+later,
		"--- SKIP: TestCorpus/checks/rowed", "the hypothesis rowed can't be evaluated yet: it predicts the outcomes of count, and no go hypercase under the corpus root is of a test of that name; "+noRows+later)
	notWritten := func(names ...string) {
		t.Helper()
		for _, name := range names {
			if s.exists("testdata/hypercase/go/_top/checks/" + name + ".txt") {
				t.Errorf("the update wrote %s's findings, though it skipped %s", name, name)
			}
		}
	}
	notWritten("shown", "shown-parsed", "rowed")
	// ./b's registry from before show ran through parse, and before count
	// ran over testdata/rows/ rather than consuming the corpus type of
	// testdata/cells/.
	stale := reg
	for _, edit := range []struct {
		old, new string
		n        int
	}{
		{"\"morphisms\": [\n            \"parse\"\n          ]", "\"morphisms\": []", 1}, // show's path
		{"\"rows\"", "\"cells\"", 2}, // count's corpus, and its path's
		{"\"spelling\": \"" + registry.RawInput + "\"", "\"spelling\": \"hypercase_test.Cells\"", 1}, // count's input
		{"\"path\": \"io/fs.FS\"", "\"path\": \"github.com/sdboyer/hypercase_test.Cells\"", 1},
	} {
		if n := bytes.Count(stale, []byte(edit.old)); n != edit.n {
			t.Fatalf("./b's registry holds %d of %s, not %d:\n%s", n, edit.old, edit.n, reg)
		}
		stale = bytes.ReplaceAll(stale, []byte(edit.old), []byte(edit.new))
	}
	s.write("testdata/hypercase/go/b/registry.json", stale, "./b's registry from before show ran through parse, and count over testdata/rows/")
	r = s.update("hyp-unsettled")
	s.passes(r)
	s.contains(r,
		"--- SKIP: TestCorpus/checks/shown-parsed", "the hypothesis shown-parsed can't be evaluated yet: it predicts \"stopped parse\" of show, and parse is on none of show's paths"+later,
		"--- SKIP: TestCorpus/checks/rowed", "the hypothesis rowed can't be evaluated yet: "+noRows+later)
	notWritten("shown-parsed", "rowed")
	s.fails(s.normal("hyp-unsettled"), "the hypothesis rowed fails: "+noRows+".\nAn update writes no findings.")
	s.passes(s.run("b", "hyp-b-rows", true))
	s.passes(s.update("hyp-unsettled"))
	for _, name := range []string{"shown", "shown-parsed", "rowed"} {
		s.cat("testdata/hypercase/go/_top/checks/" + name + ".txt")
	}
	s.passes(s.normal("hyp-unsettled"))
	// Where every corpus's archives are inputs of hypercases, classifying no
	// input fails an update.
	none := "it classifies no input as P or anti-P for first-row-empty, so it predicts nothing"
	s.fails(s.update("hyp-unsettled-none"), "the hypothesis first-row-empty fails: "+none+". State the property in some input's properties section, or give the hypothesis a predicate.\nAn update writes no findings.")
	// So it does where a corpus no test runs over holds archives that
	// state nothing: no registry yet to be written can change what the
	// hypothesis classifies.
	s.write("testdata/grid/one.txtar", []byte("An input of a corpus no test runs over.\n-- in/do/a --\nx\n"), "a corpus no test runs over")
	s.fails(s.update("hyp-unsettled-none"), "the hypothesis first-row-empty fails: "+none+". State the property in the properties section of an input a go test runs over, or give the hypothesis a predicate: no go registry has a test over testdata/grid/, so its archives are inputs no go test runs over.\nAn update writes no findings.")
	// Where one of them states the property, a registry yet to be written
	// may make it a hypercase, so an update skips the hypothesis, and a normal
	// run fails on it.
	s.write("testdata/grid/one.txtar", []byte("An input of a corpus no test runs over.\n-- in/do/a --\nx\n-- properties --\nfirst-row-empty\n"), "state first-row-empty")
	grid := none + ", and grid/one, which it would classify, is an input no go test runs over, since no go registry has a test over testdata/grid/. Register a test over the corpus, or run the update that writes its registry"
	r = s.update("hyp-unsettled-none")
	s.passes(r)
	s.contains(r, "--- SKIP: TestCorpus/checks/first-row-empty", "the hypothesis first-row-empty can't be evaluated yet: "+grid+later)
	notWritten("first-row-empty")
	s.fails(s.normal("hyp-unsettled-none"), "the hypothesis first-row-empty fails: "+grid+".\nAn update writes no findings.")
	// Another corpus of no hypercase, whose archive states nothing, goes
	// unnamed.
	s.write("testdata/plain/one.txtar", []byte("An input of another corpus no test runs over.\n-- in/do/a --\nx\n"), "another corpus no test runs over")
	r = s.update("hyp-unsettled-none")
	s.passes(r)
	s.contains(r, "the hypothesis first-row-empty can't be evaluated yet: "+grid+later)
	// An input that states it in a directory below another is named with
	// its directory.
	s.write("testdata/x/y/a.txtar", []byte("An input two directories down.\n-- in/do/a --\nx\n-- properties --\nfirst-row-empty\n"), "state first-row-empty two directories down")
	r = s.update("hyp-unsettled-none")
	s.passes(r)
	s.contains(r, "the hypothesis first-row-empty can't be evaluated yet: "+none+", and grid/one and x/y/a, which it would classify, are inputs no go test runs over, since no go registry has a test over testdata/grid/ and testdata/x/y/. Register a test over each corpus, or run the update that writes its registry"+later)
	// One below the directory of a corpus a test runs over is no input of
	// that corpus: the run refuses the directory it is in as it lists the
	// corpus, and no check runs.
	s.write("testdata/cells/sub/a.txtar", []byte("An input below a corpus a test runs over.\n-- in/do/a --\nx\n-- properties --\nfirst-row-empty\n"), "state first-row-empty below a corpus a test runs over")
	below := "testdata/cells/sub is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\n    Move it out of the corpus's directory, or delete it."
	for _, r := range []result{s.update("hyp-unsettled-none"), s.normal("hyp-unsettled-none")} {
		s.fails(r, below)
		s.lacks(r, "first-row-empty", "checks")
	}
	s.done()
}

// TestChecksListCorpora: the corpus checks list the inputs of each corpus
// they read as the run does. A file that is no archive in testdata/rows/,
// which only ./b's count tests, fails each check of the root package in an
// update, where the root-package check doesn't run, though no test of the
// package runs over the corpus, and so does a symbolic link in place of
// that directory in a normal run. One in testdata/grid/, a corpus no test
// runs over, fails a hypothesis that looks there for an input that states
// its property, and so does a directory there.
func TestChecksListCorpora(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses-shared")
	s.write("testdata/rows/two.txtar", []byte("Two rows, and the input states rowed.\n-- in/rows/r1 --\n1\n-- in/rows/r2 --\n2\n-- properties --\nrowed\n"), "a corpus only ./b tests")
	s.passes(s.run("b", "hyp-b-rows", true))
	s.passes(s.update("hyp-unsettled"))
	const notes = "testdata/%s/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't"
	const fix = "\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it."
	s.write("testdata/rows/notes.md", []byte("Notes.\n"), "a file that is no archive, in a corpus only ./b tests")
	before := s.snapshot()
	s.fails(s.update("hyp-unsettled"), "the hypothesis rowed can't read its hypercases: "+fmt.Sprintf(notes, "rows")+". No check runs, and an update writes no findings."+fix)
	s.unchanged(before)
	s.remove("testdata/rows/notes.md", "the file removed again")

	// A symbolic link in place of the corpus's directory: an update's walk
	// of testdata/ refuses it before anything runs, and a normal run's
	// checks list nothing through it.
	before = s.snapshot()
	s.link("testdata/rows", "")
	s.fails(s.update("hyp-unsettled"), "testdata/ holds no symbolic links: testdata/rows is one, so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 go test ./... again.")
	s.fails(s.normal("hyp-unsettled"), "the hypothesis rowed can't read its hypercases: testdata/ holds no symbolic links: testdata/rows is one. No check runs, and an update writes no findings.\nRemove it, or replace it with a copy of what it names, if it names anything.")
	s.unlink("testdata/rows")
	s.unchanged(before)

	s.write("testdata/grid/one.txtar", []byte("An input of a corpus no test runs over.\n-- in/do/a --\nx\n"), "a corpus no test runs over")
	s.write("testdata/grid/notes.md", []byte("Notes.\n"), "a file that is no archive, in a corpus no test runs over")
	s.fails(s.update("hyp-unsettled-none"), "the hypothesis first-row-empty can't read the inputs no go test runs over: "+fmt.Sprintf(notes, "grid")+". An update writes no findings."+fix)
	s.remove("testdata/grid/notes.md", "the file removed again")

	// So does a directory with archives in it, in such a corpus's
	// directory, which the run refuses once a registry declares the
	// corpus.
	s.write("testdata/grid/sub/two.txtar", []byte("An input below a corpus no test runs over.\n-- in/do/a --\nx\n"), "a directory with an archive, in a corpus no test runs over")
	s.fails(s.update("hyp-unsettled-none"), "the hypothesis first-row-empty can't read the inputs no go test runs over: testdata/grid/sub is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory. An update writes no findings.\nMove it out of the corpus's directory, or delete it.")
	s.done()
}

// TestHypothesisShared: ./b registers circular and a hypothesis over it,
// loops, with no predicate, beside the root package's circular, which has
// one. The root-package check refuses a second predicate for the
// property, in ./b, and the property registered with another description.
// Where looped, which the root package owns, fails on a base, ./b skips
// the variant, and its hypothesis loops, whose predicate didn't classify it.
func TestHypothesisShared(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses-shared")
	s.passes(s.update("hyp"))
	s.passes(s.run("b", "hyp-b-stated", true))
	s.passes(s.normal("hyp"))
	s.passes(s.run("b", "hyp-b-predicate", true))
	// Where a perturbation ./b doesn't own fails on a base, ./b skips the
	// variants, and skips its hypothesis, whose predicate didn't classify
	// them, rather than fail for what the owner reports.
	r := s.run("b", "hyp-b-looped-fails", false)
	s.passes(r)
	s.contains(r,
		"--- SKIP: TestCorpus/checks/loops",
		"the hypothesis loops classifies inputs by its predicate, and the hypercases of cells/twice/perturbation/looped/go didn't run, so the predicate didn't classify them. A run that runs every hypercase evaluates it.")
	loops := s.read("testdata/hypercase/go/b/checks/loops.txt")
	r = s.run("b", "hyp-b-looped-fails", true)
	s.passes(r)
	s.contains(r, "--- SKIP: TestCorpus/checks/loops")
	s.same("testdata/hypercase/go/b/checks/loops.txt", loops)
	s.fails(s.normal("hyp"), "the hypothesis circular in . and the hypothesis loops in ./b, each in a go registry, classify inputs by a predicate for the property circular. A corpus root has one predicate per property in each language, so an input's polarity is one fact in each.\nGive the predicate to one hypothesis, and let the others classify by statements.")
	s.passes(s.run("b", "hyp-b-other-description", true))
	s.fails(s.normal("hyp"), "the property circular has two different entries:\n  . in go: \"Some cell refers back to itself, directly or through other cells.\"\n  ./b in go: \"A loop.\"")
	s.done()
}

// otherHypothesisHarness gives r the other language's harness, its test
// file and its registry: the root package's registry, as the update wrote
// it, with r's test file patterns and its root-package check, listing the
// corpus types given and running the suite given, and registering nothing
// else.
func (s *sandbox) otherHypothesisHarness(types []registry.Type, suite registry.Suite, why string) {
	s.t.Helper()
	g, err := registry.Parse(s.read(s.registryOf(lang.Go, ".")))
	if err != nil {
		s.t.Fatal(err)
	}
	g.TestFiles, g.RootPackage = otherTestFiles, true
	g.Properties, g.Types, g.Morphisms, g.Suites, g.Checks = []registry.Property{}, types, []registry.Morphism{}, []registry.Suite{suite}, []registry.Check{}
	s.write("r/"+otherTestFile, []byte("// The other language's harness.\n"), "the test file of the other language's harness")
	s.write(s.registryOf(otherLang, "r"), g.Marshal(), why)
}

// TestHypothesisOtherLanguageVariants: a hypothesis is evaluated on the
// hypercases of its own language's tests, and only those. The other language's
// harness r lists looped over testdata/cells/ too, and runs list over it,
// so each archive has the other language's looped variant, the same as
// this language's, and twice has list's hypercases, which this language's run
// never runs. circular, whose predicate classifies the inputs of its own
// language's hypercases, is evaluated still, and its findings are as they
// were.
func TestHypothesisOtherLanguageVariants(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	findings := s.read(circularFindings)
	g, err := registry.Parse(s.read(s.registryOf(lang.Go, ".")))
	if err != nil {
		t.Fatal(err)
	}
	typ := g.Types[0]
	s.otherHypothesisHarness([]registry.Type{typ}, registry.Suite{
		Name: "list", Description: "Lists the sheet's values.", Consumes: typ.Type,
		Corpora: []string{"cells"}, Paths: []registry.Path{{Corpus: "cells", Morphisms: []string{}}},
		Probe: new(false), Outputs: []registry.Output{},
	}, "the registry the other language's update writes for its harness: its looped, over testdata/cells/, and list, which runs over it")
	list, looped := archive.NewTestID("list", otherLang), archive.PerturbationID("looped", otherLang)
	entries, err := os.ReadDir(s.path("testdata/cells"))
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		s.edit(path.Join("testdata/cells", e.Name()), "the other language's looped variant, as this language's looped makes it", func(a *archive.Archive) {
			for _, sec := range a.Sections {
				m, err := archive.ParseMember(sec.Name)
				if err != nil {
					t.Fatal(err)
				}
				switch {
				case m.Input() != archive.PerturbationID("looped", lang.Go):
				case m.Top() == archive.In:
					a.Sections = append(a.Sections, archive.Section{Name: looped.In(m.Path()).String(), Data: sec.Data})
				case m.Top() == archive.Delete || m.Top() == archive.Declined:
					a.Sections = append(a.Sections, archive.Section{Name: looped.Section(m.Top()).String(), Data: sec.Data})
				}
			}
			*a = *a.Place()
		})
	}
	s.edit(twiceSheet, "list's outcomes on the base and on the other language's looped variant", func(a *archive.Archive) {
		set(archive.InputID{}.Out(list, archive.OutcomeFile).String(), "passed\n")(a)
		set(looped.Out(list, archive.OutcomeFile).String(), "passed\n")(a)
		*a = *a.Place()
	})
	for _, r := range []result{s.normal("hyp"), s.update("hyp")} {
		s.passes(r)
		s.contains(r, "--- PASS: TestCorpus/checks/circular\n")
	}
	s.same(circularFindings, findings)
	s.done()
}

// TestHypothesisOtherLanguageCorpus: a corpus that only the other
// language's tests run over has no hypercase of this language's tests, so a
// hypothesis looks there for inputs that state its property. The other
// language's harness r runs tally over testdata/grid/, and no test of this
// language runs over it. While grid/one states nothing, first-row-empty
// classifies no input, and no registry yet to be written can change that,
// so it fails, and names testdata/grid/. Once grid/one states
// first-row-empty, it is an input the hypothesis would classify that no
// test of its language runs over: the update skips the hypothesis, and a
// normal run fails on it. A directory in testdata/grid/ fails the
// hypothesis as it reads its hypercases, the other language's among them,
// before it looks there for inputs.
func TestHypothesisOtherLanguageCorpus(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	const one = "testdata/grid/one.txtar"
	tally := archive.NewTestID("tally", otherLang)
	// The other language's registry gives a raw input the path of its own
	// raw input type.
	s.otherHypothesisHarness([]registry.Type{}, registry.Suite{
		Name: "tally", Description: "Tallies an input of testdata/grid/.", Consumes: registry.TypeName{Spelling: registry.RawInput, Path: "hypercase::archive::fs::View"},
		Corpora: []string{"grid"}, Paths: []registry.Path{{Corpus: "grid", Morphisms: []string{}}},
		Probe: new(false), Outputs: []registry.Output{},
	}, "the registry the other language's update writes for its harness: tally, over testdata/grid/")
	s.writeMerged(one, []byte(fmt.Sprintf("An input of a corpus only the other language's tests run over.\n-- in/do/a --\nx\n-- %s --\npassed\n", archive.InputID{}.Out(tally, archive.OutcomeFile))), "a corpus only the other language's tally runs over")
	none := "it classifies no input as P or anti-P for first-row-empty, so it predicts nothing"
	s.fails(s.update("hyp-classifies-none"), "the hypothesis first-row-empty fails: "+none+". State the property in the properties section of an input a go test runs over, or give the hypothesis a predicate: no go registry has a test over testdata/grid/, so its archives are inputs no go test runs over.\nAn update writes no findings.")
	s.edit(one, "state first-row-empty", func(a *archive.Archive) {
		set(archive.InputID{}.Section(archive.Properties).String(), "first-row-empty\n")(a)
		*a = *a.Place()
	})
	grid := none + ", and grid/one, which it would classify, is an input no go test runs over, since no go registry has a test over testdata/grid/. Register a test over the corpus, or run the update that writes its registry"
	r := s.update("hyp-classifies-none")
	s.passes(r)
	s.contains(r, "--- SKIP: TestCorpus/checks/first-row-empty", "the hypothesis first-row-empty can't be evaluated yet: "+grid+".\nThe module's update runs packages at once")
	s.fails(s.normal("hyp-classifies-none"), "the hypothesis first-row-empty fails: "+grid+".\nAn update writes no findings.")
	s.write("testdata/grid/sub/two.txtar", []byte("An input below a corpus only the other language's tests run over.\n-- in/do/a --\nx\n"), "a directory with an archive, in a corpus only the other language's tally runs over")
	s.fails(s.update("hyp-classifies-none"), "the hypothesis first-row-empty can't read its hypercases: testdata/grid/sub is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory. No check runs, and an update writes no findings.\nMove it out of the corpus's directory, or delete it.")
	s.done()
}

// TestHypothesisOtherLanguageTest: a hypothesis predicts the outcomes of
// its own language's tests. circular predicts calc, which only the other
// language's harness r runs, over testdata/cells/, so no hypercase of this
// language's tests is of calc. The prediction fails a normal run, and an
// update skips the hypothesis, each saying no hypercase of this language is of
// calc.
func TestHypothesisOtherLanguageTest(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "hypotheses")
	s.passes(s.update("hyp"))
	findings := s.read(circularFindings)
	g, err := registry.Parse(s.read(s.registryOf(lang.Go, ".")))
	if err != nil {
		t.Fatal(err)
	}
	typ := g.Types[0]
	typ.Perturbations = []registry.Perturbation{}
	s.otherHypothesisHarness([]registry.Type{typ}, registry.Suite{
		Name: "calc", Description: "Calculates the sheet's values.", Consumes: typ.Type,
		Corpora: []string{"cells"}, Paths: []registry.Path{{Corpus: "cells", Morphisms: []string{}}},
		Probe: new(false), Outputs: []registry.Output{},
	}, "the registry the other language's update writes for its harness: calc, over testdata/cells/")
	refused := "it predicts the outcomes of calc, and no go hypercase under the corpus root is of a test of that name"
	s.fails(s.normal("hyp-unknown-test"), "the hypothesis circular fails: "+refused+".\nAn update writes no findings.")
	r := s.update("hyp-unknown-test")
	s.passes(r)
	s.contains(r, "--- SKIP: TestCorpus/checks/circular", "the hypothesis circular can't be evaluated yet: "+refused+".\nThe module's update runs packages at once")
	s.same(circularFindings, findings)
	s.done()
}
