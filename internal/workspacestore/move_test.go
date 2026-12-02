package workspacestore

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestDownloadFolderDoesNotIgnoreUserFiles(t *testing.T) {
	for _, test := range []struct {
		name string
		dir  bool
	}{
		{"notes.md", false}, {".notes", false}, {"desktop.ini", true},
		{DownloadStagePrefix + "backup", true}, {DownloadStagePrefix + "123", false},
	} {
		t.Run(test.name, func(t *testing.T) {
			base := t.TempDir()
			path := filepath.Join(base, test.name)
			var err error
			if test.dir {
				err = os.Mkdir(path, 0700)
			} else {
				err = os.WriteFile(path, nil, 0600)
			}
			if err != nil {
				t.Fatal(err)
			}
			if allowed, err := CanReceiveDownload(base); err != nil || allowed {
				t.Fatal("folder considered empty", allowed, err)
			}
		})
	}
}

func TestMoveWaitsForMissingCloudHistory(t *testing.T) {
	store := historyStore(t)
	from, to := t.TempDir(), t.TempDir()
	s := createHistorySession(t, store, from, historyDoc("initial", "second"), historyPassword)
	if err := s.SaveBranch(historyDoc(strings.Repeat("q", separateStringBytes+20), "second")); err != nil {
		t.Fatal(err)
	}
	profiles := t.TempDir()
	move := func() error {
		_, _, err := s.Move(to, filepath.Join(profiles, "old"), filepath.Join(profiles, "new"), func() error { return nil })
		return err
	}
	rev, err := s.readRevision(s.sync.meta.Head)
	if err != nil {
		t.Fatal(err)
	}
	note := rev.Lists["notes"][0]
	raw, err := s.readRecord("objects", note)
	if err != nil {
		t.Fatal(err)
	}
	var val archivedValue
	if json.Unmarshal(raw, &val) != nil || len(val.Refs) == 0 || len(rev.Parents) == 0 {
		t.Fatal("invalid attachment fixture")
	}
	pending := [][2]string{{"revisions", rev.Parents[0]}, {"objects", note}, {"objects", val.Refs[0]}}
	for _, missing := range pending {
		src := filepath.Join(s.graphPath(), missing[0], missing[1]+".json")
		late := filepath.Join(t.TempDir(), "late")
		if err := os.Rename(src, late); err != nil {
			t.Fatal(err)
		}
		if err := move(); !errors.Is(err, ErrSyncPending) {
			t.Fatal("incomplete history moved", err)
		}
		if err := s.verifyCurrent(); err != nil {
			t.Fatal("source main retired", err)
		}
		if entries, err := os.ReadDir(to); err != nil || len(entries) != 0 {
			t.Fatal("staged files left", err)
		}
		if err := os.Rename(late, src); err != nil {
			t.Fatal(err)
		}
	}
	metadata := filepath.Join(to, "desktop.ini")
	if err := os.WriteFile(metadata, []byte("folder view"), 0600); err != nil {
		t.Fatal(err)
	}
	if err = move(); err != nil {
		t.Fatal("retry after cloud delivery", err)
	}
	if raw, err := os.ReadFile(metadata); err != nil || string(raw) != "folder view" {
		t.Fatal("move overwrote destination folder settings", err)
	}
}
