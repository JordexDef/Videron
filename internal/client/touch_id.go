package client

import (
	"context"
	"errors"
	"path/filepath"
	"strings"
	"time"

	"videron/internal/foldersession"
	"videron/internal/touchid"
	"videron/internal/vault"
	"videron/internal/workspacestore"
)

type DeviceUnlockAccess struct {
	Available bool `json:"available"`
	Enrolled  bool `json:"enrolled"`
}

type deviceUnlockTarget struct {
	dir     string
	account string
	folder  string
}

func unlockTarget(scope, spaceID, target string) (deviceUnlockTarget, error) {
	catalog, err := workspacestore.CatalogPath()
	if err != nil {
		return deviceUnlockTarget{}, err
	}
	credential := deviceUnlockTarget{dir: filepath.Dir(catalog)}
	switch scope {
	case "project":
		if spaceID != "" || target != "" {
			return deviceUnlockTarget{}, errInvalid
		}
		credential.account = "project"
	case "folder":
		if spaceID != "" || target == "" {
			return deviceUnlockTarget{}, errInvalid
		}
		folder, err := foldersession.CanonicalFolder(target)
		if err != nil {
			return deviceUnlockTarget{}, err
		}
		credential.folder = folder
		credential.account = "folder\x00" + workspacestore.SessionID(folder)
	case "note":
		if spaceID == "" || target == "" || len(spaceID) > 1024 || len(target) > 1024 || strings.ContainsRune(spaceID+target, '\x00') {
			return deviceUnlockTarget{}, errInvalid
		}
		credential.account = "note\x00" + spaceID + "\x00" + target
	default:
		return deviceUnlockTarget{}, errInvalid
	}
	return credential, nil
}

type deviceUnlockStore struct {
	available   func() bool
	exists      func(deviceUnlockTarget) bool
	store       func(context.Context, deviceUnlockTarget, []byte) error
	load        func(context.Context, deviceUnlockTarget) ([]byte, error)
	delete      func(deviceUnlockTarget) error
	unavailable error
	failed      error
}

var biometricUnlockStore = deviceUnlockStore{
	available: touchid.Available,
	exists: func(t deviceUnlockTarget) bool {
		return touchid.Exists(t.dir, t.account)
	},
	store: func(ctx context.Context, t deviceUnlockTarget, key []byte) error {
		return touchid.Store(ctx, t.dir, t.account, key)
	},
	load: func(ctx context.Context, t deviceUnlockTarget) ([]byte, error) {
		return touchid.Load(ctx, t.dir, t.account)
	},
	delete: func(t deviceUnlockTarget) error {
		return touchid.Delete(t.dir, t.account)
	},
	unavailable: touchid.ErrUnavailable,
	failed:      touchid.ErrFailed,
}

func (s deviceUnlockStore) status(scope, spaceID, target string) DeviceUnlockAccess {
	credential, err := unlockTarget(scope, spaceID, target)
	if err != nil {
		return DeviceUnlockAccess{}
	}
	return DeviceUnlockAccess{Available: s.available(), Enrolled: s.exists(credential)}
}

func (s deviceUnlockStore) forget(scope, spaceID, target string) error {
	credential, err := unlockTarget(scope, spaceID, target)
	if err != nil {
		return err
	}
	return s.delete(credential)
}

func (a *App) forgetDeviceUnlock(store deviceUnlockStore, scope, spaceID, target string) error {
	if !a.deviceUnlockMu.TryLock() {
		return store.failed
	}
	defer a.deviceUnlockMu.Unlock()
	return store.forget(scope, spaceID, target)
}

// Enrollment requires the password for the current authenticated session.
// Only its derived key is sent to the device credential store.
func (a *App) enrollDeviceUnlock(store deviceUnlockStore, scope, spaceID, target, password string) error {
	if !a.deviceUnlockMu.TryLock() {
		return store.failed
	}
	defer a.deviceUnlockMu.Unlock()
	if !store.available() {
		return store.unavailable
	}
	credential, err := unlockTarget(scope, spaceID, target)
	if err != nil {
		return err
	}
	a.mu.Lock()
	generation := a.deviceUnlockGeneration.Load()
	material, err := a.enrollmentKey(scope, target, credential.folder, password)
	a.mu.Unlock()
	if err != nil {
		return err
	}
	defer clear(material)
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	if err := store.store(ctx, credential, material); err != nil {
		return err
	}
	if a.deviceUnlockGeneration.Load() != generation {
		_ = store.delete(credential)
		return errLocked
	}
	return nil
}

func (a *App) enrollmentKey(scope, target, folder, password string) ([]byte, error) {
	if !a.canUnlockNote() {
		return nil, errLocked
	}
	var key *vault.Key
	switch scope {
	case "project":
		key = a.library.Key()
	case "folder":
		if session := a.folderSessions.At(folder); session != nil {
			key = session.Key()
		}
	case "note":
		key = a.noteSession.EditorKey(target)
	}
	if key == nil {
		return nil, errLocked
	}
	if !key.Verify(password) {
		return nil, errPassword
	}
	return key.ExportUnlockKey(), nil
}

// Device access runs outside the client lock. Recheck the session before
// using the returned key so a pending request cannot undo a newer vault lock.
func withDeviceUnlock[T any](a *App, store deviceUnlockStore, credential deviceUnlockTarget, unlock func(*vault.Key, func() bool) (T, error)) (T, error) {
	var zero T
	if !a.deviceUnlockMu.TryLock() {
		return zero, store.failed
	}
	defer a.deviceUnlockMu.Unlock()
	generation := a.deviceUnlockGeneration.Load()
	if a.sessionLockInProgress() {
		return zero, errLocked
	}
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	material, err := store.load(ctx, credential)
	if err != nil {
		return zero, err
	}
	defer clear(material)
	a.mu.Lock()
	defer a.mu.Unlock()
	current := func() bool {
		return a.deviceUnlockGeneration.Load() == generation && !a.sessionLockInProgress()
	}
	if !current() {
		return zero, errLocked
	}
	key, err := vault.ImportUnlockKey(material)
	if err != nil {
		return zero, store.failed
	}
	result, err := unlock(key, current)
	if errors.Is(err, errPassword) {
		_ = store.delete(credential)
	}
	return result, err
}

func (a *App) unlockProjectWithDeviceKey(store deviceUnlockStore) (string, error) {
	credential, err := unlockTarget("project", "", "")
	if err != nil {
		return "", err
	}
	return withDeviceUnlock(a, store, credential, func(key *vault.Key, _ func() bool) (string, error) {
		return a.finishProjectUnlock(a.library.UnlockProjectWithKey(workspaceStore, key, a.revokeWorkspaceGrants))
	})
}

func (a *App) openFolderWithDeviceKey(store deviceUnlockStore, folder string) (string, error) {
	credential, err := unlockTarget("folder", "", folder)
	if err != nil {
		return "", err
	}
	return withDeviceUnlock(a, store, credential, func(key *vault.Key, current func() bool) (string, error) {
		authorized := func() bool {
			return current() && a.library.Loaded()
		}
		payload, err := a.folderSessions.OpenWithKey(workspaceStore, credential.folder, key, authorized)
		if errors.Is(err, errLocked) && authorized() {
			// A peer may have changed the encryption salt.
			return "", errPassword
		}
		return payload, err
	})
}

func (a *App) unlockNoteWithDeviceKey(store deviceUnlockStore, spaceID, id, sealed string, minutes int) (UnlockedNote, error) {
	credential, err := unlockTarget("note", spaceID, id)
	if err != nil {
		return UnlockedNote{}, err
	}
	return withDeviceUnlock(a, store, credential, func(key *vault.Key, current func() bool) (UnlockedNote, error) {
		return a.noteSession.UnlockForWithKey(spaceID, id, sealed, key, minutes, func() bool {
			return current() && a.canUnlockNote()
		})
	})
}

func (a *App) TouchIDStatus(scope, spaceID, target string) DeviceUnlockAccess {
	return biometricUnlockStore.status(scope, spaceID, target)
}

func (a *App) EnrollTouchID(scope, spaceID, target, password string) error {
	return a.enrollDeviceUnlock(biometricUnlockStore, scope, spaceID, target, password)
}

func (a *App) ForgetTouchID(scope, spaceID, target string) error {
	return a.forgetDeviceUnlock(biometricUnlockStore, scope, spaceID, target)
}

func (a *App) UnlockProjectWithTouchID() (string, error) {
	return a.unlockProjectWithDeviceKey(biometricUnlockStore)
}

func (a *App) OpenFolderSpaceWithTouchID(folder string) (string, error) {
	return a.openFolderWithDeviceKey(biometricUnlockStore, folder)
}

func (a *App) UnlockNoteForWithTouchID(spaceID, id, sealed string, minutes int) (UnlockedNote, error) {
	return a.unlockNoteWithDeviceKey(biometricUnlockStore, spaceID, id, sealed, minutes)
}
