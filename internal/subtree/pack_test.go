package subtree

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math/rand/v2"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"golang.org/x/tools/txtar"

	"github.com/sdboyer/hypercase/internal/conflict"
)

// packCases are the cases of testdata/pack/cases.json, which the Rust
// tests read too: packed files, each with its members, whose packed form
// is testdata/pack/<name>.hypercase, and files a reader refuses, each with
// the offset and the message of the refusal.
type packCases struct {
	Packed []struct {
		Name    string
		About   string
		Members []caseBytes
	}
	Refused []struct {
		caseBytes
		Offset int
		Error  string
	}
}

// caseBytes is a name and bytes, given as text or, for bytes that aren't
// text, in hex.
type caseBytes struct {
	Name string
	Text *string
	Hex  *string
}

func (c caseBytes) bytes(t *testing.T) []byte {
	t.Helper()
	if c.Text != nil {
		return []byte(*c.Text)
	}
	b, err := hex.DecodeString(*c.Hex)
	if err != nil {
		t.Fatalf("%s: %v", c.Name, err)
	}
	return b
}

func readPackCases(t *testing.T) packCases {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("testdata", "pack", "cases.json"))
	if err != nil {
		t.Fatal(err)
	}
	var cs packCases
	if err := json.Unmarshal(data, &cs); err != nil {
		t.Fatal(err)
	}
	return cs
}

// TestPackShared: Pack writes each case's members as the bytes of its
// file in testdata/pack/, and Unpack reads the file back as its members,
// in order of name; and Unpack refuses each refused case at its offset,
// with its message. The Rust tests check the same files.
func TestPackShared(t *testing.T) {
	cs := readPackCases(t)
	if len(cs.Packed) == 0 || len(cs.Refused) == 0 {
		t.Fatal("testdata/pack/cases.json has no cases")
	}
	for _, c := range cs.Packed {
		t.Run(c.Name, func(t *testing.T) {
			want, err := os.ReadFile(filepath.Join("testdata", "pack", c.Name+Ext))
			if err != nil {
				t.Fatal(err)
			}
			members := map[string][]byte{}
			for _, m := range c.Members {
				members[m.Name] = m.bytes(t)
			}
			got, err := Pack(members)
			if err != nil {
				t.Fatal(err)
			}
			if !bytes.Equal(got, want) {
				t.Errorf("Pack gives:\n%q\nwant:\n%q", got, want)
			}
			ms, err := Unpack(want)
			if err != nil {
				t.Fatal(err)
			}
			var names []string
			for _, m := range ms {
				names = append(names, m.Name)
				if !bytes.Equal(m.Data, members[m.Name]) {
					t.Errorf("Unpack gives %s as %q, want %q", m.Name, m.Data, members[m.Name])
				}
			}
			if want := sortedNames(members); !slices.Equal(names, want) {
				t.Errorf("Unpack gives the members %q, want %q", names, want)
			}
		})
	}
	for _, c := range cs.Refused {
		t.Run(c.Name, func(t *testing.T) {
			_, err := Unpack(c.bytes(t))
			var fe *FormatError
			if !errors.As(err, &fe) || fe.Offset != c.Offset || fe.Msg != c.Error {
				t.Errorf("Unpack gives %v, want a *FormatError at byte %d: %s", err, c.Offset, c.Error)
			}
		})
	}
}

// TestPackNoSections: txtar's reader finds no section in what Pack writes
// of a shared case's members, unless a member's bytes have a line that
// starts with txtar's marker: no header of a packed file is a txtar header.
func TestPackNoSections(t *testing.T) {
	n := 0
	for _, c := range readPackCases(t).Packed {
		members := map[string][]byte{}
		for _, m := range c.Members {
			members[m.Name] = m.bytes(t)
		}
		if slices.ContainsFunc(c.Members, func(m caseBytes) bool {
			b := members[m.Name]
			return bytes.HasPrefix(b, []byte("-- ")) || bytes.Contains(b, []byte("\n-- "))
		}) {
			continue
		}
		n++
		data, err := Pack(members)
		if err != nil {
			t.Fatal(err)
		}
		if a := txtar.Parse(data); len(a.Files) != 0 {
			t.Errorf("%s: txtar's reader finds %d sections in what Pack writes, want none", c.Name, len(a.Files))
		}
	}
	if n == 0 {
		t.Fatal("testdata/pack/cases.json has no case whose members have no txtar header")
	}
}

// TestPackRefused: Pack refuses a name that is empty, isn't UTF-8 or has a
// newline, and writes nothing.
func TestPackRefused(t *testing.T) {
	for _, name := range []string{"", "a\xffb", "a\nb", "a\n"} {
		if data, err := Pack(map[string][]byte{"ok": []byte("x\n"), name: []byte("y\n")}); err == nil {
			t.Errorf("Pack of the member %q gives %q, want a refusal", name, data)
		}
	}
}

// TestFormatErrorPath: a *FormatError names the packed file and the byte
// offset.
func TestFormatErrorPath(t *testing.T) {
	_, err := Unpack([]byte("== a 1 ==\nxy"))
	var fe *FormatError
	if !errors.As(err, &fe) {
		t.Fatalf("Unpack gives %v, want a *FormatError", err)
	}
	fe.Path = "testdata/hypercase/go/_top/sheet/x" + Ext
	if got, want := fe.Error(), "testdata/hypercase/go/_top/sheet/x.hypercase, at byte 11: the 1 byte of the member a are followed by no newline"; got != want {
		t.Errorf("the error reads %q, want %q", got, want)
	}
}

// TestUnpackConflict: a packed file a merge left git's conflict markers
// in, inside a member's bytes or around its header, is a *conflict.Error
// at the first marker's line, not a *FormatError, and a member whose bytes
// have lines shaped like conflict markers reads back as it was.
func TestUnpackConflict(t *testing.T) {
	for _, c := range []struct {
		name, data string
		off        int
	}{
		{"in a member's bytes", "== out/echo/values.txt 5 ==\n<<<<<<< HEAD\nA1 7\n=======\nA1 8\n>>>>>>> main\n\n", 28},
		{"around a header", "== out/echo/outcome 7 ==\npassed\n\n<<<<<<< HEAD\n== out/echo/values.txt 6 ==\nA1 77\n=======\n== out/echo/values.txt 5 ==\nA1 8\n>>>>>>> main\n\n", 33},
	} {
		_, err := Unpack([]byte(c.data))
		var ce *conflict.Error
		if !errors.As(err, &ce) || ce.Offset != c.off {
			t.Errorf("%s: Unpack gives %v, want a *conflict.Error at byte %d", c.name, err, c.off)
		}
	}
	members := map[string][]byte{"out/echo/merge.txt": []byte("<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> main\n")}
	data, err := Pack(members)
	if err != nil {
		t.Fatal(err)
	}
	ms, err := Unpack(data)
	if err != nil || len(ms) != 1 || !bytes.Equal(ms[0].Data, members["out/echo/merge.txt"]) {
		t.Errorf("Unpack of a member whose bytes have conflict markers gives %v, %v", ms, err)
	}
}

// TestPackRoundTrip: members made at random, from a fixed seed, with the
// names and bytes most likely to trip a reader, read back from their packed
// form as they were, and that form is the one Pack writes of them again.
func TestPackRoundTrip(t *testing.T) {
	r := rand.New(rand.NewPCG(1, 2))
	pieces := []string{"== ", " ==", "-- ", " --", "\n", "\r", "\r\n", " ", "=", "-", "/", "a", "Z", "0", "7 ==\n", "== out/x 3 ==\n", "-- out/x 3 --\n", "\x00", "\xff", "é"}
	some := func(n int) string {
		var b strings.Builder
		for range r.IntN(n) {
			b.WriteString(pieces[r.IntN(len(pieces))])
		}
		return b.String()
	}
	for range 2000 {
		members := map[string][]byte{}
		for range r.IntN(6) {
			name := strings.ReplaceAll(some(6), "\n", "")
			if badName(name) != "" {
				continue
			}
			members[name] = []byte(some(10))
		}
		data, err := Pack(members)
		if err != nil {
			t.Fatalf("Pack(%q): %v", members, err)
		}
		checkRoundTrip(t, data, members)
	}
}

// FuzzUnpack: a file Unpack reads is the one Pack writes of the members it
// reads, in order of name, and Unpack never panics.
func FuzzUnpack(f *testing.F) {
	entries, err := os.ReadDir(filepath.Join("testdata", "pack"))
	if err != nil {
		f.Fatal(err)
	}
	for _, e := range entries {
		if data, err := os.ReadFile(filepath.Join("testdata", "pack", e.Name())); err == nil {
			f.Add(data)
		}
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		ms, err := Unpack(data)
		if err != nil {
			var fe *FormatError
			if !errors.As(err, &fe) || fe.Offset < 0 || fe.Offset > len(data) {
				t.Fatalf("Unpack gives %v, want a *FormatError within the file", err)
			}
			return
		}
		members := map[string][]byte{}
		for i, m := range ms {
			if i > 0 && ms[i-1].Name >= m.Name {
				t.Fatalf("Unpack gives %s after %s", m.Name, ms[i-1].Name)
			}
			members[m.Name] = m.Data
		}
		checkRoundTrip(t, data, members)
	})
}

// checkRoundTrip checks that data, a packed file, reads back as members,
// and is what Pack writes of them.
func checkRoundTrip(t *testing.T, data []byte, members map[string][]byte) {
	t.Helper()
	again, err := Pack(members)
	if err != nil {
		t.Fatalf("Pack(%q): %v", members, err)
	}
	if !bytes.Equal(again, data) {
		t.Fatalf("Pack(%q) gives %q, want %q", members, again, data)
	}
	ms, err := Unpack(data)
	if err != nil {
		t.Fatalf("Unpack(%q): %v", data, err)
	}
	var names []string
	for _, m := range ms {
		names = append(names, m.Name)
		if !bytes.Equal(m.Data, members[m.Name]) {
			t.Fatalf("Unpack(%q) gives %s as %q, want %q", data, m.Name, m.Data, members[m.Name])
		}
	}
	if want := sortedNames(members); !slices.Equal(names, want) {
		t.Fatalf("Unpack(%q) gives the members %q, want %q", data, names, want)
	}
}

func sortedNames(members map[string][]byte) []string {
	var names []string
	for n := range members {
		names = append(names, n)
	}
	slices.Sort(names)
	return names
}
