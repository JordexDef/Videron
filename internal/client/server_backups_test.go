package client

import (
	"errors"
	"strings"
	"testing"

	"videron/internal/syncclient"
	"videron/internal/syncworkspace"
)

func TestServerBackupsRestoreIsolatedBeforeAndAfterProtection(t *testing.T) {
	a, _ := testStore(t)
	server := startPasswordTestService(t, "test login for snapshot restore")
	dir := t.TempDir()
	const old, fresh, second = "text before snapshot", "current working copy", "unchanged note"
	if err := a.CreateFolderSpace(dir, syncDoc(old, second), ""); err != nil {
		t.Fatal(err)
	}
	if err := a.ConnectSpaceServer(dir, server.Code); err != nil {
		t.Fatal(err)
	}
	catalog, err := a.ServerBackups(dir)
	if err != nil || catalog.Limit != 3 || len(catalog.Items) != 0 {
		t.Fatal(catalog, err)
	}
	first, err := a.CreateServerBackup(dir, catalog.Revision)
	if err != nil || len(first.Items) != 1 || first.Items[0].Encrypted || first.Items[0].Kind != "manual" {
		t.Fatal(first, err)
	}
	id := first.Items[0].ID
	if _, err = a.SetServerBackupLimit(dir, 1, catalog.Revision); !errors.Is(err, syncclient.ErrChanged) {
		t.Fatal("stale policy", err)
	}
	if _, err = a.CreateServerBackup(dir, catalog.Revision); !errors.Is(err, syncclient.ErrChanged) {
		t.Fatal("stale capture", err)
	}
	if err = a.SaveFolderBranch(dir, syncDoc(fresh, second)); err != nil {
		t.Fatal(err)
	}
	if _, err = a.SyncSpaceServer(dir); err != nil {
		t.Fatal(err)
	}
	check := func(id, name, value string, encrypted bool) {
		t.Helper()
		copy, err := a.RestoreServerBackup(dir, id, name)
		if err != nil || copy.Folder == "" || copy.Folder == dir || copy.Encrypted != encrypted || !strings.Contains(copy.Raw, name) {
			t.Fatal("bad restore", err)
		}
		sameDoc(t, copy.Raw, value, second)
		if p, err := syncworkspace.LoadProfile(copy.Folder); err != nil || p != nil {
			t.Fatal("restored copy has a connection", err)
		}
		a.CloseFolderSpace(copy.Folder)
		password := ""
		if encrypted {
			if _, err = a.OpenFolderSpace(copy.Folder, "wrong password"); err == nil {
				t.Fatal("missing password protection")
			}
			password = testPass
		}
		raw, err := a.OpenFolderSpace(copy.Folder, password)
		if err != nil {
			t.Fatal(err)
		}
		sameDoc(t, raw, value, second)
		if err = a.SaveFolderBranch(copy.Folder, syncDoc("only in restored copy", second)); err != nil {
			t.Fatal(err)
		}
		a.CloseFolderSpace(copy.Folder)
	}
	check(id, "First restore", old, false)
	policy, err := a.ServerBackupPolicy(dir)
	if err != nil || policy.Mode != "managed" || policy.Count != 1 {
		t.Fatal(policy, err)
	}
	head, err := a.FolderPatchRevision(dir)
	if err != nil {
		t.Fatal(err)
	}
	if _, err = a.ProtectFolderSpace(dir, testPass, head, true, false, policy); err != nil {
		t.Fatal(err)
	}
	protected, err := a.ServerBackups(dir)
	if err != nil || len(protected.Items) != 1 || protected.Items[0].ID != id || !protected.Items[0].Encrypted {
		t.Fatal(protected, err)
	}
	check(id, "Sealed restore", old, true)
	latest, err := a.CreateServerBackup(dir, protected.Revision)
	if err != nil || len(latest.Items) != 2 || !latest.Items[0].Encrypted || latest.Items[0].ID == id {
		t.Fatal(latest, err)
	}
	check(latest.Items[0].ID, "New restore", fresh, true)
	kept, err := a.SetServerBackupLimit(dir, 1, latest.Revision)
	if err != nil || len(kept.Items) != 1 || kept.Limit != 1 || kept.Items[0].ID == id {
		t.Fatal(kept, err)
	}
	if _, err = a.RestoreServerBackup(dir, id, "Expired"); !errors.Is(err, syncclient.ErrBackupMissing) {
		t.Fatal(err)
	}
	a.CloseFolderSpace(dir)
	if _, err = a.RestoreServerBackup(dir, kept.Items[0].ID, "While locked"); err == nil {
		t.Fatal("restored despite lock")
	}
	raw, err := a.OpenFolderSpace(dir, testPass)
	if err != nil {
		t.Fatal(err)
	}
	sameDoc(t, raw, fresh, second)
}
