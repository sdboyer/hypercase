package hypercase_test

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/root"
)

// The fixtures' declarations. The child registers one set, chosen by name.

var project = decl.Project{UpdateVar: fixtureUpdate, Positions: steeredPositions}

var rootPkg = hypercase.RootPackage()

var own = hypercase.Own

// The fixtures' formats.
type (
	// Script holds the archives of testdata/script/, trees of instructions
	// that the fixtures' tests follow.
	Script struct{ fs.FS }
	// Other and Later are the types of formats of other directories.
	Other struct{ fs.FS }
	Later struct{ fs.FS }
)

var (
	scriptFormat = decl.Format[Script]{Dir: "script", Description: "Trees of instructions, under in/<tree>/, that the fixtures' tests follow."}
	otherFormat  = decl.Format[Other]{Dir: "other", Description: "Trees of instructions, in another directory."}
	laterFormat  = decl.Format[Later]{Dir: "later", Description: "Trees of instructions, in a directory with no archive yet."}
)

// steered returns a suite its inputs steer, over a format. Each file
// under the input view's <tree>/ is an instruction:
//
//	<tree>/out/<path>      returned as the output <path>
//	<tree>/nonl/<path>     returned as <path>, less its final newline
//	<tree>/crlf/<path>     returned as <path>, with CRLF line endings
//	<tree>/extranl/<path>  returned as <path>, with one more newline
//	<tree>/marker/<path>   returned as <path>, with a line shaped like a section marker
//	<tree>/twice/<path>    returned as <path>, twice
//	<tree>/up/<path>       returned as ../<path>, outside the hypercase's directory
//	<tree>/stdout          written to stdout
//	<tree>/stderr          written to stderr
//	<tree>/error           written as the error, less its final newline
//	<tree>/input-fault     written as a decl.InputFault, wrapped, less its final newline
//	<tree>/panic           panicked with, less its final newline
//	<tree>/panic-deeper    panicked with, less its final newline, by
//	                       panicDeeper, a function of its own
//	<tree>/fatal           given to t.Fatal
//	<tree>/errorf          given to t.Errorf, less its final newline
//	<tree>/fail            calls t.Fail, which gives no text
//	<tree>/skip            given to t.Skip
//	<tree>/subtest         given to t.Run as the subtest's name
//	<tree>/parallel        calls t.Parallel
//	<tree>/nil-error       calls t.WriteError with a nil error
//	<tree>/error-twice     written as the error twice, less its final newline
//	<tree>/has-none        calls t.Has with no flaw
//	<tree>/tempdir         written as dir.txt: the path of a t.TempDir
//	<tree>/archive         written as archive.txt: the archive's name
//	<tree>/edit            names a section of the archive, or "comment", or
//	                       a file under testdata/hypercase/ by its path
//	                       from the corpus root, then optionally a line:
//	                       the run adds the line, or "edited", to it on
//	                       disk, as a person's edit during the run would
//	<tree>/meet            names a meeting, then how many hypercases meet there:
//	                       the run waits until that many have come
//	<tree>/probe           read by withProbe's probe, and ignored by the run
//	<tree>/probe-panic     read by withProbe's probe, and ignored by the run
//	<tree>/ranges/<path>   read by steeredInputs, as steeredRanges reads it,
//	                       in place of its own map of <path>, and ignored by
//	                       the run
//
// Each output file comes from the instructions that make it, as
// steeredInputs maps it, and error.txt from where its error points, as
// steeredPositions finds it.
func steered[T ~struct{ fs.FS }](name, tree string) hypercase.Suite[T] {
	return hypercase.Suite[T]{
		Name:        name,
		Description: "Does what the input's " + tree + "/ tree says.",
		Outputs:     steeredOutputs(tree),
		Run:         func(t *hypercase.T, in T) { runSteered(t, tree, struct{ fs.FS }(in).FS) },
	}
}

// steeredOutputs are the output declarations of a suite that follows the
// input's <tree>/ tree.
func steeredOutputs(tree string) []decl.Output {
	in := steeredInputs(tree)
	return []decl.Output{
		{Pattern: "values.txt", Description: "The values the input's instructions give.", Inputs: in},
		{Pattern: "?.txt", Description: "A file the input's instructions name with one letter.", Inputs: in},
		{Pattern: "dir.txt", Description: "The path of a temp dir the run made.", Inputs: in},
		{Pattern: "archive.txt", Description: "The archive's name, as the run received it.", Inputs: in},
		{Pattern: "error.txt", Description: "The error the input's instructions give.", Inputs: decl.FromPositions},
		{Pattern: "stdout.txt", Description: "What the input's instructions write to stdout.", Inputs: in},
		{Pattern: "stderr.txt", Description: "What the input's instructions write to stderr.", Inputs: in},
	}
}

// steeredKinds are the kinds of instruction under <tree>/ that make the
// output file below them: <tree>/<kind>/<path> makes <path>.
var steeredKinds = []string{"out", "nonl", "crlf", "extranl", "marker", "twice"}

// steeredInputs maps a file a steered suite returns to the instructions
// under <tree>/ that make it, each whole: <tree>/<kind>/<path> for a
// kind that makes <path>, and <tree>/stdout, <tree>/stderr,
// <tree>/tempdir and <tree>/archive for stdout.txt, stderr.txt, dir.txt
// and archive.txt. Where the view holds <tree>/ranges/<path>, it maps
// <path> as steeredRanges reads that file instead.
func steeredInputs(tree string) decl.InputsFunc {
	return func(in fs.FS, p string) ([]decl.Range, error) {
		if rs, ok, err := steeredRanges(in, tree+"/ranges/"+p); ok {
			return rs, err
		}
		var from []string
		for _, kind := range steeredKinds {
			from = append(from, tree+"/"+kind+"/"+p)
		}
		switch p {
		case "stdout.txt":
			from = append(from, tree+"/stdout")
		case "stderr.txt":
			from = append(from, tree+"/stderr")
		case "dir.txt":
			from = append(from, tree+"/tempdir")
		case "archive.txt":
			from = append(from, tree+"/archive")
		}
		var rs []decl.Range
		for _, f := range from {
			// A directory, such as <tree>/out/<path> when the run also
			// returns <path>/x, makes nothing at <path>.
			if info, err := fs.Stat(in, f); err == nil && !info.IsDir() {
				rs = append(rs, decl.Range{Path: f})
			}
		}
		return rs, nil
	}
}

// steeredRanges reads the ranges a file of the input view states, in
// place of an InputsFunc's own, and ok, where the view has the file. Each
// line is a range, "<start> <end> <path>", whose path may be empty; or
// "error <text>", which it returns as the error; or "panic <text>", which
// it panics with.
func steeredRanges(in fs.FS, file string) (rs []decl.Range, ok bool, err error) {
	data, err := fs.ReadFile(in, file)
	if err != nil {
		return nil, false, nil
	}
	for _, line := range strings.Split(strings.TrimSuffix(string(data), "\n"), "\n") {
		if text, ok := strings.CutPrefix(line, "error "); ok {
			return nil, true, errors.New(text)
		}
		if text, ok := strings.CutPrefix(line, "panic "); ok {
			panic(text)
		}
		fields := strings.SplitN(line, " ", 3)
		if len(fields) < 2 {
			panic(fmt.Sprintf("%s: %q is no range", file, line))
		}
		start, err1 := strconv.Atoi(fields[0])
		end, err2 := strconv.Atoi(fields[1])
		if err1 != nil || err2 != nil {
			panic(fmt.Sprintf("%s: %q is no range", file, line))
		}
		r := decl.Range{Start: start, End: end}
		if len(fields) == 3 {
			r.Path = fields[2]
		}
		rs = append(rs, r)
	}
	return rs, true, nil
}

// steeredPositions is the fixtures' Positions: each line of an error's
// text of the form "at <start> <end> <path>" is a range of the lines from
// start to end of the file at path, the rest of the line; and a line "at
// panic <text>" panics with the text. A path under the root that the
// view's file loader/root names, an absolute path as a loader's positions
// give, is of the file at the rest of the path.
func steeredPositions(in fs.FS, err error) []decl.Range {
	var root string
	if data, e := fs.ReadFile(in, "loader/root"); e == nil {
		root = strings.TrimSuffix(string(data), "\n") + "/"
	}
	var rs []decl.Range
	for _, line := range strings.Split(err.Error(), "\n") {
		rest, ok := strings.CutPrefix(line, "at ")
		if !ok {
			continue
		}
		if text, ok := strings.CutPrefix(rest, "panic "); ok {
			panic(text)
		}
		start, rest, _ := strings.Cut(rest, " ")
		end, p, _ := strings.Cut(rest, " ")
		s, err1 := strconv.Atoi(start)
		e, err2 := strconv.Atoi(end)
		if err1 != nil || err2 != nil {
			continue
		}
		if under, ok := strings.CutPrefix(p, root); ok {
			p = under
		}
		rs = append(rs, decl.Range{Path: p, Start: s, End: e})
	}
	return rs
}

var (
	echo  = steered[Script]("echo", "do")
	shout = steered[Script]("shout", "shout")
)

// steeredErrs are the errors steered runs wrote, by the T of each, which
// withJudge reads through steeredErrOf. A package that registers
// hypercase.ConcurrentInputs runs several steered runs at once.
var steeredErrs sync.Map

// steeredErrOf is the error the steered run of t wrote, or nil.
func steeredErrOf(t *hypercase.T) error {
	if err, ok := steeredErrs.Load(t); ok {
		return err.(error)
	}
	return nil
}

// runSteered runs the instructions of an input's tree, by the file under it
// each is in: out/<path> writes <path>, error writes the error, errorf
// fails the hypercase with its text, and fail-on fails it where a file that
// out/ writes contains its text, as a perturbation's variant may where the
// base doesn't; fail-on/<test> does so only in that test's hypercase.
// input-fault writes a decl.InputFault of its text, wrapped, as the error.
// concurrent fails with its text, reads circular and writes to stderr
// from goroutines of the run's own, 1024 times in all; has asks Has of a
// flaw named by its text, which no package registers; late fails
// with its text from a goroutine the run doesn't wait for, once the run
// has returned, and prints what that panics with; cleanup fails with its
// text from a cleanup; subtest-go calls T.Run from a goroutine of the
// run's; and subtest-go-stalled does too, from one whose deferred calls
// let the run go on as T.Run's panic unwinds, and then never return. The
// other cleanup- instructions register cleanups that write to stderr:
// cleanup-order three, which number themselves; cleanup-fatal and
// cleanup-panic one, before the run calls Fatal, or panics, with its text;
// cleanup-failnow two, the first to run calling Fatal with its text first;
// and cleanup-context one, which writes whether the run's Context is
// canceled, as the run does. cleanup-panics registers a cleanup that
// panics, then panics, each with its text; cleanup-goexit one that calls
// runtime.Goexit; cleanup-goexit-fatal and cleanup-goexit-skip one that
// calls runtime.Goexit, before the run calls Fatal, or Skip, with its
// text; cleanup-goexit-panic two, the first to run calling runtime.Goexit
// and the second panicking with its text; cleanup-panic-parallel one
// that panics with its text, before the run calls T.Parallel; and
// cleanup-tb-failnow-panic one that panics with its text, before the run
// calls the FailNow of the testing.TB T embeds; and cleanup-tb-failnow
// one that calls that FailNow. tb-skipnow calls the SkipNow of that
// testing.TB, and tb-errorf its Errorf, with its text. meet waits at the
// meeting its text names, as meet does.
func runSteered(t *hypercase.T, tree string, in fs.FS) {
	var failOn string
	wrote := map[string][]byte{}
	paths, err := archive.Paths(in)
	if err != nil {
		t.Fatal(err)
	}
	for _, p := range paths {
		rest, ok := strings.CutPrefix(p, tree+"/")
		if !ok {
			continue
		}
		data, err := fs.ReadFile(in, p)
		if err != nil {
			t.Fatal(err)
		}
		text := strings.TrimSuffix(string(data), "\n")
		kind, sub, _ := strings.Cut(rest, "/")
		switch kind {
		case "out":
			t.WriteFile(sub, data)
			wrote[sub] = data
		case "fail-on":
			if sub == "" || sub == path.Base(t.Name()) {
				failOn = text
			}
		case "nonl":
			t.WriteFile(sub, bytes.TrimSuffix(data, []byte("\n")))
		case "crlf":
			t.WriteFile(sub, bytes.ReplaceAll(data, []byte("\n"), []byte("\r\n")))
		case "extranl":
			t.WriteFile(sub, append(bytes.Clone(data), '\n'))
		case "marker":
			t.WriteFile(sub, append(bytes.Clone(data), "-- x --\n"...))
		case "twice":
			t.WriteFile(sub, data)
			t.WriteFile(sub, data)
		case "up":
			t.WriteFile("../"+sub, data)
		case "stdout":
			fmt.Fprint(t.Stdout(), string(data))
		case "stderr":
			fmt.Fprint(t.Stderr(), string(data))
		case "error":
			err := errors.New(text)
			steeredErrs.Store(t, err)
			t.WriteError(err)
		case "input-fault":
			err := fmt.Errorf("reading the view: %w", &decl.InputFault{Err: errors.New(text)})
			steeredErrs.Store(t, err)
			t.WriteError(err)
		case "panic":
			panic(text)
		case "panic-deeper":
			panicDeeper(text)
		case "fatal":
			t.Fatal(text)
		case "errorf":
			t.Errorf("%s", text)
		case "fail":
			t.Fail()
		case "skip":
			t.Skip(text)
		case "subtest":
			t.Run(text, func(*hypercase.T) {})
		case "parallel":
			t.Parallel()
		case "nil-error":
			t.WriteError(nil)
		case "error-twice":
			t.WriteError(errors.New(text))
			t.WriteError(errors.New(text))
		case "has-none":
			t.Has()
		case "cleanup":
			t.Cleanup(func() { t.Errorf("%s", text) })
		case "cleanup-order":
			for i := range 3 {
				t.Cleanup(func() { fmt.Fprintf(t.Stderr(), "cleanup %d\n", i+1) })
			}
		case "cleanup-fatal":
			t.Cleanup(func() { fmt.Fprintln(t.Stderr(), "cleaned up") })
			t.Fatal(text)
		case "cleanup-panic":
			t.Cleanup(func() { fmt.Fprintln(t.Stderr(), "cleaned up") })
			panic(text)
		case "cleanup-failnow":
			t.Cleanup(func() { fmt.Fprintln(t.Stderr(), "the next cleanup ran") })
			t.Cleanup(func() {
				t.Fatal(text)
				fmt.Fprintln(t.Stderr(), "the cleanup went on past Fatal")
			})
		case "cleanup-context":
			ctx := t.Context()
			fmt.Fprintln(t.Stderr(), "run:", ctx.Err())
			t.Cleanup(func() { fmt.Fprintln(t.Stderr(), "cleanup:", ctx.Err()) })
		case "cleanup-panics":
			t.Cleanup(func() { panic("cleanup: " + text) })
			panic(text)
		case "cleanup-goexit":
			t.Cleanup(runtime.Goexit)
		case "cleanup-goexit-panic":
			t.Cleanup(func() { panic(text) })
			t.Cleanup(runtime.Goexit)
		case "cleanup-goexit-fatal":
			t.Cleanup(runtime.Goexit)
			t.Fatal(text)
		case "cleanup-goexit-skip":
			t.Cleanup(runtime.Goexit)
			t.Skip(text)
		case "cleanup-panic-parallel":
			t.Cleanup(func() { panic(text) })
			t.Parallel()
		case "cleanup-tb-failnow-panic":
			t.Cleanup(func() { panic(text) })
			t.TB.FailNow()
		case "cleanup-tb-failnow":
			t.Cleanup(t.TB.FailNow)
		case "tb-skipnow":
			t.TB.SkipNow()
		case "tb-errorf":
			t.TB.Errorf("%s", text)
		case "subtest-go":
			// The run waits for a return that T.Run's panic never makes,
			// so the panic ends the test binary. A deferred close would
			// run as the panic unwinds, and let the run return, racing
			// the panic to the test binary's exit, as subtest-go-stalled
			// shows: sync.WaitGroup.Go calls no Done on a panic for this
			// reason.
			done := make(chan struct{})
			go func() {
				t.Run(text, func(*hypercase.T) {})
				close(done)
			}()
			<-done
		case "subtest-go-stalled":
			// The deferred close runs as T.Run's panic unwinds, and lets
			// the run return; the deferred stall after it keeps the
			// runtime from printing the panic, so the test binary exits
			// through os.Exit, which waits for no panicking goroutine.
			done := make(chan struct{})
			go func() {
				defer func() { select {} }()
				defer close(done)
				t.Run(text, func(*hypercase.T) {})
			}()
			<-done
		case "has":
			t.Has(decl.Flaw{Name: text, Description: "A flaw no package registers."})
		case "concurrent":
			var wg sync.WaitGroup
			for range 16 {
				wg.Go(func() {
					for range 64 {
						t.Errorf("%s", text)
						t.Has(circular)
						fmt.Fprintln(t.Stderr(), ".")
					}
				})
			}
			wg.Wait()
		case "late":
			// The hypercase's Go test's own cleanup, which the fixture reaches
			// around T for, comes after the run returned and T's cleanups
			// ran, with the hypercase's verdict made: it lets the goroutine go,
			// and prints what its call panicked with.
			start, panicked := make(chan struct{}), make(chan string)
			go func() {
				defer func() { panicked <- fmt.Sprint(recover()) }()
				<-start
				t.Errorf("%s", text)
			}()
			t.TB.Cleanup(func() {
				close(start)
				fmt.Fprintln(os.Stderr, <-panicked)
			})
		case "tempdir":
			t.WriteFile("dir.txt", []byte(t.TempDir()+"\n"))
		case "archive":
			t.WriteFile("archive.txt", []byte(t.Archive()+"\n"))
		case "edit":
			editArchive(t, t.Archive(), text)
		case "meet":
			meet(t, text)
		case "probe", "probe-panic", "ranges":
		default:
			t.Fatalf("%s: no instruction %s", tree, p)
		}
	}
	for _, p := range slices.Sorted(maps.Keys(wrote)) {
		if failOn != "" && bytes.Contains(wrote[p], []byte(failOn)) {
			t.Errorf("%s contains %s", p, failOn)
		}
	}
}

// panicDeeper panics with text, from a function other than runSteered, as
// a panic that moved to another function would.
func panicDeeper(text string) {
	panic(text)
}

// judgeErr is the judgment of a test whose code under test errs exactly on
// the inputs that state one of ps: it fails the test on an error where the
// input states none of them, and on none where it states one.
func judgeErr(t *hypercase.T, err error, ps ...decl.Flaw) {
	var names []string
	for _, p := range ps {
		names = append(names, p.Name)
	}
	switch has := t.Has(ps...); {
	case has && err == nil:
		t.Errorf("no error, and the input states one of %s", strings.Join(names, ", "))
	case !has && err != nil:
		t.Errorf("an error, and the input states none of %s: %v", strings.Join(names, ", "), err)
	}
}

// editArchive adds a line to a section of the archive, or to its comment,
// or to a member of a packed file under testdata/hypercase/, named by its
// location from the corpus root, as subtree.SplitMember splits it, unless
// it already ends with that line. The instruction is the section's name,
// or the member's location, then optionally the line, which is "edited"
// when it is left out.
func editArchive(t testing.TB, archiveName, instruction string) {
	section, line, _ := strings.Cut(instruction, "\n")
	if line == "" {
		line = "edited"
	}
	line += "\n"
	corpus, err := root.Find(".", ".")
	if err != nil {
		t.Fatal(err)
	}
	edit := func(b []byte) []byte {
		if bytes.HasSuffix(b, []byte(line)) {
			return b
		}
		return append(b, line...)
	}
	if strings.HasPrefix(section, "testdata/hypercase/") {
		file, name, ok := subtree.SplitMember(section)
		if !ok {
			t.Fatalf("%s is no member of a packed file", section)
		}
		found := false
		err := subtree.Rewrite(filepath.Join(corpus.Dir(), filepath.FromSlash(file)), func(m map[string][]byte) {
			if data, ok := m[name]; ok {
				found, m[name] = true, edit(data)
			}
		})
		if err != nil {
			t.Fatal(err)
		}
		if !found {
			t.Fatalf("%s has no member %s", file, name)
		}
		return
	}
	p := filepath.Join(corpus.Dir(), "testdata", "script", archiveName+".txtar")
	data, err := os.ReadFile(p)
	if err != nil {
		t.Fatal(err)
	}
	a := archive.Parse(data)
	if section == "comment" {
		a.Comment = edit(a.Comment)
	}
	for i := range a.Sections {
		if a.Sections[i].Name == section {
			a.Sections[i].Data = edit(a.Sections[i].Data)
		}
	}
	if !bytes.Equal(a.Format(), data) {
		if err := archive.Write(p, a); err != nil {
			t.Fatal(err)
		}
	}
}

// withProbe gives a suite the probe that reads the do/ tree: do/probe holds
// the reason it says no, and an empty one says no with no reason;
// do/probe-panic holds what it panics with.
func withProbe(s hypercase.Suite[Script]) hypercase.Suite[Script] {
	s.Probe = func(in Script) (string, bool) { return steeredProbe(in, "do") }
	return s
}

// steeredProbe is the probe that reads a tree: <tree>/probe holds the
// reason it says no, and an empty one says no with no reason;
// <tree>/probe-panic holds what it panics with.
func steeredProbe(in fs.FS, tree string) (string, bool) {
	if data, err := fs.ReadFile(in, tree+"/probe-panic"); err == nil {
		panic(strings.TrimSuffix(string(data), "\n"))
	}
	data, err := fs.ReadFile(in, tree+"/probe")
	if err != nil {
		return "", true
	}
	return strings.TrimSpace(string(data)), false
}

func withName[T any](s hypercase.Suite[T], name string) hypercase.Suite[T] {
	s.Name = name
	return s
}

func withDescription[T any](s hypercase.Suite[T], d string) hypercase.Suite[T] {
	s.Description = d
	return s
}

// withJudge makes a steered suite judge its error by ps, as judgeErr does.
func withJudge[T any](s hypercase.Suite[T], ps ...decl.Flaw) hypercase.Suite[T] {
	run := s.Run
	s.Run = func(t *hypercase.T, in T) {
		run(t, in)
		judgeErr(t, steeredErrOf(t), ps...)
	}
	return s
}

func withCorpus[T any](s hypercase.Suite[T], corpus string) hypercase.Suite[T] {
	s.Corpus = corpus
	return s
}

func withOutputs[T any](s hypercase.Suite[T], os ...decl.Output) hypercase.Suite[T] {
	s.Outputs = os
	return s
}

var (
	circular = decl.Flaw{Name: "circular", Description: "Some cell's formula refers back to itself, directly or through other cells."}
	dangling = decl.Flaw{Name: "dangling", Description: "Some formula refers to a cell the sheet doesn't have."}
	// malformed is registered, and no test of the step 3 to 5 fixtures
	// judges by it.
	malformed = decl.Flaw{Name: "malformed", Description: "Some cell holds neither a number nor a formula."}
	// loop is circular, declared again with another description.
	loop = decl.Flaw{Name: "circular", Description: "A loop."}
)

// registrations are the fixtures' declaration sets, by name.
var registrations = map[string]func(){
	"echo":        func() { hypercase.Register(project, rootPkg, scriptFormat, own(echo)) },
	"echo-nodesc": func() { hypercase.Register(project, rootPkg, scriptFormat, own(withDescription(echo, " \n"))) },
	"bad-name":    func() { hypercase.Register(project, scriptFormat, own(withName(echo, "Echo"))) },
	"two-names":   func() { hypercase.Register(project, scriptFormat, own(echo, echo)) },
	"no-project":  func() { hypercase.Register(scriptFormat, own(echo)) },
	"no-run": func() {
		hypercase.Register(project, scriptFormat, own(hypercase.Suite[Script]{Name: "echo", Description: "Runs nothing."}))
	},
	"two-projects": func() {
		hypercase.Register(project, scriptFormat, own(echo))
		hypercase.Register(project)
	},
	"late":    func() { hypercase.Register(project, rootPkg, scriptFormat, own(echo)) },
	"unknown": func() { hypercase.Register(project, 42) },

	"judged": func() {
		hypercase.Register(project, rootPkg, circular, dangling, malformed, scriptFormat, own(withJudge(echo, circular, dangling)))
	},
	// judged-circular is judged's echo before it reads dangling, with the
	// same registry.
	"judged-circular": func() {
		hypercase.Register(project, rootPkg, circular, dangling, malformed, scriptFormat, own(withJudge(echo, circular)))
	},
	"has-unregistered": func() { hypercase.Register(project, rootPkg, scriptFormat, own(withJudge(echo, circular))) },
	"has-registered-later": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(withJudge(echo, circular, dangling)))
		hypercase.Register(circular, dangling)
	},
	"has-other-description": func() {
		hypercase.Register(project, rootPkg, loop, scriptFormat, own(withJudge(echo, circular)))
	},
	"flaw-nodesc": func() {
		p := decl.Flaw{Name: "circular"}
		hypercase.Register(project, rootPkg, p, scriptFormat, own(withJudge(echo, p)))
	},
	"two-flaws":     func() { hypercase.Register(project, circular, circular) },
	"bad-flaw-name": func() { hypercase.Register(project, decl.Flaw{Name: "Circular", Description: "A loop."}) },

	"echo-shout": func() { hypercase.Register(project, rootPkg, scriptFormat, own(echo, shout)) },
	// echo-shout, with two corpus checks, registered out of name order.
	"echo-shout-checks": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(echo, shout), steeredCheck("none", nil, nil), hypercasesCheck)
	},
	"two-corpora": func() {
		hypercase.Register(project, rootPkg, scriptFormat, otherFormat, own(echo, steered[Other]("shout", "shout")))
	},
	"probe": func() {
		hypercase.Register(project, rootPkg, circular, scriptFormat, own(withJudge(withProbe(echo), circular)))
	},
	"probe-none": func() {
		hypercase.Register(project, rootPkg, circular, scriptFormat, own(withJudge(echo, circular)))
	},
	"nested": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(withOutputs(echo, append(steeredOutputs("do"),
			decl.Output{Pattern: "*/*", Description: "A file one directory down.", Inputs: steeredInputs("do")})...)))
	},
	// unwritable can make each of outputs()'s problems: a.txt matches two
	// declarations, and its RenderError is steered.
	"unwritable": func() {
		hypercase.Register(projectRender, rootPkg, scriptFormat, own(withOutputs(echo, append(steeredOutputs("do"),
			decl.Output{Pattern: "a.txt", Description: "The file a, which ?.txt matches too.", Inputs: steeredInputs("do")},
			decl.Output{Pattern: "*/*", Description: "A file one directory down.", Inputs: steeredInputs("do")})...)))
	},
	"narrow": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(withOutputs(echo,
			decl.Output{Pattern: "values.txt", Description: "The values.", Inputs: steeredInputs("do")},
			decl.Output{Pattern: "?.txt", Description: "A file named with one letter.", Inputs: steeredInputs("do")},
			decl.Output{Pattern: "a.txt", Description: "The file a.", Inputs: steeredInputs("do")},
		)))
	},
	"output-nodesc": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(withOutputs(echo, decl.Output{Pattern: "values.txt", Description: "\n", Inputs: steeredInputs("do")})))
	},
	"bad-pattern": func() {
		hypercase.Register(project, scriptFormat, own(withOutputs(echo, decl.Output{Pattern: "values[.txt", Description: "The values.", Inputs: steeredInputs("do")})))
	},
	"bad-pattern-path": func() {
		hypercase.Register(project, scriptFormat, own(withOutputs(echo, decl.Output{Pattern: "../values.txt", Description: "The values.", Inputs: steeredInputs("do")})))
	},
	"via-pattern": func() {
		hypercase.Register(project, scriptFormat, own(withOutputs(echo, decl.Output{Pattern: "via/echo/values.txt", Description: "The values.", Inputs: steeredInputs("do")})))
	},
	"via-class": func() {
		hypercase.Register(project, scriptFormat, own(withOutputs(echo, decl.Output{Pattern: "[v]ia/echo/*", Description: "The values.", Inputs: steeredInputs("do")})))
	},
	"corpus-set":        func() { hypercase.Register(project, scriptFormat, own(withCorpus(echo, "script"))) },
	"bad-dir":           func() { hypercase.Register(project, decl.Format[Script]{Dir: "Script", Description: "A script."}) },
	"two-roots":         func() { hypercase.Register(project, hypercase.Root("a"), hypercase.Root("b")) },
	"bad-root":          func() { hypercase.Register(project, hypercase.Root("/abs")) },
	"two-root-packages": func() { hypercase.Register(project, rootPkg, rootPkg) },
	"no-root-check":     func() { hypercase.Register(project, scriptFormat, own(echo)) },

	// Packages over one shared corpus: a at the module root, b below it.
	"pkg-a":          func() { hypercase.Register(project, rootPkg, scriptFormat, own(echo)) },
	"pkg-a-noroot":   func() { hypercase.Register(project, scriptFormat, own(echo)) },
	"pkg-a-circular": func() { hypercase.Register(project, rootPkg, circular, scriptFormat, own(echo)) },
	"pkg-b":          func() { hypercase.Register(project, scriptFormat, own(shout)) },
	"pkg-b-gone":     func() { hypercase.Register(project) },
	"root-only":      func() { hypercase.Register(project, rootPkg) },
	"pkg-b-echo":     func() { hypercase.Register(project, scriptFormat, own(withName(shout, "echo"))) },
	"pkg-b-circular": func() { hypercase.Register(project, circular, scriptFormat, own(withJudge(shout, circular))) },
	"pkg-b-loop":     func() { hypercase.Register(project, loop, scriptFormat, own(withJudge(shout, loop))) },
	"pkg-b-root":     func() { hypercase.Register(project, rootPkg, scriptFormat, own(shout)) },
	// pkg-b-root-named names the module root as its corpus root.
	"pkg-b-root-named": func() { hypercase.Register(project, hypercase.Root("."), rootPkg, scriptFormat, own(shout)) },
	"pkg-b-other":      func() { hypercase.Register(project, hypercase.Root("other"), scriptFormat, own(shout)) },
	"pkg-b-later":      func() { hypercase.Register(project, laterFormat, own(steered[Later]("shout", "shout"))) },
	"corp-a":           func() { hypercase.Register(project, hypercase.Root("corp"), rootPkg, scriptFormat, own(echo)) },
	"corp-b":           func() { hypercase.Register(project, hypercase.Root("corp"), rootPkg, scriptFormat, own(shout)) },
	"corp-root-only":   func() { hypercase.Register(project, hypercase.Root("corp"), rootPkg) },

	// Issue links, given out of order.
	"echo-links": func() {
		p := project
		p.IssueLinks = []decl.IssueLink{
			{Pattern: `sheets#(\d+)`, URL: "https://example.com/sheets/issues/$1"},
			{Pattern: `recipes#(\d+)`, URL: "https://example.com/recipes/issues/$1"},
		}
		hypercase.Register(p, rootPkg, scriptFormat, own(echo))
	},
	"bad-link-pattern": func() {
		p := project
		p.IssueLinks = []decl.IssueLink{{Pattern: `sheets#(\d+`, URL: "https://example.com/sheets/issues/$1"}}
		hypercase.Register(p, rootPkg, scriptFormat, own(echo))
	},
	"link-no-url": func() {
		p := project
		p.IssueLinks = []decl.IssueLink{{Pattern: `sheets#(\d+)`, URL: " "}}
		hypercase.Register(p, rootPkg, scriptFormat, own(echo))
	},
}

// duringTest are what some fixtures do in the child's test, before
// hypercase.Test runs.
var duringTest = map[string]func(t *testing.T){
	"late": func(t *testing.T) { hypercase.Register(own(withName(echo, "late"))) },
}

func runTest(t *testing.T) { hypercase.Test(t) }

// fixturePackages names, for each fixture, its packages' directories and
// the registration each runs, so TestFixtureRegistries can check their
// committed registries.
var fixturePackages = map[string][]fixturePkg{
	"basic":           {{".", "echo"}},
	"cant-hold":       {{".", "echo"}},
	"changed":         {{".", "echo"}},
	"descriptions":    {{".", "echo"}},
	"empty":           nil, // a module and its root package, and nothing else
	"error":           {{".", "echo"}},
	"expected":        {{".", "judged"}},
	"fatal":           {{".", "echo"}},
	"form":            {{".", "echo"}},
	"framework-names": {{".", "echo"}},
	"gaps":            {{".", "judged"}},
	"gaps-form":       {{".", "judged"}},
	"missing-error":   {{".", "judged"}},
	"missing-golden":  {{".", "echo"}},
	"newline":         {{".", "echo"}},
	"orphans":         {{".", "echo"}},
	"panic":           {{".", "echo"}},
	"panic-states":    {{".", "judged"}},
	"flaws-form":      {{".", "judged"}},
	"regen":           {{".", "echo"}},
	"skip":            {{".", "echo"}},
	"temp-left":       {{".", "echo"}},
	"tempdir":         {{".", "echo"}},
	"unexpected":      {{".", "judged"}},
	"unknown-flaw":    {{".", "judged"}},
	"unread-flaw":     {{".", "judged"}},
	"weakness":        {{".", "judged"}},

	"two-tests":    {{".", "echo-shout"}},
	"two-corpora":  {{".", "two-corpora"}},
	"probes":       {{".", "probe"}},
	"no-input":     {{".", "probe"}},
	"empty-corpus": {{".", "echo"}},
	"outputs":      {{".", "narrow"}},
	"file-dir":     {{".", "nested"}},
	"shared":       {{".", "pkg-a"}, {"b", "pkg-b"}},

	"ladder":          {{".", "ladder"}},
	"morphism-errors": {{".", "ladder"}},
	"render":          {{".", "ladder-render"}},
	"input-fault":     {{".", "ladder-input-fault"}},
	"params":          {{".", "calc-only"}},
	"two-formats":     {{".", "two-formats"}},
	"shared-ladder":   {{".", "ladder-a"}, {"b", "ladder-b"}},
	"no-archive":      {{".", "morphism-only"}},
	"no-product":      {{".", "picked"}},

	"variants":              {{".", "variants"}},
	"perturbations":         {{".", "perturbations"}},
	"perturbation-failures": {{".", "poke"}},

	"outcomes":         {{".", "outcomes"}},
	"outcome-failures": {{".", "outcomes"}},
	"check-gaps":       {{".", "check-gaps"}},

	"chain":        {{".", "chain"}},
	"chain-render": {{".", "chain-render"}},
	"chain-past":   {{".", "chain-past"}},
	"chain-twice":  {{".", "chain-twice"}},
	"chain-shared": {{".", "chain-a"}, {"b", "chain-b"}},

	"strip": {{".", "strip-a"}, {"b", "strip-b"}},

	"hypotheses":        {{".", "hyp"}},
	"hypotheses-shared": {{".", "hyp"}, {"b", "hyp-b-stated"}},

	"cross-checks":        {{".", "cross-checks"}},
	"cross-checks-shared": {{".", "cross-checks-a"}, {"b", "cross-checks-b"}},

	"langs":       {{".", "raw-pkg-a"}},
	"langs-apart": {{"go", "apart-go"}},

	"concurrent":      {{".", "concurrent"}},
	"concurrent-meet": {{".", "concurrent-meet"}},
}

// fixtureModules names, for each fixture whose Go harness isn't at its
// root, the directory of the module the harness runs in, where it commits
// its go.mod and its root package's test file.
var fixtureModules = map[string]string{
	"langs-apart": "go",
}

type fixturePkg struct{ dir, registration string }
