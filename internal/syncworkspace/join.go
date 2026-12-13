package syncworkspace

import (
	"errors"
	"net/http"
	"os"
	"path/filepath"

	"videron/internal/syncclient"
	"videron/internal/workspacestore"
)

// JoinSession keeps file checks and final publication bound to the same
// unlocked desktop session while the network exchange runs outside its lock.
type JoinSession interface {
	WithFolder(dir string, check func(*workspacestore.Session) error) error
	MountFolder(dir string, prepare func(*workspacestore.Session) (*workspacestore.Session, error)) (release func(), err error)
}

// Join downloads into an empty folder or reuses a matching working copy.
func Join(store *workspacestore.Store, p syncclient.Profile, dir string, session JoinSession) error {
	if p.ProjectDeleted {
		return syncclient.ErrProjectDeleted
	}
	if err := BindWorkingCopy(&p, dir); err != nil {
		return err
	}
	empty, err := workspacestore.CanReceiveDownload(dir)
	if err != nil {
		return err
	}
	c := p.Client()
	defer c.CloseIdleConnections()
	m, err := p.Manifest(c)
	if err != nil {
		return err
	}
	if m.Main == "" {
		return syncclient.ErrEmpty
	}
	if p.Lineage != "" && m.Lineage != p.Lineage {
		return syncclient.ErrSpace
	}
	p.Lineage = m.Lineage
	if !empty {
		return rejoin(store, &p, c, dir, m, session)
	}
	unopened := func(current *workspacestore.Session) error {
		if current != nil {
			return syncclient.ErrChanged
		}
		return nil
	}
	if err := session.WithFolder(dir, unopened); err != nil {
		return err
	}
	stage, err := os.MkdirTemp(dir, workspacestore.DownloadStagePrefix)
	if err != nil {
		return err
	}
	defer os.RemoveAll(stage)
	file := filepath.Join(stage, workspacestore.Filename)
	if err = p.DownloadMain(c, file, m.Main, workspacestore.PublishNewFile); err != nil {
		return err
	}
	raw, err := os.ReadFile(file)
	if err != nil {
		return err
	}
	_, _, err = store.ParseFile(raw)
	clear(raw)
	if err != nil {
		return err
	}
	if err = p.Exchange(c, stage, m, nil, workspacestore.PublishNewFile); err != nil {
		return err
	}
	return session.WithFolder(dir, func(current *workspacestore.Session) error {
		if err := unopened(current); err != nil {
			return err
		}
		if err := workspacestore.PublishDownload(dir, stage, m.Lineage); err != nil {
			return err
		}
		return SaveSuccessfulSync(dir, &p)
	})
}

func rejoin(store *workspacestore.Store, p *syncclient.Profile, c *http.Client, dir string, m syncclient.Manifest, session JoinSession) error {
	path := filepath.Join(dir, workspacestore.Filename)
	if _, err := os.Lstat(path); errors.Is(err, os.ErrNotExist) {
		return syncclient.ErrFolder
	} else if err != nil {
		return err
	}
	copy := workingCopy{dir: dir, access: session.WithFolder}
	release, err := session.MountFolder(dir, func(current *workspacestore.Session) (*workspacestore.Session, error) {
		var err error
		copy.session, err = store.PrepareRejoin(dir, m.Lineage, current)
		if errors.Is(err, syncclient.ErrSpace) && m.PreviousLineage != "" {
			// A copy explicitly disconnected before the migration can rejoin
			// without uploading its plaintext or overwriting offline edits.
			copy.session, err = store.MatchFolder(dir, m.PreviousLineage, current)
			if err != nil {
				return nil, err
			}
			if copy.session.Key() != nil {
				return nil, syncclient.ErrSpace
			}
			p.Lineage, p.PendingProtection = m.PreviousLineage, m.Lineage
			p.SyncedHead, p.LastSync = "", 0
			return copy.session, nil
		}
		if err == nil {
			p.SyncedHead = copy.session.Head()
		}
		return copy.session, err
	})
	if err != nil {
		return err
	}
	defer release()
	if p.Lineage != m.Lineage {
		return copy.whileOpen(func() error {
			if _, err := store.MatchFolder(dir, p.Lineage, copy.session); err != nil {
				return err
			}
			return StoreProfile(dir, *p)
		})
	}
	if err := p.Exchange(c, dir, m, copy.read, copy.publish); err != nil {
		return err
	}
	return copy.whileOpen(func() error {
		// Check again in case the file was replaced or the open session changed.
		if _, err := store.MatchFolder(dir, m.Lineage, copy.session); err != nil {
			return err
		}
		return SaveSuccessfulSync(dir, p)
	})
}
