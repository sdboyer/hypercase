package tutorial

import (
	"io/fs"

	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

var Project = decl.Project{UpdateVar: "SHEETS_UPDATE_GOLDEN"}

// Files converts an fs.FS into jenny.Files for file converters and
// perturbations.
func Files(fsys fs.FS, err error) (jenny.Files, error) {
	if err != nil {
		return nil, err
	}
	var fl jenny.Files
	err = fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := fs.ReadFile(fsys, p)
		if err != nil {
			return err
		}
		fl = append(fl, jenny.NewFile(p, data))
		return nil
	})
	if err != nil {
		return nil, err
	}
	return fl, nil
}
