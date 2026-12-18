package hypercase_test

import (
	"strings"
	"testing"

	"github.com/sdboyer/hypercase"
)

// layoutRegistrations are the declaration sets of the tests of where a
// run looks: echo over the module-root corpus, with no root-package check,
// for a package away from the module root; and echo over the corpus root
// sub.
var layoutRegistrations = map[string]func(){
	"layout-echo":   func() { hypercase.Register(project, scriptType, own(echo)) },
	"layout-nested": func() { hypercase.Register(project, hypercase.Root("sub"), scriptType, own(echo)) },
}

// TestRunSkippedPackage: a run refuses a package in a directory go test
// ./... skips, below testdata/, below one whose name starts with _ or .,
// or below vendor/, since no reader finds a registry there: an update
// writes no registry, and a normal run fails the same way, saying which
// directory go test ./... skips, and why.
func TestRunSkippedPackage(t *testing.T) {
	for _, tt := range []struct{ pkg, why string }{
		{"testdata/p", "go test ./... skips testdata, and testdata/p below it: it skips each directory named testdata"},
		{"_x", "go test ./... skips _x: it skips each directory whose name starts with . or _"},
		{"a/.x/p", "go test ./... skips a/.x, and a/.x/p below it: it skips each directory whose name starts with . or _"},
		{"vendor/v", "go test ./... skips vendor, and vendor/v below it: it skips each directory named vendor"},
	} {
		t.Run(tt.pkg, func(t *testing.T) {
			s := newSandbox(t, "basic")
			s.write(tt.pkg+"/corpus_test.go", []byte(packageTestFile), "a package with tests, in a directory go test ./... skips")
			const refusal = ", and the report, the view, hypercase strip and the root-package check read registries only where go test ./... looks, so none of them would find the package's registry. The run writes nothing.\nMove the package to a directory go test ./... looks in, or make its directory a module of its own, with a go.mod."
			before := s.snapshot()
			s.fails(s.run(tt.pkg, "layout-echo", true), tt.why+refusal)
			s.unchanged(before)
			s.fails(s.run(tt.pkg, "layout-echo", false), tt.why+refusal)
		})
	}
}

// TestRunPackageOwnModule: a package in a directory go test ./... skips
// runs once its directory is a module of its own, as the refusal of it
// says, and its update writes its registry where the readers of its module
// find it.
func TestRunPackageOwnModule(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("testdata/p/corpus_test.go", []byte(packageTestFile), "a package with tests, below testdata/")
	s.write("testdata/p/go.mod", []byte("module example.com/p\n\ngo 1.27\n"), "the package's directory, a module of its own")
	s.write("testdata/p/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive of the package's module")
	s.passes(s.run("testdata/p", "echo", true))
	if !s.exists("testdata/p/testdata/hypercase.json") {
		t.Error("the update wrote no registry in the package's module")
	}
}

// TestRunNestedCorpusRoot: a run refuses a corpus root that lies inside a
// module nested in the package's, since the report, the view and strip
// read a corpus root's registries in the module it lies in, and the
// package's is another: an update writes nothing, and a normal run fails
// the same way.
func TestRunNestedCorpusRoot(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("sub/go.mod", []byte("module example.com/sub\n\ngo 1.27\n"), "a module nested in the fixture's")
	s.write("sub/testdata/script/twice.txtar", s.read("testdata/script/twice.txtar"), "an archive under the corpus root sub")
	const refusal = "the corpus root sub lies inside the module at sub, nested in the module the corpus root is relative to: the package passes it to hypercase.Root, and the report, the view and hypercase strip read a corpus root's registries in the module it lies in, so none of them would find the package's registry.\nMove the corpus root out of the module at sub, or move the package into that module."
	before := s.snapshot()
	s.fails(s.update("layout-nested"), refusal)
	s.unchanged(before)
	s.fails(s.normal("layout-nested"), refusal)
}

// TestRootCheckBadCorpusRoot: the run reads a registry whose corpus root
// is no slash path relative to the module root, such as sheets/, as no
// registry, and fails on it. It can't tell which corpus root the registry
// records, so it names no update to write it.
func TestRootCheckBadCorpusRoot(t *testing.T) {
	s := newSandbox(t, "basic")
	s.write("c/corpus_test.go", []byte(packageTestFile), "a package with tests")
	reg := strings.Replace(string(s.read("testdata/hypercase.json")), `"corpusRoot": "."`, `"corpusRoot": "sheets/"`, 1)
	s.write("c/testdata/hypercase.json", []byte(reg), "a registry whose corpus root is no slash path relative to the module root")
	s.fails(s.normal("echo"), "c/testdata/hypercase.json can't be read: it is not a registry: the corpus root \"sheets/\" isn't a slash path relative to the module root, such as walkthrough/step05, so the run can't tell which corpus root it records, or the update that writes it.\nFix the file, or delete it.")
}
