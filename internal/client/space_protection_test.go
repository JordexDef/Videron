package client

import (
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"videron/internal/syncclient"
	"videron/internal/syncworkspace"
)

func TestEditorHistoryFollowsFolderAliasThroughProtection(t *testing.T) {
	a, _ := testStore(t)
	dir := t.TempDir()
	alias := filepath.Join(t.TempDir(), "alias")
	if err := os.Symlink(dir, alias); err != nil {
		if runtime.GOOS == "windows" && errors.Is(err, os.ErrPermission) {
			t.Skip("creating directory symlinks requires permission")
		}
		t.Fatal(err)
	}
	if err := a.CreateFolderSpace(dir, spaceFixture, ""); err != nil {
		t.Fatal(err)
	}
	info, err := a.InspectSpaceFolder(dir)
	if err != nil {
		t.Fatal(err)
	}
	ref := EditorHistoryRef{Space: "space", Folder: alias, Note: "old", Kind: "text", Protection: "plain"}
	if err := a.StoreEditorHistory(ref, "undo edit"); err != nil {
		t.Fatal(err)
	}
	head, err := a.FolderPatchRevision(info.Folder)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := a.ProtectFolderSpace(info.Folder, testPass, head, false, false, syncclient.BackupPolicy{}); err != nil {
		t.Fatal(err)
	}
	for _, path := range []string{alias, info.Folder} {
		ref.Folder, ref.Protection = path, "plain"
		if _, err := a.ReadEditorHistory(ref); !errors.Is(err, errLocked) {
			t.Fatal("stale plaintext undo access", err)
		}
		if err := a.StoreEditorHistory(ref, "overwrite"); !errors.Is(err, errLocked) {
			t.Fatal("stale plaintext undo write", err)
		}
		ref.Protection = "folder"
		if got, err := a.ReadEditorHistory(ref); err != nil || got != "undo edit" {
			t.Fatal("missing protected history", err)
		}
	}
}

func TestDeviceUpgradeAndDisconnectedCopyRejoinAfterProtection(t *testing.T) {
	a, _ := testStore(t)
	b := new(App)
	if _, err := b.Load(); err != nil {
		t.Fatal(err)
	}
	const login = "local test login for device upgrade"
	server := startPasswordTestService(t, login)
	one, two := t.TempDir(), t.TempDir()
	if err := a.CreateFolderSpace(one, syncDoc("before protection", "unchanged"), ""); err != nil {
		t.Fatal(err)
	}
	if err := a.ConnectSpaceServer(one, server.Code); err != nil {
		t.Fatal(err)
	}
	if err := b.JoinSpaceServer(server.Code, two); err != nil {
		t.Fatal(err)
	}
	if _, err := b.OpenFolderSpace(two, ""); err != nil {
		t.Fatal(err)
	}
	if _, err := a.ListSyncDevices(one); !errors.Is(err, syncclient.ErrDeviceRelogin) {
		t.Fatalf("shared grant: %v", err)
	}
	if mode, err := a.ServerBackupPolicy(one); err != nil || mode != (syncclient.BackupPolicy{Mode: "none"}) {
		t.Fatal("an existing shared login could not check the backup policy", mode, err)
	}
	if err := a.RegisterSyncDevice(one, login); err != nil {
		t.Fatal(err)
	}
	devices, err := b.ListSyncDevices(two)
	if err != nil {
		t.Fatal("other local working copy did not upgrade", err)
	}
	var old, me string
	for _, d := range devices {
		if d.Legacy {
			old = d.ID
		}
		if d.Current {
			me = d.ID
		}
	}
	if me == "" || old == "" {
		t.Fatal("expected current device and legacy access")
	}
	if err = a.RevokeSyncDevice(one, me); !errors.Is(err, syncclient.ErrDeviceCurrent) {
		t.Fatal(err)
	}
	if err = a.RevokeSyncDevice(one, old); err != nil {
		t.Fatal(err)
	}
	if _, err = b.SyncSpaceServer(two); err != nil {
		t.Fatal(err)
	}
	if err = b.DisconnectSpaceServer(two); err != nil {
		t.Fatal(err)
	}
	if err = b.SaveFolderBranch(two, syncDoc("before protection", "offline branch")); err != nil {
		t.Fatal(err)
	}
	b.CloseFolderSpace(two)
	head, err := a.FolderPatchRevision(one)
	if err != nil {
		t.Fatal(err)
	}
	ref := EditorHistoryRef{Space: "test", Folder: one, Note: "old", Kind: "text", Protection: "plain"}
	if err = a.StoreEditorHistory(ref, "undo edit"); err != nil {
		t.Fatal(err)
	}
	policy, err := a.ServerBackupPolicy(one)
	if err != nil || policy != (syncclient.BackupPolicy{Mode: "none"}) {
		t.Fatal("server backup policy", policy, err)
	}
	if _, err = a.ProtectFolderSpace(one, testPass, head, true, false, syncclient.BackupPolicy{}); !errors.Is(err, syncclient.ErrBackupPolicyChanged) {
		t.Fatal("missing policy confirmation", err)
	}
	if result, err := a.ProtectFolderSpace(one, testPass, head, true, false, policy); err != nil || result.ServerBackups != policy.Mode {
		t.Fatal(err)
	}
	if _, err = a.ReadEditorHistory(ref); !errors.Is(err, errLocked) {
		t.Fatal("stale plaintext undo access", err)
	}
	if err = a.StoreEditorHistory(ref, "obsolete edit"); !errors.Is(err, errLocked) {
		t.Fatal("stale plaintext undo writer", err)
	}
	ref.Protection = "folder"
	if got, err := a.ReadEditorHistory(ref); err != nil || got != "undo edit" {
		t.Fatal("undo checkpoint did not survive protection", err)
	}
	verified, err := b.VerifySyncServer(server.Addr, login)
	if err != nil {
		t.Fatal(err)
	}
	if matches, err := b.MatchingServerFolders(verified.Ticket, []string{two}); err != nil || len(matches) != 1 {
		t.Fatal("missing pre-encryption working copy", err)
	}
	if err = b.JoinSpaceServer(verified.Ticket, two); err != nil {
		t.Fatal(err)
	}
	if _, err = b.OpenFolderSpace(two, ""); err != nil {
		t.Fatal(err)
	}
	if _, err = b.SyncSpaceServer(two); !errors.Is(err, syncworkspace.ErrProtectionChanged) {
		t.Fatal(err)
	}
	head, err = b.FolderPatchRevision(two)
	if err != nil {
		t.Fatal(err)
	}
	if _, err = b.ProtectFolderSpace(two, testPass, head, true, true, syncclient.BackupPolicy{}); err != nil {
		t.Fatal(err)
	}
	if _, err = b.SyncSpaceServer(two); err != nil {
		t.Fatal(err)
	}
	b.CloseFolderSpace(two)
	if _, err = b.OpenFolderSpace(two, ""); err == nil {
		t.Fatal("opened encrypted copy without its key")
	}
	if raw, err := b.OpenFolderSpace(two, testPass); err != nil || !strings.Contains(raw, "offline branch") {
		t.Fatal("lost edits on rejoin", err)
	}
}
