package hypercase_test

import (
	"github.com/sdboyer/hypercase"
)

// Substitutes' declarations.

// second is a substitute of echo that follows the input's sub/ tree, as
// echo follows do/, so an input says what each of the two does.
var second = hypercase.Substitute[Script]{
	Name:        "second",
	Description: "Does what the input's sub/ tree says.",
	Run:         func(t *hypercase.T, in Script) { runSteered(t, "sub", in.FS) },
}

// same is a substitute of echo that follows the input's do/ tree, as echo
// does, so its files are echo's on every input.
var same = hypercase.Substitute[Script]{
	Name:        "same",
	Description: "Does what the input's do/ tree says, as echo does.",
	Run:         func(t *hypercase.T, in Script) { runSteered(t, "do", in.FS) },
}

func withSubstitutes(s hypercase.Suite[Script], subs ...hypercase.Substitute[Script]) hypercase.Suite[Script] {
	s.Substitutes = subs
	return s
}

var substituteRegistrations = map[string]func(){
	"substitutes": func() { hypercase.Register(project, rootPkg, scriptType, own(withSubstitutes(echo, second))) },
	// A substitute that agrees with echo on every input, before one an
	// input steers.
	"substitutes-two": func() { hypercase.Register(project, rootPkg, scriptType, own(withSubstitutes(echo, same, second))) },

	// Substitutes that break a rule.
	"sub-bad-name": func() {
		s := second
		s.Name = "Second"
		hypercase.Register(project, rootPkg, scriptType, own(withSubstitutes(echo, s)))
	},
	"sub-no-run": func() {
		s := second
		s.Run = nil
		hypercase.Register(project, rootPkg, scriptType, own(withSubstitutes(echo, s)))
	},
	"sub-twice": func() {
		hypercase.Register(project, rootPkg, scriptType, own(withSubstitutes(echo, same, second, same)))
	},
	"sub-no-description": func() {
		s := second
		s.Description = " "
		hypercase.Register(project, rootPkg, scriptType, own(withSubstitutes(echo, s)))
	},
}
