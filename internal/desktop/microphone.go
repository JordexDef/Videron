package desktop

import "errors"

type MicrophoneDevice struct {
	ID    string `json:"id"`
	Label string `json:"label"`
}

type MicrophoneSession struct {
	ID         uint32 `json:"id"`
	Label      string `json:"label"`
	SampleRate int    `json:"sampleRate"`
}

type MicrophoneChunk struct {
	PCM   []byte `json:"pcm"`
	Ended bool   `json:"ended"`
}

var (
	ErrMicrophoneUnavailable = errors.New("VOICE_UNAVAILABLE")
	ErrMicrophonePermission  = errors.New("VOICE_PERMISSION")
	ErrMicrophoneNotFound    = errors.New("VOICE_NO_DEVICE")
	ErrMicrophoneCapture     = errors.New("VOICE_CAPTURE")
	ErrMicrophoneBusy        = errors.New("VOICE_BUSY")
	ErrMicrophoneCancelled   = errors.New("VOICE_CANCELLED")
)
