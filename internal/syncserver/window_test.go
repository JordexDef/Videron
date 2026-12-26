package syncserver

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"slices"
	"testing"
)

func windowID(i int) string { return fmt.Sprintf("%064x", i) }

func windowReq(method, path, version string, raw []byte) *http.Request {
	r := batchRequest(method, path, raw)
	r.Header.Set("X-Videron-Window", "1")
	if version != "" {
		r.Header.Set("X-Videron-Window-Version", version)
	}
	return r
}

type windowIndex struct {
	IndexCursor, Cursor, Window, Base, Main string
	Files                                   map[string]string
	Removed                                 []string
	PageTotal                               int
}

func readWindowIndex(t *testing.T, h *service, path string) windowIndex {
	t.Helper()
	w := batchCall(t, h, windowReq("GET", path, "", nil), 200)
	var v windowIndex
	if err := json.Unmarshal(w.Body.Bytes(), &v); err != nil || w.Header().Get("X-Videron-Window") != "1" {
		t.Fatal("index window capability", err)
	}
	return v
}

func setupWindow(t *testing.T, h *service, base string) (windowCut, windowIndex) {
	t.Helper()
	batchCall(t, h, batchRequest("PUT", base+"main", []byte("original bootstrap")), 204)
	parts := []string{batchPath("objects", 1), "obsolete", batchPath("objects", 2), "live"}
	for i := 1; i <= 65; i++ {
		parts = append(parts, batchPath("revisions", i), fmt.Sprint(i))
	}
	if s := h.store; s != nil {
		// Seed a cold index without individually fsyncing 67 fixture files.
		s.unhashed = make(map[string]string)
		for i := 0; i < len(parts); i += 2 {
			rec, ok := recordTarget(parts[i])
			if !ok {
				t.Fatal(parts[i])
			}
			if err := s.root.WriteFile(rec.name, []byte(parts[i+1]), 0600); err != nil {
				t.Fatal(err)
			}
			s.addIndexFile(rec.path, "")
			s.unhashed[rec.path] = rec.name
		}
	} else {
		batchCall(t, h, batchRequest("PUT", base+"batch", framed(parts...)), 200)
	}
	idx := readWindowIndex(t, h, base+"index")
	cut := windowCut{Lineage: batchLineage, Main: idx.Main, IndexCursor: idx.IndexCursor, Head: windowID(65), Retire: map[string][]string{windowID(1): {}}, Objects: []string{windowID(1)}}
	return cut, idx
}

func windowRaw(c windowCut) []byte { raw, _ := json.Marshal(c); return raw }

func TestWindowRetirementAndDelta(t *testing.T) {
	root := testRoot(t)
	h := &service{store: openTestStore(t, root), token: "test"}
	cut, before := setupWindow(t, h, "")
	w := batchCall(t, h, windowReq("POST", "window", "", windowRaw(cut)), 200)
	var first windowReceipt
	if err := json.Unmarshal(w.Body.Bytes(), &first); err != nil || first.Cursor == before.Cursor || !hexID.MatchString(first.Version) {
		t.Fatal(first, err)
	}
	after := readWindowIndex(t, h, "index")
	if after.IndexCursor != first.IndexCursor || after.Cursor != first.Cursor || after.Window != first.Version || len(after.Files) != 65 || before.Main != after.Main || after.Files[batchPath("objects", 2)] == "" {
		t.Fatal("window not reflected in index")
	}
	batchCall(t, h, windowReq("POST", "window", first.Version, windowRaw(cut)), 409)
	for _, kind := range []string{"objects", "revisions"} {
		if _, err := h.store.root.Stat(kind + "-" + windowID(1) + ".json"); !os.IsNotExist(err) {
			t.Fatal("retained old record", kind, err)
		}
	}
	batchCall(t, h, windowReq("GET", "index?limit=1&snapshot="+before.IndexCursor+"&offset=1", "", nil), 409)
	retired := batchPath("revisions", 1)
	batchCall(t, h, windowReq("PUT", "file?path="+retired, first.Version, []byte("old")), 409)
	batchCall(t, h, windowReq("PUT", "batch", first.Version, framed(retired, "old")), 409)
	batchCall(t, h, windowReq("PUT", "main", first.Version, []byte("rebind")), 409)
	batchCall(t, h, batchRequest("PUT", "batch", framed(batchPath("objects", 3), "legacy")), 409)
	newPath := batchPath("revisions", 66)
	batchCall(t, h, windowReq("PUT", "batch", windowID(999), framed(newPath, "stale")), 409)
	batchCall(t, h, windowReq("PUT", "batch", first.Version, framed(newPath, "new")), 200)
	cut.IndexCursor = readWindowIndex(t, h, "index?view=summary").IndexCursor
	cut.Head, cut.Objects, cut.Retire = windowID(66), []string{}, map[string][]string{windowID(2): {windowID(1)}}
	batchCall(t, h, windowReq("POST", "window", first.Version, windowRaw(cut)), 200)
	delta := readWindowIndex(t, h, "index?limit=1&since="+before.IndexCursor)
	if delta.Base != before.IndexCursor || delta.Window == first.Version || delta.PageTotal != 0 || len(delta.Files) != 1 || delta.Files[newPath] == "" || !slices.Equal(delta.Removed, []string{batchPath("objects", 1), retired, batchPath("revisions", 2)}) {
		t.Fatalf("bad delta %+v", delta)
	}
	w = batchCall(t, h, windowReq("GET", "window?since="+first.Version, "", nil), 200)
	var res windowResult
	if err := json.Unmarshal(w.Body.Bytes(), &res); err != nil || res.Base != first.Version || res.Version != delta.Window || len(res.Retired) != 1 || !slices.Equal(res.Retired[windowID(2)], []string{windowID(1)}) {
		t.Fatal(res, err)
	}
	batchCall(t, h, windowReq("PUT", "batch", first.Version, framed(batchPath("revisions", 67), "stale")), 409)
	w = batchCall(t, h, batchRequest("GET", "index?since="+before.IndexCursor, nil), 200)
	var legacy windowIndex
	if err := json.Unmarshal(w.Body.Bytes(), &legacy); err != nil || legacy.Base != "" || len(legacy.Files) != 65 {
		t.Fatal("legacy delta", err)
	}
	h.store = openTestStore(t, root)
	idx := readWindowIndex(t, h, "index?since="+delta.IndexCursor)
	if idx.Base != "" || idx.Window != delta.Window || len(idx.Files) != 65 {
		t.Fatal("restart lost window")
	}
	w = batchCall(t, h, windowReq("GET", "window?since="+first.Version, "", nil), 200)
	var full windowResult
	if err := json.Unmarshal(w.Body.Bytes(), &full); err != nil || full.Base != "" || full.Version != delta.Window || len(full.Retired) != 2 {
		t.Fatal(full, err)
	}
	batchCall(t, h, windowReq("PUT", "batch", idx.Window, framed(retired, "old")), 409)
}

func TestWindowCASAndValidation(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	cut, before := setupWindow(t, h, "")
	post := func(raw []byte, want int) { t.Helper(); batchCall(t, h, windowReq("POST", "window", "", raw), want) }
	h.store.standaloneMu.RLock()
	post(windowRaw(cut), 409)
	h.store.standaloneMu.RUnlock()
	batchCall(t, h, batchRequest("POST", "window", windowRaw(cut)), 409)
	for _, change := range []func(*windowCut){
		func(c *windowCut) { c.Head = windowID(1) },
		func(c *windowCut) { c.Head = windowID(500) },
		func(c *windowCut) { c.Objects = []string{windowID(1), windowID(1)} },
		func(c *windowCut) { c.Objects = []string{windowID(1), windowID(2)} },
		func(c *windowCut) { c.Objects = []string{"../main-" + batchLineage} },
		func(c *windowCut) { c.Objects = []string{windowID(3)} },
		func(c *windowCut) { c.Retire = map[string][]string{windowID(1): {}, windowID(2): {windowID(1)}} },
		func(c *windowCut) { c.Retire = map[string][]string{windowID(1): {windowID(2)}} },
		func(c *windowCut) { c.Retire = map[string][]string{windowID(1): {windowID(1)}} },
		func(c *windowCut) { c.Retire = map[string][]string{windowID(1): nil} },
	} {
		c := cut
		change(&c)
		post(windowRaw(c), 400)
	}
	raw := windowRaw(cut)
	post(bytes.Replace(raw, []byte(`"retire":{`), []byte(`"retire":{"`+windowID(1)+`":[],`), 1), 400)
	post(append([]byte(`{"head":"wrong",`), raw[1:]...), 400)
	bad := cut
	bad.Main = windowID(5)
	post(windowRaw(bad), 409)
	if after := readWindowIndex(t, h, "index"); after.IndexCursor != before.IndexCursor || after.Window != "" || len(after.Files) != 67 {
		t.Fatal("invalid operation modified files")
	}
	// An object publication does not advance the event cursor, but invalidates CAS.
	batchCall(t, h, batchRequest("PUT", "batch", framed(batchPath("objects", 3), "pending")), 200)
	post(raw, 409)
}

func TestWindowJournalRecovery(t *testing.T) {
	for _, failAt := range []int{1, 2, 3} {
		t.Run(fmt.Sprint(failAt), func(t *testing.T) {
			root := testRoot(t)
			h := &service{store: openTestStore(t, root), token: "test"}
			cut, _ := setupWindow(t, h, "")
			barriers := 0
			h.store.durability.syncDir = func(root *os.Root, dir string) error {
				barriers++
				if barriers == failAt {
					return errors.New("simulated failed fsync")
				}
				return syncDirectory(root, dir)
			}
			batchCall(t, h, windowReq("POST", "window", "", windowRaw(cut)), 500)
			batchCall(t, h, batchRequest("GET", "index", nil), 500)
			if failAt == 1 {
				// Simulate process death after the first unlink.
				if err := h.store.root.Remove("objects-" + windowID(1) + ".json"); err != nil {
					t.Fatal(err)
				}
			}
			for range 2 {
				h.store = openTestStore(t, root)
				idx := readWindowIndex(t, h, "index")
				if len(idx.Files) != 65 || !hexID.MatchString(idx.Window) || idx.Main != cut.Main || idx.Files[batchPath("revisions", 1)] != "" {
					t.Fatal("incomplete replay")
				}
				raw, err := h.store.root.ReadFile(windowName)
				if err != nil || bytes.Contains(raw, []byte("pending")) {
					t.Fatal("unclean metadata", err)
				}
			}
		})
	}
}

func TestWindowRejectsChangedJournalTarget(t *testing.T) {
	root := testRoot(t)
	h := &service{store: openTestStore(t, root), token: "test"}
	cut, _ := setupWindow(t, h, "")
	pending, err := h.store.planWindow(cut)
	if err != nil {
		t.Fatal(err)
	}
	if err = h.store.persistWindow(pending); err != nil {
		t.Fatal(err)
	}
	if err = h.store.root.WriteFile("objects-"+windowID(1)+".json", []byte("changed"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err = openStore(root); !errors.Is(err, errInvalidWindow) {
		t.Fatal("accepted changed payload", err)
	}
	if _, err = h.store.root.Stat("revisions-" + windowID(1) + ".json"); err != nil {
		t.Fatal("partial validation removed files")
	}
}

func TestWindowAuthorizationAndScope(t *testing.T) {
	c, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer c.close()
	project := windowID(7)
	if status, err := c.create(projectInfo{project, "Named"}); status != 201 || err != nil {
		t.Fatal(status, err)
	}
	h := &service{projects: c, token: "test"}
	prefix := "projects/" + project + "/"
	cut, _ := setupWindow(t, h, prefix)
	id, err := newIdentity()
	if err != nil {
		t.Fatal(err)
	}
	d, err := openDeviceRegistry(testRoot(t), id)
	if err != nil {
		t.Fatal(err)
	}
	h.devices = d
	r := windowReq("POST", prefix+"window", "", windowRaw(cut))
	batchCall(t, h, r, 401)
	r.Header.Set("Authorization", "Bearer "+id.Token)
	batchCall(t, h, r, 403)
	register := func() *http.Request {
		device, err := d.register("Test", "")
		if err != nil {
			t.Fatal(err)
		}
		req := windowReq("POST", prefix+"window", "", windowRaw(cut))
		req.Header.Set("Authorization", "Bearer "+device.Token)
		return req
	}
	r = register()
	r.Header.Set("X-Videron-Project", windowID(8))
	batchCall(t, h, r, 400)
	r = register()
	r.Body = io.NopCloser(duringDeviceUpload(func(buf []byte) (int, error) {
		d.mu.Lock()
		clear(d.grants)
		d.mu.Unlock()
		return copy(buf, windowRaw(cut)), io.EOF
	}))
	batchCall(t, h, r, 401)
	batchCall(t, h, register(), 200)
}

func TestWindowDeltaTracksPriorPrefix(t *testing.T) {
	s := &store{files: map[string]string{}, indexEpoch: "old", changed: make(chan struct{})}
	for _, item := range []string{"a", "b", "c", "d", "e"} {
		s.addIndexFile(item, "hash")
	}
	s.advanceWindow(historyWindow{Version: "first"}, map[string]string{"a": "", "d": ""}, map[string][]string{"old": {}})
	// The peer only knew [a,b]. "d" was created and retired while it was
	// offline, so it only needs to remove "a" and append [c,e].
	n, removed, ok := s.windowIndexDelta("old.2", "2")
	if !ok || n != 1 || !slices.Equal(removed, []string{"a"}) || !slices.Equal(s.paths[n:], []string{"c", "e"}) {
		t.Fatal(n, removed, s.paths, ok)
	}
	if _, _, ok := s.windowIndexDelta("old.2", "1"); ok {
		t.Fatal("delta requires pagination")
	}
	s.addIndexFile("a", "hash")
	if _, _, ok := s.windowIndexDelta("old.2", ""); ok {
		t.Fatal("ambiguous path resurrection")
	}
	for i := range maxWindowDeltas + 2 {
		s.advanceWindow(historyWindow{Version: windowID(i)}, map[string]string{}, map[string][]string{})
	}
	if len(s.windowDeltas) != maxWindowDeltas || s.windowSince("first").Base != "" {
		t.Fatal("stale epoch retained")
	}
}

func TestWindowRefusesDamagedHead(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	cut, before := setupWindow(t, h, "")
	if err := h.store.root.WriteFile("revisions-"+cut.Head+".json", []byte("damaged"), 0600); err != nil {
		t.Fatal(err)
	}
	batchCall(t, h, windowReq("POST", "window", "", windowRaw(cut)), 400)
	if idx := readWindowIndex(t, h, "index"); idx.IndexCursor != before.IndexCursor || idx.Window != "" {
		t.Fatal("unreadable head triggered retirement")
	}
}
