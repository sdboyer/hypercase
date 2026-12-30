package subtree

import (
	"bytes"
	"fmt"
	"maps"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"

	"github.com/sdboyer/hypercase/internal/conflict"
)

// Ext is the extension of a packed file: the file of a harness directory
// that has every member an update writes for one archive,
// <corpus>/<archive>.hypercase.
const Ext = ".hypercase"

// A Member is one member of a packed file: its name, its bytes, and, as
// Unpack gives it, the offset of its header in the file, which Pack
// doesn't read.
type Member struct {
	Name string
	Data []byte
	Off  int
}

// A packed file is its members, sorted by name, each a header line, then
// its bytes, then a newline:
//
//	== out/evaluate/outcome 7 ==
//	passed
//
// A header is the marker and a space, the member's name, a space, the
// length of its bytes in decimal, and a space and the marker, on a line of
// its own. Exactly that many bytes follow, then a newline, then the next
// header or the end of the file. A reader goes by the length, so a
// member's bytes may have lines shaped like headers, no final newline,
// carriage returns, or bytes that aren't text. A file with no members is
// empty. The marker differs from txtar's, --, so that txtar's reader takes
// no header of a packed file for a section. A change to it changes the
// format.
const marker = "=="

const (
	headerStart = marker + " "
	headerEnd   = " " + marker
	headerForm  = "a header is " + marker + " <name> <length in bytes> " + marker
)

// A FormatError is a packed file that Unpack can't read, and why.
type FormatError struct {
	Path   string // the packed file's slash path, where the reader knows it
	Offset int    // the offset in the file, in bytes, where reading failed
	Msg    string
}

func (e *FormatError) Error() string {
	if e.Path == "" {
		return fmt.Sprintf("at byte %d: %s", e.Offset, e.Msg)
	}
	return fmt.Sprintf("%s, at byte %d: %s", e.Path, e.Offset, e.Msg)
}

// Pack returns the packed file of the given members, by name. It refuses
// a name that is empty, isn't UTF-8 or has a newline, and one whose header
// would read back as another name, so that every packed file it writes
// reads back, by Unpack, as the members it was given. Pack of no members
// is empty.
func Pack(members map[string][]byte) ([]byte, error) {
	names := slices.Sorted(maps.Keys(members))
	size := 0
	for _, n := range names {
		size += len(n) + len(members[n]) + 32
	}
	b := bytes.NewBuffer(make([]byte, 0, size))
	for _, n := range names {
		if why := badName(n); why != "" {
			return nil, fmt.Errorf("a packed file can't have the member %q: %s", n, why)
		}
		header := headerStart + n + " " + strconv.Itoa(len(members[n])) + headerEnd
		if back, length, why := parseHeader(header); why != "" || back != n || length != len(members[n]) {
			return nil, fmt.Errorf("a packed file can't have the member %q: its header, %q, reads back as another", n, header)
		}
		b.WriteString(header)
		b.WriteByte('\n')
		b.Write(members[n])
		b.WriteByte('\n')
	}
	return b.Bytes(), nil
}

// badName says why a packed file can't have a member of the given name,
// or returns "" where it can.
func badName(name string) string {
	switch {
	case name == "":
		return "the name is empty"
	case !utf8.ValidString(name):
		return "the name isn't UTF-8"
	case strings.Contains(name, "\n"):
		return "the name has a newline, which ends a header"
	}
	return ""
}

// Unpack returns the members of the packed file data, in the file's
// order, which is their names'. Each member's bytes are a part of data.
// It refuses a line that is no header, a name Pack refuses, a length that
// runs past the end of the file, a member's bytes followed by anything
// but a newline, a name given twice, and names out of order, each as a
// *FormatError at the offset where reading failed, so every file it reads
// is the one Pack writes of its members. A file it refuses that has git's
// conflict markers, as conflict.Find finds them, is a *conflict.Error at
// the first marker instead, which says how to end the conflict. The
// marker line ======= is no header, since a header has a space after its
// marker.
func Unpack(data []byte) ([]Member, error) {
	ms, err := unpack(data)
	if err != nil {
		if off, ok := conflict.Find(data); ok {
			return nil, &conflict.Error{Offset: off}
		}
	}
	return ms, err
}

// unpack is Unpack, but for its finding of conflict markers.
func unpack(data []byte) ([]Member, error) {
	var ms []Member
	for off := 0; off < len(data); {
		nl := bytes.IndexByte(data[off:], '\n')
		if nl < 0 {
			return nil, &FormatError{Offset: off, Msg: "the file ends in bytes that are no header: " + headerForm + ", on a line of its own"}
		}
		name, length, why := parseHeader(string(data[off : off+nl]))
		if why != "" {
			return nil, &FormatError{Offset: off, Msg: why}
		}
		if len(ms) > 0 {
			switch prev := ms[len(ms)-1].Name; {
			case name == prev:
				return nil, &FormatError{Offset: off, Msg: fmt.Sprintf("the member %s is given twice", name)}
			case name < prev:
				return nil, &FormatError{Offset: off, Msg: fmt.Sprintf("the member %s comes after %s, and a packed file's members are sorted by name", name, prev)}
			}
		}
		start := off + nl + 1
		if length > len(data)-start {
			return nil, &FormatError{Offset: off, Msg: fmt.Sprintf("the member %s has %s by its header, which run past the end of the file, %s on", name, byteCount(length), byteCount(len(data)-start))}
		}
		end := start + length
		if end == len(data) || data[end] != '\n' {
			return nil, &FormatError{Offset: end, Msg: fmt.Sprintf("the %s of the member %s are followed by no newline", byteCount(length), name)}
		}
		ms = append(ms, Member{Name: name, Data: data[start:end:end], Off: off})
		off = end + 1
	}
	return ms, nil
}

// parseHeader returns the name and the length of the header line h, with
// no newline, or why it is no header.
func parseHeader(h string) (name string, length int, why string) {
	inner, ok := strings.CutPrefix(h, headerStart)
	if ok {
		inner, ok = strings.CutSuffix(inner, headerEnd)
	}
	i := strings.LastIndexByte(inner, ' ')
	if !ok || i < 0 {
		return "", 0, "the line is no header: " + headerForm
	}
	name, digits := inner[:i], inner[i+1:]
	if why := badName(name); why != "" {
		return "", 0, "the header names no member a packed file can have: " + why
	}
	n, err := strconv.Atoi(digits)
	if err != nil || n < 0 || digits != strconv.Itoa(n) {
		return "", 0, "the header's length is no length: a length is a number of bytes, in decimal, with no sign and no leading zero"
	}
	return name, n, ""
}

// byteCount is n bytes, in words.
func byteCount(n int) string {
	if n == 1 {
		return "1 byte"
	}
	return strconv.Itoa(n) + " bytes"
}
