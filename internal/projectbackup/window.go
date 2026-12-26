package projectbackup

import (
	"bytes"
	"encoding/json"
	"io"
)

const (
	Window         = ".videron-window.json"
	MaxWindowBytes = 32 << 20
)

// A published snapshot contains only the committed, canonical window. Never
// export or restore an in-progress deletion journal, even from a manual copy.
type HistoryWindow struct {
	Lineage string              `json:"lineage"`
	Version string              `json:"version"`
	Retired map[string][]string `json:"retired"`
}

// ReadWindow returns the exact verified bytes so a replaced or partially
// written file cannot be substituted between validation and archival.
func ReadWindow(src io.Reader, size int64, lineage string) ([]byte, error) {
	if size <= 0 || size > MaxWindowBytes {
		return nil, badBackup
	}
	raw, err := io.ReadAll(io.LimitReader(src, size+1))
	var w HistoryWindow
	if err != nil || int64(len(raw)) != size || json.Unmarshal(raw, &w) != nil ||
		w.Lineage != lineage || !lineageID.MatchString(w.Lineage) || !lineageID.MatchString(w.Version) ||
		!ValidRetiredGraph(w.Retired) {
		return nil, badBackup
	}
	// Reject duplicate or unknown fields (including "pending").
	canonical, err := json.Marshal(w)
	if err != nil || !bytes.Equal(canonical, raw) {
		return nil, badBackup
	}
	return raw, nil
}

// ValidRetiredGraph checks closure towards ancestors. Remove childless nodes first to
// reject cycles without recursing on histories supplied by another machine.
func ValidRetiredGraph(graph map[string][]string) bool {
	if len(graph) == 0 {
		return false
	}
	children := make(map[string]int, len(graph))
	for id, parents := range graph {
		if !lineageID.MatchString(id) || parents == nil || len(parents) > 2 || (len(parents) == 2 && parents[0] >= parents[1]) {
			return false
		}
		for _, p := range parents {
			if _, known := graph[p]; !known {
				return false
			}
			children[p]++
		}
	}
	var ready []string
	for id := range graph {
		if children[id] == 0 {
			ready = append(ready, id)
		}
	}
	count := 0
	for len(ready) > 0 {
		i := len(ready) - 1
		id := ready[i]
		ready = ready[:i]
		count++
		for _, p := range graph[id] {
			children[p]--
			if children[p] == 0 {
				ready = append(ready, p)
			}
		}
	}
	return count == len(graph)
}
