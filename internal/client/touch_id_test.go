package client

import (
	"errors"
	"testing"

	"videron/internal/foldersession"
	"videron/internal/vault"
)

func TestTouchIDKeyCanOpenOnlyItsNoteAndPreservesRemembering(t *testing.T) {
	a, _ := testStore(t)
	const id, space = "note-a", "personal"
	sealed, err := a.ProtectNote(id, originalNote, testPass)
	if err != nil {
		t.Fatal(err)
	}
	if secret, err := a.enrollmentKey("note", id, "", nextPass); secret != nil || !errors.Is(err, errPassword) {
		t.Fatalf("wrong password exported a key: %v", err)
	}
	secret, err := a.enrollmentKey("note", id, "", testPass)
	if err != nil {
		t.Fatal(err)
	}
	defer clear(secret)
	a.LockNote(id)
	readKey := func() *vault.Key {
		t.Helper()
		key, err := vault.ImportUnlockKey(secret)
		if err != nil {
			t.Fatal(err)
		}
		return key
	}
	if _, err := a.noteSession.UnlockForWithKey(space, "different-note", sealed, readKey(), 0, a.canUnlockNote); !errors.Is(err, errPassword) {
		t.Fatalf("same key accepted a different note ID: %v", err)
	}
	a.sessionLockPending.Store(true)
	if _, err := a.noteSession.UnlockForWithKey(space, id, sealed, readKey(), -1, a.canUnlockNote); !errors.Is(err, errLocked) {
		t.Fatalf("locked session granted note access: %v", err)
	}
	a.sessionLockPending.Store(false)
	result, err := a.noteSession.UnlockForWithKey(space, id, sealed, readKey(), -1, a.canUnlockNote)
	if err != nil || !result.Remembered || result.Plain != originalNote {
		t.Fatalf("device key could not open a remembered session: %v", err)
	}
	a.CloseNoteEditor(id)
	if _, err := a.ResumeNote(space, id, sealed); err != nil {
		t.Fatal(err)
	}
	newSealed, err := a.ProtectNote(id, originalNote, nextPass)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := a.noteSession.UnlockForWithKey(space, id, newSealed, readKey(), 0, a.canUnlockNote); !errors.Is(err, errPassword) {
		t.Fatalf("old biometric key still opens the rekeyed note: %v", err)
	}
}

func TestTouchIDFolderKeyOnlyOpensTheEncryptedWorkingCopy(t *testing.T) {
	a, _ := testStore(t)
	folder := t.TempDir()
	const plain = `{"name":"Private folder","notes":[],"areas":[]}`
	if err := a.CreateFolderSpace(folder, plain, testPass); err != nil {
		t.Fatal(err)
	}
	dir, err := foldersession.CanonicalFolder(folder)
	if err != nil {
		t.Fatal(err)
	}
	secret, err := a.enrollmentKey("folder", "", dir, testPass)
	if err != nil {
		t.Fatal(err)
	}
	defer clear(secret)
	a.CloseFolderSpace(folder)
	open := func(target string, authorized bool) (string, error) {
		key, err := vault.ImportUnlockKey(secret)
		if err != nil {
			return "", err
		}
		return a.folderSessions.OpenWithKey(workspaceStore, target, key, func() bool { return authorized })
	}
	if _, err := open(dir, false); !errors.Is(err, errLocked) || a.folderSessions.At(dir) != nil {
		t.Fatalf("revoked operation installed a folder session: %v", err)
	}
	if payload, err := open(dir, true); err != nil || payload != plain {
		t.Fatalf("device key could not open the folder: %v", err)
	}
	unencrypted := t.TempDir()
	if err := a.CreateFolderSpace(unencrypted, plain, ""); err != nil {
		t.Fatal(err)
	}
	if _, err := open(unencrypted, true); !errors.Is(err, errChanged) {
		t.Fatalf("device unlock accepted an unencrypted replacement: %v", err)
	}
}

func TestTouchIDCatalogKeyRoundTripRejectsPasswordChange(t *testing.T) {
	a, _ := testStore(t)
	plain := libraryPrefix + originalNote + librarySuffix
	if err := a.ProtectProject(plain, testPass); err != nil {
		t.Fatal(err)
	}
	secret, err := a.enrollmentKey("project", "", "", testPass)
	if err != nil {
		t.Fatal(err)
	}
	defer clear(secret)
	open := func() (string, error) {
		key, err := vault.ImportUnlockKey(secret)
		if err != nil {
			return "", err
		}
		return a.library.UnlockProjectWithKey(workspaceStore, key, a.revokeWorkspaceGrants)
	}
	if err := a.LockProject(); err != nil {
		t.Fatal(err)
	}
	if payload, err := open(); err != nil || payload != plain {
		t.Fatalf("device key could not open the project: %v", err)
	}
	if err := a.ChangeProjectPassword(plain, testPass, nextPass); err != nil {
		t.Fatal(err)
	}
	if err := a.LockProject(); err != nil {
		t.Fatal(err)
	}
	if _, err := open(); !errors.Is(err, errPassword) || a.library.Loaded() {
		t.Fatalf("stale key opened the rekeyed catalog: %v", err)
	}
}
