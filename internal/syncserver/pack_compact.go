package syncserver

import (
	"bytes"
	"cmp"
	"errors"
	"io/fs"
	"maps"
	"slices"
	"strings"
)

// Keep revision groups small: a window advancing by one edit should only
// rewrite a small part of the 64 manifests. Accumulate loose uploads until
// the next window transaction, or until a cold open.
const packRevisionGroup = 8
const packObjectThreshold = 32

type packCandidate struct {
	name, digest, body string
	size               int
}

func (s *store) packData(item packCandidate) ([]byte, error) {
	if s.packed[item.name] == nil {
		return readSmall(s.root, item.name, maxPackedRecord)
	}
	rec := s.packed[item.name]
	f, err := regularFile(s.root, packName(rec.shard))
	if err != nil {
		return nil, err
	}
	defer f.Close()
	return rec.read(f)
}

// Select exactly the affected shards. Rebuilding survivors from authenticated
// bytes rebases any shared range whose previous source has been retired.
func (s *store) packCandidates(drop map[string]string, cold bool) ([]packCandidate, map[string]bool, error) {
	touched := map[string]bool{}
	for path := range drop {
		t, ok := recordTarget(path)
		if !ok || t.lineage != s.lineage {
			return nil, nil, errPack
		}
		if r := s.packed[t.name]; r != nil {
			touched[r.shard] = true
		}
	}
	var loose []packCandidate
	objects, revisions := 0, 0
	if cold || len(s.paths)-len(s.packed) >= packRevisionGroup {
		for _, path := range s.paths {
			if _, removed := drop[path]; removed {
				continue
			}
			t, ok := recordTarget(path)
			if !ok || t.lineage != s.lineage {
				return nil, nil, errPack
			}
			if s.packed[t.name] != nil {
				continue
			}
			info, err := s.root.Lstat(t.name)
			if err != nil || !info.Mode().IsRegular() {
				return nil, nil, errPack
			}
			if info.Size() < 1 || info.Size() > maxPackedRecord {
				continue
			}
			loose = append(loose, packCandidate{name: t.name, size: int(info.Size())})
			if strings.HasPrefix(t.name, "objects-") {
				objects++
			} else {
				revisions++
			}
		}
	}
	var items []packCandidate
	bodies := map[string]bool{}
	for _, candidate := range loose {
		object := candidate.name[0] == 'o'
		if !cold && ((object && objects < packObjectThreshold) || (!object && revisions < packRevisionGroup)) {
			continue
		}
		raw, err := s.packData(candidate)
		if err != nil || len(raw) != candidate.size {
			return nil, nil, errPack
		}
		candidate.digest = packDigest(raw)
		path := logicalPath(s.lineage, candidate.name)
		if hash := s.files[path]; hash != "" && hash != candidate.digest {
			return nil, nil, errPack
		}
		if object {
			candidate.body, _, _ = sharedBody(raw)
			if candidate.body != "" {
				bodies[candidate.body] = true
			}
		}
		items = append(items, candidate)
	}
	for _, rec := range s.packed {
		if bodies[rec.body] {
			touched[rec.shard] = true
		}
	}
	for name, rec := range s.packed {
		if !touched[rec.shard] {
			continue
		}
		if _, removed := drop[logicalPath(s.lineage, name)]; removed {
			continue
		}
		items = append(items, packCandidate{name: name, body: rec.body, digest: rec.digest, size: rec.size})
	}
	slices.SortFunc(items, func(a, b packCandidate) int {
		return cmp.Or(cmp.Compare(a.name[0], b.name[0]), cmp.Compare(a.body, b.body), cmp.Compare(a.name, b.name))
	})
	return items, touched, nil
}

func catalogFor(lineage string, records map[string]*packedRecord) packCatalog {
	set := make(map[string]bool)
	for _, rec := range records {
		set[rec.shard] = true
	}
	return packCatalog{Version: 1, Lineage: lineage, Shards: slices.Sorted(maps.Keys(set))}
}

func (s *store) stageShard(group []packCandidate) (string, string, map[string]*packedRecord, error) {
	inputs := make([]packInput, 0, len(group))
	for _, item := range group {
		data, err := s.packData(item)
		if err != nil || len(data) != item.size || packDigest(data) != item.digest {
			return "", "", nil, errPack
		}
		inputs = append(inputs, packInput{name: item.name, data: data})
	}
	raw, err := encodeShard(s.lineage, inputs)
	if err != nil {
		return "", "", nil, err
	}
	id := packDigest(raw)
	records, err := decodeShard(raw, s.lineage, id)
	if err != nil || len(records) != len(group) {
		return "", "", nil, errPack
	}
	for _, item := range group {
		if rec := records[item.name]; rec == nil || rec.digest != item.digest || rec.size != item.size {
			return "", "", nil, errPack
		}
	}
	tmp, actual, err := stageFile(s.root, bytes.NewReader(raw))
	if err != nil {
		return "", "", nil, err
	}
	if actual != id {
		_ = s.root.Remove(tmp)
		return "", "", nil, errPack
	}
	return tmp, id, records, nil
}

// Called under exclusive access at a cold open or a committed window cut.
// The previous set stays intact until all replacement shards are durable,
// verified from disk, and the new manifest has been durably published.
func (s *store) compactPacks(drop map[string]string, cold bool) error {
	items, touched, err := s.packCandidates(drop, cold)
	if err != nil || len(items) == 0 && len(touched) == 0 {
		return err
	}
	old := catalogFor(s.lineage, s.packed)
	if err := s.checkPackCatalog(old); err != nil {
		return err
	}
	next := &packView{records: make(map[string]*packedRecord, len(s.packed)+len(items))}
	for name, rec := range s.packed {
		if !touched[rec.shard] {
			next.records[name] = rec
		}
	}
	// Check the complete original bytes of every shard being superseded,
	// including the bytes of a record that the window is about to remove.
	for id := range touched {
		if _, err := loadShard(s.root, s.lineage, id); err != nil {
			return err
		}
	}
	staged := map[string]string{}
	defer func() {
		for _, tmp := range staged {
			_ = s.root.Remove(tmp)
		}
	}()
	for len(items) > 0 {
		count, size := 0, 0
		limit := maxShardRecords
		if items[0].name[0] == 'r' {
			limit = packRevisionGroup
		}
		for count < len(items) && count < limit && items[count].name[0] == items[0].name[0] && size+items[count].size <= maxShardBytes {
			size += items[count].size
			count++
		}
		if count == 0 {
			return errPack
		}
		tmp, id, records, err := s.stageShard(items[:count])
		if err != nil {
			return err
		}
		if touched[id] {
			// A full shard can remain byte-for-byte identical after regrouping.
			_ = s.root.Remove(tmp)
			delete(touched, id)
		} else {
			staged[id] = tmp
			if _, err := s.root.Lstat(packName(id)); !errors.Is(err, fs.ErrNotExist) {
				return errPack
			}
		}
		for name, rec := range records {
			if next.records[name] != nil {
				return errPack
			}
			next.records[name] = rec
			if s.packed[name] == nil {
				next.duplicates = append(next.duplicates, name)
			}
		}
		items = items[count:]
	}
	next.catalog = catalogFor(s.lineage, next.records)
	next.catalog.Remove = slices.Sorted(maps.Keys(touched))
	if len(staged) > 0 {
		old.Remove = slices.Sorted(maps.Keys(staged))
		if err := s.publishCatalog(old); err != nil {
			return err
		}
		for id, tmp := range staged {
			if err := s.root.Rename(tmp, packName(id)); err != nil {
				return err
			}
		}
		if err := s.durability.publish(s.root, "."); err != nil {
			return err
		}
		for id := range staged {
			if _, err := loadShard(s.root, s.lineage, id); err != nil {
				return err
			}
		}
	}
	if err := s.publishCatalog(next.catalog); err != nil {
		return err
	}
	if err := s.recoverPacks(next); err != nil {
		return err
	}
	s.packed = next.records
	for _, name := range next.duplicates {
		path := logicalPath(s.lineage, name)
		s.files[path] = s.packed[name].digest
		delete(s.unhashed, path)
	}
	return nil
}
