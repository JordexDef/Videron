package syncserver

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"io/fs"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"videron/internal/backupvault"
	"videron/internal/projectbackup"
	"videron/internal/syncclient"
	"videron/internal/syncclient/protectwire"
	"videron/internal/workspacestore"
)

func backupHashes(t *testing.T, dir string) map[string][32]byte {
	t.Helper()
	digest := map[string][32]byte{}
	list, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, item := range list {
		raw, err := os.ReadFile(filepath.Join(dir, item.Name()))
		if err != nil {
			t.Fatal(err)
		}
		digest[item.Name()] = sha256.Sum256(raw)
	}
	return digest
}

func TestManagedBackupMigration(t *testing.T) {
	for _, id := range []string{"", strings.Repeat("c", 64)} {
		t.Run(map[bool]string{true: "default", false: "named"}[id == ""], func(t *testing.T) {
			for _, name := range []string{"AppData", "XDG_CONFIG_HOME", "HOME"} {
				t.Setenv(name, t.TempDir())
			}
			live := testRoot(t)
			root := t.TempDir()
			if err := os.Chmod(root, 0700); err != nil {
				t.Fatal(err)
			}
			catalog, err := openProjectCatalogWithBackups(live, root)
			if err != nil {
				t.Fatal(err)
			}
			rel, dir := "space", "space"
			if id != "" {
				rel, dir = filepath.Join("projects", id), id
				if status, err := catalog.create(projectInfo{id, "Keep my project"}); err != nil || status != http.StatusCreated {
					t.Fatal(err, status)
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
			profile := syncclient.Profile{ProjectID: id, Address: host.URL, Token: h.token}
			local := t.TempDir()
			store := workspacestore.New[json.RawMessage]()
			doc := func(value string) string {
				return `{"name":"Book","notes":[{"id":"a","title":"` + value + `"}],"areas":[]}`
			}
			s, err := store.Create(local, doc("private history in backups"), "")
			if err != nil {
				t.Fatal(err)
			}
			if _, err = s.EnsureLineage(); err != nil {
				t.Fatal(err)
			}
			c := host.Client()
			if _, err = profile.Enroll(c, local, s.Lineage(), protectionRead(s), workspacestore.PublishNewFile); err != nil {
				t.Fatal(err)
			}
			initial, err := profile.Manifest(c)
			if err != nil {
				t.Fatal(err)
			}
			original := filepath.Join(live.Name(), rel)
			history := map[string]map[string][32]byte{}
			for i, base := range []string{"earlier", filepath.Join("recent", "state")} {
				path := filepath.Join(root, base, rel)
				if err = os.MkdirAll(path, 0700); err != nil {
					t.Fatal(err)
				}
				if err = os.CopyFS(path, os.DirFS(original)); err != nil {
					t.Fatal(err)
				}
				history[path] = backupHashes(t, path)
				if i == 0 {
					if err = s.SaveBranch(doc("later private edit")); err != nil {
						t.Fatal(err)
					}
					if err = profile.Exchange(c, local, initial, protectionRead(s), workspacestore.PublishNewFile); err != nil {
						t.Fatal(err)
					}
				}
			}
			neighbor := filepath.Join(root, "recent", "state", "projects", strings.Repeat("a", 64))
			if err = os.MkdirAll(neighbor, 0700); err != nil {
				t.Fatal(err)
			}
			neighbor = filepath.Join(neighbor, "main-"+s.Lineage())
			if err = os.WriteFile(neighbor, []byte("different project"), 0600); err != nil {
				t.Fatal(err)
			}
			// Snapshot creation time must survive sealing, even when both
			// bootstrap files have identical timestamps and encryption runs today.
			epoch := time.Date(2025, 1, 1, 0, 0, 0, 0, time.UTC)
			for i, label := range []string{"earlier", "recent"} {
				date := epoch.Add(time.Duration(i) * 24 * time.Hour)
				if err = os.Chtimes(filepath.Join(root, label), date, date); err != nil {
					t.Fatal(err)
				}
			}
			checkCatalog := func(lineage string, encrypted bool) {
				t.Helper()
				p := profile
				p.Lineage = lineage
				list, err := p.Backups(t.Context(), c, false, nil)
				if err != nil || len(list.Items) != 2 || list.Limit != 3 {
					t.Fatal(list, err)
				}
				for i, item := range list.Items {
					want := epoch.Add(time.Duration(1-i) * 24 * time.Hour).UnixMilli()
					if item.Created != want || item.Kind != "maintenance" || item.Encrypted != encrypted {
						t.Fatal("wrong maintenance metadata", item)
					}
				}
			}
			checkCatalog(s.Lineage(), false)
			before, err := profile.Manifest(c)
			if err != nil || len(before.Files) <= len(initial.Files) {
				t.Fatal("need different backup generations", err)
			}
			const pass = "archive password for tests"
			stage, err := s.PrepareProtection(pass)
			if err != nil {
				t.Fatal(err)
			}
			defer stage.Close()
			next := stage.Staged()
			protect := func() error {
				mode, e := profile.ProtectWithBackups(c, before, filepath.Dir(next.Path()), next.Lineage(), protectionRead(next), next.Key(), nil, syncclient.BackupPolicy{Mode: "managed", Count: 2})
				if e == nil && mode != "managed" {
					t.Fatal(mode)
				}
				return e
			}
			if err = profile.Protect(c, before, filepath.Dir(next.Path()), next.Lineage(), protectionRead(next)); !errors.Is(err, syncclient.ErrServerBackups) {
				t.Fatal("missing recipient accepted", err)
			}
			// Incomplete snapshots prevent even the live project from switching.
			broken := filepath.Join(root, "recent", "state", rel, "unexpected-file")
			if err = os.WriteFile(broken, []byte("keep me"), 0600); err != nil {
				t.Fatal(err)
			}
			if err = protect(); !errors.Is(err, syncclient.ErrServerBackups) {
				t.Fatal("malformed backup ignored", err)
			}
			if err = os.Remove(broken); err != nil {
				t.Fatal(err)
			}
			if state, err := profile.Manifest(c); err != nil || state.Lineage != before.Lineage {
				t.Fatal("live store changed before backups were ready", err)
			}
			for path, want := range history {
				compareSnapshot(t, path, want)
			}
			if err = protect(); err != nil {
				t.Fatal(err)
			}
			state, err := profile.Manifest(c)
			if err != nil || state.Lineage != next.Lineage() {
				t.Fatal("not protected", err)
			}
			checkCatalog(next.Lineage(), true)
			if data, err := os.ReadFile(neighbor); err != nil || string(data) != "different project" {
				t.Fatal("touched another project")
			}
			for path, want := range history {
				file := filepath.Join(path, projectbackup.Archive)
				if contents, err := os.ReadDir(path); err != nil || len(contents) != 1 || contents[0].Name() != projectbackup.Archive {
					t.Fatal("leftovers", contents, err)
				}
				data, err := os.ReadFile(file)
				if err != nil || bytes.Contains(data, []byte("private history")) || bytes.Contains(data, []byte(pass)) {
					t.Fatal("plaintext archive", err)
				}
				dest := filepath.Join(t.TempDir(), "restore")
				args := []string{"-restore-backup", file, "-out", dest}
				var log bytes.Buffer
				if err = RunWithInput(args, strings.NewReader("wrong password"), &log, &log); err == nil {
					t.Fatal("accepted wrong password")
				}
				if _, err = os.Stat(dest); !errors.Is(err, fs.ErrNotExist) {
					t.Fatal("wrong password published a restore")
				}
				if err = RunWithInput(args, strings.NewReader(pass+"\r\n"), &log, &log); err != nil {
					t.Fatal(err)
				}
				compareSnapshot(t, dest, want)
				if err = RunWithInput(args, strings.NewReader(pass), &log, &log); err == nil {
					t.Fatal("overwrote a restore")
				}
				if strings.Contains(log.String(), pass) {
					t.Fatal("password logged")
				}
			}

			// Reconstruct the on-disk state of a crash after one published backup,
			// before any publication to the other. The old live copy must be held
			// until recovery has verified both archives.
			host.Close()
			catalog.close()
			h.projects = nil
			oldLive := filepath.Join(filepath.Dir(original), backupPrefix+dir)
			if err = os.Mkdir(oldLive, 0700); err != nil {
				t.Fatal(err)
			}
			if err = os.WriteFile(filepath.Join(oldLive, "main-"+s.Lineage()), []byte("old"), 0600); err != nil {
				t.Fatal(err)
			}
			backups := catalog.backups
			pub, err := backupvault.Public(next.Key())
			if err != nil {
				t.Fatal(err)
			}
			main, err := os.ReadFile(filepath.Join(original, "main-"+next.Lineage()))
			if err != nil {
				t.Fatal(err)
			}
			salt, err := protectwire.EnvelopeSalt(bytes.NewReader(main), int64(len(main)), true)
			if err != nil {
				t.Fatal(err)
			}
			for path := range history {
				file := filepath.Join(path, projectbackup.Archive)
				dest := filepath.Join(t.TempDir(), "restore")
				if err = projectbackup.Restore(file, dest, pass); err != nil {
					t.Fatal(err)
				}
				if err = os.Remove(file); err != nil {
					t.Fatal(err)
				}
				if err = os.CopyFS(path, os.DirFS(dest)); err != nil {
					t.Fatal(err)
				}
			}
			plans, err := backups.prepare(dir, s.Lineage(), pub, salt, nil)
			if err != nil || len(plans.plans) != 2 {
				t.Fatal(err)
			}
			if err = plans.journal(live, filepath.ToSlash(rel)); err != nil {
				t.Fatal(err)
			}
			if err = plans.plans[0].Commit(); err != nil {
				t.Fatal(err)
			}
			plans.close()
			if bad, e := openProjectCatalog(live); e == nil {
				bad.close()
				t.Fatal("accepted missing backup root during interrupted retirement")
			}
			if _, e := os.Stat(oldLive); e != nil {
				t.Fatal("lost rollback data")
			}
			h.projects, err = openProjectCatalogWithBackups(live, root)
			if err != nil {
				t.Fatal(err)
			}
			for _, name := range []string{oldLive, filepath.Join(original, pendingBackups)} {
				if _, e := os.Stat(name); !errors.Is(e, fs.ErrNotExist) {
					t.Fatal("incomplete cleanup", name, e)
				}
			}
			for path, want := range history {
				dest := filepath.Join(t.TempDir(), "after-recovery")
				if err = projectbackup.Restore(filepath.Join(path, projectbackup.Archive), dest, pass); err != nil {
					t.Fatal(err)
				}
				compareSnapshot(t, dest, want)
			}
		})
	}
}

func compareSnapshot(t *testing.T, path string, want map[string][32]byte) {
	t.Helper()
	got := backupHashes(t, path)
	if len(got) != len(want) {
		t.Fatal("different record count", len(got), len(want))
	}
	for key, hash := range want {
		if got[key] != hash {
			t.Fatal("different recovered record", key)
		}
	}
}

func TestBackupRootAndPolicy(t *testing.T) {
	data := testRoot(t)
	if _, err := openBackups(data, data.Name()); err == nil {
		t.Fatal("allowed live data as backup directory")
	}
	dir := t.TempDir()
	if err := os.Chmod(dir, 0700); err != nil {
		t.Fatal(err)
	}
	b, err := openBackups(data, dir)
	if err != nil {
		t.Fatal(err)
	}
	h := http.Header{}
	h.Set("X-Videron-Protection", protectwire.Version)
	h.Set("X-Videron-Backups", "none")
	if _, err = b.publicKey(h); err == nil {
		t.Fatal("downgrade accepted")
	}
	h.Set("X-Videron-Backups", "managed")
	h.Set("X-Videron-Backup-Key", "not-a-recipient")
	if _, err = b.publicKey(h); err == nil {
		t.Fatal("invalid key accepted")
	}
	if err = os.Symlink(data.Name(), filepath.Join(dir, "reparse")); err == nil {
		if _, err = b.directories("space"); err == nil {
			t.Fatal("followed symlink")
		}
	}
}
