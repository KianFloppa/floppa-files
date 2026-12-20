// Recorder tap: hands every block of microphone samples to the page (src/js/record.js).
registerProcessor("tap", class extends AudioWorkletProcessor {
  process(inputs) {
    const ch = inputs[0];
    if (ch && ch[0]) this.port.postMessage(ch.map((c) => c.slice(0)));
    return true;
  }
});
