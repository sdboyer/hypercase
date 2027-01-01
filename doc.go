// Package hypercase organizes tests as a matrix of inputs × tests, from a
// table test up to claims about groups of hypercases. An input and a test
// name a base case, which belongs to no language and so has no result. A
// hypercase is a base case taken into more dimensions, such as a language or
// one of the input's variants. Only a hypercase has a result, and it exists
// only where a run made one.
package hypercase
