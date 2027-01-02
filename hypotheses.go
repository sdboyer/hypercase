package hypercase

import (
	"errors"
	"fmt"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
)

// A Hypothesis is a claim that relates many runs: it names a property,
// classifies every input under the corpus root by it, and predicts, test
// by test, the outcome of the hypercases of inputs that have it and of those
// that don't. The package that registers it, with [Register] or [Own],
// owns it, and [Test] evaluates it as the subtest checks/<Name>, once the
// package's hypercases have run, as it runs a corpus check.
//
// An input's polarity for the property comes from two sources: what its
// archive states in its properties section, and the hypothesis's
// Predicate. Where both classify an input and disagree, the hypothesis
// fails. An input neither classifies is unclassified.
//
// Its findings are a golden, checks/<Name>.txt in the package's harness
// directory, as a corpus check's are: one line for each input, its
// polarity and where it came from, and one for each hypercase that breaks a
// prediction, each a violation.
type Hypothesis struct {
	// Name names the hypothesis, and its findings' file, under the naming
	// rule. It is unique among the package's corpus checks and
	// hypotheses, whose findings share checks/ in the package's harness
	// directory.
	Name string
	// Description says what the hypothesis claims. It is required.
	Description string
	// Property is the property the hypothesis classifies inputs by. The
	// package registers it.
	Property decl.Property
	// Predicate, when set, classifies each input by its value of the
	// type it consumes. A corpus root has at most one predicate per
	// property.
	Predicate AnyPredicate
	// Predictions are the hypothesis's predictions, one per test.
	Predictions []Prediction
}

// A Polarity is an input's polarity for a property, a fact about the
// input: it has the property, it has its opposite, or no prediction can be
// made from it.
type Polarity int

const (
	// P is the polarity of an input that has the property.
	P Polarity = iota + 1
	// AntiP is the polarity of an input that has the property's opposite.
	AntiP
	// Neither is the polarity of an input from which no prediction about
	// the property can be made.
	Neither
)

// String names the polarity, as findings do: P, anti-P or neither.
func (p Polarity) String() string {
	switch p {
	case P:
		return "P"
	case AntiP:
		return "anti-P"
	case Neither:
		return "neither"
	}
	return fmt.Sprintf("Polarity(%d)", int(p))
}

// A Predicate classifies inputs for a hypothesis's property from their
// values of the type In: a format's type, or a type a morphism reaches, such
// as a parsed sheet. Its answer follows what the morphisms on its path
// made of the input, so each polarity it gives names those morphisms.
// Where the input stops before In, the predicate classifies nothing.
type Predicate[In any] struct {
	// Description says how the predicate classifies an input. It is
	// required.
	Description string
	// Classify gives the input's polarity, from its value of In, which it
	// doesn't change. An error, or a panic, fails the hypothesis, and an
	// update then writes no findings for it.
	Classify func(in In) (Polarity, error)
}

// AnyPredicate is a [Predicate] of any type.
type AnyPredicate interface {
	predicate() *predicate
}

// predicate is a Predicate with its type erased.
type predicate struct {
	description string
	consumes    reflect.Type
	classify    func(in any) (Polarity, error)
}

func (p Predicate[In]) predicate() *predicate {
	e := &predicate{description: p.Description, consumes: reflect.TypeFor[In]()}
	if p.Classify != nil {
		classify := p.Classify
		e.classify = func(in any) (Polarity, error) { return classify(in.(In)) }
	}
	return e
}

// A Prediction is what a hypothesis predicts of one test's hypercases. An
// outcome is written as an outcome file's lines joined by a semicolon and
// a space, with no reads line: passed; codes S201, or stopped resolve. A
// hypercase meets it when its committed outcome has exactly that state, detail
// and codes.
type Prediction struct {
	// Test names the test.
	Test string
	// P is the outcome of the hypercase of each input whose polarity is P, or
	// "" to predict nothing of it.
	P string
	// AntiP is the outcome of the hypercase of each input whose polarity is
	// anti-P, or "" to predict nothing of it.
	AntiP string
	// SameOutcome predicts that, over each pair, a base and one of its
	// variants, one P and the other anti-P, the two hypercases have the same
	// outcome: the same state, detail and codes.
	SameOutcome bool
}

// hypothesis is a registered Hypothesis.
type hypothesis struct {
	name, description string
	property          decl.Property
	predicate         *predicate // nil for none
	predictions       []prediction
}

// prediction is a registered Prediction, its outcomes parsed.
type prediction struct {
	test        string
	p, antiP    *archive.Outcome // nil for none
	sameOutcome bool
}

// parsePredicted reads a prediction's outcome, written as an outcome's
// Line, less its reads.
func parsePredicted(s string) (*archive.Outcome, error) {
	o, err := archive.ParseOutcome([]byte(strings.ReplaceAll(s, "; ", "\n") + "\n"))
	if err != nil {
		return nil, err
	}
	if len(o.Reads) > 0 {
		return nil, fmt.Errorf("it predicts the flaws the test reads, %s, and a prediction is of the state, detail and codes alone", strings.Join(o.Reads, " "))
	}
	return &o, nil
}

// sameOutcome reports whether two outcomes have the same state, detail and
// codes, which is all a prediction compares.
func sameOutcome(a, b archive.Outcome) bool {
	return a.State == b.State && a.Detail == b.Detail && slices.Equal(a.Codes, b.Codes)
}

// predicted is an outcome as a finding quotes it: its Line, less its
// reads.
func predicted(o archive.Outcome) string {
	o.Reads = nil
	return o.Line()
}

func (r *registrations) addProperty(p decl.Property) {
	if !validName(p.Name) {
		refuse(fmt.Sprintf("the property name %q breaks the naming rule: %s. Rename the property.", p.Name, nameRule))
	}
	for _, o := range r.properties {
		if o.Name == p.Name {
			refuse(fmt.Sprintf("two properties are named %s. Register each property once.", p.Name))
		}
	}
	r.properties = append(r.properties, p)
}

// addHypothesis registers a hypothesis the package owns, as a corpus
// check whose findings the framework computes.
func (r *registrations) addHypothesis(h Hypothesis) {
	switch {
	case !validName(h.Name):
		refuse(fmt.Sprintf("the hypothesis name %q breaks the naming rule: %s. Rename the hypothesis.", h.Name, nameRule))
	case h.Property.Name == "":
		refuse(fmt.Sprintf("the hypothesis %s names no property. Give it the decl.Property it classifies inputs by.", h.Name))
	case len(h.Predictions) == 0:
		refuse(fmt.Sprintf("the hypothesis %s has no predictions, so it predicts nothing. Give it a Prediction for each test it makes a claim about.", h.Name))
	}
	e := &hypothesis{name: h.Name, description: h.Description, property: h.Property}
	if h.Predicate != nil {
		e.predicate = h.Predicate.predicate()
		if e.predicate.classify == nil {
			refuse(fmt.Sprintf("the hypothesis %s's predicate has no Classify. Give it the function that gives an input's polarity.", h.Name))
		}
	}
	for _, p := range h.Predictions {
		what := fmt.Sprintf("the hypothesis %s's prediction of %s", h.Name, p.Test)
		switch {
		case !validName(p.Test):
			refuse(fmt.Sprintf("the hypothesis %s has a prediction whose test, %q, is no test's name, which is %s. Name the test.", h.Name, p.Test, nameRule))
		case slices.ContainsFunc(e.predictions, func(o prediction) bool { return o.test == p.Test }):
			refuse(fmt.Sprintf("the hypothesis %s has two predictions of %s. Give it one Prediction per test, with all it predicts of that test's hypercases.", h.Name, p.Test))
		case p.P == "" && p.AntiP == "" && !p.SameOutcome:
			refuse(fmt.Sprintf("%s predicts nothing. Give it the outcome of a P input's hypercase, of an anti-P input's, or SameOutcome.", what))
		}
		ep := prediction{test: p.Test, sameOutcome: p.SameOutcome}
		for _, o := range []struct {
			text, which string
			into        **archive.Outcome
		}{{p.P, "P", &ep.p}, {p.AntiP, "AntiP", &ep.antiP}} {
			if o.text == "" {
				continue
			}
			parsed, err := parsePredicted(o.text)
			if err != nil {
				refuse(fmt.Sprintf("%s has the %s outcome %q, which is no outcome: %v. Write it as an outcome file's lines joined by \"; \", with no reads line, such as passed; codes S201.", what, o.which, o.text, err))
			}
			*o.into = parsed
		}
		if ep.sameOutcome && ep.p != nil && ep.antiP != nil && !sameOutcome(*ep.p, *ep.antiP) {
			refuse(fmt.Sprintf("%s predicts %q of a P input's hypercase and %q of an anti-P input's, and SameOutcome, which contradicts them on every pair. Drop SameOutcome, or predict one outcome of both.", what, p.P, p.AntiP))
		}
		e.predictions = append(e.predictions, ep)
	}
	r.checkCheckName(h.Name, "hypothesis")
	if e.predicate != nil {
		for _, o := range r.checks {
			if o.hypothesis != nil && o.hypothesis.predicate != nil && o.hypothesis.property.Name == e.property.Name {
				refuse(fmt.Sprintf("the hypotheses %s and %s both classify inputs by a predicate for the property %s. A corpus root has one predicate per property, so an input's polarity is one fact: give the predicate to one hypothesis, and let the other classify by statements.", o.Name, h.Name, e.property.Name))
			}
		}
	}
	r.checks = append(r.checks, Check{Name: h.Name, Description: h.Description, hypothesis: e})
}

// checkHypothesisRelations checks what relates each hypothesis to the
// package's other registrations, once initialization is over: its
// property is one the package registers, as it registers it.
func (r *runner) checkHypothesisRelations(t *testing.T) bool {
	t.Helper()
	ok := true
	for _, c := range r.checks {
		h := c.hypothesis
		if h == nil {
			continue
		}
		i := slices.IndexFunc(r.properties, func(p decl.Property) bool { return p.Name == h.property.Name })
		switch {
		case i < 0:
			t.Errorf("the hypothesis %s classifies inputs by the property %s, and the package registers no property of that name.\nRegister the property.", h.name, h.property.Name)
			ok = false
		case r.properties[i] != h.property:
			t.Errorf("the hypothesis %s classifies inputs by a property named %s, which the package registers with another description.\nKeep one declaration of %s, with one description: register it, and give it to the hypothesis.", h.name, h.property.Name, h.property.Name)
			ok = false
		}
	}
	return ok
}

// A classification is what one source said of an input: its polarity, or,
// from a predicate, where the input stopped before it, or how it failed.
type classification struct {
	dir      string   // the directory of the input's corpus, under testdata/
	polarity Polarity // 0 for none
	stopped  string   // the morphism where the input stopped before the predicate
	failed   string   // how the predicate failed
}

// classify runs the predicate of each of the package's hypotheses that
// reaches the input, on the value the input's hypercases read, once they have
// run, and records what it said.
func (r *runner) classify(c *anInput) {
	if c.state == nil {
		return
	}
	for _, h := range c.state.plan.predicates {
		got := classification{dir: c.state.plan.root.dir}
		v, _, stop := c.state.stage(h.predicate.consumes)
		if stop != nil {
			got.stopped = stop.failed
		} else {
			var pol Polarity
			var err error
			p := call(func(*called) { pol, err = h.predicate.classify(v) })
			switch {
			case p.panicked:
				got.failed = fmt.Sprintf("panicked: %v", p.panicValue)
			case err != nil:
				got.failed = "failed: " + err.Error()
			case pol != P && pol != AntiP && pol != Neither:
				got.failed = fmt.Sprintf("gave %s, which is no polarity: P, AntiP or Neither", pol)
			default:
				got.polarity = pol
			}
		}
		r.mu.Lock()
		if r.classified[h.name] == nil {
			r.classified[h.name] = map[string]classification{}
		}
		r.classified[h.name][c.name] = got
		r.mu.Unlock()
	}
}

// A hypothesisInput is what a hypothesis knows of one input under the corpus
// root: its hypercases, by test, and its polarity.
type hypothesisInput struct {
	name       string // <corpus>/<archive>, then /<input> for a variant
	corpus     string
	base       string // the name of its base, for a variant; "" for a base
	stated     Polarity
	pred       *classification // nil where no predicate reaches the input
	path       []string        // the predicate's morphisms, nearest it first
	hypercases map[archive.TestID]Hypercase
	pol        Polarity
	sources    string // where pol came from, as a finding says
}

// evaluateHypothesis classifies every input of hypercases, the hypercases of this
// language's tests, and gives the hypothesis's findings: a line for each input,
// its polarity and where it came from, and one for each violated prediction. An
// input whose subtest ended before the predicate, a predicate's failure, a
// disagreement between the sources, a prediction of a test no hypercase is of or of
// a stopped morphism on none of the test's paths, and a hypothesis that
// classifies no input P or anti-P, are errors. The error is an *unsettledError
// when a registry yet to be written may settle every fault it names: one of a
// test the package doesn't register, or one that an input of no hypercase may change
// by becoming a hypercase. uncovered gives the corpus directories whose archives are
// inputs of none of hypercases, and the inputs there that state a property, as
// uncoveredCorpora does.
func (r *runner) evaluateHypothesis(h *hypothesis, hypercases []Hypercase, uncovered func(property string) (dirs []string, stating []uncoveredInput, err error)) ([]string, error) {
	var inputs []*hypothesisInput
	byName := map[string]*hypothesisInput{}
	var ended []string // the inputs whose subtests ran and ended before the predicate
	tests := map[archive.TestID][]Hypercase{}
	for _, c := range hypercases {
		name := c.inputName()
		in := byName[name]
		if in == nil {
			in = &hypothesisInput{name: name, corpus: c.Corpus, hypercases: map[archive.TestID]Hypercase{}}
			if !c.Input.IsBase() {
				in.base = archive.NewHypercaseID(c.Corpus, c.Archive, archive.InputID{}, archive.TestID{}).String()
			}
			for _, st := range c.stated {
				if st.Property == h.property.Name {
					in.stated = P
					if st.Anti {
						in.stated = AntiP
					}
				}
			}
			if h.predicate != nil {
				for _, p := range r.predicatePaths[h.name] {
					if p.Corpus == c.Corpus {
						in.path = p.Morphisms
						if got, ok := r.classified[h.name][name]; ok {
							in.pred = &got
						} else {
							ended = append(ended, name)
						}
					}
				}
			}
			byName[name] = in
			inputs = append(inputs, in)
		}
		in.hypercases[c.Test] = c
		tests[c.Test] = append(tests[c.Test], c)
	}
	switch len(ended) {
	case 0:
	case 1:
		return nil, fmt.Errorf("the predicate didn't classify %s: its subtest ran, and ended before the predicate could. Fix what the subtest reports", ended[0])
	default:
		return nil, fmt.Errorf("the predicate didn't classify %s: their subtests ran, and ended before the predicate could. Fix what the subtests report", andList(ended))
	}

	var disagree, failed []string
	classified := false
	for _, in := range inputs {
		by := "by the predicate" + through(in.path)
		switch {
		case in.pred != nil && in.pred.failed != "":
			failed = append(failed, fmt.Sprintf("on %s, the predicate%s %s", in.name, through(in.path), in.pred.failed))
		case in.stated != 0 && in.pred != nil && in.pred.polarity != 0 && in.pred.polarity != in.stated:
			disagree = append(disagree, fmt.Sprintf("%s states %s, and the predicate%s says %s", in.name, statedText(in.stated, h.property.Name), through(in.path), in.pred.polarity))
		case in.stated != 0 && in.pred != nil && in.pred.polarity != 0:
			in.pol, in.sources = in.stated, "stated and "+by
		case in.stated != 0:
			in.pol, in.sources = in.stated, "stated"
		case in.pred != nil && in.pred.polarity != 0:
			in.pol, in.sources = in.pred.polarity, by
		}
		classified = classified || in.pol == P || in.pol == AntiP
	}
	switch {
	case len(failed) > 0:
		return nil, fmt.Errorf("its predicate can't classify every input:\n  %s", indent(strings.Join(failed, "\n"), "  "))
	case len(disagree) > 0:
		return nil, fmt.Errorf("its sources disagree:\n  %s\nA statement and the predicate are two ways of knowing one fact about an input. Fix the code on the predicate's path, the predicate, or the statement", indent(strings.Join(disagree, "\n"), "  "))
	}

	// What the registries give can be stale in an update, which runs the
	// module's packages at once: another package may not have written its
	// registry yet. So a fault is unsettled where it rests on a test the
	// package doesn't register, whose hypercases, paths and inputs another
	// package's update may write. One that rests on the package's own
	// tests is final, since the package wrote its registry before its
	// checks run.
	var faults []hypothesisFault
	var unknown []string
	ownUnknown := false
	for _, p := range h.predictions {
		own := r.registers(p.test)
		cs, ok := tests[testID(p.test)]
		if !ok {
			unknown = append(unknown, p.test)
			ownUnknown = ownUnknown || own
			continue
		}
		for _, o := range []*archive.Outcome{p.p, p.antiP} {
			if o == nil || o.State != archive.Stopped || slices.ContainsFunc(cs, func(c Hypercase) bool { return slices.Contains(c.Path, archive.NewTestID(o.Detail, c.Test.Lang())) }) {
				continue
			}
			f := hypothesisFault{fmt.Sprintf("it predicts %q of %s, and %s is on none of %s's paths", predicted(*o), p.test, o.Detail, p.test), !own}
			if !slices.Contains(faults, f) {
				faults = append(faults, f)
			}
		}
	}
	switch len(unknown) {
	case 0:
	case 1:
		faults = append([]hypothesisFault{{fmt.Sprintf("it predicts the outcomes of %s, and no %s hypercase under the corpus root is of a test of that name", unknown[0], lang.Go), !ownUnknown}}, faults...)
	default:
		faults = append([]hypothesisFault{{fmt.Sprintf("it predicts the outcomes of %s, and no %s hypercase under the corpus root is of a test of those names", andList(unknown), lang.Go), !ownUnknown}}, faults...)
	}
	// An input exists here only as hypercases, the hypercases of this language's
	// tests. Where an input of none of them would be classified P or
	// anti-P, by a statement in its archive or by the predicate, which ran
	// on it, another package's registry of this language, missing or
	// stale, may yet make it a hypercase. One the hypothesis wouldn't classify
	// can't change what it classifies.
	if !classified {
		dirs, stating, err := uncovered(h.property.Name)
		if err != nil {
			return nil, err
		}
		would := stating
		for name, got := range r.classified[h.name] {
			if _, ok := byName[name]; !ok && (got.polarity == P || got.polarity == AntiP) {
				would = append(would, uncoveredInput{got.dir, name})
			}
		}
		slices.SortFunc(would, func(a, b uncoveredInput) int { return strings.Compare(a.name, b.name) })
		would = slices.CompactFunc(would, func(a, b uncoveredInput) bool { return a.name == b.name })
		var wouldNames []string
		for _, in := range would {
			wouldNames = append(wouldNames, in.name)
		}
		// The directories named are those of the inputs it would classify,
		// where there are some, and otherwise all of them.
		var names []string
		for _, d := range dirs {
			if len(would) == 0 || slices.ContainsFunc(would, func(in uncoveredInput) bool { return in.dir == d }) {
				names = append(names, "testdata/"+d+"/")
			}
		}
		state := "State the property in some input's properties section"
		if len(dirs) > 0 {
			state = fmt.Sprintf("State the property in the properties section of an input a %s test runs over", lang.Go)
		}
		if h.predicate == nil {
			state += ", or give the hypothesis a predicate"
		}
		text := fmt.Sprintf("it classifies no input as P or anti-P for %s, so it predicts nothing", h.property.Name)
		switch {
		case len(would) > 0:
			inputs, corpus := "is an input", "the corpus"
			if len(would) > 1 {
				inputs = "are inputs"
			}
			if len(names) > 1 {
				corpus = "each corpus"
			}
			text += fmt.Sprintf(", and %s, which it would classify, %s no %s test runs over", andList(wouldNames), inputs, lang.Go)
			if len(names) > 0 {
				text += fmt.Sprintf(", since no %s registry has a test over %s", lang.Go, andList(names))
			}
			text += ". Register a test over " + corpus + ", or run the update that writes its registry"
		case len(dirs) > 0:
			text += fmt.Sprintf(". %s: no %s registry has a test over %s, so %s inputs no %s test runs over", state, lang.Go, andList(names), itsTheir(len(dirs)), lang.Go)
		default:
			text += ". " + state
		}
		faults = append(faults, hypothesisFault{text, len(would) > 0})
	}
	if len(faults) > 0 {
		e := &unsettledError{}
		settled := false
		for _, f := range faults {
			e.clauses = append(e.clauses, f.text)
			settled = settled || !f.unsettled
		}
		if settled {
			return nil, errors.New(e.Error())
		}
		return nil, e
	}

	var findings []string
	for _, in := range inputs {
		findings = append(findings, "polarity "+in.name+": "+polarityText(in))
	}
	for _, p := range h.predictions {
		for _, in := range inputs {
			c, ok := in.hypercases[testID(p.test)]
			if !ok {
				continue
			}
			want := p.p
			if in.pol == AntiP {
				want = p.antiP
			}
			if want != nil && (in.pol == P || in.pol == AntiP) && !meets(c, *want) {
				findings = append(findings, fmt.Sprintf("violation %s %s: predicted %q for %s, %s; committed %s%s", in.name, p.test, predicted(*want), in.pol, in.sources, committed(c), gapNote(in, c)))
			}
			if !p.sameOutcome || in.base == "" {
				continue
			}
			base := byName[in.base]
			if base == nil || !opposite(base.pol, in.pol) {
				continue
			}
			bc, ok := base.hypercases[testID(p.test)]
			if !ok || (bc.Outcome.State != "" && c.Outcome.State != "" && sameOutcome(bc.Outcome, c.Outcome)) {
				continue
			}
			findings = append(findings, fmt.Sprintf("violation %s %s: predicted the base's outcome over a pair, the base %s, %s, and this input %s, %s; the base committed %s, and this input %s%s", in.name, p.test, base.pol, base.sources, in.pol, in.sources, committed(bc), committed(c), gapNote(base, bc)+gapNote(in, c)))
		}
	}
	return findings, nil
}

// polarityText is an input's polarity, and where it came from, as its
// line of findings gives them.
func polarityText(in *hypothesisInput) string {
	s := "unclassified"
	if in.pol != 0 {
		s = in.pol.String() + ", " + in.sources
	}
	if in.pred != nil && in.pred.stopped != "" {
		s += "; the input stopped at " + in.pred.stopped + " before the predicate"
		if c, ok := in.hypercases[testID(in.pred.stopped)]; ok {
			switch {
			case c.Gap != "":
				s += " (known gap: " + in.name + " " + in.pred.stopped + ")"
			case c.VariantGap != "":
				s += " (known gap: " + in.name + ")"
			}
		}
	}
	return s
}

// statedText is what an input's properties section states, as its line
// is written.
func statedText(p Polarity, property string) string {
	return archive.Statement{Property: property, Anti: p == AntiP}.String()
}

// through names the morphisms a predicate's answer followed, nearest the
// predicate first as a registry records them, in the order the morphisms
// run: " through import, then parse". It is "" for a predicate over its
// format.
func through(morphisms []string) string {
	if len(morphisms) == 0 {
		return ""
	}
	order := slices.Clone(morphisms)
	slices.Reverse(order)
	return " through " + strings.Join(order, ", then ")
}

// opposite reports whether two polarities make a pair: one P and the
// other anti-P.
func opposite(a, b Polarity) bool {
	return (a == P && b == AntiP) || (a == AntiP && b == P)
}

// meets reports whether a hypercase's committed outcome is the predicted one.
// A hypercase with no outcome file meets no prediction.
func meets(c Hypercase, want archive.Outcome) bool {
	return c.Outcome.State != "" && sameOutcome(c.Outcome, want)
}

// committed is a hypercase's committed outcome as a finding quotes it.
func committed(c Hypercase) string {
	if c.Outcome.State == "" {
		return "no outcome"
	}
	return fmt.Sprintf("%q", predicted(c.Outcome))
}

// gapNote names the known gap behind a hypercase: its own gap; the gap that
// marks its input, a perturbation's variant, by the input's name; or, for
// a hypercase where the input stopped, the gap on the hypercase of the morphism
// where it stopped.
func gapNote(in *hypothesisInput, c Hypercase) string {
	switch {
	case c.Gap != "":
		return " (known gap: " + in.name + " " + c.Test.Name() + ")"
	case c.VariantGap != "":
		return " (known gap: " + in.name + ")"
	case c.Outcome.State == archive.Stopped:
		if l, ok := in.hypercases[archive.NewTestID(c.Outcome.Detail, c.Test.Lang())]; ok && l.Gap != "" {
			return " (known gap: " + in.name + " " + l.Test.Name() + ")"
		}
	}
	return ""
}

// A hypothesisFault is one fault of a hypothesis's evaluation, as a
// clause of its error, and whether another package's update can settle it.
type hypothesisFault struct {
	text      string
	unsettled bool
}

// An unsettledError is a hypothesis's evaluation refused only for faults
// another package's update can settle, each a clause.
type unsettledError struct {
	clauses []string
}

func (e *unsettledError) Error() string {
	return strings.Join(e.clauses, "; ")
}

// registers reports whether the package registers the test of that name.
func (r *runner) registers(test string) bool {
	return slices.ContainsFunc(r.tests, func(t *aTest) bool { return t.name == test })
}

// unrunInputs names the inputs over the corpora a hypothesis's predicate
// reaches whose subtests didn't run, so the predicate didn't classify them.
func (r *runner) unrunInputs(h *hypothesis, hypercases []Hypercase) []string {
	if h.predicate == nil {
		return nil
	}
	var missing []string
	seen := map[string]bool{}
	for _, c := range hypercases {
		name := c.inputName()
		if seen[name] {
			continue
		}
		seen[name] = true
		if !slices.ContainsFunc(r.predicatePaths[h.name], func(p registry.Path) bool { return p.Corpus == c.Corpus }) {
			continue
		}
		if !r.ran[name] {
			missing = append(missing, name)
		}
	}
	return missing
}

// entry is the hypothesis as its package's registry records it.
func (h *hypothesis) entry(r *runner) *registry.Hypothesis {
	e := &registry.Hypothesis{Property: h.property.Name, Predictions: []registry.Prediction{}}
	if p := h.predicate; p != nil {
		e.Predicate = &registry.Predicate{
			Description: p.description,
			Consumes:    typeName(p.consumes),
			Corpora:     r.predicateCorpora[h.name],
			Paths:       r.predicatePaths[h.name],
		}
	}
	for _, p := range h.predictions {
		rp := registry.Prediction{Test: p.test, SameOutcome: p.sameOutcome}
		if p.p != nil {
			rp.P = predicted(*p.p)
		}
		if p.antiP != nil {
			rp.AntiP = predicted(*p.antiP)
		}
		e.Predictions = append(e.Predictions, rp)
	}
	return e
}

// itsTheir is "its archives are" for one directory, and "their archives
// are" for more.
func itsTheir(n int) string {
	if n == 1 {
		return "its archives are"
	}
	return "their archives are"
}
