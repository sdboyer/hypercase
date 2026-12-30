package hypercase_test

import (
	"flag"
	"io/fs"
	"os"
	"os/exec"
	"runtime"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
)

// T.Testing's declarations.

// verdictEnv is the variable through which the child that ChildProcess
// runs finds its verdict file, which no process it starts should see.
const verdictEnv = "HYPERCASE_CHILD_VERDICT"

// readReal reads the instruction <name> under the input's real/ tree, less
// its final newline, and whether the input has it.
func readReal(in fs.FS, name string) (string, bool) {
	b, err := fs.ReadFile(in, "real/"+name)
	return strings.TrimSuffix(string(b), "\n"), err == nil
}

// real is a suite that runs its input's real/ tree's instructions in the
// test T.Testing gives, and writes values.txt with whether that test
// passed, and how many of its subtests ended before Testing returned:
//
//	real/meet           the meeting f waits at, as meet's instruction
//	                    names it, before the instructions below
//	real/fail           given to the test's Error
//	real/skip           given to the test's Skip
//	real/panic          panicked with, in f
//	real/subtest-panic  panicked with, in a subtest f starts
//	real/goroutine-panic
//	                    panicked with, in a goroutine f starts, while f
//	                    waits
//	real/exit           the status f exits with, through os.Exit
//	real/hang           has f wait an hour
//	real/hold           the file where f writes the process id of a
//	                    process it starts, which holds the child's output
//	                    for a minute after f has returned
//	real/parallel       the number of parallel subtests f starts, once it
//	                    has called the test's Parallel itself
//	real/env            has f write env.txt: whether verdictEnv is set
//	real/flags          has f write flags.txt: the test binary's -short,
//	                    its GOMAXPROCS, whether the test has a deadline,
//	                    and the binary's -parallel and -fullpath
//	real/setenv         has f call the test's Setenv and Chdir, and write
//	                    setenv.txt: whether the test refused each
var real = hypercase.Suite[Script]{
	Name:        "real",
	Description: "Runs the input's real/ tree's instructions in a *testing.T of its own.",
	Outputs: []decl.Output{
		{Pattern: "values.txt", Description: "Whether the *testing.T passed, and how many of its subtests had ended when T.Testing returned.", Inputs: decl.AllInputs},
		{Pattern: "env.txt", Description: "Whether the child's verdict variable is set where the *testing.T runs.", Inputs: decl.AllInputs},
		{Pattern: "flags.txt", Description: "The flags the *testing.T runs under: -short, GOMAXPROCS, whether it has a deadline, -parallel and -fullpath.", Inputs: decl.AllInputs},
		{Pattern: "setenv.txt", Description: "Whether the *testing.T refused Setenv, and whether it refused Chdir.", Inputs: decl.AllInputs},
	},
	Run: func(t *hypercase.T, in Script) {
		var ended atomic.Int64
		var env, flags, setenv string
		passed := t.Testing(func(tt *testing.T) {
			if instruction, ok := readReal(in, "meet"); ok {
				meet(tt, instruction)
			}
			if msg, ok := readReal(in, "fail"); ok {
				tt.Error(msg)
			}
			if msg, ok := readReal(in, "skip"); ok {
				tt.Skip(msg)
			}
			if msg, ok := readReal(in, "panic"); ok {
				panic(msg)
			}
			if msg, ok := readReal(in, "subtest-panic"); ok {
				tt.Run("panics", func(*testing.T) { panic(msg) })
			}
			if msg, ok := readReal(in, "goroutine-panic"); ok {
				go func() { panic(msg) }()
				select {}
			}
			if code, ok := readReal(in, "exit"); ok {
				n, _ := strconv.Atoi(code)
				os.Exit(n)
			}
			if _, ok := readReal(in, "hang"); ok {
				time.Sleep(time.Hour)
			}
			if pidFile, ok := readReal(in, "hold"); ok {
				cmd := exec.Command("sleep", "60")
				cmd.Stdout = os.Stdout
				if err := cmd.Start(); err != nil {
					tt.Fatal(err)
				}
				if err := os.WriteFile(pidFile, []byte(strconv.Itoa(cmd.Process.Pid)), 0o644); err != nil {
					tt.Fatal(err)
				}
			}
			if _, ok := readReal(in, "env"); ok {
				_, set := os.LookupEnv(verdictEnv)
				env = verdictEnv + " set: " + strconv.FormatBool(set) + "\n"
			}
			if _, ok := readReal(in, "flags"); ok {
				_, deadline := tt.Deadline()
				flags = "short: " + strconv.FormatBool(testing.Short()) + "\nprocs: " + strconv.Itoa(runtime.GOMAXPROCS(0)) + "\ndeadline: " + strconv.FormatBool(deadline) + "\nparallel: " + flag.Lookup("test.parallel").Value.String() + "\nfullpath: " + flag.Lookup("test.fullpath").Value.String() + "\n"
			}
			if _, ok := readReal(in, "setenv"); ok {
				refused := func(call func()) (refused bool) {
					defer func() { refused = recover() != nil }()
					call()
					return false
				}
				setenv = "Setenv refused: " + strconv.FormatBool(refused(func() { tt.Setenv(verdictEnv+"_SETENV", "1") })) + "\nChdir refused: " + strconv.FormatBool(refused(func() { tt.Chdir(".") })) + "\n"
			}
			if count, ok := readReal(in, "parallel"); ok {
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
		if env != "" {
			t.WriteFile("env.txt", []byte(env))
		}
		if flags != "" {
			t.WriteFile("flags.txt", []byte(flags))
		}
		if setenv != "" {
			t.WriteFile("setenv.txt", []byte(setenv))
		}
	},
}

// Tested is what tested makes: the script, once a *testing.T has passed on
// it.
type Tested struct{ view fs.FS }

var (
	// tested is a value converter whose run calls T.Testing, which fails
	// where the input has real/conv-fail.
	tested = hypercase.Converter[Script, *Tested]{
		Name:        "tested",
		Description: "Passes the script on once a *testing.T of its own has passed on it.",
		Run: func(t *hypercase.T, in Script) (*Tested, error) {
			t.Testing(func(tt *testing.T) {
				if msg, ok := readReal(in, "conv-fail"); ok {
					tt.Error(msg)
				}
			})
			return &Tested{view: in.FS}, nil
		},
	}
	// after is a suite past tested.
	after = hypercase.Suite[*Tested]{
		Name:        "after",
		Description: "Says that the script reached it, past tested.",
		Outputs: []decl.Output{
			{Pattern: "values.txt", Description: "That the script reached the suite.", Inputs: decl.AllInputs},
		},
		Run: func(t *hypercase.T, in *Tested) { t.WriteFile("values.txt", []byte("reached\n")) },
	}
)

// registerTesting registers real, tested and after, with ChildProcess.
func registerTesting() {
	hypercase.Register(project, rootPkg, scriptType, own(real, tested, after), hypercase.ChildProcess())
}

var testingRegistrations = map[string]func(){
	// real, tested and after, with their cases in a child process.
	"testing": registerTesting,
	// testing, where the child's test fails once its cases have run,
	// as a TestMain's check could fail it.
	"testing-after": registerTesting,
	// testing, where the child leaves its verdict file empty once its
	// cases have run, then exits, as a crash while it wrote the verdict
	// would leave it.
	"testing-torn": registerTesting,
	// testing, where the child crashes once its cases have run and it has
	// written its verdict.
	"testing-crash": registerTesting,
	// testing, with ConcurrentInputs too, so the child runs a corpus's
	// archives at once.
	"testing-concurrent": func() {
		hypercase.Register(project, rootPkg, scriptType, own(real, tested, after), hypercase.ChildProcess(), hypercase.ConcurrentInputs())
	},
	// real, with its cases in the test binary's own process.
	"testing-in-process": func() { hypercase.Register(project, rootPkg, scriptType, own(real)) },
	// real, with ChildProcess given twice.
	"testing-twice": func() {
		hypercase.Register(project, rootPkg, scriptType, own(real), hypercase.ChildProcess(), hypercase.ChildProcess())
	},
}

// failAfterCases fails the child's test once its cases have run, through
// a cleanup the child's test registers before them.
func failAfterCases(t *testing.T) {
	if os.Getenv(verdictEnv) != "" {
		t.Cleanup(func() { t.Error("a check after the cases failed") })
	}
}

// crashAfterCases panics in a cleanup the child's test registers before
// its cases, so the child crashes once its cases have run and it has
// written its verdict.
func crashAfterCases(t *testing.T) {
	if os.Getenv(verdictEnv) != "" {
		t.Cleanup(func() { panic("a check after the cases crashed") })
	}
}

// tearVerdict empties the child's verdict file once its cases have run,
// then exits with a crash's status, through a cleanup the child's test
// registers before them: what a crash while the child wrote its verdict
// would leave.
func tearVerdict(t *testing.T) {
	if path := os.Getenv(verdictEnv); path != "" {
		t.Cleanup(func() {
			if err := os.WriteFile(path, nil, 0o666); err != nil {
				t.Error(err)
			}
			os.Exit(2)
		})
	}
}
