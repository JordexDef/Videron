// Work in input samples so throttled UI timers cannot extend or cut a phrase.
export function createVoiceSegments(sampleRate) {
  const samples = seconds => Math.round(seconds * sampleRate);
  const silence = samples(.50), lead = samples(.20), tail = samples(.20);
  const minVoice = samples(.14), firstPreview = samples(1.2), updateEvery = samples(2.3);
  const longPhrase = samples(7), shortPause = samples(.22), maxPhrase = samples(14);
  let previous = 0, floor = 0, start = null, lastVoice = 0, voiced = 0, nextPreview = 0, firstLoud = 0;
  let noise = .014;

  function finish(forced = false) {
    const phrase = start !== null && voiced >= minVoice ?
      {from:start, to:forced ? previous : Math.min(previous, lastVoice + tail), final:true} : null;
    floor = previous;
    start = null;
    voiced = 0;
    return phrase;
  }

  return {
    push(frames, level) {
      const width = frames - previous;
      previous = frames;
      // The meter is four times RMS. Learn the idle room level and use a
      // lower threshold inside a phrase to retain quiet word endings.
      const threshold = start === null ? Math.min(.045, Math.max(.012, 2.8 * noise)) :
        Math.min(.035, Math.max(.009, 1.8 * noise));
      if (level >= threshold) {
        if (start === null) {
          firstLoud = frames - width;
          start = Math.max(floor, firstLoud - lead);
          nextPreview = firstLoud + firstPreview;
        }
        voiced += width;
        lastVoice = frames;
      } else {
        if (start === null) noise += (level-noise) * -Math.expm1(-width / (.4 * sampleRate));
        else {
          const pause = frames - lastVoice;
          if (pause >= silence || (frames - firstLoud >= longPhrase && pause >= shortPause)) return finish();
        }
      }
      if (start === null) return null;
      if (frames - firstLoud >= maxPhrase) return finish(true);
      if (frames >= nextPreview && lastVoice === frames && voiced >= minVoice) {
        nextPreview = frames + updateEvery;
        return {from:start, to:frames, final:false};
      }
      return null;
    },
    finish,
  };
}

// Finals stay in recording order. Only the latest draft is worth spending
// another model pass on. A slow draft yields when a final phrase arrives.
export function createVoiceDecoding({sampleRate, read, recognize, cancelPreview, autoLanguage=false, isCurrent, onPreview, onCommit, onError}) {
  const finalPhrases = [];
  let preview, pending = null, activePreview = null, lastPreview = null, visiblePhrase = null;

  async function drain() {
    while (isCurrent() && (finalPhrases.length || preview)) {
      const phrase = finalPhrases.shift() ?? preview;
      if (phrase === preview) preview = null;
      if (!phrase.final && lastPreview?.from === phrase.from && phrase.to < lastPreview.next) continue;
      const started = performance.now();
      if (!phrase.final) activePreview = {from:phrase.from, obsolete:false, cancellation:null};
      try {
        const audio = read(phrase.from, phrase.to);
        const result = audio ? await recognize(audio,!phrase.final,phrase) : '';
        const text = String((typeof result === 'object' ? result?.text : result) ?? '').trim();
        if (!isCurrent()) return;
        if (phrase.final && text) onCommit(text);
        if (!phrase.final && text && !activePreview.obsolete) {
          visiblePhrase = phrase.from;
          onPreview(text,result?.language,phrase);
        }
      } catch (error) {
        if (!isCurrent()) return;
        if (/\bVOICE_EMPTY\b/.test(String(error?.message ?? error))) continue;
        if (phrase.final) onError(error);
      } finally {
        if (!phrase.final) {
          const elapsed = (performance.now() - started) / 1000;
          // On slower CPUs, avoid immediately decoding almost the same prefix
          // again when several partial updates arrived during this pass.
          lastPreview = {from:phrase.from, next:phrase.to + Math.round(elapsed * sampleRate)};
          if (activePreview.cancellation) await activePreview.cancellation;
          activePreview = null;
        } else if (isCurrent()) onPreview('');
      }
    }
  }

  function schedule() {
    if (pending) return;
    pending = drain().finally(() => {
      pending = null;
      if (isCurrent() && (finalPhrases.length || preview)) schedule();
    });
  }

  return {
    get busy() { return pending !== null; },
    add(phrase) {
      if (!phrase) return;
      if (phrase.final) {
        // Auto detection can be slower than the phrase itself. Let its first
        // draft surface and identify the language while the final is waiting.
        if (activePreview && !activePreview.obsolete && (!autoLanguage || visiblePhrase===activePreview.from)) {
          activePreview.obsolete = true;
          if (cancelPreview) activePreview.cancellation = Promise.resolve().then(cancelPreview).catch(() => {});
        }
        const waiting = finalPhrases.at(-1);
        if (!autoLanguage && waiting && phrase.to - waiting.from <= 14 * sampleRate && phrase.from - waiting.to <= 2 * sampleRate) {
          waiting.to = phrase.to;
        } else finalPhrases.push(phrase);
        if (preview?.from <= phrase.from) preview = null;
      } else preview = phrase;
      schedule();
    },
    async settle() { while (pending) await pending; },
  };
}
