package client

import (
	"context"

	"videron/internal/voicetranscribe"
)

func (a *App) VoiceStatus(preset string) voicetranscribe.Status { return a.voice.Status(preset) }

func (a *App) VoiceStreamStatus(language string) voicetranscribe.Status {
	return voicetranscribe.StreamingStatus(language)
}

func (a *App) PrepareVoiceStream(language string) (voicetranscribe.Status, error) {
	ctx, allowed, err := a.voiceAccess()
	if err != nil {
		return voicetranscribe.Status{}, err
	}
	return a.voice.PrepareStreaming(ctx, language, allowed)
}

// PrepareVoice downloads the recognizer and model after the user's explicit
// setup action. TranscribeVoice uses the installed files and never downloads.
func (a *App) PrepareVoice(preset string) (voicetranscribe.Status, error) {
	ctx, allowed, err := a.voiceAccess()
	if err != nil {
		return voicetranscribe.Status{}, err
	}
	return a.voice.Prepare(ctx, preset, allowed)
}

func (a *App) TranscribeVoice(wavBase64, language, preset string, preview bool) (string, error) {
	ctx, allowed, err := a.voiceAccess()
	if err != nil {
		return "", err
	}
	return a.voice.Transcribe(ctx, wavBase64, language, preset, preview, allowed)
}

func (a *App) CancelVoice() { a.voice.Cancel() }

func (a *App) PreviewVoiceLanguage(wavBase64 string) (voicetranscribe.Transcript, error) {
	ctx, allowed, err := a.voiceAccess()
	if err != nil {
		return voicetranscribe.Transcript{}, err
	}
	return a.voice.PreviewLanguage(ctx, wavBase64, allowed)
}

func (a *App) CancelVoicePreview() { a.voice.CancelPreview() }

func (a *App) voiceAccess() (context.Context, func() bool, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if !a.canUnlockNote() || a.ctx == nil {
		return nil, nil, errLocked
	}
	generation := a.noteExportGeneration.Load()
	return a.ctx, func() bool {
		return generation == a.noteExportGeneration.Load() && !a.folderSessions.Revoking() && !a.sessionLockPending.Load()
	}, nil
}
