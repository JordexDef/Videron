package client

import (
	"context"
	"errors"
	"io"
	"os"
	"time"

	"videron/internal/foldersession"
	"videron/internal/syncclient"
	"videron/internal/syncclient/backupwire"
	"videron/internal/syncworkspace"
	"videron/internal/workspacestore"
)

func (a *App) ServerBackups(folder string) (backupwire.List, error) {
	return a.serverBackups(folder, false, nil)
}
func (a *App) CreateServerBackup(folder, revision string) (backupwire.List, error) {
	return a.serverBackups(folder, true, &backupwire.Policy{Revision: revision})
}
func (a *App) SetServerBackupLimit(folder string, limit int, revision string) (backupwire.List, error) {
	return a.serverBackups(folder, false, &backupwire.Policy{Limit: limit, Revision: revision})
}

func (a *App) serverBackups(folder string, create bool, change *backupwire.Policy) (backupwire.List, error) {
	var list backupwire.List
	err := a.withDeviceServer(folder, func(ctx context.Context, p *syncclient.Profile, _ func() error) error {
		c := p.Client()
		defer c.CloseIdleConnections()
		var e error
		list, e = p.Backups(ctx, c, create, change)
		return e
	})
	if err != nil {
		return backupwire.List{}, err
	}
	return list, nil
}

type RestoredSpace struct {
	Folder    string `json:"folder"`
	Encrypted bool   `json:"encrypted"`
	Raw       string `json:"raw"`
}

func (a *App) RestoreServerBackup(folder, id, name string) (RestoredSpace, error) {
	if !syncclient.ValidID(id) {
		return RestoredSpace{}, syncclient.ErrBackupMissing
	}
	if !syncclient.ValidProjectName(name) {
		return RestoredSpace{}, errInvalid
	}
	dir, err := foldersession.CanonicalFolder(folder)
	if err != nil {
		return RestoredSpace{}, err
	}
	session := a.syncSession()
	var original, next *workspacestore.Session
	var result RestoredSpace
	var dest string
	const timeout = 15 * time.Minute
	err = a.withServerTimeout(dir, timeout, func(parent context.Context, p *syncclient.Profile, _ func() error) error {
		ctx, cancel := context.WithCancel(parent)
		defer cancel()
		var source *workspacestore.Session
		err := session.protectedFolder(dir, func(s *workspacestore.Session, _ *syncworkspace.FolderConnection) error {
			original = s
			source = s.BackupSource()
			a.cancelRestore = cancel
			return nil
		})
		if err != nil {
			return err
		}
		defer source.Key().Forget()
		defer func() { a.mu.Lock(); a.cancelRestore = nil; a.mu.Unlock() }()
		path, err := a.NewProtectedFolder()
		if err != nil {
			return err
		}
		dest = path
		path, err = foldersession.CanonicalFolder(path)
		if err != nil {
			return err
		}
		dest = path
		c := p.Client()
		defer c.CloseIdleConnections()
		c.Timeout = timeout
		return p.DownloadBackup(ctx, c, id, func(format string, r io.Reader) error {
			next, err = source.RestoreServerBackupContext(ctx, dest, name, format, r)
			if err != nil {
				if ctx.Err() != nil {
					return errLocked
				}
				if errors.Is(err, io.ErrUnexpectedEOF) {
					return syncclient.ErrOffline
				}
				var fileErr *os.PathError
				if errors.As(err, &fileErr) {
					return syncclient.ErrServerBackups
				}
				return syncclient.ErrBackupInvalid
			}
			return nil
		})
	})
	if err == nil {
		err = session.protectedFolder(dir, func(s *workspacestore.Session, _ *syncworkspace.FolderConnection) error {
			if s != original || next == nil || next.Lineage() == s.Lineage() || (next.Key() != nil) != (s.Key() != nil) {
				return syncclient.ErrChanged
			}
			a.folderSessions.Install(dest, next)
			result = RestoredSpace{dest, next.Key() != nil, next.Payload()}
			return nil
		})
	}
	if err != nil {
		if next != nil {
			next.Key().Forget()
		}
		if dest != "" {
			_ = os.RemoveAll(dest)
		}
		return RestoredSpace{}, err
	}
	return result, nil
}
