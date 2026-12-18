// Package brand holds hypercase's mark: a briefcase outline with neon
// copies of it pushed off along both axes, on its own dark ground.
// hypercase.svg is the one file of it. The README shows that file, and the
// pages hypercase writes and the tutorial's site take it from here.
package brand

import (
	_ "embed"
	"strings"
)

// SVG is the mark, a standalone SVG of 120 × 120 with no fonts and nothing
// it loads.
//
//go:embed hypercase.svg
var SVG string

// IconLink is the link element that makes the mark a page's icon, with the
// mark in the link as a data URL, so that a page of one file stays one file.
var IconLink = `<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,` + escape(SVG) + `">`

// escape writes s for a data URL in a double-quoted attribute: it keeps
// ASCII letters and digits and -._~!$'()*+,;=:@/?, and writes every other
// byte as % and two uppercase hex digits, so that no quote, ampersand,
// angle bracket, #, % or space is left as itself.
func escape(s string) string {
	const hex = "0123456789ABCDEF"
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		c := s[i]
		if 'a' <= c && c <= 'z' || 'A' <= c && c <= 'Z' || '0' <= c && c <= '9' || strings.IndexByte("-._~!$'()*+,;=:@/?", c) >= 0 {
			b.WriteByte(c)
			continue
		}
		b.WriteByte('%')
		b.WriteByte(hex[c>>4])
		b.WriteByte(hex[c&15])
	}
	return b.String()
}
