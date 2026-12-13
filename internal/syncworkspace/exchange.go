package syncworkspace

import (
	"videron/internal/syncclient"
	"videron/internal/workspacestore"
)

func (c *FolderConnection) indexCache() *syncclient.IndexCache {
	if c.index == nil {
		c.index = new(syncclient.IndexCache)
	}
	return c.index
}

// Pin disk reads, publication and acknowledgements to the folder session that
// started the exchange. A folder can close and reopen during an HTTP request.
type workingCopy struct {
	dir     string
	session *workspacestore.Session
	access  func(string, func(*workspacestore.Session) error) error
}

func (use FolderAccess) withSession(dir string, f func(*workspacestore.Session) error) error {
	return use(dir, func(s *workspacestore.Session, _ *FolderConnection) error { return f(s) })
}

func (copy *workingCopy) whileOpen(f func() error) error {
	return copy.access(copy.dir, func(s *workspacestore.Session) error {
		if s == nil || s != copy.session {
			return syncclient.ErrChanged
		}
		return f()
	})
}

func (copy *workingCopy) read(_ string, lineage, kind, id string) ([]byte, error) {
	var raw []byte
	err := copy.whileOpen(func() error {
		var err error
		raw, err = copy.session.TransferRecord(lineage, kind, id)
		return err
	})
	return raw, err
}

func (copy *workingCopy) publish(temp, path string) error {
	return copy.whileOpen(func() error { return workspacestore.PublishNewFile(temp, path) })
}

// Connect enrolls a local working copy.
func Connect(dir string, p syncclient.Profile, use FolderAccess) error {
	if p.ProjectDeleted {
		return syncclient.ErrProjectDeleted
	}
	if err := BindWorkingCopy(&p, dir); err != nil {
		return err
	}
	var lineage string
	var index *syncclient.IndexCache
	copy := workingCopy{dir: dir, access: use.withSession}
	if err := use(dir, func(s *workspacestore.Session, c *FolderConnection) error {
		var err error
		lineage, err = s.EnsureLineage()
		if err != nil {
			return err
		}
		if p.Lineage != "" && p.Lineage != lineage {
			return syncclient.ErrSpace
		}
		index = c.indexCache()
		p.SyncedHead = s.Head()
		copy.session = s
		return nil
	}); err != nil {
		return err
	}
	c := p.Client()
	defer c.CloseIdleConnections()
	m, err := p.Enroll(c, dir, lineage, copy.read, copy.publish)
	if err != nil {
		return err
	}
	return copy.whileOpen(func() error {
		// First background sync starts from the enrollment index. Any uploads
		// during the exchange are later than this cursor and appear in its delta.
		index.Remember(&p, m)
		return SaveSuccessfulSync(dir, &p)
	})
}

// Sync exchanges missing history and returns the cursor covered by the download.
func Sync(dir string, use FolderAccess) (string, error) {
	p, err := LoadProfile(dir)
	if err != nil || p == nil {
		return "", err
	}
	var index *syncclient.IndexCache
	copy := workingCopy{dir: dir, access: use.withSession}
	var plain bool
	if err := use(dir, func(s *workspacestore.Session, c *FolderConnection) error {
		recoverProtection(p, s)
		plain = s.Key() == nil
		if s.Lineage() != p.Lineage {
			return syncclient.ErrSpace
		}
		index = c.indexCache()
		// A save can finish during the request. Only acknowledge the revision
		// that already existed before the transfer captured its file list.
		p.SyncedHead = s.Head()
		copy.session = s
		return nil
	}); err != nil {
		return "", err
	}
	c := p.Client()
	defer c.CloseIdleConnections()
	m, err := p.SyncManifest(c, index)
	if err != nil {
		if plain && err == syncclient.ErrSpace && m.PreviousLineage == p.Lineage && m.Lineage != p.Lineage {
			return "", ErrProtectionChanged
		}
		return "", DetachDeletedProject(dir, p, err)
	}
	// A server write after this manifest must still wake the next subscription.
	if err := p.Exchange(c, dir, m, copy.read, copy.publish); err != nil {
		return "", DetachDeletedProject(dir, p, err)
	}
	// A failed status write cannot undo the exchange. The next success refreshes it.
	if err := copy.whileOpen(func() error {
		_ = SaveSuccessfulSync(dir, p)
		return nil
	}); err != nil {
		return "", err
	}
	return m.Cursor, nil
}
