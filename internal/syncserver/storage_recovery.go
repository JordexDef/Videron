package syncserver

import (
	"io/fs"
	"os"
	"regexp"
	"strings"
)

var stagedUploadName = regexp.MustCompile(`^\.upload-[0-9a-f]{32}$`)
var stagedProjectName = regexp.MustCompile(`^\.creating-[A-Z2-7]{26,}$`)

// Project creation publishes a directory containing only its name. Before
// the rename, a crash can leave either that file or an empty directory.
func recoverProjectCreations(root *os.Root, entries []fs.DirEntry) error {
	for _, entry := range entries {
		dir := entry.Name()
		if !entry.IsDir() || !stagedProjectName.MatchString(dir) {
			continue
		}
		children, err := fs.ReadDir(root.FS(), dir)
		if err != nil {
			return err
		}
		if len(children) != 0 {
			if len(children) != 1 || children[0].Name() != "name" || !children[0].Type().IsRegular() {
				continue
			}
			if err := root.Remove(dir + "/name"); err != nil {
				return err
			}
		}
		if err := root.Remove(dir); err != nil {
			return err
		}
	}
	return nil
}

// Called under the process-wide writer lock, before this directory accepts
// writes. A killed process cannot run stageFile's deferred cleanup.
func recoverStorageDirectory(root *os.Root) ([]fs.DirEntry, error) {
	entries, err := fs.ReadDir(root.FS(), ".")
	if err != nil {
		return nil, err
	}
	kept := entries[:0]
	for _, entry := range entries {
		name := entry.Name()
		if strings.HasPrefix(name, ".upload-") && stagedUploadName.MatchString(name) && entry.Type().IsRegular() {
			if err := root.Remove(name); err != nil {
				return nil, err
			}
			continue
		}
		kept = append(kept, entry)
	}
	return kept, nil
}
