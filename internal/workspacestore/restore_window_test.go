package workspacestore

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"videron/internal/projectbackup"
)

func TestRestoreWindowForksOnlyRetainedHistory(t *testing.T) {
	for _, encrypted := range []bool{false, true} {
		password := ""
		if encrypted {
			password = historyPassword
		}
		store := historyStore(t)
		s := createHistorySession(t, store, t.TempDir(), historyDoc("private-before", "private-stable"), password)
		lineage, err := s.EnsureLineage()
		if err != nil {
			t.Fatal(err)
		}
		root := s.Head()
		base, err := s.readRevision(root)
		if err != nil || len(base.Lists["notes"]) != 2 {
			t.Fatal("missing bootstrap notes", err)
		}
		obsolete := base.Lists["notes"][0]
		oldNote, err := s.readRecord("objects", obsolete)
		if err != nil {
			t.Fatal(err)
		}
		main := readHistoryFile(t, s.Path())
		if err := s.SaveBranch(historyDoc("private-middle", "private-stable")); err != nil {
			t.Fatal(err)
		}
		middle := s.Head()
		if err := s.SaveBranch(historyDoc("private-latest", "private-stable")); err != nil {
			t.Fatal(err)
		}
		window := projectbackup.HistoryWindow{Lineage: lineage, Version: strings.Repeat("a", 64), Retired: map[string][]string{root: {}}}
		snapshot := func(w projectbackup.HistoryWindow, skip string) []byte {
			t.Helper()
			raw, err := json.Marshal(w)
			if err != nil {
				t.Fatal(err)
			}
			return serverSnapshot(t, s, main, func(name string, data []byte) []byte {
				switch name {
				case projectbackup.Window:
					return raw
				case "objects-" + obsolete + ".json", "revisions-" + root + ".json", "revisions-" + skip + ".json":
					return nil
				default:
					return data
				}
			}, projectbackup.Window)
		}
		dst := t.TempDir()
		copySession, err := s.RestoreServerBackup(dst, "copy", "tar", bytes.NewReader(snapshot(window, "")))
		if err != nil {
			t.Fatal(err)
		}
		defer copySession.Key().Forget()
		if len(copySession.sync.parents) != 3 || copySession.Lineage() == lineage {
			t.Fatal("wrong number of retained revisions or copied server identity", len(copySession.sync.parents))
		}
		removed := copySession.recordID("objects", oldNote)
		if _, err := os.Stat(filepath.Join(copySession.graphPath(), "objects", removed+".json")); !os.IsNotExist(err) {
			t.Fatal("retired bootstrap content restored", err)
		}
		wantHistoryDoc(t, copySession.Payload(), "private-latest", "private-stable")
		if encrypted {
			checkCiphertext(t, dst)
		}
		reopened, data, err := store.Open(dst, password, nil)
		if err != nil {
			t.Fatal(err)
		}
		defer reopened.Key().Forget()
		wantHistoryDoc(t, data, "private-latest", "private-stable")
		if err := reopened.SaveBranch(historyDoc("private-change", "private-stable")); err != nil {
			t.Fatal(err)
		}
		if encrypted {
			continue
		}
		bad := func(w projectbackup.HistoryWindow, skip string) {
			t.Helper()
			dst := t.TempDir()
			if _, err := s.RestoreServerBackup(dst, "copy", "tar", bytes.NewReader(snapshot(w, skip))); err == nil {
				t.Fatal("malformed history accepted")
			}
			if _, err := os.Stat(filepath.Join(dst, Filename)); !os.IsNotExist(err) {
				t.Fatal("partial restore published")
			}
		}
		bad(window, middle)
		other := window
		other.Lineage = strings.Repeat("b", 64)
		bad(other, "")
		unrelated := strings.Repeat("d", 64)
		for _, invalid := range []map[string][]string{
			{root: {}, middle: {root}},             // overlapping live and retired revisions
			{root: {}, unrelated: {root}},          // unreferenced retired tip
			{root: {unrelated}, unrelated: {root}}, // cycle
			{root: {unrelated}, unrelated: {}},     // bootstrap parent mismatch
			{root: {unrelated}},                    // missing ancestor
			{root: nil},                            // null is not a canonical parent list
		} {
			other := window
			other.Retired = invalid
			bad(other, "")
		}
	}
}

func TestRestoreWindowMergeCanBeBackedUpAgain(t *testing.T) {
	s, peer := protectionFixture(t)
	root := s.Head()
	bootstrap := readHistoryFile(t, s.Path())
	if err := s.SaveBranch(historyDoc("left", "original-y")); err != nil {
		t.Fatal(err)
	}
	if err := peer.SaveBranch(historyDoc("original-x", "right")); err != nil {
		t.Fatal(err)
	}
	deliverHistory(t, filepath.Dir(peer.Path()), filepath.Dir(s.Path()), false)
	u, err := s.Poll(true, "")
	if err != nil || u.Token == "" {
		t.Fatal("missing merge", err)
	}
	if err := s.CommitMerge(u.Token, historyDoc("left", "right")); err != nil {
		t.Fatal(err)
	}
	window, err := json.Marshal(projectbackup.HistoryWindow{Lineage: s.Lineage(), Version: strings.Repeat("b", 64), Retired: map[string][]string{root: {}}})
	if err != nil {
		t.Fatal(err)
	}
	archive := serverSnapshot(t, s, bootstrap, func(name string, data []byte) []byte {
		if name == projectbackup.Window {
			return window
		}
		if name == "revisions-"+root+".json" {
			return nil
		}
		return data
	}, projectbackup.Window)
	for i := 0; i < 2; i++ {
		copySession, err := s.RestoreServerBackup(t.TempDir(), "copy", "tar", bytes.NewReader(archive))
		if err != nil {
			t.Fatal("restore", i, err)
		}
		wantHistoryDoc(t, copySession.Payload(), "left", "right")
		roots, merges := 0, 0
		for _, parents := range copySession.sync.parents {
			switch len(parents) {
			case 0:
				roots++
			case 2:
				merges++
			}
		}
		if roots != 2 || merges != 1 {
			t.Fatal("lost branch", roots, merges)
		}
		s = copySession
		archive = serverSnapshot(t, s, readHistoryFile(t, s.Path()), nil)
	}
}
