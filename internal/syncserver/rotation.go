package syncserver

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strings"
	"time"

	"videron/internal/syncclient/protectwire"
)

const (
	defaultRollingLimit = 3
	maxRollingLimit     = 30
)

var (
	errRollingChanged = errors.New("backup retention changed")
	errRollingLimit   = errors.New("invalid backup retention")
	errRollingStorage = errors.New("invalid rolling backup storage")
)

type rollingItem struct {
	ID      string `json:"id"`
	Kind    string `json:"kind"`
	Created int64  `json:"created"`
	Path    string `json:"-"`
}

// The caller serializes access with the project's protection lock. Listing
// also finishes any interrupted retirement so protection cannot overlook
// a staged or expired plaintext copy.
func (c *projectCatalog) rollingList(dir string) (int, []rollingItem, error) {
	r, err := c.openRotation(dir, false)
	if err != nil {
		return 0, nil, err
	}
	if r == nil {
		return defaultRollingLimit, nil, nil
	}
	defer r.root.Close()
	base, err := filepath.Abs(r.root.Name())
	if err != nil {
		return 0, nil, err
	}
	for i, item := range r.Items {
		r.Items[i].Path = filepath.Join(base, item.ID)
	}
	return r.Limit, r.Items, nil
}

func (c *projectCatalog) rollingLimit(dir string, limit, expected int) error {
	if limit < 1 || limit > maxRollingLimit {
		return errRollingLimit
	}
	r, err := c.openRotation(dir, true)
	if err != nil {
		return err
	}
	defer r.root.Close()
	if expected != r.Limit {
		return errRollingChanged
	}
	if limit == r.Limit {
		return nil
	}
	r.Limit = limit
	return r.publish()
}

// Hold p.transfers exclusively and both p.mu and s.mu. As in protection, an
// immutable record's hash can be loaded lazily under those locks.
func (c *projectCatalog) rollingCapture(dir string, s *store, manual bool, now time.Time) error {
	if err := s.publicationError(); err != nil {
		return err
	}
	if s.main == "" && !manual {
		return nil
	}
	if !hexID.MatchString(s.lineage) || !hexID.MatchString(s.main) || len(s.files) >= protectwire.MaxRecords {
		return errRollingStorage
	}
	r, err := c.openRotation(dir, true)
	if err != nil {
		return err
	}
	defer r.root.Close()
	if source, err := s.root.Stat("."); err != nil || r.live == nil || !os.SameFile(source, r.live) {
		return errRollingStorage
	}
	if !manual && len(r.Items) > 0 && now.Before(time.UnixMilli(r.Items[0].Created).Add(24*time.Hour)) {
		return nil
	}
	if err = s.restorePage(0, len(s.paths)); err != nil {
		return err
	}
	digest := protectwire.Snapshot(s.lineage, s.main, s.projectName, s.files)
	if s.window.Version != "" {
		digest = sha256.Sum256(append(digest[:], s.window.Version...))
	}
	current := hex.EncodeToString(digest[:])
	if !manual && r.Last == current {
		return nil
	}
	var id [32]byte
	if _, err = rand.Read(id[:]); err != nil {
		return err
	}
	item := rollingItem{ID: hex.EncodeToString(id[:]), Kind: "auto", Created: now.UnixMilli()}
	if manual {
		item.Kind = "manual"
	}

	// Make the new directory recoverable before even its first plaintext byte.
	// A crash before publication leaves the previous list in force.
	r.Remove = []string{item.ID}
	if err = r.persist(); err != nil {
		return err
	}
	if err = r.capture(item.ID, s, dir); err != nil {
		return errors.Join(err, r.cleanup())
	}
	r.Items = append([]rollingItem{item}, r.Items...)
	r.Last = current
	r.Remove = nil
	return r.publish()
}

// Call only after the project tombstone is durable and requests have drained.
// Maintenance archives and backups of other projects are not in this catalog.
func (c *projectCatalog) purgeRolling(dir string) error {
	r, err := c.openRotation(dir, false)
	if err != nil || r == nil {
		return err
	}
	defer r.root.Close()
	for _, item := range r.Items {
		r.Remove = append(r.Remove, item.ID)
	}
	r.Items = nil
	r.Last = ""
	if err = r.publish(); err != nil {
		return err
	}
	if err = r.root.Remove(rotationIndex); err != nil {
		return err
	}
	if err = r.root.Close(); err != nil {
		return err
	}
	if err = c.data.Remove("rolling/" + dir); err != nil {
		return err
	}
	return syncDirectory(c.data, "rolling")
}

func (r *rotation) capture(id string, s *store, dir string) error {
	if err := r.root.Mkdir(id, 0700); err != nil {
		return err
	}
	dst, err := rotationDir(r.root, id, rotationExisting)
	if err != nil {
		return err
	}
	defer dst.Close()
	if info, err := dst.Stat("."); err != nil || r.checkDirectory(info) != nil {
		return errRollingStorage
	}
	var total int64
	copyFile := func(name, want string) error {
		src, err := openLogical(s.root, s.packed, name)
		if err != nil {
			return err
		}
		defer src.Close()
		st, err := src.Stat()
		if err != nil {
			return err
		}
		if st.Size() <= 0 || st.Size() > maxBytes || total > protectwire.MaxBytes-st.Size() {
			return errRollingStorage
		}
		total += st.Size()
		file, err := dst.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
		if err != nil {
			return err
		}
		n, err := io.Copy(file, io.LimitReader(src, st.Size()+1))
		if err == nil {
			err = file.Sync()
		}
		if closeErr := file.Close(); err == nil {
			err = closeErr
		}
		if err != nil {
			return err
		}
		actual, err := fileHash(dst, name)
		if err != nil {
			return err
		}
		if n != st.Size() || actual != want {
			return errRollingStorage
		}
		return nil
	}
	if err = copyFile("main-"+s.lineage, s.main); err != nil {
		return err
	}
	copyMeta := func(name, value string) error {
		sum := sha256.Sum256([]byte(value))
		return copyFile(name, hex.EncodeToString(sum[:]))
	}
	if s.window.Version != "" {
		raw, err := json.Marshal(s.window)
		if err != nil || len(raw) > maxWindowBytes || s.window.Pending != nil || s.window.Lineage != s.lineage {
			return errRollingStorage
		}
		sum := sha256.Sum256(raw)
		if err = copyFile(windowName, hex.EncodeToString(sum[:])); err != nil {
			return err
		}
	}
	if dir != "space" {
		if err = copyMeta("name", s.projectName); err != nil {
			return err
		}
	}
	if s.previousLineage != "" {
		marker := strings.Join([]string{s.previousLineage, s.lineage, s.main, s.protectionDigest}, "\n")
		if err = copyMeta(protectionMarker, marker); err != nil {
			return err
		}
	}
	for path, hash := range s.files {
		m := apiBlob.FindStringSubmatch(path)
		if m == nil || m[1] != s.lineage {
			return errRollingStorage
		}
		if err = copyFile(m[2]+"-"+m[3]+".json", hash); err != nil {
			return err
		}
	}
	if err = syncDirectory(dst, "."); err != nil {
		return err
	}
	return syncDirectory(r.root, ".")
}
