package syncworkspace

import (
	"context"
	"errors"
	"path/filepath"
	"sync"

	"videron/internal/syncclient"
	"videron/internal/workspacestore"
)

// FolderAccess holds the open workspace and connection state stable for action.
type FolderAccess func(folder string, action func(*workspacestore.Session, *FolderConnection) error) error

// FolderConnection keeps the manifest cache for one open working copy.
// A fresh session starts with an empty cache.
type FolderConnection struct {
	index *syncclient.IndexCache
}

type ServerConnectionInfo struct {
	Address            string `json:"address"`
	Transport          string `json:"transport,omitempty"`
	LastSync           int64  `json:"lastSync,omitempty"`
	UploadState        string `json:"uploadState,omitempty"` // Empty until the first known revision is acknowledged.
	ProjectID          string `json:"projectId,omitempty"`
	ProjectName        string `json:"projectName,omitempty"`
	AutoConnect        bool   `json:"autoConnect"`
	KeyExchange        string `json:"keyExchange,omitempty"`
	TLSVersion         string `json:"tlsVersion,omitempty"`
	PostQuantum        bool   `json:"postQuantum"`
	RequirePostQuantum bool   `json:"requirePostQuantum"`
}

func ConnectionInfo(dir string, use FolderAccess) (ServerConnectionInfo, error) {
	var info ServerConnectionInfo
	profile, err := LoadProfile(dir)
	if err != nil || profile == nil {
		return info, err
	}
	err = use(dir, func(current *workspacestore.Session, _ *FolderConnection) error {
		recoverProtection(profile, current)
		if current.Lineage() == profile.Lineage {
			info = ServerConnectionInfo{
				Address: profile.Address, Transport: profile.Transport, LastSync: profile.LastSync,
				ProjectID: profile.ProjectID, ProjectName: profile.ProjectName, AutoConnect: !profile.ManualConnect,
				RequirePostQuantum: profile.RequirePostQuantum,
			}
			if profile.SyncedHead != "" {
				info.UploadState = "pending"
				if current.Head() == profile.SyncedHead {
					info.UploadState = "confirmed"
				}
			}
			if !profile.RequirePostQuantum || profile.PostQuantum {
				info.KeyExchange, info.TLSVersion, info.PostQuantum = profile.KeyExchange, profile.TLSVersion, profile.PostQuantum
			}
		}
		return nil
	})
	return info, err
}

func SetAutoConnect(folder string, enabled bool, use FolderAccess) error {
	return use(folder, func(current *workspacestore.Session, _ *FolderConnection) error {
		dir := filepath.Dir(current.Path())
		profile, err := LoadProfile(dir)
		if err != nil {
			return err
		}
		if profile == nil || profile.Lineage != current.Lineage() {
			return syncclient.ErrChanged
		}
		manual := !enabled
		if manual == profile.ManualConnect {
			return nil
		}
		profile.ManualConnect = manual
		return StoreProfile(dir, *profile)
	})
}

type serverWatch struct {
	policy string
	cancel context.CancelFunc
}

// Watches lets a policy change interrupt only long polls to the affected
// endpoint. Admission and cancellation share a lock so a stale poll cannot
// start after enabling the requirement.
type Watches struct {
	mu     sync.Mutex
	active map[*serverWatch]bool
}

func (w *Watches) SetRequirePostQuantum(folder string, enabled bool, expectedAddress string, use FolderAccess) error {
	return use(folder, func(current *workspacestore.Session, _ *FolderConnection) error {
		w.mu.Lock()
		defer w.mu.Unlock()
		profile, err := LoadProfile(filepath.Dir(current.Path()))
		if err != nil {
			return err
		}
		if profile == nil || profile.Lineage != current.Lineage() || profile.Address != expectedAddress {
			return syncclient.ErrChanged
		}
		if profile.RequirePostQuantum == enabled {
			return nil
		}
		path, err := policyPath(profile.Address)
		if err != nil {
			return err
		}
		if err = storeTransportPolicy(profile.Address, enabled); err != nil {
			return err
		}
		for poll := range w.active {
			if poll.policy == path {
				poll.cancel()
			}
		}
		return nil
	})
}

func (w *Watches) start(dir string) (*syncclient.Profile, context.Context, func(), error) {
	w.mu.Lock()
	defer w.mu.Unlock()
	profile, err := LoadProfile(dir)
	if err != nil || profile == nil {
		return nil, nil, nil, err
	}
	path, err := policyPath(profile.Address)
	if err != nil {
		return nil, nil, nil, err
	}
	ctx, cancel := context.WithCancel(context.Background())
	poll := &serverWatch{policy: path, cancel: cancel}
	if w.active == nil {
		w.active = make(map[*serverWatch]bool)
	}
	w.active[poll] = true
	return profile, ctx, func() {
		cancel()
		w.mu.Lock()
		delete(w.active, poll)
		w.mu.Unlock()
	}, nil
}

// WaitForChange leaves the connection lock available for saves and exchanges
// while the server waits to report a new cursor.
func (w *Watches) WaitForChange(dir, cursor string, use FolderAccess, connectionLock sync.Locker) (string, error) {
	var lineage string
	err := use(dir, func(current *workspacestore.Session, _ *FolderConnection) error {
		lineage = current.Lineage()
		return nil
	})
	if err != nil {
		return "", err
	}
	profile, ctx, done, err := w.start(dir)
	if err != nil || profile == nil {
		return "", err
	}
	defer done()
	if lineage != profile.Lineage {
		return "", syncclient.ErrSpace
	}
	client := profile.Client()
	defer client.CloseIdleConnections()
	next, err := profile.WaitChangeContext(ctx, client, cursor)
	deleted := errors.Is(err, syncclient.ErrProjectDeleted)
	if deleted {
		connectionLock.Lock()
		defer connectionLock.Unlock()
	}
	if ctx.Err() != nil {
		// A local policy change retires this watch. Its replacement
		// will read the new policy and subscribe after the next exchange.
		return "", nil
	}
	if deleted {
		return "", DetachDeletedProject(dir, profile, err)
	}
	return next, err
}

// Disconnect forgets the manifest and removes the saved credential. A closed
// copy can be disconnected without having a manifest cache.
func Disconnect(dir string, connection *FolderConnection) error {
	if connection != nil {
		connection.index = nil
	}
	return RemoveProfile(dir)
}
