package workspacestore

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/json"
	"io"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"unicode/utf8"

	"videron/internal/backupvault"
	"videron/internal/projectbackup"
	"videron/internal/vault"
)

// BackupSource takes a detached snapshot of the local credentials, so callers
// need not hold a session lock during a download. Forget its key after use.
func (s *Session) BackupSource() *Session {
	c := &Session{store: s.store, path: s.path}
	c.sync.meta.Lineage = s.Lineage()
	if s.key != nil {
		c.key = s.key.Clone()
	}
	return c
}

// RestoreServerBackup forks all revisions into an empty, private directory
// owned by the caller. The caller must discard the directory on error. No
// server binding or cursor is copied, and the original workspace is untouched.
func (s *Session) RestoreServerBackup(target, name, format string, src io.Reader) (*Session, error) {
	return s.RestoreServerBackupContext(context.Background(), target, name, format, src)
}

// RestoreServerBackupContext also cancels the local history rewrite after
// download. Pass ctx to the network request too to interrupt a blocked Read.
func (s *Session) RestoreServerBackupContext(ctx context.Context, target, name, format string, src io.Reader) (*Session, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	name = strings.TrimSpace(name)
	if !validSyncID(s.Lineage()) || !utf8.ValidString(name) || name == "" || utf8.RuneCountInString(name) > 80 ||
		(format != "tar" && format != "vdb") || src == nil {
		return nil, errInvalid
	}
	if err := replicaDir(target, false); err != nil {
		return nil, err
	}
	files, err := os.ReadDir(target)
	if err != nil {
		return nil, err
	}
	if len(files) != 0 {
		return nil, ErrExists
	}
	dst := &Session{store: s.store, path: filepath.Join(target, Filename)}
	dst.sync.meta.Lineage, err = newLineage()
	if err != nil {
		return nil, err
	}
	if s.key != nil {
		dst.key = s.key.Clone()
	}
	if err = s.restoreInto(ctx, dst, format, restoreReader{ctx, src}); err == nil {
		err = dst.publishRestore(ctx, name)
	}
	if err != nil {
		dst.key.Forget()
		if ctx.Err() != nil {
			return nil, ctx.Err()
		}
		return nil, err
	}
	return dst, nil
}

type restoreReader struct {
	ctx context.Context
	src io.Reader
}

func (r restoreReader) Read(b []byte) (int, error) {
	if err := r.ctx.Err(); err != nil {
		return 0, err
	}
	return r.src.Read(b)
}

// Server records arrive in arbitrary order. A pre-protection VDB yields old
// plaintext IDs while the new workspace needs keyed IDs. Stage one record at
// a time with the unlocked key, never extracting plaintext files in that case.
type restoreArchive struct {
	ctx     context.Context
	source  *Session
	file    *os.File
	key     *vault.Key
	offset  int64
	entries map[string]restoreEntry
	records []string
	graph   map[string][]string
	retired map[string][]string
	main    spaceSyncMeta
	payload string
}

type restoreEntry struct {
	offset int64
	size   int
}

func (s *Session) restoreInto(ctx context.Context, dst *Session, format string, src io.Reader) error {
	file, err := os.CreateTemp(filepath.Dir(dst.path), ".restore-*")
	if err != nil {
		return err
	}
	defer func() {
		file.Close()
		os.Remove(file.Name())
	}()
	a := restoreArchive{
		ctx: ctx, source: s, file: file, key: dst.key,
		entries: map[string]restoreEntry{}, graph: map[string][]string{},
	}
	if format == "vdb" {
		err = a.openProtected(src)
	} else {
		err = projectbackup.Visit(src, s.Lineage(), a.visit)
	}
	if err != nil {
		return err
	}
	if err = a.bootstrap(); err != nil {
		return err
	}
	if err = dst.graphDirs(true); err != nil {
		return err
	}
	revisions, err := rewriteRecords(a.read, dst, a.records, a.graph, a.retired)
	if err != nil {
		return err
	}
	// The server's main file is a bootstrap, not a cursor. Follow it to
	// a current tip and leave all competing tips for the normal merge UI.
	// Follow the original graph, including verified retired ancestry, even
	// when a merge straddling the cut leaves several retained roots. No
	// retired revision or bootstrap content is added to the fork.
	for id, parents := range a.retired {
		if _, live := a.graph[id]; live {
			return errCorrupt
		}
		a.graph[id] = parents
	}
	if parents, ok := a.graph[a.main.Head]; !ok || !slices.Equal(parents, a.main.Parents) {
		return ErrSyncPending
	}
	children := map[string]string{}
	roots := 0
	for id, parents := range a.graph {
		if len(parents) == 0 {
			roots++
		}
		for _, parent := range parents {
			if child := children[parent]; child == "" || id < child {
				children[parent] = id
			}
		}
	}
	// A backup of a restored merge may already have several roots after
	// cutting retired edges. With a closed, acyclic graph, one tip proves
	// they all converge. Disconnected histories still fail closed.
	if roots != 1 && (roots == 0 || len(a.graph)-len(children) != 1) {
		return ErrSyncPending
	}
	for id := range a.retired {
		if children[id] == "" {
			return ErrSyncPending
		}
	}
	tip := a.main.Head
	for children[tip] != "" {
		tip = children[tip]
	}
	r, err := dst.readRevision(revisions[tip])
	if err != nil {
		return err
	}
	dst.sync.payload, err = dst.materialize(r)
	dst.sync.meta.Head = revisions[tip]
	return err
}

func (a *restoreArchive) openProtected(src io.Reader) error {
	var header bytes.Buffer
	salt, previous, err := backupvault.Inspect(io.TeeReader(src, &header))
	if err != nil {
		return err
	}
	s := a.source
	if !s.key.MatchesSalt(salt) || previous == s.Lineage() {
		return ErrSpaceIdentity
	}
	// The VDB header alone does not establish that the previous plaintext
	// lineage belongs to this project. Check its local authenticated marker.
	id := s.recordID("objects", protectionMarker(previous))
	marker, err := s.readRecord("objects", id)
	clear(marker)
	if err != nil {
		return ErrSpaceIdentity
	}
	a.source = &Session{store: s.store}
	a.source.sync.meta.Lineage = previous
	r, w := io.Pipe()
	done := make(chan error, 1)
	go func() {
		err := backupvault.OpenWithKey(w, io.MultiReader(&header, src), s.key, previous)
		w.CloseWithError(err)
		done <- err
	}()
	err = projectbackup.Visit(r, previous, a.visit)
	r.CloseWithError(err)
	if openErr := <-done; openErr != nil {
		return openErr
	}
	return err
}

func (a *restoreArchive) visit(name string, size int64, src io.Reader) error {
	if name == projectbackup.Window {
		// Visit has already verified the canonical window, including its
		// lineage, closed ancestry and absence of a pending journal.
		var w projectbackup.HistoryWindow
		if err := json.NewDecoder(src).Decode(&w); err != nil {
			return err
		}
		a.retired = w.Retired
		return nil
	}
	if name == "name" || name == ".protected" || (a.key != nil && a.source.key == nil && strings.HasPrefix(name, ".upload-")) {
		return nil // Never restore server metadata or interrupted uploads.
	}
	raw, err := io.ReadAll(src)
	if err != nil {
		return err
	}
	defer clear(raw)
	if int64(len(raw)) != size {
		return errCorrupt
	}
	if name == "main-"+a.source.Lineage() {
		a.main, a.payload, err = a.source.mainPayload(raw)
		if err != nil {
			return err
		}
		if a.main.Lineage != a.source.Lineage() {
			return ErrSpaceIdentity
		}
		return nil
	}
	kind, suffix, _ := strings.Cut(name, "-")
	id := strings.TrimSuffix(suffix, ".json")
	if (kind != "objects" && kind != "revisions") || !validSyncID(id) {
		return errCorrupt
	}
	data, err := a.source.decodeRecord(kind, id, raw)
	if err != nil {
		return err
	}
	defer clear(data)
	return a.stage(kind, id, data)
}

const restoreScope = "videron.space.restore"

func (a *restoreArchive) stage(kind, id string, data []byte) error {
	if err := a.ctx.Err(); err != nil {
		return err
	}
	name := filepath.Join(kind, id+".json")
	if _, ok := a.entries[name]; ok {
		return nil
	}
	if kind == "revisions" {
		// Defer the full manifest to the topological rewrite.
		var r struct{ Parents []string }
		if json.Unmarshal(data, &r) != nil || !validParents(r.Parents) {
			return errCorrupt
		}
		a.graph[id] = r.Parents
	}
	if a.key != nil {
		var err error
		data, err = a.key.SealBytes(restoreScope, name, data)
		if err != nil {
			return err
		}
		defer clear(data)
	}
	if _, err := a.file.Write(data); err != nil {
		return err
	}
	a.entries[name] = restoreEntry{offset: a.offset, size: len(data)}
	a.offset += int64(len(data))
	a.records = append(a.records, name)
	return nil
}

func (a *restoreArchive) read(kind, id string) ([]byte, error) {
	if err := a.ctx.Err(); err != nil {
		return nil, err
	}
	if !validSyncID(id) {
		return nil, errCorrupt
	}
	name := filepath.Join(kind, id+".json")
	e, ok := a.entries[name]
	if !ok {
		return nil, ErrSyncPending
	}
	data := make([]byte, e.size)
	if _, err := a.file.ReadAt(data, e.offset); err != nil {
		clear(data)
		return nil, err
	}
	if a.key != nil {
		defer clear(data)
		return a.key.OpenBytes(restoreScope, name, data)
	}
	if a.source.recordID(kind, data) != id {
		clear(data)
		return nil, errCorrupt
	}
	return data, nil
}

// Verify the canonical snapshot and reconstruct any bootstrap records that
// were still waiting for the first upload when the backup was taken.
func (a *restoreArchive) bootstrap() error {
	put := func(kind string, data []byte) (string, error) {
		id := a.source.recordID(kind, data)
		if a.retired != nil {
			return id, nil // Verify bootstrap identity without resurrecting history.
		}
		return id, a.stage(kind, id, data)
	}
	r, err := a.source.store.buildManifest(a.payload, a.main.Parents, put)
	if err != nil {
		return err
	}
	raw, err := json.Marshal(r)
	if err != nil {
		return err
	}
	defer clear(raw)
	head, err := put("revisions", raw)
	if err != nil {
		return err
	}
	if a.main.Head != "" && a.main.Head != head {
		return errCorrupt
	}
	a.main.Head = head
	a.payload = ""
	return nil
}

func (s *Session) publishRestore(ctx context.Context, name string) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	var fields map[string]json.RawMessage
	if json.Unmarshal([]byte(s.Payload()), &fields) != nil {
		return errCorrupt
	}
	fields["name"], _ = json.Marshal(name)
	payload, err := json.Marshal(fields)
	if err != nil {
		return err
	}
	defer clear(payload)
	s.sync.payload = string(payload)
	r, err := s.manifest(s.Payload(), []string{s.Head()})
	if err != nil {
		return err
	}
	m, err := s.putRevision(r)
	if err != nil {
		return err
	}
	raw, err := s.store.encodeTrackedSpace(s.Payload(), m, s.key)
	if err != nil {
		return err
	}
	defer clear(raw)
	s.info, err = WriteAtomicInDir(s.path, raw, ".videron-space-*.tmp", func(temp, target string) error {
		if err := ctx.Err(); err != nil {
			return err
		}
		return PublishNewFile(temp, target)
	})
	if err != nil {
		return err
	}
	s.digest = sha256.Sum256(raw)
	s.sync.meta = m
	s.sync.initialized, s.sync.mainStamped = true, true
	s.sync.imported, s.sync.diskHead = s.digest, m.Head
	return nil
}
