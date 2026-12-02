import {createVoiceSegments} from './voice-segments.js';

const sampleRate = 16000, maxClip = 15 * sampleRate;
const revoked = error => /\b(?:VOICE_CANCELLED|VD_LOCKED)\b/.test(String(error?.message ?? error));
export {revoked as voiceAccessRevoked};

function speechClips(from, to, level, hasDraft) {
  const detector = createVoiceSegments(sampleRate), clips = [];
  function collect(phrase) {
    if (!phrase?.final) return;
    const start = from + phrase.from, end = from + phrase.to;
    const last = clips.at(-1);
    if (last && end - last.from <= maxClip && start - last.to <= sampleRate) last.to = end;
    else clips.push({from:start,to:end});
  }
  for (let frame=from; frame<to; frame+=320) {
    const end = Math.min(frame+320,to);
    collect(detector.push(end-from,level(frame,end)));
  }
  collect(detector.finish());
  // The streaming model can hear soft speech even below the energy gate.
  if (!clips.length && hasDraft && from<to) clips.push({from,to});
  return clips;
}

// The editable draft receives only finished text. Interim words, including
// endpoints awaiting Whisper, stay together in the separate live preview.
export function createVoiceRefinement({level, recognize, isCurrent, onPreview, onCommit, onError}) {
  const pending = [];
  let tail = Promise.resolve(), cursor = 0, received = 0, partial = '', rendered = '';
  let held, holdTimer, hasPhrase = false;

  function render() {
    if (!isCurrent()) return;
    const next = [...pending.map(job=>job.draft), held?.draft, partial].filter(Boolean).join(' ');
    if (rendered === next) return;
    rendered = next;
    onPreview(next);
  }
  async function refine(job) {
    if (!isCurrent()) return;
    const parts = [];
    let failure;
    for (const clip of job.clips) {
      for (let from=clip.from; from<clip.to; from+=maxClip) {
        try {
          const text = await recognize(from,Math.min(clip.to,from+maxClip));
          if (!isCurrent()) return;
          if (text) parts.push(text);
        } catch (error) {
          if (!isCurrent()) return;
          if (revoked(error)) { onError(error); return; }
          failure = error;
        }
      }
    }
    pending.shift();
    render();
    const text = failure && job.draft ? job.draft : parts.join(' ') || job.draft;
    if (text) onCommit(text);
    else if (failure && !/\bVOICE_EMPTY\b/.test(String(failure))) onError(failure);
  }
  function enqueue(job) {
    pending.push(job);
    tail = tail.then(() => refine(job));
  }
  function flushHeld() {
    clearTimeout(holdTimer);
    if (held && isCurrent()) enqueue(held);
    held = null;
  }
  function endpoint(draft, end, stopping = false) {
    if (!isCurrent() || end <= received) return;
    received = end;
    const clips = speechClips(cursor,end,level,!!draft);
    // The endpoint arrives after acoustic silence. Keep a little unused audio
    // for the next word's onset without ever passing the same speech twice.
    cursor = Math.max(end - sampleRate * .75, clips.at(-1)?.to ?? end);
    partial = '';
    // A brief rhetorical pause can split a fragment such as “ask not” from
    // the rest of the sentence. Give Whisper that context in the same clip.
    if (held && clips.length) {
      const first = clips[0], before = held.clips[0];
      if (first.from - before.to <= 2 * sampleRate && first.to - before.from <= maxClip) {
        first.from = before.from;
        draft = [held.draft, draft].filter(Boolean).join(' ');
        held = null;
      }
    }
    flushHeld();
    if (clips.length) {
      const job = {draft,clips};
      const brief = clips.length === 1 && clips[0].to - clips[0].from <= 4 * sampleRate &&
        draft && draft.split(/\s+/u).length <= 2;
      if (hasPhrase && brief && !stopping) {
        held = job;
        holdTimer = setTimeout(flushHeld, 1500);
      } else enqueue(job);
      hasPhrase = true;
    }
    render();
  }
  return {
    get busy() { return !!held || pending.length > 0; },
    preview(text) {
      partial = text;
      if (held) {
        clearTimeout(holdTimer);
        if (!text) holdTimer = setTimeout(flushHeld, 1500);
      }
      render();
    },
    endpoint,
    finish(end) { endpoint(partial,end,true); flushHeld(); return tail; },
    settle() { flushHeld(); return tail; },
  };
}
