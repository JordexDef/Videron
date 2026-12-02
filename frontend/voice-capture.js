import {getLanguage, tr} from './i18n.js';
import {macOSVoiceSource} from './macos-voice-source.js';

const preferenceKey = 'videron.voice.v1';
const languages = new Set(['auto', 'ru', 'en']);
const voiceSampleRate = 16000;
export const voiceRecordingSeconds = 60;

function voiceSettings(value) {
  const interfaceLanguage = getLanguage().split('-')[0];
  const defaultLanguage = languages.has(interfaceLanguage) ? interfaceLanguage : 'auto';
  return {
    deviceId:typeof value?.deviceId === 'string' && value.deviceId.length <= 512 ? value.deviceId : '',
    language:languages.has(value?.language) ? value.language : defaultLanguage,
    model:['accurate','fast'].includes(value?.model) ? value.model : 'live',
  };
}

export function getVoiceSettings() {
  try { return voiceSettings(JSON.parse(localStorage.getItem(preferenceKey))); }
  catch { return voiceSettings(null); }
}

export function saveVoiceSettings(value) {
  const settings = voiceSettings({...getVoiceSettings(), ...value});
  try { localStorage.setItem(preferenceKey, JSON.stringify(settings)); } catch { /* Use the system default if preferences are unavailable. */ }
  return settings;
}

export function voiceBackend() {
  const app = globalThis.window?.go?.main?.App;
  return app?.VoiceStatus && app.PrepareVoice && app.TranscribeVoice ? app : null;
}

export function usesVoiceStream({model, language}) {
  return model === 'live' && (language === 'ru' || language === 'en');
}

export function voiceModelStatus(native, settings, prepare = false) {
  if (usesVoiceStream(settings)) {
    if (!native.VoiceStreamStatus || !native.PrepareVoiceStream) throw new Error('VOICE_UNAVAILABLE');
    return prepare ? native.PrepareVoiceStream(settings.language) : native.VoiceStreamStatus(settings.language);
  }
  const preset = settings.model === 'fast' ? 'fast' : 'accurate';
  return prepare ? native.PrepareVoice(preset) : native.VoiceStatus(preset);
}

export function voiceModelSize(bytes) {
  if (!Number.isFinite(bytes) || bytes <= 0) return '';
  return new Intl.NumberFormat(getLanguage(), {style:'unit', unit:'megabyte', maximumFractionDigits:0}).format(bytes / 1e6);
}

export function voiceErrorMessage(error) {
  switch (error?.name) {
    case 'NotAllowedError': case 'PermissionDeniedError': case 'SecurityError':
      return tr('Разрешите Videron доступ к микрофону в настройках системы.', 'Allow Videron to use the microphone in your system settings.');
    case 'NotFoundError': case 'DevicesNotFoundError': case 'OverconstrainedError':
      return tr('Микрофон не найден. Подключите его и попробуйте снова.', 'No microphone found. Connect a microphone and try again.');
    case 'NotReadableError': case 'TrackStartError':
      return tr('Не удалось включить микрофон. Проверьте, доступен ли он.', 'Could not start the microphone. Check that it is available.');
    case 'AbortError': return tr('Запись отменена.', 'Recording cancelled.');
  }
  const code = String(error?.message ?? error).match(/\b(?:VOICE_[A-Z_]+|VD_LOCKED)\b/)?.[0];
  switch (code) {
    case 'VOICE_UNAVAILABLE': return tr('Диктовка недоступна в этой сборке.', 'Dictation is unavailable in this build.');
    case 'VOICE_RUNTIME': return tr('Для диктовки нужна полная сборка Videron.', 'Dictation requires the complete Videron build.');
    case 'VOICE_PERMISSION': return tr('Разрешите Videron доступ к микрофону в настройках системы.', 'Allow Videron to use the microphone in your system settings.');
    case 'VOICE_NO_DEVICE': return tr('Микрофон не найден. Подключите его и попробуйте снова.', 'No microphone found. Connect a microphone and try again.');
    case 'VOICE_CAPTURE': return tr('Не удалось начать запись с микрофона.', 'Could not record from the microphone.');
    case 'VOICE_DOWNLOAD': return tr('Не удалось скачать модель. Проверьте подключение и свободное место.', 'Could not download the model. Check your connection and available space.');
    case 'VOICE_MODEL': return tr('Модель диктовки недоступна. Попробуйте загрузить её снова.', 'The dictation model is unavailable. Try downloading it again.');
    case 'VOICE_AUDIO': return tr('Не удалось прочитать запись. Попробуйте надиктовать текст ещё раз.', 'Could not read the recording. Try dictating again.');
    case 'VOICE_EMPTY': return tr('Речь не распознана. Попробуйте сказать чуть громче.', 'No speech detected. Try speaking a little louder.');
    case 'VOICE_BUSY': return tr('Диктовка уже запущена. Подождите и повторите.', 'Dictation is already running. Wait and try again.');
    case 'VOICE_CANCELLED': return tr('Диктовка отменена.', 'Dictation cancelled.');
    case 'VD_LOCKED': return tr('Пространство заблокировано.', 'The workspace is locked.');
    default: return tr('Не удалось распознать запись. Попробуйте ещё раз.', 'Could not transcribe the recording. Try again.');
  }
}

export async function openVoiceMicrophone(deviceId = '') {
  const devices = globalThis.navigator?.mediaDevices;
  if (!devices?.getUserMedia) throw new Error('VOICE_CAPTURE');
  const audio = {channelCount:{ideal:1}, echoCancellation:true, noiseSuppression:true, autoGainControl:true};
  try {
    return await devices.getUserMedia({audio: deviceId ? {...audio, deviceId:{exact:deviceId}} : audio});
  } catch (error) {
    if (!deviceId || !['NotFoundError','OverconstrainedError','DevicesNotFoundError'].includes(error.name)) throw error;
    return devices.getUserMedia({audio});
  }
}

function audioContext(preferredRate) {
  const Context = globalThis.AudioContext ?? globalThis.webkitAudioContext;
  if (!Context) throw new Error('VOICE_CAPTURE');
  if (preferredRate) {
    try { return new Context({sampleRate:preferredRate}); }
    catch { /* Older WebViews may only support the hardware rate. */ }
  }
  return new Context();
}

function levelOf(samples) {
  let sum = 0;
  for (const sample of samples) sum += sample * sample;
  return Math.min(1, Math.sqrt(sum / samples.length) * 4);
}

export function watchVoiceLevel(stream, onLevel) {
  const context = audioContext();
  let frame;
  try {
    const source = context.createMediaStreamSource(stream), meter = context.createAnalyser();
    source.connect(meter);
    const samples = new Float32Array(meter.fftSize);
    function update() {
      meter.getFloatTimeDomainData(samples);
      onLevel(levelOf(samples));
      frame = requestAnimationFrame(update);
    }
    void context.resume().catch(() => {});
    frame = requestAnimationFrame(update);
  } catch (error) {
    void context.close().catch(() => {});
    throw error;
  }
  return () => { cancelAnimationFrame(frame); void context.close().catch(() => {}); };
}

function wavBytes(pcm) {
  const frames = pcm.byteLength / 2;
  const bytes = new Uint8Array(44 + frames * 2), view = new DataView(bytes.buffer);
  const tag = (offset, text) => { for (let i = 0; i < text.length; i++) bytes[offset+i] = text.charCodeAt(i); };
  const u16 = (offset, n) => view.setUint16(offset, n, true);
  const u32 = (offset, n) => view.setUint32(offset, n, true);
  tag(0, 'RIFF'); u32(4, bytes.length - 8); tag(8, 'WAVE');
  tag(12, 'fmt '); u32(16, 16); u16(20, 1); u16(22, 1);
  u32(24, voiceSampleRate); u32(28, voiceSampleRate * 2); u16(32, 2); u16(34, 16);
  tag(36, 'data'); u32(40, frames * 2);
  bytes.set(pcm,44);
  return bytes;
}

// Convert once, as samples arrive. The 16 kHz clock and partial resampling
// interval survive chunk boundaries, including non-integral ratios (44.1 kHz).
export function createVoicePCM(sampleRate, capacity = voiceSampleRate * voiceRecordingSeconds) {
  if (!Number.isFinite(sampleRate) || sampleRate <= 0) throw new Error('VOICE_AUDIO');
  const pcm = new Uint8Array(capacity * 2), view = new DataView(pcm.buffer);
  let frames = 0, weight = 0, sum = 0, inputFrames = 0, lastSample = 0;

  function write(sample) {
    sample = Math.max(-1, Math.min(1, sample));
    view.setInt16(2 * frames++, Math.round(sample * (sample < 0 ? 32768 : 32767)), true);
  }
  function push(samples) {
    if (sampleRate === voiceSampleRate) {
      for (let i = 0; i < samples.length && frames < capacity; i++) write(samples[i]);
    } else if (sampleRate > voiceSampleRate) {
      for (let i = 0; i < samples.length && frames < capacity; i++) {
        const sample = samples[i], room = sampleRate - weight;
        if (room > voiceSampleRate) {
          sum += sample * voiceSampleRate;
          weight += voiceSampleRate;
        } else {
          write((sum + sample * room) / sampleRate);
          weight = voiceSampleRate - room;
          sum = sample * weight;
        }
      }
    } else {
      for (const sample of samples) {
        const boundary = inputFrames++ * voiceSampleRate;
        while (frames < capacity && frames * sampleRate < boundary) {
          const fraction = 1 - (boundary - frames * sampleRate) / voiceSampleRate;
          write(lastSample + (sample - lastSample) * fraction);
        }
        lastSample = sample;
      }
    }
  }
  return {
    push, get frames() { return frames; },
    finish() {
      if (sampleRate < voiceSampleRate) {
        const end = Math.min(capacity, Math.floor(inputFrames * voiceSampleRate / sampleRate));
        while (frames < end) write(lastSample);
      }
    },
    level(from,to) {
      let energy = 0;
      for (let i = from; i < to; i++) energy += view.getInt16(i * 2,true) ** 2;
      return Math.min(1, Math.sqrt(energy / (to - from)) / 8192);
    },
    wav(from,to) { return wavBytes(pcm.subarray(from * 2, Math.min(to,frames) * 2)); },
    readPCM(from,to,release) {
      const chunk = pcm.subarray(from * 2, Math.min(to,frames) * 2);
      const encoded = audioBase64(chunk);
      if (release) chunk.fill(0);
      return encoded;
    },
  };
}

export function makeVoiceWav(samples, sampleRate) {
  if (samples.length > sampleRate * voiceRecordingSeconds) throw new Error('VOICE_AUDIO');
  const pcm = createVoicePCM(sampleRate, Math.floor(samples.length * voiceSampleRate / sampleRate));
  pcm.push(samples);
  pcm.finish();
  return pcm.wav(0,pcm.frames);
}

function audioBase64(bytes) {
  if (typeof bytes.toBase64 === 'function') return bytes.toBase64();
  const slices = [];
  for (let offset = 0; offset < bytes.length; offset += 8192) slices.push(String.fromCharCode(...bytes.subarray(offset, offset + 8192)));
  return btoa(slices.join(''));
}

async function recordingTap(context, receive) {
  if (context.audioWorklet && globalThis.AudioWorkletNode) {
    try {
      await context.audioWorklet.addModule(new URL('./voice-processor.js', import.meta.url));
      const tap = new AudioWorkletNode(context, 'videron-voice-input', {channelCount:1, channelCountMode:'explicit'});
      let drained;
      tap.port.onmessage = ({data}) => {
        if (data === 'finished') drained?.();
        else receive(data);
      };
      return {
        node:tap, flush:() => new Promise(resolve => {
          // A suspended or disconnected audio context may no longer service
          // the port. Never hold the microphone indefinitely awaiting its tail.
          const timer = setTimeout(resolve,200);
          drained = () => { clearTimeout(timer); resolve(); };
          tap.port.postMessage('finish');
        }),
        release:() => { drained?.(); tap.port.close(); },
      };
    } catch { /* Older desktop webviews may require the main-thread audio tap. */ }
  }
  const tap = context.createScriptProcessor(2048, 1, 1);
  tap.onaudioprocess = event => receive(event.inputBuffer.getChannelData(0));
  return {node:tap, release:() => { tap.onaudioprocess = null; }};
}

async function openBrowserVoiceSource({deviceId, signal, onSamples, onEnd}) {
  let context = audioContext(voiceSampleRate), stream, tap, closed = false;
  signal.addEventListener('abort', cleanup, {once:true});

  function cleanup() {
    if (closed) return;
    closed = true;
    signal.removeEventListener('abort', cleanup);
    tap?.release();
    stream?.getTracks().forEach(track => track.stop());
    void context.close().catch(() => {});
  }

  try {
    signal.throwIfAborted();
    // Resume before yielding so the host can use the current input gesture.
    void context.resume().catch(() => {});
    stream = await openVoiceMicrophone(deviceId);
    if (signal.aborted) {
      stream.getTracks().forEach(track => track.stop());
      signal.throwIfAborted();
    }
    let source;
    try { source = context.createMediaStreamSource(stream); }
    catch (error) {
      if (context.sampleRate !== voiceSampleRate || error.name !== 'NotSupportedError') throw error;
      // Some WebViews can construct a 16 kHz context but cannot connect a
      // hardware-rate MediaStream to it. Keep the granted stream and resample here.
      await context.close();
      signal.throwIfAborted();
      context = audioContext();
      void context.resume().catch(() => {});
      source = context.createMediaStreamSource(stream);
    }
    tap = await recordingTap(context, chunk => { if (!closed) onSamples(chunk); });
    if (signal.aborted) {
      tap.release();
      signal.throwIfAborted();
    }
    const muted = context.createGain();
    muted.gain.value = 0;
    source.connect(tap.node).connect(muted).connect(context.destination);
    const track = stream.getAudioTracks()[0];
    if (!track || track.readyState === 'ended') throw new Error('VOICE_CAPTURE');
    track.addEventListener('ended', () => { if (!closed) onEnd?.(); }, {once:true});
    return {label:track.label, sampleRate:context.sampleRate, stop:cleanup,
      async finish() { try { await tap.flush?.(); } finally { cleanup(); } }};
  } catch (error) { cleanup(); throw error; }
}

export async function startVoiceRecording({deviceId, signal, onLevel, onAudio, onLimit, onEnd}) {
  const capacity = voiceSampleRate * voiceRecordingSeconds, windowSize = voiceSampleRate / 50;
  let audio, source, analyzed = 0, lastMeter = 0, meterPeak = 0, stopped = false, finishing, timer;
  const reachedLimit = onLimit ?? (() => { void finish().catch(discard); });
  function discard() {
    stopped = true;
    clearTimeout(timer);
    source?.stop();
    signal.removeEventListener('abort', discard);
    audio = null;
  }
  function analyze(through) {
    const level = audio.level(analyzed,through);
    analyzed = through;
    onAudio?.({frames:through, level, sampleRate:voiceSampleRate});
    meterPeak = Math.max(meterPeak,level);
    if (through - lastMeter >= voiceSampleRate / 12) {
      lastMeter = through;
      onLevel?.(meterPeak);
      meterPeak = 0;
    }
  }
  function receive(chunk) {
    if (stopped || !audio || audio.frames >= capacity) return;
    audio.push(chunk);
    // Analyze equal windows even when native capture batches several hundred
    // milliseconds into one event. Brief pauses inside the batch still count.
    while (analyzed + windowSize <= audio.frames) analyze(analyzed + windowSize);
    if (audio.frames >= capacity && !finishing) reachedLimit();
  }
  function finish() {
    if (stopped) return Promise.resolve();
    clearTimeout(timer);
    return finishing ??= (async () => {
      try {
        if (source.finish) await source.finish();
        else source.stop();
      } finally {
        stopped = true;
        if (audio) {
          audio.finish();
          if (analyzed < audio.frames) analyze(audio.frames);
        }
      }
    })();
  }

  signal.addEventListener('abort', discard, {once:true});
  try {
    const open = macOSVoiceSource()?.open ?? openBrowserVoiceSource;
    source = await open({deviceId, signal, onSamples:receive, onEnd});
    signal.throwIfAborted();
    audio = createVoicePCM(source.sampleRate,capacity);
    timer = setTimeout(reachedLimit, voiceRecordingSeconds * 1000);
    function read(from, to) {
      if (!audio || to <= from) return '';
      return audioBase64(audio.wav(from,to));
    }
    return {label:source.label, sampleRate:voiceSampleRate, get frames() { return audio?.frames ?? 0; },
      read, readPCM:(from,to,release) => audio?.readPCM(from,to,release), level:(from,to) => audio.level(from,to), finish, discard, stop() {
      // Immediate whole-recording snapshot for callers that do not stream.
      audio?.finish();
      const wav = read(0,audio?.frames ?? 0);
      discard();
      return wav;
    }};
  } catch (error) { discard(); throw error; }
}
