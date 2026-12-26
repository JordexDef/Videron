package syncserver

import (
	"encoding/json"
	"errors"
	"net/http"
	"net/url"
	"slices"
	"strconv"
)

// An explicit inventory request uses the normal authenticated, project-scoped
// index route. Only published logical paths and file metadata are included.
// Avoid reading attachment contents, even on a cold server with no digests.
type auditPage struct {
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
