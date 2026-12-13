package syncserver

import (
	"bytes"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"maps"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"unicode/utf8"

	"videron/internal/backupvault"
	"videron/internal/projectbackup"
	"videron/internal/syncclient/protectwire"
)

const pendingBackups = ".backup-pending"
const maxBackupJournal = 4 << 20

var errBackups = errors.New("cannot protect managed backups")

// The backup root is explicitly configured by the administrator. Neither the
// client nor a recovery journal supplies filesystem paths.
type backupStore struct {
	path     string
	identity os.FileInfo
	live     *os.Root
	rolling  map[string]string
}

func openBackups(data *os.Root, path string) (*backupStore, error) {
	if path == "" {
		return nil, nil
	}
	abs, err := filepath.Abs(path)
	if err != nil {
		return nil, err
	}
	info, err := os.Lstat(abs)
	if err != nil {
		return nil, err
	}
	if !info.IsDir() || runtime.GOOS != "windows" && info.Mode().Perm()&0022 != 0 {
		return nil, errors.New("backup root must be a private directory")
	}
	live, err := filepath.Abs(data.Name())
	if err != nil {
		return nil, err
	}
	for _, pair := range [][2]string{{abs, live}, {live, abs}} {
		rel, e := filepath.Rel(pair[0], pair[1])
		if e == nil && filepath.IsLocal(rel) {
			return nil, errors.New("backup root and live data must be separate")
		}
	}
	store := &backupStore{path: abs, identity: info, live: data}
	if _, err = store.directories("space"); err != nil {
		return nil, fmt.Errorf("cannot open backup root: %w", err)
	}
	return store, nil
}

// Include rolling snapshots in the same encryption transaction even when the
// operator has not registered any maintenance backups. Caller holds p.protect.
func (c *projectCatalog) protectedBackups(dir string) (*backupStore, error) {
	_, items, err := c.rollingList(dir)
	if err != nil {
		return nil, err
	}
	if len(items) == 0 {
		return c.backups, nil
	}
	store := backupStore{live: c.data}
	if c.backups != nil {
		store = *c.backups
	}
	store.rolling = make(map[string]string, len(items))
	for _, item := range items {
		// A maintenance snapshot is a single directory name, never a path.
		store.rolling["rolling/"+item.ID] = item.Path
	}
	return &store, nil
}

func (b *backupStore) mode() string {
	if b == nil {
		return "none"
	}
	return "managed"
}

func (b *backupStore) publicKey(h http.Header) ([]byte, error) {
	if len(h.Values("X-Videron-Protection")) != 1 || h.Get("X-Videron-Protection") != protectwire.Version ||
		len(h.Values("X-Videron-Backups")) != 1 || h.Get("X-Videron-Backups") != b.mode() {
		return nil, errBackups
	}
	values := h.Values("X-Videron-Backup-Key")
	if b == nil && len(values) == 0 {
		return nil, nil
	}
	if b == nil || len(values) != 1 || len(values[0]) > 4096 {
		return nil, errBackups
	}
	pub, err := base64.RawStdEncoding.Strict().DecodeString(values[0])
	if err != nil || backupvault.Validate(pub) != nil {
		return nil, errBackups
	}
	return pub, nil
}

func backupDir(path string) (bool, error) {
	st, err := os.Lstat(path)
	if errors.Is(err, fs.ErrNotExist) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	if !st.IsDir() || runtime.GOOS != "windows" && st.Mode().Perm()&0022 != 0 {
		return false, errBackups
	}
	return true, nil
}

// Support direct copies of the data directory as well as maintenance snapshots
// with an extra state/ level. A backup can predate the selected project.
func (b *backupStore) directories(dir string) (map[string]string, error) {
	if dir != "space" && !hexID.MatchString(dir) {
		return nil, errBackups
	}
	if b.path == "" {
		return maps.Clone(b.rolling), nil
	}
	st, err := os.Lstat(b.path)
	if err != nil || !st.IsDir() || !os.SameFile(st, b.identity) {
		return nil, errBackups
	}
	entries, err := os.ReadDir(b.path)
	if err != nil {
		return nil, err
	}
	result := make(map[string]string)
	maps.Copy(result, b.rolling)
	for _, snap := range entries {
		name := snap.Name()
		if !utf8.ValidString(name) {
			return nil, errBackups
		}
		base := filepath.Join(b.path, name)
		if ok, e := backupDir(base); e != nil || !ok {
			return nil, errBackups
		}
		nested := filepath.Join(base, "state")
		if ok, e := backupDir(nested); e != nil {
			return nil, e
		} else if ok {
			for _, child := range []string{"space", "projects"} {
				if also, e := backupDir(filepath.Join(base, child)); e != nil || also {
					return nil, errBackups
				}
			}
			base = nested
		}
		space, err := backupDir(filepath.Join(base, "space"))
		if err != nil {
			return nil, err
		}
		projects, err := backupDir(filepath.Join(base, "projects"))
		if err != nil {
			return nil, err
		}
		if !space && !projects {
			return nil, errBackups
		}
		// A maintenance copy of the complete data directory may itself
		// contain historical snapshots. They are outside live retention.
		nestedItems, e := nestedRollingSnapshots(base, dir)
		if e != nil {
			return nil, e
		}
		for id, folder := range nestedItems {
			result["maintenance/"+name+"/"+id] = folder
		}
		if dir == "space" {
			if space {
				result[name] = filepath.Join(base, "space")
			}
		} else if projects {
			path := filepath.Join(base, "projects", dir)
			if ok, e := backupDir(path); e != nil {
				return nil, e
			} else if ok {
				result[name] = path
			}
		}
	}
	// A mistaken bind mount must never turn a live project into its own
	// backup, even if its path has a different spelling.
	rel := "space"
	if dir != "space" {
		rel = "projects/" + dir
	}
	current, e := b.live.Stat(rel)
	if e != nil && !errors.Is(e, fs.ErrNotExist) {
		return nil, e
	}
	if current != nil {
		for _, path := range result {
			info, e := os.Lstat(path)
			if e != nil || os.SameFile(info, current) {
				return nil, errBackups
			}
		}
	}
	return result, nil
}

func (b *backupStore) count(dir, lineage string) (int, error) {
	dirs, err := b.directories(dir)
	if err != nil || lineage == "" {
		return 0, err
	}
	count := 0
	for _, path := range dirs {
		match, e := projectbackup.Matches(path, lineage)
		if e != nil {
			return 0, e
		}
		if match {
			count++
		}
	}
	return count, nil
}

// These fields travel only between local files during a live store swap.
// Recovery must account for each expected archive even if a mount is missing.
type backupJournal struct {
	Previous     string
	Public, Salt []byte
	Digests      map[string]string
}
type backupBatch struct {
	backupJournal
	plans []*projectbackup.Plan
	store *backupStore
	dirs  map[string]string
}

func (batch *backupBatch) close() {
	if batch == nil {
		return
	}
	for _, p := range batch.plans {
		p.Close()
	}
}

func (b *backupStore) prepare(dir, prev string, public, salt []byte, expected map[string]string) (*backupBatch, error) {
	if b == nil {
		if len(expected) != 0 {
			return nil, errBackups
		}
		return nil, nil
	}
	dirs, err := b.directories(dir)
	if err != nil {
		return nil, err
	}
	batch := &backupBatch{backupJournal: backupJournal{prev, public, salt, make(map[string]string)}, store: b, dirs: dirs}
	done := false
	defer func() {
		if !done {
			batch.close()
		}
	}()
	for name, digest := range expected {
		if dirs[name] == "" || !hexID.MatchString(digest) {
			return nil, errBackups
		}
	}
	for name, path := range dirs {
		matched, e := projectbackup.Matches(path, prev)
		if e != nil {
			return nil, e
		}
		digest := expected[name]
		if !matched {
			if digest != "" {
				if e = projectbackup.Committed(path, prev, digest, salt); e != nil {
					return nil, e
				}
				batch.Digests[name] = digest
			}
			continue
		}
		// A previous attempt may already have published this archive and retired
		// some original files. In that case the expected digest cannot change.
		_, e = os.Lstat(filepath.Join(path, projectbackup.Receipt))
		if e != nil && !errors.Is(e, fs.ErrNotExist) {
			return nil, e
		}
		published := e == nil
		plan, e := projectbackup.Prepare(path, prev, public, salt)
		if e != nil {
			return nil, e
		}
		batch.plans = append(batch.plans, plan)
		if published && digest != "" && digest != plan.ArchiveDigest() {
			return nil, errBackups
		}
		batch.Digests[name] = plan.ArchiveDigest()
	}
	done = true
	return batch, nil
}

func (batch *backupBatch) journal(parent *os.Root, dir string) error {
	if batch == nil {
		return nil
	}
	raw, err := json.Marshal(batch.backupJournal)
	if err != nil || len(raw)+sha256.Size > maxBackupJournal {
		return errBackups
	}
	check := sha256.Sum256(raw)
	if err = writeProjectMetadata(parent, dir+"/"+pendingBackups, string(append(raw, check[:]...))); err != nil {
		return err
	}
	return syncDirectory(parent, dir)
}

func (batch *backupBatch) finish(parent *os.Root, dir string) error {
	if batch == nil {
		return nil
	}
	dirs, err := batch.store.directories(dir)
	if err != nil || !maps.Equal(dirs, batch.dirs) {
		return errBackups
	}
	for _, plan := range batch.plans {
		if err := plan.Commit(); err != nil {
			return err
		}
	}
	if err := parent.Remove(dir + "/" + pendingBackups); err != nil {
		return err
	}
	return syncDirectory(parent, dir)
}

// A live swap is durable before retiring plaintext backups. A crash in this
// interval must finish every archive before the new lineage becomes visible.
func (b *backupStore) resume(parent *os.Root, dir string) error {
	f, err := regularFile(parent, dir+"/"+pendingBackups)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	raw, err := io.ReadAll(io.LimitReader(f, maxBackupJournal+1))
	f.Close()
	if err != nil || len(raw) > maxBackupJournal || len(raw) <= sha256.Size || b == nil {
		return errBackups
	}
	n := len(raw) - sha256.Size
	if sha256.Sum256(raw[:n]) != [32]byte(raw[n:]) {
		return errBackups
	}
	var record backupJournal
	if json.Unmarshal(raw[:n], &record) != nil || record.Digests == nil || backupvault.Validate(record.Public) != nil {
		return errBackups
	}
	s, err := openStoreDirectory(parent, dir)
	if err != nil {
		return err
	}
	defer s.root.Close()
	if record.Previous != s.previousLineage || !bytes.Equal(s.protectionSalt, record.Salt) {
		return errBackups
	}
	batch, err := b.prepare(dir, record.Previous, record.Public, record.Salt, record.Digests)
	if err != nil {
		return err
	}
	defer batch.close()
	if err = batch.journal(parent, dir); err != nil {
		return err
	}
	return batch.finish(parent, dir)
}
