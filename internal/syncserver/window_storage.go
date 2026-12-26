package syncserver

import (
	"bytes"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"io/fs"
	"maps"
	"strings"

	"videron/internal/projectbackup"
)

var errInvalidWindow = errors.New("invalid history window")

// A single durable rename commits the decision. Until deletions have reached
// disk the same file also contains the exact scoped names and byte digests to
// finish, with a checksum against accidental journal corruption. A subsequent
// rename drops this transient information. No revision payloads are archived.
type pendingWindow struct {
	Main       string            `json:"main"`
	Head       string            `json:"head"`
	HeadDigest string            `json:"headDigest"`
	Drop       map[string]string `json:"drop"`
	Checksum   string            `json:"checksum,omitempty"`
}

const maxWindowJournal = maxWindowBytes + 4*maxWindowRequest

func windowChecksum(w historyWindow) string {
	p := *w.Pending
	p.Checksum = ""
	w.Pending = &p
	raw, _ := json.Marshal(w)
	sum := sha256.Sum256(raw)
	return hex.EncodeToString(sum[:])
}

func (s *store) planWindow(c windowCut) (historyWindow, error) {
	var nonce [32]byte
	rand.Read(nonce[:])
	next := historyWindow{Lineage: s.lineage, Version: hex.EncodeToString(nonce[:]), Retired: make(map[string][]string, len(s.window.Retired)+len(c.Retire))}
	maps.Copy(next.Retired, s.window.Retired)
	for id, parents := range c.Retire {
		if _, known := next.Retired[id]; known {
			return historyWindow{}, errInvalidWindow
		}
		next.Retired[id] = parents
	}
	if !projectbackup.ValidRetiredGraph(next.Retired) {
		return historyWindow{}, errInvalidWindow
	}
	clean, _ := json.Marshal(next)
	if len(clean) > maxWindowBytes {
		return historyWindow{}, errInvalidWindow
	}
	pending := &pendingWindow{Main: s.main, Head: c.Head, Drop: make(map[string]string)}
	next.Pending = pending
	prefix := ".videron-sync/" + s.lineage + "/"
	for id := range c.Retire {
		pending.Drop[prefix+"revisions/"+id+".json"] = ""
	}
	for _, id := range c.Objects {
		if !hexID.MatchString(id) {
			return historyWindow{}, errInvalidWindow
		}
		path := prefix + "objects/" + id + ".json"
		if _, duplicate := pending.Drop[path]; duplicate {
			return historyWindow{}, errInvalidWindow
		}
		pending.Drop[path] = ""
	}
	if err := s.checkWindowFiles(next, false); err != nil {
		return historyWindow{}, err
	}
	pending.Checksum = windowChecksum(next)
	return next, nil
}

// Verify every target before the first unlink. Recovery may find an exact
// subset already absent, but a replaced file or different bootstrap stops it.
func (s *store) checkWindowFiles(w historyWindow, recovering bool) error {
	p := w.Pending
	if w.Lineage != s.lineage || s.lineage == "" || p.Main != s.main || !hexID.MatchString(p.Head) || len(p.Drop) == 0 {
		return errInvalidWindow
	}
	if actual, err := fileHash(s.root, "main-"+s.lineage); err != nil || actual != p.Main {
		return errInvalidWindow
	}
	if recovering && p.Checksum != windowChecksum(w) {
		return errInvalidWindow
	}
	revisions, objects := 0, 0
	head := false
	objectPrefix := ".videron-sync/" + s.lineage + "/objects/"
	for path, indexed := range s.files {
		if _, remove := p.Drop[path]; remove {
			continue
		}
		// All indexed paths were checked at upload or discovery. Avoid
		// allocating regexp captures for potentially thousands of live objects.
		if strings.HasPrefix(path, objectPrefix) {
			objects++
			continue
		}
		m := apiBlob.FindStringSubmatch(path)
		if m == nil || m[1] != s.lineage || m[2] != "revisions" {
			return errInvalidWindow
		}
		if _, retired := w.Retired[m[3]]; retired {
			return errInvalidWindow
		}
		revisions++
		if m[3] == p.Head {
			actual, err := s.recordHash("revisions-" + p.Head + ".json")
			if err != nil || (indexed != "" && indexed != actual) || (recovering && actual != p.HeadDigest) {
				return errInvalidWindow
			}
			p.HeadDigest = actual
			head = true
		}
	}
	if !head || revisions != windowDepth || objects == 0 {
		return errInvalidWindow
	}
	for path, want := range p.Drop {
		m := apiBlob.FindStringSubmatch(path)
		if m == nil || m[1] != s.lineage || (m[2] == "revisions" && w.Retired[m[3]] == nil) {
			return errInvalidWindow
		}
		if recovering && !hexID.MatchString(want) {
			return errInvalidWindow
		}
		indexed, exists := s.files[path]
		if !exists {
			if recovering {
				continue
			}
			return errInvalidWindow
		}
		actual, err := s.recordHash(m[2] + "-" + m[3] + ".json")
		if err != nil {
			return err
		}
		if (indexed != "" && indexed != actual) || (recovering && actual != want) {
			return errInvalidWindow
		}
		p.Drop[path] = actual
	}
	return nil
}

func (s *store) persistWindow(w historyWindow) error {
	raw, err := json.Marshal(w)
	if err != nil {
		return err
	}
	if len(raw) > maxWindowJournal || (w.Pending == nil && len(raw) > maxWindowBytes) {
		return errInvalidWindow
	}
	tmp, _, err := stageFile(s.root, bytes.NewReader(raw))
	if err != nil {
		return err
	}
	if err = s.root.Rename(tmp, windowName); err != nil {
		_ = s.root.Remove(tmp)
		return err
	}
	if err := s.durability.publish(s.root, "."); err != nil {
		// A failed sync after rename requires recovery. A failed stage or
		// rename above still leaves the original store fully usable.
		s.retirement = err
		return err
	}
	return nil
}

// Called only after validating the complete target set and syncing the
// pending journal, under the exclusive transfer lock or during startup.
func (s *store) finishWindow(w historyWindow, retired map[string][]string) error {
	drop := w.Pending.Drop
	if err := s.compactPacks(drop, len(s.packed) == 0); err != nil {
		return err
	}
	for path, digest := range drop {
		t, ok := recordTarget(path)
		if !ok || t.lineage != s.lineage {
			return errInvalidWindow
		}
		if err := removeVerified(s.root, t.name, digest, maxBytes); err != nil {
			return err
		}
	}
	if err := s.durability.publish(s.root, "."); err != nil {
		return err
	}
	w.Pending = nil
	if err := s.persistWindow(w); err != nil {
		return err
	}
	s.advanceWindow(w, drop, retired)
	return nil
}

func (s *store) loadWindow(view *packView) error {
	f, err := regularFile(s.root, windowName)
	if errors.Is(err, fs.ErrNotExist) {
		if view != nil {
			return errPack
		}
		return nil
	}
	if err != nil {
		return err
	}
	raw, err := io.ReadAll(io.LimitReader(f, maxWindowJournal+1))
	_ = f.Close()
	if err != nil {
		return err
	}
	var w historyWindow
	if len(raw) > maxWindowJournal || json.Unmarshal(raw, &w) != nil || w.Lineage != s.lineage || !hexID.MatchString(w.Lineage) || !hexID.MatchString(w.Version) || !projectbackup.ValidRetiredGraph(w.Retired) {
		return errInvalidWindow
	}
	canonical, _ := json.Marshal(w)
	if !bytes.Equal(raw, canonical) {
		return errInvalidWindow
	}
	if w.Pending != nil {
		if err := s.checkWindowFiles(w, true); err != nil {
			return err
		}
		if err := s.recoverPacks(view); err != nil {
			return err
		}
		return s.finishWindow(w, nil)
	}
	if len(raw) > maxWindowBytes {
		return errInvalidWindow
	}
	revisions := 0
	for path := range s.files {
		m := apiBlob.FindStringSubmatch(path)
		if m[2] == "revisions" {
			if _, retired := w.Retired[m[3]]; retired {
				return errInvalidWindow
			}
			revisions++
		}
	}
	if revisions < windowDepth || revisions == len(s.files) {
		return errInvalidWindow
	}
	s.window = w
	if err := s.recoverPacks(view); err != nil {
		return err
	}
	return s.compactPacks(nil, len(s.packed) == 0)
}
