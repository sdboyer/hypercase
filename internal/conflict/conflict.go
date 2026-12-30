// Package conflict finds git's conflict markers in a file an update
// writes, and says how to end the conflict. A merge of two branches that
// each changed such a file leaves the markers in it where the
// repository's .gitattributes doesn't unset merge for testdata/hypercase/,
// as the line testdata/hypercase/** -text -merge linguist-generated does.
package conflict

import (
	"bytes"
	"fmt"
)

// Procedure says how to end a merge conflict in the files an update
// writes, as AGENTS.md's rule 8 says it of hypercase's own repository.
const Procedure = "An update writes every file under testdata/hypercase/, and no one merges them by hand: take the main branch's side of every file under testdata/hypercase/, run each language's update until it changes nothing, then run the tests normally."

// An Error is a file an update writes that has git's conflict markers.
type Error struct {
	Path   string // the file's slash path, where the reader knows it
	Offset int    // the offset, in bytes, of the line of the first marker
}

func (e *Error) Error() string {
	file := e.Path
	if file == "" {
		file = "the file"
	}
	return fmt.Sprintf("%s has git's conflict markers at byte %d. %s", file, e.Offset, Procedure)
}

// The lines of git's conflict markers, as a merge writes them: the first
// and the last start with their marker and a space, and the middle one is
// its marker alone.
const (
	ours   = "<<<<<<< "
	middle = "======="
	theirs = ">>>>>>> "
)

// Find returns the offset of the first line of git's conflict markers in
// data, and whether data has them: a line that starts with "<<<<<<< ",
// then a line that is "=======", then a line that starts with ">>>>>>> ".
// A reader asks it of a file it can't parse, since a file it can parse
// may have such lines in what it records.
func Find(data []byte) (int, bool) {
	start, seen := 0, 0 // seen: how many of the three lines it has seen, in order
	for off := 0; off < len(data); {
		end := len(data)
		if i := bytes.IndexByte(data[off:], '\n'); i >= 0 {
			end = off + i
		}
		line := data[off:end]
		switch {
		case seen == 0 && bytes.HasPrefix(line, []byte(ours)):
			start, seen = off, 1
		case seen == 1 && string(line) == middle:
			seen = 2
		case seen == 2 && bytes.HasPrefix(line, []byte(theirs)):
			return start, true
		}
		off = end + 1
	}
	return 0, false
}
