package syncserver

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
	"time"

	"videron/internal/projectbackup"
)

func TestBackupAndProtectionAfterWindow(t *testing.T) {
	cat, err := openProjectCatalog(testRoot(t))
	if err != nil {
		t.Fatal(err)
	}
	defer cat.close()
	h := &service{projects: cat, token: "test"}
	cut, _ := setupWindow(t, h, "")
	batchCall(t, h, windowReq("POST", "window", "", windowRaw(cut)), 200)
	p, err := cat.acquire("")
	if err != nil || p == nil {
		t.Fatal(err)
	}
	defer p.active.Done()
	s := p.data
	for _, method := range []string{"GET", "PUT"} {
		w := batchCall(t, h, batchRequest(method, "protect", nil), http.StatusConflict)
		if w.Header().Get("X-Videron-Protection-Blocked") != "history-window" {
			t.Fatal("missing reason for protection refusal")
		}
	}
	// A cut after preflight must also stop the atomic directory swap.
	if status := new(protection).commit(cat.data, "space", s.lineage, p); status != http.StatusConflict {
		t.Fatal("protection commit after cut", status)
	}
	if err := cat.captureProject(p, "space", true, time.Now()); err != nil {
		t.Fatal(err)
	}
	_, items, err := cat.rollingList("space")
	if err != nil || len(items) != 1 {
		t.Fatal(err, len(items))
	}
	snap, err := inspectSnapshot(items[0], backupScope{lineage: s.lineage})
	if err != nil || snap == nil {
		t.Fatal(err)
	}
	w := httptest.NewRecorder()
	if err := snap.writeTo(w); err != nil {
		t.Fatal(err)
	}
	var got []byte
	err = projectbackup.Visit(w.Body, s.lineage, func(name string, size int64, src io.Reader) error {
		if name == projectbackup.Window {
			var err error
			got, err = io.ReadAll(src)
			return err
		}
		if name == "revisions-"+windowID(1)+".json" || name == "objects-"+windowID(1)+".json" {
			t.Fatal("retired record in snapshot")
		}
		return nil
	})
	want, _ := json.Marshal(s.window)
	if err != nil || !bytes.Equal(got, want) {
		t.Fatal("missing or inconsistent TAR window", err)
	}
	if err := os.WriteFile(filepath.Join(items[0].Path, windowName), append(want[:len(want)-1], []byte(`,"pending":{}}`)...), 0600); err != nil {
		t.Fatal(err)
	}
	if err := snap.writeTo(httptest.NewRecorder()); err == nil {
		t.Fatal("pending journal exported")
	}
	if err := cat.purgeRolling("space"); err != nil {
		t.Fatal(err)
	}
	if err := s.root.Remove(windowName); err != nil {
		t.Fatal(err)
	}
	if err := cat.captureProject(p, "space", true, time.Now()); err == nil {
		t.Fatal("captured a snapshot without its window")
	}
}
