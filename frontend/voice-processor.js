class VideronVoiceInput extends AudioWorkletProcessor {
  buffer = new Float32Array(1024);
  offset = 0;
  finished = false;

  constructor() {
    super();
    this.port.onmessage = ({data}) => {
      if (data !== 'finish' || this.finished) return;
      this.finished = true;
      if (this.offset) this.port.postMessage(this.buffer.subarray(0,this.offset), [this.buffer.buffer]);
      this.port.postMessage('finished');
    };
  }

  process(inputs) {
    if (this.finished) return false;
    const mono = inputs[0]?.[0];
    if (!mono) return true;
    for (let i = 0; i < mono.length;) {
      const count = Math.min(mono.length - i, this.buffer.length - this.offset);
      this.buffer.set(mono.subarray(i, i + count), this.offset);
      this.offset += count;
      i += count;
      if (this.offset === this.buffer.length) {
        this.port.postMessage(this.buffer, [this.buffer.buffer]);
        this.buffer = new Float32Array(1024);
        this.offset = 0;
      }
    }
    return true;
  }
}

registerProcessor('videron-voice-input', VideronVoiceInput);
