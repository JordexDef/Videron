package syncserver

import (
	"bytes"
	"encoding/json"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"videron/internal/projectbackup"
)

func rotationFixture(t *testing.T, cat *projectCatalog, dir string) *store {
	t.Helper()
	root := cat.data
	if dir != "space" {
		root = cat.root
	}
	if err := root.Mkdir(dir, 0700); err != nil {
		t.Fatal(err)
	}
	files := map[string]string{
		"main-" + strings.Repeat("a", 64):                "old bootstrap",
		"revisions-" + strings.Repeat("b", 64) + ".json": "initial revision",
		"objects-" + strings.Repeat("c", 64) + ".json":   "initial object",
		"outside-the-project":                            "not backed up",
	}
	if dir != "space" {
		files["name"] = "My project"
	}
	for name, value := range files {
		if err := root.WriteFile(dir+"/"+name, []byte(value), 0600); err != nil {
			t.Fatal(err)
		}
	}
	s, err := openStoreDirectory(root, dir)
	if err != nil {
		t.Fatal(err)
	}
	s.projectName = files["name"]
	t.Cleanup(func() { s.root.Close() })
	return s
}

func TestRollingRejectsLiveAliases(t *testing.T) {
	cat, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer cat.close()
	const dir = "space"
	s := rotationFixture(t, cat, dir)
	other := strings.Repeat("d", 64)
	rotationFixture(t, cat, other)
	if err = captureRolling(t, cat, other, s, true, time.Now()); !errors.Is(err, errRollingStorage) {
		t.Fatal("captured a different project's records", err)
	}
	if err = captureRolling(t, cat, dir, s, true, time.Now()); err != nil {
		t.Fatal(err)
	}
	_, items, err := cat.rollingList(dir)
	if err != nil || len(items) != 1 {
		t.Fatal(err)
	}
	item := items[0]
	wire, err := json.Marshal(item)
	if err != nil || bytes.Contains(wire, []byte("rolling")) || bytes.Contains(wire, []byte("Path")) {
		t.Fatal("server path exposed in snapshot metadata")
	}
	r, err := cat.openRotation(dir, false)
	if err != nil {
		t.Fatal(err)
	}
	defer r.root.Close()
	// Simulate a bind mount's identical file ID without privileged OS operations.
	r.live, err = os.Stat(item.Path)
	if err != nil {
		t.Fatal(err)
	}
	if err = r.load(); !errors.Is(err, errRollingStorage) {
		t.Fatal("listed live snapshot", err)
	}
	if err = r.removeSnapshot(item.ID); !errors.Is(err, errRollingStorage) {
		t.Fatal("deleted live snapshot", err)
	}
	if raw, err := os.ReadFile(filepath.Join(item.Path, "main-"+s.lineage)); err != nil || string(raw) != "old bootstrap" {
		t.Fatal("damaged protected directory")
	}
	// Where supported, swap the directory for a real link and exercise both
	// endpoints. Keep the original in the test fixture, outside the index.
	if err = os.Rename(item.Path, filepath.Join(cat.data.Name(), "original")); err != nil {
		t.Fatal(err)
	}
	if err = os.Symlink(s.root.Name(), item.Path); err == nil {
		if _, _, err = cat.rollingList(dir); !errors.Is(err, errRollingStorage) {
			t.Fatal("followed a directory symlink", err)
		}
		if err = cat.purgeRolling(dir); !errors.Is(err, errRollingStorage) {
			t.Fatal("followed a directory symlink during cleanup", err)
		}
	}
	if raw, err := s.root.ReadFile("main-" + s.lineage); err != nil || string(raw) != "old bootstrap" {
		t.Fatal("damaged live project", err)
	}
}

func captureRolling(t *testing.T, cat *projectCatalog, dir string, s *store, manual bool, when time.Time) error {
	t.Helper()
	s.mu.Lock()
	defer s.mu.Unlock()
	return cat.rollingCapture(dir, s, manual, when)
}

func TestRollingScheduleAndRetention(t *testing.T) {
	for _, dir := range []string{"space", strings.Repeat("d", 64)} {
		t.Run(dir, func(t *testing.T) {
			cat, err := openProjectCatalog(testRoot(t))
			if err != nil {
				t.Fatal(err)
			}
			defer cat.close()
			s := rotationFixture(t, cat, dir)
			list := func(limit, count int) []rollingItem {
				t.Helper()
				got, items, err := cat.rollingList(dir)
				if err != nil || len(items) != count || got != limit {
					t.Fatalf("limit %d, entries %v, err %v", got, items, err)
				}
				return items
			}
			now := time.Unix(1_800_000_000, 125_000_000)
			capture := func(manual bool, delta time.Duration) {
				t.Helper()
				if err := captureRolling(t, cat, dir, s, manual, now.Add(delta)); err != nil {
					t.Fatal(err)
				}
			}
			list(3, 0)
			if _, err := cat.data.Lstat("rolling"); !errors.Is(err, fs.ErrNotExist) {
				t.Fatal("listing created storage")
			}
			capture(false, 0)
			first := list(3, 1)[0]
			if first.Kind != "auto" || first.Created != now.UnixMilli() || !hexID.MatchString(first.ID) || !filepath.IsAbs(first.Path) {
				t.Fatal(first)
			}
			for _, name := range []string{"main-" + s.lineage, "revisions-" + strings.Repeat("b", 64) + ".json", "objects-" + strings.Repeat("c", 64) + ".json", "name", "outside-the-project"} {
				raw, err := os.ReadFile(filepath.Join(first.Path, name))
				if name == "outside-the-project" || name == "name" && dir == "space" {
					if !errors.Is(err, fs.ErrNotExist) {
						t.Fatal("copied unrelated data", name)
					}
					continue
				}
				source, e := s.root.ReadFile(name)
				if err != nil || e != nil || !bytes.Equal(source, raw) {
					t.Fatal("not a byte-for-byte snapshot", name, e, err)
				}
			}
			capture(false, 24*time.Hour)
			list(3, 1)
			if err = s.root.WriteFile("main-"+s.lineage, []byte("second generation"), 0600); err != nil {
				t.Fatal(err)
			}
			if s.main, err = fileHash(s.root, "main-"+s.lineage); err != nil {
				t.Fatal(err)
			}
			capture(false, 23*time.Hour)
			list(3, 1)
			capture(false, 24*time.Hour)
			second := list(3, 2)[0]
			if second.Kind != "auto" || second.ID == first.ID {
				t.Fatal(second)
			}
			if original, err := os.ReadFile(filepath.Join(first.Path, "main-"+s.lineage)); err != nil || string(original) != "old bootstrap" {
				t.Fatal("backup changed with live data")
			}
			capture(true, 25*time.Hour)
			third := list(3, 3)[0]
			if third.Kind != "manual" {
				t.Fatal("manual copy missing")
			}
			// Incremental history changes are captured even when the bootstrap is unchanged.
			next := "revisions-" + strings.Repeat("e", 64) + ".json"
			if err = s.root.WriteFile(next, []byte("new history"), 0600); err != nil {
				t.Fatal(err)
			}
			hash, err := fileHash(s.root, next)
			if err != nil {
				t.Fatal(err)
			}
			s.addIndexFile(".videron-sync/"+s.lineage+"/revisions/"+strings.TrimPrefix(next, "revisions-"), hash)
			capture(false, 48*time.Hour)
			if list(3, 3)[0] != third {
				t.Fatal("manual backup did not reset the clock")
			}
			capture(false, 49*time.Hour)
			fourth := list(3, 3)[0]
			if fourth.Kind != "auto" || fourth.ID == third.ID {
				t.Fatal(fourth)
			}
			if _, err = os.Lstat(first.Path); !errors.Is(err, fs.ErrNotExist) {
				t.Fatal("oldest still on disk")
			}
			for _, limit := range []int{-1, 0, 31} {
				if err = cat.rollingLimit(dir, limit, 3); !errors.Is(err, errRollingLimit) {
					t.Fatal(limit, err)
				}
			}
			if err = cat.rollingLimit(dir, 1, 7); !errors.Is(err, errRollingChanged) {
				t.Fatal("stale retention change", err)
			}
			list(3, 3)
			if err = cat.rollingLimit(dir, 1, 3); err != nil {
				t.Fatal(err)
			}
			if list(1, 1)[0] != fourth {
				t.Fatal("newest was pruned")
			}
			if err = cat.rollingLimit(dir, 30, 1); err != nil {
				t.Fatal(err)
			}
			list(30, 1)
			for _, old := range []rollingItem{second, third} {
				if _, err = os.Lstat(old.Path); !errors.Is(err, fs.ErrNotExist) {
					t.Fatal("old directory survived", old.Path)
				}
			}
			// Retention and creation time survive reopening with a fresh catalog.
			cat2 := &projectCatalog{data: cat.data}
			if limit, items, err := cat2.rollingList(dir); limit != 30 || err != nil || len(items) != 1 || items[0] != fourth {
				t.Fatal(limit, items, err)
			}
		})
	}
}

func TestRollingFailureAndRestart(t *testing.T) {
	cat, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer cat.close()
	s := rotationFixture(t, cat, "space")
	if err = cat.rollingLimit("space", 1, 3); err != nil {
		t.Fatal(err)
	}
	if err = captureRolling(t, cat, "space", s, true, time.Now()); err != nil {
		t.Fatal(err)
	}
	_, items, err := cat.rollingList("space")
	if err != nil || len(items) != 1 {
		t.Fatal(err)
	}
	keep := items[0]
	if err = s.root.WriteFile("main-"+s.lineage, []byte("changed on disk"), 0600); err != nil {
		t.Fatal(err)
	}
	if err = captureRolling(t, cat, "space", s, true, time.Now()); !errors.Is(err, errRollingStorage) {
		t.Fatal("hash mismatch silently accepted", err)
	}
	_, items, err = cat.rollingList("space")
	if err != nil || len(items) != 1 || items[0] != keep {
		t.Fatal("failed verification displaced existing snapshot", items, err)
	}
	r, err := cat.openRotation("space", false)
	if err != nil {
		t.Fatal(err)
	}
	id := strings.Repeat("6", 64)
	r.Remove = []string{id}
	if err = r.persist(); err != nil {
		t.Fatal(err)
	}
	if err = r.root.Mkdir(id, 0700); err != nil {
		t.Fatal(err)
	}
	if err = r.root.WriteFile(id+"/main-"+s.lineage, []byte("unpublished plaintext"), 0600); err != nil {
		t.Fatal(err)
	}
	r.root.Close()
	// Snapshot directory was created, but the live catalog never switched.
	_, items, err = cat.rollingList("space")
	if err != nil || len(items) != 1 || items[0] != keep {
		t.Fatal("restart lost previous snapshot", items, err)
	}
	if _, err = cat.data.Lstat("rolling/space/" + id); !errors.Is(err, fs.ErrNotExist) {
		t.Fatal("plaintext staging remains")
	}
	// Publication succeeded and the process exited before retiring the old directory.
	r, err = cat.openRotation("space", false)
	if err != nil {
		t.Fatal(err)
	}
	if err = r.root.Mkdir(id, 0700); err != nil {
		t.Fatal(err)
	}
	if err = r.root.WriteFile(id+"/main-"+s.lineage, []byte("complete"), 0600); err != nil {
		t.Fatal(err)
	}
	r.Items[0].ID = id
	r.Remove = []string{keep.ID}
	if err = r.persist(); err != nil {
		t.Fatal(err)
	}
	r.root.Close()
	_, items, err = cat.rollingList("space")
	if err != nil || len(items) != 1 || items[0].ID != id {
		t.Fatal("new snapshot not restored", items, err)
	}
	if _, err = os.Lstat(keep.Path); !errors.Is(err, fs.ErrNotExist) {
		t.Fatal("failed to resume retirement")
	}
	if _, err = os.Stat(items[0].Path); err != nil {
		t.Fatal(err)
	}
}

func TestRollingIsolationAndPurge(t *testing.T) {
	cat, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer cat.close()
	other := strings.Repeat("f", 64)
	for _, dir := range []string{"space", other} {
		s := rotationFixture(t, cat, dir)
		if err = captureRolling(t, cat, dir, s, true, time.Now()); err != nil {
			t.Fatal(err)
		}
	}
	for _, key := range []string{"", "..", "projects", "/space", "space/../../secret"} {
		if _, _, err = cat.rollingList(key); err == nil {
			t.Fatal("unsafe key", key)
		}
		if err = cat.purgeRolling(key); err == nil {
			t.Fatal("unsafe purge", key)
		}
	}
	// Foreign directories are never silently removed even if their names resemble snapshot IDs.
	unknown := "rolling/space/" + strings.Repeat("4", 64)
	if err = cat.data.Mkdir(unknown, 0700); err != nil {
		t.Fatal(err)
	}
	if err = cat.data.WriteFile(unknown+"/note", []byte("keep"), 0600); err != nil {
		t.Fatal(err)
	}
	if err = cat.purgeRolling("space"); err == nil {
		t.Fatal("removed unrelated snapshot")
	}
	if raw, err := cat.data.ReadFile(unknown + "/note"); err != nil || string(raw) != "keep" {
		t.Fatal("unexpected file loss")
	}
	if err = cat.data.Remove(unknown + "/note"); err != nil {
		t.Fatal(err)
	}
	if err = cat.data.Remove(unknown); err != nil {
		t.Fatal(err)
	}
	// An archive converted by the workspace protection transaction is still rotation-owned.
	_, items, err := cat.rollingList("space")
	if err != nil || len(items) != 1 {
		t.Fatal(err)
	}
	snap := items[0]
	files, err := os.ReadDir(snap.Path)
	if err != nil {
		t.Fatal(err)
	}
	for _, f := range files {
		if err = os.Remove(filepath.Join(snap.Path, f.Name())); err != nil {
			t.Fatal(err)
		}
	}
	if err = os.WriteFile(filepath.Join(snap.Path, projectbackup.Archive), []byte("mock ciphertext"), 0600); err != nil {
		t.Fatal(err)
	}
	if err = cat.purgeRolling("space"); err != nil {
		t.Fatal(err)
	}
	if err = cat.purgeRolling("space"); err != nil {
		t.Fatal(err)
	}
	if _, err = os.Lstat(snap.Path); !errors.Is(err, fs.ErrNotExist) {
		t.Fatal("snapshot still exists")
	}
	if _, items, err := cat.rollingList(other); err != nil || len(items) != 1 {
		t.Fatal("unrelated project was affected", err)
	}
}

func TestRollingNestedInventoryIsReadOnly(t *testing.T) {
	cat, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer cat.close()
	const dir = "space"
	base := t.TempDir()
	if copies, err := nestedRollingSnapshots(base, dir); err != nil || len(copies) != 0 {
		t.Fatal(copies, err)
	}
	s := rotationFixture(t, cat, dir)
	if err = captureRolling(t, cat, dir, s, true, time.Now()); err != nil {
		t.Fatal(err)
	}
	r, err := cat.openRotation(dir, false)
	if err != nil {
		t.Fatal(err)
	}
	defer r.root.Close()
	item := r.Items[0]
	// Copy only the rolling tree. There is deliberately no "space" directory.
	mirror := filepath.Join(base, "rolling", dir)
	if err = os.CopyFS(mirror, r.root.FS()); err != nil {
		t.Fatal(err)
	}
	copies, err := nestedRollingSnapshots(base, dir)
	if err != nil || len(copies) != 1 || copies[item.ID] != filepath.Join(mirror, item.ID) {
		t.Fatal(copies, err)
	}
	if copies, err = nestedRollingSnapshots(base, strings.Repeat("c", 64)); err != nil || len(copies) != 0 {
		t.Fatal("returned snapshots from another project", copies, err)
	}
	if copies, err = nestedRollingSnapshots(base, "../space"); err == nil || len(copies) != 0 {
		t.Fatal("accepted invalid directory")
	}
	unknown := filepath.Join(mirror, ".upload-"+strings.Repeat("d", 32))
	if err = os.WriteFile(unknown, []byte("unpublished"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err = nestedRollingSnapshots(base, dir); !errors.Is(err, errRollingStorage) {
		t.Fatal("accepted incomplete inventory", err)
	}
	if raw, err := os.ReadFile(unknown); err != nil || string(raw) != "unpublished" {
		t.Fatal("recovered someone else's upload", err)
	}
	if err = os.Remove(unknown); err != nil {
		t.Fatal(err)
	}
	r.Items = nil
	r.Last = ""
	r.Remove = []string{item.ID}
	if err = r.persist(); err != nil {
		t.Fatal(err)
	}
	pending, err := r.root.ReadFile(rotationIndex)
	if err != nil {
		t.Fatal(err)
	}
	if err = os.WriteFile(filepath.Join(mirror, rotationIndex), pending, 0600); err != nil {
		t.Fatal(err)
	}
	if _, err = nestedRollingSnapshots(base, dir); !errors.Is(err, errRollingStorage) {
		t.Fatal("accepted pending plaintext in a maintenance copy", err)
	}
	if raw, err := os.ReadFile(filepath.Join(mirror, item.ID, "main-"+s.lineage)); err != nil || string(raw) != "old bootstrap" {
		t.Fatal("pruned someone else's backup", err)
	}
	if raw, err := os.ReadFile(filepath.Join(mirror, rotationIndex)); err != nil || !bytes.Equal(raw, pending) {
		t.Fatal("rewrote a maintenance index", err)
	}
}
