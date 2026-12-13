package workspacestore

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"videron/internal/vault"
)

func mustProtect(t *testing.T, s *Session, prepare func() (*Protection, error)) {
	t.Helper()
	err := WithWriteLock(s.Path(), func() error {
		p, err := prepare()
		if err != nil {
			return err
		}
		defer p.Close()
		if err = p.Commit(); err != nil {
			return err
		}
		if !p.Committed() {
			t.Fatal("commit did not transfer key ownership")
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(s.Key().Forget)
}

func protectionFixture(t *testing.T) (*Session, *Session) {
	t.Helper()
	store := historyStore(t)
	dir, peer := t.TempDir(), t.TempDir()
	s := createHistorySession(t, store, dir, historyDoc("original-x", "original-y"), "")
	if _, err := s.EnsureLineage(); err != nil {
		t.Fatal(err)
	}
	deliverHistory(t, dir, peer, true)
	other, _, err := store.Open(peer, "", nil)
	if err != nil {
		t.Fatal(err)
	}
	return s, other
}

func TestProtectionPreservesCompleteHistory(t *testing.T) {
	s, peer := protectionFixture(t)
	dir := filepath.Dir(s.Path())
	original := *s
	image := strings.Repeat("secret-attachment", 4096)
	if err := s.SaveBranch(historyDoc(image, "original-y")); err != nil {
		t.Fatal(err)
	}
	if err := peer.SaveBranch(historyDoc("original-x", "peer-changed")); err != nil {
		t.Fatal(err)
	}
	deliverHistory(t, filepath.Dir(peer.Path()), dir, false)
	u, err := s.Poll(true, "")
	if err != nil || u.Token == "" {
		t.Fatal(err, u.Token)
	}
	if err = s.CommitMerge(u.Token, historyDoc("x-current", "peer-changed")); err != nil {
		t.Fatal(err)
	}
	orphan := []byte(`{"value":"orphan-secret"}`)
	if _, err = s.putRecord("objects", orphan); err != nil {
		t.Fatal(err)
	}
	foreign := filepath.Join(s.graphPath(), "objects", "readme.txt")
	if err = os.WriteFile(foreign, []byte("keep"), 0600); err != nil {
		t.Fatal(err)
	}
	before, err := projectRecords(s)
	if err != nil {
		t.Fatal(err)
	}
	mustProtect(t, s, func() (*Protection, error) {
		p, err := s.PrepareProtection(historyPassword)
		if err != nil {
			return nil, err
		}
		if s.Key() != nil || p.Staged().Lineage() == s.Lineage() || p.Staged().Key() == nil {
			t.Fatal("source replaced early or staging identity unchanged")
		}
		if _, err := p.Staged().TransferRecord(p.Staged().Lineage(), "", ""); err != nil {
			t.Fatal(err)
		}
		return p, nil
	})
	left, err := projectRecords(&original)
	if err != nil || len(left) != 0 || string(readHistoryFile(t, foreign)) != "keep" {
		t.Fatal("incorrect source retirement", err, left)
	}
	if _, _, err = s.store.Open(dir, "", nil); !errors.Is(err, vault.ErrLocked) {
		t.Fatal(err)
	}
	if _, _, err = s.store.Open(dir, "wrong passphrase", nil); !errors.Is(err, vault.ErrPassword) {
		t.Fatal(err)
	}
	reopened, data, err := s.store.Open(dir, historyPassword, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer reopened.Key().Forget()
	wantHistoryDoc(t, data, "x-current", "peer-changed")
	files, err := projectRecords(reopened)
	if err != nil || len(files) != len(before)+1 {
		t.Fatal("incomplete records after migration", len(files), len(before), err)
	}
	seen := map[string]bool{}
	for _, file := range files {
		if slices.Contains(before, file) {
			t.Fatal("plaintext ID reused")
		}
		raw := readHistoryFile(t, filepath.Join(reopened.graphPath(), file))
		if bytes.Contains(raw, []byte("secret")) || bytes.Contains(raw, []byte("original-x")) ||
			bytes.Contains(raw, []byte(original.Lineage())) {
			t.Fatal("plaintext found in encrypted archive")
		}
		kind, id := recordParts(file)
		if kind == "revisions" {
			r, err := reopened.readRevision(id)
			if err != nil {
				t.Fatal(err)
			}
			content, err := reopened.materialize(r)
			if err != nil {
				t.Fatal(err)
			}
			seen[content] = true
			if id == reopened.Head() && len(r.Parents) != 2 {
				t.Fatal("lost merge parent")
			}
		}
	}
	if len(seen) != 4 || !seen[historyDoc(image, "original-y")] ||
		!seen[historyDoc("original-x", "peer-changed")] || !seen[original.Payload()] {
		t.Fatal("historical contents changed")
	}
	if _, err := reopened.readRecord("objects", reopened.recordID("objects", orphan)); err != nil {
		t.Fatal("orphan was lost", err)
	}
	if err := reopened.SaveBranch(historyDoc("new save", "after migration")); err != nil {
		t.Fatal(err)
	}
}

func TestAdoptProtectionPreservesOfflineBranch(t *testing.T) {
	s, peer := protectionFixture(t)
	if err := s.SaveBranch(historyDoc("remote", "original-y")); err != nil {
		t.Fatal(err)
	}
	if err := peer.SaveBranch(historyDoc("original-x", "offline")); err != nil {
		t.Fatal(err)
	}
	mustProtect(t, s, func() (*Protection, error) { return s.PrepareProtection(historyPassword) })
	download := t.TempDir()
	deliverHistory(t, filepath.Dir(s.Path()), download, true)
	unrelated := createHistorySession(t, s.store, t.TempDir(), historyDoc("original-x", "original-y"), "")
	if _, err := unrelated.AdoptProtection(historyPassword, download); !errors.Is(err, ErrSpaceIdentity) {
		t.Fatal("accepted foreign project with matching contents", err)
	}
	if _, err := peer.AdoptProtection("wrong password", download); !errors.Is(err, vault.ErrPassword) {
		t.Fatal("adopted without password", err)
	}
	mustProtect(t, peer, func() (*Protection, error) { return peer.AdoptProtection(historyPassword, download) })
	wantHistoryDoc(t, peer.Payload(), "original-x", "offline")
	update, err := peer.Poll(true, "")
	if err != nil || update.Token == "" {
		t.Fatal(err, update.Token)
	}
	wantHistoryDoc(t, update.Base, "original-x", "original-y")
	wantHistoryDoc(t, update.Remote, "remote", "original-y")
	if err := peer.CommitMerge(update.Token, historyDoc("remote", "offline")); err != nil {
		t.Fatal(err)
	}
	deliverHistory(t, filepath.Dir(peer.Path()), filepath.Dir(s.Path()), false)
	update, err = s.Poll(true, "")
	if err != nil || update.Token == "" {
		t.Fatal(err, update.Token)
	}
	wantHistoryDoc(t, update.Remote, "remote", "offline")
}

func TestProtectionRejectsPartialOrDamagedArchives(t *testing.T) {
	for _, tc := range []string{"parent", "attachment", "corrupt", "late branch", "changed stage"} {
		t.Run(tc, func(t *testing.T) {
			s, peer := protectionFixture(t)
			dir := filepath.Dir(s.Path())
			parent := s.Head()
			if err := s.SaveBranch(historyDoc("work", "saved")); err != nil {
				t.Fatal(err)
			}
			main := readHistoryFile(t, s.Path())
			switch tc {
			case "parent":
				if err := os.Remove(filepath.Join(s.graphPath(), "revisions", parent+".json")); err != nil {
					t.Fatal(err)
				}
			case "attachment":
				if _, err := s.putRecord("objects", []byte(`{"text":["",""],"refs":["`+parent+`"],"size":3}`)); err != nil {
					t.Fatal(err)
				}
			case "corrupt":
				path := filepath.Join(s.graphPath(), "revisions", parent+".json")
				if err := os.WriteFile(path, []byte("{}"), 0600); err != nil {
					t.Fatal(err)
				}
			}
			p, err := s.PrepareProtection(historyPassword)
			if tc == "late branch" || tc == "changed stage" {
				if err != nil {
					t.Fatal(err)
				}
				defer p.Close()
				if tc == "late branch" {
					if err = peer.SaveBranch(historyDoc("peer", "changed")); err != nil {
						t.Fatal(err)
					}
					deliverHistory(t, filepath.Dir(peer.Path()), dir, false)
				} else {
					if err = os.WriteFile(filepath.Join(p.staged.graphPath(), p.after[0]), []byte("{}"), 0600); err != nil {
						t.Fatal(err)
					}
				}
				if err = p.Commit(); err == nil || p.Committed() {
					t.Fatal("committed altered archive")
				}
			} else if err == nil {
				p.Close()
				t.Fatal("ignored incomplete or damaged history")
			}
			if s.Key() != nil || !bytes.Equal(main, readHistoryFile(t, s.Path())) {
				t.Fatal("source changed on failure")
			}
		})
	}
}

func TestResumeProtectionAfterLostResponse(t *testing.T) {
	s, _ := protectionFixture(t)
	p, err := s.PrepareProtection(historyPassword)
	if err != nil {
		t.Fatal(err)
	}
	lineage := p.Staged().Lineage()
	p.Keep()
	p.Close()
	if _, err = s.ResumeProtection("wrong password", lineage); !errors.Is(err, vault.ErrPassword) {
		t.Fatal(err)
	}
	if err = s.SaveBranch(historyDoc("offline", "after timeout")); err != nil {
		t.Fatal(err)
	}
	mustProtect(t, s, func() (*Protection, error) { return s.ResumeProtection(historyPassword, lineage) })
	if s.Lineage() != lineage {
		t.Fatal("resumed with a new lineage")
	}
	wantHistoryDoc(t, s.Payload(), "offline", "after timeout")
	if _, err = os.Stat(s.protectionDir(lineage)); !errors.Is(err, os.ErrNotExist) {
		t.Fatal("stage not removed", err)
	}
}

func TestRetryProtectionCleanupOnlyWithCompleteGraph(t *testing.T) {
	s, old := protectionFixture(t)
	dir := filepath.Dir(s.Path())
	oldRecords, err := projectRecords(old)
	if err != nil {
		t.Fatal(err)
	}
	mustProtect(t, s, func() (*Protection, error) { return s.PrepareProtection(historyPassword) })
	after, err := projectRecords(s)
	if err != nil {
		t.Fatal(err)
	}
	// Recreate a crash after replacing main but before retiring the old graph.
	deliverHistory(t, filepath.Dir(old.Path()), dir, false)
	journal, err := s.writeProtectionCleanup(old.Lineage(), oldRecords, after)
	if err != nil {
		t.Fatal(err)
	}
	missing := filepath.Join(s.graphPath(), after[0])
	raw := readHistoryFile(t, missing)
	if err = os.Remove(missing); err != nil {
		t.Fatal(err)
	}
	if _, _, err = s.store.Open(dir, "", s.Key().Clone()); !errors.Is(err, ErrSyncPending) {
		t.Fatal("retired old archive without complete new graph", err)
	}
	old.path = s.Path()
	if stillThere, err := projectRecords(old); err != nil || !slices.Equal(stillThere, oldRecords) {
		t.Fatal(err, "old records were removed")
	}
	if err = os.WriteFile(missing, raw, 0600); err != nil {
		t.Fatal(err)
	}
	captured := filepath.Join(old.graphPath(), "objects", ".videron-removing-123.tmp")
	if err = os.Rename(filepath.Join(old.graphPath(), oldRecords[0]), captured); err != nil {
		t.Fatal(err)
	}
	neighbor := filepath.Join(old.graphPath(), "objects", ".videron-removing-456.tmp")
	if err = os.WriteFile(neighbor, []byte("unrelated"), 0600); err != nil {
		t.Fatal(err)
	}
	reopened, data, err := s.store.Open(dir, "", s.Key().Clone())
	if err != nil {
		t.Fatal(err)
	}
	defer reopened.Key().Forget()
	wantHistoryDoc(t, data, "original-x", "original-y")
	if left, err := projectRecords(old); err != nil || len(left) != 0 {
		t.Fatal("cleanup failed", err)
	}
	if _, err = os.Stat(journal); !errors.Is(err, os.ErrNotExist) {
		t.Fatal("stale journal", err)
	}
	if _, err = os.Stat(captured); !errors.Is(err, os.ErrNotExist) || string(readHistoryFile(t, neighbor)) != "unrelated" {
		t.Fatal("interrupted deletion did not recover safely", err)
	}
}
