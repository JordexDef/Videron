package workspacestore

import (
	"archive/tar"
	"bytes"
	"context"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"videron/internal/backupvault"
	"videron/internal/vault"
)

func serverSnapshot(t *testing.T, s *Session, main []byte, edit func(string, []byte) []byte, metadata ...string) []byte {
	t.Helper()
	var buf bytes.Buffer
	w := tar.NewWriter(&buf)
	add := func(name string, data []byte) {
		if edit != nil {
			data = edit(name, data)
			if data == nil {
				return
			}
		}
		h := &tar.Header{Format: tar.FormatUSTAR, Name: name, Mode: 0600, Typeflag: tar.TypeReg, Size: int64(len(data))}
		if err := w.WriteHeader(h); err != nil {
			t.Fatal(err)
		}
		if _, err := w.Write(data); err != nil {
			t.Fatal(err)
		}
	}
	records, err := projectRecords(s)
	if err != nil {
		t.Fatal(err)
	}
	for i := len(records) - 1; i >= 0; i-- {
		kind, id := recordParts(records[i])
		data, err := s.TransferRecord(s.Lineage(), kind, id)
		if err != nil {
			t.Fatal(err)
		}
		add(kind+"-"+id+".json", data)
	}
	// Only historical maintenance archives should need server metadata.
	for _, field := range metadata {
		add(field, []byte("server label"))
	}
	add("main-"+s.Lineage(), main)
	if err = w.Close(); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

func sealSnapshot(t *testing.T, s *Session, lineage string, data []byte) []byte {
	t.Helper()
	pub, err := backupvault.Public(s.key)
	if err != nil {
		t.Fatal(err)
	}
	env, err := vault.ParseEnvelope(readHistoryFile(t, s.Path()), Format)
	if err != nil {
		t.Fatal(err)
	}
	var out bytes.Buffer
	_, forget, err := backupvault.Seal(&out, bytes.NewReader(data), pub, env.Salt, lineage)
	if err != nil {
		t.Fatal(err)
	}
	defer forget()
	return out.Bytes()
}

func checkCiphertext(t *testing.T, root string) {
	t.Helper()
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		raw, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		if bytes.Contains(raw, []byte("private-")) || bytes.Contains(raw, []byte("test space")) {
			t.Fatalf("plaintext in %s", path)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

func TestRestoreServerBackupForksLatestHistory(t *testing.T) {
	for _, kind := range []string{"plain", "encrypted", "vdb"} {
		t.Run(kind, func(t *testing.T) {
			store := historyStore(t)
			password := ""
			if kind == "encrypted" {
				password = historyPassword
			}
			s := createHistorySession(t, store, t.TempDir(), historyDoc("private-before", "private-stable"), password)
			lineage, err := s.EnsureLineage()
			if err != nil {
				t.Fatal(err)
			}
			bootstrap := readHistoryFile(t, s.Path())
			attachment := strings.Repeat("private-attachment", 4096)
			if err = s.SaveBranch(historyDoc("private-after", attachment)); err != nil {
				t.Fatal(err)
			}
			var metadata []string
			if kind == "vdb" {
				metadata = []string{"name", ".protected"}
			}
			archive := serverSnapshot(t, s, bootstrap, nil, metadata...)
			format := "tar"
			if kind == "vdb" {
				mustProtect(t, s, func() (*Protection, error) { return s.PrepareProtection(historyPassword) })
				archive = sealSnapshot(t, s, lineage, archive)
				format = "vdb"
				password = historyPassword
			}
			if err = s.SaveBranch(historyDoc("private-later", "private-latest")); err != nil {
				t.Fatal(err)
			}
			before := readHistoryFile(t, s.Path())
			originalHead := s.Head()
			dst := t.TempDir()
			source := s.BackupSource()
			copySession, err := source.RestoreServerBackup(dst, "private-restored", format, bytes.NewReader(archive))
			source.Key().Forget()
			if err != nil {
				t.Fatal(err)
			}
			defer copySession.Key().Forget()
			if copySession.Lineage() == s.Lineage() || copySession.Lineage() == lineage || !strings.Contains(copySession.Payload(), "private-restored") {
				t.Fatal("snapshot did not get independent name and lineage")
			}
			wantHistoryDoc(t, copySession.Payload(), "private-after", attachment)
			if len(copySession.sync.parents) != 3 {
				t.Fatal("missing history", len(copySession.sync.parents))
			}
			if u, err := copySession.Poll(true, ""); err != nil || u.Token != "" {
				t.Fatal("unexpected pending changes", err)
			}
			if password != "" {
				checkCiphertext(t, dst)
				if _, _, err = store.Open(dst, "", nil); !errors.Is(err, vault.ErrLocked) {
					t.Fatal("unlocked restore", err)
				}
			}
			reopened, data, err := store.Open(dst, password, nil)
			if err != nil {
				t.Fatal(err)
			}
			defer reopened.Key().Forget()
			wantHistoryDoc(t, data, "private-after", attachment)
			if err = reopened.SaveBranch(historyDoc("private-change", "private-change-y")); err != nil {
				t.Fatal(err)
			}
			wantHistoryDoc(t, s.Payload(), "private-later", "private-latest")
			if !bytes.Equal(before, readHistoryFile(t, s.Path())) || originalHead != s.Head() {
				t.Fatal("original workspace changed")
			}
		})
	}
}

func TestRestoreServerBackupRetainsBothConflictingBranches(t *testing.T) {
	s, peer := protectionFixture(t)
	main := readHistoryFile(t, s.Path())
	if err := s.SaveBranch(historyDoc("one", "original-y")); err != nil {
		t.Fatal(err)
	}
	if err := peer.SaveBranch(historyDoc("two", "original-y")); err != nil {
		t.Fatal(err)
	}
	deliverHistory(t, filepath.Dir(peer.Path()), filepath.Dir(s.Path()), false)
	archive := serverSnapshot(t, s, main, nil)
	restored, err := s.RestoreServerBackup(t.TempDir(), "copy", "tar", bytes.NewReader(archive))
	if err != nil {
		t.Fatal(err)
	}
	u, err := restored.Poll(true, "")
	if err != nil || u.Token == "" {
		t.Fatal("branch was lost", err)
	}
	wantHistoryDoc(t, u.Base, "original-x", "original-y")
	got := historyTitles(restored.Payload())[0] + historyTitles(u.Remote)[0]
	if got != "onetwo" && got != "twoone" {
		t.Fatal("incorrect branch tips", got)
	}
}

func TestRestoreServerBackupRejectsCorruptOrUnrelated(t *testing.T) {
	s, peer := protectionFixture(t)
	main := readHistoryFile(t, s.Path())
	previous := s.Lineage()
	if err := s.SaveBranch(historyDoc("private-secret", "original-y")); err != nil {
		t.Fatal(err)
	}
	check := func(format string, data []byte) {
		t.Helper()
		dst := t.TempDir()
		if _, err := s.RestoreServerBackup(dst, "copy", format, bytes.NewReader(data)); err == nil {
			t.Fatal("invalid snapshot accepted")
		}
		if _, err := os.Stat(filepath.Join(dst, Filename)); !os.IsNotExist(err) {
			t.Fatal("partial restore published", err)
		}
	}
	plain := serverSnapshot(t, s, main, nil)
	check("bad", plain)
	check("tar", plain[:len(plain)-512])
	check("tar", append(bytes.Clone(plain), 1))
	check("tar", serverSnapshot(t, s, main, func(name string, b []byte) []byte {
		if strings.HasPrefix(name, "objects-") {
			b[len(b)-1] ^= 1
		}
		return b
	}))
	check("tar", serverSnapshot(t, s, main, func(name string, b []byte) []byte {
		if strings.HasPrefix(name, "objects-") && bytes.Contains(b, []byte("private-secret")) {
			return nil
		}
		return b
	}))
	check("tar", serverSnapshot(t, s, bytes.Replace(main, []byte("original-x"), []byte("invalid-x"), 1), nil))
	if _, err := s.RestoreServerBackup(filepath.Dir(peer.Path()), "copy", "tar", bytes.NewReader(plain)); !errors.Is(err, ErrExists) {
		t.Fatal("restore allowed nonempty target", err)
	}
	mustProtect(t, s, func() (*Protection, error) { return s.PrepareProtection(historyPassword) })
	check("tar", plain)
	downgrade, err := s.store.encodeTrackedSpace(s.Payload(), s.sync.meta, nil)
	if err != nil {
		t.Fatal(err)
	}
	check("tar", serverSnapshot(t, s, downgrade, nil))
	vdb := sealSnapshot(t, s, previous, plain)
	check("vdb", vdb[:len(vdb)-1])
	vdb[len(vdb)-1] ^= 1
	check("vdb", vdb)
	unrelated := createHistorySession(t, s.store, t.TempDir(), historyDoc("other-project", "other-secret"), "")
	other := serverSnapshot(t, unrelated, readHistoryFile(t, unrelated.Path()), nil)
	check("vdb", sealSnapshot(t, s, unrelated.Lineage(), other))
}

func TestRestoreBootstrapWithoutHistory(t *testing.T) {
	s := createHistorySession(t, historyStore(t), t.TempDir(), historyDoc("private-first", "private-last"), "")
	data := serverSnapshot(t, s, readHistoryFile(t, s.Path()), nil)
	dst, err := s.RestoreServerBackup(t.TempDir(), "recovered", "tar", bytes.NewReader(data))
	if err != nil {
		t.Fatal(err)
	}
	wantHistoryDoc(t, dst.Payload(), "private-first", "private-last")
}

func TestRestoreScratchSealed(t *testing.T) {
	s := createHistorySession(t, historyStore(t), t.TempDir(), historyDoc("private-first", "private-last"), historyPassword)
	file, err := os.CreateTemp(t.TempDir(), ".restore-*")
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	a := restoreArchive{ctx: t.Context(), file: file, key: s.key, entries: map[string]restoreEntry{}}
	data := []byte("private-secret")
	id := hexID(data)
	if err = a.stage("objects", id, data); err != nil {
		t.Fatal(err)
	}
	if _, err = file.Seek(0, io.SeekStart); err != nil {
		t.Fatal(err)
	}
	if raw, err := io.ReadAll(file); err != nil || bytes.Contains(raw, data) {
		t.Fatal("plaintext scratch", err)
	}
	if raw, err := a.read("objects", id); err != nil || !bytes.Equal(raw, data) {
		t.Fatal("bad scratch record", err)
	}
}

type cancelAtEOF struct {
	src    io.Reader
	cancel context.CancelFunc
}

func (r cancelAtEOF) Read(p []byte) (int, error) {
	n, err := r.src.Read(p)
	if err == io.EOF {
		r.cancel()
	}
	return n, err
}

func TestRestoreCancelledAfterDownload(t *testing.T) {
	s := createHistorySession(t, historyStore(t), t.TempDir(), historyDoc("private-first", "private-last"), historyPassword)
	if _, err := s.EnsureLineage(); err != nil {
		t.Fatal(err)
	}
	data := serverSnapshot(t, s, readHistoryFile(t, s.Path()), nil)
	ctx, cancel := context.WithCancel(t.Context())
	defer cancel()
	dst := t.TempDir()
	src := cancelAtEOF{bytes.NewReader(data), cancel}
	if _, err := s.RestoreServerBackupContext(ctx, dst, "copy", "tar", src); !errors.Is(err, context.Canceled) {
		t.Fatal("expected cancelled operation", err)
	}
	if entries, err := os.ReadDir(dst); err != nil || len(entries) != 0 {
		t.Fatal("published partial workspace or leaked scratch", entries, err)
	}
	if !s.Key().Verify(historyPassword) {
		t.Fatal("cancelled restore modified original session")
	}
}
