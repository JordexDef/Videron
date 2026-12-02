// One decoder owns the recording from start to finish. While native decoding
// is busy only the latest microphone position is queued, never another WAV.
export function createVoiceStream({native, id, takePCM, onCommit, onPreview, onError}) {
  const packet = 1600; // 100 ms of 16 kHz audio
  const maxPacket = 16000;
  let through = 0, sent = 0, draining, finishing, cancellation, error;
  let ending = false, closed = false, preview = '';

  function apply(result) {
    if (closed) return;
    const next = result.partial || '';
    if (preview !== next) {
      preview = next;
      onPreview(next);
    }
    if (result.text) onCommit(result.text,sent);
  }
  function available() {
    return !closed && !error && through > sent && (ending || through - sent >= packet);
  }
  async function drain() {
    while (available()) {
      const end = Math.min(through, sent + maxPacket);
      const chunk = takePCM(sent,end);
      sent = end;
      apply(await native.PushVoiceStream(id,chunk));
    }
  }
  function schedule() {
    if (draining || !available()) return;
    draining = drain().catch(reason => {
      if (closed) return;
      error = reason;
      onError(reason);
    }).finally(() => {
      draining = null;
      schedule();
    });
  }
  async function finish() {
    ending = true;
    schedule();
    while (draining) await draining;
    if (error) throw error;
    if (closed) return;
    apply(await native.FinishVoiceStream(id));
    closed = true;
  }
  return {
    add(frames) {
      if (ending || closed) return;
      through = frames;
      schedule();
    },
    finish() { return finishing ??= finish(); },
    cancel() {
      if (!closed) {
        closed = true;
        cancellation = Promise.allSettled([native.CancelVoiceStream(id),draining,finishing]);
      }
      return cancellation;
    },
  };
}
