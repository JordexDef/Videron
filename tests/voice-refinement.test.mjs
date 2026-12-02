import assert from 'node:assert/strict';
import {test} from 'node:test';
import {createVoiceRefinement} from '../frontend/voice-refinement.js';

test('a short mid-sentence endpoint keeps its following context for Whisper', async () => {
  const clips = [], commits = [], previews = [];
  const refiner = createVoiceRefinement({
    level:() => 1, isCurrent:() => true, onError:assert.fail,
    recognize:async (from,to) => { clips.push([from,to]); return clips.length === 1 ? 'Friends,' : 'ask not what follows.'; },
    onPreview:text => previews.push(text), onCommit:text => commits.push(text),
  });
  refiner.endpoint('friends',32000);
  refiner.endpoint('as not',48000);
  refiner.preview('what follows');
  await Promise.resolve();
  assert(previews.includes('friends as not what follows'));
  refiner.endpoint('what follows',96000);
  await refiner.finish(96000);
  assert.deepEqual(clips,[[0,32000],[32000,96000]]);
  assert.deepEqual(commits,['Friends,','ask not what follows.']);
});

test('unused silence at an endpoint supplies the next word with pre-roll', async () => {
  const clips = [];
  const refiner = createVoiceRefinement({
    level:from => from < 16000 || from >= 29120 ? 1 : 0,
    isCurrent:() => true, onError:assert.fail, onPreview() {}, onCommit() {},
    recognize:async (from,to) => { clips.push([from,to]); return 'phrase'; },
  });
  refiner.endpoint('first phrase',28800);
  refiner.endpoint('next phrase starts here',48000);
  await refiner.finish(48000);
  assert.equal(clips.length,2);
  assert(clips[1][0] >= clips[0][1]);
  assert(clips[1][0] <= 29120 - 3200);
});
