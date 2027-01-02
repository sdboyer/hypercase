package hypercase_test

import (
	"github.com/sdboyer/hypercase"
)

// CrossChecks' declarations.

// again is a suite that follows the input's do/ tree, as echo does, so its
// hypercase of an input commits the files echo's does.
var again = steered[Script]("again", "do")

var (
	// sameValues compares one file of echo's and shout's hypercases, which an
	// input steers apart.
	sameValues = hypercase.CrossCheck{Name: "same-values", Description: "echo and shout print the same values.", Tests: []string{"echo", "shout"}, Files: []string{"values.txt"}}
	// sameFiles compares every file of echo's and again's hypercases, which
	// are the same on every input.
	sameFiles = hypercase.CrossCheck{Name: "same-files", Description: "echo and again commit the same files.", Tests: []string{"echo", "again"}}
)

// crossChecked registers echo, shout and again, with sameFiles and the cross-check
// given.
func crossChecked(c hypercase.CrossCheck) {
	hypercase.Register(project, rootPkg, scriptFormat, own(echo, shout, again, sameFiles), c)
}

// The tests a cross-check by pattern pairs. echoAgain follows the
// input's do/ tree, as echo does, and shoutAgain its shout/ tree, as shout
// does, so each commits its twin's files; shoutAgainDo follows do/, so it
// differs from shout where echo does. loneAgain has no twin.
var (
	echoAgain    = steered[Script]("echo-again", "do")
	shoutAgain   = steered[Script]("shout-again", "shout")
	shoutAgainDo = steered[Script]("shout-again", "do")
	loneAgain    = steered[Script]("lone-again", "do")
)

// twins pairs each test whose name ends in -again with its twin, over one
// file.
var twins = hypercase.CrossCheck{Name: "twins", Description: "Each test whose name ends in -again prints its twin's values.", Tests: []string{"*-again", "*"}, Files: []string{"values.txt"}}

// changed returns sameValues after fn changes it.
func changed(fn func(c *hypercase.CrossCheck)) hypercase.CrossCheck {
	c := sameValues
	fn(&c)
	return c
}

var crossCheckRegistrations = map[string]func(){
	"cross-checks": func() { crossChecked(sameValues) },
	// same-values over every file of echo's and shout's hypercases, whose
	// inputs files differ on every input.
	"cross-check-every-file": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Files = nil })) },
	// same-values over a test no package registers.
	"cross-check-unknown-test": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"echo", "nosuch"} })) },
	// same-values over two tests no package registers.
	"cross-check-no-hypercases": func() {
		crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"nosuch", "nothing"} }))
	},
	// same-values in ., which registers echo, where ./b registers shout.
	"cross-checks-a": func() { hypercase.Register(project, rootPkg, scriptFormat, own(echo), sameValues) },
	"cross-checks-b": func() { hypercase.Register(project, scriptFormat, own(shout)) },

	// twins, over echo-again and echo, and shout-again and shout; again
	// is no test *-again matches.
	"cross-check-patterns": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(echo, shout, again, echoAgain, shoutAgain), twins)
	},
	// twins, where shout-again prints echo's values.
	"cross-check-patterns-differ": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(echo, shout, echoAgain, shoutAgainDo), twins)
	},
	// twins, where lone-again has no twin.
	"cross-check-pattern-no-partner": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(echo, echoAgain, loneAgain), twins)
	},
	// A first pattern that matches no test.
	"cross-check-pattern-no-match": func() {
		c := twins
		c.Tests = []string{"*-twice", "*"}
		hypercase.Register(project, rootPkg, scriptFormat, own(echo, shout), c)
	},

	// CrossChecks that break a rule.
	"cross-check-bad-name":         func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Name = "Same" })) },
	"cross-check-one-test":         func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"echo"} })) },
	"cross-check-bad-test":         func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"echo", "Shout"} })) },
	"cross-check-bad-pattern":      func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"ech*", "*"} })) },
	"cross-check-name-and-pattern": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"*-again", "echo"} })) },
	"cross-check-star-first":       func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"*", "*-again"} })) },
	"cross-check-test-twice": func() {
		crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"echo", "shout", "echo"} }))
	},
	"cross-check-empty-file": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Files = []string{"values.txt", ""} })) },
	"cross-check-file-twice": func() {
		crossChecked(changed(func(c *hypercase.CrossCheck) { c.Files = []string{"values.txt", "values.txt"} }))
	},
	"cross-check-twice":          func() { crossChecked(sameFiles) },
	"cross-check-no-description": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Description = " " })) },
	// A corpus check and a cross-check of one name, in each order.
	"cross-check-and-check": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(echo, shout), steeredCheck("same-values", nil, nil), sameValues)
	},
	"check-and-cross-check": func() {
		hypercase.Register(project, rootPkg, scriptFormat, own(echo, shout), sameValues, steeredCheck("same-values", nil, nil))
	},
}
