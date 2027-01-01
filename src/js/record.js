// Voice recorder. The microphone is read raw (no browser voice filters unless asked), sample by sample through an
// AudioWorklet, and kept in memory; nothing is uploaded. Takes are saved as WAV (lossless), or MP3 / M4A through
// Mediabunny like the other audio tools.
import { Input, Output, Conversion, BlobSource, BufferTarget, ALL_FORMATS, Mp3OutputFormat, Mp4OutputFormat, canEncodeAudio } from "mediabunny";
import { getOpts, setStatus, fmtSize } from "./common.js";

const $ = (id) => document.getElementById(id);
const recBtn = $("rec-btn"), pauseBtn = $("rec-pause"), cancelBtn = $("rec-cancel"), timeEl = $("rec-time"), meter = $("rec-meter"), wave = $("rec-wave");
const takesEl = $("takes"), micSel = document.querySelector('select[name="mic"]'), clipEl = $("rec-clip");
const infoEl = $("rec-info"), countEl = $("rec-count");
let micKey = "";   // which mic + filter setting is open; the mic stays open between takes so they start instantly

let ctx = null, stream = null, node = null, src = null;
let state = "idle";            // idle | count | rec | paused
let chunks = [], frames = 0, rate = 48000, chans = 1, peak = 0, clipped = false, level = 0;
let takeNo = 0, countTimer = null, endedAt = new Date();
const takes = [];              // { li, no, size, saved }, newest last

const fmtTime = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}.${Math.floor((s * 10) % 10)}`;

async function listMics() {
  try {
    const devs = (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === "audioinput");
    const keep = micSel.value;
    micSel.innerHTML = devs.map((d, i) => `<option value="${d.deviceId}">${(d.label || `Microphone ${i + 1}`).replace(/</g, "&lt;")}</option>`).join("") || '<option value="">Default microphone</option>';
    let want = keep;
    try { want = want || localStorage.getItem("ff-mic") || ""; } catch { /* storage off */ }
    if (want && devs.some((d) => d.deviceId === want)) micSel.value = want;
  } catch { /* no device list: the default microphone is used */ }
}

async function openMic() {
  const clean = !!getOpts().clean;
  const key = micSel.value + "|" + clean;
  if (ctx && key === micKey) return;
  closeMic();
  stream = await navigator.mediaDevices.getUserMedia({
    audio: {
      deviceId: micSel.value ? { exact: micSel.value } : undefined,
      echoCancellation: clean, noiseSuppression: clean, autoGainControl: clean,
      // no sample rate or channel request: the mic sends what it does best
    },
  });
  const track = stream.getAudioTracks()[0], st = track.getSettings();
  ctx = new AudioContext({ sampleRate: st.sampleRate || undefined, latencyHint: "interactive" });
  rate = ctx.sampleRate;
  await ctx.audioWorklet.addModule("/assets/rec-worklet.js");
  src = ctx.createMediaStreamSource(stream);
  node = new AudioWorkletNode(ctx, "tap", { numberOfInputs: 1, numberOfOutputs: 0, channelCountMode: "explicit", channelCount: Math.min(2, st.channelCount || 1) });
  node.port.onmessage = (e) => onBlock(e.data);
  src.connect(node);
  micKey = key;
  track.onended = () => { closeMic(); showInfo(); };
  await listMics();  // names appear once the browser has permission
  if (st.deviceId && [...micSel.options].some((o) => o.value === st.deviceId)) micSel.value = st.deviceId;
  try { localStorage.setItem("ff-mic", micSel.value); } catch { /* storage off */ }
  showInfo(track.label, rate, st, clean);
  requestAnimationFrame(draw);
}

function showInfo(label, sr, st, clean) {
  if (!label) { infoEl.textContent = "Microphone off. It opens when you start recording."; infoEl.className = "rec-info muted"; return; }
  const khz = (sr / 1000).toFixed(sr % 1000 ? 1 : 0);
  const filt = clean ? "voice filters on" : (st.echoCancellation || st.noiseSuppression || st.autoGainControl) ? "voice filters forced on by the browser" : "no filters";
  const low = sr < 44100;
  infoEl.innerHTML = "";
  infoEl.append(`${label}: ${khz} kHz, ${(st.channelCount || 1) > 1 ? "stereo" : "mono"}, ${filt}`);
  if (low) infoEl.append(document.createElement("br"), "Phone quality: this is a headset or Bluetooth mic. Pick your main microphone in Settings.");
  infoEl.className = "rec-info " + (low ? "bad" : "good");
}

function closeMic() {
  try { src && src.disconnect(); node && node.port.close(); } catch { /* already closed */ }
  stream && stream.getTracks().forEach((t) => t.stop());
  ctx && ctx.close();
  ctx = stream = node = src = null;
  micKey = "";
}

function onBlock(block) {
  let p = 0;
  for (const c of block) for (let i = 0; i < c.length; i++) { const v = Math.abs(c[i]); if (v > p) p = v; }
  level = Math.max(p, level * 0.85);
  if (state !== "rec") return;
  chans = block.length;
  chunks.push(block);
  frames += block[0].length;
  if (p > peak) peak = p;
  if (p >= 0.995) clipped = true;
}

// level meter + rolling waveform, drawn only while the mic is open
const bars = [];
function draw() {
  if (!ctx) { meter.style.setProperty("--lvl", "0%"); return; }
  const db = level > 0 ? 20 * Math.log10(level) : -90;
  meter.style.setProperty("--lvl", Math.max(0, Math.min(100, (db + 60) / 60 * 100)) + "%");
  meter.classList.toggle("hot", level > 0.89);
  if (state !== "count") timeEl.textContent = fmtTime(frames / rate);
  clipEl.hidden = !clipped;
  const g = wave.getContext("2d"), w = wave.width, h = wave.height;
  if (state === "rec") { bars.push(level); if (bars.length > w / 3) bars.shift(); }
  g.clearRect(0, 0, w, h);
  g.fillStyle = state === "rec" ? "#ff9f43" : "#5b636d";
  bars.forEach((v, i) => { const bh = Math.max(2, v * h); g.fillRect(i * 3, (h - bh) / 2, 2, bh); });
  requestAnimationFrame(draw);
}

function setUi() {
  recBtn.textContent = state === "idle" ? "Start recording" : state === "count" ? "Cancel" : "Stop and save";
  recBtn.classList.toggle("live", state === "rec" || state === "paused");
  pauseBtn.hidden = !(state === "rec" || state === "paused");
  cancelBtn.hidden = pauseBtn.hidden;
  pauseBtn.textContent = state === "paused" ? "Resume" : "Pause";
  $("rec-box").dataset.state = state;
  micSel.disabled = state !== "idle";
  countEl.hidden = state !== "count";
}

async function start() {
  setStatus("");
  try {
    await openMic();
  } catch (err) {
    closeMic();
    setStatus(err && err.name === "NotAllowedError" ? "The browser was not allowed to use the microphone. Allow it in the address bar and try again." : "No microphone could be opened: " + (err.message || err), true);
    return;
  }
  chunks = []; frames = 0; peak = 0; clipped = false; bars.length = 0;
  if (getOpts().countin) {
    state = "count"; setUi();
    let n = 3;
    const show = () => { countEl.innerHTML = `<b class="tick">${n}</b>`; };
    show();
    countTimer = setInterval(() => {
      n -= 1;
      if (n > 0) { show(); return; }
      clearInterval(countTimer); countTimer = null;
      state = "rec"; setUi();
    }, 1000);
  } else {
    state = "rec";
  }
  setUi();
}

function stop() {
  if (countTimer) { clearInterval(countTimer); countTimer = null; }
  const had = state === "rec" || state === "paused";
  if (had) endedAt = new Date();
  state = "idle";
  setUi();   // the mic stays open (live meter) so the next take starts right away
  if (had && frames > rate * 0.2) addTake();
  else if (had) setStatus("That take was too short to keep.");
}

// Throws the take away. It can still be brought back until the next recording starts, in case of a wrong click.
function cancel() {
  if (state === "idle") return;
  const had = (state === "rec" || state === "paused") && frames > rate * 0.2;
  if (countTimer) { clearInterval(countTimer); countTimer = null; }
  if (had) endedAt = new Date();
  state = "idle";
  bars.length = 0;
  setUi();
  setStatus("Canceled.");
  if (!had) return;
  setStatus("Take thrown away. ");
  const back = document.createElement("button");
  back.type = "button"; back.className = "btn-line btn-small"; back.textContent = "Bring it back";
  back.onclick = () => { setStatus(""); addTake(); };
  $("status").append(back);
}

// ---- takes ----
function wavBlob() {
  const bytes = 3, n = frames;  // 24-bit, for voiceover headroom
  const buf = new ArrayBuffer(44 + n * chans * bytes), v = new DataView(buf);
  const str = (o, s) => { for (let i = 0; i < s.length; i++) v.setUint8(o + i, s.charCodeAt(i)); };
  str(0, "RIFF"); v.setUint32(4, 36 + n * chans * bytes, true); str(8, "WAVE"); str(12, "fmt ");
  v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, chans, true); v.setUint32(24, rate, true);
  v.setUint32(28, rate * chans * bytes, true); v.setUint16(32, chans * bytes, true); v.setUint16(34, 24, true);
  str(36, "data"); v.setUint32(40, n * chans * bytes, true);
  let o = 44;
  for (const blk of chunks) {
    const len = blk[0].length;
    for (let i = 0; i < len; i++) {
      for (let c = 0; c < chans; c++) {
        const s = Math.max(-1, Math.min(1, (blk[c] || blk[0])[i]));
        const x = Math.round(s < 0 ? s * 8388608 : s * 8388607);
        v.setUint8(o, x & 255); v.setUint8(o + 1, (x >> 8) & 255); v.setUint8(o + 2, (x >> 16) & 255); o += 3;
      }
    }
  }
  return new Blob([buf], { type: "audio/wav" });
}

let mp3Ready = null;
const needMp3 = () => mp3Ready || (mp3Ready = canEncodeAudio("mp3").then(async (ok) => { if (!ok) (await import("@mediabunny/mp3-encoder")).registerMp3Encoder(); }));

async function encode(wav, fmt) {
  if (fmt === "wav") return wav;
  if (fmt === "mp3") await needMp3();
  const out = new Output({ format: fmt === "mp3" ? new Mp3OutputFormat() : new Mp4OutputFormat({ fastStart: "in-memory" }), target: new BufferTarget() });
  const conv = await Conversion.init({ input: new Input({ source: new BlobSource(wav), formats: ALL_FORMATS }), output: out, audio: { bitrate: fmt === "mp3" ? 320000 : 256000 } });
  if (!conv.isValid) throw new Error("This browser can't save that format. Pick WAV.");
  await conv.execute();
  return new Blob([out.target.buffer], { type: fmt === "mp3" ? "audio/mpeg" : "audio/mp4" });
}

// The list: sorting, and which takes are not downloaded yet (they only exist in this page).
const SORTS = { new: (a, b) => b.no - a.no, old: (a, b) => a.no - b.no, big: (a, b) => b.size - a.size || b.no - a.no, small: (a, b) => a.size - b.size || b.no - a.no };
const unsaved = () => takes.filter((t) => !t.saved).length;
function place(t) {  // moves only this take, so another one that is playing keeps playing
  const next = [...takesEl.children].map((li) => takes.find((x) => x.li === li)).find((x) => x && x !== t && SORTS[$("take-sort").value](t, x) < 0);
  const before = next ? next.li : null;
  if (t.li.parentNode !== takesEl || t.li.nextSibling !== before) takesEl.insertBefore(t.li, before);
}
function updateTakes() {
  $("takebar").hidden = !takes.length;
  $("take-sortbox").hidden = takes.length < 2;
  const n = unsaved(), sum = $("take-sum");
  sum.textContent = `${takes.length} take${takes.length === 1 ? "" : "s"}, ` + (n ? `${n} not downloaded yet: gone when you close or reload this page` : "all downloaded");
  sum.className = n ? "warn" : "";
  for (const t of takes) t.li.classList.toggle("saved", t.saved);
}
$("take-sort").onchange = () => { takesEl.append(...[...takes].sort(SORTS[$("take-sort").value]).map((t) => t.li)); };

async function addTake() {
  takeNo += 1;
  const secs = frames / rate, fmt = getOpts().format || "wav", wasClipped = clipped, pk = peak;
  const d = endedAt, z = (n) => String(n).padStart(2, "0");
  const stamp = `${d.getFullYear()}-${z(d.getMonth() + 1)}-${z(d.getDate())}_${z(d.getHours())}-${z(d.getMinutes())}`;
  const name = `Voiceover ${stamp} take ${takeNo}.${fmt}`;
  const li = document.createElement("li");
  li.innerHTML = `<div class="thumb">${String(takeNo).padStart(2, "0")}</div><div><div class="name"></div><div class="info"></div><audio controls preload="metadata"></audio></div><div class="acts"><a class="btn btn-small" download>Download</a><button type="button" class="x" title="Delete this take">X</button></div>`;
  li.querySelector(".name").textContent = name;
  const info = li.querySelector(".info");
  info.textContent = `${fmtTime(secs)} · preparing...`;
  const take = { li, no: takeNo, size: 0, saved: false };
  takes.push(take);
  place(take); updateTakes();
  const at = `finished ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" })}`;
  li.querySelector("a").addEventListener("click", () => { take.saved = true; updateTakes(); });
  li.querySelector(".x").onclick = () => { const a = li.querySelector("a"); if (a.href) URL.revokeObjectURL(a.href); takes.splice(takes.indexOf(take), 1); li.remove(); updateTakes(); };
  try {
    const wav = wavBlob();
    chunks = [];
    const blob = await encode(wav, fmt);
    const href = URL.createObjectURL(blob);
    li.querySelector("audio").src = href;
    const a = li.querySelector("a");
    a.href = href; a.download = name;
    take.size = blob.size; if (takes.includes(take)) place(take);
    const loud = 20 * Math.log10(pk || 1e-9);
    info.innerHTML = `${at} · ${fmtTime(secs)} · ${fmtSize(blob.size)} · loudest ${loud.toFixed(1)} dB` +
      (wasClipped ? ' · <span class="err">too loud in places (clipped): move back a bit or turn the mic down</span>'
        : loud < -18 ? ' · <span class="bigger">quiet: move closer or turn the mic up</span>' : ' · <span class="smaller">good level</span>');
  } catch (err) {
    info.innerHTML = `<span class="err">${String(err.message || err).replace(/</g, "&lt;")}</span>`;
  }
}

recBtn.onclick = () => (state === "idle" ? start() : stop());
pauseBtn.onclick = () => { state = state === "rec" ? "paused" : "rec"; setUi(); };
cancelBtn.onclick = cancel;
document.addEventListener("keydown", (e) => {
  if (e.code === "Escape" && state !== "idle") { e.preventDefault(); cancel(); return; }
  if (e.code !== "Space" || e.repeat || /^(INPUT|SELECT|TEXTAREA|BUTTON|AUDIO|A)$/.test(e.target.tagName)) return;
  e.preventDefault();
  state === "idle" ? start() : stop();
});
micSel.addEventListener("change", () => { if (ctx && state === "idle") openMic().catch(() => {}); });
document.querySelector('input[name="clean"]').addEventListener("change", () => { if (ctx && state === "idle") openMic().catch(() => {}); });
window.addEventListener("pagehide", closeMic);
window.addEventListener("beforeunload", (e) => { if (state === "rec" || state === "paused" || unsaved()) { e.preventDefault(); e.returnValue = true; } });

if (!navigator.mediaDevices || !window.AudioWorkletNode) {
  recBtn.disabled = true;
  setStatus("This browser can't record audio. Use a current Chrome, Edge, Firefox or Safari.", true);
} else {
  listMics();
  showInfo();
  navigator.mediaDevices.addEventListener && navigator.mediaDevices.addEventListener("devicechange", listMics);
}
setUi();
