package hypercase_test

import (
	"strings"
	"testing"
)

// Step 5: shared corpora. In the fixture shared, the root package, ., runs
// echo, and ./b runs shout, over one corpus, testdata/script/. Each
// package's update writes its files of twice in its own harness directory.

const twice = "testdata/script/twice.txtar"

// The files of twice that the fixture shared's packages' updates write:
// the root package's echo and b's shout, in their harness directories.
const (
	echoValues  = "testdata/hypercase/go/_top/script/twice.hypercase/out/echo/values.txt"
	shoutValues = "testdata/hypercase/go/b/script/twice.hypercase/out/shout/values.txt"
)

// stripShared removes the files of twice that both of the fixture shared's
// packages' updates write.
func stripShared(s *sandbox) {
	s.t.Helper()
	s.removeAll("testdata/hypercase/go/_top/script", "remove the root package's files")
	s.removeAll("testdata/hypercase/go/b/script", "remove b's files")
}

func TestSharedCorpus(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	// A normal run only reads. To read the other package's files, it
	// takes the corpus root's lock shared, making the lock's file, which
	// git ignores, and it writes nothing else.
	before := s.snapshot()
	s.passes(s.normal("pkg-a"))
	s.passes(s.run("b", "pkg-b", false))
	if !s.exists("testdata/.hypercase.lock") {
		t.Error("the normal runs made no lock file at testdata/.hypercase.lock")
	}
	s.remove("testdata/.hypercase.lock", "the lock, which the normal runs take to read each other's files")
	s.unchanged(before)

	// Each package judges only the files of its own harness directory,
	// and its update writes only those.
	s.write(shoutValues, []byte("A1 SIX?\n"), "edit b's file by hand")
	s.write(twice, []byte(strings.Replace(string(s.read(twice)), "-- in/do/out/values.txt --\nA1 6\n", "-- in/do/out/values.txt --\nA1 7\n", 1)), "change what echo prints")
	s.fails(s.run("b", "pkg-b", false), "out/shout/values.txt differs")
	s.passes(s.update("pkg-a"))
	s.bytesAre(echoValues, "A1 7\n")
	s.bytesAre(shoutValues, "A1 SIX?\n")
	s.write(shoutValues, []byte("A1 SIX\n"), "restore b's file")

	// Two packages' updates write the same files in either order, and
	// run at once, as go test ./... runs them, and neither changes the
	// archive or takes a lock.
	archive := s.read(twice)
	stripShared(s)
	s.passes(s.update("pkg-a"))
	s.passes(s.run("b", "pkg-b", true))
	ab := s.snapshot()
	stripShared(s)
	s.passes(s.run("b", "pkg-b", true))
	s.passes(s.update("pkg-a"))
	s.unchanged(ab)
	stripShared(s)
	for _, r := range s.parallel(childRun{".", "pkg-a", true}, childRun{"b", "pkg-b", true}) {
		s.passes(r)
	}
	s.unchanged(ab)
	s.same(twice, archive)
	s.catInput(twice)
	if !s.exists("testdata/.hypercase.lock") {
		t.Error("the updates left no lock file at testdata/.hypercase.lock")
	}
	s.passes(s.normal("pkg-a"))
	s.passes(s.run("b", "pkg-b", false))
	s.done()
}

// TestUpdateRereads: an update reads each archive again before it writes
// its hypercases' files, and writes nothing for one whose bytes changed since
// its hypercases ran on them. A change to another package's files doesn't stop
// it.
func TestUpdateRereads(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "shared")
	base := string(s.read(twice))
	// A gap names a test, so the edit keeps the section well formed.
	for _, edit := range []string{"in/note/text", "comment", "flaws", "gaps\nformat/go A1 prints as =6. Waits on sheets#8."} {
		section, _, _ := strings.Cut(edit, "\n")
		archive := base + "-- in/do/edit --\n" + edit + "\n"
		archive = strings.Replace(archive, "-- in/do/out/", "-- in/note/text --\nA note.\n-- flaws --\ncircular\n-- gaps --\nshout/go A1 is SIX. Waits on sheets#14.\n-- in/do/out/", 1)
		s.write(twice, []byte(archive), "echo's run adds a line to "+section+", as a person's edit during the update would")
		s.removeAll("testdata/hypercase/go/_top/script", "remove the root package's files")
		s.fails(s.update("pkg-a"), "testdata/script/twice.txtar changed while the update ran: its bytes differ from those its hypercases ran on, so the update wrote nothing for it.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./... again.")
		if s.exists(echoValues) {
			t.Errorf("the update wrote the files of an archive whose %s changed", section)
		}
		// The edit is made once, so the next update completes.
		s.passes(s.update("pkg-a"))
		s.someMatch("/_top/script/twice.hypercase/out/echo/", "the update after the edit writes echo's files")
	}
	s.catInput(twice)

	// A change to another package's files doesn't stop the update.
	s.write(twice, []byte(base+"-- in/do/edit --\n"+shoutValues+"\n"), "echo's run adds a line to b's file")
	s.passes(s.update("pkg-a"))
	s.catInput(twice)
	s.bytesAre(echoValues, "A1 6\n")
	s.bytesAre(shoutValues, "A1 SIX\nedited\n")
	s.done()
}
