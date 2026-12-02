//go:build !windows

package voicetranscribe

import "path/filepath"

// An ordinary open descriptor on Unix does not prevent in-place changes.
type verifiedModels struct{}

func (*verifiedModels) verifier() modelVerifier {
	return func(cache string, item recognitionModel) bool {
		return validFile(filepath.Join(cache, item.filename), item.asset)
	}
}

func (*verifiedModels) release() {}
