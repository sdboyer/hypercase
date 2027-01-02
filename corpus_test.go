package hypercase_test

import (
	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
)

// hypercase's own corpus is the module-root corpus, testdata/<corpus>/ at
// the module root. This package, the module's root package, registers it
// when it runs as itself, not as a self-test's child, and its TestCorpus
// runs it, its inputs at once. HYPERCASE_UPDATE_GOLDEN, which rewrites the
// self-tests' transcripts, is its update variable too, so one update writes
// both.

var corpusProject = decl.Project{UpdateVar: transcriptsVar}

// registerCorpus registers hypercase's own corpus.
func registerCorpus() {
	hypercase.Register(
		corpusProject,
		hypercase.RootPackage(),
		hypercase.ConcurrentInputs(),
		skippedPackage,
		moduleTreeFormat,
		hypercase.Own(underscored, inTestdata, nestedModule),
		packagesSuite,
		corpusRootsSuite,
		nameListsFormat,
		namesSuite,
		corpusDirFormat,
		listingSuite,
	)
}
