package workspacestore

import "errors"

// InteropSnapshots materializes the fixture's linear history through the Go
// reader before Poll gets a chance to repair an incomplete set of objects.
func (s *Session) InteropSnapshots() ([]string, error) {
	var snapshots []string
	for id := s.Head(); id != ""; {
		r, err := s.readRevision(id)
		if err != nil {
			return nil, err
		}
		data, err := s.materialize(r)
		if err != nil {
			return nil, err
		}
		snapshots = append(snapshots, data)
		if len(r.Parents) == 0 {
			break
		}
		if len(r.Parents) != 1 || len(snapshots) > 16 {
			return nil, errors.New("expected a short linear fixture history")
		}
		id = r.Parents[0]
	}
	return snapshots, nil
}
