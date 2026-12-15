package hypercase_test

import (
	"github.com/sdboyer/hypercase"
)

// CrossChecks' declarations.

// again is a suite that follows the input's do/ tree, as echo does, so its
// case of an input commits the files echo's does.
var again = steered[Script]("again", "do")

var (
	// sameValues compares one file of echo's and shout's cases, which an
	// input steers apart.
	sameValues = hypercase.CrossCheck{Name: "same-values", Description: "echo and shout print the same values.", Tests: []string{"echo", "shout"}, Files: []string{"values.txt"}}
	// sameFiles compares every file of echo's and again's cases, which
	// are the same on every input.
	sameFiles = hypercase.CrossCheck{Name: "same-files", Description: "echo and again commit the same files.", Tests: []string{"echo", "again"}}
)

// crossChecked registers echo, shout and again, with sameFiles and the cross-check
// given.
func crossChecked(c hypercase.CrossCheck) {
	hypercase.Register(project, rootPkg, scriptType, own(echo, shout, again, sameFiles), c)
}

// changed returns sameValues after fn changes it.
func changed(fn func(c *hypercase.CrossCheck)) hypercase.CrossCheck {
	c := sameValues
	fn(&c)
	return c
}

var crossCheckRegistrations = map[string]func(){
	"cross-checks": func() { crossChecked(sameValues) },
	// same-values over every file of echo's and shout's cases, whose
	// inputs files differ on every input.
	"cross-check-every-file": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Files = nil })) },
	// same-values over a test no package registers.
	"cross-check-unknown-test": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"echo", "nosuch"} })) },

	// CrossChecks that break a rule.
	"cross-check-bad-name": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Name = "Same" })) },
	"cross-check-one-test": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"echo"} })) },
	"cross-check-bad-test": func() { crossChecked(changed(func(c *hypercase.CrossCheck) { c.Tests = []string{"echo", "Shout"} })) },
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
		hypercase.Register(project, rootPkg, scriptType, own(echo, shout), steeredCheck("same-values", nil, nil), sameValues)
	},
	"check-and-cross-check": func() {
		hypercase.Register(project, rootPkg, scriptType, own(echo, shout), sameValues, steeredCheck("same-values", nil, nil))
	},
}
