// Package hypercase organizes tests as a matrix of inputs × tests, from a
// table test up to claims about groups of hypercases. An input and a test
// name a case, whether or not the test has run on the input. A hypercase is
// a result at an address that names more than a case, such as one of the
// input's variants or a language, and it exists only where a run made one.
package hypercase
