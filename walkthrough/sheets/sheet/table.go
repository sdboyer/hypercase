package sheet

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"strings"
	"testing/fstest"
)

const (
	tableCols      = 2
	tableRows      = 2
	tableCellWidth = 7
)

var (
	tableColNames = [tableCols]string{"A", "B"}
	tableRowNames = [tableRows]string{"1", "2"}
)

// EvalTable parses a fixed-width ASCII table sheet, evaluates its formulas,
// and returns the evaluated sheet in the same fixed-width table format.
func EvalTable(table string) (string, error) {
	files, err := readTableCells("sheet/table.txt", table)
	if err != nil {
		return "", err
	}
	p, err := parseFiles(files)
	if err != nil {
		return "", err
	}
	vals, err := evalParsed(p)
	if err != nil {
		return "", err
	}
	return string(vals.FormatTable()), nil
}

// EvalTableFS reads sheet/table.txt from fsys, evaluates it, and returns the
// evaluated ASCII table.
func EvalTableFS(fsys fs.FS) ([]byte, error) {
	data, err := fs.ReadFile(fsys, "sheet/table.txt")
	if err != nil {
		return nil, err
	}
	out, err := EvalTable(string(data))
	if err != nil {
		return nil, err
	}
	return []byte(out), nil
}

// ParseTableFS reads sheet/table.txt from fsys, parses and validates every
// non-empty cell, and returns a file system holding one file per cell under
// cells/ (for example cells/A1).
func ParseTableFS(fsys fs.FS) (fs.FS, error) {
	data, err := fs.ReadFile(fsys, "sheet/table.txt")
	if err != nil {
		return nil, err
	}
	files, err := readTableCells("sheet/table.txt", string(data))
	if err != nil {
		return nil, err
	}
	if _, err := parseFiles(files); err != nil {
		return nil, err
	}
	out := fstest.MapFS{}
	for _, f := range files {
		out["cells/"+f.name] = &fstest.MapFile{Data: f.data}
	}
	return out, nil
}

// EvalCellsFS reads discrete cell files under cells/ in fsys, evaluates them,
// and returns the evaluated ASCII table.
func EvalCellsFS(fsys fs.FS) ([]byte, error) {
	return evalCellsFS(fsys, evalParsed)
}

// evalCellsFS reads and parses the cell files under cells/ in fsys, computes
// their values with eval, and returns the evaluated ASCII table.
func evalCellsFS(fsys fs.FS, eval func(*Parsed) (Values, error)) ([]byte, error) {
	entries, err := fs.ReadDir(fsys, "cells")
	if errors.Is(err, fs.ErrNotExist) {
		return Values{}.FormatTable(), nil
	}
	if err != nil {
		return nil, err
	}
	files := make([]cellFile, 0, len(entries))
	for _, e := range entries {
		p := "cells/" + e.Name()
		if e.IsDir() {
			files = append(files, cellFile{name: e.Name(), path: p, dir: true})
			continue
		}
		data, err := fs.ReadFile(fsys, p)
		if err != nil {
			return nil, err
		}
		files = append(files, cellFile{name: e.Name(), path: p, data: data})
	}
	sortFiles(files)
	p, err := parseFiles(files)
	if err != nil {
		return nil, err
	}
	vals, err := eval(p)
	if err != nil {
		return nil, err
	}
	return vals.FormatTable(), nil
}

// LoopableTable reports whether LoopTable would change sheet/table.txt in fsys,
// and why not when it wouldn't.
func LoopableTable(fsys fs.FS) (why string, ok bool) {
	_, err := LoopTable(fsys)
	return probe(err)
}

// LoopTable returns a file system with sheet/table.txt copied from fsys and
// its first non-empty cell, in cell order, replaced by a self-reference (=A1).
func LoopTable(fsys fs.FS) (fs.FS, error) {
	data, err := fs.ReadFile(fsys, "sheet/table.txt")
	if err != nil {
		return nil, err
	}
	files, err := readTableCells("sheet/table.txt", string(data))
	if err != nil {
		return nil, err
	}
	if _, err := checkFiles(files); err != nil {
		return nil, err
	}
	if why := loopRefusal(files); why != "" {
		return nil, refusal(why)
	}
	cells := make(map[string]string, len(files))
	for i, f := range files {
		text := strings.TrimSuffix(string(f.data), "\n")
		if i == 0 {
			text = "=" + f.name
		}
		cells[f.name] = text
	}
	return fstest.MapFS{
		"sheet/table.txt": &fstest.MapFile{Data: formatRawTable(cells)},
	}, nil
}

// FormatTable formats v as a fixed-width 2x2 ASCII table with centered column
// headers A and B and row headers 1 and 2.
func (v Values) FormatTable() []byte {
	cells := make(map[string]string, len(v))
	for name, val := range v {
		cells[name] = string(appendValue(nil, val))
	}
	return formatRawTable(cells)
}

func formatRawTable(cells map[string]string) []byte {
	var b bytes.Buffer
	b.WriteString("  |    A    |    B    |\n")
	b.WriteString("--+---------+---------+\n")
	for _, row := range tableRowNames {
		b.WriteString(row + " |")
		for _, col := range tableColNames {
			val := cells[col+row]
			fmt.Fprintf(&b, " %-*s |", tableCellWidth, val)
		}
		b.WriteByte('\n')
	}
	return b.Bytes()
}

func readTableCells(path, table string) ([]cellFile, error) {
	table = strings.ReplaceAll(table, "\r\n", "\n")
	table = strings.TrimPrefix(table, "\n")
	table = strings.TrimSuffix(table, "\n")
	lines := strings.Split(table, "\n")
	if len(lines) < 3 {
		return nil, newError(codeMalformed, []Position{{Path: path, Line: 1}}, "%s: incomplete table", path)
	}
	cols, err := parseTableHeader(path, lines[0])
	if err != nil {
		return nil, err
	}
	if !isTableSeparator(lines[1]) {
		return nil, newError(codeMalformed, []Position{{Path: path, Line: 2}}, "%s: line 2: expected table separator", path)
	}
	seenRows := map[string]bool{}
	var files []cellFile
	for i, line := range lines[2:] {
		lineNo := i + 3
		parts := splitTableRow(line)
		if len(parts) != len(cols)+1 {
			return nil, newError(codeMalformed, []Position{{Path: path, Line: lineNo}}, "%s: line %d: expected %d columns, got %d", path, lineNo, len(cols), len(parts)-1)
		}
		row := strings.TrimSpace(parts[0])
		if row == "" {
			return nil, newError(codeMalformed, []Position{{Path: path, Line: lineNo}}, "%s: line %d: missing row label", path, lineNo)
		}
		if seenRows[row] {
			return nil, newError(codeMalformed, []Position{{Path: path, Line: lineNo}}, "%s: line %d: duplicate row %q", path, lineNo, row)
		}
		seenRows[row] = true
		for c, raw := range parts[1:] {
			text := strings.TrimSpace(raw)
			if text == "" {
				continue
			}
			name := cols[c] + row
			files = append(files, cellFile{
				name: name,
				path: path,
				data: []byte(text + "\n"),
			})
		}
	}
	sortFiles(files)
	return files, nil
}

func parseTableHeader(path, line string) ([]string, error) {
	parts := splitTableRow(line)
	if len(parts) < 2 {
		return nil, newError(codeMalformed, []Position{{Path: path, Line: 1}}, "%s: malformed header", path)
	}
	seen := map[string]bool{}
	cols := make([]string, len(parts)-1)
	for i, p := range parts[1:] {
		col := strings.TrimSpace(p)
		if col == "" {
			return nil, newError(codeMalformed, []Position{{Path: path, Line: 1}}, "%s: empty column header", path)
		}
		if seen[col] {
			return nil, newError(codeMalformed, []Position{{Path: path, Line: 1}}, "%s: duplicate column %q", path, col)
		}
		seen[col] = true
		cols[i] = col
	}
	return cols, nil
}

func isTableSeparator(line string) bool {
	s := strings.TrimSpace(line)
	if s == "" || !strings.Contains(s, "-") {
		return false
	}
	for _, r := range s {
		if r != '-' && r != '+' {
			return false
		}
	}
	return true
}

func splitTableRow(line string) []string {
	line = strings.TrimRight(line, " \t\r")
	line = strings.TrimSuffix(line, "|")
	return strings.Split(line, "|")
}
