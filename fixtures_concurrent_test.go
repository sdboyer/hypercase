package hypercase_test

import (
	"fmt"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/sdboyer/hypercase"
)

// The declaration sets of the packages that run their inputs at once.

// A meeting is where the hypercases a meet instruction names wait for one
// another: full is closed once count hypercases have come.
type meeting struct {
	count, came int
	full        chan struct{}
}

// meetings are the meetings of the child's run, by name.
var meetings = struct {
	sync.Mutex
	byName map[string]*meeting
}{byName: map[string]*meeting{}}

// meetBound is how long a hypercase waits at a meeting before it fails. The
// hypercases of inputs that run at once come far sooner, so a hypercase waits this
// long only where its inputs run one at a time, and the hypercase that came
// first would wait for the others forever: the bound ends the run instead.
const meetBound = time.Minute

// meet waits at the meeting the instruction names, "<name> <count>", until
// count hypercases have come, which only hypercases that run at once can do. Past
// meetBound, it fails the hypercase, and the run goes on.
func meet(t *hypercase.T, instruction string) {
	name, count, _ := strings.Cut(instruction, " ")
	n, err := strconv.Atoi(count)
	if name == "" || err != nil || n < 1 {
		t.Fatalf("meet: %q names no meeting: give its name, then how many hypercases meet there", instruction)
	}
	meetings.Lock()
	m := meetings.byName[name]
	if m == nil {
		m = &meeting{count: n, full: make(chan struct{})}
		meetings.byName[name] = m
	}
	m.came++
	if m.came == m.count {
		close(m.full)
	}
	meetings.Unlock()
	select {
	case <-m.full:
	case <-time.After(meetBound):
		t.Fatalf("the %d hypercases that meet at %s didn't all come within %gs: their inputs didn't run at once", n, name, meetBound.Seconds())
	}
}

// setenv and chdir are suites over Script that set what Go's testing
// refuses in a test with a parallel ancestor: the environment, with
// t.Setenv, and the working directory, with t.Chdir. Each fails its hypercase
// where testing refuses the call, as refused tells.
var (
	setenv = hypercase.Suite[Script]{
		Name:        "setenv",
		Description: "Sets an environment variable for the hypercase, with t.Setenv.",
		Run: func(t *hypercase.T, _ Script) {
			refused(t, "t.Setenv", func() { t.Setenv("HYPERCASE_FIXTURE_SETENV", "set") })
		},
	}
	chdir = hypercase.Suite[Script]{
		Name:        "chdir",
		Description: "Changes the working directory for the hypercase to a temp dir, with t.Chdir.",
		Run:         func(t *hypercase.T, _ Script) { refused(t, "t.Chdir", func() { t.Chdir(t.TempDir()) }) },
	}
)

// refused runs set, which calls call, and fails the hypercase where Go's testing
// refuses the call as one in a test below a parallel test: where it panics
// with a value that names t.Parallel. Testing's words for the refusal
// differ between Go's releases, so the hypercase's failure gives only that
// fact. Any other panic goes on.
func refused(t *hypercase.T, call string, set func()) {
	defer func() {
		r := recover()
		if r == nil {
			return
		}
		if !strings.Contains(fmt.Sprint(r), "t.Parallel") {
			panic(r)
		}
		t.Errorf("Go's testing refused %s, with a panic that names t.Parallel.", call)
	}()
	set()
}

// concurrentRegistrations are the declaration sets of the packages that
// run their inputs at once, and of their twins that don't, by name.
var concurrentRegistrations = map[string]func(){
	// concurrent-meet's archives meet, so its hypercases pass only where its
	// inputs run at once.
	"concurrent-meet": func() {
		hypercase.Register(project, rootPkg, scriptFormat, hypercase.ConcurrentInputs(), own(echo))
	},
	// concurrent and one-at-a-time are one declaration set, which runs its
	// inputs at once, and one at a time.
	"concurrent": func() {
		perturbations(hypercase.ConcurrentInputs(), perturbationFormat, own(echoJudged, shout, looped, upper), hypercasesCheck)
	},
	"one-at-a-time": func() {
		perturbations(perturbationFormat, own(echoJudged, shout, looped, upper), hypercasesCheck)
	},
	"concurrent-twice": func() {
		hypercase.Register(project, hypercase.ConcurrentInputs(), hypercase.ConcurrentInputs())
	},
	// concurrent-env and one-at-a-time-env are one declaration set, whose
	// suites set the environment and the working directory, which runs
	// its inputs at once, and one at a time.
	"concurrent-env": func() {
		hypercase.Register(project, rootPkg, scriptFormat, hypercase.ConcurrentInputs(), own(echo, setenv, chdir))
	},
	"one-at-a-time-env": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(echo, setenv, chdir))
	},
}
