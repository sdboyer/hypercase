// Package crosscheck compares the committed files of the cases that a cross-check
// relates. A cross-check names two or more tests and says that, for every input,
// the tests' cases commit the same files. The framework's run and
// hypercase view both compare through this package, so they agree on what
// a cross-check means.
package crosscheck

import (
	"bytes"
	"maps"
	"slices"
)

// The standings of a cross-check for one input.
const (
	// Agrees means every test of the cross-check has a case of the input, and
	// the cases commit the same files.
	Agrees = "agrees"
	// Differs means every test of the cross-check has a case of the input, and
	// some file is not the same in all of them.
	Differs = "differs"
	// Unpaired means some tests of the cross-check have a case of the input and
	// others have none.
	Unpaired = "unpaired"
)

// Compare gives a cross-check's standing for one input.
//
// tests are the cross-check's tests, in the cross-check's order. files holds, for each
// test that has a case of the input, the files that case commits, by path
// under out/<test>/. At least one test has a case. only lists the files
// the cross-check compares; when it is empty, the cross-check compares every file.
//
// For Differs, detail lists the files that are not the same in every case,
// sorted. A file that one case has and another lacks counts as different.
// For Unpaired, detail lists the tests that have no case, in the cross-check's
// order. For Agrees, detail is nil.
func Compare(tests []string, files map[string]map[string][]byte, only []string) (standing string, detail []string) {
	for _, t := range tests {
		if _, ok := files[t]; !ok {
			detail = append(detail, t)
		}
	}
	if len(detail) > 0 {
		return Unpaired, detail
	}
	names := map[string]bool{}
	for _, name := range only {
		names[name] = true
	}
	if len(only) == 0 {
		for _, t := range tests {
			for name := range files[t] {
				names[name] = true
			}
		}
	}
	first := files[tests[0]]
	for _, name := range slices.Sorted(maps.Keys(names)) {
		want, has := first[name]
		for _, t := range tests[1:] {
			got, ok := files[t][name]
			if ok != has || !bytes.Equal(got, want) {
				detail = append(detail, name)
				break
			}
		}
	}
	if len(detail) > 0 {
		return Differs, detail
	}
	return Agrees, nil
}
