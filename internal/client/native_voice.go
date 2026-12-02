package client

import "videron/internal/desktop"

func (a *App) NativeVoiceDevices() []desktop.MicrophoneDevice {
	return desktop.NativeMicrophoneDevices()
}

func (a *App) AuthorizeNativeVoice() error {
	_, allowed, err := a.voiceAccess()
	if err != nil {
		return err
	}
	if err := desktop.AuthorizeNativeMicrophone(); err != nil {
		return err
	}
	if !allowed() {
		return desktop.ErrMicrophoneCancelled
	}
	return nil
}

func (a *App) StartNativeVoice(deviceID string) (desktop.MicrophoneSession, error) {
	_, allowed, err := a.voiceAccess()
	if err != nil {
		return desktop.MicrophoneSession{}, err
	}
	return a.nativeMicrophone.Start(deviceID, allowed)
}

func (a *App) ReadNativeVoice(id uint32) desktop.MicrophoneChunk {
	return a.nativeMicrophone.Read(id)
}

func (a *App) FinishNativeVoice(id uint32) desktop.MicrophoneChunk {
	return a.nativeMicrophone.Finish(id)
}

func (a *App) StopNativeVoice(id uint32) { a.nativeMicrophone.Stop(id) }
