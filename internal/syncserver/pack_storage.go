package syncserver

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"os"
	"slices"
	"strings"
)

// Older servers reject unrecognized main-* entries. Publish this fence
// before removing the first loose record so they cannot serve a partial
// project after an accidental downgrade.
const packCatalogName = "main-videron-packs.json"
const maxPackCatalog = 16 << 20

// Reserve physical filenames before publishing them. On either side of the
// manifest swap, only Remove can be garbage. Loose records can be retired
// only after rereading the committed pack and verifying byte identity.
type packCatalog struct {
	Version  int      `json:"version"`
	Lineage  string   `json:"lineage"`
	Shards   []string `json:"shards"`
	Remove   []string `json:"remove,omitempty"`
	Checksum string   `json:"checksum,omitempty"`
}

type packView struct {
	catalog    packCatalog
	records    map[string]*packedRecord
	duplicates []string
}

func (c packCatalog) marshal() ([]byte, error) {
	c.Checksum = ""
	raw, err := json.Marshal(c)
	if err != nil {
		return nil, err
	}
	c.Checksum = packDigest(raw)
	raw, err = json.Marshal(c)
	if err != nil || len(raw) > maxPackCatalog {
		return nil, errPack
	}
	return raw, nil
}

func packFileName(name string) bool {
	return strings.HasPrefix(name, ".videron-") && strings.HasSuffix(name, ".pack")
}

func readSmall(root *os.Root, name string, limit int) ([]byte, error) {
	f, err := regularFile(root, name)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil || info.Size() < 1 || info.Size() > int64(limit) {
		return nil, errPack
	}
	data := make([]byte, int(info.Size()))
	if _, err := io.ReadFull(f, data); err != nil {
		return nil, err
	}
	var extra [1]byte
	if n, err := f.Read(extra[:]); n != 0 || err != io.EOF {
		return nil, errPack
	}
	return data, nil
}

func loadShard(root *os.Root, lineage, id string) (map[string]*packedRecord, error) {
	raw, err := readSmall(root, packName(id), maxShardDisk)
	if err != nil {
		return nil, err
	}
	return decodeShard(raw, lineage, id)
}

func verifyLoose(root *os.Root, name string, rec *packedRecord) error {
	raw, err := readSmall(root, name, maxPackedRecord)
	if err != nil || len(raw) != rec.size || packDigest(raw) != rec.digest {
		return errPack
	}
	return nil
}

// Retirement is idempotent on a missing file. Never unlink a directory, a
// symlink or a changed record just because it has the right generated name.
func removeVerified(root *os.Root, name, digest string, limit int64) error {
	f, err := regularFile(root, name)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	opened, err := f.Stat()
	if err != nil || opened.Size() > limit {
		f.Close()
		return errPack
	}
	h := sha256.New()
	n, err := io.Copy(h, io.LimitReader(f, opened.Size()+1))
	if closeErr := f.Close(); err != nil || closeErr != nil || n != opened.Size() || hex.EncodeToString(h.Sum(nil)) != digest {
		return errPack
	}
	current, err := root.Lstat(name)
	if err != nil || !current.Mode().IsRegular() || !os.SameFile(opened, current) || current.Size() != n {
		return errPack
	}
	return root.Remove(name)
}

// Also used by offline export and maintenance backups. No recovery, writes
// or removals occur while merely examining an administrative snapshot.
func inspectPacks(root *os.Root, entries []fs.DirEntry, lineage string) (*packView, error) {
	hasManifest, hasWindow := false, false
	physical := map[string]bool{}
	for _, entry := range entries {
		switch name := entry.Name(); {
		case name == packCatalogName:
			hasManifest = true
		case name == windowName:
			hasWindow = true
		case packFileName(name):
			if !entry.Type().IsRegular() {
				return nil, errPack
			}
			physical[name] = true
		}
	}
	if !hasManifest && len(physical) == 0 {
		return nil, nil
	}
	if !hasManifest || !hasWindow || !hexID.MatchString(lineage) {
		return nil, errPack
	}
	raw, err := readSmall(root, packCatalogName, maxPackCatalog)
	if err != nil {
		return nil, err
	}
	view := &packView{records: map[string]*packedRecord{}}
	c := &view.catalog
	if json.Unmarshal(raw, c) != nil || c.Version != 1 || c.Lineage != lineage || !slices.IsSorted(c.Shards) || !slices.IsSorted(c.Remove) {
		return nil, errPack
	}
	canonical, err := c.marshal()
	if err != nil || !bytes.Equal(raw, canonical) {
		return nil, errPack
	}
	seen := map[string]bool{}
	for _, group := range [][]string{c.Shards, c.Remove} {
		for _, id := range group {
			if !hexID.MatchString(id) || seen[id] {
				return nil, errPack
			}
			seen[id] = true
			delete(physical, packName(id))
		}
	}
	if len(physical) != 0 {
		return nil, errPack
	}
	for _, id := range c.Shards {
		recs, err := loadShard(root, lineage, id)
		if err != nil {
			return nil, err
		}
		for name, rec := range recs {
			if view.records[name] != nil {
				return nil, errPack
			}
			view.records[name] = rec
		}
	}
	for _, entry := range entries {
		name := entry.Name()
		if rec := view.records[name]; rec != nil {
			if err := verifyLoose(root, name, rec); err != nil {
				return nil, err
			}
			view.duplicates = append(view.duplicates, name)
		}
	}
	return view, nil
}

func (s *store) publishCatalog(c packCatalog) error {
	raw, err := c.marshal()
	if err != nil {
		return err
	}
	tmp, _, err := stageFile(s.root, bytes.NewReader(raw))
	if err != nil {
		return err
	}
	defer s.root.Remove(tmp)
	if err = s.root.Rename(tmp, packCatalogName); err != nil {
		return err
	}
	if err = s.durability.publish(s.root, "."); err != nil {
		return err
	}
	actual, err := readSmall(s.root, packCatalogName, maxPackCatalog)
	if err != nil || !bytes.Equal(raw, actual) {
		return errPack
	}
	return nil
}

// Do not paper over a missing or externally changed manifest at the next
// rotation. Existing shards are immutable and fully verified on cold open;
// affected shards are authenticated again before replacement.
func (s *store) checkPackCatalog(current packCatalog) error {
	raw, err := readSmall(s.root, packCatalogName, maxPackCatalog)
	if len(current.Shards) == 0 && errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	expected, err := current.marshal()
	if err != nil || !bytes.Equal(raw, expected) {
		return errPack
	}
	sizes := make(map[string]int64, len(current.Shards))
	for _, rec := range s.packed {
		sizes[rec.shard] = max(sizes[rec.shard], rec.offset+int64(rec.stored))
	}
	for id, size := range sizes {
		info, err := s.root.Lstat(packName(id))
		if err != nil || !info.Mode().IsRegular() || info.Size() != size {
			return errPack
		}
	}
	return nil
}

func (s *store) recoverPacks(view *packView) error {
	if view == nil {
		return nil
	}
	if len(view.duplicates) == 0 && len(view.catalog.Remove) == 0 {
		return nil
	}
	// A crash can happen after the manifest rename but before the fsync.
	if err := s.durability.publish(s.root, "."); err != nil {
		return err
	}
	for _, name := range view.duplicates {
		if err := verifyLoose(s.root, name, view.records[name]); err != nil {
			return err
		}
	}
	for _, id := range view.catalog.Remove {
		if err := removeVerified(s.root, packName(id), id, maxShardDisk); err != nil {
			return err
		}
	}
	for _, name := range view.duplicates {
		if err := removeVerified(s.root, name, view.records[name].digest, maxPackedRecord); err != nil {
			return err
		}
	}
	if err := s.durability.publish(s.root, "."); err != nil {
		return err
	}
	if len(view.catalog.Remove) > 0 {
		view.catalog.Remove = nil
		return s.publishCatalog(view.catalog)
	}
	return nil
}

func (s *store) addPackIndex(view *packView) {
	if view == nil {
		return
	}
	s.packed = view.records
	for name, rec := range view.records {
		path := logicalPath(s.lineage, name)
		if _, ok := s.files[path]; !ok {
			s.addIndexFile(path, rec.digest)
		} else {
			s.files[path] = rec.digest
			delete(s.unhashed, path)
		}
	}
}
