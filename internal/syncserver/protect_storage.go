package syncserver

import (
	"crypto/rand"
	"encoding/hex"
	"errors"
	"io"
	"io/fs"
	"os"
	"strings"

	"videron/internal/syncclient/protectwire"
)

const protectionMarker = ".protected"
const stagePrefix = ".protect-new-"
const backupPrefix = ".protect-old-"

func protectionStage(dir string) string { return stagePrefix + dir }

var errProtectionStorage = errors.New("incomplete project protection transaction")

// Persist the lineage transition in the same directory as the encrypted
// bootstrap. No password, plaintext workspace title or content goes here.
func (s *store) loadProtection() error {
	if s.lineage != "" {
		var err error
		s.protectionSalt, err = bootstrapSalt(s.root, "main-"+s.lineage)
		if err != nil {
			return err
		}
	}
	f, err := regularFile(s.root, protectionMarker)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	defer f.Close()
	raw, err := io.ReadAll(io.LimitReader(f, 260))
	fields := strings.Split(string(raw), "\n")
	if err != nil || len(fields) != 4 || !hexID.MatchString(fields[0]) || !hexID.MatchString(fields[1]) ||
		fields[0] == fields[1] || fields[1] != s.lineage || fields[2] != s.main ||
		!hexID.MatchString(fields[3]) || s.protectionSalt == nil {
		return errProtectionStorage
	}
	s.previousLineage, s.protectionDigest = fields[0], fields[3]
	return nil
}

// Never remove unrelated files during startup cleanup. Project directories
// are flat and the only partial file a crashed upload can leave is .upload-*.
func checkProtectionDir(parent *os.Root, dir string) error {
	info, err := parent.Lstat(dir)
	if err != nil {
		return err
	}
	if !info.IsDir() {
		return errProtectionStorage
	}
	files, err := fs.ReadDir(parent.FS(), dir)
	if err != nil {
		return err
	}
	for _, file := range files {
		name := file.Name()
		if !file.Type().IsRegular() || !(name == "name" || name == protectionMarker || name == pendingBackups ||
			stagedUploadName.MatchString(name) || diskBlob.MatchString(name) ||
			strings.HasPrefix(name, "main-") && hexID.MatchString(name[5:])) {
			return errProtectionStorage
		}
	}
	return nil
}

// A single project has at most one transaction. Both renames take place in
// one parent, on one volume. The presence of the canonical directory is the
// commit point: missing means restore the complete old project, present with
// a valid marker means finish discarding the old generation.
func recoverProtections(parent *os.Root, defaultProject bool, catalog *projectCatalog) error {
	entries, err := fs.ReadDir(parent.FS(), ".")
	if err != nil {
		return err
	}
	for _, prefix := range []string{backupPrefix, stagePrefix} {
		for _, entry := range entries {
			path := entry.Name()
			dir, ok := strings.CutPrefix(path, prefix)
			if !ok || (defaultProject && dir != "space") || (!defaultProject && !hexID.MatchString(dir)) {
				continue
			}
			if err := checkProtectionDir(parent, path); err != nil {
				return err
			}
			if prefix == backupPrefix {
				_, err := parent.Lstat(dir)
				if errors.Is(err, fs.ErrNotExist) {
					if err = parent.Rename(path, dir); err != nil {
						return err
					}
					if err = syncDirectory(parent, "."); err != nil {
						return err
					}
					continue
				}
				if err != nil {
					return err
				}
				if err := verifyReplacement(parent, dir); err != nil {
					return err
				}
				backups, err := catalog.protectedBackups(dir)
				if err != nil {
					return err
				}
				if err := backups.resume(parent, dir); err != nil {
					return err
				}
				if err = syncDirectory(parent, "."); err != nil {
					return err
				}
			}
			if err := parent.RemoveAll(path); err != nil {
				return err
			}
			if err := syncDirectory(parent, "."); err != nil {
				return err
			}
		}
	}
	return nil
}

// Before removing the last plaintext backup after a crash, confirm every
// published file, including the complete history. No new writes could have
// reached the store while the old directory was still awaiting cleanup.
func verifyReplacement(parent *os.Root, dir string) error {
	current, err := openStoreDirectory(parent, dir)
	if err != nil {
		return err
	}
	defer current.root.Close()
	if current.previousLineage == "" {
		return errProtectionStorage
	}
	if dir != "space" {
		if _, err := readProjectName(current.root, "name"); err != nil {
			return err
		}
	}
	current.mu.Lock()
	err = current.restorePage(0, len(current.paths))
	current.mu.Unlock()
	if err != nil {
		return err
	}
	sum := protectwire.Snapshot(current.lineage, current.main, "", current.files)
	if hex.EncodeToString(sum[:]) != current.protectionDigest {
		return errProtectionStorage
	}
	return nil
}

// Called only with the project, transfer and store locks held. After closing
// the root (required on Windows) a failure must either reopen the old project
// or make every access fail closed until recovery on restart.
func (next *protection) replace(parent *os.Root, dir string, s *store) error {
	stage, backup := protectionStage(dir), backupPrefix+dir
	if _, err := parent.Lstat(backup); !errors.Is(err, fs.ErrNotExist) {
		return errProtectionStorage
	}
	if err := checkProtectionDir(parent, dir); err != nil {
		return err
	}
	lineage := string(next.Lineage[:])
	sum := protectwire.Snapshot(lineage, next.main, "", next.files)
	digest := hex.EncodeToString(sum[:])
	marker := strings.Join([]string{s.lineage, lineage, next.main, digest}, "\n")
	if err := writeProjectMetadata(parent, stage+"/"+protectionMarker, marker); err != nil {
		return err
	}
	if dir != "space" {
		if err := writeProjectMetadata(parent, stage+"/name", s.projectName); err != nil {
			return err
		}
	}
	if err := syncDirectory(parent, stage); err != nil {
		return err
	}
	if err := syncDirectory(parent, "."); err != nil {
		return err
	}
	s.retirement = errProtectionStorage
	s.root.Close()
	err := parent.Rename(dir, backup)
	if err == nil {
		err = syncDirectory(parent, ".")
		if err == nil {
			err = parent.Rename(stage, dir)
		}
		if err != nil {
			if parent.Rename(backup, dir) != nil || syncDirectory(parent, ".") != nil {
				return errProtectionStorage
			}
		}
	}
	root, openErr := parent.OpenRoot(dir)
	if openErr != nil {
		return openErr
	}
	s.root = root
	if err != nil {
		s.retirement = nil
		return err
	}
	// No request can observe a new index before both durability and the
	// removal of the old plaintext files have been confirmed.
	if err = syncDirectory(parent, "."); err != nil {
		return err
	}
	if err = next.batch.finish(parent, dir); err != nil {
		return err
	}
	if err = parent.RemoveAll(backup); err != nil {
		return err
	}
	if err = syncDirectory(parent, "."); err != nil {
		return err
	}
	s.previousLineage, s.protectionSalt = s.lineage, next.salt
	s.protectionDigest = digest
	s.lineage, s.main = lineage, next.main
	s.indexJSON, s.indexEpoch, s.unhashed = nil, rand.Text(), nil
	s.paths, s.files = make([]string, 0, len(next.files)), next.files
	s.revisionCount = next.revisions
	for path := range s.files {
		s.paths = append(s.paths, path)
	}
	s.retirement = nil
	s.announce()
	return nil
}
