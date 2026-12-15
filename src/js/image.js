// Image tools: compress, convert, resize. The heavy work happens in image-worker.js.
// While you change settings, every file shows its size live: width x height (and the new size when resizing),
// plus the estimated file size, made by really encoding the first files in the background.
import { setup, toolId, baseName, fmtSize, getItems, getOpts, isBusy, refresh } from "./common.js";
import { fitSize } from "./image-size.js";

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

function workOpts(o) {
  const opts = { quality: o.quality || 80, bg: o.bg };
  if (toolId === "img-resize") opts.resize = { mode: o.mode, percent: o.percent, width: o.width, height: o.height, fit: o.fit };
  return opts;
}

async function process(file, o, progress) {
  progress(0.15);
  const fmt = targetFormat(file, o.format);
  const r = await work(file, fmt, workOpts(o));
  progress(1);
  const blob = new Blob([r.buf], { type: r.mime });
  const tag = toolId === "img-resize" ? `-${r.w}x${r.h}` : toolId === "img-compress" ? "-small" : "";
  return { blob, name: `${baseName(file.name)}${tag}.${fmt}` };
}

// ---------- live size preview ----------
const MAX_PREVIEW = 4;            // estimate the file size for the first few files only
const MAX_PREVIEW_PIXELS = 40e6;  // and skip giant results, they would take too long to encode on every change

async function readDims(item) {
  if (item.dims !== undefined) return item.dims;
  try {
    const bmp = await createImageBitmap(item.file);
    item.dims = [bmp.width, bmp.height];
    bmp.close();
  } catch (e) { item.dims = null; }
  return item.dims;
}

let previewRun = 0;
let timer = 0;
function schedulePreview(delay = 350) {
  clearTimeout(timer);
  timer = setTimeout(preview, delay);
}

async function preview() {
  const run = ++previewRun;
  const items = getItems();
  const o = getOpts();
  // 1) width x height right away (cheap)
  for (const item of items) {
    const d = await readDims(item);
    if (run !== previewRun) return;
    if (!d) { item.extraInfo = ""; item.estimate = ""; refresh(item); continue; }
    const [w, h] = d;
    const [tw, th] = toolId === "img-resize" ? fitSize(w, h, workOpts(o).resize) : [w, h];
    item.extraInfo = toolId === "img-resize" && (tw !== w || th !== h) ? `${w} x ${h}, becomes ${tw} x ${th}` : `${w} x ${h}`;
    item.estimate = items.indexOf(item) < MAX_PREVIEW && tw * th <= MAX_PREVIEW_PIXELS ? "estimating size..." : "";
    refresh(item);
  }
  // 2) estimated file size: really encode in the background, the newest settings win
  for (const item of items.slice(0, MAX_PREVIEW)) {
    if (!item.estimate || isBusy()) continue;
    const fmt = targetFormat(item.file, o.format);
    try {
      const r = await work(item.file, fmt, workOpts(o));
      if (run !== previewRun) return;
      const diff = 1 - r.buf.byteLength / item.file.size;
      item.estimate = `about ${fmtSize(r.buf.byteLength)} as ${fmt.toUpperCase()}` +
        (diff > 0.005 ? ` (-${Math.round(diff * 100)}%)` : diff < -0.005 ? ` (+${Math.round(-diff * 100)}%)` : "");
    } catch (e) {
      if (run !== previewRun) return;
      item.estimate = "";
    }
    refresh(item);
  }
}

// quality only matters when at least one file ends up as JPG, WebP or AVIF
function qualityUsed(o, items) {
  if (o.format && o.format !== "same") return o.format !== "png";
  if (!items || !items.length) return true;
  return items.some((it) => targetFormat(it.file, o.format) !== "png");
}

setup({
  process,
  accept: isImage,
  zipName: { "img-compress": "compressed-images", "img-convert": "converted-images", "img-resize": "resized-images" }[toolId],
  visible: (o, items) => toolId === "img-resize"
    ? { percent: o.mode === "percent", width: o.mode === "px", height: o.mode === "px", quality: qualityUsed(o, items) }
    : toolId === "img-convert" ? { quality: o.format !== "png", bg: o.format === "jpg" }
    : { quality: qualityUsed(o, items) },
  onFiles: () => schedulePreview(0),
  onOpts: () => {
    // new settings: old results no longer match, so the file goes back to showing the live estimate
    for (const it of getItems()) {
      if (!it.result) continue;
      for (const r of it.result) if (r.url) URL.revokeObjectURL(r.url);
      it.result = null; it.state = "new";
    }
    schedulePreview();
  },
});
