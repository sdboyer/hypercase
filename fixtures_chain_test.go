package hypercase_test

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

// Step 10's declarations: file morphisms, whose product is a format's
// input view, committed under via/<morphism>/<lang>/. Export is the type
// of the format of testdata/export/, and the file morphism import makes a
// Script of each export, which step 6's ladder runs on:
//
//	Export → import → Script → parse → *Parsed → resolve → *Graph
//
// The suites list, over Script, and evaluate, over *Graph, run on the
// exports through import. import follows the export's import/ tree:
//
//	import/out/<path>     made as the product's <path>
//	import/nonl/<path>    made as <path>, less its final newline
//	import/marker/<path>  made as <path>, with a line shaped like a
//	                      section marker
//	import/nest/<path>    made as <path>, and as <path>/below, a file
//	                      below it
//	import/space/<path>   made as <path>, with a space after its name
//	import/newline/<path> made as <path>, with a newline and x after its
//	                      name
//	import/dup/<path>     made as <path>, twice
//	import/case/<path>    made as <path>, and as <path> in upper case
//	import/render/<path>  made as <path>, a tree that fails to render
//	import/error          returned as the error, less its final newline
//	import/fail           returned as the error, less its final newline
//	import/coded          a *codedError, with the code it holds, less its
//	                      final newline
//	import/input-fault    returned as a decl.InputFault of its text, less
//	                      its final newline
//	import/panic          panicked with, less its final newline
//	import/ranges/<path>  read by importedFrom, as steeredRanges reads it,
//	                      in place of its own map of the product's <path>
//	import/fail-on        read by import's Run, which fails its hypercase where
//	                      a file of the product contains its text, less
//	                      its final newline
//	import/write/<path>   written by import's Run, with WriteFile, as
//	                      <path> under out/import/go/
//	import/errorf         failed the hypercase with, by import's Run, less its
//	                      final newline
//
// An import/ tree with more than one of error, fail, coded and input-fault
// returns their errors joined, with errors.Join, in that order. An export
// whose import/ tree has none of these is imported as an empty product.
// list reads list/fail-on in its view as import's Run reads import/fail-on,
// and fails where another file of the view contains its text.
type (
	Export   struct{ fs.FS }
	Unpacked struct{ view fs.FS }
)

var unterminated = decl.Flaw{Name: "unterminated", Description: "The export holds a quoted field it never closes."}

// A codedError is an error with a code, which projectCodesAs finds by
// errors.As, through the jenny's wrapping.
type codedError struct{ code string }

func (e *codedError) Error() string { return "an error with the code " + e.code }

var projectCodesAs = decl.Project{
	UpdateVar: fixtureUpdate,
	Positions: steeredPositions,
	Codes: func(err error) []string {
		var c *codedError
		if errors.As(err, &c) {
			return []string{c.code}
		}
		return nil
	},
}

// steerImport is a file morphism's generator, which the export's <name>/
// tree steers.
func steerImport(name string, in fs.FS) (jenny.Files, error) {
	logRun("%s ran", name)
	if data, err := fs.ReadFile(in, name+"/panic"); err == nil {
		panic(strings.TrimSuffix(string(data), "\n"))
	}
	var errs []error
	if data, err := fs.ReadFile(in, name+"/error"); err == nil {
		errs = append(errs, errors.New(strings.TrimSuffix(string(data), "\n")))
	}
	if data, err := fs.ReadFile(in, name+"/fail"); err == nil {
		errs = append(errs, errors.New(strings.TrimSuffix(string(data), "\n")))
	}
	if data, err := fs.ReadFile(in, name+"/coded"); err == nil {
		errs = append(errs, &codedError{code: strings.TrimSuffix(string(data), "\n")})
	}
	if data, err := fs.ReadFile(in, name+"/input-fault"); err == nil {
		errs = append(errs, &decl.InputFault{Err: errors.New(strings.TrimSuffix(string(data), "\n"))})
	}
	switch len(errs) {
	case 0:
	case 1:
		return nil, errs[0]
	default:
		return nil, errors.Join(errs...)
	}
	paths, err := archive.Paths(in)
	if err != nil {
		return nil, err
	}
	files := map[string][]byte{}
	// faulty are files jenny refuses: two at one path, or a tree that
	// fails to render.
	var faulty jenny.Files
	for _, p := range paths {
		data, err := fs.ReadFile(in, p)
		if err != nil {
			return nil, err
		}
		if rest, ok := strings.CutPrefix(p, name+"/dup/"); ok {
			faulty = append(faulty, jenny.NewFile(rest, data), jenny.NewFile(rest, data))
		}
		if rest, ok := strings.CutPrefix(p, name+"/case/"); ok {
			faulty = append(faulty, jenny.NewFile(rest, data), jenny.NewFile(strings.ToUpper(rest), data))
		}
		if rest, ok := strings.CutPrefix(p, name+"/render/"); ok {
			faulty = append(faulty, jenny.NewTree(rest, data, func(d []byte) ([]byte, error) {
				return nil, errors.New("the tree won't render")
			}))
		}
		if rest, ok := strings.CutPrefix(p, name+"/out/"); ok {
			files[rest] = data
		}
		if rest, ok := strings.CutPrefix(p, name+"/nest/"); ok {
			files[rest] = data
			files[rest+"/below"] = data
		}
		if rest, ok := strings.CutPrefix(p, name+"/nonl/"); ok {
			files[rest] = bytes.TrimSuffix(data, []byte("\n"))
		}
		if rest, ok := strings.CutPrefix(p, name+"/marker/"); ok {
			files[rest] = append(data, "-- x --\n"...)
		}
		if rest, ok := strings.CutPrefix(p, name+"/space/"); ok {
			files[rest+" "] = data
		}
		if rest, ok := strings.CutPrefix(p, name+"/newline/"); ok {
			files[rest+"\nx"] = data
		}
	}
	var out jenny.Files
	for _, p := range slices.Sorted(maps.Keys(files)) {
		out = append(out, jenny.NewFile(p, files[p]))
	}
	return append(out, faulty...), nil
}

// failOn fails a hypercase where in holds <name>/fail-on and one of files, by
// path, contains its text, less its final newline: a hypercase whose test
// fails on what some inputs make, as a known gap's does.
func failOn(t *hypercase.T, in fs.FS, name string, files map[string][]byte) {
	data, err := fs.ReadFile(in, name+"/fail-on")
	if err != nil {
		return
	}
	text := strings.TrimSuffix(string(data), "\n")
	for _, p := range slices.Sorted(maps.Keys(files)) {
		if bytes.Contains(files[p], []byte(text)) {
			t.Errorf("%s contains %s", p, text)
		}
	}
}

// rendered is the bytes of each file that renders, by path.
func rendered(files jenny.Files) map[string][]byte {
	out := map[string][]byte{}
	for _, f := range files {
		if data, err := f.Render(); err == nil {
			out[f.Path()] = data
		}
	}
	return out
}

// importProduct declares the product files of the file morphism whose
// jenny steerImport steers as name: each comes from the instruction that
// makes it, as importedFrom maps it.
func importProduct(name string) []decl.Output {
	in := importedFrom(name)
	return []decl.Output{
		{Pattern: "parse/*", Description: "What parse does, as a script's parse/ tree says.", Inputs: in},
		{Pattern: "resolve/*", Description: "What resolve does, as a script's resolve/ tree says.", Inputs: in},
		{Pattern: "evaluate/*", Description: "What evaluate does, as a script's evaluate/ tree says.", Inputs: in},
		{Pattern: "evaluate/out/*", Description: "An output evaluate returns.", Inputs: in},
		{Pattern: "quote/*", Description: "What a renderer of errors quotes.", Inputs: in},
		{Pattern: "names/*", Description: "Files named as a hypercase's own files are.", Inputs: in},
		{Pattern: "inputs/*", Description: "A tree named as a hypercase's inputs file is.", Inputs: in},
		{Pattern: "list/*", Description: "What list does, as a script's list/ tree says.", Inputs: in},
	}
}

// importedFrom maps a product file of the file morphism whose jenny
// steerImport steers as name to the instruction of its input view that
// makes it, whole: <name>/out/<path>. The other instructions make files no
// archive holds, so no product of them is mapped. Where the view holds
// <name>/ranges/<path>, it maps <path> as steeredRanges reads that file
// instead.
func importedFrom(name string) decl.InputsFunc {
	return func(in fs.FS, p string) ([]decl.Range, error) {
		if rs, ok, err := steeredRanges(in, name+"/ranges/"+p); ok {
			return rs, err
		}
		from := name + "/out/" + p
		if _, err := fs.Stat(in, from); err != nil {
			return nil, nil
		}
		return []decl.Range{{Path: from}}, nil
	}
}

// wholeView maps a file to every file of the input view, whole: what list
// lists.
var wholeView = decl.InputsFunc(func(in fs.FS, _ string) ([]decl.Range, error) {
	paths, err := archive.Paths(in)
	if err != nil {
		return nil, err
	}
	var rs []decl.Range
	for _, p := range paths {
		rs = append(rs, decl.Range{Path: p})
	}
	return rs, nil
})

var (
	importOutputs = []decl.Output{{Pattern: "error.txt", Description: "Why the importer errs on the export.", Inputs: decl.FromPositions}}

	importJenny = jenny.For[Export]().New("import", func(in Export) (jenny.Files, error) {
		return steerImport("import", in)
	})
	importMorphism = hypercase.FileMorphism[Export, Script]{
		Name:        "import",
		Description: "Imports the export as a script, as its import/ tree says.",
		Outputs:     importOutputs,
		Product:     importProduct("import"),
		Run: func(t *hypercase.T, in Export) (jenny.Files, error) {
			files, err := importJenny.GenerateWith(t.Calls, in)
			judgeErr(t, err, unterminated)
			failOn(t, in, "import", rendered(files))
			if data, err := fs.ReadFile(in, "import/errorf"); err == nil {
				t.Errorf("%s", strings.TrimSuffix(string(data), "\n"))
			}
			writeSteered(t, "import", in.FS)
			return files, err
		},
	}
	// unpack and repack are a ladder of two morphisms to Script, the
	// second a file morphism: unpack follows the export's unpack/ tree as
	// step 6's morphisms do, and repack its repack/ tree as import does
	// its import/.
	unpack = hypercase.Morphism[Export, *Unpacked]{
		Name:        "unpack",
		Description: "Unpacks the export, as its unpack/ tree says.",
		Outputs:     morphismOutputs,
		Run: func(t *hypercase.T, in Export) (*Unpacked, error) {
			err := steerMorphism(t, "unpack", in)
			judgeErr(t, err, unterminated)
			if err != nil {
				return nil, err
			}
			return &Unpacked{view: in.FS}, nil
		},
	}
	repackJenny = jenny.For[*Unpacked]().New("repack", func(in *Unpacked) (jenny.Files, error) {
		return steerImport("repack", in.view)
	})
	repack = hypercase.FileMorphism[*Unpacked, Script]{
		Name:        "repack",
		Description: "Repacks the unpacked export as a script, as its repack/ tree says.",
		Outputs:     importOutputs,
		Product:     importProduct("repack"),
		Run: func(t *hypercase.T, in *Unpacked) (jenny.Files, error) {
			return repackJenny.GenerateWith(t.Calls, in)
		},
	}
	// importParsed is a second path from Export to *Parsed, beside import
	// then parse.
	importParsed = hypercase.Morphism[Export, *Parsed]{
		Name:        "import-parse",
		Description: "Parses the export without importing it.",
		Outputs:     morphismOutputs,
		Run: func(_ *hypercase.T, in Export) (*Parsed, error) {
			return &Parsed{view: in.FS, trail: []string{"import-parse"}}, nil
		},
	}
	// exportGrid is a file morphism to Export, which import then turns into
	// a Script, so a grid reaches Script through two file morphisms: export
	// follows the grid's export/ tree as import does its import/.
	exportJenny = jenny.For[Grid]().New("export", func(in Grid) (jenny.Files, error) {
		return steerImport("export", in)
	})
	exportGrid = hypercase.FileMorphism[Grid, Export]{
		Name:        "export",
		Description: "Exports the grid, as its export/ tree says.",
		Outputs:     []decl.Output{{Pattern: "error.txt", Description: "Why the exporter errs on the grid.", Inputs: decl.FromPositions}},
		Product: []decl.Output{
			{Pattern: "import/out/quote/*", Description: "What import makes as its product's quote/ tree.", Inputs: importedFrom("export")},
			{Pattern: "import/out/list/*", Description: "What import makes as its product's list/ tree.", Inputs: importedFrom("export")},
			{Pattern: "import/fail-on", Description: "What import's Run fails on.", Inputs: importedFrom("export")},
		},
		Run: func(t *hypercase.T, in Grid) (jenny.Files, error) {
			files, err := exportJenny.GenerateWith(t.Calls, in)
			judgeErr(t, err, unterminated)
			failOn(t, in, "export", rendered(files))
			return files, err
		},
	}

	// list lists its input view, which, past import, is import's product.
	list = hypercase.Suite[Script]{
		Name:        "list",
		Description: "Lists the files of the script's input view, with their bytes.",
		Outputs:     []decl.Output{{Pattern: "files.txt", Description: "How many files the view holds, then each one's path and bytes, quoted.", Inputs: wholeView}},
		Run: func(t *hypercase.T, in Script) {
			paths, err := archive.Paths(in)
			if err != nil {
				t.Fatal(err)
			}
			var b strings.Builder
			fmt.Fprintf(&b, "%d files\n", len(paths))
			for _, p := range paths {
				data, err := fs.ReadFile(in, p)
				if err != nil {
					t.Fatal(err)
				}
				fmt.Fprintf(&b, "%s %q\n", p, data)
			}
			t.WriteFile("files.txt", []byte(b.String()))
			others := map[string][]byte{}
			for _, p := range paths {
				if !strings.HasPrefix(p, "list/") {
					if others[p], err = fs.ReadFile(in, p); err != nil {
						t.Fatal(err)
					}
				}
			}
			failOn(t, in, "list", others)
		},
	}

	// louder uppercases what evaluate returns, and keeps unterminated.
	louder = decl.Perturbation[Export]{
		Name:        "louder",
		Description: "Uppercases every file under import/out/evaluate/out/.",
		Keeps:       []decl.Flaw{unterminated},
		Probe: func(in Export) (string, bool) {
			if m, _ := fs.Glob(in, "import/out/evaluate/out/*"); len(m) == 0 {
				return "the export makes no output of evaluate", false
			}
			return "", true
		},
		Jenny: jenny.For[Export]().New("louder", func(in Export) (jenny.Files, error) {
			paths, err := archive.Paths(in)
			if err != nil {
				return nil, err
			}
			var out jenny.Files
			for _, p := range paths {
				data, err := fs.ReadFile(in, p)
				if err != nil {
					return nil, err
				}
				if strings.HasPrefix(p, "import/out/evaluate/out/") {
					data = bytes.ToUpper(data)
				}
				out = append(out, jenny.NewFile(p, data))
			}
			return out, nil
		}),
	}

	exportFormat      = decl.Format[Export]{Dir: "export", Description: "Exports, whose import/ tree says what the importer makes of them.", Perturbations: []decl.Perturbation[Export]{louder}}
	plainExportFormat = decl.Format[Export]{Dir: "export", Description: exportFormat.Description}

	chainFlaws = []any{malformed, circular, dangling, unterminated}

	// exportCheck finds each committed file of import's product, with its
	// bytes, as a corpus check reads it.
	exportCheck = hypercase.Check{
		Name:        "products",
		Description: "Lists each file of import's committed product.",
		Run: func(hypercases []hypercase.Hypercase) ([]string, error) {
			var findings []string
			for _, c := range hypercases {
				if c.Product == nil {
					continue
				}
				name := c.Corpus + "/" + c.Archive
				if !c.Input.IsBase() {
					name += "/" + c.Input.String()
				}
				for _, p := range slices.Sorted(maps.Keys(c.Product)) {
					findings = append(findings, fmt.Sprintf("%s %s %s %q", name, c.Test, p, c.Product[p]))
				}
			}
			return findings, nil
		},
	}
)

func chain(p decl.Project, items ...any) {
	hypercase.Register(append([]any{p, rootPkg, scriptFormat}, append(chainFlaws, items...)...)...)
}

// chainB registers ./b of the chain-shared fixture, with the Project p.
func chainB(p decl.Project) {
	hypercase.Register(append([]any{p, scriptFormat, exportFormat, hypercase.Use(importMorphism, parse, resolve), own(evaluate, list, louder)}, chainFlaws...)...)
}

// chainRegistrations are step 10's declaration sets, by name.
var chainRegistrations = map[string]func(){
	"chain": func() { chain(project, exportFormat, own(importMorphism, parse, resolve, evaluate, list, louder)) },
	"chain-writes": func() {
		l := importMorphism
		l.Outputs = append(slices.Clone(l.Outputs), renderOutput)
		chain(project, exportFormat, own(l, parse, resolve, evaluate, list, louder))
	},
	// chain-via-writes's import declares an output whose pattern matches
	// paths under via/ and elsewhere, which registration leaves to the run.
	"chain-via-writes": func() {
		l := importMorphism
		l.Outputs = append(slices.Clone(l.Outputs), decl.Output{Pattern: "*/import/quote/*", Description: "A quote, again.", Inputs: decl.AllInputs})
		chain(project, exportFormat, own(l, parse, resolve, evaluate, list, louder))
	},
	// chain-uncalled's import returns its pipeline's files and records no
	// call of it.
	"chain-uncalled": func() {
		l := importMorphism
		l.Run = func(t *hypercase.T, in Export) (jenny.Files, error) { return importJenny.Generate(in) }
		chain(project, exportFormat, own(l, parse, resolve, evaluate, list, louder))
	},
	// chain-uncalled-empty's import returns an empty product, and records
	// no call of its pipeline.
	"chain-uncalled-empty": func() {
		l := importMorphism
		l.Run = func(t *hypercase.T, in Export) (jenny.Files, error) { return nil, nil }
		chain(project, exportFormat, own(l, parse, resolve, evaluate, list, louder))
	},
	"chain-unjudged": func() {
		l := importMorphism
		l.Run = func(t *hypercase.T, in Export) (jenny.Files, error) { return importJenny.GenerateWith(t.Calls, in) }
		chain(project, exportFormat, own(l, parse, resolve, evaluate, list, louder))
	},
	"chain-check": func() {
		chain(project, exportFormat, own(importMorphism, parse, resolve, evaluate, list, louder, exportCheck))
	},
	"chain-paths": func() {
		chain(project, exportFormat, own(importMorphism, parse, resolve, evaluate, list, louder, pathsCheck))
	},
	"chain-twice-paths": func() {
		chain(project, gridFormat, plainExportFormat, own(exportGrid, importMorphism, list, pathsCheck))
	},
	"chain-codes": func() {
		chain(projectCodesAs, exportFormat, own(importMorphism, parse, resolve, evaluate, list, louder))
	},
	"chain-render":    func() { chain(projectRender, plainExportFormat, own(importMorphism, parse, resolve, evaluate)) },
	"chain-past":      func() { chain(project, plainExportFormat, own(unpack, repack, parse, resolve, evaluate, list)) },
	"chain-two-paths": func() { chain(project, plainExportFormat, own(importMorphism, parse, importParsed, printSuite)) },
	"chain-twice":     func() { chain(project, gridFormat, plainExportFormat, own(exportGrid, importMorphism, list)) },

	// Packages over one export corpus: . owns import, parse and resolve,
	// and ./b uses them, and owns evaluate, list and the perturbation louder.
	// In the -render pairs, one package's Project is projectRender.
	"chain-a":        func() { chain(project, exportFormat, own(importMorphism, parse, resolve)) },
	"chain-a-paths":  func() { chain(project, exportFormat, own(importMorphism, parse, resolve, pathsCheck)) },
	"chain-b":        func() { chainB(project) },
	"chain-a-render": func() { chain(projectRender, exportFormat, own(importMorphism, parse, resolve)) },
	// used-fewer-a and -b reach parse and resolve otherwise: . owns them
	// over script alone, and ./b, which uses them, reaches them from
	// export too, through import, which it owns.
	"used-fewer-a": func() { chain(project, own(parse, resolve, pathsCheck)) },
	// used-fewer-a-fixed reaches parse and resolve from export as ./b
	// does, by using import.
	"used-fewer-a-fixed": func() {
		chain(project, plainExportFormat, own(parse, resolve, pathsCheck), hypercase.Use(importMorphism))
	},
	"used-fewer-b": func() {
		hypercase.Register(append([]any{project, scriptFormat, plainExportFormat, own(importMorphism, evaluate), hypercase.Use(parse, resolve)}, chainFlaws...)...)
	},
	// used-unowned-b is used-fewer-b using import, which no package owns,
	// and used-unowned-a-fixed reaches parse and resolve from export as
	// ./b does, by owning import.
	"used-unowned-b": func() {
		hypercase.Register(append([]any{project, scriptFormat, plainExportFormat, own(evaluate), hypercase.Use(importMorphism, parse, resolve)}, chainFlaws...)...)
	},
	"used-unowned-a-fixed": func() { chain(project, plainExportFormat, own(importMorphism, parse, resolve, pathsCheck)) },
	// used-unregistered-b is used-unowned-b registering none of the
	// flaws import reads, which import's owner, used-unowned-a-fixed,
	// registers.
	"used-unregistered-b": func() {
		hypercase.Register(project, scriptFormat, plainExportFormat, malformed, circular, dangling, own(evaluate), hypercase.Use(importMorphism, parse, resolve))
	},
	"chain-b-render": func() { chainB(projectRender) },

	// chain-b-nooutputs is chain-b with a copy of import that declares no
	// outputs.
	"chain-b-nooutputs": func() {
		l := importMorphism
		l.Outputs = nil
		hypercase.Register(append([]any{project, scriptFormat, exportFormat, hypercase.Use(l, parse, resolve), own(evaluate, list, louder)}, chainFlaws...)...)
	},

	// Packages over one grid corpus: . owns export, and ./b uses it, and
	// owns import and list.
	"chain-twice-a": func() { chain(project, gridFormat, plainExportFormat, own(exportGrid)) },
	"chain-twice-b": func() {
		hypercase.Register(append([]any{project, scriptFormat, gridFormat, plainExportFormat, hypercase.Use(exportGrid), own(importMorphism, list)}, chainFlaws...)...)
	},

	// Refusals.
	"file-value-morphism": func() {
		hypercase.Register(project, scriptFormat, plainExportFormat, own(hypercase.Morphism[Export, Script]{
			Name: "import", Description: "Imports the export.",
			Run: func(_ *hypercase.T, in Export) (Script, error) { return Script{in.FS}, nil },
		}))
	},
	"file-no-run": func() {
		l := importMorphism
		l.Run = nil
		hypercase.Register(project, scriptFormat, plainExportFormat, unterminated, own(l))
	},
	"file-no-product": func() {
		l := importMorphism
		l.Product = nil
		hypercase.Register(project, scriptFormat, plainExportFormat, unterminated, own(l))
	},
	"file-product-flat": func() {
		l := importMorphism
		l.Product = []decl.Output{{Pattern: "*", Description: "A file.", Inputs: importedFrom("import")}}
		hypercase.Register(project, scriptFormat, plainExportFormat, unterminated, own(l))
	},
	"file-product-params": func() {
		l := importMorphism
		l.Product = []decl.Output{{Pattern: "params/*", Description: "A parameter.", Inputs: importedFrom("import")}}
		hypercase.Register(project, scriptFormat, plainExportFormat, unterminated, own(l))
	},
	"file-product-pattern": func() {
		l := importMorphism
		l.Product = []decl.Output{{Pattern: "parse/[", Description: "A broken pattern.", Inputs: importedFrom("import")}}
		hypercase.Register(project, scriptFormat, plainExportFormat, unterminated, own(l))
	},
	// file-unregistered registers no format of import's product.
	"file-unregistered": func() {
		hypercase.Register(project, rootPkg, plainExportFormat, unterminated, own(importMorphism))
	},
	"file-product-nodesc": func() {
		l := importMorphism
		l.Product = []decl.Output{{Pattern: "parse/*", Description: " ", Inputs: importedFrom("import")}}
		hypercase.Register(project, rootPkg, scriptFormat, plainExportFormat, unterminated, own(l))
	},
}
