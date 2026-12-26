package syncserver

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"sync"
	"testing"

	"videron/internal/vault"
)

var batchLineage = strings.Repeat("c", 64)

func batchPath(kind string, i int) string {
	return fmt.Sprintf(".videron-sync/%s/%s/%064x.json", batchLineage, kind, i)
}

func framed(parts ...string) []byte {
	var data []byte
	for _, part := range parts {
		data = binary.BigEndian.AppendUint32(data, uint32(len(part)))
		data = append(data, part...)
	}
	return data
}

func batchPaths(paths ...string) []byte {
	raw, _ := json.Marshal(map[string][]string{"paths": paths})
	return raw
}

func batchRequest(method, path string, body []byte) *http.Request {
	r := httptest.NewRequest(method, "https://host/v1/"+path, bytes.NewReader(body))
	r.Header.Set("Authorization", "Bearer test")
	r.Header.Set("X-Videron-Lineage", batchLineage)
	if method == "PUT" {
		r.Header.Set("If-None-Match", "*")
	}
	return r
}

func batchCall(t *testing.T, h *service, r *http.Request, want int) *httptest.ResponseRecorder {
	t.Helper()
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	if w.Code != want {
		t.Fatalf("%s %s: got %d, want %d", r.Method, r.URL.Path, w.Code, want)
	}
	if want == 200 && (strings.HasSuffix(r.URL.Path, "/index") || strings.HasSuffix(r.URL.Path, "/batch")) &&
		w.Header().Get("X-Videron-Batch") != "1" {
		t.Fatal("missing batch capability")
	}
	return w
}

func TestBatchRoundTripAndRestart(t *testing.T) {
	root := testRoot(t)
	h := &service{store: openTestStore(t, root), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	batchCall(t, h, batchRequest("GET", "index?limit=1", nil), 200)
	cursor := h.store.cursor
	a, b := batchPath("objects", 1), batchPath("objects", 2)
	rev := batchPath("revisions", 3)
	check := func(method string, body, want []byte) {
		t.Helper()
		w := batchCall(t, h, batchRequest(method, "batch", body), 200)
		if !bytes.Equal(w.Body.Bytes(), want) || w.Header().Get("Content-Type") != "application/octet-stream" {
			t.Fatal("incorrect batch response")
		}
	}
	check("PUT", framed(a, "A", b, "B\x00!"), []byte{1, 1})
	if h.store.cursor != cursor {
		t.Fatal("staging objects notified peers")
	}
	check("PUT", framed(b, "replacement", rev, "version"), []byte{0, 1})
	if h.store.cursor == cursor {
		t.Fatal("revision did not notify peers")
	}
	cursor = h.store.cursor
	check("PUT", framed(rev, "replacement"), []byte{0})
	if h.store.cursor != cursor || len(h.store.paths) != 3 {
		t.Fatal("replay changed history")
	}
	want := framed("B\x00!", "A", "version")
	check("POST", batchPaths(b, a, rev), want)
	w := batchCall(t, h, batchRequest("GET", "file?path="+b, nil), 200)
	if w.Body.String() != "B\x00!" {
		t.Fatal("batch not visible to legacy client")
	}
	h.store = openTestStore(t, root)
	check("PUT", framed(a, "replacement"), []byte{0})
	check("POST", batchPaths(b, a, rev), want)
	if len(h.store.unhashed) != 0 || len(h.store.files) != 3 {
		t.Fatal("cold index restoration failed")
	}
}

func TestBatchScopeAndAuthentication(t *testing.T) {
	c, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer c.close()
	id := strings.Repeat("d", 64)
	if status, err := c.create(projectInfo{id, "Named"}); status != 201 || err != nil {
		t.Fatal(status, err)
	}
	h := &service{projects: c, token: "test"}
	prefix := "projects/" + id + "/"
	p := batchPath("objects", 1)
	for _, method := range []string{"POST", "PUT"} {
		r := batchRequest(method, prefix+"batch", nil)
		r.Header.Del("Authorization")
		batchCall(t, h, r, 401)
		r = batchRequest(method, prefix+"batch", nil)
		r.Header.Set("X-Videron-Project", strings.Repeat("e", 64))
		batchCall(t, h, r, 400)
	}
	for _, base := range []string{"", prefix} {
		batchCall(t, h, batchRequest("PUT", base+"main", []byte("main")), 204)
		batchCall(t, h, batchRequest("GET", base+"index?view=summary", nil), 200)
	}
	batchCall(t, h, batchRequest("PUT", prefix+"batch", framed(p, "named")), 200)
	batchCall(t, h, batchRequest("POST", "batch", batchPaths(p)), 412)
	r := batchRequest("POST", "batch", batchPaths(p))
	r.Header.Set("X-Videron-Project", id)
	w := batchCall(t, h, r, 200)
	if w.Header().Get("X-Videron-Project") != id || !bytes.Equal(w.Body.Bytes(), framed("named")) {
		t.Fatal("wrong project")
	}
	if status, err := c.remove(id, "Named"); status != 204 || err != nil {
		t.Fatal(status, err)
	}
	batchCall(t, h, batchRequest("PUT", prefix+"batch", framed(p, "ignored")), 410)
}

func TestBatchRejectsMalformedInputBeforePublication(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	a, b := batchPath("objects", 1), batchPath("objects", 2)
	one := framed(a, "data")
	batchCall(t, h, batchRequest("PUT", "batch", one), 409)
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	batchCall(t, h, batchRequest("GET", "batch", nil), 405)
	for _, bad := range [][]byte{nil, one[:len(one)-1], framed(a, ""), framed(a, "A", a, "B"),
		framed(a, "A", "../identity.json", "B"), framed(a, "A", "main", "B"),
		framed(a, "A", strings.Replace(b, batchLineage, strings.Repeat("e", 64), 1), "B"),
		append(bytes.Clone(one), 0xff, 0xff, 0xff, 0xff), append(bytes.Clone(one), 1)} {
		batchCall(t, h, batchRequest("PUT", "batch", bad), 400)
	}
	for _, bad := range [][]byte{nil, batchPaths(), batchPaths(a, a), batchPaths(a, "../history"),
		append(batchPaths(a), batchPaths(b)...), []byte(fmt.Sprintf("{\"paths\":[%q],\"paths\":[%q]}", a, b))} {
		batchCall(t, h, batchRequest("POST", "batch", bad), 400)
	}
	for _, key := range []string{"If-Match", "If-None-Match"} {
		r := batchRequest("PUT", "batch", one)
		r.Header.Add(key, "*")
		batchCall(t, h, r, 428)
	}
	r := batchRequest("PUT", "batch", one)
	r.Header.Del("If-None-Match")
	batchCall(t, h, r, 428)
	r = batchRequest("PUT", "batch", one)
	r.Header.Del("X-Videron-Lineage")
	batchCall(t, h, r, 400)
	if len(h.store.paths) != 0 {
		t.Fatal("invalid request published a prefix")
	}
}

func TestBatchLimitsAndSplit(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	var paths []string
	var body []byte
	for i := range maxBatchRecords + 1 {
		p := batchPath("objects", i)
		paths = append(paths, p)
		body = append(body, framed(p, "data")...)
	}
	batchCall(t, h, batchRequest("PUT", "batch", body), 413)
	batchCall(t, h, batchRequest("POST", "batch", batchPaths(paths...)), 413)
	batchCall(t, h, batchRequest("POST", "batch", bytes.Repeat([]byte{' '}, maxPathRequest+1)), 413)
	batchCall(t, h, batchRequest("PUT", "batch", make([]byte, maxBatchBytes+1)), 413)
	if len(h.store.paths) != 0 {
		t.Fatal("oversized request published a prefix")
	}
	batchCall(t, h, batchRequest("PUT", "batch", body[:len(body)-len(framed(paths[0], "data"))]), 200)
	batchCall(t, h, batchRequest("POST", "batch", batchPaths(paths[:maxBatchRecords]...)), 200)
	big := batchPath("objects", 1000)
	data := bytes.Repeat([]byte{'x'}, maxBatchBytes-4)
	batchCall(t, h, batchRequest("PUT", "file?path="+big, data), 204)
	w := batchCall(t, h, batchRequest("POST", "batch", batchPaths(paths[0], big)), 413)
	if bytes.HasPrefix(w.Body.Bytes(), framed("data")) {
		t.Fatal("partial download before 413")
	}
	w = batchCall(t, h, batchRequest("POST", "batch", batchPaths(big)), 200)
	if w.Body.Len() != maxBatchBytes || !bytes.Equal(w.Body.Bytes()[4:], data) {
		t.Fatal("split retry did not deliver exact bytes")
	}
}

func TestBatchProtection(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	key, err := vault.NewKey("temporary fixture")
	if err != nil {
		t.Fatal(err)
	}
	defer key.Forget()
	main, err := key.Seal("videron.space", "", []byte("main"))
	if err != nil {
		t.Fatal(err)
	}
	batchCall(t, h, batchRequest("PUT", "main", main), 204)
	a, b := batchPath("objects", 1), batchPath("objects", 2)
	raw, err := key.Seal("videron.space.sync", a, []byte("note"))
	if err != nil {
		t.Fatal(err)
	}
	batchCall(t, h, batchRequest("PUT", "batch", framed(a, string(raw), b, "clear")), 409)
	entries, err := fs.ReadDir(h.store.root.FS(), ".")
	if err != nil || len(h.store.paths) != 0 || len(entries) != 1 {
		t.Fatal("failed validation left partial data or staging files", err)
	}
	batchCall(t, h, batchRequest("PUT", "batch", framed(a, string(raw))), 200)
}

func TestBatchDurableRetryAndConcurrentWriters(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	a, b := batchPath("objects", 1), batchPath("objects", 2)
	payload := framed(a, "A", b, "B")
	h.store.durability.syncDir = func(*os.Root, string) error { return fs.ErrPermission }
	batchCall(t, h, batchRequest("PUT", "batch", payload), 500)
	batchCall(t, h, batchRequest("POST", "batch", batchPaths(a)), 500)
	h.store.durability.syncDir = nil
	if w := batchCall(t, h, batchRequest("PUT", "batch", payload), 200); !bytes.Equal(w.Body.Bytes(), []byte{0, 1}) {
		t.Fatal("retry replaced or lost a previously published record")
	}
	payload = framed(batchPath("objects", 3), "C", batchPath("objects", 4), "D")
	var wg sync.WaitGroup
	results := make(chan []byte, 4)
	for range cap(results) {
		wg.Go(func() {
			w := httptest.NewRecorder()
			h.ServeHTTP(w, batchRequest("PUT", "batch", payload))
			if w.Code != 200 || w.Body.Len() != 2 {
				t.Errorf("concurrent batch: %d", w.Code)
				return
			}
			results <- w.Body.Bytes()
		})
	}
	wg.Wait()
	close(results)
	var created [2]int
	for result := range results {
		for i, v := range result {
			created[i] += int(v)
		}
	}
	if created != [2]int{1, 1} || len(h.store.paths) != 4 {
		t.Fatal("duplicate or missing records", created)
	}
}

func TestBatchRevokedWhileUploading(t *testing.T) {
	id, err := newIdentity()
	if err != nil {
		t.Fatal(err)
	}
	d, err := openDeviceRegistry(testRoot(t), id)
	if err != nil {
		t.Fatal(err)
	}
	device, err := d.register("Temporary", "")
	if err != nil {
		t.Fatal(err)
	}
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	h.devices = d
	r := batchRequest("PUT", "batch", nil)
	r.Header.Set("Authorization", "Bearer "+device.Token)
	r.Body = io.NopCloser(duringDeviceUpload(func(buf []byte) (int, error) {
		d.mu.Lock()
		delete(d.grants, device.DeviceID)
		d.mu.Unlock()
		return copy(buf, framed(batchPath("objects", 1), "late data")), io.EOF
	}))
	batchCall(t, h, r, 401)
	if len(h.store.paths) != 0 {
		t.Fatal("published data after revocation")
	}
}
