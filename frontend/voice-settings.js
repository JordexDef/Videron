import {tr} from './i18n.js';
import {macOSVoiceSource} from './macos-voice-source.js';
import {getVoiceSettings, saveVoiceSettings, openVoiceMicrophone, watchVoiceLevel, voiceErrorMessage, voiceModelSize, voiceModelStatus} from './voice-capture.js';

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export function mountVoiceSettings(native) {
  const section = element('section', 'vault-settings-section voice-settings');
  section.append(element('h3', '', tr('Голосовой ввод', 'Voice input')));
  const fields = element('div', 'voice-settings-fields');
  const microphone = element('select');
  const language = element('select');
  const quality = element('select');
  function addField(label, control) {
    const row = element('label', 'vault-field', label);
    row.append(control);
    fields.append(row);
  }
  addField(tr('Микрофон', 'Microphone'), microphone);
  addField(tr('Язык диктовки', 'Dictation language'), language);
  language.append(new Option(tr('Авто', 'Auto'), 'auto'), new Option(tr('Русский', 'Russian'), 'ru'),
    new Option(tr('Английский', 'English'), 'en'));
  addField(tr('Распознавание', 'Recognition'), quality);
  quality.append(new Option(tr('В реальном времени', 'Real time'), 'live'),
    new Option(tr('Точнее', 'More accurate'), 'accurate'), new Option(tr('Быстрее', 'Faster'), 'fast'));
  const config = getVoiceSettings();
  language.value = config.language;
  quality.value = config.model;
  microphone.onchange = () => {
    stopTest();
    config.deviceId = microphone.value;
    saveVoiceSettings(config);
  };
  language.onchange = () => {
    config.language = language.value;
    saveVoiceSettings(config);
    void refreshModel();
  };
  quality.onchange = () => {
    config.model = quality.value;
    saveVoiceSettings(config);
    void refreshModel();
  };

  const controls = element('div', 'voice-settings-test');
  const test = element('button', 'button secondary'); test.type = 'button';
  const level = element('meter');
  level.max = 1;
  level.value = 0;
  level.setAttribute('aria-label', tr('Уровень сигнала микрофона', 'Microphone input level'));
  controls.append(test, level);
  const feedback = element('p', 'vault-error'); feedback.setAttribute('role', 'alert');
  const model = element('p', 'vault-hint voice-model-status'); model.setAttribute('role', 'status');
  const modeHint = element('p', 'vault-hint');
  const prepare = element('button', 'button secondary'); prepare.type = 'button'; prepare.hidden = true;
  section.append(fields, modeHint, controls, feedback, model, prepare);

  const media = globalThis.navigator?.mediaDevices;
  const mac = macOSVoiceSource();
  const canCapture = !!mac || !!media?.getUserMedia;
  const events = new AbortController();
  let capture, stream, stopLevel, microphones, preparing = false, disposed = false;
  function refreshTestButton() {
    test.textContent = capture ? tr('Остановить проверку', 'Stop test') : tr('Проверить микрофон', 'Test microphone');
    test.disabled = !canCapture;
    test.setAttribute('aria-pressed', String(!!capture));
  }
  function stopTest() {
    capture?.abort();
    capture = null;
    stopLevel?.();
    stopLevel = null;
    stream?.getTracks().forEach(track => track.stop());
    stream = null;
    level.value = 0;
    refreshTestButton();
  }
  async function refreshMicrophones() {
    const devices = await (mac ? mac.enumerate() : media?.enumerateDevices?.())?.catch(() => []) ?? [];
    if (disposed) return;
    const inputs = devices.filter(device => device.kind === 'audioinput' && device.deviceId &&
      !['default','communications'].includes(device.deviceId));
    const signature = JSON.stringify([config.deviceId, inputs]);
    if (signature === microphones) return;
    microphones = signature;
    microphone.replaceChildren(new Option(tr('Системный по умолчанию', 'System default'), ''));
    for (const [index, device] of inputs.entries()) {
      microphone.add(new Option(device.label || tr('Микрофон {number}', 'Microphone {number}', {number:index + 1}), device.deviceId));
    }
    if (config.deviceId && !inputs.some(device => device.deviceId === config.deviceId)) {
      microphone.add(new Option(tr('Выбранный микрофон недоступен', 'Selected microphone unavailable'), config.deviceId));
    }
    microphone.value = config.deviceId;
    microphone.disabled = !canCapture;
  }
  async function testMicrophone() {
    feedback.textContent = '';
    if (capture) { stopTest(); return; }
    const {signal} = capture = new AbortController();
    refreshTestButton();
    try {
      if (mac) {
        await mac.open({deviceId:config.deviceId, signal, onSamples:samples => {
          const power = samples.reduce((sum, sample) => sum + sample * sample, 0);
          level.value = Math.min(1, 4 * Math.sqrt(power / samples.length));
        }, onEnd:stopTest});
        return;
      }
      const opened = await openVoiceMicrophone(config.deviceId);
      if (signal.aborted) {
        opened.getTracks().forEach(track => track.stop());
        return;
      }
      stream = opened;
      stopLevel = watchVoiceLevel(stream, value => { level.value = value; });
      for (const track of stream.getTracks()) track.addEventListener('ended', stopTest, {once:true, signal});
      await refreshMicrophones();
    } catch (error) {
      if (signal.aborted) return;
      stopTest();
      feedback.textContent = voiceErrorMessage(error);
    }
  }
  let downloadPreview = false;
  function modelStatus({ready, supported, downloadBytes, needsRuntime}, preview) {
    if (disposed) return;
    downloadPreview = !!preview?.supported && !preview.ready;
    prepare.hidden = !supported || (ready && !downloadPreview) || needsRuntime || !canCapture;
    prepare.disabled = false;
    const size = voiceModelSize((downloadBytes || 0) + (downloadPreview ? preview.downloadBytes : 0));
    if (ready && downloadPreview) prepare.textContent = tr('Скачать потоковый предпросмотр · {size}', 'Download live preview · {size}', {size});
    else prepare.textContent = size ? tr('Скачать модель · {size}', 'Download model · {size}', {size}) : tr('Скачать модель', 'Download model');
    if (!supported) model.textContent = tr('Локальное распознавание недоступно в этой сборке.', 'Local transcription is unavailable in this build.');
    else if (!canCapture) model.textContent = tr('Эта сборка не может получить доступ к микрофону.', 'This build cannot access the microphone.');
    else if (needsRuntime) model.textContent = voiceErrorMessage('VOICE_RUNTIME');
    else if (ready) model.textContent = tr('Модель готова. Аудио распознаётся на этом компьютере.', 'Model ready. Audio is transcribed on this computer.');
    else model.textContent = tr('Для первого запуска нужна модель распознавания. Дальше диктовка работает без сети.',
      'Download the recognition model once. Dictation then works offline.');
  }
  let modelRequest = 0;
  async function refreshModel() {
    const request = ++modelRequest;
    const hybrid = config.model === 'accurate' && config.language !== 'auto' && !!native.VoiceStreamStatus;
    modeHint.hidden = config.model !== 'live' && !hybrid;
    if (hybrid) modeHint.textContent = tr('С потоковым предпросмотром слова видны сразу. После паузы Whisper уточняет фразу и расставляет знаки препинания.',
      'With live preview installed, words appear as you speak. After a pause, Whisper refines the phrase and adds punctuation.');
    else if (!modeHint.hidden) modeHint.textContent = config.language === 'auto' ?
      tr('Для вывода по словам выберите русский или английский. В режиме «Авто» Whisper распознаёт речь по фразам.',
        'Choose Russian or English to see words as you speak. Auto uses Whisper to transcribe one phrase at a time.') :
      tr('Слова появляются во время речи и могут уточняться до конца фразы.',
        'Words appear as you speak and can change until the phrase is complete.');
    prepare.hidden = true;
    feedback.textContent = '';
    model.textContent = tr('Проверяем модель…', 'Checking the model…');
    try {
      const [status, preview] = await Promise.all([voiceModelStatus(native, config),
        hybrid ? native.VoiceStreamStatus(config.language).catch(() => null) : null]);
      if (request === modelRequest) modelStatus(status, preview);
    } catch (error) {
      if (!disposed && request === modelRequest) feedback.textContent = voiceErrorMessage(error);
    }
  }
  prepare.onclick = async () => {
    if (preparing) return;
    preparing = prepare.disabled = quality.disabled = language.disabled = true;
    feedback.textContent = '';
    model.textContent = tr('Загружаем модель распознавания…', 'Downloading the recognition model…');
    try {
      await voiceModelStatus(native, config, true);
      if (downloadPreview && !disposed) await native.PrepareVoiceStream(config.language);
      if (!disposed) await refreshModel();
    }
    catch (error) {
      if (disposed) return;
      feedback.textContent = voiceErrorMessage(error);
      model.textContent = '';
      prepare.disabled = false;
    } finally { preparing = quality.disabled = language.disabled = false; }
  };
  test.onclick = testMicrophone;
  media?.addEventListener?.('devicechange', () => { void refreshMicrophones(); }, {signal:events.signal});
  const devicePoll = mac && setInterval(refreshMicrophones, 1500);
  refreshTestButton();
  void refreshMicrophones();
  void refreshModel();

  return {element:section, dispose() {
    if (disposed) return;
    disposed = true;
    clearInterval(devicePoll);
    events.abort();
    stopTest();
    if (preparing) void native.CancelVoice().catch(() => {});
  }};
}
