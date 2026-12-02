package client

import "videron/internal/voicetranscribe"

func (a *App) StartVoiceStream(language string) (uint32, error) {
	ctx, allowed, err := a.voiceAccess()
	if err != nil {
		return 0, err
	}
	return a.voiceStream.Start(ctx, language, allowed)
}

func (a *App) PushVoiceStream(id uint32, pcmBase64 string) (voicetranscribe.StreamResult, error) {
	return a.voiceStream.Push(id, pcmBase64)
}

func (a *App) FinishVoiceStream(id uint32) (voicetranscribe.StreamResult, error) {
	return a.voiceStream.Finish(id)
}

func (a *App) CancelVoiceStream(id uint32) { a.voiceStream.Cancel(id) }
