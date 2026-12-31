registerProcessor("tap",class extends AudioWorkletProcessor{process(e){let s=e[0];return s&&s[0]&&this.port.postMessage(s.map(r=>r.slice(0))),!0}});
