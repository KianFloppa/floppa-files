// Image work runs in this worker so the page never freezes. Decoding uses the browser itself (createImageBitmap),
// encoding uses WebAssembly codecs: MozJPEG, libwebp, libavif, OxiPNG (Rust) and the Lanczos3 resizer (Rust).
// The .wasm files are served from /assets/wasm/ (copied there by tools/copy_wasm.mjs).
import encJpeg, { init as initJpeg } from "@jsquash/jpeg/encode";
import encWebp, { init as initWebp } from "@jsquash/webp/encode";
import encAvif, { init as initAvif } from "@jsquash/avif/encode";
import optimisePng, { init as initOxi } from "@jsquash/oxipng/optimise";
import resize, { initResize } from "@jsquash/resize";
import { simd, threads } from "wasm-feature-detect";

const W = "/assets/wasm/";
const ready = {};
async function mod(file) { return WebAssembly.compile(await (await fetch(W + file)).arrayBuffer()); }
function load(kind) {
  if (ready[kind]) return ready[kind];
  switch (kind) {
    case "jpg": ready[kind] = mod("mozjpeg_enc.wasm").then((m) => initJpeg(m)); break;
    case "webp": ready[kind] = simd().then((s) => mod(s ? "webp_enc_simd.wasm" : "webp_enc.wasm")).then((m) => initWebp(m)); break;
    case "avif": ready[kind] = threads().then((t) => mod(t ? "avif_enc_mt.wasm" : "avif_enc.wasm")).then((m) => initAvif(m)); break;
    case "png": ready[kind] = initOxi(W + "squoosh_oxipng_bg.wasm"); break;
    case "resize": ready[kind] = initResize(W + "squoosh_resize_bg.wasm"); break;
  }
  return ready[kind];
}

const MIME = { jpg: "image/jpeg", png: "image/png", webp: "image/webp", avif: "image/avif" };

function canvasFor(w, h) {
  const c = new OffscreenCanvas(w, h);
  return [c, c.getContext("2d", { willReadFrequently: true })];
}

async function decode(blob, bg) {
  const bmp = await createImageBitmap(blob);
  const [c, ctx] = canvasFor(bmp.width, bmp.height);
  if (bg) { ctx.fillStyle = bg; ctx.fillRect(0, 0, bmp.width, bmp.height); }
  ctx.drawImage(bmp, 0, 0);
  bmp.close();
  return ctx.getImageData(0, 0, c.width, c.height);
}

function hasAlpha(img) {
  const d = img.data;
  for (let i = 3; i < d.length; i += 4) if (d[i] < 255) return true;
  return false;
}

function flatten(img, bg) {
  const m = /^#?([0-9a-f]{6})$/i.exec(bg || "") ? parseInt(bg.replace("#", ""), 16) : 0xffffff;
  const r = m >> 16, g = (m >> 8) & 255, b = m & 255, d = img.data;
  for (let i = 0; i < d.length; i += 4) {
    const a = d[i + 3] / 255;
    if (a < 1) { d[i] = d[i] * a + r * (1 - a); d[i + 1] = d[i + 1] * a + g * (1 - a); d[i + 2] = d[i + 2] * a + b * (1 - a); d[i + 3] = 255; }
  }
  return img;
}

async function encode(img, fmt, q) {
  await load(fmt);
  if (fmt === "jpg") return encJpeg(img, { quality: q, progressive: true, optimize_coding: true });
  if (fmt === "webp") return encWebp(img, { quality: q, method: 4 });
  if (fmt === "avif") return encAvif(img, { quality: q, speed: 7 });
  // png: the browser writes it, OxiPNG then shrinks it without losing anything
  const [c, ctx] = canvasFor(img.width, img.height);
  ctx.putImageData(img, 0, 0);
  const raw = await (await c.convertToBlob({ type: "image/png" })).arrayBuffer();
  return optimisePng(raw, { level: 2, interlace: false, optimiseAlpha: true });
}

function fitSize(w, h, o) {
  if (o.mode === "percent") {
    const s = (o.percent || 100) / 100;
    return [Math.max(1, Math.round(w * s)), Math.max(1, Math.round(h * s))];
  }
  let tw = o.width || 0, th = o.height || 0;
  if (!tw && !th) return [w, h];
  if (!tw) tw = Math.round(w * th / h);
  else if (!th) th = Math.round(h * tw / w);
  else if (o.fit) { const s = Math.min(tw / w, th / h); tw = Math.round(w * s); th = Math.round(h * s); }
  return [Math.max(1, tw), Math.max(1, th)];
}

self.onmessage = async ({ data }) => {
  const { id, blob, fmt, opts } = data;
  try {
    let img = await decode(blob);
    const srcW = img.width, srcH = img.height;
    if (opts.resize) {
      const [tw, th] = fitSize(img.width, img.height, opts.resize);
      if (tw !== img.width || th !== img.height) {
        await load("resize");
        img = await resize(img, { width: tw, height: th, method: "lanczos3", fitMethod: "stretch", premultiply: true, linearRGB: true });
      }
    }
    if (fmt === "jpg" && hasAlpha(img)) flatten(img, opts.bg);
    const buf = await encode(img, fmt, opts.quality);
    self.postMessage({ id, buf, mime: MIME[fmt], w: img.width, h: img.height, srcW, srcH }, [buf]);
  } catch (err) {
    self.postMessage({ id, error: String((err && err.message) || err) });
  }
};
