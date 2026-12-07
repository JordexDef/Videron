import {icon} from './art.js';
import {tr} from './i18n.js';
import {getVoiceSettings, startVoiceRecording, usesVoiceStream, voiceBackend, voiceErrorMessage, voiceModelSize, voiceModelStatus} from './voice-capture.js';
import {createVoiceSegments, createVoiceDecoding} from './voice-segments.js';
import {createVoiceStream} from './voice-stream.js';
import {createVoiceRefinement, voiceAccessRevoked} from './voice-refinement.js';

const stop = '<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor"/></svg>';
// Consecutive capture windows share one native recognizer. An immediately
// reopened microphone waits for its predecessor's cancelled request to unwind.
let retiringCapture = Promise.resolve();

function showButton(label, graphic, className = 'icon-button') {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = className;
  if (graphic) button.innerHTML = graphic;
  else button.textContent = label;
  button.title = label;
  button.setAttribute('aria-label', label);
  return button;
}

export function insertVoiceTranscript(input, transcript, start = input.selectionStart ?? input.value.length, end = input.selectionEnd ?? start) {
  const before = /[^\s(\[«{]$/u.test(input.value.slice(0,start)) && !/^[,.;!?…:)]/u.test(transcript) ? ' ' : '';
  const after = /^[^\s,.;!?…:)\]»}]/u.test(input.value.slice(end)) ? ' ' : '';
  input.setRangeText(before + transcript + after, start, end, 'end');
  input.dispatchEvent(new Event('input', {bubbles:true}));
}

export function voiceInsertion(input) {
  let value = input.value, start = input.selectionStart, end = input.selectionEnd;
  return text => {
    // Replace a selection made before dictation. A new selection made while
    // a final was in flight belongs to the user and must survive the result.
    if (value === input.value && start === input.selectionStart && end === input.selectionEnd) insertVoiceTranscript(input,text);
    else {
      const caret = input.selectionEnd ?? input.value.length;
      insertVoiceTranscript(input,text,caret,caret);
    }
    value = input.value; start = input.selectionStart; end = input.selectionEnd;
  };
}

export function mountQuickNoteVoice({input, actions, signal, onStateChange, canStart}) {
  const native = voiceBackend();
  if (!native) return null;
  const dictate = tr('Диктовать', 'Dictate');
  const mic = showButton(dictate, null, 'button quick-capture-mic');
  const micLabel = document.createElement('span');
  const row = document.createElement('div');
  row.className = 'quick-capture-voice';
  const status = document.createElement('span');
  status.setAttribute('role', 'status');
  const preview = document.createElement('div');
  preview.className = 'quick-capture-voice-preview';
  const previewLabel = document.createElement('span');
  previewLabel.textContent = tr('Предпросмотр', 'Preview');
  const previewText = document.createElement('span');
  preview.append(previewLabel,previewText);
  preview.hidden = true;
  const meter = document.createElement('meter');
  meter.min = 0; meter.max = 1; meter.value = 0;
  meter.setAttribute('aria-label', tr('Уровень микрофона', 'Microphone level'));
  const download = showButton(tr('Скачать и записать', 'Download and record'), null, 'button secondary');
  const cancel = showButton(tr('Отменить диктовку', 'Cancel dictation'), icon('x'));
  row.append(status, meter, download, cancel, preview);
  actions.append(mic);

  let task = null, recorder, segments, decoding, stream, refinement, openingStream, decoderReady, preparing, offer, decoded, insert, lastError, pendingFinal, phase = 'idle';
  const busy = () => !['idle', 'offer', 'error'].includes(phase);

  function show(next, message = '') {
    phase = next;
    row.hidden = !message;
    row.classList.toggle('is-error', next === 'error');
    status.textContent = message;
    meter.hidden = next !== 'recording';
    if (meter.hidden) meter.value = 0;
    download.hidden = next !== 'offer';
    cancel.hidden = next === 'idle' || next === 'error';
    const recording = next === 'recording';
    const label = recording ? tr('Остановить', 'Stop dictation') : next === 'error' ? tr('Повторить диктовку', 'Retry dictation') : dictate;
    mic.innerHTML = recording ? stop : icon('microphone');
    micLabel.textContent = label;
    mic.append(micLabel);
    mic.title = label;
    mic.setAttribute('aria-label', label);
    mic.setAttribute('aria-pressed', String(recording));
    mic.disabled = next === 'offer' || (busy() && !recording);
    if (!recording && next !== 'transcribing') showPreview('');
    onStateChange?.();
  }

  function showPreview(text) {
    previewText.textContent = text;
    preview.hidden = !text;
    if (text) previewText.scrollTop = previewText.scrollHeight;
  }

  function releaseTask() {
    task?.abort();
    task = null;
    const cleanup = [];
    if (openingStream) cleanup.push(openingStream.then(id => native.CancelVoiceStream(id)));
    if (stream) cleanup.push(stream.cancel());
    if (decoding?.busy || refinement?.busy || preparing) {
      const cancel = Promise.resolve().then(() => native.CancelVoice?.());
      cleanup.push(cancel,preparing,decoding?.settle(),refinement?.settle());
    }
    if (cleanup.length) retiringCapture = Promise.allSettled([retiringCapture,...cleanup]).then(() => {});
    recorder = segments = decoding = stream = refinement = openingStream = decoderReady = preparing = offer = insert = pendingFinal = null;
  }
  function abort(restoreFocus = false) {
    releaseTask();
    if (signal.aborted) return;
    show('idle');
    if (restoreFocus) input.focus({preventScroll:true});
  }

  const current = operation => task === operation && !operation.signal.aborted && !signal.aborted;
  function failed(operation, error) {
    if (!current(operation)) return;
    releaseTask();
    show('error', voiceErrorMessage(error));
    input.focus({preventScroll:true});
  }

  function finish() {
    // Stop, the recording limit and Save can all arrive before the last words.
    // Share that finalization so a second gesture doesn't lose the pending text.
    if (phase === 'transcribing') return pendingFinal;
    return pendingFinal = stopRecording(task);
  }
  async function stopRecording(operation) {
    if (phase !== 'recording' || !current(operation)) return false;
    show('transcribing', tr('Распознаём речь…', 'Transcribing speech…'));
    try {
      await recorder.finish();
      if (!current(operation)) return false;
      await decoderReady;
      if (!current(operation)) return false;
      if (stream) {
        try { await stream.finish(); }
        catch (error) {
          if (!refinement || voiceAccessRevoked(error)) throw error;
          await stream.cancel();
        }
        if (current(operation) && refinement) await refinement.finish(recorder.frames);
      }
      else {
        decoding.add(segments?.finish());
        await decoding.settle();
      }
    } catch (error) { failed(operation,error); return false; }
    if (!current(operation)) return false;
    recorder.discard();
    recorder = segments = decoding = stream = refinement = decoderReady = insert = null;
    task = null;
    if (lastError || !decoded) show('error', voiceErrorMessage(lastError ?? 'VOICE_EMPTY'));
    else show('idle');
    input.focus({preventScroll:true});
    return !lastError && decoded;
  }

  function commit(text) {
    decoded = true;
    insert(text);
  }
  function whisperDecoder(operation, {language, model}, started) {
    let hint = null;
    return createVoiceDecoding({
      sampleRate:started.sampleRate,
      read:started.read,
      autoLanguage:language==='auto',
      recognize(wav,partial,phrase) {
        const samePhrase = hint?.from === phrase.from;
        if (language==='auto' && partial && !samePhrase && native.PreviewVoiceLanguage) return native.PreviewVoiceLanguage(wav);
        return native.TranscribeVoice(wav,samePhrase ? hint.language : language,model === 'fast' ? 'fast' : 'accurate',partial);
      },
      cancelPreview:native.CancelVoicePreview && (() => native.CancelVoicePreview()),
      isCurrent:() => current(operation),
      onPreview(text,detected,phrase) {
        if (text && (detected==='ru' || detected==='en')) hint = {from:phrase.from,language:detected};
        showPreview(text);
      },
      onCommit:commit,
      onError(error) { lastError = error; },
    });
  }
  async function openStream(operation, settings, refined) {
    openingStream = native.StartVoiceStream(settings.language);
    let id;
    try { id = await openingStream; }
    catch (error) {
      if (!refined || voiceAccessRevoked(error)) throw error;
      // Whisper remains available if an optional preview model cannot load.
    }
    if (!current(operation)) return; // releaseTask owns any late session.
    openingStream = null;
    if (!id) return;
    if (refined) refinement = createVoiceRefinement({
      level:(from,to) => recorder.level(from,to),
      recognize:(from,to) => native.TranscribeVoice(recorder.read(from,to),settings.language,'accurate',false),
      isCurrent:() => current(operation), onPreview:showPreview, onCommit:commit,
      onError(error) { if (voiceAccessRevoked(error)) failed(operation,error); else lastError = error; },
    });
    stream = createVoiceStream({native,id,takePCM:(from,to) => recorder.readPCM(from,to,!refined),
      onCommit:refinement?.endpoint ?? commit, onPreview:refinement?.preview ?? showPreview,
      onError(error) {
        if (!refinement || voiceAccessRevoked(error)) failed(operation,error);
        else void stream.cancel(); // Finish will refine the remaining audio.
      },
    });
  }
  async function record(operation, settings) {
    if (!current(operation)) return;
    decoded = false;
    insert = voiceInsertion(input);
    lastError = null;
    const endCapture = () => { if (current(operation)) void finish(); };
    let refined = false, through = 0;
    if (settings.model === 'accurate' && settings.language !== 'auto' && native.VoiceStreamStatus) {
      try {
        const status = await native.VoiceStreamStatus(settings.language);
        refined = !!status?.ready && !!status.supported;
      } catch (error) { if (voiceAccessRevoked(error)) throw error; }
      if (!current(operation)) return;
    }
    function onAudio({frames, level}) {
      if (!current(operation)) return;
      through = frames;
      if (recorder && stream) stream.add(frames);
      else if (decoding) decoding.add(segments.push(frames,level));
    }
    show('starting', tr('Включаем микрофон…', 'Starting the microphone…'));
    const model = usesVoiceStream(settings) || refined ? openStream(operation,settings,refined) : null;
    const micReady = startVoiceRecording({deviceId:settings.deviceId, signal:operation.signal, onAudio,
      onLevel:value => { meter.value = value; }, onLimit:endCapture, onEnd:endCapture,
    }).then(started => {
      if (!current(operation)) { started.discard(); return; }
      recorder = started;
      const name = recorder.label;
      show('recording', name ? tr('Запись · {name}', 'Recording · {name}', {name}) : tr('Идёт запись…', 'Recording…'));
      if (document.activeElement === document.body) mic.focus({preventScroll:true});
    });
    decoderReady = Promise.all([model,micReady]).then(() => {
      if (!current(operation)) return;
      if (stream) stream.add(through);
      else {
        decoding = whisperDecoder(operation,settings,recorder);
        segments = createVoiceSegments(recorder.sampleRate);
        // A missing optional preview can fall back after the user has spoken.
        // Feed the same 20 ms windows as the normal microphone path.
        for (let from=0; from<through; from+=320) {
          const to = Math.min(through,from+320);
          decoding.add(segments.push(to,recorder.level(from,to)));
        }
      }
    });
    await decoderReady;
  }

  async function start(prepare) {
    if (busy() || signal.aborted || !canStart()) return;
    const operation = new AbortController();
    task = operation;
    try {
      const accepted = prepare ? offer : null;
      const settings = accepted?.settings ?? getVoiceSettings();
      offer = null;
      show(prepare ? 'downloading' : 'checking', prepare ? tr('Скачиваем модель…', 'Downloading the model…') : tr('Проверяем модель…', 'Checking the model…'));
      await retiringCapture;
      if (!current(operation)) return;
      const request = (async () => {
        const status = await voiceModelStatus(native,settings,prepare);
        if (accepted?.preview && current(operation) && status?.ready) await native.PrepareVoiceStream(settings.language);
        return status;
      })();
      if (prepare) preparing = request;
      const model = await request;
      if (preparing === request) preparing = null;
      if (!current(operation)) return;
      if (!model?.supported) throw new Error('VOICE_UNAVAILABLE');
      if (model.needsRuntime) throw new Error('VOICE_RUNTIME');
      if (!model.ready) {
        if (prepare) throw new Error('VOICE_MODEL');
        let previewBytes = 0;
        if (settings.model === 'accurate' && settings.language !== 'auto' && native.VoiceStreamStatus && native.PrepareVoiceStream) {
          try {
            const optional = await native.VoiceStreamStatus(settings.language);
            if (optional?.supported && !optional.needsRuntime && !optional.ready) previewBytes = optional.downloadBytes;
          } catch (error) { if (voiceAccessRevoked(error)) throw error; }
          if (!current(operation)) return;
        }
        offer = {settings,preview:previewBytes>0};
        task = null;
        const size = voiceModelSize(model.downloadBytes + previewBytes);
        if (offer.preview) show('offer', tr('Для диктовки и предпросмотра нужны две модели ({size}).', 'Dictation and live preview need two models ({size}).', {size}));
        else show('offer', size ? tr('Для диктовки нужна модель ({size}).', 'Dictation requires a model ({size}).', {size}) :
          tr('Для диктовки нужна модель.', 'Dictation requires a model.'));
        if (document.activeElement === document.body) download.focus({preventScroll:true});
        return;
      }
      await record(operation, settings);
    } catch (error) { failed(operation, error); }
  }

  mic.addEventListener('click', () => {
    if (phase === 'recording') void finish();
    else void start(false);
  }, {signal});
  download.addEventListener('click', () => void start(true), {signal});
  cancel.addEventListener('click', () => abort(true), {signal});
  signal.addEventListener('abort', () => abort(), {once:true});
  show('idle');
  return {element:row, busy, canFinish:() => phase === 'recording' || phase === 'transcribing', finish, cancel:abort, start:() => start(false)};
}
