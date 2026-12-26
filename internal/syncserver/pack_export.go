package syncserver

import (
	"bytes"
	"io"
	"io/fs"
	"os"
	"strings"

	"videron/internal/projectbackup"
)

// exportPackedProject expands an isolated, stopped project snapshot into a
// new empty staging directory. The caller must discard that staging directory
// on error and publish it only on success. Never run recovery on the source.
// As with a server backup this preserves ciphertext and the history window;
// it does not restore versions which were already retired before the copy.
func exportPackedProject(src, dst *os.Root) error {
	empty, err := fs.ReadDir(dst.FS(), ".")
	if err != nil {
		return err
	}
	if len(empty) != 0 {
		return fs.ErrExist
	}
	entries, err := fs.ReadDir(src.FS(), ".")
	if err != nil {
		return err
	}
	var lineage string
	var metadata []string
	for _, entry := range entries {
		switch name := entry.Name(); {
		case name == "name" || name == protectionMarker:
			metadata = append(metadata, name)
		case strings.HasPrefix(name, "main-") && hexID.MatchString(name[5:]):
			lineage = name[5:]
		}
	}
	if lineage == "" {
		return errPack
	}
	main := "main-" + lineage
	salt, err := bootstrapSalt(src, main)
	if err != nil {
		return err
	}
	snap, err := inspectProjectRecords(src, entries, &serverSnapshot{lineage: lineage}, backupScope{lineage: lineage, salt: salt})
	if err != nil {
		return err
	}
	if snap == nil {
		return errPack
	}
	copyRecord := func(name string) error {
		f, err := openLogical(src, snap.packed, name)
		if err != nil {
			return err
		}
		defer f.Close()
		info, err := f.Stat()
		if err != nil || info.Size() < 1 || info.Size() > maxBytes {
			return errPack
		}
		var data io.Reader = f
		if name == windowName {
			raw, err := projectbackup.ReadWindow(f, info.Size(), lineage)
			if err != nil {
				return err
			}
			data = bytes.NewReader(raw)
		}
		tmp, want, err := stageFile(dst, io.LimitReader(data, info.Size()+1))
		if err != nil {
			return err
		}
		defer dst.Remove(tmp)
		if st, err := dst.Lstat(tmp); err != nil || st.Size() != info.Size() {
			return errPack
		}
		got, err := fileHash(dst, tmp)
		if err != nil || want != got {
			return errPack
		}
		return dst.Rename(tmp, name)
	}
	for _, name := range append(snap.files, metadata...) {
		if name != main {
			if err := copyRecord(name); err != nil {
				return err
			}
		}
	}
	if err := syncDirectory(dst, "."); err != nil {
		return err
	}
	if err := copyRecord(main); err != nil {
		return err
	}
	return syncDirectory(dst, ".")
}
