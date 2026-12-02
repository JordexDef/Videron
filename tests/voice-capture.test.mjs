import assert from 'node:assert/strict';
import {test} from 'node:test';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';
import {getLanguage, setLanguage} from '../frontend/i18n.js';
import {createVoicePCM, getVoiceSettings, makeVoiceWav, openVoiceMicrophone, saveVoiceSettings, startVoiceRecording, voiceModelStatus} from '../frontend/voice-capture.js';
import {insertVoiceTranscript} from '../frontend/quick-note-voice.js';
import {createVoiceSegments, createVoiceDecoding} from '../frontend/voice-segments.js';

test('new dictation follows the built-in interface language and preserves an explicit choice', t => {
  const saved = new Map(), previous = getLanguage();
  const descriptor = Object.getOwnPropertyDescriptor(globalThis,'localStorage');
  Object.defineProperty(globalThis,'localStorage',{configurable:true,value:{
    getItem:key=>saved.get(key) ?? null, setItem:(key,value)=>saved.set(key,value)
  }});
  t.after(() => {
    setLanguage(previous);
    if (descriptor) Object.defineProperty(globalThis,'localStorage',descriptor);
    else delete globalThis.localStorage;
  });
  setLanguage('en');
  assert.equal(getVoiceSettings().language,'en');
  assert.equal(getVoiceSettings().model,'live');
  setLanguage('ru');
  assert.equal(getVoiceSettings().language,'ru');
  saveVoiceSettings({language:'auto'});
  assert.equal(getVoiceSettings().language,'auto');
  saveVoiceSettings({model:'fast'});
  assert.equal(getVoiceSettings().model,'fast');
  assert.equal(getVoiceSettings().language,'auto');
  saveVoiceSettings({model:'accurate'});
  assert.equal(getVoiceSettings().model,'accurate');
});

test('model downloads and readiness checks select the same backend as dictation', () => {
  const native = {
    VoiceStreamStatus:lang=>'stream '+lang, PrepareVoiceStream:lang=>'prepare stream '+lang,
    VoiceStatus:model=>'whisper '+model, PrepareVoice:model=>'prepare whisper '+model,
  };
  for (const [model,language,engine] of [
    ['live','en','stream en'], ['live','ru','stream ru'], ['live','auto','whisper accurate'],
    ['fast','ru','whisper fast'], ['accurate','en','whisper accurate'],
  ]) {
    assert.equal(voiceModelStatus(native,{model,language}),engine);
    assert.equal(voiceModelStatus(native,{model,language},true),'prepare '+engine);
  }
});

test('microphone audio becomes a canonical little-endian 16 kHz mono WAV', () => {
  const wav = makeVoiceWav(new Float32Array([1,1,1,-1,-1,-1,0,1,-1]), 48000);
  const view = new DataView(wav.buffer);
  const tag = offset => Buffer.from(wav.subarray(offset, offset + 4)).toString('ascii');
  assert.deepEqual([tag(0),tag(8),tag(12),tag(36)], ['RIFF','WAVE','fmt ','data']);
  assert.equal(view.getUint32(4,true), wav.length - 8);
  assert.equal(view.getUint16(20,true), 1);
  assert.equal(view.getUint16(22,true), 1);
  assert.equal(view.getUint32(24,true), 16000);
  assert.equal(view.getUint16(34,true), 16);
  assert.equal(view.getUint32(40,true), 6);
  assert.deepEqual([44,46,48].map(offset=>view.getInt16(offset,true)), [32767,-32768,0]);
  assert.throws(() => makeVoiceWav(new Float32Array(0), 0), /VOICE_AUDIO/);
  assert.throws(() => makeVoiceWav(new Float32Array(16000 * 60 + 1), 16000), /VOICE_AUDIO/);
});

test('an unplugged preferred microphone falls back to default without retrying rejected permission', async t => {
  const options = [];
  let denied = false;
  const stream = {};
  t.mock.getter(globalThis, 'navigator', () => ({mediaDevices:{async getUserMedia(request) {
    options.push(request.audio.deviceId);
    if (denied) throw new DOMException('', 'NotAllowedError');
    if (request.audio.deviceId) throw new DOMException('', 'NotFoundError');
    return stream;
  }}}));
  assert.equal(await openVoiceMicrophone('disconnected'), stream);
  assert.deepEqual(options, [{exact:'disconnected'}, undefined]);
  denied = true;
  await assert.rejects(openVoiceMicrophone('permission'), {name:'NotAllowedError'});
  assert.deepEqual(options.at(-1), {exact:'permission'});
  assert.equal(options.length, 3);
});

test('the transcript replaces the selection, fitting the surrounding typed draft', () => {
  const input = {
    value:'Before old after', selectionStart:7, selectionEnd:10,
    setRangeText(text, from, to, mode) {
      assert.equal(mode,'end');
      this.value = this.value.slice(0,from) + text + this.value.slice(to);
    }, dispatchEvent(event) { assert.equal(event.type, 'input'); }
  };
  insertVoiceTranscript(input, 'new content');
  assert.equal(input.value, 'Before new content after');
  input.selectionStart = input.selectionEnd = input.value.length;
  insertVoiceTranscript(input, 'with a sentence.');
  assert.equal(input.value, 'Before new content after with a sentence.');
});

test('dictation ignores quiet intervals, previews continuous speech and commits the phrase on a pause', () => {
  const segments = createVoiceSegments(1000);
  const boundaries = [];
  for (let frame = 20; frame <= 5000; frame += 20) {
    const voice = frame > 1000 && frame <= 3900;
    const phrase = segments.push(frame, voice ? .13 : .016);
    if (phrase) boundaries.push(phrase);
  }
  assert.deepEqual(boundaries, [
    {from:800, to:2200, final:false},
    {from:800, to:4100, final:true},
  ]);
  assert.equal(segments.finish(), null);
});

test('a stale live preview cannot overwrite completed text or arrive after cancellation', async () => {
  let current = true, resolve;
  const history = [];
  const decoder = createVoiceDecoding({
    sampleRate:1000,
    read:(_from, to) => String(to),
    recognize(wav, partial) {
      history.push(['request', wav, partial]);
      return new Promise(done => { resolve = done; });
    },
    isCurrent:() => current,
    onPreview:text => history.push(['preview', text]),
    onCommit:text => history.push(['commit', text]),
    onError:assert.fail,
  });
  decoder.add({from:0, to:2000, final:false});
  decoder.add({from:0, to:3200, final:false});
  decoder.add({from:0, to:4000, final:true});
  resolve('unfinished');
  await Promise.resolve();
  resolve('complete phrase');
  await decoder.settle();
  assert.deepEqual(history, [
    ['request', '2000', true], ['request', '4000', false],
    ['commit', 'complete phrase'], ['preview', ''],
  ]);

  decoder.add({from:5000, to:7500, final:false});
  current = false;
  resolve('discarded');
  await decoder.settle();
  assert.deepEqual(history.at(-1), ['request', '7500', true]);
});

test('incremental PCM produces gapless, reusable 16 kHz excerpts at different microphone rates', () => {
  for (const rate of [8000,16000,44100,48000,96000]) {
    const data = Float32Array.from({length:rate + 1}, (_,i) => Math.sin(i / 31));
    const pcm = createVoicePCM(rate);
    for (let i=0; i<data.length; i+=137) pcm.push(data.subarray(i,i+137));
    pcm.finish();
    assert.equal(pcm.frames, Math.floor(data.length * 16000 / rate));
    const one = pcm.wav(0,pcm.frames);
    assert.deepEqual(one, makeVoiceWav(data,rate));
    assert.deepEqual(pcm.wav(199,501).slice(44), one.slice(44+199*2,44+501*2));
    const view = new DataView(one.buffer), step = rate / 16000;
    for (let i=0; i<pcm.frames; i+=97) {
      const start = step * i, stop = step * (i+1), index = Math.floor(start);
      let sample;
      if (step < 1) sample = data[index] + (data[Math.min(data.length-1,index+1)]-data[index])*(start-index);
      else {
        sample = 0;
        for (let j=index; j<stop; j++) sample += data[j] * (Math.min(stop,j+1)-Math.max(start,j)) / step;
      }
      assert.ok(Math.abs(view.getInt16(44 + 2*i,true) - Math.round(sample * (sample < 0 ? 32768 : 32767))) <= 1);
    }
  }
});

test('quiet speech survives the room gate and a long utterance breaks at a breath before the hard limit', () => {
  const segments = createVoiceSegments(1000), finals = [];
  for (let t=20; t<=9500; t+=20) {
    const quiet = t<=1000 || (t>8000 && t<=8300) || t>9000;
    const phrase = segments.push(t,quiet ? .003 : .022);
    if (phrase?.final) finals.push(phrase);
  }
  assert.deepEqual(finals, [{from:800,to:8200,final:true},{from:8220,to:9200,final:true}]);
});

test('final decoding waits for a scoped preview cancellation and never drops the next phrase', async () => {
  const partial = Promise.withResolvers(), cancelled = Promise.withResolvers(), calls = [];
  const decoder = createVoiceDecoding({
    sampleRate:1000, read:(a,b) => [a,b].join('-'), isCurrent:() => true,
    recognize:(audio,preview) => { calls.push(audio); return preview ? partial.promise : audio; },
    cancelPreview:() => { calls.push('cancel'); partial.reject(Error('VOICE_CANCELLED')); return cancelled.promise; },
    onPreview:text => { assert.equal(text,''); }, onCommit:text => calls.push('commit '+text), onError:assert.fail,
  });
  decoder.add({from:0,to:1200,final:false});
  decoder.add({from:0,to:3200,final:true});
  decoder.add({from:8000,to:10000,final:true});
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls,['0-1200','cancel']);
  cancelled.resolve();
  await decoder.settle();
  assert.deepEqual(calls,['0-1200','cancel','0-3200','commit 0-3200','8000-10000','commit 8000-10000']);
});

test('slow decoding skips queued prefixes with too little new speech', async t => {
  let time=0;
  t.mock.method(performance,'now',() => time);
  const first=Promise.withResolvers(), requests=[];
  const decoder=createVoiceDecoding({
    sampleRate:1000, read:(_from,to)=>String(to), isCurrent:()=>true,
    recognize:(audio) => { requests.push(audio); return requests.length===1 ? first.promise : audio; },
    onPreview:()=>{}, onCommit:assert.fail, onError:assert.fail,
  });
  decoder.add({from:0,to:1200,final:false});
  decoder.add({from:0,to:3500,final:false});
  time=4000;
  first.resolve('draft');
  await decoder.settle();
  assert.deepEqual(requests,['1200']);
  decoder.add({from:0,to:5800,final:false});
  await decoder.settle();
  assert.deepEqual(requests,['1200','5800']);
});

test('Auto displays its first pending draft and supplies the source phrase before the final starts', async () => {
  const first=Promise.withResolvers(), seen=[];
  const decoder=createVoiceDecoding({
    sampleRate:1000, read:(_from,to)=>String(to), isCurrent:()=>true, autoLanguage:true,
    recognize:(audio,partial,phrase) => { seen.push(['request',audio,partial,phrase.from]); return partial ? first.promise : 'Все слова'; },
    cancelPreview:assert.fail, onError:assert.fail, onCommit:text=>seen.push(['commit',text]),
    onPreview:(text,language,phrase) => { if (text) seen.push(['preview',text,language,phrase.from]); },
  });
  decoder.add({from:200,to:1400,final:false});
  decoder.add({from:200,to:2200,final:true});
  decoder.add({from:2500,to:3300,final:true});
  first.resolve({text:'Все',language:'ru'});
  await decoder.settle();
  assert.deepEqual(seen,[['request','1400',true,200],['preview','Все','ru',200],
    ['request','2200',false,200],['commit','Все слова'],['request','3300',false,2500],['commit','Все слова']]);
});

test('a WebView that requires a native-rate context drains the final worklet samples on Stop', async t => {
  const rates=[], stops=[], windows=[];
  const track = {label:'test',addEventListener(){},stop:()=>stops.push('stop')};
  t.mock.getter(globalThis,'navigator',() => ({platform:'Win32',mediaDevices:{async getUserMedia() {
    return {getTracks:() => [track],getAudioTracks:() => [track]};
  }}}));
  const cable = {connect:node => node};
  class Context {
    constructor(options) { this.sampleRate=options?.sampleRate ?? 48000; rates.push(this.sampleRate); }
    async resume() {} async close() {}
    audioWorklet = {async addModule() {}};
    createMediaStreamSource() {
      if (this.sampleRate === 16000) throw new DOMException('hardware rate required','NotSupportedError');
      return cable;
    }
    createGain() { return {...cable,gain:{}}; }
  }
  const code = await readFile(new URL('../frontend/voice-processor.js',import.meta.url),'utf8');
  let node, processor;
  const Processor = vm.runInNewContext(code+'\nVideronVoiceInput', {
    registerProcessor(){}, AudioWorkletProcessor:class {
      port = {postMessage(data) { queueMicrotask(() => node.port.onmessage({data})); }};
    }
  });
  class Worklet {
    constructor() { node=this; processor=new Processor(); }
    connect(other) { return other; }
    port = {close(){},postMessage(data) { processor.port.onmessage({data}); }};
  }
  for (const [name,value] of [['AudioContext',Context],['AudioWorkletNode',Worklet]]) {
    const old = Object.getOwnPropertyDescriptor(globalThis,name);
    Object.defineProperty(globalThis,name,{value,configurable:true});
    t.after(() => { if (old) Object.defineProperty(globalThis,name,old); else delete globalThis[name]; });
  }
  const recording = await startVoiceRecording({signal:new AbortController().signal,onAudio:e=>windows.push(e.frames),onLimit:assert.fail});
  t.after(() => recording.discard());
  processor.process([[new Float32Array(1500).fill(.25)]]);
  await Promise.resolve();
  assert.deepEqual(windows,[320]);
  await recording.finish();
  assert.deepEqual(rates,[16000,48000]);
  assert.deepEqual(windows,[320,500]);
  assert.equal(Buffer.from(recording.read(0,500),'base64').length,44+500*2);
  const finalWave = Buffer.from(recording.read(0,500),'base64').subarray(44);
  assert.deepEqual(Buffer.from(recording.readPCM(0,500),'base64'), finalWave);
  assert.deepEqual(Buffer.from(recording.readPCM(0,320,true),'base64'), finalWave.subarray(0,640));
  assert.deepEqual(Buffer.from(recording.readPCM(320,500,true),'base64'), finalWave.subarray(640));
  assert.deepEqual(Buffer.from(recording.readPCM(0,500),'base64'),Buffer.alloc(1000));
  assert.deepEqual(stops,['stop']);
});
