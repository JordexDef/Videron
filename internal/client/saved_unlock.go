package client

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"os"
	"path/filepath"

	"videron/internal/savedunlock"
	"videron/internal/workspacestore"
)

func savedUnlockAccount(t deviceUnlockTarget) string {
	// A login keychain is shared by the user's app profiles. Keep their saved
	// access separate and leave workspace paths and note IDs out of the label.
	account := sha256.Sum256([]byte("Videron saved unlock v1\x00" + t.dir + "\x00" + t.account))
	return hex.EncodeToString(account[:])
}

// This local file is only the identifier of an enabled keychain item. Remove
// it first on opt-out so a locked keychain cannot prevent disabling access.
func savedUnlockConsentPath(t deviceUnlockTarget) string {
	return filepath.Join(t.dir, "saved-unlock", savedUnlockAccount(t)+".ref")
}

func savedUnlockItem(t deviceUnlockTarget) (string, error) {
	file, _, err := workspacestore.OpenFile(savedUnlockConsentPath(t))
	if err != nil {
		if errors.Is(err, workspacestore.ErrMissing) {
			return "", savedunlock.ErrMissing
		}
		return "", savedunlock.ErrFailed
	}
	defer file.Close()
	item, err := io.ReadAll(io.LimitReader(file, 65))
	if err != nil || len(item) != 64 {
		return "", savedunlock.ErrFailed
	}
	if _, err := hex.DecodeString(string(item)); err != nil {
		return "", savedunlock.ErrFailed
	}
	return string(item), nil
}

func storeSavedUnlock(t deviceUnlockTarget, key []byte) error {
	var random [32]byte
	if _, err := rand.Read(random[:]); err != nil {
		return savedunlock.ErrFailed
	}
	item := hex.EncodeToString(random[:])
	previous, _ := savedUnlockItem(t)
	if err := savedunlock.Store(item, key); err != nil {
		return err
	}
	if _, err := workspacestore.WriteAtomic(savedUnlockConsentPath(t), []byte(item), ".saved-unlock-*"); err != nil {
		_ = savedunlock.Delete(item)
		return savedunlock.ErrFailed
	}
	if previous != "" {
		_ = savedunlock.Delete(previous)
	}
	return nil
}

func forgetSavedUnlock(t deviceUnlockTarget) error {
	item, _ := savedUnlockItem(t)
	if err := os.Remove(savedUnlockConsentPath(t)); err != nil && !errors.Is(err, os.ErrNotExist) {
		return savedunlock.ErrFailed
	}
	if item != "" {
		_ = savedunlock.Delete(item)
	}
	return nil
}

var savedKeyUnlockStore = deviceUnlockStore{
	available: savedunlock.Available,
	exists: func(t deviceUnlockTarget) bool {
		_, err := os.Lstat(savedUnlockConsentPath(t))
		return err == nil
	},
	store: func(_ context.Context, t deviceUnlockTarget, key []byte) error {
		return storeSavedUnlock(t, key)
	},
	load: func(_ context.Context, t deviceUnlockTarget) ([]byte, error) {
		item, err := savedUnlockItem(t)
		if err != nil {
			return nil, err
		}
		return savedunlock.Load(item)
	},
	delete:      forgetSavedUnlock,
	unavailable: savedunlock.ErrUnavailable,
	failed:      savedunlock.ErrFailed,
}

func (a *App) SavedUnlockStatus(scope, spaceID, target string) DeviceUnlockAccess {
	return savedKeyUnlockStore.status(scope, spaceID, target)
}

func (a *App) EnrollSavedUnlock(scope, spaceID, target, password string) error {
	return a.enrollDeviceUnlock(savedKeyUnlockStore, scope, spaceID, target, password)
}

func (a *App) ForgetSavedUnlock(scope, spaceID, target string) error {
	return a.forgetDeviceUnlock(savedKeyUnlockStore, scope, spaceID, target)
}

func (a *App) UnlockProjectWithSavedKey() (string, error) {
	return a.unlockProjectWithDeviceKey(savedKeyUnlockStore)
}

func (a *App) OpenFolderSpaceWithSavedKey(folder string) (string, error) {
	return a.openFolderWithDeviceKey(savedKeyUnlockStore, folder)
}

func (a *App) UnlockNoteForWithSavedKey(spaceID, id, sealed string, minutes int) (UnlockedNote, error) {
	return a.unlockNoteWithDeviceKey(savedKeyUnlockStore, spaceID, id, sealed, minutes)
}
