// Package hooks holds the points at which hypercase's tests watch its
// writes and make them fail, so a package's tests can reach those of the
// packages it calls. Only tests set them. A test that sets one doesn't run
// in parallel, and unsets it before it returns.
package hooks

// Modify, when set, is called at each step of archive.Modify: "lock", which
// comes just before the lock is taken, "locked", "read", "renamed" and
// "unlock", which comes just before the lock is released. It is called at
// each step of archive.RemoveFile too: "lock", "locked", "removed" and
// "unlock"; and of archive.CreateFile: "lock", "locked", "renamed" and
// "unlock".
var Modify func(step string)

// AfterTemp, when set, runs in each write of tempwrite once the temp file
// is written, and synced where the write syncs, and before it is renamed
// over the file, and so in archive.WriteFile and archive.CreateFile, which
// write through it. In a write of tempwrite.UnsyncedWithDir that makes the
// file's directory, it runs once the file is written in the temp
// directory, with the temp directory's path, before the temp directory is
// renamed. An error it returns fails the write before the rename.
var AfterTemp func(tmp string) error

// AfterMkdir, when set, runs in snapshot.Create once it has made or found
// the input's directory, and before it takes the corpus root's lock to
// write the input there.
var AfterMkdir func(dir string)

// ExtractFile, when set, runs in snapshot.Extract once each file is
// written. An error it returns fails the extract at that point.
var ExtractFile func(path string) error
