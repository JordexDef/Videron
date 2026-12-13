package workspacestore

import (
	"crypto/sha256"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"strings"
)

// Keep the cleanup authorization in this device's private config, outside
// the synchronized directory. A downloaded workspace cannot instruct us to
// delete another history. Only IDs enumerated locally are ever retired.
type protectionCleanup struct {
	OldLineage string
	Before     []string
	After      []string
}

const cleanupScope = "videron.space.protection.cleanup"

// On Unix, syncing file contents alone does not make the new directory
// entries durable. Fence the graph and journal before the main replacement,
// and the replacement itself before retiring any plaintext.
func syncProtectionDirectories(dirs ...string) error {
	if runtime.GOOS == "windows" {
		return nil
	}
	for _, path := range dirs {
		dir, err := os.Open(path)
		if err != nil {
			return err
		}
		err = dir.Sync()
		dir.Close()
		if err != nil {
			return err
		}
	}
	return nil
}

func (s *Session) protectionCleanupPath() (string, error) {
	cursor, err := s.cursorPath()
	if err != nil {
		return "", err
	}
	return cursor + "." + s.Lineage() + ".cleanup", nil
}

func (s *Session) writeProtectionCleanup(oldLineage string, before, after []string) (string, error) {
	path, err := s.protectionCleanupPath()
	if err != nil {
		return "", err
	}
	data, err := json.Marshal(protectionCleanup{oldLineage, before, after})
	if err != nil {
		return "", err
	}
	defer clear(data)
	sealed, err := s.key.SealBytes(cleanupScope, SessionID(path), data)
	if err != nil {
		return "", err
	}
	if _, err = WriteAtomic(path, sealed, ".protect-*.tmp"); err != nil {
		return "", err
	}
	graph := s.graphPath()
	if err = syncProtectionDirectories(filepath.Join(graph, "objects"), filepath.Join(graph, "revisions"),
		graph, filepath.Dir(graph), filepath.Dir(s.path), filepath.Dir(path)); err != nil {
		_ = os.Remove(path)
		return "", err
	}
	return path, nil
}

func (s *Session) resumeProtectionCleanup() error {
	path, err := s.protectionCleanupPath()
	if err != nil {
		return err
	}
	if _, err = os.Lstat(path); errors.Is(err, os.ErrNotExist) {
		return nil
	} else if err != nil {
		return err
	}
	return WithWriteLock(s.path, func() error { return s.finishProtectionCleanup(path) })
}

func (s *Session) finishProtectionCleanup(path string) error {
	sealed, _, err := ReadFile(path)
	if err != nil {
		return err
	}
	raw, err := s.key.OpenBytes(cleanupScope, SessionID(path), sealed)
	if err != nil {
		return err
	}
	defer clear(raw)
	var journal protectionCleanup
	if json.Unmarshal(raw, &journal) != nil || !validSyncID(journal.OldLineage) ||
		journal.OldLineage == s.Lineage() || len(journal.After) == 0 {
		return errCorrupt
	}
	// Newly received encrypted branches are fine. Every encrypted record
	// present at migration must still exist and authenticate before cleanup.
	current, err := projectRecords(s)
	if err != nil {
		return err
	}
	want := make(map[string]bool, len(journal.After))
	for _, name := range journal.After {
		want[name] = true
	}
	for _, name := range current {
		if !want[name] {
			continue
		}
		kind, id := recordParts(name)
		data, err := s.readRecord(kind, id)
		clear(data)
		if err != nil {
			return err
		}
		delete(want, name)
	}
	if len(want) != 0 {
		return ErrSyncPending
	}
	if err = s.verifyCurrent(); err != nil {
		return err
	}
	if err = syncProtectionDirectories(filepath.Dir(s.path)); err != nil {
		return err
	}
	allowed := make(map[string]bool, len(journal.Before))
	for _, name := range journal.Before {
		allowed[name] = true
	}
	old := &Session{path: s.path}
	old.sync.meta.Lineage = journal.OldLineage
	if err = old.retireArchive(allowed); err != nil {
		return err
	}
	if remaining, err := projectRecords(old); err != nil {
		return err
	} else if len(remaining) != 0 {
		return errChanged
	}
	return os.Remove(path)
}

// Unix deletion first captures a file by rename, then verifies it again
// before unlinking it. Recover the narrow crash window between these steps.
// The temporary name is never enough evidence to remove a file.
func (s *Session) interruptedRetirements(allowed map[string]bool) ([]Session, error) {
	var records []Session
	for _, kind := range []string{"objects", "revisions"} {
		dir := filepath.Join(s.graphPath(), kind)
		entries, err := os.ReadDir(dir)
		if errors.Is(err, os.ErrNotExist) {
			continue
		}
		if err != nil {
			return nil, err
		}
		for _, entry := range entries {
			name := entry.Name()
			if !entry.Type().IsRegular() || !strings.HasPrefix(name, ".videron-removing-") || !strings.HasSuffix(name, ".tmp") {
				continue
			}
			path := filepath.Join(dir, name)
			raw, info, err := ReadFile(path)
			if err != nil {
				return nil, err
			}
			id := s.recordID(kind, raw)
			if allowed[filepath.Join(kind, id+".json")] {
				records = append(records, Session{path: path, info: info, digest: sha256.Sum256(raw)})
			}
			clear(raw)
		}
	}
	return records, nil
}
