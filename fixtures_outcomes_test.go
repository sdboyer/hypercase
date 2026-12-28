package hypercase_test

import (
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"regexp"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/lang"
)

// Step 8's declarations: outcomes, Codes, classifiers and corpus checks.

// steeredCodes is a project's Codes that its inputs steer: an error that
// reads "codes <a>,<b>" has the codes a and b, as written; one that reads
// codes-panic panics; any other has none.
func steeredCodes(err error) []string {
	msg := err.Error()
	if msg == "codes-panic" {
		panic("codes boom")
	}
	if rest, ok := strings.CutPrefix(msg, "codes "); ok {
		return strings.Split(rest, ",")
	}
	return nil
}

var projectCodes = decl.Project{UpdateVar: fixtureUpdate, Codes: steeredCodes, Positions: steeredPositions}

// steeredClassifier is a classifier its inputs steer, through the input
// view's cl/ tree:
//
//	cl/detail  its bytes, less a final newline, are the detail
//	cl/file    names a case's file, whose bytes, trimmed, are the detail
//	cl/err     the detail says whether the run returned an error
//	cl/failed  the detail says whether the test failed
//	cl/error   the classifier fails with what it holds
//	cl/panic   the classifier panics with what it holds
var steeredClassifier = hypercase.Classifier[Script]{
	Name:        "steered",
	Description: "Gives the detail the input's cl/ tree says.",
	Classify: func(in Script, got hypercase.Result) (string, error) {
		read := func(p string) (string, bool) {
			data, err := fs.ReadFile(in, "cl/"+p)
			return strings.TrimSuffix(string(data), "\n"), err == nil
		}
		if s, ok := read("panic"); ok {
			panic(s)
		}
		if s, ok := read("error"); ok {
			return "", errors.New(s)
		}
		if s, ok := read("detail"); ok {
			return s, nil
		}
		if s, ok := read("file"); ok {
			return strings.TrimSpace(string(got.File(s))), nil
		}
		if _, ok := read("err"); ok {
			if got.Err != nil {
				return "saw-error", nil
			}
			return "saw-none", nil
		}
		if _, ok := read("failed"); ok {
			if got.Failed {
				return "saw-failure", nil
			}
			return "saw-pass", nil
		}
		return "", nil
	},
}

func withClassifier(s hypercase.Suite[Script], c hypercase.Classifier[Script]) hypercase.Suite[Script] {
	s.Classifier = c
	return s
}

// classified is echo with a probe and the steered classifier, judging
// its error by circular.
var classified = withClassifier(withJudge(withProbe(echo), circular), steeredClassifier)

// casesCheck lists every case, with what a check reads of it.
var casesCheck = hypercase.Check{
	Name:        "cases",
	Description: "Lists every case, with its outcome, its test's entry, its input's flaws and its files.",
	Run: func(cases []hypercase.Case) ([]string, error) {
		var out []string
		for _, c := range cases {
			name := c.Type + "/" + c.Archive
			if !c.Input.IsBase() {
				name += "/" + c.Input.String()
			}
			outcome := c.Outcome.Line()
			if c.Outcome.State == "" {
				outcome = "no outcome"
			}
			out = append(out, fmt.Sprintf("%s %s: %s; the %s %s of %s; states [%s]; files [%s]",
				name, c.Test, outcome, c.Entry.Kind, c.Entry.Name, c.Entry.Package,
				strings.Join(c.Flaws, " "), strings.Join(slices.Sorted(maps.Keys(c.Files)), " ")))
		}
		return out, nil
	},
}

// steeredCheck is a check whose Run returns what it is given.
func steeredCheck(name string, findings []string, err error) hypercase.Check {
	return hypercase.Check{
		Name:        name,
		Description: "Gives the findings it was declared with.",
		Run:         func([]hypercase.Case) ([]string, error) { return findings, err },
	}
}

var (
	// unsortedCheck gives its findings out of order, and one twice.
	unsortedCheck = steeredCheck("unsorted", []string{"b", "a", "b"}, nil)
	// mutatingCheck changes the cases it reads, which no other check sees.
	// Its name sorts first, so it runs before the others.
	mutatingCheck = hypercase.Check{
		Name:        "alters",
		Description: "Changes the cases it reads, and finds nothing.",
		Run: func(cases []hypercase.Case) ([]string, error) {
			for i := range cases {
				cases[i].Test = archive.NewTestID("changed", lang.Go)
				for p := range cases[i].Files {
					cases[i].Files[p] = nil
				}
			}
			return nil, nil
		},
	}
)

// locatedCheck requires every error.txt to start with the cell it is
// about, as "A1: ". A case a gap marks is excused.
// Each such case is a finding, with its gap, whatever its outcome, so the
// findings record every case's Gap.
var locatedCheck = hypercase.Check{
	Name:        "located",
	Description: "Every case's error starts with the cell it is about, but a known gap's.",
	Run: func(cases []hypercase.Case) ([]string, error) {
		var findings, unlocated []string
		for _, c := range cases {
			name := c.Type + "/" + c.Archive
			if !c.Input.IsBase() {
				name += "/" + c.Input.String()
			}
			name += " " + c.Test.String()
			switch {
			case c.Gap != "":
				findings = append(findings, name+" is a known gap: "+c.Gap)
			case c.Files["error.txt"] != nil && !refLead.Match(c.Files["error.txt"]):
				unlocated = append(unlocated, name)
			}
		}
		if len(unlocated) > 0 {
			return nil, fmt.Errorf("the error.txt of %s starts with no cell", strings.Join(unlocated, ", "))
		}
		return findings, nil
	},
}

var refLead = regexp.MustCompile(`^[A-Z]+[0-9]+: `)

// locatedEcho is echoJudged, and also fails a case whose error starts with
// no cell, which is what located requires of the cases it checks.
var locatedEcho = func() hypercase.Suite[Script] {
	s := echoJudged
	run := s.Run
	s.Run = func(t *hypercase.T, in Script) {
		run(t, in)
		if err := steeredErrOf(t); err != nil && !refLead.MatchString(err.Error()) {
			t.Errorf("the error starts with no cell: %v", err)
		}
	}
	return s
}()

// inputOf names a case's input: its corpus, its archive, and the variant,
// if any.
func inputOf(c hypercase.Case) string {
	name := c.Type + "/" + c.Archive
	if !c.Input.IsBase() {
		name += "/" + c.Input.String()
	}
	return name
}

// pathsCheck lists the path of each test from each corpus, as each of its
// cases gives it, so a case whose path differs from its test's others' adds
// a finding. So does each converter on a case's path that has no case of
// the input, and a nearest converter whose case of the input is built
// through other converters than the rest of the case's path, so it isn't
// the case the case is built through.
var pathsCheck = hypercase.Check{
	Name:        "paths",
	Description: "Lists the converters each test's cases are built through, from each corpus, each converter on a case's path with no case of the input, and each nearest converter whose case is built otherwise.",
	Run: func(cases []hypercase.Case) ([]string, error) {
		paths := map[string][]archive.TestID{} // "<input> <test>" → its case's path
		for _, c := range cases {
			paths[inputOf(c)+" "+c.Test.String()] = c.Path
		}
		show := func(path []archive.TestID) string {
			if len(path) == 0 {
				return "no converter"
			}
			names := make([]string, len(path))
			for i, l := range path {
				names[i] = l.String()
			}
			return strings.Join(names, ", ")
		}
		var findings []string
		for _, c := range cases {
			findings = append(findings, fmt.Sprintf("%s %s: through %s", c.Type, c.Test, show(c.Path)))
			for i, l := range c.Path {
				switch p, ok := paths[inputOf(c)+" "+l.String()]; {
				case !ok:
					findings = append(findings, fmt.Sprintf("%s %s: %s has no case of %s", c.Type, c.Test, l, inputOf(c)))
				case i == 0 && !slices.Equal(p, c.Path[1:]):
					findings = append(findings, fmt.Sprintf("%s %s: %s's case of %s is built through %s, and the case through %s past it", c.Type, c.Test, l, inputOf(c), show(p), show(c.Path[1:])))
				}
			}
		}
		return findings, nil
	},
}

// pathMutatingCheck changes the paths of the cases it reads, which no
// other check sees. Its name sorts before pathsCheck's, so it runs first.
var pathMutatingCheck = hypercase.Check{
	Name:        "alters-paths",
	Description: "Changes the paths of the cases it reads, and finds nothing.",
	Run: func(cases []hypercase.Case) ([]string, error) {
		for i := range cases {
			for j := range cases[i].Path {
				cases[i].Path[j] = archive.NewTestID("changed", lang.Go)
			}
		}
		return nil, nil
	},
}

// pageCheck lists what a page made of evaluate's cases that ran shows. It
// leaves out each case a gap marks, and each case built through a
// converter's case a gap marks: the gap marks the converter's case, and the
// converter's product still reaches the cases past it, which may be built
// on what the gap says is wrong.
var pageCheck = hypercase.Check{
	Name:        "page",
	Description: "Lists what a page of evaluate's cases that ran shows, leaving out each known gap and each case built through one.",
	Run: func(cases []hypercase.Case) ([]string, error) {
		gapped := map[string]bool{} // a case, by its input and its test
		for _, c := range cases {
			if c.Gap != "" {
				gapped[inputOf(c)+" "+c.Test.String()] = true
			}
		}
		var findings []string
		for _, c := range cases {
			if ran := c.Outcome.State == archive.Passed || c.Outcome.State == archive.Failed; c.Test.Name() != "evaluate" || !ran {
				continue
			}
			var through []string
			for _, l := range c.Path {
				if gapped[inputOf(c)+" "+l.String()] {
					through = append(through, l.String())
				}
			}
			switch {
			case c.Gap != "":
				findings = append(findings, inputOf(c)+": left out, a known gap")
			case len(through) > 0:
				findings = append(findings, inputOf(c)+": left out, built through the known gaps of "+strings.Join(through, ", "))
			default:
				findings = append(findings, inputOf(c)+": shown")
			}
		}
		return findings, nil
	},
}

func checks(items ...any) {
	hypercase.Register(append([]any{project, rootPkg, scriptType}, items...)...)
}

// outcomeRegistrations are step 8's declaration sets, by name.
var outcomeRegistrations = map[string]func(){
	"outcomes": func() { hypercase.Register(projectCodes, rootPkg, circular, scriptType, own(classified)) },
	// judged, in a project that supplies Codes.
	"judged-codes": func() {
		hypercase.Register(projectCodes, rootPkg, circular, dangling, malformed, scriptType, own(withJudge(echo, circular, dangling)))
	},

	// Classifiers that break a rule.
	"cl-bad-name": func() {
		c := steeredClassifier
		c.Name = "Steered"
		hypercase.Register(projectCodes, rootPkg, circular, scriptType, own(withClassifier(echo, c)))
	},
	"cl-no-classify": func() {
		c := steeredClassifier
		c.Classify = nil
		hypercase.Register(projectCodes, rootPkg, circular, scriptType, own(withClassifier(echo, c)))
	},
	"cl-no-description": func() {
		c := steeredClassifier
		c.Description = " "
		hypercase.Register(projectCodes, rootPkg, circular, scriptType, own(withClassifier(classified, c)))
	},

	// Corpus checks.
	"tr-checks": func() {
		perturbations(perturbationType, own(echoJudged, looped, upper), casesCheck, unsortedCheck, mutatingCheck)
	},
	"check-gaps": func() { perturbations(perturbationType, own(locatedEcho, looped, upper), locatedCheck) },
	"two-types-paths": func() {
		hypercase.Register(project, rootPkg, malformed, scriptType, gridType, own(parse, gridParse, format, pathMutatingCheck, pathsCheck))
	},
	"ladder-page": func() { ladder(project, parse, resolve, evaluate, format, calc, pageCheck) },
	"tr-b-checks": func() {
		hypercase.Register(append([]any{project, perturbationType, own(withName(echoJudged, "copy"), casesCheck)}, sheetsFlaws...)...)
	},
	"check-error": func() { checks(own(echo), steeredCheck("fails", nil, errors.New("no case failed"))) },
	"check-panic": func() {
		checks(own(echo, hypercase.Check{Name: "boom", Description: "Panics.", Run: func([]hypercase.Case) ([]string, error) { panic("check boom") }}))
	},
	"check-newline":  func() { checks(own(echo), steeredCheck("lines", []string{"one\ntwo"}, nil)) },
	"check-empty":    func() { checks(own(echo), steeredCheck("empty", []string{"a", ""}, nil)) },
	"check-none":     func() { checks(own(echo), steeredCheck("none", nil, nil)) },
	"check-bad-name": func() { checks(own(echo), steeredCheck("Cases", nil, nil)) },
	"check-no-run":   func() { checks(own(echo), hypercase.Check{Name: "idle", Description: "Runs nothing."}) },
	"check-twice":    func() { checks(own(echo), steeredCheck("none", nil, nil), steeredCheck("none", nil, nil)) },
	"check-no-description": func() {
		c := steeredCheck("none", nil, nil)
		c.Description = "\n"
		checks(own(echo), c)
	},
}
