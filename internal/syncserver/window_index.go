package syncserver

import (
	"crypto/rand"
	"maps"
	"strconv"
	"strings"
)

// Positions refer to the epoch before each cut. Keep only a short in-memory
// bridge; an old cursor, restart, or large deletion falls back to a full index.
type windowDelta struct {
	epoch, version string
	length         int
	removed        []windowRemoval
	retired        map[string][]string
}

type windowRemoval struct {
	path     string
	position int
}

const (
	maxWindowDeltas   = 8
	maxWindowRemovals = 1024
)

func (s *store) advanceWindow(next historyWindow, drop map[string]string, retired map[string][]string) {
	delta := windowDelta{epoch: s.indexEpoch, version: s.window.Version, length: len(s.paths), retired: retired}
	remember := retired != nil && len(drop) <= maxWindowRemovals
	paths := s.paths[:0]
	for i, path := range s.paths {
		if _, ok := drop[path]; !ok {
			paths = append(paths, path)
			continue
		}
		delete(s.files, path)
		delete(s.unhashed, path)
		if strings.Contains(path, "/revisions/") {
			s.revisionCount--
		}
		if remember {
			delta.removed = append(delta.removed, windowRemoval{path, i})
		}
	}
	clear(s.paths[len(paths):])
	s.paths = paths
	if remember {
		s.windowDeltas = append(s.windowDeltas, delta)
		if len(s.windowDeltas) > maxWindowDeltas {
			s.windowDeltas[0] = windowDelta{}
			s.windowDeltas = s.windowDeltas[1:]
		}
	} else {
		s.windowDeltas = nil
	}
	s.window = next
	s.indexEpoch = rand.Text()
	s.indexJSON = nil
	s.announce()
}

func (s *store) windowIndexDelta(since, rawLimit string) (int, []string, bool) {
	epoch, pos, ok := strings.Cut(since, ".")
	n, err := strconv.Atoi(pos)
	if !ok || err != nil || n < 0 {
		return 0, nil, false
	}
	limit := maxIndexPage
	if rawLimit != "" {
		if limit, err = strconv.Atoi(rawLimit); err != nil || limit <= 0 || limit > maxIndexPage {
			return 0, nil, false
		}
	}
	found := false
	var removed []string
	for _, d := range s.windowDeltas {
		if !found && d.epoch != epoch {
			continue
		}
		found = true
		if n > d.length {
			return 0, nil, false
		}
		prefix := n
		for _, item := range d.removed {
			if item.position >= prefix {
				break
			}
			// A previously removed object may have been referenced again. Use
			// a fresh snapshot instead of a delta that both removes and adds it.
			if _, reused := s.files[item.path]; reused || len(removed) >= maxWindowRemovals {
				return 0, nil, false
			}
			removed = append(removed, item.path)
			n--
		}
	}
	if !found || len(s.paths)-n > limit {
		return 0, nil, false
	}
	return n, removed, true
}

type windowResult struct {
	Lineage string              `json:"lineage"`
	Version string              `json:"version"`
	Base    string              `json:"base,omitempty"`
	Retired map[string][]string `json:"retired"`
}

// Published maps are immutable, so the response can be encoded outside s.mu.
func (s *store) windowSince(since string) windowResult {
	result := windowResult{Lineage: s.lineage, Version: s.window.Version, Retired: s.window.Retired}
	if result.Retired == nil {
		result.Retired = map[string][]string{}
	}
	if since == "" {
		return result
	}
	if since == s.window.Version {
		result.Base, result.Retired = since, map[string][]string{}
		return result
	}
	for i, d := range s.windowDeltas {
		if d.version == since {
			result.Base, result.Retired = since, make(map[string][]string)
			for _, cut := range s.windowDeltas[i:] {
				maps.Copy(result.Retired, cut.retired)
			}
			break
		}
	}
	return result
}
