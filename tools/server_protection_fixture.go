// Test-only part of the syncserver overlay. All paths and all credentials
// belong to this temporary fixture. No production endpoint accepts these commands.
package syncserver

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"videron/internal/projectbackup"
	"videron/internal/workspacestore"
)

type fixtureProtection struct {
	backups   string
	snapshots map[string]map[string][32]byte
	fault     atomic.Int32
}

func newFixtureProtection(t *testing.T) *fixtureProtection {
	f := &fixtureProtection{}
	if os.Getenv("VIDERON_SERVER_MANAGED_BACKUPS") == "1" {
		// Keep the Go reader's revision cursor outside the user's profile.
		for _, name := range []string{"AppData", "XDG_CONFIG_HOME", "HOME"} {
			t.Setenv(name, t.TempDir())
		}
		f.backups = t.TempDir()
		if err := os.Chmod(f.backups, 0700); err != nil {
			t.Fatal(err)
		}
		f.snapshots = make(map[string]map[string][32]byte)
	}
	return f
}

const (
	fixtureCutUpload = iota + 1
	fixtureLoseReceipt
	fixtureOffline
	fixtureCutDownload
	fixturePauseDownload
)

// Exercise two different interruptions. In the first the server receives
// only part of the request. In the second it commits but the receipt and
// every subsequent manifest check are lost until the fixture comes back.
func (f *fixtureProtection) wrap(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if f.fault.Load() == fixtureOffline {
			panic(http.ErrAbortHandler)
		}
		if mode := f.fault.Load(); (mode == fixtureCutDownload || mode == fixturePauseDownload) &&
			r.Method == http.MethodGet && strings.HasSuffix(r.URL.Path, "/backups") &&
			r.URL.Query().Get("id") != "" && f.fault.CompareAndSwap(mode, 0) {
			// Start with an authentic snapshot response from the disposable Go
			// server, then interrupt the final frame or stall a read in flight.
			out := httptest.NewRecorder()
			next.ServeHTTP(out, r)
			if out.Code != http.StatusOK || out.Body.Len() < 256 {
				http.Error(w, "backup not available", 500)
				return
			}
			for key, values := range out.Header() {
				w.Header()[key] = values
			}
			n := out.Body.Len() - 8
			if mode == fixturePauseDownload {
				n = 128
			}
			_, _ = w.Write(out.Body.Bytes()[:n])
			w.(http.Flusher).Flush()
			if mode == fixturePauseDownload {
				_ = os.WriteFile(os.Getenv("VIDERON_SERVER_CONTROL")+".download", []byte("waiting"), 0600)
				select {
				case <-r.Context().Done():
				case <-time.After(8 * time.Second):
				}
			}
			panic(http.ErrAbortHandler)
		}
		if r.Method == http.MethodPut && strings.HasSuffix(r.URL.Path, "/protect") {
			if f.fault.CompareAndSwap(fixtureCutUpload, 0) {
				r.Body = io.NopCloser(io.LimitReader(r.Body, 128))
				next.ServeHTTP(httptest.NewRecorder(), r)
				panic(http.ErrAbortHandler)
			}
			if f.fault.CompareAndSwap(fixtureLoseReceipt, 0) {
				out := httptest.NewRecorder()
				next.ServeHTTP(out, r)
				if out.Code == http.StatusNoContent {
					f.fault.Store(fixtureOffline)
					panic(http.ErrAbortHandler)
				}
				http.Error(w, "protection did not commit", out.Code)
				return
			}
		}
		next.ServeHTTP(w, r)
	})
}

func (f *fixtureProtection) command(t *testing.T, c *projectCatalog, mode string) bool {
	t.Helper()
	switch mode {
	case "backup":
		var log bytes.Buffer
		c.runScheduled(time.Now(), &log, nil)
		_, items, err := c.rollingList("space")
		if err != nil || log.Len() > 0 || len(items) != 1 {
			t.Fatal("missing scheduled snapshot", err, log.String())
		}
		f.snapshots[items[0].Path] = backupHashes(t, items[0].Path)
	case "maintenance":
		path := filepath.Join(f.backups, "earlier", "state", "space")
		if err := os.MkdirAll(path, 0700); err != nil {
			t.Fatal(err)
		}
		if err := os.CopyFS(path, os.DirFS(filepath.Join(c.data.Name(), "space"))); err != nil {
			t.Fatal(err)
		}
		f.snapshots[path] = backupHashes(t, path)
	case "cut-download":
		f.fault.Store(fixtureCutDownload)
	case "pause-download":
		f.fault.Store(fixturePauseDownload)
	case "cut-upload":
		f.fault.Store(fixtureCutUpload)
	case "lose-receipt":
		f.fault.Store(fixtureLoseReceipt)
	case "verify-sealed":
		const password = "studio protected fixture"
		if len(f.snapshots) != 2 {
			t.Fatal("expected rolling and maintenance backups")
		}
		for path, hashes := range f.snapshots {
			entries, err := os.ReadDir(path)
			if err != nil || len(entries) != 1 || entries[0].Name() != projectbackup.Archive {
				t.Fatal("expected a sealed archive without plaintext remnants", err)
			}
			archive := filepath.Join(path, projectbackup.Archive)
			dest := filepath.Join(t.TempDir(), "restored")
			if err = projectbackup.Restore(archive, dest, "incorrect"); err == nil {
				t.Fatal("archive accepted the wrong password")
			}
			if err = projectbackup.Restore(archive, dest, password); err != nil {
				t.Fatal(err)
			}
			compareSnapshot(t, dest, hashes)
		}
		verifyRustArchive(t, filepath.Join(c.data.Name(), "space"), password)
	default:
		return false
	}
	return true
}

// Read the Rust-produced server snapshot in Go without a third device
// registration. Authenticate the main file and every historical record.
func verifyRustArchive(t *testing.T, path, password string) {
	t.Helper()
	dir := t.TempDir()
	names := backupHashes(t, path)
	var lineage string
	for name := range names {
		if id, ok := strings.CutPrefix(name, "main-"); ok && hexID.MatchString(id) {
			if lineage != "" {
				t.Fatal("multiple bootstrap files")
			}
			lineage = id
		}
	}
	if lineage == "" {
		t.Fatal("missing bootstrap file")
	}
	for name := range names {
		dst := filepath.Join(dir, workspacestore.Filename)
		switch name {
		case protectionMarker:
			continue
		case "main-" + lineage:
		default:
			kind, id, _ := strings.Cut(name, "-")
			if (kind != "objects" && kind != "revisions") || !strings.HasSuffix(id, ".json") || !hexID.MatchString(strings.TrimSuffix(id, ".json")) {
				t.Fatal("unexpected file", name)
			}
			dst = filepath.Join(dir, ".videron-sync", lineage, kind, id)
			if err := os.MkdirAll(filepath.Dir(dst), 0700); err != nil {
				t.Fatal(err)
			}
		}
		raw, err := os.ReadFile(filepath.Join(path, name))
		if err != nil {
			t.Fatal(err)
		}
		if err = os.WriteFile(dst, raw, 0600); err != nil {
			t.Fatal(err)
		}
	}
	store := workspacestore.New[json.RawMessage]()
	session, _, err := store.Open(dir, password, nil)
	if err != nil {
		t.Fatal("cannot read protected Rust workspace", err)
	}
	defer session.Key().Forget()
	for name := range names {
		if kind, id, ok := strings.Cut(name, "-"); ok && (kind == "objects" || kind == "revisions") {
			if _, err := session.TransferRecord(lineage, kind, strings.TrimSuffix(id, ".json")); err != nil {
				t.Fatal("invalid protected Rust record", name, err)
			}
		}
	}
}
