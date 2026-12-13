// Video and audio tools. Mediabunny reads and writes the files; the browser's WebCodecs encoders (graphics chip)
// do the encoding. MP3 comes from a LAME WebAssembly encoder when the browser has none, GIFs from gifenc.
import {
  Input, Output, Conversion, BlobSource, BufferTarget, ALL_FORMATS, CanvasSink,
  Mp4OutputFormat, WebMOutputFormat, MovOutputFormat, MkvOutputFormat, Mp3OutputFormat, WavOutputFormat, OggOutputFormat,
  QUALITY_LOW, QUALITY_MEDIUM, QUALITY_HIGH, QUALITY_VERY_HIGH, canEncodeAudio, canEncodeVideo,
} from "mediabunny";
import { GIFEncoder, quantize, applyPalette } from "gifenc";
import { setup, toolId, baseName, trimBox, trimRange, setStatus } from "./common.js";

const isVideo = (f) => f.type.startsWith("video/") || /\.(mp4|mov|mkv|webm|m4v|avi|3gp)$/i.test(f.name);
const isAudio = (f) => f.type.startsWith("audio/") || /\.(mp3|wav|m4a|aac|ogg|oga|opus|flac|weba)$/i.test(f.name) || isVideo(f);

let mp3Ready = null;
function needMp3() {
  if (!mp3Ready) mp3Ready = canEncodeAudio("mp3").then(async (ok) => {
    if (!ok) (await import("@mediabunny/mp3-encoder")).registerMp3Encoder();   // LAME as WebAssembly, loaded only when needed
  });
  return mp3Ready;
}

const OUT = {
  mp4: () => new Mp4OutputFormat({ fastStart: "in-memory" }),
  m4a: () => new Mp4OutputFormat({ fastStart: "in-memory" }),
  mov: () => new MovOutputFormat({ fastStart: "in-memory" }),
  webm: () => new WebMOutputFormat(),
  mkv: () => new MkvOutputFormat(),
  mp3: () => new Mp3OutputFormat(),
  wav: () => new WavOutputFormat(),
  ogg: () => new OggOutputFormat(),
};
const MIME = { mp4: "video/mp4", m4a: "audio/mp4", mov: "video/quicktime", webm: "video/webm", mkv: "video/x-matroska", mp3: "audio/mpeg", wav: "audio/wav", ogg: "audio/ogg" };

function openInput(file) { return new Input({ source: new BlobSource(file), formats: ALL_FORMATS }); }

const REASONS = {
  no_encodable_target_codec: "your browser cannot encode a format this file type needs (try MP4, or Chrome or Edge)",
  undecodable_source_codec: "your browser cannot read the video or audio inside this file",
  unknown_source_codec: "the video or audio inside this file uses an unknown format",
  max_track_count_reached: "the output format allows fewer tracks",
};

async function convert(file, ext, conf, progress) {
  if (ext === "mp3") await needMp3();
  const input = conf.input || openInput(file);
  const output = new Output({ format: OUT[ext](), target: new BufferTarget() });
  let conv;
  try {
    conv = await Conversion.init({ input, output, showWarnings: false, ...conf.options });
  } catch (err) {
    if (/unsupported|unknown|format/i.test(String(err && err.message))) throw new Error("!This file type cannot be read");
    throw err;
  }
  const bad = conv.discardedTracks.filter((d) => d.reason !== "discarded_by_user");
  if (!conv.isValid || !conv.utilizedTracks.length) {
    const why = bad.length ? REASONS[bad[0].reason] || bad[0].reason : "there is nothing to convert in this file";
    throw new Error("!Not possible: " + why);
  }
  conv.onProgress = (p) => progress(Math.min(0.99, p));
  await conv.execute();
  progress(1);
  return new Blob([output.target.buffer], { type: MIME[ext] });
}

async function videoInfo(input) {
  const v = await input.getPrimaryVideoTrack();
  const duration = await input.computeDuration();
  return { v, duration, w: v ? v.displayWidth : 0, h: v ? v.displayHeight : 0 };
}

// scale so the short side is at most `res` (works for upright phone videos too); even numbers for the encoders
function scaleTo(w, h, res) {
  if (!res || Math.min(w, h) <= res) return {};
  return w >= h ? { height: res } : { width: res };
}

const QUAL = { low: QUALITY_LOW, medium: QUALITY_MEDIUM, high: QUALITY_HIGH };

async function pickVideoCodec(ext) {
  if (ext === "webm") return (await canEncodeVideo("vp9")) ? "vp9" : undefined;
  return (await canEncodeVideo("avc")) ? "avc" : undefined;   // H.264 plays everywhere; otherwise Mediabunny picks one
}

// AAC plays everywhere (also iPhones and old TVs); browsers without an AAC encoder fall back to Opus
async function aacOr() { return (await canEncodeAudio("aac")) ? "aac" : undefined; }

// ---------------- tools ----------------
const TOOLS = {
  async "vid-compress"(file, o, progress) {
    const input = openInput(file);
    const { v, duration, w, h } = await videoInfo(input);
    if (!v) throw new Error("!This file has no video");
    const video = { codec: await pickVideoCodec("mp4"), ...scaleTo(w, h, Number(o.res)) };
    const audio = o.mute ? { discard: true } : { codec: await aacOr(), bitrate: o.target > 0 ? 96000 : 128000 };
    if (o.target > 0) {
      const bits = o.target * 1e6 * 8 * 0.93;   // 7% room for the container
      let bps = bits / duration - (o.mute ? 0 : 96000);
      if (bps < 80000) throw new Error(`!This video is too long for ${o.target} MB. Pick a bigger size or trim it first.`);
      video.bitrate = Math.round(Math.min(bps, 40e6));
      // low bitrates look much better at a lower resolution
      const short = Math.min(video.width || w, video.height || h);
      if (!Number(o.res)) {
        if (bps < 500000 && short > 480) Object.assign(video, scaleTo(w, h, 480));
        else if (bps < 1500000 && short > 720) Object.assign(video, scaleTo(w, h, 720));
        else if (bps < 4000000 && short > 1080) Object.assign(video, scaleTo(w, h, 1080));
      }
    } else {
      video.bitrate = QUAL[o.level] || QUALITY_MEDIUM;
    }
    video.forceTranscode = true;
    const blob = await convert(file, "mp4", { input, options: { video, audio } }, progress);
    return { blob, name: `${baseName(file.name)}-small.mp4` };
  },

  async "vid-convert"(file, o, progress) {
    const ext = o.format;
    const blob = await convert(file, ext, { options: { video: { codec: undefined }, audio: {} } }, progress);
    return { blob, name: `${baseName(file.name)}.${ext}` };
  },

  async "vid-trim"(file, o, progress) {
    const input = openInput(file);
    const { duration } = await videoInfo(input);
    const trim = trimRange(o, duration);
    const ext = o.format;
    const blob = await convert(file, ext, { input, options: {
      trim, video: { codec: await pickVideoCodec(ext), bitrate: QUALITY_VERY_HIGH, forceTranscode: true }, audio: { codec: ext === "mp4" ? await aacOr() : "opus", bitrate: 192000 },
    } }, progress);
    return { blob, name: `${baseName(file.name)}-trimmed.${ext}` };
  },

  async "vid-gif"(file, o, progress) {
    const input = openInput(file);
    const { v, duration, w, h } = await videoInfo(input);
    if (!v) throw new Error("!This file has no video");
    const { start, end } = trimRange(o, duration);
    if (end - start > 30.01) throw new Error("!A GIF can be at most 30 seconds long. Set a shorter part.");
    const fps = Number(o.fps) || 15;
    const width = Math.min(Number(o.width) || 480, w);
    const height = Math.max(2, Math.round(h * width / w / 2) * 2);
    const sink = new CanvasSink(v, { width, height, fit: "fill", poolSize: 2 });
    const times = [];
    for (let t = start; t < end - 1e-6; t += 1 / fps) times.push(t);
    const gif = GIFEncoder();
    const delay = Math.round(1000 / fps);
    let i = 0;
    for await (const wc of sink.canvasesAtTimestamps(times)) {
      i++;
      if (!wc) continue;
      const ctx = wc.canvas.getContext("2d", { willReadFrequently: true });
      const { data } = ctx.getImageData(0, 0, width, height);
      const palette = quantize(data, 256, { format: "rgb444" });
      gif.writeFrame(applyPalette(data, palette, "rgb444"), width, height, { palette, delay });
      progress(i / times.length);
      if (i % 4 === 0) await new Promise((r) => setTimeout(r));
    }
    gif.finish();
    return { blob: new Blob([gif.bytes()], { type: "image/gif" }), name: `${baseName(file.name)}.gif` };
  },

  async "aud-convert"(file, o, progress) {
    return audioOut(file, o, progress, "");
  },

  async "aud-extract"(file, o, progress) {
    return audioOut(file, o, progress, "");
  },

  async "aud-trim"(file, o, progress) {
    const input = openInput(file);
    const duration = await input.computeDuration();
    return audioOut(file, { ...o, bitrate: 192 }, progress, "-trimmed", input, trimRange(o, duration));
  },
};

async function audioOut(file, o, progress, tag, input, trim) {
  const ext = o.format;
  const audio = ext === "wav" ? { codec: "pcm-s16" } : { bitrate: (Number(o.bitrate) || 192) * 1000, forceTranscode: true };
  if (ext === "mp3") audio.codec = "mp3";
  if (ext === "m4a") audio.codec = await aacOr();
  if (ext === "ogg") audio.codec = "opus";
  if (ext === "mp3" && audio.bitrate > 320000) audio.bitrate = 320000;
  const blob = await convert(file, ext, { input, options: { video: { discard: true }, audio, ...(trim ? { trim } : {}) } }, progress);
  return { blob, name: `${baseName(file.name)}${tag}.${ext}` };
}

// ---------------- page ----------------
const t = TOOLS[toolId];
const single = toolId === "vid-trim" || toolId === "vid-gif" || toolId === "aud-trim";
setup({
  process: t,
  single,
  maxSeconds: toolId === "vid-gif" ? 6 : 0,
  accept: toolId.startsWith("aud-") && toolId !== "aud-extract" ? isAudio : isVideo,
  zipName: toolId.startsWith("aud") ? "audio" : "videos",
  visible: (o) => toolId === "vid-compress" ? { level: o.target === "0" } : toolId === "aud-convert" || toolId === "aud-extract" ? { bitrate: o.format !== "wav" } : {},
  onFiles: (files) => {
    if (single) trimBox(files[0], toolId === "aud-trim" && !/^video\//.test(files[0] ? files[0].type : "") ? "audio" : "video");
  },
});

if (typeof VideoEncoder === "undefined" && toolId.startsWith("vid")) {
  setStatus("This browser cannot encode video. Please use a current Chrome, Edge, Firefox or Safari.", true);
}
