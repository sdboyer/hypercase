package hypercase_test

import (
	"github.com/sdboyer/hypercase"
)

// Claims' declarations.

// again is a suite that follows the input's do/ tree, as echo does, so its
// case of an input commits the files echo's does.
var again = steered[Script]("again", "do")

var (
	// sameValues compares one file of echo's and shout's cases, which an
	// input steers apart.
	sameValues = hypercase.Claim{Name: "same-values", Description: "echo and shout print the same values.", Tests: []string{"echo", "shout"}, Files: []string{"values.txt"}}
	// sameFiles compares every file of echo's and again's cases, which
	// are the same on every input.
	sameFiles = hypercase.Claim{Name: "same-files", Description: "echo and again commit the same files.", Tests: []string{"echo", "again"}}
)

// claimed registers echo, shout and again, with sameFiles and the claim
// given.
func claimed(c hypercase.Claim) {
	hypercase.Register(project, rootPkg, scriptType, own(echo, shout, again, sameFiles), c)
}

// changed returns sameValues after fn changes it.
func changed(fn func(c *hypercase.Claim)) hypercase.Claim {
	c := sameValues
	fn(&c)
	return c
}

var claimRegistrations = map[string]func(){
	"claims": func() { claimed(sameValues) },
	// same-values over every file of echo's and shout's cases, whose
	// inputs files differ on every input.
	"claim-every-file": func() { claimed(changed(func(c *hypercase.Claim) { c.Files = nil })) },
	// same-values over a test no package registers.
	"claim-unknown-test": func() { claimed(changed(func(c *hypercase.Claim) { c.Tests = []string{"echo", "nosuch"} })) },

	// Claims that break a rule.
	"claim-bad-name":       func() { claimed(changed(func(c *hypercase.Claim) { c.Name = "Same" })) },
	"claim-one-test":       func() { claimed(changed(func(c *hypercase.Claim) { c.Tests = []string{"echo"} })) },
	"claim-bad-test":       func() { claimed(changed(func(c *hypercase.Claim) { c.Tests = []string{"echo", "Shout"} })) },
	"claim-test-twice":     func() { claimed(changed(func(c *hypercase.Claim) { c.Tests = []string{"echo", "shout", "echo"} })) },
	"claim-empty-file":     func() { claimed(changed(func(c *hypercase.Claim) { c.Files = []string{"values.txt", ""} })) },
	"claim-file-twice":     func() { claimed(changed(func(c *hypercase.Claim) { c.Files = []string{"values.txt", "values.txt"} })) },
	"claim-twice":          func() { claimed(sameFiles) },
	"claim-no-description": func() { claimed(changed(func(c *hypercase.Claim) { c.Description = " " })) },
	// A corpus check and a claim of one name, in each order.
	"claim-and-check": func() {
		hypercase.Register(project, rootPkg, scriptType, own(echo, shout), steeredCheck("same-values", nil, nil), sameValues)
	},
	"check-and-claim": func() {
		hypercase.Register(project, rootPkg, scriptType, own(echo, shout), sameValues, steeredCheck("same-values", nil, nil))
	},
}
