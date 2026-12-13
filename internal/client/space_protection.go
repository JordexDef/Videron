package client

import (
	"context"
	"os"
	"path/filepath"
	"time"

	"videron/internal/foldersession"
	"videron/internal/syncclient"
	"videron/internal/syncworkspace"
	"videron/internal/workspacestore"
)

// NewProtectedFolder allocates a private location for converting a space
// embedded in the local catalog. Publication uses the usual CreateFolderSpace
// and catalog update path, retaining the original until the latter succeeds.
func (a *App) NewProtectedFolder() (string, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if !a.library.Loaded() || a.sessionLockInProgress() {
		return "", errLocked
	}
	path, err := workspacestore.CatalogPath()
	if err != nil {
		return "", err
	}
	root := filepath.Join(filepath.Dir(path), "spaces")
	if err = os.MkdirAll(root, 0700); err != nil {
		return "", err
	}
	return os.MkdirTemp(root, "local-")
}

// Guard every disk access against a vault lock, including the final commit
// after a long server upload.
func (session *syncSession) protectedFolder(dir string, action func(*workspacestore.Session, *syncworkspace.FolderConnection) error) error {
	return session.withOpenFolder(dir, func(s *workspacestore.Session, c *syncworkspace.FolderConnection) error {
		if session.app.sessionLockInProgress() {
			return errLocked
		}
		return action(s, c)
	})
}

func (a *App) ServerBackupPolicy(folder string) (syncclient.BackupPolicy, error) {
	var policy syncclient.BackupPolicy
	err := a.withDeviceServer(folder, func(ctx context.Context, p *syncclient.Profile, _ func() error) error {
		client := p.Client()
		defer client.CloseIdleConnections()
		var err error
		policy, err = p.ProtectionPolicy(ctx, client)
		return err
	})
	return policy, err
}

func (a *App) ProtectFolderSpace(folder, password, expectedHead string, connected, adopt bool, backupPolicy syncclient.BackupPolicy) (syncworkspace.ProtectionResult, error) {
	if connected && !adopt && backupPolicy.Mode != "managed" && backupPolicy.Mode != "none" {
		return syncworkspace.ProtectionResult{}, syncclient.ErrBackupPolicyChanged
	}
	session := a.syncSession()
	a.serverMu.Lock()
	defer a.serverMu.Unlock()
	dir, err := foldersession.CanonicalFolder(folder)
	if err != nil {
		return syncworkspace.ProtectionResult{}, err
	}
	ctx := a.runtimeContext()
	use := func(folder string, action func(*workspacestore.Session, *syncworkspace.FolderConnection) error) error {
		return session.protectedFolder(folder, func(s *workspacestore.Session, c *syncworkspace.FolderConnection) error {
			plain := s.Key() == nil
			err := action(s, c)
			if plain && s.Key() != nil {
				a.editorHistory.ProtectFolder(folder, a.library.Key(), s.Key())
			}
			return err
		})
	}
	return syncworkspace.ProtectWithProgress(dir, password, expectedHead, connected, adopt, use, func(step string) {
		a.emit(ctx, "videron:space-protection", step)
	}, backupPolicy)
}

// Resolve credentials only from an active working copy, never from JS.
func (a *App) withDeviceServer(folder string, action func(context.Context, *syncclient.Profile, func() error) error) error {
	return a.withServerTimeout(folder, 60*time.Second, action)
}

func (a *App) withServerTimeout(folder string, timeout time.Duration, action func(context.Context, *syncclient.Profile, func() error) error) error {
	session := a.syncSession()
	a.serverMu.Lock()
	defer a.serverMu.Unlock()
	dir, err := foldersession.CanonicalFolder(folder)
	if err != nil {
		return err
	}
	var initial *workspacestore.Session
	p, err := syncworkspace.LoadProfile(dir)
	if err != nil {
		return err
	}
	if p == nil {
		return syncclient.ErrChanged
	}
	check := func(s *workspacestore.Session) error {
		if s.Lineage() != p.Lineage || (initial != nil && initial != s) {
			return syncclient.ErrChanged
		}
		return nil
	}
	err = session.protectedFolder(dir, func(s *workspacestore.Session, _ *syncworkspace.FolderConnection) error {
		initial = s
		return check(s)
	})
	if err != nil {
		return err
	}
	ctx, _, err := a.ticketContext()
	if err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(ctx, timeout)
	defer cancel()
	previous := *p
	save := func() error {
		return session.protectedFolder(dir, func(s *workspacestore.Session, _ *syncworkspace.FolderConnection) error {
			if err := check(s); err != nil {
				return err
			}
			if err := syncworkspace.StoreProfile(dir, *p); err != nil {
				return err
			}
			return syncworkspace.UpdateDeviceCopies(previous, *p)
		})
	}
	if err = action(ctx, p, save); err != nil {
		return err
	}
	return session.protectedFolder(dir, func(s *workspacestore.Session, _ *syncworkspace.FolderConnection) error { return check(s) })
}

func (a *App) ListSyncDevices(folder string) ([]syncclient.Device, error) {
	var devices []syncclient.Device
	err := a.withDeviceServer(folder, func(ctx context.Context, p *syncclient.Profile, _ func() error) error {
		c := p.Client()
		defer c.CloseIdleConnections()
		var err error
		devices, err = p.ListDevices(ctx, c)
		return err
	})
	if err != nil {
		return nil, err
	}
	return devices, nil
}

func (a *App) RegisterSyncDevice(folder, password string) error {
	return a.withDeviceServer(folder, func(ctx context.Context, p *syncclient.Profile, save func() error) error {
		updated, err := p.VerifyDevice(syncworkspace.WithLocalDevice(ctx), password)
		if err != nil {
			return err
		}
		*p = updated
		return save()
	})
}

func (a *App) RevokeSyncDevice(folder, id string) error {
	return a.withDeviceServer(folder, func(ctx context.Context, p *syncclient.Profile, _ func() error) error {
		c := p.Client()
		defer c.CloseIdleConnections()
		return p.RevokeDevice(ctx, c, id)
	})
}
