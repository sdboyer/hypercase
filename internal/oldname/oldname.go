// Package oldname gives the top-level name a perturbation's variant had in
// archives before registry.PerturbationFormat, and renames a section's
// name from it. The archive check refuses the old name, naming the section
// to write in its place, and the report reads an older revision's archives
// by today's names. No public API carries the old name.
package oldname

import "strings"

// Perturbation is the top-level name a perturbation's variant had before
// registry.PerturbationFormat: transform/<name>/ where archives now have
// perturbation/<name>/.
const Perturbation = "transform"

// today is archive.Perturbation, which this package can't import, since
// the archive package imports it.
const today = "perturbation"

// Rename returns a section's name as an archive of
// registry.PerturbationFormat or later names it: with Perturbation, where
// it is the name's first element, renamed perturbation, and any other name
// as it is. A line of a gaps section that starts with Perturbation/ is
// renamed so too, since the first element ends at the first slash.
func Rename(section string) string {
	top, rest, slash := strings.Cut(section, "/")
	switch {
	case top != Perturbation:
		return section
	case slash:
		return today + "/" + rest
	}
	return today
}
