import assert from 'node:assert/strict';
import {test} from 'node:test';
import {createVoiceStream} from '../frontend/voice-stream.js';
import {mountQuickNoteVoice, voiceInsertion} from '../frontend/quick-note-voice.js';
import {createVoiceRefinement} from '../frontend/voice-refinement.js';
import {voiceModelSize} from '../frontend/voice-capture.js';

test('slow live decoding receives every sample once, in order, and drains a short tail on Stop', async () => {
  const first = Promise.withResolvers(), requests = [], previews = [], commits = [];
  const native = {
    PushVoiceStream(id,chunk) {
      assert.equal(id,3);
      requests.push(chunk);
      return requests.length === 1 ? first.promise : {partial:'two words'};
    },
    FinishVoiceStream() { requests.push('finish'); return {text:'two words', partial:''}; },
    CancelVoiceStream:assert.fail,
  };
  const decoder = createVoiceStream({native,id:3,takePCM:(from,to)=>[from,to],
    onPreview:text=>previews.push(text), onCommit:text=>commits.push(text), onError:assert.fail});
  for (let frame=320; frame<=49600; frame+=320) decoder.add(frame);
  decoder.add(49670);
  const finished = decoder.finish();
  assert.equal(decoder.finish(),finished);
  assert.deepEqual(requests,[[0,1600]]);
  first.resolve({text:'one',partial:'two'});
  await finished;
  assert.deepEqual(requests,[[0,1600],[1600,17600],[17600,33600],[33600,49600],[49600,49670],'finish']);
  assert.deepEqual(previews,['two','two words','']);
  assert.deepEqual(commits,['one','two words']);
});

test('closing a note during a native push or final cannot publish text into the next capture', async () => {
  for (const stage of ['push','final']) {
    const pending = Promise.withResolvers(), cancelled = [], native = {
      PushVoiceStream() { return stage === 'push' ? pending.promise : {}; },
      FinishVoiceStream() { assert.equal(stage,'final'); return pending.promise; },
      CancelVoiceStream(id) { cancelled.push(id); },
    };
    const decoder = createVoiceStream({native,id:18,takePCM:()=>'',onCommit:assert.fail,onPreview:assert.fail,onError:assert.fail});
    if (stage === 'push') decoder.add(1600);
    const ended = decoder.finish();
    const cancellation = decoder.cancel();
    assert.equal(decoder.cancel(),cancellation);
    pending.resolve({text:'late',partial:'late'});
    await Promise.all([ended,cancellation]);
    assert.deepEqual(cancelled,[18]);
  }
});

test('a decoder failure stops consuming new microphone frames and is reported on Stop', async () => {
  const reason = new Error('VOICE_AUDIO'), failures = [], requests = [];
  const native = {
    PushVoiceStream(id) { requests.push(id); return Promise.reject(reason); },
    FinishVoiceStream:assert.fail, CancelVoiceStream() {},
  };
  let cancelling;
  const decoder = createVoiceStream({native,id:1,takePCM:()=>'',onPreview:assert.fail,onCommit:assert.fail,
    onError(e) { failures.push(e); cancelling = decoder.cancel(); }});
  decoder.add(1600);
  decoder.add(3200);
  await assert.rejects(decoder.finish(),e=>e===reason);
  await cancelling;
  assert.deepEqual(requests,[1]);
  assert.deepEqual(failures,[reason]);
});

test('ordered Whisper corrections keep later live words visible and keep drafts if refinement fails', async () => {
  const first = Promise.withResolvers(), requests = [], previews = [], commits = [];
  const refiner = createVoiceRefinement({level:()=>1,isCurrent:()=>true,onError:assert.fail,
    onPreview:text=>previews.push(text),onCommit:text=>commits.push(text),recognize(from,to) {
      requests.push([from,to]);
      return requests.length===1 ? first.promise : Promise.reject(Error('VOICE_EMPTY'));
    }});
  refiner.preview('won');
  refiner.endpoint('won',16000);
  refiner.preview('too');
  refiner.endpoint('two',32000);
  await Promise.resolve();
  assert.deepEqual(requests,[[0,16000]]);
  assert.deepEqual(previews,['won','won too','won two']);
  const finished = refiner.finish(32000);
  first.resolve('One.');
  await finished;
  assert.deepEqual(commits,['One.','two']);
  assert.deepEqual(requests,[[0,16000],[16000,32000]]);
  assert.deepEqual(previews.slice(-2),['two','']);
});

test('an uninterrupted accurate recording is split into contiguous bounded clips, and silence stays empty', async () => {
  for (const voiced of [false,true]) {
    const calls = [], text = [], end = 43 * 16000;
    const refiner = createVoiceRefinement({level:()=>voiced ? 1 : 0,isCurrent:()=>true,onError:assert.fail,
      onPreview:()=>{},onCommit:s=>text.push(s),recognize(from,to) { calls.push([from,to]);return 'ok'; }});
    await refiner.finish(end);
    if (voiced) {
      assert.equal(calls[0][0],0);
      assert.equal(calls.at(-1)[1],end);
      assert(calls.every(([from,to],i)=>to-from<=15*16000 && (!i || from===calls[i-1][1])));
      assert.equal(text.join(' '),calls.map(()=>'ok').join(' '));
    } else assert.deepEqual([calls,text],[[],[]]);
  }
});

test('locking a workspace while Whisper refines an utterance drops the result and all queued work', async () => {
  const first = Promise.withResolvers(), calls = [];
  let active = true;
  const refiner = createVoiceRefinement({level:()=>1,isCurrent:()=>active,onError:assert.fail,
    onPreview:()=>{},onCommit:assert.fail,recognize(from,to) { calls.push([from,to]);return first.promise; }});
  refiner.endpoint('draft',16000);
  refiner.endpoint('more',32000);
  await Promise.resolve();
  active = false;
  first.resolve('late');
  await refiner.settle();
  assert.deepEqual(calls,[[0,16000]]);
});

test('the first transcript replaces the original selection, subsequent delayed words preserve a newly selected edit', () => {
  const input = {
    value:'First old line', selectionStart:6, selectionEnd:9, dispatchEvent(){},
    setRangeText(text,from,to) {
      this.value = this.value.slice(0,from) + text + this.value.slice(to);
      this.selectionStart = this.selectionEnd = from+text.length;
    }
  };
  const insert = voiceInsertion(input);
  insert('new');
  assert.equal(input.value,'First new line');
  input.value += ' edited';
  input.selectionStart = 15; input.selectionEnd = 21;
  insert('later');
  assert.equal(input.value,'First new line edited later');
  input.selectionStart = 0; input.selectionEnd = 5;
  insert('words');
  assert.equal(input.value,'First words new line edited later');
});

function fakeCapture(t, native, prefs = {model:'live',language:'ru'}) {
  class Control extends EventTarget {
    classList = {add(){}, toggle(){}};
    children = [];
    value = ''; selectionStart = 0; selectionEnd = 0;
    setAttribute(key,val) { this[key] = val; }
    append(...children) { this.children.push(...children); }
    focus() {}
    setRangeText(text,start,end) {
      this.value = this.value.slice(0,start)+text+this.value.slice(end);
      this.selectionStart = this.selectionEnd = start+text.length;
    }
  }
  let tap, opened = 0, stopped = 0;
  const track = {label:'Input', addEventListener(){}, stop(){ stopped++; }};
  const cable = {connect:node=>node};
  class AudioContext {
    sampleRate = 16000;
    async resume() {} async close() {}
    createMediaStreamSource() { return cable; }
    createGain() { return {...cable,gain:{}}; }
    createScriptProcessor() { return tap = {...cable}; }
  }
  for (const [key,value] of [
    ['document',{createElement:()=>new Control()}], ['window',{go:{main:{App:native}}}],
    ['AudioContext',AudioContext], ['localStorage',{getItem:()=>JSON.stringify(prefs)}],
  ]) {
    const previous = Object.getOwnPropertyDescriptor(globalThis,key);
    Object.defineProperty(globalThis,key,{configurable:true,value});
    t.after(() => { if (previous) Object.defineProperty(globalThis,key,previous); else delete globalThis[key]; });
  }
  t.mock.getter(globalThis,'navigator',()=>({mediaDevices:{async getUserMedia() {
    opened++;
    return {getTracks:()=>[track],getAudioTracks:()=>[track]};
  }}}));
  return {
    open(signal) {
      const actions = new Control(), input = new Control();
      const voice = mountQuickNoteVoice({input,actions,signal,canStart:()=>true});
      return {...voice,mic:actions.children[0],input};
    },
    get opened() { return opened; }, get stopped() { return stopped; },
    feed(samples) { tap.onaudioprocess({inputBuffer:{getChannelData:()=>samples}}); },
  };
}
const turn = () => new Promise(resolve=>setImmediate(resolve));

test('a late native Start is cancelled before a newly opened capture checks its model', async t => {
  const pending = Promise.withResolvers(), cancelling = Promise.withResolvers(), events = [];
  const fixture = fakeCapture(t,{
    VoiceStatus:assert.fail, PrepareVoice:assert.fail, TranscribeVoice:assert.fail, PrepareVoiceStream:assert.fail,
    VoiceStreamStatus() { events.push('status'); return {ready:events.length===1,supported:true}; },
    StartVoiceStream() { events.push('start'); return pending.promise; },
    CancelVoiceStream(id) { events.push(id); return cancelling.promise; }, PushVoiceStream:assert.fail,
  });
  const first = new AbortController(), second = new AbortController();
  const old = fixture.open(first.signal).start();
  await turn();
  assert.equal(fixture.opened,1);
  fixture.feed(new Float32Array(5000).fill(.25));
  first.abort();
  assert.equal(fixture.stopped,1);
  const next = fixture.open(second.signal).start();
  pending.resolve(14);
  await turn();
  assert.deepEqual(events,['status','start',14]);
  cancelling.resolve();
  await Promise.all([old,next]);
  assert.deepEqual(events,['status','start',14,'status']);
  assert.equal(fixture.opened,1); // The next note was only offered a download.
  second.abort();
});

test('pressing Stop during cold start releases the mic immediately and decodes the very first sample through the tail', async t => {
  const loading = Promise.withResolvers(), chunks = [], events = new AbortController();
  const fixture = fakeCapture(t,{
    VoiceStatus:assert.fail, PrepareVoice:assert.fail, TranscribeVoice:assert.fail, PrepareVoiceStream:assert.fail,
    VoiceStreamStatus:()=>({ready:true,supported:true}), StartVoiceStream:()=>loading.promise,
    PushVoiceStream(_id,pcm) { chunks.push(Buffer.from(pcm,'base64')); return {}; },
    FinishVoiceStream:()=>({text:'сначала'}), CancelVoiceStream:assert.fail,
  });
  const voice = fixture.open(events.signal), start = voice.start();
  await turn();
  assert.equal(voice.mic['aria-pressed'],'true');
  const samples = Float32Array.from({length:7331},(_,i)=>i ? -.5 : .25);
  fixture.feed(samples);
  voice.mic.dispatchEvent(new Event('click'));
  await turn();
  assert.equal(fixture.stopped,1);
  assert.deepEqual(chunks,[]);
  loading.resolve(5);
  await start;
  await turn();
  const pcm = Buffer.concat(chunks);
  assert.equal(pcm.length,samples.length*2);
  assert.equal(pcm.readInt16LE(0),8192);
  assert.equal(pcm.readInt16LE(pcm.length-2),-16384);
  assert.equal(voice.input.value,'сначала');
  assert.equal(voice.busy(),false);
  events.abort();
});

test('a fresh Accurate installation offers the combined size once and opens the mic only after both explicit downloads', async t => {
  const downloaded = Promise.withResolvers(), calls = [], events = new AbortController();
  t.after(()=>events.abort());
  let liveReady = false;
  const fixture = fakeCapture(t,{
    VoiceStatus:()=>({ready:false,supported:true,downloadBytes:100e6}),
    VoiceStreamStatus:()=>({ready:liveReady,supported:true,downloadBytes:40e6}),
    PrepareVoice:async model=>{ calls.push(model);return {ready:true,supported:true}; },
    PrepareVoiceStream:async lang=>{ calls.push(lang); await downloaded.promise; liveReady = true; },
    StartVoiceStream:async ()=>15, CancelVoiceStream(){}, TranscribeVoice:assert.fail,
  },{model:'accurate',language:'ru'});
  const voice = fixture.open(events.signal);
  await voice.start();
  assert(voice.element.children[0].textContent.includes(voiceModelSize(140e6)));
  assert.deepEqual(calls,[]);
  assert.equal(fixture.opened,0);
  voice.element.children[2].dispatchEvent(new Event('click'));
  await turn();
  assert.deepEqual(calls,['accurate','ru']);
  assert.equal(fixture.opened,0);
  downloaded.resolve();
  await turn();
  assert.equal(fixture.opened,1);
  assert.equal(voice.mic['aria-pressed'],'true');
});

test('an installed Accurate model starts offline when no optional preview is installed', async t => {
  const events = new AbortController();
  t.after(()=>events.abort());
  const fixture = fakeCapture(t,{
    VoiceStatus:()=>({ready:true,supported:true}), VoiceStreamStatus:()=>({ready:false,supported:true,downloadBytes:40e6}),
    PrepareVoice:assert.fail, PrepareVoiceStream:assert.fail, StartVoiceStream:assert.fail, TranscribeVoice:assert.fail,
  },{model:'accurate',language:'ru'});
  const voice = fixture.open(events.signal);
  await voice.start();
  assert.equal(fixture.opened,1);
  assert.equal(voice.mic['aria-pressed'],'true');
});
