package hypercase_test

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

// Step 6's fixtures: a ladder of lifts over the corpus type Script,
//
//	Script → parse → *Parsed → resolve → *Graph
//
// and suites over each rung: calc over Script, format over *Parsed, and
// evaluate over *Graph. Each lift follows the instructions under the input
// view's <lift>/:
//
//	<lift>/error    returned as the error, less its final newline
//	<lift>/panic    panicked with, less its final newline
//	<lift>/stderr   written to stderr
//	<lift>/archive  the archive's name, written to stderr

type (
	// Parsed and Graph are the stages: the case's view, and the trail of
	// the lifts that made them and of the columns that changed them.
	Parsed struct {
		view  fs.FS
		trail []string
	}
	Graph struct {
		view  fs.FS
		trail []string
	}
	// Grid is a second corpus type, of testdata/grid/, with its own lift to
	// *Parsed.
	Grid struct{ fs.FS }
)

var gridType = decl.Type[Grid]{Dir: "grid", Description: "Trees of instructions, in a grid."}

// runLog records what the fixtures' functions ran, in order: lifts, and
// suites' probes and runs. The child prints it after hypercase.Test.
var runLog []string

func logRun(format string, args ...any) { runLog = append(runLog, fmt.Sprintf(format, args...)) }

// liftOutputs are the output declarations of the lifts steerLift steers:
// error.txt comes from where the error points, and stderr.txt, which
// <lift>/stderr and <lift>/archive steer, from the whole input view.
var liftOutputs = []decl.Output{
	{Pattern: "error.txt", Description: "Why the lift rejects the case.", Inputs: decl.FromPositions},
	{Pattern: "stderr.txt", Description: "What the lift writes to stderr.", Inputs: decl.AllInputs},
}

func steerLift(name, archiveName string, in fs.FS, stderr io.Writer) error {
	logRun("%s ran on %s", name, archiveName)
	if data, err := fs.ReadFile(in, name+"/stderr"); err == nil {
		stderr.Write(data)
	}
	if _, err := fs.ReadFile(in, name+"/archive"); err == nil {
		fmt.Fprintf(stderr, "archive: %s\n", archiveName)
	}
	if data, err := fs.ReadFile(in, name+"/panic"); err == nil {
		panic(strings.TrimSuffix(string(data), "\n"))
	}
	if data, err := fs.ReadFile(in, name+"/error"); err == nil {
		return errors.New(strings.TrimSuffix(string(data), "\n"))
	}
	return nil
}

var (
	parse = decl.Lift[Script, *Parsed]{
		Name:        "parse",
		Description: "Parses the script, as its parse/ tree says.",
		Outputs:     liftOutputs,
		Rejects:     []decl.Property{malformed},
		Run: func(archiveName string, in Script, stderr io.Writer) (*Parsed, error) {
			if err := steerLift("parse", archiveName, in, stderr); err != nil {
				return nil, err
			}
			return &Parsed{view: in.FS, trail: []string{"parse"}}, nil
		},
	}
	resolve = decl.Lift[*Parsed, *Graph]{
		Name:        "resolve",
		Description: "Resolves the parsed script, as its resolve/ tree says.",
		Outputs:     liftOutputs,
		Rejects:     []decl.Property{circular, dangling},
		Run: func(archiveName string, p *Parsed, stderr io.Writer) (*Graph, error) {
			if err := steerLift("resolve", archiveName, p.view, stderr); err != nil {
				return nil, err
			}
			return &Graph{view: p.view, trail: append(slices.Clone(p.trail), "resolve")}, nil
		},
	}
	// direct is a second path from Script to *Graph.
	direct = decl.Lift[Script, *Graph]{
		Name:        "direct",
		Description: "Resolves the script without parsing it.",
		Outputs:     liftOutputs,
		Run: func(archiveName string, in Script, stderr io.Writer) (*Graph, error) {
			return &Graph{view: in.FS, trail: []string{"direct"}}, steerLift("direct", archiveName, in, stderr)
		},
	}
	// back closes a cycle: *Graph back to *Parsed.
	back = decl.Lift[*Graph, *Parsed]{
		Name:        "back",
		Description: "Turns a graph back into a parsed script.",
		Outputs:     liftOutputs,
		Run: func(archiveName string, g *Graph, stderr io.Writer) (*Parsed, error) {
			return &Parsed{view: g.view, trail: append(slices.Clone(g.trail), "back")}, nil
		},
	}
	gridParse = decl.Lift[Grid, *Parsed]{
		Name:        "grid-parse",
		Description: "Parses a grid, as its parse/ tree says.",
		Outputs:     liftOutputs,
		Run: func(archiveName string, in Grid, stderr io.Writer) (*Parsed, error) {
			if err := steerLift("grid-parse", archiveName, in, stderr); err != nil {
				return nil, err
			}
			return &Parsed{view: in.FS, trail: []string{"grid-parse"}}, nil
		},
	}
)

// staged returns a suite over a stage that the case's <tree>/ steers, as
// steered's does, and that logs its probe and its run.
func staged[T any](name, tree string, view func(T) fs.FS) hypercase.Suite[T] {
	return hypercase.Suite[T]{
		Name:        name,
		Description: "Does what the case's " + tree + "/ tree says, from the stage it consumes.",
		Outputs:     steeredOutputs(tree),
		Probe: func(in T) (string, bool) {
			logRun("%s's probe ran", name)
			return steeredProbe(view(in), tree)
		},
		Run: func(t testing.TB, archiveName string, in T, stdout, stderr io.Writer) ([]hypercase.File, error) {
			logRun("%s ran on %s", name, archiveName)
			return runSteered(t, archiveName, tree, view(in), stdout, stderr)
		},
	}
}

func parsedView(p *Parsed) fs.FS { return p.view }
func graphView(g *Graph) fs.FS   { return g.view }
func pickedView(p Picked) fs.FS  { return p.View() }

// Picked is a stage whose type is an interface, which pick makes. A lift
// of such a product can return neither a product nor an error.
type Picked interface{ View() fs.FS }

type picked struct{ view fs.FS }

func (p picked) View() fs.FS { return p.view }

var (
	// pick returns no product and no error when the case's pick/none says
	// so.
	pick = decl.Lift[Script, Picked]{
		Name:        "pick",
		Description: "Picks the script's view, as its pick/ tree says.",
		Outputs:     liftOutputs,
		Run: func(archiveName string, in Script, stderr io.Writer) (Picked, error) {
			if err := steerLift("pick", archiveName, in, stderr); err != nil {
				return nil, err
			}
			if _, err := fs.Stat(in, "pick/none"); err == nil {
				return nil, nil
			}
			return picked{in.FS}, nil
		},
	}
	unpick = decl.Lift[Picked, *Parsed]{
		Name:        "unpick",
		Description: "Parses the picked view.",
		Outputs:     liftOutputs,
		Run: func(archiveName string, p Picked, stderr io.Writer) (*Parsed, error) {
			return &Parsed{view: p.View(), trail: []string{"unpick"}}, nil
		},
	}
	walk = staged("walk", "walk", pickedView)
)

var (
	evaluate = staged("evaluate", "evaluate", graphView)
	format   = withTrail(staged("format", "format", parsedView))
	calc     = withRejects(logged(steered[Script]("calc", "calc")), malformed)
	outline  = staged("outline", "outline", parsedView)
	// mutate appends to the shared *Parsed, which its readers must not do.
	mutate = hypercase.Suite[*Parsed]{
		Name:        "mutate",
		Description: "Appends itself to the parsed script's trail.",
		Run: func(t testing.TB, archiveName string, p *Parsed, stdout, stderr io.Writer) ([]hypercase.File, error) {
			p.trail = append(p.trail, "mutate")
			return nil, nil
		},
	}
)

// withTrail makes a suite over *Parsed write trail.txt too: the trail of
// the value it receives.
func withTrail(s hypercase.Suite[*Parsed]) hypercase.Suite[*Parsed] {
	run := s.Run
	s.Outputs = append(slices.Clone(s.Outputs), decl.Output{Pattern: "trail.txt", Description: "The trail of the parsed script, as the suite received it.", Inputs: mapsNothing})
	s.Run = func(t testing.TB, archiveName string, p *Parsed, stdout, stderr io.Writer) ([]hypercase.File, error) {
		files, err := run(t, archiveName, p, stdout, stderr)
		return append(files, hypercase.File{Path: "trail.txt", Data: []byte(strings.Join(p.trail, " ") + "\n")}), err
	}
	return s
}

func logged[T any](s hypercase.Suite[T]) hypercase.Suite[T] {
	run := s.Run
	s.Run = func(t testing.TB, archiveName string, in T, stdout, stderr io.Writer) ([]hypercase.File, error) {
		logRun("%s ran on %s", s.Name, archiveName)
		return run(t, archiveName, in, stdout, stderr)
	}
	return s
}

// projectRender renders errors: "rendered: " and the error's text, then
// the case's quote/text, quoted. The view's render/ tree steers it:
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

var ladderProps = []any{malformed, circular, dangling}

// parse2 is a copy of parse under another name.
func parse2() decl.Lift[Script, *Parsed] {
	p := parse
	p.Name = "parse2"
	return p
}

func ladder(p decl.Project, columns ...any) {
	hypercase.Register(append([]any{p, rootPkg, scriptType, own(columns...)}, ladderProps...)...)
}

// liftRegistrations are step 6's declaration sets, by name.
var liftRegistrations = map[string]func(){
	"ladder":          func() { ladder(project, parse, resolve, evaluate, format, calc) },
	"ladder-shuffled": func() { ladder(project, format, calc, resolve, evaluate, parse) },
	"ladder-mutate":   func() { ladder(project, parse, resolve, evaluate, format, calc, mutate) },
	"ladder-render":   func() { ladder(projectRender, parse, resolve, evaluate, format, calc) },

	// Packages over one shared ladder: a owns the lifts, b uses parse.
	"ladder-a": func() { ladder(project, parse, resolve, evaluate) },
	"ladder-a-useonly": func() {
		hypercase.Register(project, rootPkg, malformed, circular, dangling, scriptType, hypercase.Use(parse), own(resolve, evaluate))
	},
	"ladder-b":      func() { hypercase.Register(project, scriptType, hypercase.Use(parse), own(outline)) },
	"ladder-b-owns": func() { hypercase.Register(project, malformed, scriptType, own(parse, outline)) },
	// ladder-b-producer uses resolve, and reaches it through parse2, a
	// copy of parse it owns, where ., as ladder-a-paths, owns parse and
	// resolve.
	"ladder-b-producer": func() {
		hypercase.Register(append([]any{project, scriptType, own(parse2(), evaluate), hypercase.Use(resolve)}, ladderProps...)...)
	},
	// ladder-a-uses-producer reaches resolve as ladder-b-producer does, by
	// using parse2, in place of owning parse.
	"ladder-a-uses-producer": func() {
		hypercase.Register(append([]any{project, rootPkg, scriptType, own(resolve, pathsCheck), hypercase.Use(parse2())}, ladderProps...)...)
	},
	// ladder-b-shared-producer reaches resolve as . does, by using parse.
	"ladder-b-shared-producer": func() {
		hypercase.Register(append([]any{project, scriptType, own(evaluate), hypercase.Use(parse, resolve)}, ladderProps...)...)
	},
	"ladder-a-paths": func() { ladder(project, parse, resolve, pathsCheck) },
	// ladder-b-suite owns a suite named parse, which follows the outline/
	// tree.
	"ladder-b-suite": func() { hypercase.Register(project, scriptType, own(steered[Script]("parse", "outline"))) },
	"ladder-b-grid": func() {
		hypercase.Register(project, decl.Type[Grid]{Dir: "script", Description: "A grid, in the script directory."}, own(steered[Grid]("outline", "outline")))
	},
	"ladder-b-grid-other": func() {
		hypercase.Register(project, hypercase.Root("other"), rootPkg, decl.Type[Grid]{Dir: "script", Description: "A grid, in the script directory."}, own(steered[Grid]("outline", "outline")))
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
	"picked":       func() { ladder(project, pick, walk, unpick, format) },
	"fs-lift": func() {
		hypercase.Register(project, rootPkg, scriptType, own(decl.Lift[fs.FS, *Parsed]{
			Name: "parse-raw", Description: "Parses the raw view.",
			Run: func(_ string, in fs.FS, _ io.Writer) (*Parsed, error) { return &Parsed{view: in}, nil },
		}))
	},
	"two-types": func() {
		hypercase.Register(project, rootPkg, malformed, scriptType, gridType, own(parse, gridParse, format))
	},

	// Refusals.
	"fs-product": func() {
		hypercase.Register(project, scriptType, own(decl.Lift[Script, Other]{
			Name: "copy", Description: "Copies the script.",
			Run: func(_ string, in Script, _ io.Writer) (Other, error) { return Other{in.FS}, nil },
		}))
	},
	"jenny-lift": func() {
		hypercase.Register(project, scriptType, own(decl.Lift[Script, *Parsed]{
			Name: "parse", Description: "Parses the script.",
			Jenny: jenny.For[Script]().New("parse", func(Script) (jenny.File, error) { return nil, nil }),
		}))
	},
	"lift-no-run": func() {
		hypercase.Register(project, scriptType, own(decl.Lift[Script, *Parsed]{Name: "parse", Description: "Parses nothing."}))
	},
	"lift-bad-output": func() {
		l := parse
		l.Outputs = []decl.Output{{Pattern: "values.txt", Description: "The values.", Inputs: decl.AllInputs}}
		hypercase.Register(project, scriptType, own(l))
	},
	"lift-bad-name": func() {
		l := parse
		l.Name = "Parse"
		hypercase.Register(project, scriptType, own(l))
	},
	"checks-dir": func() { hypercase.Register(project, decl.Type[Script]{Dir: "checks", Description: "A script."}) },
	"type-twice": func() { hypercase.Register(project, scriptType, scriptType) },
	"type-two-dirs": func() {
		hypercase.Register(project, scriptType, decl.Type[Script]{Dir: "grid", Description: "A script, in a grid."})
	},
	"dir-twice": func() {
		hypercase.Register(project, scriptType, decl.Type[Grid]{Dir: "script", Description: "A grid."})
	},
	"dir-twice-calls": func() {
		hypercase.Register(project, scriptType)
		hypercase.Register(decl.Type[Grid]{Dir: "script", Description: "A grid."})
	},
	"lift-suite-name": func() { hypercase.Register(project, scriptType, own(parse, withName(calc, "parse"))) },
	"lift-suite-name-calls": func() {
		hypercase.Register(project, scriptType, own(withName(calc, "parse")))
		hypercase.Register(own(parse))
	},
	"two-lifts-name": func() {
		g := gridParse
		g.Name = "parse"
		hypercase.Register(project, scriptType, gridType, own(parse, g))
	},
	"own-and-use": func() { hypercase.Register(project, scriptType, own(parse), hypercase.Use(parse)) },
	"own-and-use-calls": func() {
		hypercase.Register(project, scriptType, hypercase.Use(parse))
		hypercase.Register(own(parse))
	},
	"bare-lift": func() { hypercase.Register(project, scriptType, parse) },
	"use-suite": func() { hypercase.Register(project, scriptType, hypercase.Use(calc)) },
	"own-other": func() { hypercase.Register(project, scriptType, own(malformed)) },

	// Relations and descriptions.
	"lift-rejects-unregistered": func() { hypercase.Register(project, rootPkg, scriptType, own(parse)) },
	"lift-rejects-later": func() {
		hypercase.Register(project, rootPkg, scriptType, own(parse))
		hypercase.Register(malformed)
	},
	"lift-only": func() { hypercase.Register(project, rootPkg, malformed, scriptType, own(parse)) },
	"calc-only": func() { hypercase.Register(project, rootPkg, malformed, scriptType, own(calc)) },
	// grid-lift registers a corpus type and a lift over it, and no suite.
	"grid-lift": func() { hypercase.Register(project, gridType, own(gridParse)) },
	"lift-nodesc": func() {
		l := parse
		l.Description = ""
		l.Outputs = []decl.Output{{Pattern: "error.txt", Description: " ", Inputs: decl.FromPositions}, {Pattern: "stderr.txt", Description: "What it writes.", Inputs: decl.AllInputs}}
		hypercase.Register(project, rootPkg, malformed, decl.Type[Script]{Dir: "script"}, own(l, calc))
	},
}
