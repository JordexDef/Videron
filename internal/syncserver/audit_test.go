package syncserver

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"

	"videron/internal/vault"
)

func auditRequest(path string) *http.Request {
	r := batchRequest("GET", path, nil)
	r.Header.Del("X-Videron-Lineage")
	return r
}

func readAuditPage(t *testing.T, h *service, r *http.Request) auditPage {
	t.Helper()
	w := batchCall(t, h, r, http.StatusOK)
	if w.Header().Get("X-Videron-Audit") != "1" || w.Header().Get("Cache-Control") != "no-store" {
		t.Fatal("missing audit response headers")
	}
	var page auditPage
	raw := w.Body.Bytes()
	if err := json.Unmarshal(raw, &page); err != nil {
		t.Fatal(err)
	}
	if page.Files == nil || len(page.Files) != 0 || page.Sizes == nil || page.IndexCursor == "" || len(page.IndexCursor) > 128 ||
		page.PageTotal != page.RevisionCount+page.ObjectCount || page.Offset+len(page.Sizes) > page.PageTotal {
		t.Fatal("inconsistent audit metadata")
	}
	for _, key := range []string{"mainSize", "revisionCount", "objectCount", "pageTotal", "offset"} {
		if !bytes.Contains(raw, []byte(`"`+key+`":`)) {
			t.Fatal("missing field", key)
		}
	}
	if bytes.Contains(raw, []byte("private-")) {
		t.Fatal("exposed record contents or unrelated files")
	}
	return page
}

func TestAuditColdPagesAreBoundedMetadataOnly(t *testing.T) {
	root := testRoot(t)
	if err := root.Mkdir("space", 0700); err != nil {
		t.Fatal(err)
	}
	const main = "private-main"
	for name, raw := range map[string]string{
		"main-" + batchLineage: main, "unrelated-private-data": "ignored",
		"revisions-" + windowID(0) + ".json": "private-revision",
	} {
		if err := root.WriteFile("space/"+name, []byte(raw), 0600); err != nil {
			t.Fatal(err)
		}
	}
	for i := 1; i <= maxIndexPage; i++ {
		if err := root.WriteFile("space/objects-"+windowID(i)+".json", []byte("private-object"), 0600); err != nil {
			t.Fatal(err)
		}
	}
	s := openTestStore(t, root)
	h := &service{store: s, token: "test"}
	query := fmt.Sprintf("index?audit=1&limit=%d", maxIndexPage)
	p := readAuditPage(t, h, auditRequest(query))
	if len(p.Sizes) != maxIndexPage || p.PageTotal != maxIndexPage+1 || p.ObjectCount != maxIndexPage || p.RevisionCount != 1 ||
		p.Offset != 0 || p.Main != s.main || p.Lineage != s.lineage || p.MainSize != int64(len(main)) {
		t.Fatal("bad first page")
	}
	q := readAuditPage(t, h, auditRequest(query+fmt.Sprintf("&offset=%d&snapshot=%s", maxIndexPage, p.IndexCursor)))
	if q.IndexCursor != p.IndexCursor || q.PageTotal != p.PageTotal || q.Offset != maxIndexPage || len(q.Sizes) != 1 ||
		q.Sizes[batchPath("revisions", 0)] != int64(len("private-revision")) {
		t.Fatal("bad final page")
	}
	for i := 1; i <= maxIndexPage; i++ {
		if p.Sizes[batchPath("objects", i)] != int64(len("private-object")) {
			t.Fatal("missing or wrong object size")
		}
	}
	if len(s.unhashed) != maxIndexPage+1 || s.indexJSON != nil {
		t.Fatal("inventory read record contents or populated ordinary index cache")
	}
	w := batchCall(t, h, auditRequest("index?limit=1"), 200)
	if w.Header().Get("X-Videron-Audit") != "" || bytes.Contains(w.Body.Bytes(), []byte(`"sizes":`)) || len(s.unhashed) != maxIndexPage {
		t.Fatal("inventory contaminated legacy index")
	}
}

func TestAuditScopeAndNoCredentialLeaks(t *testing.T) {
	c, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer c.close()
	id := windowID(7)
	if status, err := c.create(projectInfo{id, "Restricted"}); err != nil || status != 201 {
		t.Fatal(status, err)
	}
	h := &service{projects: c, token: "test"}
	prefix := "projects/" + id + "/"
	const query = "index?audit=1&limit=2"
	empty := readAuditPage(t, h, auditRequest(query))
	if empty.Main != "" || empty.Lineage != "" || empty.MainSize != 0 || empty.PageTotal != 0 {
		t.Fatal("wrong empty project")
	}
	batchCall(t, h, batchRequest("PUT", prefix+"main", []byte("private-main")), 204)
	path := batchPath("objects", 1)
	batchCall(t, h, batchRequest("PUT", prefix+"batch", framed(path, "private-content")), 200)
	for _, test := range []struct {
		key, value string
		status     int
	}{
		{"Authorization", "", 401},
		{"Authorization", "Bearer wrong", 401},
		{"X-Videron-Project", windowID(8), 400},
		{"X-Videron-Lineage", windowID(8), 409},
	} {
		r := auditRequest(prefix + query)
		r.Header.Set(test.key, test.value)
		w := batchCall(t, h, r, test.status)
		if strings.Contains(w.Body.String(), "Restricted") || strings.Contains(w.Body.String(), path) || w.Header().Get("X-Videron-Audit") != "" {
			t.Fatal("metadata on rejected request")
		}
	}
	for _, route := range []string{query, prefix + query} {
		r := auditRequest(route)
		r.Header.Set("X-Videron-Project", id)
		p := readAuditPage(t, h, r)
		if p.ProjectName != "Restricted" || p.ObjectCount != 1 || p.Sizes[path] != int64(len("private-content")) {
			t.Fatal("wrong project")
		}
	}
	if p := readAuditPage(t, h, auditRequest(query)); p.ProjectName != "" || p.PageTotal != 0 {
		t.Fatal("leaked named project into default")
	}
	if status, err := c.remove(id, "Restricted"); status != 204 || err != nil {
		t.Fatal(status, err)
	}
	batchCall(t, h, auditRequest(prefix+query), 410)
	if status, err := c.remove("", ""); err != nil || status != 204 {
		t.Fatal(status, err)
	}
	batchCall(t, h, auditRequest(query), 410)
	// Legacy discovery against a retired default remains supported.
	w := httptest.NewRecorder()
	h.ServeHTTP(w, auditRequest("index?view=summary"))
	if w.Code != http.StatusOK || !strings.Contains(w.Body.String(), `"cursor":"deleted"`) {
		t.Fatal("legacy discovery failed")
	}
}

func TestAuditPaginationAndWindowChange(t *testing.T) {
	root := testRoot(t)
	h := &service{store: openTestStore(t, root), token: "test"}
	cut, _ := setupWindow(t, h, "")
	const query = "index?audit=1&limit=10"
	p := readAuditPage(t, h, auditRequest(query))
	if p.RevisionCount != 65 || p.ObjectCount != 2 {
		t.Fatal("missing uploads")
	}
	more := query + "&offset=10&snapshot=" + p.IndexCursor
	for _, bad := range []string{"audit=1", "audit=0&limit=1", "audit=1&limit=0", "audit=1&limit=2049", "audit=1&limit=1&limit=2",
		"audit=1&limit=1&since=bad", "audit=1&limit=1&snapshot=bad", "audit=1&limit=1&offset=1", "audit=1&limit=1&view=summary",
		"audit=1&limit=1&snapshot=" + p.IndexCursor + "&offset=67"} {
		batchCall(t, h, auditRequest("index?"+bad), 400)
	}
	batchCall(t, h, batchRequest("PUT", query, nil), 405)
	batchCall(t, h, windowReq("POST", "window", "", windowRaw(cut)), 200)
	batchCall(t, h, auditRequest(more), 409)
	p = readAuditPage(t, h, auditRequest("index?audit=1&limit=100"))
	if p.RevisionCount != 64 || p.ObjectCount != 1 || p.Window == "" || p.Sizes[batchPath("revisions", 1)] != 0 {
		t.Fatal("wrong trimmed counts")
	}
	h.store = openTestStore(t, root)
	batchCall(t, h, auditRequest(query+"&offset=1&snapshot="+p.IndexCursor), 409)
	p = readAuditPage(t, h, auditRequest(query))
	if p.RevisionCount != 64 || p.ObjectCount != 1 {
		t.Fatal("counts changed on restart")
	}
	batchCall(t, h, windowReq("PUT", "batch", p.Window, framed(batchPath("objects", 3), "fresh")), 200)
	batchCall(t, h, auditRequest(query+"&offset=1&snapshot="+p.IndexCursor), 409)
	if next := readAuditPage(t, h, auditRequest(query)); next.ObjectCount != 2 || next.Cursor != p.Cursor {
		t.Fatal("object-only update not tracked")
	}
}

type duringInventory struct {
	context.Context
	once sync.Once
	fn   func()
}

func (c *duringInventory) Err() error {
	c.once.Do(c.fn)
	return c.Context.Err()
}

func TestAuditRechecksPublicationAndAccess(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	path := batchPath("objects", 1)
	batchCall(t, h, batchRequest("PUT", "batch", framed(path, "content")), 200)
	const query = "index?audit=1&limit=3"
	r := auditRequest(query)
	batchCall(t, h, r.WithContext(&duringInventory{Context: r.Context(), fn: func() {
		batchCall(t, h, batchRequest("PUT", "batch", framed(batchPath("objects", 2), "changed")), 200)
	}}), 409)
	id, err := newIdentity()
	if err != nil {
		t.Fatal(err)
	}
	d, err := openDeviceRegistry(testRoot(t), id)
	if err != nil {
		t.Fatal(err)
	}
	device, err := d.register("Test", "")
	if err != nil {
		t.Fatal(err)
	}
	h.devices = d
	r.Header.Set("Authorization", "Bearer "+device.Token)
	readAuditPage(t, h, r)
	w := batchCall(t, h, r.WithContext(&duringInventory{Context: r.Context(), fn: func() {
		d.mu.Lock()
		defer d.mu.Unlock()
		if err := d.revoke(device.DeviceID); err != nil {
			t.Fatal(err)
		}
	}}), 401)
	if strings.Contains(w.Body.String(), path) {
		t.Fatal("response after revocation")
	}
	batchCall(t, h, r, 401)
}

func TestAuditRejectsReplacedRecord(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	batchCall(t, h, batchRequest("PUT", "main", []byte("main")), 204)
	path := batchPath("objects", 1)
	batchCall(t, h, batchRequest("PUT", "batch", framed(path, "private-content")), 200)
	rec, _ := recordTarget(path)
	if err := h.store.root.Remove(rec.name); err != nil {
		t.Fatal(err)
	}
	r := auditRequest("index?audit=1&limit=1")
	batchCall(t, h, r, 500)
	if err := h.store.root.Symlink("main-"+batchLineage, rec.name); err != nil {
		t.Log("symlink creation unavailable on this platform")
		return
	}
	batchCall(t, h, r, 500)
}

func TestAuditReportsStoredCiphertextSizes(t *testing.T) {
	h := &service{store: openTestStore(t, testRoot(t)), token: "test"}
	key, err := vault.NewKey("temporary fixture")
	if err != nil {
		t.Fatal(err)
	}
	defer key.Forget()
	main, err := key.Seal("videron.space", "", []byte("private-main"))
	if err != nil {
		t.Fatal(err)
	}
	path := batchPath("revisions", 1)
	revision, err := key.Seal("videron.space.sync", path, []byte("private-revision"))
	if err != nil {
		t.Fatal(err)
	}
	batchCall(t, h, batchRequest("PUT", "main", main), 204)
	batchCall(t, h, batchRequest("PUT", "batch", framed(path, string(revision))), 200)
	p := readAuditPage(t, h, auditRequest("index?audit=1&limit=1"))
	if p.RevisionCount != 1 || p.Sizes[path] != int64(len(revision)) || p.MainSize != int64(len(main)) {
		t.Fatal("incorrect ciphertext size")
	}
}
