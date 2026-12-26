package syncserver

import (
	"archive/tar"
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"os"
	"path/filepath"
	"slices"
	"sort"
	"strconv"
	"strings"
	"time"

	"videron/internal/backupvault"
	"videron/internal/projectbackup"
	"videron/internal/syncclient/backupwire"
	"videron/internal/syncclient/protectwire"
)

func backupProjectDir(id string) string {
	if id == "" {
		return "space"
	}
	return id
}

type serverSnapshot struct {
	backupwire.Item
	path, lineage string
	format        string
	files         []string
	packed        map[string]*packedRecord
}

type backupScope struct {
	lineage, previous string
	salt              []byte
}

// Both a manual capture and a lower limit can evict old snapshots. Apply
// either only to the same rolling inventory the user saw before confirming.
func rollingRevision(limit int, items []rollingItem) string {
	h := sha256.New()
	fmt.Fprintln(h, limit)
	for _, item := range items {
		fmt.Fprintln(h, item.ID)
	}
	return hex.EncodeToString(h.Sum(nil))
}

// A backup ID never becomes a path. Only an exact match in the selected
// project's inventory may be served. Retain the protection lock through GET,
// including the last byte, so a restore cannot race retention or encryption.
func (c *projectCatalog) serveBackups(w http.ResponseWriter, r *http.Request, p *namedProject, id string) {
	w.Header().Set("X-Videron-Backups-API", "1")
	switch r.Method {
	case http.MethodGet, http.MethodPost, http.MethodPatch:
	default:
		w.Header().Set("Allow", "GET, POST, PATCH")
		http.Error(w, "method not allowed", 405)
		return
	}
	query := r.URL.Query()
	key := query.Get("id")
	if r.URL.RawQuery != "" && (r.Method != http.MethodGet || len(query) != 1 || len(query["id"]) != 1 || !hexID.MatchString(key)) {
		http.Error(w, "invalid backup selector", 400)
		return
	}
	var policy backupwire.Policy
	if r.Method != http.MethodGet {
		data, err := io.ReadAll(http.MaxBytesReader(w, r.Body, 1024))
		if err != nil || json.Unmarshal(data, &policy) != nil || !hexID.MatchString(policy.Revision) ||
			(r.Method == http.MethodPatch && (policy.Limit < 1 || policy.Limit > maxRollingLimit)) ||
			(r.Method == http.MethodPost && policy.Limit != 0) {
			http.Error(w, "invalid retention", 400)
			return
		}
	}
	if !p.protect.TryLock() {
		http.Error(w, "project busy", 409)
		return
	}
	defer p.protect.Unlock()
	s := p.data
	s.mu.RLock()
	scope := backupScope{s.lineage, s.previousLineage, bytes.Clone(s.protectionSalt)}
	stale := s.lineage == "" || len(r.Header.Values("X-Videron-Lineage")) != 1 || r.Header.Get("X-Videron-Lineage") != s.lineage
	err := s.publicationError()
	s.mu.RUnlock()
	if stale || err != nil || p.stop.Err() != nil {
		http.Error(w, "project changed", 412)
		return
	}
	dir := backupProjectDir(id)
	if r.Method != http.MethodGet {
		limit, items, e := c.rollingList(dir)
		if e != nil {
			http.Error(w, "backup storage unavailable", 507)
			return
		}
		if rollingRevision(limit, items) != policy.Revision {
			http.Error(w, "backup list changed", 412)
			return
		}
		release, ok := beginDeviceCommit(r)
		if !ok {
			http.Error(w, "authentication required", 401)
			return
		}
		defer release()
		if r.Method == http.MethodPost {
			err = c.captureProject(p, dir, true, time.Now())
		} else {
			p.mu.Lock()
			if p.stop.Err() != nil {
				err = errProjectGone
			} else {
				err = c.rollingLimit(dir, policy.Limit, limit)
			}
			p.mu.Unlock()
		}
		if errors.Is(err, errRollingChanged) || errors.Is(err, errProjectGone) {
			http.Error(w, "backup list changed", 412)
			return
		}
		if err != nil {
			http.Error(w, "cannot save backup", 507)
			return
		}
	}
	list, found, err := c.inventory(dir, scope, key)
	if err != nil {
		http.Error(w, "backup storage unavailable", 507)
		return
	}
	if key == "" {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(list)
		return
	}
	if found == nil {
		http.Error(w, "backup not found", 404)
		return
	}
	if err = found.writeTo(w); err != nil {
		// Never finish the HTTP response normally after a short archive.
		panic(http.ErrAbortHandler)
	}
}

func (c *projectCatalog) inventory(dir string, s backupScope, key string) (backupwire.List, *serverSnapshot, error) {
	limit, items, err := c.rollingList(dir)
	list := backupwire.List{Items: []backupwire.Item{}, Limit: limit}
	if err != nil {
		return list, nil, err
	}
	list.Revision = rollingRevision(limit, items)
	if c.backups != nil {
		dirs, e := c.backups.directories(dir)
		if e != nil {
			return list, nil, e
		}
		for label, path := range dirs {
			// These snapshots are administrative copies. Their names and paths are
			// never disclosed and changing the rolling limit cannot retire them.
			hash := sha256.Sum256([]byte("videron.maintenance.v1\x00" + dir + "\x00" + s.lineage + "\x00" + label))
			item := rollingItem{ID: hex.EncodeToString(hash[:]), Kind: "maintenance", Path: path}
			// Preserved file mtimes describe the last edit, and a sealed
			// archive's mtime is the encryption date. Prefer the snapshot date.
			if !strings.Contains(label, "/") {
				if st, e := os.Lstat(filepath.Join(c.backups.path, label)); e == nil && st.IsDir() {
					item.Created = max(int64(0), st.ModTime().UnixMilli())
				}
			}
			items = append(items, item)
		}
	}
	if len(items) > backupwire.MaxItems {
		return list, nil, errBackups
	}
	for _, item := range items {
		if key != "" && item.ID != key {
			continue
		}
		snap, e := inspectSnapshot(item, s)
		if e != nil {
			return list, nil, e
		}
		if snap == nil {
			continue
		}
		if key != "" {
			return list, snap, nil
		}
		list.Items = append(list.Items, snap.Item)
	}
	sort.Slice(list.Items, func(i, j int) bool {
		a, b := list.Items[i], list.Items[j]
		if a.Created == b.Created {
			return a.ID < b.ID
		}
		return a.Created > b.Created
	})
	return list, nil, nil
}

func openSnapshot(path string) (*os.Root, error) {
	info, err := os.Lstat(path)
	if err != nil || !info.IsDir() {
		return nil, errBackups
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		return nil, err
	}
	if opened, e := root.Stat("."); e != nil || !os.SameFile(info, opened) {
		root.Close()
		return nil, errBackups
	}
	return root, nil
}

// A sealed vdb contains the pre-migration lineage, whereas a normal snapshot
// must match today's lineage and protection level exactly.
func inspectSnapshot(item rollingItem, s backupScope) (*serverSnapshot, error) {
	root, err := openSnapshot(item.Path)
	if err != nil {
		return nil, err
	}
	defer root.Close()
	snap := &serverSnapshot{Item: backupwire.Item{ID: item.ID, Kind: item.Kind, Created: item.Created}, path: item.Path, lineage: s.lineage, format: "tar"}
	entries, err := fs.ReadDir(root.FS(), ".")
	if err != nil || len(entries) == 0 || len(entries) > protectwire.MaxRecords+4 {
		return nil, errBackups
	}
	if len(entries) == 1 && entries[0].Name() == projectbackup.Archive {
		f, err := regularFile(root, projectbackup.Archive)
		if err != nil {
			return nil, err
		}
		defer f.Close()
		st, err := f.Stat()
		if err != nil {
			return nil, err
		}
		salt, prev, err := backupvault.Inspect(f)
		if err != nil {
			return nil, err
		}
		if prev != s.previous || !bytes.Equal(salt, s.salt) {
			return nil, nil
		}
		snap.Encrypted = true
		snap.format = "vdb"
		snap.Size = st.Size()
		if snap.Created == 0 {
			snap.Created = st.ModTime().UnixMilli()
		}
		return snap, nil
	}
	return inspectProjectRecords(root, entries, snap, s)
}

func inspectProjectRecords(root *os.Root, entries []fs.DirEntry, snap *serverSnapshot, s backupScope) (*serverSnapshot, error) {
	deriveTime := snap.Created == 0
	var main string
	for _, entry := range entries {
		name := entry.Name()
		switch {
		case name == packCatalogName || packFileName(name):
			// Only the logical records belong in the download. Validate
			// the complete project-scoped shard inventory below.
			continue
		case strings.HasPrefix(name, "main-") && hexID.MatchString(name[5:]):
			if main != "" {
				return nil, errBackups
			}
			main = name
		case diskBlob.MatchString(name), name == windowName:
		case name == "name" || name == protectionMarker || stagedUploadName.MatchString(name) || name == ".project.vdb.tmp" || name == ".project.vdb.commit.tmp":
			continue
		default:
			return nil, errBackups
		}
		info, err := entry.Info()
		if err != nil || !info.Mode().IsRegular() || info.Size() < 1 || info.Size() > maxBytes ||
			(name == windowName && info.Size() > maxWindowBytes) || snap.Size > protectwire.MaxBytes-info.Size() {
			return nil, errBackups
		}
		snap.Size += info.Size()
		if deriveTime {
			snap.Created = max(snap.Created, info.ModTime().UnixMilli())
		}
		snap.files = append(snap.files, name)
	}
	if main == "" {
		return nil, errBackups
	}
	if main != "main-"+s.lineage {
		return nil, nil
	}
	if snap.Kind == "maintenance" && slices.Contains(snap.files, windowName) {
		// A maintenance copy may have caught a transaction mid-flight.
		// Do not advertise a journal as an independently restorable backup.
		f, err := regularFile(root, windowName)
		if err != nil {
			return nil, err
		}
		info, err := f.Stat()
		if err == nil {
			_, err = projectbackup.ReadWindow(f, info.Size(), s.lineage)
		}
		f.Close()
		if err != nil {
			return nil, nil
		}
	}
	view, err := inspectPacks(root, entries, s.lineage)
	if err != nil {
		return nil, err
	}
	if view != nil {
		snap.packed = view.records
		// During an interrupted publication a verified loose duplicate
		// can coexist with its packed copy. Emit it exactly once.
		loose := make(map[string]bool, len(view.duplicates))
		for _, name := range view.duplicates {
			loose[name] = true
		}
		for name, rec := range view.records {
			if loose[name] {
				continue
			}
			if len(snap.files) >= protectwire.MaxRecords+2 || snap.Size > protectwire.MaxBytes-int64(rec.size) {
				return nil, errBackups
			}
			snap.files = append(snap.files, name)
			snap.Size += int64(rec.size)
		}
		sort.Strings(snap.files)
	}
	salt, err := bootstrapSalt(root, main)
	if err != nil || !bytes.Equal(salt, s.salt) {
		return nil, errBackups
	}
	snap.Encrypted = salt != nil
	return snap, nil
}

func (snap *serverSnapshot) writeTo(w http.ResponseWriter) error {
	root, err := openSnapshot(snap.path)
	if err != nil {
		return err
	}
	defer root.Close()
	w.Header().Set("X-Videron-Backup-ID", snap.ID)
	w.Header().Set("X-Videron-Backup-Format", snap.format)
	w.Header().Set("Content-Type", "application/octet-stream")
	if snap.format == "vdb" {
		f, err := regularFile(root, projectbackup.Archive)
		if err != nil {
			return err
		}
		defer f.Close()
		w.Header().Set("Content-Length", strconv.FormatInt(snap.Size, 10))
		_, err = io.CopyN(w, f, snap.Size)
		return err
	}
	tarball := tar.NewWriter(w)
	for _, name := range snap.files {
		f, err := openLogical(root, snap.packed, name)
		if err != nil {
			return err
		}
		info, err := f.Stat()
		if err == nil && (info.Size() < 1 || info.Size() > maxBytes) {
			err = errBackups
		}
		var data io.Reader = f
		if err == nil && name == windowName {
			// A maintenance copy may have caught a transaction mid-flight.
			// Export the exact bytes verified here, never a pending journal.
			var raw []byte
			if raw, err = projectbackup.ReadWindow(f, info.Size(), snap.lineage); err == nil {
				data = bytes.NewReader(raw)
			}
		}
		if err == nil {
			err = tarball.WriteHeader(&tar.Header{Format: tar.FormatUSTAR, Name: name, Mode: 0600, Typeflag: tar.TypeReg, Size: info.Size()})
		}
		if err == nil {
			_, err = io.CopyN(tarball, data, info.Size())
		}
		f.Close()
		if err != nil {
			return err
		}
	}
	return tarball.Close()
}

func (c *projectCatalog) captureProject(p *namedProject, dir string, manual bool, now time.Time) error {
	if !p.transfers.TryLock() {
		if manual {
			return errRollingChanged
		}
		return nil
	}
	defer p.transfers.Unlock()
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.stop.Err() != nil {
		return errProjectGone
	}
	s := p.data
	s.mu.Lock()
	defer s.mu.Unlock()
	return c.rollingCapture(dir, s, manual, now)
}

func (c *projectCatalog) runScheduled(now time.Time, stderr io.Writer, stop <-chan struct{}) {
	c.mu.RLock()
	ids := make([]string, 0, len(c.entries))
	for id := range c.entries {
		ids = append(ids, id)
	}
	c.mu.RUnlock()
	for _, id := range ids {
		select {
		case <-stop:
			return
		default:
		}
		p, err := c.acquire(id)
		if p != nil {
			if p.protect.TryLock() {
				err = c.captureProject(p, backupProjectDir(id), false, now)
				p.protect.Unlock()
			}
			p.active.Done()
		}
		if err != nil && !errors.Is(err, errProjectGone) {
			fmt.Fprintln(stderr, "Cannot create a scheduled backup. Check server storage. Will retry.")
		}
	}
}
func (c *projectCatalog) scheduleBackups(stderr io.Writer) func() {
	stop, done := make(chan struct{}), make(chan struct{})
	go func() {
		defer close(done)
		timer := time.NewTimer(2 * time.Minute)
		defer timer.Stop()
		for {
			select {
			case <-stop:
				return
			case now := <-timer.C:
				c.runScheduled(now, stderr, stop)
				timer.Reset(15 * time.Minute)
			}
		}
	}()
	return func() { close(stop); <-done }
}
