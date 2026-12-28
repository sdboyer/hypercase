package hypercase_test

import (
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/sdboyer/hypercase"
)

// The declaration sets of the packages that run their inputs at once.

// A meeting is where the cases a meet instruction names wait for one
// another: full is closed once count cases have come.
type meeting struct {
	count, came int
	full        chan struct{}
}

// meetings are the meetings of the child's run, by name.
var meetings = struct {
	sync.Mutex
	byName map[string]*meeting
}{byName: map[string]*meeting{}}

// meetBound is how long a case waits at a meeting before it fails. The
// cases of inputs that run at once come far sooner, so a case waits this
// long only where its inputs run one at a time, and the case that came
// first would wait for the others forever: the bound ends the run instead.
const meetBound = time.Minute

// meet waits at the meeting the instruction names, "<name> <count>", until
// count cases have come, which only cases that run at once can do. Past
// meetBound, it fails the case, and the run goes on.
func meet(t *hypercase.T, instruction string) {
	name, count, _ := strings.Cut(instruction, " ")
	n, err := strconv.Atoi(count)
	if name == "" || err != nil || n < 1 {
		t.Fatalf("meet: %q names no meeting: give its name, then how many cases meet there", instruction)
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
		t.Fatalf("the %d cases that meet at %s didn't all come within %gs: their inputs didn't run at once", n, name, meetBound.Seconds())
	}
}

// concurrentRegistrations are the declaration sets of the packages that
// run their inputs at once, and of their twins that don't, by name.
var concurrentRegistrations = map[string]func(){
	// concurrent-meet's archives meet, so its cases pass only where its
	// inputs run at once.
	"concurrent-meet": func() {
		hypercase.Register(project, rootPkg, scriptType, hypercase.ConcurrentInputs(), own(echo))
	},
	// concurrent and one-at-a-time are one declaration set, which runs its
	// inputs at once, and one at a time.
	"concurrent": func() {
		perturbations(hypercase.ConcurrentInputs(), perturbationType, own(echoJudged, shout, looped, upper), casesCheck)
	},
	"one-at-a-time": func() {
		perturbations(perturbationType, own(echoJudged, shout, looped, upper), casesCheck)
	},
	"concurrent-twice": func() {
		hypercase.Register(project, hypercase.ConcurrentInputs(), hypercase.ConcurrentInputs())
	},
}
