package syncserver

import (
	"crypto/sha256"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"runtime"
	"strings"

	"videron/internal/projectbackup"
)

const rotationIndex = "catalog.v1"

type rotationMode int

const (
	rotationExisting rotationMode = iota
	rotationCreate
	rotationOffline // immutable maintenance copy of the server data directory
)

type rotation struct {
	root   *os.Root
	live   fs.FileInfo
	mode   rotationMode
	Limit  int           `json:"limit"`
	Items  []rollingItem `json:"items"` // newest first, independent of clock changes
	Last   string        `json:"last,omitempty"`
	Remove []string      `json:"remove,omitempty"` // unpublished capture or expired snapshots
}

func (mode rotationMode) validDir(info fs.FileInfo) bool {
	mask := fs.FileMode(0077)
	if mode == rotationOffline {
		// Copy tools may set 0755 inside the administrator's backup root.
		// Follow the same policy as for other maintenance snapshots.
		mask = 0022
	}
	return info.IsDir() && (runtime.GOOS == "windows" || info.Mode().Perm()&mask == 0)
}

func rotationDir(parent *os.Root, dir string, mode rotationMode) (*os.Root, error) {
	if mode == rotationCreate {
		if err := parent.Mkdir(dir, 0700); err != nil && !errors.Is(err, fs.ErrExist) {
			return nil, err
		}
	}
	info, err := parent.Lstat(dir)
	if err != nil {
		return nil, err
	}
	if !mode.validDir(info) {
		return nil, errRollingStorage
	}
	if mode == rotationCreate {
		if err = syncDirectory(parent, "."); err != nil {
			return nil, err
		}
	}
	root, err := parent.OpenRoot(dir)
	if err != nil {
		return nil, err
	}
	if opened, err := root.Stat("."); err != nil || !os.SameFile(opened, info) {
		root.Close()
		return nil, errRollingStorage
	}
	return root, nil
}

func (c *projectCatalog) openRotation(dir string, create bool) (*rotation, error) {
	mode := rotationExisting
	if create {
		mode = rotationCreate
	}
	return readRotation(c.data, dir, mode)
}

// An administrator's full snapshot can itself contain older rolling backups.
// Read the copied inventory without cleanup, recovery writes or retention.
// An incomplete copy must block protection until its state is resolved.
func nestedRollingSnapshots(base string, dir string) (map[string]string, error) {
	abs, err := filepath.Abs(base)
	if err != nil {
		return nil, err
	}
	info, err := os.Lstat(abs)
	if err != nil || !rotationOffline.validDir(info) {
		return nil, errRollingStorage
	}
	data, err := os.OpenRoot(abs)
	if err != nil {
		return nil, err
	}
	defer data.Close()
	if opened, err := data.Stat("."); err != nil || !os.SameFile(opened, info) {
		return nil, errRollingStorage
	}
	r, err := readRotation(data, dir, rotationOffline)
	if err != nil || r == nil {
		return nil, err
	}
	defer r.root.Close()
	paths := make(map[string]string, len(r.Items))
	for _, item := range r.Items {
		paths[item.ID] = filepath.Join(r.root.Name(), item.ID)
	}
	return paths, nil
}

func readRotation(data *os.Root, dir string, mode rotationMode) (*rotation, error) {
	if dir != "space" && !hexID.MatchString(dir) {
		return nil, errRollingStorage
	}
	parent, err := rotationDir(data, "rolling", mode)
	if mode != rotationCreate && errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	defer parent.Close()
	root, err := rotationDir(parent, dir, mode)
	if mode != rotationCreate && errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	rel := dir
	if dir != "space" {
		rel = "projects/" + dir
	}
	live, err := data.Lstat(rel)
	if (err != nil && !errors.Is(err, fs.ErrNotExist)) || (live != nil && !live.IsDir()) {
		root.Close()
		return nil, errRollingStorage
	}
	r := &rotation{root: root, live: live, mode: mode, Limit: defaultRollingLimit}
	if err = r.load(); err != nil {
		root.Close()
		return nil, err
	}
	return r, nil
}

// A bind mount can point a snapshot directory at the live project without
// using a symlink. Check identity before recovery as well as during pruning.
func (r *rotation) checkDirectory(info fs.FileInfo) error {
	if !r.mode.validDir(info) || r.live != nil && os.SameFile(info, r.live) {
		return errRollingStorage
	}
	return nil
}

// The on-disk catalog is a bounded JSON record followed by its SHA-256.
// No user-controlled names or filesystem paths are stored in the index.
func (r *rotation) readIndex() error {
	f, err := regularFile(r.root, rotationIndex)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	defer f.Close()
	const limit = 32 << 10
	raw, err := io.ReadAll(io.LimitReader(f, limit+1))
	if err != nil {
		return err
	}
	n := len(raw) - sha256.Size
	if n <= 0 || len(raw) > limit || sha256.Sum256(raw[:n]) != [32]byte(raw[n:]) {
		return errRollingStorage
	}
	if json.Unmarshal(raw[:n], r) != nil || r.Limit < 1 || r.Limit > maxRollingLimit || len(r.Items) > r.Limit || len(r.Remove) > maxRollingLimit {
		return errRollingStorage
	}
	if (len(r.Items) == 0 && r.Last != "") || (len(r.Items) > 0 && !hexID.MatchString(r.Last)) {
		return errRollingStorage
	}
	return nil
}

func (r *rotation) load() error {
	root, err := r.root.Stat(".")
	if err != nil || r.checkDirectory(root) != nil {
		return errRollingStorage
	}
	var entries []fs.DirEntry
	if r.mode == rotationOffline {
		entries, err = fs.ReadDir(r.root.FS(), ".")
	} else {
		entries, err = recoverStorageDirectory(r.root)
	}
	if err != nil {
		return err
	}
	if err = r.readIndex(); err != nil {
		return err
	}
	// A catalog rename may be visible even when its directory sync failed.
	// Confirm that publication before unlinking any expired snapshot.
	if r.mode == rotationOffline {
		if len(r.Remove) != 0 {
			return errRollingStorage
		}
	} else if err = syncDirectory(r.root, "."); err != nil {
		return err
	}
	expected := make(map[string]bool, len(r.Items)+len(r.Remove))
	for _, item := range r.Items {
		if !hexID.MatchString(item.ID) || expected[item.ID] || (item.Kind != "auto" && item.Kind != "manual") {
			return errRollingStorage
		}
		expected[item.ID] = true
	}
	for _, id := range r.Remove {
		if _, ok := expected[id]; ok || !hexID.MatchString(id) {
			return errRollingStorage
		}
		expected[id] = false
	}
	seen := []fs.FileInfo{root}
	for _, e := range entries {
		if e.Name() == rotationIndex {
			continue
		}
		if _, ok := expected[e.Name()]; !ok || !e.IsDir() {
			return errRollingStorage
		}
		info, err := r.root.Lstat(e.Name())
		if err != nil || r.checkDirectory(info) != nil {
			return errRollingStorage
		}
		for _, other := range seen {
			if os.SameFile(info, other) {
				return errRollingStorage
			}
		}
		seen = append(seen, info)
		delete(expected, e.Name())
	}
	for _, required := range expected {
		if required {
			return errRollingStorage
		}
	}
	if r.mode == rotationOffline {
		return nil
	}
	return r.cleanup()
}

func (r *rotation) persist() error {
	raw, err := json.Marshal(r)
	if err != nil {
		return err
	}
	sum := sha256.Sum256(raw)
	if err = writeProjectMetadata(r.root, rotationIndex, string(append(raw, sum[:]...))); err != nil {
		return err
	}
	return syncDirectory(r.root, ".")
}

func (r *rotation) publish() error {
	if len(r.Items) > r.Limit {
		for _, item := range r.Items[r.Limit:] {
			r.Remove = append(r.Remove, item.ID)
		}
		r.Items = r.Items[:r.Limit]
	}
	if err := r.persist(); err != nil {
		return err
	}
	return r.cleanup()
}

func (r *rotation) cleanup() error {
	if len(r.Remove) == 0 {
		return nil
	}
	for _, id := range r.Remove {
		if err := r.removeSnapshot(id); err != nil {
			return err
		}
	}
	if err := syncDirectory(r.root, "."); err != nil {
		return err
	}
	r.Remove = nil
	return r.persist()
}

// Delete only index-owned directories of known, regular backup files.
// Remove entries individually so unexpected siblings are never swept away.
func (r *rotation) removeSnapshot(id string) error {
	if !hexID.MatchString(id) {
		return errRollingStorage
	}
	dir, err := rotationDir(r.root, id, rotationExisting)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	defer dir.Close()
	if info, err := dir.Stat("."); err != nil || r.checkDirectory(info) != nil {
		return errRollingStorage
	}
	files, err := fs.ReadDir(dir.FS(), ".")
	if err != nil {
		return err
	}
	for _, entry := range files {
		name := entry.Name()
		main, ok := strings.CutPrefix(name, "main-")
		// Protection can leave temporary ciphertext before publishing its
		// recovery journal. Never remove a pending commit receipt.
		temporary := name == "."+projectbackup.Archive+".tmp" || name == "."+projectbackup.Receipt+".tmp"
		if !entry.Type().IsRegular() || !(name == "name" || name == protectionMarker || temporary ||
			name == windowName || name == projectbackup.Archive || diskBlob.MatchString(name) || ok && hexID.MatchString(main)) {
			return errRollingStorage
		}
	}
	for _, entry := range files {
		if err = dir.Remove(entry.Name()); err != nil {
			return err
		}
	}
	if err = dir.Close(); err != nil {
		return err
	}
	return r.root.Remove(id)
}
