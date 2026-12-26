package syncserver

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"io"
	"net/http"
	"os"
	"strconv"
	"strings"

	"videron/internal/syncclient/protectwire"
)

type protection struct {
	protectwire.Header
	backups            *backupStore
	public             []byte
	batch              *backupBatch
	expectedBackups    int
	main               string
	salt               []byte
	objects, revisions int
	files              map[string]string
}

func (c *projectCatalog) serveProtection(w http.ResponseWriter, r *http.Request, p *namedProject, id string) {
	if !p.protect.TryLock() {
		http.Error(w, "protection in progress", http.StatusConflict)
		return
	}
	defer p.protect.Unlock()
	// The v1 protection transaction proves a complete history rewrite.
	// It has no authenticated mapping for retired revision IDs.
	p.data.mu.RLock()
	trimmed := p.data.window.Version != "" || p.data.window.Pending != nil
	p.data.mu.RUnlock()
	if trimmed {
		w.Header().Set("X-Videron-Protection-Blocked", "history-window")
		http.Error(w, "in-place protection requires complete history", http.StatusConflict)
		return
	}
	parent, dir := c.root, id
	if id == "" {
		parent, dir = c.data, "space"
	}
	backups, err := c.protectedBackups(dir)
	if err != nil {
		http.Error(w, "backup storage unavailable", http.StatusInsufficientStorage)
		return
	}
	switch r.Method {
	case http.MethodGet:
		count := 0
		if backups != nil {
			p.data.mu.RLock()
			lineage := p.data.lineage
			p.data.mu.RUnlock()
			var err error
			if count, err = backups.count(dir, lineage); err != nil {
				http.Error(w, "backup storage unavailable", http.StatusInsufficientStorage)
				return
			}
		}
		w.Header().Set("X-Videron-Backup-Count", strconv.Itoa(count))
		w.Header().Set("X-Videron-Backups", backups.mode())
		w.Header().Set("X-Videron-Protection", protectwire.Version)
		w.WriteHeader(http.StatusNoContent)
		return
	case http.MethodPut:
	default:
		w.Header().Set("Allow", "GET, PUT")
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	if r.ContentLength > protectwire.MaxBytes+int64(binary.Size(protectwire.Header{})+protectwire.MaxRecords*binary.Size(protectwire.Record{})) {
		http.Error(w, "project too large", http.StatusRequestEntityTooLarge)
		return
	}
	public, err := backups.publicKey(r.Header)
	if err != nil {
		http.Error(w, "invalid backup policy or key", http.StatusBadRequest)
		return
	}
	counts := r.Header.Values("X-Videron-Backup-Count")
	expected, err := strconv.Atoi(r.Header.Get("X-Videron-Backup-Count"))
	if len(counts) != 1 || err != nil || expected < 0 || strconv.Itoa(expected) != counts[0] || backups == nil && expected != 0 {
		http.Error(w, "invalid backup count", http.StatusBadRequest)
		return
	}
	next := protection{backups: backups, public: public, expectedBackups: expected}
	previous := r.Header.Get("X-Videron-Lineage")
	if !hexID.MatchString(previous) || binary.Read(r.Body, binary.BigEndian, &next.Header) != nil ||
		!hexID.MatchString(string(next.Lineage[:])) || string(next.Lineage[:]) == previous ||
		next.Count < 3 || next.Count > protectwire.MaxRecords {
		http.Error(w, "invalid protection header", http.StatusBadRequest)
		return
	}
	s := p.data
	s.mu.RLock()
	allowed := previous == s.lineage && s.previousLineage == "" && s.protectionSalt == nil && s.main != "" && s.window.Version == ""
	s.mu.RUnlock()
	if !allowed {
		http.Error(w, "different space", http.StatusConflict)
		return
	}
	stage := protectionStage(dir)
	if err := parent.Mkdir(stage, 0700); err != nil {
		http.Error(w, "cannot stage project", http.StatusInternalServerError)
		return
	}
	// Only the new ciphertext ever lives under stage. A retained plaintext
	// backup, if any, belongs exclusively to the recovery protocol.
	defer parent.RemoveAll(stage)
	if status := next.receive(parent, stage, r.Body); status != 0 {
		if p.stop.Err() != nil {
			writeGone(w)
		} else {
			http.Error(w, http.StatusText(status), status)
		}
		return
	}
	unlock, allowed := beginDeviceCommit(r)
	if !allowed {
		http.Error(w, "authentication required", http.StatusUnauthorized)
		return
	}
	defer unlock()
	status := next.commit(parent, dir, previous, p)
	if status == http.StatusGone {
		writeGone(w)
	} else if status != 0 {
		http.Error(w, http.StatusText(status), status)
	} else {
		w.Header().Set("X-Videron-Protected", next.main)
		w.Header().Set("X-Videron-Backup-Count", strconv.Itoa(next.expectedBackups))
		w.Header().Set("X-Videron-Backups", backups.mode())
		w.WriteHeader(http.StatusNoContent)
	}
}

func (next *protection) receive(parent *os.Root, stage string, src io.Reader) int {
	root, err := parent.OpenRoot(stage)
	if err != nil {
		return http.StatusInternalServerError
	}
	defer root.Close()
	next.files = make(map[string]string)
	lineage := string(next.Lineage[:])
	var total int64
	for i := uint32(0); i < next.Count; i++ {
		var rec protectwire.Record
		if binary.Read(src, binary.BigEndian, &rec) != nil || rec.Size < 1 ||
			!hexID.MatchString(string(rec.ID[:])) || (rec.Kind == 'm') != (i == 0) {
			return http.StatusBadRequest
		}
		if rec.Size > maxBytes || total > protectwire.MaxBytes-rec.Size {
			return http.StatusRequestEntityTooLarge
		}
		total += rec.Size
		var kind string
		switch rec.Kind {
		case 'm':
			if rec.ID != next.Lineage {
				return http.StatusBadRequest
			}
		case 'o':
			kind = "objects"
			next.objects++
		case 'r':
			kind = "revisions"
			next.revisions++
		default:
			return http.StatusBadRequest
		}
		name := "main-" + lineage
		digest := hex.EncodeToString(rec.Digest[:])
		if i == 0 {
			next.main = digest
		} else {
			file := string(rec.ID[:]) + ".json"
			name = kind + "-" + file
			path := ".videron-sync/" + lineage + "/" + kind + "/" + file
			if _, duplicate := next.files[path]; duplicate {
				return http.StatusBadRequest
			}
			next.files[path] = digest
		}
		limited := &io.LimitedReader{R: src, N: rec.Size}
		temp, actual, err := stageFile(root, limited)
		if err != nil {
			return http.StatusInternalServerError
		}
		if limited.N != 0 || actual != digest {
			return http.StatusBadRequest
		}
		salt, err := encryptedFileSalt(root, temp, i == 0)
		if err != nil || i != 0 && !bytes.Equal(salt, next.salt) {
			return http.StatusBadRequest
		}
		next.salt = salt
		if err = root.Rename(temp, name); err != nil {
			return http.StatusInternalServerError
		}
	}
	var extra [1]byte
	if n, err := io.ReadFull(src, extra[:]); n != 0 || !errors.Is(err, io.EOF) ||
		next.objects == 0 || next.revisions == 0 {
		return http.StatusBadRequest
	}
	return 0
}

func encryptedFileSalt(root *os.Root, name string, main bool) ([]byte, error) {
	f, err := regularFile(root, name)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil {
		return nil, err
	}
	return protectwire.EnvelopeSalt(f, info.Size(), main)
}

// Recognize projects born encrypted too. Older clients send arbitrary opaque
// bootstraps, so the strict envelope check only applies to Videron's vault.
func bootstrapSalt(root *os.Root, name string) ([]byte, error) {
	f, err := regularFile(root, name)
	if err != nil {
		return nil, err
	}
	const encrypted = `{"vault":"videron.space"`
	var prefix [len(encrypted)]byte
	_, err = io.ReadFull(f, prefix[:])
	f.Close()
	if err != nil && !errors.Is(err, io.EOF) && !errors.Is(err, io.ErrUnexpectedEOF) {
		return nil, err
	}
	if string(prefix[:]) != encrypted {
		return nil, nil
	}
	return encryptedFileSalt(root, name, true)
}

func (s *store) checkProtection(name, hash string, main bool) ([]byte, bool) {
	s.mu.RLock()
	salt, bootstrap := s.protectionSalt, s.main
	s.mu.RUnlock()
	if main {
		if salt != nil {
			return salt, hash == bootstrap // encrypted bootstraps are immutable
		}
		incoming, err := bootstrapSalt(s.root, name)
		// Changing just the bootstrap would leave all prior revisions in
		// plaintext. Existing workspaces must use the complete transaction.
		return incoming, err == nil && (incoming == nil || bootstrap == "")
	}
	if salt == nil {
		return nil, true
	}
	incoming, err := encryptedFileSalt(s.root, name, false)
	return salt, err == nil && bytes.Equal(salt, incoming)
}

// Keep ordinary transfers and event subscribers running throughout staging.
// Fail on concurrent open files instead of waiting on a stalled connection.
func (next *protection) commit(parent *os.Root, dir, previous string, p *namedProject) int {
	if !p.transfers.TryLock() {
		return http.StatusConflict
	}
	defer p.transfers.Unlock()
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.stop.Err() != nil {
		return http.StatusGone
	}
	s := p.data
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.window.Version != "" || s.window.Pending != nil {
		return http.StatusConflict
	}
	if s.publicationError() != nil || s.restorePage(0, len(s.paths)) != nil {
		return http.StatusInternalServerError
	}
	if previous != s.lineage || s.previousLineage != "" ||
		next.Previous != protectwire.Snapshot(s.lineage, s.main, s.projectName, s.files) {
		return http.StatusPreconditionFailed
	}
	// Require the canonical cleartext bootstrap. In particular, a project
	// created encrypted (without a migration marker) cannot be replaced.
	f, err := regularFile(s.root, "main-"+previous)
	if err != nil {
		return http.StatusInternalServerError
	}
	const plain = `{"format":"videron.space","version":1,"space":`
	var prefix [len(plain)]byte
	_, err = io.ReadFull(f, prefix[:])
	f.Close()
	if err != nil || string(prefix[:]) != plain {
		return http.StatusConflict
	}
	var revisions int
	for path := range s.files {
		if strings.Contains(path, "/revisions/") {
			revisions++
		}
	}
	// Every old object (even orphans), every branch and the encrypted
	// migration marker must survive. Graph authentication is client-side.
	if next.revisions < revisions || next.objects < len(s.files)-revisions+1 {
		return http.StatusBadRequest
	}
	next.batch, err = next.backups.prepare(dir, previous, next.public, next.salt, nil)
	if err != nil {
		return http.StatusInsufficientStorage
	}
	defer next.batch.close()
	if next.batch != nil && len(next.batch.Digests) != next.expectedBackups {
		return http.StatusPreconditionFailed
	}
	if err = next.batch.journal(parent, protectionStage(dir)); err != nil {
		return http.StatusInsufficientStorage
	}
	if err := next.replace(parent, dir, s); err != nil {
		if s.retirement != nil {
			return http.StatusServiceUnavailable
		}
		return http.StatusInternalServerError
	}
	return 0
}
