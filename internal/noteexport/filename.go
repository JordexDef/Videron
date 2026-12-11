package noteexport

import (
	"path"
	"strings"
)

// SuggestedFilename retains portable attachment names, including dotfiles.
// If a long or unsafe basename needs shortening, keep its usable extension.
func SuggestedFilename(name string) string {
	name = path.Base(strings.ReplaceAll(name, "\\", "/"))
	if name != "/" && validPath(name) {
		return name
	}
	safe := SafeName(name)
	ext := path.Ext(name)
	if len(ext) > 1 && len(ext) <= 16 && !strings.HasSuffix(safe, ext) && validPath("file"+ext) {
		return safe + ext
	}
	return safe
}
