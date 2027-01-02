package hypercase_test

import (
	"errors"
	"fmt"
	"io/fs"
	"runtime"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
)

// Step 6's fixtures: a ladder of morphisms over Script, a format's type,
//
//	Script → parse → *Parsed → resolve → *Graph
//
// and suites over each rung: calc over Script, print over *Parsed, and
// evaluate over *Graph. Each morphism follows the instructions under the
// input view's <morphism>/:
//
//	<morphism>/error          returned as the error, less its final newline
//	<morphism>/input-fault    returned as a decl.InputFault, less its final newline
//	<morphism>/errorf         failed the hypercase with, less its final newline
//	<morphism>/fatal          given to t.Fatal, less its final newline
//	<morphism>/panic          panicked with, less its final newline
//	<morphism>/stderr         written to stderr
//	<morphism>/stdout         written to stdout, which a morphism can't
//	<morphism>/write-error    given to t.WriteError, which a morphism can't call
//	<morphism>/archive        the archive's name, written to stderr
//	<morphism>/write/<path>   written with WriteFile, as <path>

type (
	// Parsed and Graph are the stages: the input's view, and the trail of
	// the morphisms that made them and of the tests that changed them.
	Parsed struct {
		view  fs.FS
		trail []string
	}
	Graph struct {
		view  fs.FS
		trail []string
	}
	// Grid is a second format, of testdata/grid/, with its own
	// morphism to *Parsed.
	Grid struct{ fs.FS }
)

var gridFormat = decl.Format[Grid]{Dir: "grid", Description: "Trees of instructions, in a grid."}

// runLog records what the fixtures' functions ran, in order: morphisms,
// and suites' probes and runs. The child prints it after hypercase.Test.
var runLog []string

func logRun(format string, args ...any) { runLog = append(runLog, fmt.Sprintf(format, args...)) }

// morphismOutputs are the output declarations of the morphisms
// steerMorphism steers: error.txt comes from where the error points, and
// stderr.txt, which <morphism>/stderr and <morphism>/archive steer, from
// the whole input view.
var morphismOutputs = []decl.Output{
	{Pattern: "error.txt", Description: "Why the morphism has no product for the input.", Inputs: decl.FromPositions},
	{Pattern: "stderr.txt", Description: "What the morphism writes to stderr.", Inputs: decl.AllInputs},
}

// renderOutput declares the files a morphism writes from its
// <morphism>/write/ tree, which morphismOutputs leaves out.
var renderOutput = decl.Output{Pattern: "render/*", Description: "A rendering of the morphism's product, as the input's <morphism>/write/ tree says.", Inputs: writtenFrom}

// writtenFrom maps a file a morphism writes to the file of its input
// view's <morphism>/write/ tree that writeSteered writes it from.
var writtenFrom = decl.InputsFunc(func(in fs.FS, p string) ([]decl.Range, error) {
	paths, err := archive.Paths(in)
	if err != nil {
		return nil, err
	}
	for _, from := range paths {
		if _, rest, ok := strings.Cut(from, "/write/"); ok && rest == p {
			return []decl.Range{{Path: from}}, nil
		}
	}
	return nil, nil
})

// steerMorphism runs a morphism's instructions, under <morphism>/ in its
// input view: stderr and archive write to stderr, stdout to stdout,
// write-error is given to t.WriteError, write/<path> is written as <path>,
// fatal is given to t.Fatal, and recover-fatal too, under a recover, as
// code that recovers around a callback has; failnow calls t.FailNow; goexit
// calls runtime.Goexit, as the testing.TB T embeds does on FailNow; panic
// panics; errorf fails the hypercase with its text, and then fail with no
// message, before every other instruction; input-fault is the reason of
// the decl.InputFault the morphism returns; and error is the error it
// returns where it has no input-fault. cleanup logs whether t.Context is
// canceled, and registers a cleanup that logs it again, then fails the
// hypercase, which panics, since the morphism's run has returned.
func steerMorphism(t *hypercase.T, name string, in fs.FS) error {
	logRun("%s ran on %s", name, t.Archive())
	if data, err := fs.ReadFile(in, name+"/errorf"); err == nil {
		t.Errorf("%s", strings.TrimSuffix(string(data), "\n"))
	}
	if _, err := fs.ReadFile(in, name+"/fail"); err == nil {
		t.Fail()
	}
	if data, err := fs.ReadFile(in, name+"/stderr"); err == nil {
		t.Stderr().Write(data)
	}
	if data, err := fs.ReadFile(in, name+"/stdout"); err == nil {
		t.Stdout().Write(data)
	}
	if data, err := fs.ReadFile(in, name+"/write-error"); err == nil {
		t.WriteError(errors.New(strings.TrimSuffix(string(data), "\n")))
	}
	writeSteered(t, name, in)
	if _, err := fs.ReadFile(in, name+"/archive"); err == nil {
		fmt.Fprintf(t.Stderr(), "archive: %s\n", t.Archive())
	}
	if data, err := fs.ReadFile(in, name+"/fatal"); err == nil {
		t.Fatal(strings.TrimSuffix(string(data), "\n"))
	}
	if _, err := fs.ReadFile(in, name+"/cleanup"); err == nil {
		ctx, archive := t.Context(), t.Archive()
		logRun("%s's context in its run on %s: %v", name, archive, ctx.Err())
		t.Cleanup(func() {
			logRun("%s's cleanup ran on %s, its context: %v", name, archive, ctx.Err())
			t.Errorf("a failure from the cleanup")
		})
	}
	if _, err := fs.ReadFile(in, name+"/failnow"); err == nil {
		t.FailNow()
	}
	if data, err := fs.ReadFile(in, name+"/recover-fatal"); err == nil {
		func() {
			defer func() { _ = recover() }()
			t.Fatal(strings.TrimSuffix(string(data), "\n"))
		}()
	}
	if _, err := fs.ReadFile(in, name+"/goexit"); err == nil {
		runtime.Goexit()
	}
	if data, err := fs.ReadFile(in, name+"/panic"); err == nil {
		panic(strings.TrimSuffix(string(data), "\n"))
	}
	if data, err := fs.ReadFile(in, name+"/input-fault"); err == nil {
		return &decl.InputFault{Err: errors.New(strings.TrimSuffix(string(data), "\n"))}
	}
	if data, err := fs.ReadFile(in, name+"/error"); err == nil {
		return errors.New(strings.TrimSuffix(string(data), "\n"))
	}
	return nil
}

var (
	parse = hypercase.Morphism[Script, *Parsed]{
		Name:        "parse",
		Description: "Parses the script, as its parse/ tree says.",
		Outputs:     morphismOutputs,
		Run: func(t *hypercase.T, in Script) (*Parsed, error) {
			err := steerMorphism(t, "parse", in)
			judgeErr(t, err, malformed)
			if err != nil {
				return nil, err
			}
			return &Parsed{view: in.FS, trail: []string{"parse"}}, nil
		},
	}
	resolve = hypercase.Morphism[*Parsed, *Graph]{
		Name:        "resolve",
		Description: "Resolves the parsed script, as its resolve/ tree says.",
		Outputs:     morphismOutputs,
		Run: func(t *hypercase.T, p *Parsed) (*Graph, error) {
			err := steerMorphism(t, "resolve", p.view)
			judgeErr(t, err, circular, dangling)
			if err != nil {
				return nil, err
			}
			return &Graph{view: p.view, trail: append(slices.Clone(p.trail), "resolve")}, nil
		},
	}
	// direct is a second path from Script to *Graph.
	direct = hypercase.Morphism[Script, *Graph]{
		Name:        "direct",
		Description: "Resolves the script without parsing it.",
		Outputs:     morphismOutputs,
		Run: func(t *hypercase.T, in Script) (*Graph, error) {
			return &Graph{view: in.FS, trail: []string{"direct"}}, steerMorphism(t, "direct", in)
		},
	}
	// back closes a cycle: *Graph back to *Parsed.
	back = hypercase.Morphism[*Graph, *Parsed]{
		Name:        "back",
		Description: "Turns a graph back into a parsed script.",
		Outputs:     morphismOutputs,
		Run: func(t *hypercase.T, g *Graph) (*Parsed, error) {
			return &Parsed{view: g.view, trail: append(slices.Clone(g.trail), "back")}, nil
		},
	}
	gridParse = hypercase.Morphism[Grid, *Parsed]{
		Name:        "grid-parse",
		Description: "Parses a grid, as its parse/ tree says.",
		Outputs:     morphismOutputs,
		Run: func(t *hypercase.T, in Grid) (*Parsed, error) {
			if err := steerMorphism(t, "grid-parse", in); err != nil {
				return nil, err
			}
			return &Parsed{view: in.FS, trail: []string{"grid-parse"}}, nil
		},
	}
)

// staged returns a suite over a stage that the input's <tree>/ steers, as
// steered's does, and that logs its probe and its run.
func staged[T any](name, tree string, view func(T) fs.FS) hypercase.Suite[T] {
	return hypercase.Suite[T]{
		Name:        name,
		Description: "Does what the input's " + tree + "/ tree says, from the stage it consumes.",
		Outputs:     steeredOutputs(tree),
		Probe: func(in T) (string, bool) {
			logRun("%s's probe ran", name)
			return steeredProbe(view(in), tree)
		},
		Run: func(t *hypercase.T, in T) {
			logRun("%s ran on %s", name, t.Archive())
			runSteered(t, tree, view(in))
		},
	}
}

func parsedView(p *Parsed) fs.FS { return p.view }
func graphView(g *Graph) fs.FS   { return g.view }
func pickedView(p Picked) fs.FS  { return p.View() }

// Picked is a stage whose type is an interface, which pick makes. A
// morphism of such a product can return neither a product nor an error.
type Picked interface{ View() fs.FS }

type picked struct{ view fs.FS }

func (p picked) View() fs.FS { return p.view }

var (
	// pick returns no product and no error when the input's pick/none says
	// so.
	pick = hypercase.Morphism[Script, Picked]{
		Name:        "pick",
		Description: "Picks the script's view, as its pick/ tree says.",
		Outputs:     morphismOutputs,
		Run: func(t *hypercase.T, in Script) (Picked, error) {
			if err := steerMorphism(t, "pick", in); err != nil {
				return nil, err
			}
			if _, err := fs.Stat(in, "pick/none"); err == nil {
				return nil, nil
			}
			return picked{in.FS}, nil
		},
	}
	unpick = hypercase.Morphism[Picked, *Parsed]{
		Name:        "unpick",
		Description: "Parses the picked view.",
		Outputs:     morphismOutputs,
		Run: func(t *hypercase.T, p Picked) (*Parsed, error) {
			return &Parsed{view: p.View(), trail: []string{"unpick"}}, nil
		},
	}
	walk = staged("walk", "walk", pickedView)
)

var (
	evaluate   = staged("evaluate", "evaluate", graphView)
	printSuite = withTrail(staged("print", "print", parsedView))
	calc       = withJudge(logged(steered[Script]("calc", "calc")), malformed)
	outline    = staged("outline", "outline", parsedView)
	// mutate appends to the shared *Parsed, which its readers must not do.
	mutate = hypercase.Suite[*Parsed]{
		Name:        "mutate",
		Description: "Appends itself to the parsed script's trail.",
		Run: func(t *hypercase.T, p *Parsed) {
			p.trail = append(p.trail, "mutate")
		},
	}
)

// withTrail makes a suite over *Parsed write trail.txt too: the trail of
// the value it receives.
func withTrail(s hypercase.Suite[*Parsed]) hypercase.Suite[*Parsed] {
	run := s.Run
	s.Outputs = append(slices.Clone(s.Outputs), decl.Output{Pattern: "trail.txt", Description: "The trail of the parsed script, as the suite received it.", Inputs: mapsNothing})
	s.Run = func(t *hypercase.T, p *Parsed) {
		run(t, p)
		t.WriteFile("trail.txt", []byte(strings.Join(p.trail, " ")+"\n"))
	}
	return s
}

func logged[T any](s hypercase.Suite[T]) hypercase.Suite[T] {
	run := s.Run
	s.Run = func(t *hypercase.T, in T) {
		logRun("%s ran on %s", s.Name, t.Archive())
		run(t, in)
	}
	return s
}

// projectRender renders errors: "rendered: " and the error's text, then
// the input's quote/text, quoted. The view's render/ tree steers it:
// render/panic is panicked with, and render/nonl leaves off the newline.
var projectRender = decl.Project{
	UpdateVar: fixtureUpdate,
	Positions: steeredPositions,
	RenderError: func(in fs.FS, err error) []byte {
		if data, e := fs.ReadFile(in, "render/panic"); e == nil {
			panic(strings.TrimSuffix(string(data), "\n"))
		}
		out := "rendered: " + err.Error()
		if _, e := fs.ReadFile(in, "render/nonl"); e == nil {
			return []byte(out)
		}
		out += "\n"
		if data, e := fs.ReadFile(in, "quote/text"); e == nil {
			out += "  quote: " + string(data)
		}
		return []byte(out)
	},
}

// projectInputFault is projectRender with Codes, which give no code. Its
// RenderError, Codes and Positions each log that they received the input's
// fault, where the error holds a decl.InputFault, which hypercase never
// gives them.
var projectInputFault = decl.Project{
	UpdateVar: fixtureUpdate,
	Positions: func(in fs.FS, err error) []decl.Range {
		logInputFault("Positions", err)
		return steeredPositions(in, err)
	},
	RenderError: func(in fs.FS, err error) []byte {
		logInputFault("RenderError", err)
		return projectRender.RenderError(in, err)
	},
	Codes: func(err error) []string {
		logInputFault("Codes", err)
		return nil
	},
}

// logInputFault logs that the hook received the input's fault, where err
// holds a decl.InputFault.
func logInputFault(hook string, err error) {
	if f := (*decl.InputFault)(nil); errors.As(err, &f) {
		logRun("%s received the input's fault: %v", hook, err)
	}
}

var ladderFlaws = []any{malformed, circular, dangling}

// parse2 is a copy of parse under another name.
func parse2() hypercase.Morphism[Script, *Parsed] {
	p := parse
	p.Name = "parse2"
	return p
}

func ladder(p decl.Project, tests ...any) {
	hypercase.Register(append([]any{p, rootPkg, scriptFormat, own(tests...)}, ladderFlaws...)...)
}

// writeSteered writes, with WriteFile, each file of the input view's
// <name>/write/ tree, at its path below the tree.
func writeSteered(t *hypercase.T, name string, in fs.FS) {
	dir := name + "/write"
	if _, err := fs.Stat(in, dir); err != nil {
		return
	}
	err := fs.WalkDir(in, dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := fs.ReadFile(in, p)
		if err != nil {
			return err
		}
		t.WriteFile(strings.TrimPrefix(p, dir+"/"), data)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

// writing returns a copy of the morphism l whose Outputs declare, beside
// morphismOutputs, the files it writes from its <morphism>/write/ tree.
func writing[In, Out any](l hypercase.Morphism[In, Out]) hypercase.Morphism[In, Out] {
	l.Outputs = append(slices.Clone(l.Outputs), renderOutput)
	return l
}

// morphismRegistrations are step 6's declaration sets, by name.
var morphismRegistrations = map[string]func(){
	"ladder":             func() { ladder(project, parse, resolve, evaluate, printSuite, calc) },
	"ladder-shuffled":    func() { ladder(project, printSuite, calc, resolve, evaluate, parse) },
	"ladder-mutate":      func() { ladder(project, parse, resolve, evaluate, printSuite, calc, mutate) },
	"ladder-render":      func() { ladder(projectRender, parse, resolve, evaluate, printSuite, calc) },
	"ladder-input-fault": func() { ladder(projectInputFault, parse, resolve, evaluate, printSuite, calc) },
	"ladder-writes":      func() { ladder(project, writing(parse), resolve, evaluate, printSuite, calc) },

	// Packages over one shared ladder: a owns the morphisms, b uses parse.
	"ladder-a": func() { ladder(project, parse, resolve, evaluate) },
	"ladder-a-useonly": func() {
		hypercase.Register(project, rootPkg, malformed, circular, dangling, scriptFormat, hypercase.Use(parse), own(resolve, evaluate))
	},
	"ladder-b":      func() { hypercase.Register(project, scriptFormat, hypercase.Use(parse), own(outline)) },
	"ladder-b-owns": func() { hypercase.Register(project, malformed, scriptFormat, own(parse, outline)) },
	// ladder-b-producer uses resolve, and reaches it through parse2, a
	// copy of parse it owns, where ., as ladder-a-paths, owns parse and
	// resolve.
	"ladder-b-producer": func() {
		hypercase.Register(append([]any{project, scriptFormat, own(parse2(), evaluate), hypercase.Use(resolve)}, ladderFlaws...)...)
	},
	// ladder-a-uses-producer reaches resolve as ladder-b-producer does, by
	// using parse2, in place of owning parse.
	"ladder-a-uses-producer": func() {
		hypercase.Register(append([]any{project, rootPkg, scriptFormat, own(resolve, pathsCheck), hypercase.Use(parse2())}, ladderFlaws...)...)
	},
	// ladder-b-shared-producer reaches resolve as . does, by using parse.
	"ladder-b-shared-producer": func() {
		hypercase.Register(append([]any{project, scriptFormat, own(evaluate), hypercase.Use(parse, resolve)}, ladderFlaws...)...)
	},
	"ladder-a-paths": func() { ladder(project, parse, resolve, pathsCheck) },
	// ladder-b-suite owns a suite named parse, which follows the outline/
	// tree.
	"ladder-b-suite": func() { hypercase.Register(project, scriptFormat, own(steered[Script]("parse", "outline"))) },
	"ladder-b-grid": func() {
		hypercase.Register(project, decl.Format[Grid]{Dir: "script", Description: "A grid, in the script directory."}, own(steered[Grid]("outline", "outline")))
	},
	"ladder-b-grid-other": func() {
		hypercase.Register(project, hypercase.Root("other"), rootPkg, decl.Format[Grid]{Dir: "script", Description: "A grid, in the script directory."}, own(steered[Grid]("outline", "outline")))
	},

	// Paths.
	"two-paths": func() { ladder(project, parse, resolve, direct, evaluate) },
	"split": func() {
		ladder(project, parse, resolve, evaluate)
		hypercase.Register(own(direct))
	},
	"split-second": func() { ladder(project, direct, evaluate) },
	"cycle":        func() { ladder(project, parse, resolve, back, evaluate) },
	"unreached":    func() { ladder(project, evaluate) },
	"picked":       func() { ladder(project, pick, walk, unpick, printSuite) },
	"fs-morphism": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(hypercase.Morphism[fs.FS, *Parsed]{
			Name: "parse-raw", Description: "Parses the raw view.",
			Run: func(_ *hypercase.T, in fs.FS) (*Parsed, error) { return &Parsed{view: in}, nil },
		}))
	},
	"two-formats": func() {
		hypercase.Register(project, rootPkg, malformed, scriptFormat, gridFormat, own(parse, gridParse, printSuite))
	},

	// Refusals.
	"fs-product": func() {
		hypercase.Register(project, scriptFormat, own(hypercase.Morphism[Script, Other]{
			Name: "copy", Description: "Copies the script.",
			Run: func(_ *hypercase.T, in Script) (Other, error) { return Other{in.FS}, nil },
		}))
	},
	"morphism-no-run": func() {
		hypercase.Register(project, scriptFormat, own(hypercase.Morphism[Script, *Parsed]{Name: "parse", Description: "Parses nothing."}))
	},
	"morphism-stdout": func() {
		l := parse
		l.Outputs = append(slices.Clone(l.Outputs), decl.Output{Pattern: "stdout.txt", Description: "What it prints.", Inputs: decl.AllInputs})
		hypercase.Register(project, scriptFormat, own(l))
	},
	// morphism-via declares an output under via/import/, where an inputs
	// file names import's product files.
	"morphism-via": func() {
		l := importMorphism
		l.Outputs = append(slices.Clone(l.Outputs), decl.Output{Pattern: "via/import/parse/*", Description: "What parse does, again.", Inputs: decl.AllInputs})
		hypercase.Register(project, scriptFormat, exportFormat, own(l))
	},
	"morphism-txt": func() {
		l := parse
		l.Outputs = append(slices.Clone(l.Outputs), decl.Output{Pattern: "*.txt", Description: "Its renderings.", Inputs: decl.AllInputs})
		hypercase.Register(project, scriptFormat, own(l))
	},
	"morphism-bad-name": func() {
		l := parse
		l.Name = "Parse"
		hypercase.Register(project, scriptFormat, own(l))
	},
	"checks-dir": func() { hypercase.Register(project, decl.Format[Script]{Dir: "checks", Description: "A script."}) },
	"hypercase-dir": func() {
		hypercase.Register(project, decl.Format[Script]{Dir: "hypercase", Description: "A script."})
	},
	"type-twice": func() { hypercase.Register(project, scriptFormat, scriptFormat) },
	"type-two-dirs": func() {
		hypercase.Register(project, scriptFormat, decl.Format[Script]{Dir: "grid", Description: "A script, in a grid."})
	},
	"dir-twice": func() {
		hypercase.Register(project, scriptFormat, decl.Format[Grid]{Dir: "script", Description: "A grid."})
	},
	"dir-twice-calls": func() {
		hypercase.Register(project, scriptFormat)
		hypercase.Register(decl.Format[Grid]{Dir: "script", Description: "A grid."})
	},
	"morphism-suite-name": func() { hypercase.Register(project, scriptFormat, own(parse, withName(calc, "parse"))) },
	"morphism-suite-name-calls": func() {
		hypercase.Register(project, scriptFormat, own(withName(calc, "parse")))
		hypercase.Register(own(parse))
	},
	"two-morphisms-name": func() {
		g := gridParse
		g.Name = "parse"
		hypercase.Register(project, scriptFormat, gridFormat, own(parse, g))
	},
	"own-and-use": func() { hypercase.Register(project, scriptFormat, own(parse), hypercase.Use(parse)) },
	"own-and-use-calls": func() {
		hypercase.Register(project, scriptFormat, hypercase.Use(parse))
		hypercase.Register(own(parse))
	},
	"bare-morphism": func() { hypercase.Register(project, scriptFormat, parse) },
	"use-suite":     func() { hypercase.Register(project, scriptFormat, hypercase.Use(calc)) },
	"own-other":     func() { hypercase.Register(project, scriptFormat, own(malformed)) },

	// Relations and descriptions.
	"morphism-reads-unregistered": func() { hypercase.Register(project, rootPkg, scriptFormat, own(parse)) },
	"morphism-reads-later": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(parse))
		hypercase.Register(malformed)
	},
	"morphism-only": func() { hypercase.Register(project, rootPkg, malformed, scriptFormat, own(parse)) },
	"calc-only":     func() { hypercase.Register(project, rootPkg, malformed, scriptFormat, own(calc)) },
	// grid-morphism registers a format and a morphism over it, and
	// no suite.
	"grid-morphism": func() { hypercase.Register(project, gridFormat, own(gridParse)) },
	"morphism-nodesc": func() {
		l := parse
		l.Description = ""
		l.Outputs = []decl.Output{{Pattern: "error.txt", Description: " ", Inputs: decl.FromPositions}, {Pattern: "stderr.txt", Description: "What it writes.", Inputs: decl.AllInputs}}
		hypercase.Register(project, rootPkg, malformed, decl.Format[Script]{Dir: "script"}, own(l, calc))
	},
}
