//go:build !(windows && amd64) && !((linux || darwin) && cgo)

package voicetranscribe

const nativeStreamAvailable = false

func openStreamModel(library, model string) (streamModel, error) { return nil, ErrUnavailable }
