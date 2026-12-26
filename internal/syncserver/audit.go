package syncserver

import (
	"encoding/json"
	"errors"
	"io/fs"
	"net/http"
	"net/url"
	"slices"
	"strconv"
)

// An explicit inventory request uses the normal authenticated, project-scoped
// index route. Only published logical paths and file metadata are included.
// Avoid reading attachment contents, even on a cold server with no digests.
type auditPage struct {
	*DiskTotals
	Lineage         string            `json:"lineage"`
	PreviousLineage string            `json:"previousLineage,omitempty"`
	Window          string            `json:"window,omitempty"`
	Main            string            `json:"main"`
	ProjectName     string            `json:"projectName"`
	Cursor          string            `json:"cursor"`
	IndexCursor     string            `json:"indexCursor"`
	PageTotal       int               `json:"pageTotal"`
	Offset          int               `json:"offset"`
	RevisionCount   int               `json:"revisionCount"`
	ObjectCount     int               `json:"objectCount"`
	MainSize        int64             `json:"mainSize"`
	Sizes           map[string]int64  `json:"sizes"`
	Files           map[string]string `json:"files"`
}

type DiskTotals struct {
	DiskFiles      int   `json:"diskFiles"`
	DiskBytes      int64 `json:"diskBytes"`
	ContainerCount int   `json:"containerCount"`
}

// Only report committed project data. Exclude staging, unrelated entries
// and backups. Never require an unbounded stat scan to serve page one of a
// large legacy project. Older clients ignore these optional fields.
func (s *store) diskUsage(r *http.Request, page *auditPage) (*DiskTotals, error) {
	if page.Offset != 0 || page.Main == "" || page.PageTotal-len(s.packed) > maxIndexPage {
		return nil, nil
	}
	s.mu.RLock()
	if s.auditCursor() != page.IndexCursor {
		s.mu.RUnlock()
		return nil, errIndexChanged
	}
	paths := s.paths[:page.PageTotal:page.PageTotal]
	s.mu.RUnlock()
	// Transfer lock pins the catalog; object publications can only append
	// to paths. The snapshot cursor is checked again after all metadata I/O.
	out := &DiskTotals{DiskFiles: 1, DiskBytes: page.MainSize}
	add := func(name string, optional bool) error {
		if err := r.Context().Err(); err != nil {
			return err
		}
		meta, err := s.root.Lstat(name)
		if optional && errors.Is(err, fs.ErrNotExist) {
			return nil
		}
		if err != nil || !meta.Mode().IsRegular() || meta.Size() < 0 || meta.Size() > maxBytes {
			return errors.New("invalid project storage entry")
		}
		out.DiskFiles++
		out.DiskBytes += meta.Size()
		return nil
	}
	for _, name := range []string{"name", protectionMarker, windowName, packCatalogName} {
		if err := add(name, true); err != nil {
			return nil, err
		}
	}
	containers := make(map[string]bool)
	for _, path := range paths {
		rec, ok := recordTarget(path)
		if !ok || rec.lineage != page.Lineage {
			return nil, errIndexChanged
		}
		if packed := s.packed[rec.name]; packed != nil {
			containers[packed.shard] = true
			if len(containers) > maxIndexPage {
				return nil, nil
			}
		} else if size, exists := page.Sizes[path]; exists {
			out.DiskFiles++
			out.DiskBytes += size
		} else if err := add(rec.name, false); err != nil {
			return nil, err
		}
	}
	for shard := range containers {
		if err := add(packName(shard), false); err != nil {
			return nil, err
		}
	}
	out.ContainerCount = len(containers)
	return out, nil
}

// Unlike an incremental sync, inventory totals must describe exactly one
// generation. Cursor changes on rename, bootstrap replacement, revision,
// pruning or restart; the path count also catches object-only publications.
func (s *store) auditCursor() string {
	return s.cursor + "." + strconv.Itoa(len(s.paths))
}

func (s *store) auditSnapshot(r *http.Request) (auditPage, []string, error) {
	var page auditPage
	q, err := url.ParseQuery(r.URL.RawQuery)
	if err != nil || q.Get("audit") != "1" || q.Has("offset") != q.Has("snapshot") {
		return page, nil, errIndexPage
	}
	for key, values := range q {
		if len(values) != 1 || (key != "audit" && key != "limit" && key != "offset" && key != "snapshot") {
			return page, nil, errIndexPage
		}
	}
	limit, err := strconv.Atoi(q.Get("limit"))
	if err != nil || limit < 1 || limit > maxIndexPage {
		return page, nil, errIndexPage
	}
	s.mu.RLock()
	defer s.mu.RUnlock()
	if err := s.publicationError(); err != nil {
		return page, nil, err
	}
	if v := r.Header.Values("X-Videron-Lineage"); len(v) > 1 || len(v) == 1 && v[0] != s.lineage {
		return page, nil, errIndexChanged
	}
	page.IndexCursor = s.auditCursor()
	page.PageTotal = len(s.paths)
	if q.Has("snapshot") {
		if q.Get("snapshot") != page.IndexCursor {
			return page, nil, errIndexChanged
		}
		page.Offset, err = strconv.Atoi(q.Get("offset"))
		if err != nil || page.Offset < 1 || page.Offset >= page.PageTotal {
			return page, nil, errIndexPage
		}
	}
	page.Lineage, page.PreviousLineage, page.Window = s.lineage, s.previousLineage, s.window.Version
	page.Main, page.ProjectName, page.Cursor = s.main, s.projectName, s.cursor
	page.RevisionCount, page.ObjectCount = s.revisionCount, page.PageTotal-s.revisionCount
	end := page.Offset + min(limit, page.PageTotal-page.Offset)
	return page, slices.Clone(s.paths[page.Offset:end]), nil
}

func (s *store) auditSize(name string) (int64, error) {
	if rec := s.packed[name]; rec != nil {
		info, err := s.root.Lstat(packName(rec.shard))
		if err != nil || !info.Mode().IsRegular() || info.Size() < rec.offset+int64(rec.stored) || info.Size() > maxShardDisk {
			return 0, errPack
		}
		return int64(rec.size), nil
	}
	info, err := s.root.Lstat(name)
	if err != nil {
		return 0, err
	}
	if !info.Mode().IsRegular() || info.Size() < 0 || info.Size() > maxBytes {
		return 0, errors.New("invalid stored record")
	}
	return info.Size(), nil
}

func (s *store) auditIndex(r *http.Request) ([]byte, error) {
	page, paths, err := s.auditSnapshot(r)
	if err != nil {
		return nil, err
	}
	// The catalog transfer lock excludes directory replacement. Keep s.mu
	// available for writers during the bounded metadata reads.
	if page.Main != "" {
		if page.MainSize, err = s.auditSize("main-" + page.Lineage); err != nil {
			return nil, err
		}
	}
	page.Files = map[string]string{}
	page.Sizes = make(map[string]int64, len(paths))
	for _, path := range paths {
		if err := r.Context().Err(); err != nil {
			return nil, err
		}
		rec, ok := recordTarget(path)
		if !ok || rec.lineage != page.Lineage {
			return nil, errIndexChanged
		}
		if page.Sizes[path], err = s.auditSize(rec.name); err != nil {
			return nil, err
		}
	}
	if page.DiskTotals, err = s.diskUsage(r, &page); err != nil {
		return nil, err
	}
	raw, err := json.Marshal(page)
	if err != nil {
		return nil, err
	}
	s.mu.RLock()
	defer s.mu.RUnlock()
	if err := s.publicationError(); err != nil {
		return nil, err
	}
	if s.auditCursor() != page.IndexCursor {
		return nil, errIndexChanged
	}
	return raw, nil
}
