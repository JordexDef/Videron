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

type TouchIDAccess struct {
	Available bool `json:"available"`
	Enrolled  bool `json:"enrolled"`
}

type touchIDTarget struct {
	dir     string
	account string
	folder  string
}

func touchTarget(scope, spaceID, target string) (touchIDTarget, error) {
	catalog, err := workspacestore.CatalogPath()
	if err != nil {
		return touchIDTarget{}, err
	}
	credential := touchIDTarget{dir: filepath.Dir(catalog)}
	switch scope {
	case "project":
		if spaceID != "" || target != "" {
			return touchIDTarget{}, errInvalid
		}
		credential.account = "project"
	case "folder":
		if spaceID != "" || target == "" {
			return touchIDTarget{}, errInvalid
		}
		folder, err := foldersession.CanonicalFolder(target)
		if err != nil {
			return touchIDTarget{}, err
		}
		credential.folder = folder
		credential.account = "folder\x00" + workspacestore.SessionID(folder)
	case "note":
		if spaceID == "" || target == "" || len(spaceID) > 1024 || len(target) > 1024 || strings.ContainsRune(spaceID+target, '\x00') {
			return touchIDTarget{}, errInvalid
		}
		credential.account = "note\x00" + spaceID + "\x00" + target
	default:
		return touchIDTarget{}, errInvalid
	}
	return credential, nil
}

func (a *App) TouchIDStatus(scope, spaceID, target string) TouchIDAccess {
	if !touchid.Available() {
		return TouchIDAccess{}
	}
	credential, err := touchTarget(scope, spaceID, target)
	if err != nil {
		return TouchIDAccess{}
	}
	return TouchIDAccess{Available: true, Enrolled: touchid.Exists(credential.dir, credential.account)}
}

func forgetTouchID(scope, spaceID, target string) error {
	credential, err := touchTarget(scope, spaceID, target)
	if err != nil {
		return err
	}
	return touchid.Delete(credential.dir, credential.account)
}

func (a *App) ForgetTouchID(scope, spaceID, target string) error {
	if !a.touchIDMu.TryLock() {
		return touchid.ErrFailed
	}
	defer a.touchIDMu.Unlock()
	return forgetTouchID(scope, spaceID, target)
}

// Enrollment requires the password for the current authenticated session.
// Only its derived key is sent to the device credential store.
func (a *App) EnrollTouchID(scope, spaceID, target, password string) error {
	if !a.touchIDMu.TryLock() {
		return touchid.ErrFailed
	}
	defer a.touchIDMu.Unlock()
	if !touchid.Available() {
		return touchid.ErrUnavailable
	}
	credential, err := touchTarget(scope, spaceID, target)
	if err != nil {
		return err
	}
	a.mu.Lock()
	generation := a.touchIDGeneration.Load()
	material, err := a.enrollmentKey(scope, target, credential.folder, password)
	a.mu.Unlock()
	if err != nil {
		return err
	}
	defer clear(material)
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	if err := touchid.Store(ctx, credential.dir, credential.account, material); err != nil {
		return err
	}
	if a.touchIDGeneration.Load() != generation {
		_ = touchid.Delete(credential.dir, credential.account)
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

// The native prompt runs outside the client lock. Recheck the session after
// the hardware returns so a pending prompt cannot undo a newer vault lock.
func withTouchID[T any](a *App, credential touchIDTarget, unlock func(*vault.Key, func() bool) (T, error)) (T, error) {
	var zero T
	if !a.touchIDMu.TryLock() {
		return zero, touchid.ErrFailed
	}
	defer a.touchIDMu.Unlock()
	generation := a.touchIDGeneration.Load()
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	material, err := touchid.Load(ctx, credential.dir, credential.account)
	if err != nil {
		return zero, err
	}
	defer clear(material)
	a.mu.Lock()
	defer a.mu.Unlock()
	current := func() bool {
		return a.touchIDGeneration.Load() == generation && !a.sessionLockPending.Load() && !a.folderSessions.Revoking()
	}
	if !current() {
		return zero, errLocked
	}
	key, err := vault.ImportUnlockKey(material)
	if err != nil {
		return zero, touchid.ErrFailed
	}
	result, err := unlock(key, current)
	if errors.Is(err, errPassword) {
		_ = touchid.Delete(credential.dir, credential.account)
	}
	return result, err
}

func (a *App) UnlockProjectWithTouchID() (string, error) {
	credential, err := touchTarget("project", "", "")
	if err != nil {
		return "", err
	}
	return withTouchID(a, credential, func(key *vault.Key, _ func() bool) (string, error) {
		payload, err := a.library.UnlockProjectWithKey(workspaceStore, key, a.revokeWorkspaceGrants)
		// A lock during decryption may set its latch even under a.mu.
		if err == nil && a.sessionLockPending.Load() {
			_ = a.library.LockProject(a.revokeWorkspaceGrants)
			return "", errLocked
		}
		return payload, err
	})
}

func (a *App) OpenFolderSpaceWithTouchID(folder string) (string, error) {
	credential, err := touchTarget("folder", "", folder)
	if err != nil {
		return "", err
	}
	return withTouchID(a, credential, func(key *vault.Key, current func() bool) (string, error) {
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

func (a *App) UnlockNoteForWithTouchID(spaceID, id, sealed string, minutes int) (UnlockedNote, error) {
	credential, err := touchTarget("note", spaceID, id)
	if err != nil {
		return UnlockedNote{}, err
	}
	return withTouchID(a, credential, func(key *vault.Key, current func() bool) (UnlockedNote, error) {
		return a.noteSession.UnlockForWithKey(spaceID, id, sealed, key, minutes, func() bool {
			return current() && a.canUnlockNote()
		})
	})
}
