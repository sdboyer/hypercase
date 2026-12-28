package hypercase_test

import (
	"io/fs"
	"os"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
)

// T.Testing's declarations.

// real is a suite that runs its input's real/ tree's instructions in the
// test T.Testing gives, and writes values.txt with whether that test
// passed, and how many of its subtests ended before Testing returned:
//
//	real/fail      given to the test's Error
//	real/skip      given to the test's Skip
//	real/panic     panicked with, in f
//	real/exit      the status f exits with, through os.Exit
//	real/parallel  the number of parallel subtests f starts, once it has
//	               called the test's Parallel itself
var real = hypercase.Suite[Script]{
	Name:        "real",
	Description: "Runs the input's real/ tree's instructions in a *testing.T of its own.",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Whether the *testing.T passed, and how many of its subtests had ended when T.Testing returned.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in Script) {
		read := func(name string) (string, bool) {
			b, err := fs.ReadFile(in, "real/"+name)
			return strings.TrimSuffix(string(b), "\n"), err == nil
		}
		var ended atomic.Int64
		passed := t.Testing(func(tt *testing.T) {
			if msg, ok := read("fail"); ok {
				tt.Error(msg)
			}
			if msg, ok := read("skip"); ok {
				tt.Skip(msg)
			}
			if msg, ok := read("panic"); ok {
				panic(msg)
			}
			if code, ok := read("exit"); ok {
				n, _ := strconv.Atoi(code)
				os.Exit(n)
			}
			if count, ok := read("parallel"); ok {
				tt.Parallel()
				n, _ := strconv.Atoi(count)
				for i := range n {
					tt.Run(strconv.Itoa(i), func(tt *testing.T) {
						tt.Parallel()
						time.Sleep(20 * time.Millisecond)
						ended.Add(1)
					})
				}
			}
		})
		t.WriteFile("values.txt", []byte("passed: "+strconv.FormatBool(passed)+"\nsubtests ended: "+strconv.FormatInt(ended.Load(), 10)+"\n"))
	},
}

var testingRegistrations = map[string]func(){
	// real, with its cases in a child process.
	"testing": func() { hypercase.Register(project, rootPkg, scriptType, own(real), hypercase.ChildProcess()) },
	// real, with its cases in the test binary's own process.
	"testing-in-process": func() { hypercase.Register(project, rootPkg, scriptType, own(real)) },
	// real, with ChildProcess given twice.
	"testing-twice": func() {
		hypercase.Register(project, rootPkg, scriptType, own(real), hypercase.ChildProcess(), hypercase.ChildProcess())
	},
}
