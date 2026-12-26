package syncserver

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net/http/httptest"
	"os"
	"strings"
	"testing"

	"videron/internal/projectbackup"
)

func packFixture(t *testing.T, large bool) (*os.Root, map[string][]byte) {
	t.Helper()
	root := testRoot(t)
	if err := root.Mkdir("space", 0700); err != nil {
		t.Fatal(err)
	}
	window, err := json.Marshal(historyWindow{Lineage: batchLineage, Version: windowID(700), Retired: map[string][]string{windowID(0): {}}})
	if err != nil {
		t.Fatal(err)
	}
	files := map[string][]byte{windowName: window, "main-" + batchLineage: []byte("original bootstrap")}
	objects := 2
	rev := []byte("revision")
	if large {
		objects = 384
		rev, _ = deltaExample(t, 1000)
	}
	for i := 1; i <= objects; i++ {
		body := strings.Repeat("shared body ", 24)
		if i > 2 {
			body += fmt.Sprint(i)
		}
		files["objects-"+windowID(i)+".json"] = []byte(fmt.Sprintf(`{"value":{"body":%q,"id":"note","x":%d,"y":0}}`, body, i))
	}
	for i := 1; i <= 64; i++ {
		files["revisions-"+windowID(i)+".json"] = []byte(fmt.Sprintf("%s%d", rev, i))
	}
	if large {
		base, data := deltaExample(t, 1000)
		for i, raw := range [][]byte{base, data} {
			rec, _ := recordTarget(deltaPath(raw))
			delete(files, "revisions-"+windowID(i+63)+".json")
			files[rec.name] = raw
		}
	}
	for name, raw := range files {
		if err := root.WriteFile("space/"+name, raw, 0600); err != nil {
			t.Fatal(err)
		}
	}
	return root, files
}

func checkPackTar(t *testing.T, s *store, files map[string][]byte) {
	t.Helper()
	item := rollingItem{ID: windowID(80), Kind: "maintenance", Path: s.root.Name()}
	snap, err := inspectSnapshot(item, backupScope{lineage: s.lineage})
	if err != nil || snap == nil {
		t.Fatal("missing maintenance snapshot", err)
	}
	w := httptest.NewRecorder()
	if err := snap.writeTo(w); err != nil {
		t.Fatal(err)
	}
	count := 0
	err = projectbackup.Visit(w.Body, s.lineage, func(name string, size int64, data io.Reader) error {
		actual, err := io.ReadAll(data)
		if err != nil || files[name] == nil || !bytes.Equal(actual, files[name]) {
			return errors.New("wrong packed TAR entry")
		}
		count++
		return nil
	})
	if err != nil || count != len(files) {
		t.Fatal(count, len(files), err)
	}
}

func TestPackColdRolloutAndExport(t *testing.T) {
	root, files := packFixture(t, true)
	s := openTestStore(t, root)
	if len(s.packed) != 448 || len(s.files) != 448 || s.revisionCount != 64 {
		t.Fatal("not all records were packed")
	}
	h := &service{store: s, token: "test"}
	idx := readWindowIndex(t, h, "index")
	p := readAuditPage(t, h, auditRequest("index?audit=1&limit=1024"))
	var original, physical int64
	for name, data := range files {
		original += int64(len(data))
		if !diskBlob.MatchString(name) {
			continue
		}
		path := logicalPath(s.lineage, name)
		if idx.Files[path] != packDigest(data) || p.Sizes[path] != int64(len(data)) {
			t.Fatal("logical index changed")
		}
		if _, err := s.root.Lstat(name); !errors.Is(err, fs.ErrNotExist) {
			t.Fatal("loose copy left behind")
		}
	}
	entries, err := fs.ReadDir(s.root.FS(), ".")
	if err != nil || len(entries) > 16 {
		t.Fatal("too many physical files", len(entries), err)
	}
	for _, entry := range entries {
		info, err := entry.Info()
		if err != nil {
			t.Fatal(err)
		}
		physical += info.Size()
	}
	t.Logf("cold rollout: %d files / %d bytes -> %d files / %d bytes", len(files), original, len(entries), physical)
	if p.DiskTotals == nil || p.DiskFiles != len(entries) || p.DiskBytes != physical || p.ContainerCount != len(catalogFor(s.lineage, s.packed).Shards) {
		t.Fatal("audit must distinguish physical files and logical record count")
	}
	if physical >= original {
		t.Fatal("fixture was not compressed")
	}
	if err := s.root.Close(); err != nil {
		t.Fatal(err)
	}
	h.store = openTestStore(t, root)
	s = h.store
	one, two := batchPath("objects", 1), batchPath("objects", 2)
	a, b := files["objects-"+windowID(1)+".json"], files["objects-"+windowID(2)+".json"]
	if rec := s.packed["objects-"+windowID(2)+".json"]; rec == nil || rec.shared == nil || rec.shared.length < 128 {
		t.Fatal("layout-only edit did not share body")
	}
	w := batchCall(t, h, batchRequest("GET", "file?path="+two, nil), 200)
	if !bytes.Equal(w.Body.Bytes(), b) || w.Header().Get("ETag") != fmt.Sprintf("%q", packDigest(b)) {
		t.Fatal("incorrect GET or etag")
	}
	w = batchCall(t, h, batchRequest("POST", "batch", batchPaths(two, one)), 200)
	if !bytes.Equal(w.Body.Bytes(), framed(string(b), string(a))) {
		t.Fatal("incorrect packed batch")
	}
	base, data := deltaExample(t, 1000)
	w = batchCall(t, h, batchRequest("GET", "delta?path="+deltaPath(data)+"&base="+deltaPath(base), nil), 200)
	actual, status := applyRevisionDelta(base, w.Body.Bytes())
	if status != 200 || !bytes.Equal(actual, data) {
		t.Fatal("incorrect delta")
	}
	// Mixed packed/loose snapshot, including a committed pack whose
	// redundant loose source has not yet been cleaned up after a crash.
	batchCall(t, h, windowReq("PUT", "batch", s.window.Version, framed(batchPath("objects", 500), "new")), 200)
	files["objects-"+windowID(500)+".json"] = []byte("new")
	if err := s.root.WriteFile("objects-"+windowID(1)+".json", a, 0600); err != nil {
		t.Fatal(err)
	}
	checkPackTar(t, s, files)
	dst := testRoot(t)
	if err := exportPackedProject(s.root, dst); err != nil {
		t.Fatal(err)
	}
	out, err := fs.ReadDir(dst.FS(), ".")
	if err != nil || len(out) != len(files) {
		t.Fatal(len(out), err)
	}
	for name, want := range files {
		got, err := dst.ReadFile(name)
		if err != nil || !bytes.Equal(got, want) {
			t.Fatal("offline export mismatch", err)
		}
	}
	if err := exportPackedProject(s.root, dst); !errors.Is(err, fs.ErrExist) {
		t.Fatal("overwrote a populated destination")
	}
	if _, err := s.root.Stat("objects-" + windowID(1) + ".json"); err != nil {
		t.Fatal("export modified source")
	}
	_ = openTestStore(t, root)
}

func nextPackWindow(t *testing.T, h *service) windowCut {
	t.Helper()
	batchCall(t, h, windowReq("PUT", "batch", h.store.window.Version, framed(batchPath("revisions", 65), "next")), 200)
	idx := readWindowIndex(t, h, "index")
	return windowCut{Lineage: batchLineage, Main: idx.Main, IndexCursor: idx.IndexCursor, Head: windowID(65), Retire: map[string][]string{windowID(1): {windowID(0)}}, Objects: []string{windowID(1)}}
}

func TestPackCutCrashRecoveryAndBodyRebase(t *testing.T) {
	// Journal, reservation, shard publication, catalog publication, cleanup,
	// retired pack removal, clean manifest, loose removal, clean window.
	for failAt := 0; failAt <= 9; failAt++ {
		t.Run(fmt.Sprint(failAt), func(t *testing.T) {
			root, files := packFixture(t, false)
			s := openTestStore(t, root)
			h := &service{store: s, token: "test"}
			cut := nextPackWindow(t, h)
			oldObject := s.packed["objects-"+windowID(1)+".json"].shard
			oldRevision := s.packed["revisions-"+windowID(1)+".json"].shard
			untouched := s.packed["revisions-"+windowID(64)+".json"].shard
			calls := 0
			s.durability.syncDir = func(root *os.Root, dir string) error {
				calls++
				if calls == failAt {
					return errors.New("simulated directory barrier failure")
				}
				return syncDirectory(root, dir)
			}
			want := 200
			if failAt != 0 {
				want = 500
			}
			batchCall(t, h, windowReq("POST", "window", s.window.Version, windowRaw(cut)), want)
			if failAt != 0 {
				batchCall(t, h, batchRequest("GET", "index", nil), 500)
			}
			for range 2 {
				h.store = openTestStore(t, root)
				s = h.store
				if s.revisionCount != 64 || len(s.files) != 65 || len(s.window.Retired) != 2 {
					t.Fatal("incomplete retirement")
				}
				if s.packed["revisions-"+windowID(64)+".json"].shard != untouched {
					t.Fatal("rewrote untouched shard")
				}
				for _, digest := range []string{oldObject, oldRevision} {
					if _, err := s.root.Lstat(packName(digest)); !errors.Is(err, fs.ErrNotExist) {
						t.Fatal("retained old physical shard")
					}
				}
				name := "objects-" + windowID(2) + ".json"
				if s.packed[name] == nil || s.packed[name].shared != nil {
					t.Fatal("dangling dependency after retirement")
				}
				w := batchCall(t, h, batchRequest("GET", "file?path="+batchPath("objects", 2), nil), 200)
				if !bytes.Equal(w.Body.Bytes(), files[name]) {
					t.Fatal("damaged body")
				}
				for _, kind := range []string{"objects", "revisions"} {
					if _, ok := s.files[batchPath(kind, 1)]; ok {
						t.Fatal("resurrected retired record")
					}
				}
			}
		})
	}
}

func TestPackRejectsDamage(t *testing.T) {
	for _, test := range []string{"missing", "catalog", "payload", "duplicate", "unlisted", "symlink"} {
		t.Run(test, func(t *testing.T) {
			root, _ := packFixture(t, false)
			s := openTestStore(t, root)
			key := "objects-" + windowID(2) + ".json"
			rec := s.packed[key]
			name := packName(rec.shard)
			var err error
			switch test {
			case "missing":
				err = s.root.Remove(name)
			case "catalog":
				err = s.root.WriteFile(packCatalogName, []byte("{}"), 0600)
			case "payload":
				raw, e := s.root.ReadFile(name)
				if e != nil {
					t.Fatal(e)
				}
				raw[rec.offset] ^= 1
				err = s.root.WriteFile(name, raw, 0600)
				batchCall(t, &service{store: s, token: "test"}, batchRequest("GET", "file?path="+batchPath("objects", 2), nil), 500)
			case "duplicate":
				err = s.root.WriteFile(key, []byte("different"), 0600)
			case "unlisted":
				err = s.root.WriteFile(packName(windowID(80)), []byte("unexpected"), 0600)
			case "symlink":
				if err = s.root.Symlink(name, key); err != nil {
					t.Skip("symlink unavailable")
				}
			}
			if err != nil {
				t.Fatal(err)
			}
			if next, err := openStore(root); err == nil {
				next.root.Close()
				t.Fatal("accepted corrupt storage")
			}
			if err := exportPackedProject(s.root, testRoot(t)); err == nil {
				t.Fatal("exported corrupt storage")
			}
		})
	}
}

func TestPackDecodeBounded(t *testing.T) {
	raw, err := encodeShard(batchLineage, []packInput{{"objects-" + windowID(1) + ".json", bytes.Repeat([]byte("x"), maxPackedRecord)}})
	if err != nil {
		t.Fatal(err)
	}
	for _, size := range []uint32{0, 3, maxPackedRecord + 1, ^uint32(0)} {
		bad := bytes.Clone(raw)
		binary.BigEndian.PutUint32(bad[len(packMagic)+64+65:], size)
		if _, err := decodeShard(bad, batchLineage, packDigest(bad)); err == nil {
			t.Fatal("invalid decoded size accepted")
		}
	}
	for _, bad := range [][]byte{raw[:40], raw[:len(raw)-1], append(bytes.Clone(raw), 0)} {
		if _, err := decodeShard(bad, batchLineage, packDigest(bad)); err == nil {
			t.Fatal("invalid frame accepted")
		}
	}
}

func TestPackColdMigrationCrashesLeaveRecoverableSources(t *testing.T) {
	for failAt := 1; failAt <= 5; failAt++ {
		t.Run(fmt.Sprint(failAt), func(t *testing.T) {
			root, files := packFixture(t, false)
			if err := root.Remove("space/" + windowName); err != nil {
				t.Fatal(err)
			}
			large := "objects-" + windowID(500) + ".json"
			if err := root.WriteFile("space/"+large, bytes.Repeat([]byte("X"), maxPackedRecord+1), 0600); err != nil {
				t.Fatal(err)
			}
			s := openTestStore(t, root)
			if _, err := s.root.Stat(packCatalogName); !errors.Is(err, fs.ErrNotExist) || len(s.packed) != 0 {
				t.Fatal("migrated project without window")
			}
			if err := s.root.WriteFile(windowName, files[windowName], 0600); err != nil {
				t.Fatal(err)
			}
			call := 0
			s.durability.syncDir = func(root *os.Root, dir string) error {
				call++
				if call == failAt {
					return errors.New("interrupted migration")
				}
				return syncDirectory(root, dir)
			}
			if err := s.loadWindow(nil); err == nil {
				t.Fatal("missing barrier")
			}
			if failAt == 4 {
				// Stop halfway through unlinking now-redundant sources.
				if err := s.root.Remove("objects-" + windowID(1) + ".json"); err != nil {
					t.Fatal(err)
				}
			}
			s = openTestStore(t, root)
			if len(s.packed) != 66 || len(s.files) != 67 || s.packed[large] != nil {
				t.Fatal("incorrect mixed inventory")
			}
			if st, err := s.root.Lstat(large); err != nil || st.Size() != maxPackedRecord+1 {
				t.Fatal("oversized record removed")
			}
			for name, want := range files {
				if !diskBlob.MatchString(name) {
					continue
				}
				got, err := s.recordHash(name)
				if err != nil || got != packDigest(want) {
					t.Fatal("damaged source after recovery", err)
				}
				if _, err := s.root.Stat(name); !errors.Is(err, fs.ErrNotExist) {
					t.Fatal("unreclaimed loose duplicate")
				}
			}
		})
	}
}
