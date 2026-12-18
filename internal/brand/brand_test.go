package brand

import (
	"encoding/xml"
	"errors"
	"io"
	"net/url"
	"regexp"
	"strings"
	"testing"
)

// TestSVG: the mark is well-formed XML, an svg of 120 × 120, and stands
// alone: it has no text, so no font, and every reference in it is to
// something of its own, so it loads nothing.
func TestSVG(t *testing.T) {
	d := xml.NewDecoder(strings.NewReader(SVG))
	root := true
	for {
		tok, err := d.Token()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			t.Fatalf("hypercase.svg is no well-formed XML: %v", err)
		}
		e, ok := tok.(xml.StartElement)
		if !ok {
			continue
		}
		if root {
			root = false
			var vb string
			for _, a := range e.Attr {
				if a.Name.Local == "viewBox" {
					vb = a.Value
				}
			}
			if e.Name.Local != "svg" || vb != "0 0 120 120" {
				t.Errorf("hypercase.svg's root is <%s viewBox=%q>, want <svg viewBox=\"0 0 120 120\">", e.Name.Local, vb)
			}
		}
		switch e.Name.Local {
		case "text", "image", "use", "script", "style", "foreignObject":
			t.Errorf("hypercase.svg has a <%s>, and the mark is shapes alone", e.Name.Local)
		}
		for _, a := range e.Attr {
			if a.Name.Local == "xmlns" {
				continue
			}
			if a.Name.Local == "href" || strings.Contains(a.Value, "url(") && !regexp.MustCompile(`^url\(#[a-z]+\)$`).MatchString(a.Value) {
				t.Errorf("hypercase.svg's <%s> has %s=%q, a reference to something not its own", e.Name.Local, a.Name.Local, a.Value)
			}
		}
	}
}

// TestIconLink: the icon link's data URL holds the mark, byte for byte,
// and none of the bytes a double-quoted attribute or a URL gives a meaning
// of its own.
func TestIconLink(t *testing.T) {
	const pre, post = `<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,`, `">`
	data, okPre := strings.CutPrefix(IconLink, pre)
	data, okPost := strings.CutSuffix(data, post)
	if !okPre || !okPost {
		t.Fatalf("the icon link is %.80q…, want %s…%s", IconLink, pre, post)
	}
	if i := strings.IndexAny(data, "\"&<># \n\t"); i >= 0 {
		t.Errorf("the icon link's data URL has %q at byte %d", data[i], i)
	}
	got, err := url.PathUnescape(data)
	if err != nil || got != SVG {
		t.Errorf("the icon link's data URL decodes to %d bytes, with the error %v, want hypercase.svg's %d", len(got), err, len(SVG))
	}
}
