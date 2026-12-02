import assert from 'node:assert/strict';
import test from 'node:test';
import {macOSVoiceSource} from '../frontend/macos-voice-source.js';

function mockMac(t, app) {
  const navigator = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  const window = Object.getOwnPropertyDescriptor(globalThis, 'window');
  Object.defineProperty(globalThis, 'navigator', {value:{platform:'MacIntel'}, configurable:true});
  Object.defineProperty(globalThis, 'window', {value:{go:{main:{App:app}}}, configurable:true});
  t.after(() => {
    if (navigator) Object.defineProperty(globalThis, 'navigator', navigator);
    else delete globalThis.navigator;
    if (window) Object.defineProperty(globalThis, 'window', window);
    else delete globalThis.window;
  });
}

test('macOS reads native microphone data without using WebKit mediaDevices', {timeout:1500}, async t => {
  const calls = [];
  mockMac(t, {
    NativeVoiceDevices:async () => [{id:'mic', label:'Built-in microphone'}],
    AuthorizeNativeVoice:async () => { calls.push('authorize'); },
    StartNativeVoice:async device => {
      calls.push(['start', device]);
      return {id:5, label:'Built-in microphone', sampleRate:16000};
    },
    ReadNativeVoice:async id => {
      calls.push(['read', id]);
      return {pcm:Buffer.from([0, 128, 0, 0, 0, 64]).toString('base64'), ended:true};
    },
    StopNativeVoice:async id => { calls.push(['stop', id]); },
  });
  const source = macOSVoiceSource();
  assert.deepEqual(await source.enumerate(), [{kind:'audioinput', deviceId:'mic', label:'Built-in microphone'}]);
  assert.deepEqual(calls, []);
  const ended = Promise.withResolvers(), chunks = [];
  const session = await source.open({deviceId:'mic', signal:new AbortController().signal,
    onSamples:samples => chunks.push(samples), onEnd:ended.resolve});
  assert.equal(session.label, 'Built-in microphone');
  assert.equal(session.sampleRate, 16000);
  await ended.promise;
  session.stop();
  assert.deepEqual(chunks, [new Float32Array([-1, 0, 0.5])]);
  assert.deepEqual(calls, ['authorize', ['start', 'mic'], ['read', 5], ['stop', 5]]);
});

test('macOS cancellation while authorizing never activates the microphone', async t => {
  const permission = Promise.withResolvers();
  mockMac(t, {
    NativeVoiceDevices:async () => [],
    AuthorizeNativeVoice:() => permission.promise,
    StartNativeVoice:() => assert.fail('cancelled start must not capture'),
  });
  const operation = new AbortController();
  const opening = macOSVoiceSource().open({signal:operation.signal});
  operation.abort();
  permission.resolve();
  await assert.rejects(opening, {name:'AbortError'});
});

test('macOS cancellation while starting releases a late native session', async t => {
  const starting = Promise.withResolvers(), calls = [];
  mockMac(t, {
    NativeVoiceDevices:async () => [],
    AuthorizeNativeVoice:async () => {},
    StartNativeVoice:() => starting.promise,
    StopNativeVoice:async id => { calls.push(id); },
    ReadNativeVoice:() => assert.fail('cancelled session must not deliver audio'),
  });
  const operation = new AbortController();
  const opening = macOSVoiceSource().open({signal:operation.signal});
  await Promise.resolve();
  operation.abort();
  starting.resolve({id:6});
  await assert.rejects(opening, {name:'AbortError'});
  assert.deepEqual(calls, [6]);
});

test('Stop delivers the in-flight poll before the native microphone tail exactly once', {timeout:1500}, async t => {
  const polling = Promise.withResolvers(), previous = Promise.withResolvers();
  const samples = [], calls = [];
  mockMac(t, {
    NativeVoiceDevices:async () => [], AuthorizeNativeVoice:async () => {},
    StartNativeVoice:async () => ({id:8, sampleRate:16000}),
    ReadNativeVoice:async () => { polling.resolve(); return previous.promise; },
    FinishNativeVoice:async id => { calls.push(id); return {pcm:'AEA='}; },
    StopNativeVoice:async () => assert.fail('native session already finished'),
  });
  const session = await macOSVoiceSource().open({signal:new AbortController().signal,
    onSamples:data => samples.push(...data), onEnd:() => assert.fail('manual stop')});
  await polling.promise;
  const done = session.finish();
  assert.equal(session.finish(),done);
  previous.resolve({pcm:'AIA='});
  await done;
  session.stop();
  assert.deepEqual(samples,[-1,0.5]);
  assert.deepEqual(calls,[8]);
});

test('cancelling while the microphone drains discards the tail', async t => {
  const started = Promise.withResolvers(), tail = Promise.withResolvers(), calls = [];
  mockMac(t, {
    NativeVoiceDevices:async () => [], AuthorizeNativeVoice:async () => {},
    StartNativeVoice:async () => ({id:10, sampleRate:16000}),
    ReadNativeVoice:async () => assert.fail('no scheduled poll after Stop'),
    FinishNativeVoice:async () => { started.resolve(); return tail.promise; },
    StopNativeVoice:async id => { calls.push(id); },
  });
  const operation = new AbortController();
  const session = await macOSVoiceSource().open({signal:operation.signal,
    onSamples:() => assert.fail('audio leaked after cancellation')});
  const done = session.finish();
  await started.promise;
  operation.abort();
  tail.resolve({pcm:'AEA='});
  await done;
  assert.deepEqual(calls,[10]);
});
