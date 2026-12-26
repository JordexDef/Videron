// Package projectbackup protects a single project in a private, offline
// Videron snapshot. It never needs access to the snapshot's server identity.
package projectbackup

import (
	"bytes"
	"crypto/sha256"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"regexp"
	"runtime"
	"strings"
)

const (
	Archive       = "project.vdb"
	Receipt       = "project.vdb.commit"
	staged        = ".project.vdb.tmp"
	stagedReceipt = ".project.vdb.commit.tmp"
	maxFiles      = 1<<20 + 4
	maxSize       = 1 << 30
	maxTotal      = 64 << 30
)

var (
	badBackup = errors.New("invalid or changed Videron project backup")
	lineageID = regexp.MustCompile("^[0-9a-f]{64}$")
	record    = regexp.MustCompile(`^((objects|revisions)-[0-9a-f]{64}\.json|\.upload-[0-9a-f]{32})$`)
)

func allowed(name, lineage string) bool {
	return name == "main-"+lineage || name == "name" || name == ".protected" || name == Window || record.MatchString(name)
}

func directory(path string) (*os.Root, error) {
	info, err := os.Lstat(path)
	if err != nil {
		return nil, err
	}
	if !info.IsDir() {
		return nil, badBackup
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		return nil, err
	}
	if opened, err := root.Stat("."); err != nil || !os.SameFile(info, opened) {
		root.Close()
		return nil, badBackup
	}
	return root, nil
}

func regular(root *os.Root, name string) (*os.File, error) {
	info, err := root.Lstat(name)
	if err != nil {
		return nil, err
	}
	if !info.Mode().IsRegular() {
		return nil, badBackup
	}
	f, err := root.Open(name)
	if err != nil {
		return nil, err
	}
	if opened, err := f.Stat(); err != nil || !os.SameFile(info, opened) {
		f.Close()
		return nil, badBackup
	}
	return f, nil
}

func syncDir(root *os.Root) error {
	// Windows supports flushing files but not ordinary directory handles.
	if runtime.GOOS == "windows" {
		return nil
	}
	d, err := root.Open(".")
	if err != nil {
		return err
	}
	defer d.Close()
	return d.Sync()
}

// Matches includes a recovery journal even when the previous process already
// removed main. An archive alone means retirement has finished.
func Matches(dir, lineage string) (bool, error) {
	if !lineageID.MatchString(lineage) {
		return false, badBackup
	}
	root, err := directory(dir)
	if err != nil {
		return false, err
	}
	defer root.Close()
	e, err := scan(root, "")
	if err != nil {
		return false, err
	}
	if e.receipt {
		f, err := regular(root, Receipt)
		if err != nil {
			return false, err
		}
		defer f.Close()
		var id [64]byte
		if _, err := io.ReadFull(f, id[:]); err != nil || !lineageID.Match(id[:]) ||
			(e.lineage != "" && e.lineage != string(id[:])) {
			return false, badBackup
		}
		return string(id[:]) == lineage, nil
	}
	if e.complete() {
		return false, nil
	}
	// A missing mount or incomplete snapshot is not a different project.
	if e.lineage == "" || e.archive {
		return false, badBackup
	}
	return e.lineage == lineage, nil
}

type entries struct {
	files                                 []string
	lineage                               string
	archive, receipt, stage, stageReceipt bool
}

func (e entries) complete() bool {
	return e.archive && !e.receipt && !e.stage && !e.stageReceipt && len(e.files) == 0
}

func scan(root *os.Root, lineage string) (entries, error) {
	var e entries
	// A bind mount can disappear while a plan still holds the old directory
	// open. Do not report a successful migration of the wrong snapshot.
	here, err := os.Lstat(root.Name())
	if err != nil {
		return e, err
	}
	if opened, err := root.Stat("."); err != nil || !os.SameFile(here, opened) {
		return e, badBackup
	}
	list, err := fs.ReadDir(root.FS(), ".")
	if err != nil {
		return e, err
	}
	for _, item := range list {
		if !item.Type().IsRegular() {
			return e, badBackup
		}
		name := item.Name()
		switch name {
		case Archive:
			e.archive = true
		case Receipt:
			e.receipt = true
		case staged:
			e.stage = true
		case stagedReceipt:
			e.stageReceipt = true
		default:
			if id, ok := strings.CutPrefix(name, "main-"); ok {
				if e.lineage != "" || !lineageID.MatchString(id) || (lineage != "" && lineage != id) {
					return e, badBackup
				}
				e.lineage = id
			}
			if !allowed(name, e.lineage) || len(e.files) >= maxFiles {
				return e, badBackup
			}
			e.files = append(e.files, name)
		}
	}
	return e, nil
}

// Stream a source record, binding both name and bytes to its retirement hash.
// The same check is made again before any original can be removed.
func copyRecord(root *os.Root, name, lineage string, dst io.Writer, header func(int64) error) ([32]byte, error) {
	var sum [32]byte
	f, err := regular(root, name)
	if err != nil {
		return sum, err
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return sum, err
	}
	if info.Size() > maxSize {
		return sum, badBackup
	}
	var data io.Reader = f
	if name == Window {
		raw, err := ReadWindow(f, info.Size(), lineage)
		if err != nil {
			return sum, err
		}
		data = bytes.NewReader(raw)
	}
	if header != nil {
		if err = header(info.Size()); err != nil {
			return sum, err
		}
	}
	h := sha256.New()
	io.WriteString(h, name+"\x00")
	w := io.Writer(h)
	if dst != nil {
		w = io.MultiWriter(dst, h)
	}
	if n, err := io.Copy(w, io.LimitReader(data, info.Size()+1)); err != nil || n != info.Size() {
		return sum, fmt.Errorf("%w: %s", badBackup, name)
	}
	h.Sum(sum[:0])
	return sum, nil
}

func publish(root *os.Root, from, to string) error {
	if _, err := root.Lstat(to); !errors.Is(err, fs.ErrNotExist) {
		return badBackup
	}
	if err := root.Rename(from, to); err != nil {
		return err
	}
	return syncDir(root)
}

func create(root *os.Root, name string, write func(io.Writer) error) error {
	f, err := root.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if err != nil {
		return err
	}
	err = write(f)
	if err == nil {
		err = f.Sync()
	}
	if closeErr := f.Close(); err == nil {
		err = closeErr
	}
	return err
}

func removeStage(root *os.Root) error {
	for _, name := range []string{staged, stagedReceipt} {
		if err := root.Remove(name); err != nil && !errors.Is(err, fs.ErrNotExist) {
			return err
		}
	}
	return nil
}
