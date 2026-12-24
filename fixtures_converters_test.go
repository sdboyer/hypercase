package hypercase_test

import (
	"errors"
	"fmt"
	htmltemplate "html/template"
	"io/fs"
	"runtime"
	"slices"
	"strings"
	"text/template"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
)

// Step 6's fixtures: a ladder of converters over the corpus type Script,
//
//	Script → parse → *Parsed → resolve → *Graph
//
// and suites over each rung: calc over Script, format over *Parsed, and
// evaluate over *Graph. Each converter follows the instructions under the
// input view's <converter>/:
//
//	<converter>/error          returned as the error, less its final newline
//	<converter>/errorf         failed the case with, less its final newline
//	<converter>/fatal          given to t.Fatal, less its final newline
//	<converter>/panic          panicked with, less its final newline
//	<converter>/stderr         written to stderr
//	<converter>/stdout         written to stdout, which a converter can't
//	<converter>/write-error    given to t.WriteError, which a converter can't call
//	<converter>/archive        the archive's name, written to stderr
//	<converter>/write/<path>   written with WriteFile, as <path>

type (
	// Parsed and Graph are the stages: the input's view, and the trail of
	// the converters that made them and of the tests that changed them.
	Parsed struct {
		view  fs.FS
		trail []string
	}
	Graph struct {
		view  fs.FS
		trail []string
	}
	// Grid is a second corpus type, of testdata/grid/, with its own
	// converter to *Parsed.
	Grid struct{ fs.FS }
)

var gridType = decl.Type[Grid]{Dir: "grid", Description: "Trees of instructions, in a grid."}

// runLog records what the fixtures' functions ran, in order: converters,
// and suites' probes and runs. The child prints it after hypercase.Test.
var runLog []string

func logRun(format string, args ...any) { runLog = append(runLog, fmt.Sprintf(format, args...)) }

// converterOutputs are the output declarations of the converters
// steerConverter steers: error.txt comes from where the error points, and
// stderr.txt, which <converter>/stderr and <converter>/archive steer, from
// the whole input view.
var converterOutputs = []decl.Output{
	{Pattern: "error.txt", Description: "Why the converter has no product for the input.", Inputs: decl.FromPositions},
	{Pattern: "stderr.txt", Description: "What the converter writes to stderr.", Inputs: decl.AllInputs},
}

// renderOutput declares the files a converter writes from its
// <converter>/write/ tree, which converterOutputs leaves out.
var renderOutput = decl.Output{Pattern: "render/*", Description: "A rendering of the converter's product, as the input's <converter>/write/ tree says.", Inputs: writtenFrom}

// writtenFrom maps a file a converter writes to the file of its input
// view's <converter>/write/ tree that writeSteered writes it from.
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

// steerConverter runs a converter's instructions, under <converter>/ in its
// input view: stderr and archive write to stderr, stdout to stdout,
// write-error is given to t.WriteError, write/<path> is written as <path>,
// fatal is given to t.Fatal, and recover-fatal too, under a recover, as
// code that recovers around a callback has; failnow calls t.FailNow; goexit
// calls runtime.Goexit, as the testing.TB T embeds does on FailNow; panic
// panics; errorf fails the case with its text, and then fail with no
// message, before every other instruction; and error is the error the
// converter returns. cleanup logs whether t.Context is canceled, and
// registers a cleanup that logs it again, then fails the case, which
// panics, since the converter's run has returned.
func steerConverter(t *hypercase.T, name string, in fs.FS) error {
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
	if data, err := fs.ReadFile(in, name+"/error"); err == nil {
		return errors.New(strings.TrimSuffix(string(data), "\n"))
	}
	return nil
}

var (
	parse = hypercase.Converter[Script, *Parsed]{
		Name:        "parse",
		Description: "Parses the script, as its parse/ tree says.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, in Script) (*Parsed, error) {
			err := steerConverter(t, "parse", in)
			judgeErr(t, err, malformed)
			if err != nil {
				return nil, err
			}
			return &Parsed{view: in.FS, trail: []string{"parse"}}, nil
		},
	}
	resolve = hypercase.Converter[*Parsed, *Graph]{
		Name:        "resolve",
		Description: "Resolves the parsed script, as its resolve/ tree says.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, p *Parsed) (*Graph, error) {
			err := steerConverter(t, "resolve", p.view)
			judgeErr(t, err, circular, dangling)
			if err != nil {
				return nil, err
			}
			return &Graph{view: p.view, trail: append(slices.Clone(p.trail), "resolve")}, nil
		},
	}
	// direct is a second path from Script to *Graph.
	direct = hypercase.Converter[Script, *Graph]{
		Name:        "direct",
		Description: "Resolves the script without parsing it.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, in Script) (*Graph, error) {
			return &Graph{view: in.FS, trail: []string{"direct"}}, steerConverter(t, "direct", in)
		},
	}
	// back closes a cycle: *Graph back to *Parsed.
	back = hypercase.Converter[*Graph, *Parsed]{
		Name:        "back",
		Description: "Turns a graph back into a parsed script.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, g *Graph) (*Parsed, error) {
			return &Parsed{view: g.view, trail: append(slices.Clone(g.trail), "back")}, nil
		},
	}
	gridParse = hypercase.Converter[Grid, *Parsed]{
		Name:        "grid-parse",
		Description: "Parses a grid, as its parse/ tree says.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, in Grid) (*Parsed, error) {
			if err := steerConverter(t, "grid-parse", in); err != nil {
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
// converter of such a product can return neither a product nor an error.
type Picked interface{ View() fs.FS }

type picked struct{ view fs.FS }

func (p picked) View() fs.FS { return p.view }

var (
	// pick returns no product and no error when the input's pick/none says
	// so.
	pick = hypercase.Converter[Script, Picked]{
		Name:        "pick",
		Description: "Picks the script's view, as its pick/ tree says.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, in Script) (Picked, error) {
			if err := steerConverter(t, "pick", in); err != nil {
				return nil, err
			}
			if _, err := fs.Stat(in, "pick/none"); err == nil {
				return nil, nil
			}
			return picked{in.FS}, nil
		},
	}
	unpick = hypercase.Converter[Picked, *Parsed]{
		Name:        "unpick",
		Description: "Parses the picked view.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, p Picked) (*Parsed, error) {
			return &Parsed{view: p.View(), trail: []string{"unpick"}}, nil
		},
	}
	walk = staged("walk", "walk", pickedView)
)

var (
	evaluate = staged("evaluate", "evaluate", graphView)
	format   = withTrail(staged("format", "format", parsedView))
	calc     = withJudge(logged(steered[Script]("calc", "calc")), malformed)
	outline  = staged("outline", "outline", parsedView)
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

var ladderFlaws = []any{malformed, circular, dangling}

// parse2 is a copy of parse under another name.
func parse2() hypercase.Converter[Script, *Parsed] {
	p := parse
	p.Name = "parse2"
	return p
}

func ladder(p decl.Project, tests ...any) {
	hypercase.Register(append([]any{p, rootPkg, scriptType, own(tests...)}, ladderFlaws...)...)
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

// writing returns a copy of the converter l whose Outputs declare, beside
// converterOutputs, the files it writes from its <converter>/write/ tree.
func writing[In, Out any](l hypercase.Converter[In, Out]) hypercase.Converter[In, Out] {
	l.Outputs = append(slices.Clone(l.Outputs), renderOutput)
	return l
}

// A Row is a file of a script's rows/ tree.
type Row struct{ name string }

// A Pair is two values, of a generic type, which each language names with
// its type arguments, each spelled its own way.
type Pair[A, B any] struct {
	First  A
	Second B
}

var (
	// rows makes a slice, a stage with no name of its own.
	rows = hypercase.Converter[Script, []*Row]{
		Name:        "rows",
		Description: "Lists the script's rows/ tree, a row a file.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, in Script) ([]*Row, error) {
			names, err := fs.Glob(in, "rows/*")
			var out []*Row
			for _, n := range names {
				out = append(out, &Row{name: n})
			}
			return out, err
		},
	}
	// pair makes a value of a generic type.
	pair = hypercase.Converter[Script, Pair[int, string]]{
		Name:        "pair",
		Description: "Pairs the count of the script's rows/ files with the pattern that finds them.",
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, in Script) (Pair[int, string], error) {
			names, err := fs.Glob(in, "rows/*")
			return Pair[int, string]{len(names), "rows/*"}, err
		},
	}
	// deref makes a Parsed of parse's *Parsed: another type of the name
	// Parsed.
	deref = hypercase.Converter[*Parsed, Parsed]{
		Name:        "deref",
		Description: "Copies the parsed script.",
		Run:         func(_ *hypercase.T, p *Parsed) (Parsed, error) { return *p, nil },
	}
	// textTemplates and htmlTemplates make maps of text/template's and
	// html/template's Template: two types of the name map[string]*Template.
	textTemplates = hypercase.Converter[*Parsed, map[string]*template.Template]{
		Name:        "text-templates",
		Description: "Makes no text templates.",
		Run: func(*hypercase.T, *Parsed) (map[string]*template.Template, error) {
			return nil, nil
		},
	}
	htmlTemplates = hypercase.Converter[*Parsed, map[string]*htmltemplate.Template]{
		Name:        "html-templates",
		Description: "Makes no HTML templates.",
		Run: func(*hypercase.T, *Parsed) (map[string]*htmltemplate.Template, error) {
			return nil, nil
		},
	}
)

// converterRegistrations are step 6's declaration sets, by name.
var converterRegistrations = map[string]func(){
	// The types each language's registries name alike: a corpus type, a
	// converter's input and product, and a suite's input; and rows's
	// product too, a slice, which each language spells its own way, and
	// pair's, a generic type, whose type arguments each language spells its
	// own way.
	"langs-types":      func() { hypercase.Register(project, rootPkg, malformed, scriptType, own(parse, format)) },
	"langs-types-rows": func() { hypercase.Register(project, rootPkg, malformed, scriptType, own(parse, format, rows)) },
	"langs-types-pair": func() { hypercase.Register(project, rootPkg, malformed, scriptType, own(parse, format, pair)) },

	"ladder":          func() { ladder(project, parse, resolve, evaluate, format, calc) },
	"ladder-shuffled": func() { ladder(project, format, calc, resolve, evaluate, parse) },
	"ladder-mutate":   func() { ladder(project, parse, resolve, evaluate, format, calc, mutate) },
	"ladder-render":   func() { ladder(projectRender, parse, resolve, evaluate, format, calc) },
	"ladder-writes":   func() { ladder(project, writing(parse), resolve, evaluate, format, calc) },

	// Packages over one shared ladder: a owns the converters, b uses parse.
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
		hypercase.Register(append([]any{project, scriptType, own(parse2(), evaluate), hypercase.Use(resolve)}, ladderFlaws...)...)
	},
	// ladder-a-uses-producer reaches resolve as ladder-b-producer does, by
	// using parse2, in place of owning parse.
	"ladder-a-uses-producer": func() {
		hypercase.Register(append([]any{project, rootPkg, scriptType, own(resolve, pathsCheck), hypercase.Use(parse2())}, ladderFlaws...)...)
	},
	// ladder-b-shared-producer reaches resolve as . does, by using parse.
	"ladder-b-shared-producer": func() {
		hypercase.Register(append([]any{project, scriptType, own(evaluate), hypercase.Use(parse, resolve)}, ladderFlaws...)...)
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
	"fs-converter": func() {
		hypercase.Register(project, rootPkg, scriptType, own(hypercase.Converter[fs.FS, *Parsed]{
			Name: "parse-raw", Description: "Parses the raw view.",
			Run: func(_ *hypercase.T, in fs.FS) (*Parsed, error) { return &Parsed{view: in}, nil },
		}))
	},
	"two-types": func() {
		hypercase.Register(project, rootPkg, malformed, scriptType, gridType, own(parse, gridParse, format))
	},

	// Refusals.
	"fs-product": func() {
		hypercase.Register(project, scriptType, own(hypercase.Converter[Script, Other]{
			Name: "copy", Description: "Copies the script.",
			Run: func(_ *hypercase.T, in Script) (Other, error) { return Other{in.FS}, nil },
		}))
	},
	"one-name-two-types": func() { hypercase.Register(project, scriptType, own(parse, deref)) },
	"one-name-two-maps":  func() { hypercase.Register(project, scriptType, own(parse, textTemplates, htmlTemplates)) },
	"converter-no-run": func() {
		hypercase.Register(project, scriptType, own(hypercase.Converter[Script, *Parsed]{Name: "parse", Description: "Parses nothing."}))
	},
	"converter-stdout": func() {
		l := parse
		l.Outputs = append(slices.Clone(l.Outputs), decl.Output{Pattern: "stdout.txt", Description: "What it prints.", Inputs: decl.AllInputs})
		hypercase.Register(project, scriptType, own(l))
	},
	"converter-txt": func() {
		l := parse
		l.Outputs = append(slices.Clone(l.Outputs), decl.Output{Pattern: "*.txt", Description: "Its renderings.", Inputs: decl.AllInputs})
		hypercase.Register(project, scriptType, own(l))
	},
	"converter-bad-name": func() {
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
	"converter-suite-name": func() { hypercase.Register(project, scriptType, own(parse, withName(calc, "parse"))) },
	"converter-suite-name-calls": func() {
		hypercase.Register(project, scriptType, own(withName(calc, "parse")))
		hypercase.Register(own(parse))
	},
	"two-converters-name": func() {
		g := gridParse
		g.Name = "parse"
		hypercase.Register(project, scriptType, gridType, own(parse, g))
	},
	"own-and-use": func() { hypercase.Register(project, scriptType, own(parse), hypercase.Use(parse)) },
	"own-and-use-calls": func() {
		hypercase.Register(project, scriptType, hypercase.Use(parse))
		hypercase.Register(own(parse))
	},
	"bare-converter": func() { hypercase.Register(project, scriptType, parse) },
	"use-suite":      func() { hypercase.Register(project, scriptType, hypercase.Use(calc)) },
	"own-other":      func() { hypercase.Register(project, scriptType, own(malformed)) },

	// Relations and descriptions.
	"converter-reads-unregistered": func() { hypercase.Register(project, rootPkg, scriptType, own(parse)) },
	"converter-reads-later": func() {
		hypercase.Register(project, rootPkg, scriptType, own(parse))
		hypercase.Register(malformed)
	},
	"converter-only": func() { hypercase.Register(project, rootPkg, malformed, scriptType, own(parse)) },
	"calc-only":      func() { hypercase.Register(project, rootPkg, malformed, scriptType, own(calc)) },
	// grid-converter registers a corpus type and a converter over it, and
	// no suite.
	"grid-converter": func() { hypercase.Register(project, gridType, own(gridParse)) },
	"converter-nodesc": func() {
		l := parse
		l.Description = ""
		l.Outputs = []decl.Output{{Pattern: "error.txt", Description: " ", Inputs: decl.FromPositions}, {Pattern: "stderr.txt", Description: "What it writes.", Inputs: decl.AllInputs}}
		hypercase.Register(project, rootPkg, malformed, decl.Type[Script]{Dir: "script"}, own(l, calc))
	},
}
