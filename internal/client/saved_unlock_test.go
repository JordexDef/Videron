package client

import (
	"bytes"
	"context"
	"errors"
	"strings"
	"testing"

	"videron/internal/savedunlock"
	"videron/internal/workspacestore"
)

func TestSavedUnlockRequiresOptInAndCanBeRevoked(t *testing.T) {
	a, _ := testStore(t)
	payload := libraryPrefix + originalNote + librarySuffix
	if err := a.ProtectProject(payload, testPass); err != nil {
		t.Fatal(err)
	}
	var stored []byte
	store := deviceUnlockStore{
		available: func() bool { return true },
		exists:    func(deviceUnlockTarget) bool { return stored != nil },
		store: func(_ context.Context, _ deviceUnlockTarget, key []byte) error {
			stored = bytes.Clone(key)
			return nil
		},
		load: func(context.Context, deviceUnlockTarget) ([]byte, error) {
			if stored == nil {
				return nil, savedunlock.ErrMissing
			}
			return bytes.Clone(stored), nil
		},
		delete: func(deviceUnlockTarget) error {
			clear(stored)
			stored = nil
			return nil
		},
		failed:      savedunlock.ErrFailed,
		unavailable: savedunlock.ErrUnavailable,
	}
	if status := store.status("project", "", ""); !status.Available || status.Enrolled {
		t.Fatalf("unexpected default status: %+v", status)
	}
	if _, err := a.unlockProjectWithDeviceKey(store); !errors.Is(err, savedunlock.ErrMissing) {
		t.Fatalf("opened without saving access: %v", err)
	}
	if err := a.enrollDeviceUnlock(store, "project", "", "", nextPass); !errors.Is(err, errPassword) || stored != nil {
		t.Fatalf("saved a key with the wrong password: %v", err)
	}
	if err := a.enrollDeviceUnlock(store, "project", "", "", testPass); err != nil || len(stored) != 48 {
		t.Fatalf("did not save the derived key: %v", err)
	}
	if err := a.LockProject(); err != nil {
		t.Fatal(err)
	}
	if open, err := a.unlockProjectWithDeviceKey(store); err != nil || open != payload {
		t.Fatalf("could not reopen with the saved key: %v", err)
	}
	if err := a.LockProject(); err != nil {
		t.Fatal(err)
	}
	interrupted := store
	interrupted.load = func(ctx context.Context, target deviceUnlockTarget) ([]byte, error) {
		a.deviceUnlockGeneration.Add(1)
		return store.load(ctx, target)
	}
	if _, err := a.unlockProjectWithDeviceKey(interrupted); !errors.Is(err, errLocked) || a.library.Loaded() {
		t.Fatalf("a pending saved-key read bypassed a newer lock: %v", err)
	}
	if err := a.forgetDeviceUnlock(store, "project", "", ""); err != nil {
		t.Fatal(err)
	}
	if _, err := a.unlockProjectWithDeviceKey(store); !errors.Is(err, savedunlock.ErrMissing) {
		t.Fatalf("saved key survived revocation: %v", err)
	}
	if open, err := a.UnlockProject(testPass); err != nil || open != payload {
		t.Fatalf("revoking saved access affected the password: %v", err)
	}
}

func TestPendingSessionLockBlocksPasswordAndDeviceUnlock(t *testing.T) {
	a, _ := testStore(t)
	folder := t.TempDir()
	if err := a.CreateFolderSpace(folder, spaceFixture, testPass); err != nil {
		t.Fatal(err)
	}
	a.CloseFolderSpace(folder)
	a.sessionLocked(context.Background())
	if payload, err := a.OpenFolderSpace(folder, testPass); payload != "" || !errors.Is(err, errLocked) {
		t.Fatalf("folder opened before the session lock was handled: %v", err)
	}
	if !a.ConsumeSessionLock() {
		t.Fatal("missing lock notification")
	}
	if payload, err := a.OpenFolderSpace(folder, testPass); payload != spaceFixture || err != nil {
		t.Fatalf("fresh folder password rejected: %v", err)
	}
	a.CloseFolderSpace(folder)

	plain := libraryPrefix + originalNote + librarySuffix
	if err := a.ProtectProject(plain, testPass); err != nil {
		t.Fatal(err)
	}
	if err := a.LockProject(); err != nil {
		t.Fatal(err)
	}
	store := deviceUnlockStore{load: func(context.Context, deviceUnlockTarget) ([]byte, error) {
		t.Fatal("requested device access while locking")
		return nil, savedunlock.ErrMissing
	}}
	blocked := func() {
		t.Helper()
		if payload, err := a.UnlockProject(testPass); payload != "" || !errors.Is(err, errLocked) || a.library.Loaded() {
			t.Fatalf("library opened while locking: %v", err)
		}
		if _, err := a.unlockProjectWithDeviceKey(store); !errors.Is(err, errLocked) || a.library.Loaded() {
			t.Fatalf("device key requested while locking: %v", err)
		}
	}
	a.sessionLocked(context.Background())
	blocked()
	// The UI can consume the event before native key revocation completes.
	a.folderSessions.SetRevoking(true)
	a.ConsumeSessionLock()
	blocked()
	a.folderSessions.SetRevoking(false)
	if payload, err := a.UnlockProject(testPass); payload != plain || err != nil {
		t.Fatalf("fresh library password rejected: %v", err)
	}
}

func TestSavedUnlockCanForgetConsentWithoutKeychainAccess(t *testing.T) {
	target := deviceUnlockTarget{dir: t.TempDir(), account: "project"}
	// A damaged reference cannot name a keychain item. Opt-out should still
	// remove it and leave the unlock path without any saved device access.
	if _, err := workspacestore.WriteAtomic(savedUnlockConsentPath(target), []byte(strings.Repeat("x", 64)), ".test-consent-*"); err != nil {
		t.Fatal(err)
	}
	if !savedKeyUnlockStore.exists(target) {
		t.Fatal("consent disappeared from the unlock controls")
	}
	if err := forgetSavedUnlock(target); err != nil || savedKeyUnlockStore.exists(target) {
		t.Fatalf("could not revoke local access: %v", err)
	}
	if _, err := savedKeyUnlockStore.load(context.Background(), target); !errors.Is(err, savedunlock.ErrMissing) {
		t.Fatalf("unlock reached the keychain without consent: %v", err)
	}
}

func TestSavedUnlockAccountsAreProfileAndScopeSpecific(t *testing.T) {
	testStore(t)
	identities := [][3]string{{"project", "", ""}, {"note", "first", "same"}, {"note", "second", "same"}}
	accounts := map[string]bool{}
	for _, identity := range identities {
		target, err := unlockTarget(identity[0], identity[1], identity[2])
		if err != nil {
			t.Fatal(err)
		}
		account := savedUnlockAccount(target)
		target.dir += "-other-profile"
		other := savedUnlockAccount(target)
		if account == other || accounts[account] || accounts[other] {
			t.Fatal("unrelated profiles or subjects share a keychain account")
		}
		accounts[account], accounts[other] = true, true
	}
}
