package workspacestore

import (
	"encoding/json"
	"errors"
	"path/filepath"
	"slices"
	"strings"
)

func recordParts(name string) (string, string) {
	return filepath.Dir(name), strings.TrimSuffix(filepath.Base(name), ".json")
}

// Protection changes both the lineage and the key used for record IDs. Rewrite
// the DAG bottom up. Replaying only the main document would drop old notes,
// alternate tips, the second parent of merges and unreferenced attachments.
type archiveRewrite struct {
	src       recordReader
	dst       *Session
	values    map[string]string
	chunks    map[string]string
	revisions map[string]string
}

func (a *archiveRewrite) copyChunk(id string, data []byte) (string, error) {
	if mapped, ok := a.chunks[id]; ok {
		return mapped, nil
	}
	if data == nil {
		var err error
		data, err = a.src("objects", id)
		if err != nil {
			return "", err
		}
		defer clear(data)
	}
	if len(data) == 0 || data[0] != '"' || !json.Valid(data) {
		return "", errCorrupt
	}
	mapped, err := a.dst.putRecord("objects", data)
	if err == nil {
		a.chunks[id] = mapped
	}
	return mapped, err
}

func (a *archiveRewrite) copyObject(id string) error {
	if _, ok := a.chunks[id]; ok {
		return nil
	}
	raw, err := a.src("objects", id)
	if err != nil {
		return err
	}
	defer clear(raw)
	if len(raw) != 0 && raw[0] == '"' {
		_, err = a.copyChunk(id, raw)
		return err
	}
	var item archivedValue
	if json.Unmarshal(raw, &item) != nil {
		return errCorrupt
	}
	defer clear(item.Value)
	if len(item.Refs) != 0 {
		// Check the fully reassembled value, including claimed byte count and
		// literal JSON between chunks, once per distinct archived value.
		value, err := a.src.readValue(id)
		clear(value)
		if err != nil {
			return err
		}
		if item.Value != nil {
			return errCorrupt
		}
		for i, ref := range item.Refs {
			item.Refs[i], err = a.copyChunk(ref, nil)
			if err != nil {
				return err
			}
		}
		raw, err = json.Marshal(item)
		if err != nil {
			return err
		}
		defer clear(raw)
	} else if item.Value == nil || item.Text != nil || item.Refs != nil || item.Size != 0 {
		return errCorrupt
	}
	a.values[id], err = a.dst.putRecord("objects", raw)
	return err
}

func (a *archiveRewrite) copyRevision(id string, retired map[string][]string) error {
	r, err := a.src.readRevision(id)
	if err != nil {
		return err
	}
	if retired != nil {
		// Only a detached backup restore can cut retired edges. Always
		// authenticate the original bytes before constructing new IDs.
		r.Parents = slices.DeleteFunc(r.Parents, func(parent string) bool { return retired[parent] != nil })
	}
	for i, parent := range r.Parents {
		if r.Parents[i] = a.revisions[parent]; r.Parents[i] == "" {
			return ErrSyncPending
		}
	}
	slices.Sort(r.Parents)
	if retired != nil {
		// Two identical documents can become the same revision after
		// removing their distinct retired parents.
		r.Parents = slices.Compact(r.Parents)
	}
	for key, old := range r.Values {
		if _, duplicate := r.Lists[key]; duplicate {
			return errCorrupt
		}
		if r.Values[key] = a.values[old]; r.Values[key] == "" {
			return ErrSyncPending
		}
	}
	for _, list := range r.Lists {
		for i, old := range list {
			if list[i] = a.values[old]; list[i] == "" {
				return ErrSyncPending
			}
		}
	}
	meta, err := a.dst.putRevision(r)
	if err != nil {
		return err
	}
	a.revisions[id] = meta.Head
	return nil
}

// Bind adoption to the original project even if two unrelated workspaces
// happened to start with identical empty documents. This object, like every
// other archived value, is visible only to a holder of the new workspace key.
func protectionMarker(lineage string) []byte {
	raw, _ := json.Marshal(map[string]map[string]string{"value": {"_videronProtectedFrom": lineage}})
	return raw
}

// IncludeProtectionBootstrap preserves the original server document even if
// its initial history upload was interrupted. Never move the editor cursor.
func (s *Session) IncludeProtectionBootstrap(raw []byte) error {
	if s.key != nil || !s.sync.initialized {
		return ErrSpaceIdentity
	}
	meta, payload, err := s.mainPayload(raw)
	if err != nil {
		return err
	}
	if meta.Lineage != s.Lineage() {
		return ErrSpaceIdentity
	}
	r, err := s.manifest(payload, meta.Parents)
	if err != nil {
		return err
	}
	encoded, err := json.Marshal(r)
	if err != nil {
		return err
	}
	defer clear(encoded)
	if meta.Head != "" && meta.Head != s.recordID("revisions", encoded) {
		return errCorrupt
	}
	_, err = s.putRevision(r)
	return err
}

func rewriteArchive(src, dst *Session, records []string) (spaceSyncMeta, error) {
	if err := src.scan(true); err != nil {
		return spaceSyncMeta{}, err
	}
	revisions, err := rewriteRecords(src.readRecord, dst, records, src.sync.parents, nil)
	if err != nil {
		return spaceSyncMeta{}, err
	}
	head := revisions[src.Head()]
	if head == "" || revisions[src.sync.diskHead] == "" {
		return spaceSyncMeta{}, ErrSyncPending
	}
	return spaceSyncMeta{Lineage: dst.Lineage(), Head: head, Parents: dst.sync.parents[head]}, nil
}

func rewriteRecords(src recordReader, dst *Session, records []string, graph, retired map[string][]string) (map[string]string, error) {
	a := archiveRewrite{
		src: src, dst: dst,
		values: map[string]string{}, chunks: map[string]string{}, revisions: map[string]string{},
	}
	// Order by dependencies using only parent IDs. A long history with large
	// note lists must not retain an entire manifest per level on the stack.
	var ready []string
	pending := map[string]int{}
	children := map[string][]string{}
	for _, name := range records {
		kind, id := recordParts(name)
		if kind == "objects" {
			if err := a.copyObject(id); err != nil {
				return nil, err
			}
			continue
		}
		pending[id] = 0
		for _, parent := range graph[id] {
			if retired[parent] != nil {
				continue
			}
			pending[id]++
			children[parent] = append(children[parent], id)
		}
		if pending[id] == 0 {
			ready = append(ready, id)
		}
	}
	for len(ready) > 0 {
		id := ready[0]
		ready = ready[1:]
		if err := a.copyRevision(id, retired); err != nil {
			return nil, err
		}
		for _, child := range children[id] {
			pending[child]--
			if pending[child] == 0 {
				ready = append(ready, child)
			}
		}
	}
	if len(a.revisions) != len(pending) {
		return nil, ErrSyncPending
	}
	return a.revisions, nil
}

// A downloaded archive is untrusted until its complete graph, contents and
// canonical snapshot agree. Do this before appending any local branch.
func (s *Session) verifyProtectedArchive(oldLineage string) error {
	if s.key == nil || !validSyncID(s.Head()) || s.Lineage() == oldLineage {
		return ErrSpaceIdentity
	}
	if err := s.graphDirs(false); err != nil {
		return err
	}
	id := s.recordID("objects", protectionMarker(oldLineage))
	marker, err := s.readRecord("objects", id)
	clear(marker)
	if errors.Is(err, ErrSyncPending) {
		return ErrSpaceIdentity
	}
	if err != nil {
		return err
	}
	records, err := projectRecords(s)
	if err != nil {
		return err
	}
	if err = verifyMovedHistory(s, records); err != nil {
		return err
	}
	s.sync.parents = make(map[string][]string)
	if err = s.scan(true); err != nil {
		return err
	}
	return s.checkHead(s.sync.meta, s.sync.payload)
}

func (s *Session) checkHead(meta spaceSyncMeta, payload string) error {
	r, err := s.manifest(payload, meta.Parents)
	if err != nil {
		return err
	}
	raw, err := json.Marshal(r)
	if err != nil || s.recordID("revisions", raw) != meta.Head {
		return errCorrupt
	}
	return nil
}
