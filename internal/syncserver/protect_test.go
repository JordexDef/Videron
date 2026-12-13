package syncserver

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"

	"videron/internal/syncclient"
	"videron/internal/syncclient/protectwire"
	"videron/internal/vault"
	"videron/internal/workspacestore"
)

func protectionRead(s *workspacestore.Session) syncclient.ReadRecord {
	return func(_, lineage, kind, id string) ([]byte, error) {
		return s.TransferRecord(lineage, kind, id)
	}
}

func TestProtectTwoClients(t *testing.T) {
	for _, id := range []string{"", strings.Repeat("f", 64)} {
		t.Run(map[bool]string{true: "default", false: "named"}[id == ""], func(t *testing.T) {
			config := t.TempDir()
			for _, name := range []string{"AppData", "XDG_CONFIG_HOME", "HOME"} {
				t.Setenv(name, config)
			}
			root := testRoot(t)
			catalog, err := openProjectCatalog(root)
			if err != nil {
				t.Fatal(err)
			}
			if id != "" {
				if status, err := catalog.create(projectInfo{id, "Flights"}); err != nil || status != http.StatusCreated {
					t.Fatal(status, err)
				}
			}
			h := &service{projects: catalog, token: newBearer()}
			host := httptest.NewTLSServer(h)
			defer func() {
				host.Close()
				if h.projects != nil {
					h.projects.close()
				}
			}()
			client := host.Client()
			a := syncclient.Profile{ProjectID: id, Address: host.URL, Token: h.token}
			dir := t.TempDir()
			store := workspacestore.New[json.RawMessage]()
			doc := func(title string) string {
				return `{"name":"Private body","notes":[{"id":"x","title":"` + title + `"}],"areas":[]}`
			}
			s, err := store.Create(dir, doc("old private note"), "")
			if err != nil {
				t.Fatal(err)
			}
			if _, err = s.EnsureLineage(); err != nil {
				t.Fatal(err)
			}
			if err = s.SaveBranch(doc("new private note")); err != nil {
				t.Fatal(err)
			}
			if _, err = a.Enroll(client, dir, s.Lineage(), protectionRead(s), workspacestore.PublishNewFile); err != nil {
				t.Fatal(err)
			}
			b := a
			before, err := b.Manifest(client)
			if err != nil || len(before.Files) < 4 {
				t.Fatal(err, len(before.Files))
			}
			const pass = "Only local client knows"
			stage, err := s.PrepareProtection(pass)
			if err != nil {
				t.Fatal(err)
			}
			defer stage.Close()
			next := stage.Staged()
			if id == "" {
				// Add a real immutable object during the upload without advancing
				// the event cursor. A cursor-only check would lose this record.
				read := func(_ string, lineage, kind, key string) ([]byte, error) {
					if kind == "" {
						raw := `{"value":"orphan private note"}`
						sum := sha256.Sum256([]byte(b.Lineage + "/objects/" + raw))
						path := ".videron-sync/" + b.Lineage + "/objects/" + hex.EncodeToString(sum[:]) + ".json"
						r := httptest.NewRequest(http.MethodPut, "/v1/file?path="+path, strings.NewReader(raw))
						r.Header.Set("Authorization", "Bearer "+h.token)
						r.Header.Set("If-None-Match", "*")
						w := httptest.NewRecorder()
						h.ServeHTTP(w, r)
						if w.Code != http.StatusNoContent {
							return nil, errors.New("concurrent object rejected")
						}
					}
					return next.TransferRecord(lineage, kind, key)
				}
				err = a.Protect(client, before, filepath.Dir(next.Path()), next.Lineage(), read)
				if !errors.Is(err, syncclient.ErrChanged) {
					t.Fatalf("CAS ignored a concurrent upload: %v", err)
				}
				fresh, err := b.Manifest(client)
				if err != nil || fresh.Cursor != before.Cursor || fresh.Main != before.Main || len(fresh.Files) != len(before.Files)+1 {
					t.Fatal("concurrent upload lost", err)
				}
				if err = a.PullForProtection(client, dir, fresh, protectionRead(s), workspacestore.PublishNewFile); err != nil {
					t.Fatal(err)
				}
				stage.Close()
				stage, err = s.PrepareProtection(pass)
				if err != nil {
					t.Fatal(err)
				}
				defer stage.Close()
				next = stage.Staged()
				before = fresh
			}
			if err = a.Protect(client, before, filepath.Dir(next.Path()), next.Lineage(), protectionRead(next)); err != nil {
				t.Fatal(err)
			}
			if err = stage.Commit(); err != nil {
				t.Fatal(err)
			}
			defer s.Key().Forget()
			if s.Key() == nil || a.Lineage != before.Lineage {
				t.Fatal("protect must not change in-memory profile")
			}
			cursor, err := b.WaitChange(client, before.Cursor)
			if err != nil || cursor == before.Cursor {
				t.Fatal("peer missed protection", err)
			}
			if err = b.UploadMain(client, []byte("stale cleartext")); !errors.Is(err, syncclient.ErrSpace) {
				t.Fatal("old client allowed to write", err)
			}
			// A crash can occur after publishing ciphertext but before deleting
			// the backup. Reopen with this layout and check durable recovery.
			host.Close()
			catalog.close()
			parent, dirName := root, "space"
			if id != "" {
				parent, err = root.OpenRoot("projects")
				if err != nil {
					t.Fatal(err)
				}
				defer parent.Close()
				dirName = id
			}
			if err = parent.Mkdir(backupPrefix+dirName, 0700); err != nil {
				t.Fatal(err)
			}
			if err = parent.WriteFile(backupPrefix+dirName+"/main-"+before.Lineage, []byte("old private note"), 0600); err != nil {
				t.Fatal(err)
			}
			if id != "" {
				records, err := fs.ReadDir(parent.FS(), dirName)
				if err != nil {
					t.Fatal(err)
				}
				var path string
				for _, record := range records {
					if strings.HasPrefix(record.Name(), "revisions-") {
						path = dirName + "/" + record.Name()
						break
					}
				}
				original, err := parent.ReadFile(path)
				if err != nil {
					t.Fatal(err)
				}
				if err = parent.WriteFile(path, []byte("truncated"), 0600); err != nil {
					t.Fatal(err)
				}
				if faulty, err := openProjectCatalog(root); err == nil {
					faulty.close()
					t.Fatal("accepted incomplete protected history")
				}
				if _, err = parent.Lstat(backupPrefix + dirName + "/main-" + before.Lineage); err != nil {
					t.Fatal("lost backup", err)
				}
				if err = parent.WriteFile(path, original, 0600); err != nil {
					t.Fatal(err)
				}
			}
			h.projects, err = openProjectCatalog(root)
			if err != nil {
				t.Fatal(err)
			}
			host = httptest.NewTLSServer(h)
			client = host.Client()
			b.Address = host.URL
			m, err := b.Manifest(client)
			if err != nil || m.Lineage != s.Lineage() || m.PreviousLineage != before.Lineage || m.Main == before.Main ||
				len(m.Files) != len(before.Files)+1 || m.ProjectName == nil || *m.ProjectName != *before.ProjectName {
				t.Fatalf("bad migration: %v, %#v", err, m)
			}
			summary, err := b.ManifestSummary(context.Background(), client)
			if err != nil || summary.PreviousLineage != before.Lineage {
				t.Fatal("lost migration marker", err)
			}
			if err = fs.WalkDir(root.FS(), ".", func(path string, d fs.DirEntry, err error) error {
				if err != nil {
					return err
				}
				if strings.HasPrefix(d.Name(), ".protect-") {
					t.Fatalf("left a staged project: %q", path)
				}
				if d.IsDir() {
					return nil
				}
				raw, err := root.ReadFile(path)
				if err != nil {
					return err
				}
				if bytes.Contains(raw, []byte("private note")) || bytes.Contains(raw, []byte("Private body")) ||
					bytes.Contains(raw, []byte(pass)) {
					t.Fatal("unprotected data at", path)
				}
				if d.Name() == "name" || d.Name() == protectionMarker {
					return nil
				}
				scope := workspacestore.SyncScope
				if strings.HasPrefix(d.Name(), "main-") {
					scope = workspacestore.Format
				}
				_, err = vault.ParseEnvelope(raw, scope)
				return err
			}); err != nil {
				t.Fatal(err)
			}
			// A stale client cannot replay the plaintext under the new lineage.
			prefix := "/v1/"
			if id != "" {
				prefix += "projects/" + id + "/"
			}
			for _, route := range []string{"main", "file?path=.videron-sync/" + m.Lineage + "/objects/" + strings.Repeat("a", 64) + ".json"} {
				r := httptest.NewRequest(http.MethodPut, prefix+route, strings.NewReader("private note"))
				r.Header.Set("Authorization", "Bearer "+h.token)
				r.Header.Set("X-Videron-Lineage", m.Lineage)
				if route == "main" {
					r.Header.Set("If-Match", `"`+m.Main+`"`)
				} else {
					r.Header.Set("If-None-Match", "*")
				}
				w := httptest.NewRecorder()
				h.ServeHTTP(w, r)
				if w.Code != http.StatusConflict {
					t.Fatal("permitted plaintext", w.Code)
				}
			}
			// Download from scratch using the second client, unlock and write
			// another revision. Its old offline profile alone grants no key.
			b.Lineage = m.Lineage
			dest := t.TempDir()
			if err = b.DownloadMain(client, filepath.Join(dest, workspacestore.Filename), m.Main, workspacestore.PublishNewFile); err != nil {
				t.Fatal(err)
			}
			if err = b.Exchange(client, dest, m, nil, workspacestore.PublishNewFile); err != nil {
				t.Fatal(err)
			}
			if _, _, err = store.Open(dest, "", nil); !errors.Is(err, vault.ErrLocked) {
				t.Fatal("peer bypassed password", err)
			}
			peer, body, err := store.Open(dest, pass, nil)
			if err != nil || !strings.Contains(body, "new private note") {
				t.Fatal("could not restore migrated document", err)
			}
			defer peer.Key().Forget()
			if err = peer.SaveBranch(doc("after protection")); err != nil {
				t.Fatal(err)
			}
			if err = b.Exchange(client, dest, m, protectionRead(peer), workspacestore.PublishNewFile); err != nil {
				t.Fatal(err)
			}
			a.Address, a.Lineage = host.URL, m.Lineage
			m, err = a.Manifest(client)
			if err != nil {
				t.Fatal(err)
			}
			if err = a.Exchange(client, dir, m, protectionRead(s), workspacestore.PublishNewFile); err != nil {
				t.Fatal(err)
			}
			update, err := s.Poll(true, "")
			if err != nil || !strings.Contains(update.Remote, "after protection") {
				t.Fatal("encrypted edit did not reach first client", err)
			}
		})
	}
}

func TestProtectionRecoveryBeforePublish(t *testing.T) {
	root := testRoot(t)
	lineage := strings.Repeat("f", 64)
	for _, dir := range []string{backupPrefix + "space", stagePrefix + "space"} {
		if err := root.Mkdir(dir, 0700); err != nil {
			t.Fatal(err)
		}
		if err := root.WriteFile(dir+"/main-"+lineage, []byte(dir), 0600); err != nil {
			t.Fatal(err)
		}
	}
	c, err := openProjectCatalog(root)
	if err != nil {
		t.Fatal(err)
	}
	defer c.close()
	raw, err := root.ReadFile("space/main-" + lineage)
	if err != nil || string(raw) != backupPrefix+"space" {
		t.Fatal("did not restore previous space", err)
	}
	if _, err = root.Lstat(stagePrefix + "space"); !errors.Is(err, fs.ErrNotExist) {
		t.Fatal("stage retained", err)
	}
}

func TestProtectionRejectsPartialOrCleartext(t *testing.T) {
	root := testRoot(t)
	c, err := openProjectCatalog(root)
	if err != nil {
		t.Fatal(err)
	}
	defer c.close()
	h := &service{projects: c, token: newBearer()}
	lineage := strings.Repeat("e", 64)
	srv := httptest.NewTLSServer(h)
	defer srv.Close()
	profile := syncclient.Profile{Address: srv.URL, Token: h.token, Lineage: lineage}
	if err = profile.UploadMain(srv.Client(), []byte(`{"format":"videron.space","version":1,"space":{}}`)); err != nil {
		t.Fatal(err)
	}
	m, err := profile.Manifest(srv.Client())
	if err != nil {
		t.Fatal(err)
	}
	head := protectwire.Header{Count: 3, Previous: protectwire.Snapshot(lineage, m.Main, "", m.Files)}
	copy(head.Lineage[:], strings.Repeat("b", 64))
	for _, size := range []int64{0, 3, 300, maxBytes + 1} {
		var payload bytes.Buffer
		rec := protectwire.Record{Kind: 'm', ID: head.Lineage, Size: size, Digest: sha256.Sum256([]byte("abc"))}
		binary.Write(&payload, binary.BigEndian, head)
		binary.Write(&payload, binary.BigEndian, rec)
		payload.WriteString("abc")
		r := httptest.NewRequest(http.MethodPut, "/v1/protect", &payload)
		r.Header.Set("X-Videron-Protection", protectwire.Version)
		r.Header.Set("X-Videron-Backups", "none")
		r.Header.Set("X-Videron-Backup-Count", "0")
		r.Header.Set("X-Videron-Lineage", lineage)
		r.Header.Set("Authorization", "Bearer "+h.token)
		w := httptest.NewRecorder()
		h.ServeHTTP(w, r)
		if w.Code != 400 && w.Code != 413 {
			t.Fatal(w.Code)
		}
		current, err := profile.Manifest(srv.Client())
		if err != nil || current.Cursor != m.Cursor || current.Main != m.Main || current.Lineage != m.Lineage {
			t.Fatal("source changed", err)
		}
	}
}
