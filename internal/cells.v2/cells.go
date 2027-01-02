// Package cells panics in a function named as the compiler names the call
// of a defer statement, in a package whose path's last element has a dot,
// for hypercase's test that such a function is named as it is.
package cells

// deferwrap1 is named as the compiler names the function it writes for a
// defer statement's call, though this one is written by hand.
func deferwrap1() { panic("a cycle through A1") }

// Eval panics in deferwrap1.
func Eval() { deferwrap1() }
