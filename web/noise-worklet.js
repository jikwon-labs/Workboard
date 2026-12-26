// The noise reduction of a huddle's microphone in a browser, on the
// browser's audio thread: noise.wasm (crates/wb-noise) takes 480 samples at
// a time (10 ms at 48 kHz), the browser gives 128. media.js starts it.
class Noise extends AudioWorkletProcessor {
  constructor(options) {
    super();
    const module = new WebAssembly.Module(options.processorOptions.wasm);
    this.wasm = new WebAssembly.Instance(module, {}).exports;
    this.filter = this.wasm.noise_new();
    this.at = this.wasm.noise_samples(this.filter);
    this.ready = new Float32Array(480);
    this.next = new Float32Array(480);
    this.n = 0;
    this.stopped = false;
    this.port.onmessage = () => {
      this.stopped = true;
    };
  }

  process(inputs, outputs) {
    if (this.stopped) return false;
    const from = inputs[0][0];
    const to = outputs[0][0];
    for (let i = 0; i < to.length; i++) {
      to[i] = this.ready[this.n];
      this.next[this.n] = from ? from[i] : 0;
      this.n += 1;
      if (this.n === 480) {
        this.n = 0;
        // (made anew each time: the view goes stale if the memory grows)
        const shared = new Float32Array(this.wasm.memory.buffer, this.at, 480);
        shared.set(this.next);
        this.wasm.noise_process(this.filter);
        this.ready.set(new Float32Array(this.wasm.memory.buffer, this.at, 480));
      }
    }
    return true;
  }
}

registerProcessor("workboard-noise", Noise);
