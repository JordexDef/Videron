function decodePCM16(encoded) {
  const bytes = atob(encoded), samples = new Float32Array(bytes.length / 2);
  for (let i = 0; i < samples.length; i++) {
    const value = bytes.charCodeAt(i * 2) | bytes.charCodeAt(i * 2 + 1) << 8;
    samples[i] = (value << 16 >> 16) / 32768;
  }
  return samples;
}

export function macOSVoiceSource() {
  const app = globalThis.window?.go?.main?.App;
  if (!globalThis.navigator?.platform?.startsWith('Mac') || !app?.NativeVoiceDevices) return null;

  async function enumerate() {
    const devices = await app.NativeVoiceDevices();
    return (devices ?? []).map(({id, label}) => ({kind:'audioinput', deviceId:id, label}));
  }

  async function open({deviceId, signal, onSamples, onEnd}) {
    signal.throwIfAborted();
    await app.AuthorizeNativeVoice();
    signal.throwIfAborted();
    const {id, label, sampleRate} = await app.StartNativeVoice(deviceId || '');
    let stopped = false, timer, reading, finishing;

    function detach() {
      stopped = true;
      clearTimeout(timer);
      signal.removeEventListener('abort', stop);
    }

    function stop() {
      if (stopped) return;
      detach();
      void app.StopNativeVoice(id).catch(() => {});
    }

    function scheduleRead() {
      timer = setTimeout(() => { reading = consume(); }, 75);
    }

    async function consume() {
      let chunk;
      try { chunk = await app.ReadNativeVoice(id); }
      catch { chunk = {ended:true}; }
      if (stopped) return;
      if (chunk.pcm) onSamples(decodePCM16(chunk.pcm));
      if (stopped) return;
      if (chunk.ended) {
        stop();
        if (!finishing) onEnd?.();
      } else if (!finishing) scheduleRead();
    }

    // Drain in capture order. A poll can already own earlier samples when the
    // user presses Stop. Cancelling the recording drops either pending result.
    async function drain() {
      await reading;
      if (stopped) return;
      try {
        const chunk = await app.FinishNativeVoice(id);
        if (stopped) return;
        detach();
        if (chunk.pcm) onSamples(decodePCM16(chunk.pcm));
      } catch (error) { stop(); throw error; }
    }
    function finish() {
      clearTimeout(timer);
      return finishing ??= drain();
    }

    if (signal.aborted) {
      stop();
      signal.throwIfAborted();
    }
    signal.addEventListener('abort', stop, {once:true});
    scheduleRead();
    return {label, sampleRate, stop, finish};
  }

  return {enumerate, open};
}
