// Package backupwire contains the project-scoped snapshot catalog. Filesystem
// names and server credentials must never be fields on these wire types.
package backupwire

type Item struct {
	ID        string `json:"id"`
	Kind      string `json:"kind"`
	Created   int64  `json:"created"`
	Size      int64  `json:"size"`
	Encrypted bool   `json:"encrypted"`
}
type List struct {
	Revision string `json:"revision"`
	Limit    int    `json:"limit"`
	Items    []Item `json:"items"`
}
type Policy struct {
	Limit    int    `json:"limit"`
	Revision string `json:"revision"`
}

const MaxItems = 10000
