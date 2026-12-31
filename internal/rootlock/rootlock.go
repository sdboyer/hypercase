// Package rootlock takes a corpus root's lock, the file root.LockIn
// names, around the writes and reads of harness directories. An update
// takes it exclusively around each archive's write in its harness
// directory and around its stale step's deletions, and strip around its
// removals. A run that reads another package's harness directory takes it
// shared around each archive's read, and so do strip, as it decides what
// to remove, hypercase view, find and sections, which read the working
// tree, and snapshot.ReadMerged, so that each reads the archive's members
// as one update left them. An update's write of an archive is its packed
// file, replaced with one rename, as an archive's own file is, so a reader
// gets all of it; but an update's stale step and strip change many files
// at once, and a reader that came between those changes would read some
// old and some new, or fail to open a file it listed that the change then
// removed.
//
// The lock is an OS advisory lock on a file of its own, the one
// archive.Modify takes, which Go and Rust both take. Two takers in one
// process conflict as two processes do, so the threads of a run that runs
// its inputs at once take it as separate processes would. Code that has
// the lock never takes it again before it releases it: a thread with the
// shared lock that waited for the exclusive one would wait for itself.
package rootlock

import (
	"os"

	"github.com/rogpeppe/go-internal/lockedfile"
)

// Exclusive takes the lock on the file at path for a write, making the
// file where it is missing, and returns the function that releases it. It
// waits while anyone else has the lock.
func Exclusive(path string) (release func(), err error) {
	return lockedfile.MutexAt(path).Lock()
}

// Shared takes the lock on the file at path for a read, making the file
// where it is missing, and returns the function that releases it. Readers
// share it, and it waits while a writer has it.
func Shared(path string) (release func(), err error) {
	f, err := lockedfile.OpenFile(path, os.O_RDONLY|os.O_CREATE, 0o666)
	if err != nil {
		return nil, err
	}
	return func() { f.Close() }, nil
}
