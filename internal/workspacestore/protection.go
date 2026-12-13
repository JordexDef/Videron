package workspacestore

import (
	"crypto/sha256"
	"errors"
	"os"
	"path/filepath"
	"slices"

	"videron/internal/vault"
)

// The caller holds WithWriteLock on the source while preparing, verifying and
// committing. Network transfers use only Staged and may release the lock.
type Protection struct {
	source, staged *Session
	before, after  []string
	owned, keep    bool
	committed      bool
}

func (p *Protection) Staged() *Session { return p.staged }
func (p *Protection) Committed() bool  { return p.committed }

// Keep retains the encrypted stage when a server may have committed but the
// acknowledgement did not arrive. Close still forgets the in-memory key.
func (p *Protection) Keep() { p.keep = true }

func (p *Protection) Close() {
	if p == nil || p.staged == nil {
		return
	}
	next := p.staged
	p.staged = nil
	defer next.key.Forget()
	if p.owned && (!p.keep || p.committed) {
		// Never recursively remove a resumed directory. It may now contain
		// user files or have been replaced by a cloud client.
		dir := filepath.Dir(next.path)
		if replicaDir(dir, false) == nil && (next.info == nil || next.verifyCurrent() == nil) &&
			next.retireArchive(nil) == nil && (next.info == nil || deleteSpaceFile(next) == nil) {
			_ = os.Remove(dir)
		}
	}
}

func (s *Session) protectionDir(lineage string) string {
	return filepath.Join(filepath.Dir(s.path), ".videron-protect-"+lineage)
}

func (s *Session) PrepareProtection(password string) (*Protection, error) {
	if s.key != nil {
		return nil, ErrSpaceIdentity
	}
	lineage, err := newLineage()
	if err != nil {
		return nil, err
	}
	key, err := vault.NewKey(password)
	if err != nil {
		return nil, err
	}
	dir := s.protectionDir(lineage)
	if err = os.Mkdir(dir, 0700); err != nil {
		key.Forget()
		return nil, err
	}
	next := &Session{store: s.store, path: filepath.Join(dir, Filename), key: key}
	next.sync.meta.Lineage = lineage
	p := &Protection{source: s, staged: next, owned: true}
	if err = next.graphDirs(true); err == nil {
		_, err = next.putRecord("objects", protectionMarker(s.Lineage()))
	}
	if err == nil {
		err = p.prepare()
	}
	if err != nil {
		p.Close()
		return nil, err
	}
	return p, nil
}

// ResumeProtection reuses the same salt, lineage and encrypted records after
// a disconnect. A missing stage can be recovered via AdoptProtection instead.
func (s *Session) ResumeProtection(password, newLineage string) (*Protection, error) {
	if !validSyncID(newLineage) || s.Lineage() == newLineage {
		return nil, ErrSpaceIdentity
	}
	dir := s.protectionDir(newLineage)
	if err := replicaDir(dir, false); err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return nil, ErrMissing
		}
		return nil, err
	}
	return s.adoptProtection(password, dir, newLineage)
}

// AdoptProtection takes a private downloaded directory owned by the caller.
// Local offline edits are re-keyed into that graph. Preserve the active cursor
// so the ordinary Poll/CommitMerge flow can surface any divergent remote tip.
func (s *Session) AdoptProtection(password, newDir string) (*Protection, error) {
	return s.adoptProtection(password, newDir, "")
}

func (s *Session) adoptProtection(password, dir, expected string) (*Protection, error) {
	if s.key != nil || password == "" || SessionID(dir) == SessionID(filepath.Dir(s.path)) {
		return nil, ErrSpaceIdentity
	}
	if err := replicaDir(dir, false); err != nil {
		return nil, err
	}
	next, _, err := s.store.Open(dir, password, nil)
	if err != nil {
		return nil, err
	}
	if expected != "" && next.Lineage() != expected {
		next.key.Forget()
		return nil, ErrSpaceIdentity
	}
	p := &Protection{source: s, staged: next, owned: expected != "", keep: true}
	if err = next.verifyProtectedArchive(s.Lineage()); err == nil {
		err = p.prepare()
	}
	if err != nil {
		p.Close()
		return nil, err
	}
	return p, nil
}

func (p *Protection) prepare() error {
	s, next := p.source, p.staged
	if err := s.verifyCurrent(); err != nil {
		return err
	}
	if err := s.initReplica(); err != nil {
		return err
	}
	if err := s.importMain(true); err != nil {
		return err
	}
	before, err := projectRecords(s)
	if err != nil {
		return err
	}
	p.before = before
	meta, err := rewriteArchive(s, next, before)
	if err != nil {
		return err
	}
	if next.Head() != "" {
		graph := next.sync.parents
		if commonBase(ancestors(meta.Head, graph), ancestors(next.Head(), graph), graph) == "" {
			return ErrSpaceIdentity
		}
	}
	if err = next.checkHead(meta, s.Payload()); err != nil {
		return err
	}
	if next.info == nil {
		raw, err := s.store.encodeTrackedSpace(s.Payload(), meta, next.key)
		if err != nil {
			return err
		}
		defer clear(raw)
		next.info, err = WriteAtomicInDir(next.path, raw, ".videron-space-*.tmp", PublishNewFile)
		if err != nil {
			return err
		}
		next.digest = sha256.Sum256(raw)
	} else if next.Head() != meta.Head {
		if err = next.publishMain(s.Payload(), meta); err != nil {
			return err
		}
	}
	next.sync.meta, next.sync.payload = meta, s.Payload()
	next.sync.imported, next.sync.diskHead = next.digest, meta.Head
	next.sync.initialized, next.sync.mainStamped = true, true
	p.after, err = projectRecords(next)
	if err != nil {
		return err
	}
	return p.Verify()
}

// Revalidate both sides before server publication and again before replacing
// the user's copy. A matching main alone cannot rule out newly arrived edits.
func (p *Protection) Verify() error {
	if p.committed || p.staged == nil {
		return errInvalid
	}
	if err := p.source.verifyArchive(p.before); err != nil {
		return err
	}
	return p.staged.verifyArchive(p.after)
}

func (s *Session) verifyArchive(expected []string) error {
	if err := s.verifyCurrent(); err != nil {
		return err
	}
	actual, err := projectRecords(s)
	if err != nil {
		return err
	}
	if !slices.Equal(actual, expected) {
		return errChanged
	}
	for _, name := range actual {
		kind, id := recordParts(name)
		raw, err := s.readRecord(kind, id)
		clear(raw)
		if err != nil {
			return err
		}
	}
	return nil
}

// Publish immutable encrypted records before swapping the main. Keep the
// complete stage available throughout: a crash can be retried on either side
// of the atomic main replacement, without moving plaintext into a backup.
func (p *Protection) installGraph(dst *Session) error {
	if err := dst.graphDirs(true); err != nil {
		return err
	}
	buffer := make([]byte, 64<<10)
	for _, record := range p.after {
		from := filepath.Join(p.staged.graphPath(), record)
		to := filepath.Join(dst.graphPath(), record)
		if err := os.Link(from, to); err != nil && !errors.Is(err, os.ErrExist) {
			// Some cloud drives, removable disks and cross-volume downloads
			// cannot use hard links.
			if _, err = copyMoveFile(from, to, buffer); err != nil && !errors.Is(err, os.ErrExist) {
				return err
			}
		}
	}
	return dst.verifyArchive(p.after)
}

func (p *Protection) Commit() error {
	if err := p.Verify(); err != nil {
		return err
	}
	s := p.source
	next := *p.staged
	next.path, next.info, next.digest = s.path, s.info, s.digest
	if err := p.installGraph(&next); err != nil {
		return err
	}
	raw, err := p.staged.TransferRecord(next.Lineage(), "", "")
	if err != nil {
		return err
	}
	defer clear(raw)
	if sha256.Sum256(raw) != p.staged.digest {
		return errChanged
	}
	journal, err := next.writeProtectionCleanup(s.Lineage(), p.before, p.after)
	if err != nil {
		return err
	}
	next.info, err = WriteAtomicInDir(s.path, raw, ".videron-space-*.tmp", func(temp, path string) error {
		return replaceCheckedFile(temp, path, func(string) error {
			return s.verifyArchive(p.before)
		})
	})
	if err != nil {
		_ = os.Remove(journal)
		return err
	}
	next.digest = p.staged.digest
	// Close may retire the stage after the caller releases the session lock.
	// Give the open workspace an independent key lifetime.
	next.key = p.staged.key.Clone()
	*s = next
	p.committed = true
	// Any failure from here on must retain the new key and encrypted graph.
	// The next authenticated Open will finish retiring the old records.
	if err = s.advance(s.sync.meta, s.Payload()); err != nil {
		return err
	}
	return s.finishProtectionCleanup(journal)
}
