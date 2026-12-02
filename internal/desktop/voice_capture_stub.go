//go:build !darwin || !cgo

package desktop

type NativeMicrophone struct{}

func NativeMicrophoneDevices() []MicrophoneDevice { return nil }
func AuthorizeNativeMicrophone() error            { return ErrMicrophoneUnavailable }
func (*NativeMicrophone) Start(string, func() bool) (MicrophoneSession, error) {
	return MicrophoneSession{}, ErrMicrophoneUnavailable
}
func (*NativeMicrophone) Read(uint32) MicrophoneChunk   { return MicrophoneChunk{Ended: true} }
func (*NativeMicrophone) Finish(uint32) MicrophoneChunk { return MicrophoneChunk{Ended: true} }
func (*NativeMicrophone) Stop(uint32)                   {}
func (*NativeMicrophone) Cancel()                       {}
