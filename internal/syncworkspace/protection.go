package syncworkspace

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"net/http"
	"os"
	"path/filepath"
	"time"

	"videron/internal/syncclient"
	"videron/internal/vault"
	"videron/internal/workspacestore"
)

var ErrProtectionChanged = errors.New("VD_SPACE_PROTECTED_REMOTE")
var ErrProtectionPending = errors.New("VD_SPACE_PROTECTION_PENDING")

type ProtectionResult struct {
	Head           string `json:"head"`
	CleanupPending bool   `json:"cleanupPending"`
	ProfilePending bool   `json:"profilePending"`
	ServerBackups  string `json:"serverBackups,omitempty"`
}

// Only the encrypted local file can finish switching a saved connection.
// Never follow an arbitrary lineage suggested by a remote manifest.
func recoverProtection(p *syncclient.Profile, s *workspacestore.Session) {
	if s.Key() != nil && p.PendingProtection != "" && s.Lineage() == p.PendingProtection {
		p.Lineage, p.PendingProtection = p.PendingProtection, ""
		p.LastSync, p.SyncedHead = 0, ""
	}
}

func matchesRevision(s *workspacestore.Session, expected string) bool {
	if expected != "" && s.PatchRevision() == expected {
		return true
	}
	// A background poll can initialize history after the UI read a snapshot.
	digest := sha256.Sum256([]byte(s.Payload()))
	return expected == "snapshot:"+hex.EncodeToString(digest[:])
}

func Protect(dir, password, expected string, connected, adopt bool, use FolderAccess) (ProtectionResult, error) {
	return ProtectWithProgress(dir, password, expected, connected, adopt, use, func(string) {}, syncclient.BackupPolicy{})
}

// ProtectWithProgress upgrades one open workspace in place. The caller serializes server
// mutations. Local locks cover only disk operations, never an HTTP round trip.
func ProtectWithProgress(dir, password, expected string, connected, adopt bool, use FolderAccess, report func(string), backupPolicy syncclient.BackupPolicy) (ProtectionResult, error) {
	var result ProtectionResult
	report("prepare")
	p, err := LoadProfile(dir)
	if err != nil {
		return result, err
	}
	if (p != nil) != connected || (adopt && !connected) {
		return result, syncclient.ErrChanged
	}
	source := workingCopy{dir: dir, access: use.withSession}
	var baseline string
	err = use.withSession(dir, func(s *workspacestore.Session) error {
		if s.Key() != nil || !matchesRevision(s, expected) {
			return syncclient.ErrChanged
		}
		lineage, err := s.EnsureLineage()
		if err != nil {
			return err
		}
		if p != nil && p.Lineage != lineage {
			return syncclient.ErrSpace
		}
		source.session = s
		baseline = s.PatchRevision()
		return nil
	})
	if err != nil {
		return result, err
	}
	var m syncclient.Manifest
	var client *http.Client
	if connected {
		report("download")
		client = p.Client()
		defer client.CloseIdleConnections()
		m, err = p.Manifest(client)
		if err != nil {
			return result, err
		}
		if m.Lineage != p.Lineage {
			if m.PreviousLineage != p.Lineage {
				return result, syncclient.ErrSpace
			}
			if !adopt {
				return result, ErrProtectionChanged
			}
		} else {
			if adopt {
				return result, syncclient.ErrChanged
			}
			if err = p.PullForProtection(client, dir, m, source.read, source.publish); err != nil {
				return result, err
			}
			bootstrap, e := p.ProtectionBootstrap(client, m.Main)
			if e != nil {
				return result, e
			}
			err = source.whileOpen(func() error {
				return workspacestore.WithWriteLock(source.session.Path(), func() error {
					return source.session.IncludeProtectionBootstrap(bootstrap)
				})
			})
			clear(bootstrap)
			if err != nil {
				return result, err
			}
		}
	}
	var stage *workspacestore.Protection
	defer func() {
		if stage != nil {
			stage.Close()
		}
	}()
	locked := func(action func(*workspacestore.Session, *FolderConnection) error) error {
		return use(dir, func(s *workspacestore.Session, conn *FolderConnection) error {
			if s != source.session || s.PatchRevision() != baseline || s.Key() != nil {
				return syncclient.ErrChanged
			}
			return workspacestore.WithWriteLock(s.Path(), func() error { return action(s, conn) })
		})
	}
	if adopt {
		if p.PendingProtection == m.Lineage {
			report("recover")
			err = locked(func(s *workspacestore.Session, _ *FolderConnection) error {
				var e error
				stage, e = s.ResumeProtection(password, m.Lineage)
				return e
			})
			if err != nil && !errors.Is(err, workspacestore.ErrMissing) {
				return result, err
			}
		}
		if stage == nil {
			report("download")
			temp, e := os.MkdirTemp(dir, ".videron-adopt-*")
			if e != nil {
				return result, e
			}
			defer os.RemoveAll(temp)
			remote := *p
			remote.Lineage = m.Lineage
			if e = remote.DownloadMain(client, filepath.Join(temp, workspacestore.Filename), m.Main, workspacestore.PublishNewFile); e != nil {
				return result, e
			}
			if e = remote.Exchange(client, temp, m, nil, workspacestore.PublishNewFile); e != nil {
				return result, e
			}
			report("encrypt")
			err = locked(func(s *workspacestore.Session, _ *FolderConnection) error {
				var e error
				stage, e = s.AdoptProtection(password, temp)
				return e
			})
		}
	} else {
		report("encrypt")
		err = locked(func(s *workspacestore.Session, _ *FolderConnection) error {
			var e error
			stage, e = s.PrepareProtection(password)
			return e
		})
	}
	if err != nil {
		return result, err
	}
	next := stage.Staged()
	if next.Key() == nil || (adopt && next.Lineage() != m.Lineage) {
		return result, vault.ErrCorrupt
	}
	if connected {
		report("verify")
		// Persist the intended switch before sending anything. A crash can now
		// leave either main on disk without losing the connection to the project.
		err = locked(func(_ *workspacestore.Session, _ *FolderConnection) error {
			if e := stage.Verify(); e != nil {
				return e
			}
			p.PendingProtection = next.Lineage()
			return StoreProfile(dir, *p)
		})
		if err != nil {
			return result, err
		}
		if !adopt {
			report("upload")
			client.Timeout = 15 * time.Minute
			read := func(_ string, lineage, kind, id string) (raw []byte, e error) {
				e = source.whileOpen(func() error {
					if source.session.PatchRevision() != baseline {
						return syncclient.ErrChanged
					}
					raw, e = next.TransferRecord(lineage, kind, id)
					return e
				})
				return
			}
			result.ServerBackups, err = p.ProtectWithBackups(client, m, filepath.Dir(next.Path()), next.Lineage(), read, next.Key(), report, backupPolicy)
			if err != nil {
				if errors.Is(err, syncclient.ErrOffline) {
					stage.Keep()
					return result, ErrProtectionPending
				}
				return result, err
			}
			stage.Keep()
		}
	}
	report("commit")
	err = locked(func(s *workspacestore.Session, conn *FolderConnection) error {
		e := stage.Commit()
		if !stage.Committed() {
			return e
		}
		result.Head = s.PatchRevision()
		result.CleanupPending = e != nil
		conn.index = nil
		if connected {
			recoverProtection(p, s)
			if adopt {
				// There may be local offline branches still awaiting upload.
				result.ProfilePending = StoreProfile(dir, *p) != nil
			} else {
				p.SyncedHead = s.Head()
				result.ProfilePending = SaveSuccessfulSync(dir, p) != nil
			}
		}
		return nil
	})
	if err != nil && connected && !adopt {
		return result, ErrProtectionPending
	}
	return result, err
}
