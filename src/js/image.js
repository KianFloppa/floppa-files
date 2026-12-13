// Image tools: compress, convert, resize. The heavy work happens in image-worker.js.
import { setup, toolId, baseName } from "./common.js";

const worker = new Worker("/assets/image-worker.js", { type: "module" });
let seq = 0;
const waiting = new Map();
worker.onmessage = ({ data }) => {
  const p = waiting.get(data.id);
  if (!p) return;
  waiting.delete(data.id);
  data.error ? p.reject(new Error(data.error)) : p.resolve(data);
};
worker.onerror = (e) => {
  console.error("image worker failed", e.message || e);
  for (const p of waiting.values()) p.reject(new Error("The image engine could not start in this browser"));
  waiting.clear();
};
function work(blob, fmt, opts) {
  return new Promise((resolve, reject) => {
    const id = ++seq;
    waiting.set(id, { resolve, reject });
    worker.postMessage({ id, blob, fmt, opts });
  });
}

const FROM_MIME = { "image/jpeg": "jpg", "image/png": "png", "image/webp": "webp", "image/avif": "avif" };
function targetFormat(file, chosen) {
  if (chosen && chosen !== "same") return chosen;
  return FROM_MIME[file.type] || "png";   // GIF, BMP, ICO and others become lossless PNG
}

const isImage = (f) => f.type.startsWith("image/") || /\.(heic|heif|avif|webp|jxl)$/i.test(f.name);

async function process(file, o, progress) {
  progress(0.15);
  const fmt = targetFormat(file, o.format);
  const opts = { quality: o.quality || 80, bg: o.bg };
  if (toolId === "img-resize") opts.resize = { mode: o.mode, percent: o.percent, width: o.width, height: o.height, fit: o.fit };
  const r = await work(file, fmt, opts);
  progress(1);
  const blob = new Blob([r.buf], { type: r.mime });
  const tag = toolId === "img-resize" ? `-${r.w}x${r.h}` : toolId === "img-compress" ? "-small" : "";
  return { blob, name: `${baseName(file.name)}${tag}.${fmt}` };
}

setup({
  process,
  accept: isImage,
  zipName: { "img-compress": "compressed-images", "img-convert": "converted-images", "img-resize": "resized-images" }[toolId],
  visible: (o) => toolId === "img-resize"
    ? { percent: o.mode === "percent", width: o.mode === "px", height: o.mode === "px", quality: o.format !== "png" }
    : toolId === "img-convert" ? { quality: o.format !== "png", bg: o.format === "jpg" }
    : {},
});
