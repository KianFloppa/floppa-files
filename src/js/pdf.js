// PDF tools: merge, split, compress, images to PDF, PDF to images. pdf-lib writes PDFs, PDF.js draws pages.
import { PDFDocument } from "pdf-lib";
import * as pdfjs from "pdfjs-dist";
import { setup, toolId, baseName, setStatus } from "./common.js";

pdfjs.GlobalWorkerOptions.workerSrc = "/assets/pdf.worker.min.mjs";
const P = "/assets/pdfjs/";
const isPdf = (f) => f.type === "application/pdf" || /\.pdf$/i.test(f.name);
const isImg = (f) => f.type.startsWith("image/");

async function openPdfjs(file) {
  return pdfjs.getDocument({
    data: new Uint8Array(await file.arrayBuffer()),
    standardFontDataUrl: P + "standard_fonts/", cMapUrl: P + "cmaps/", cMapPacked: true, wasmUrl: P + "wasm/",
    isEvalSupported: false, enableScripting: false,
  }).promise;
}
async function closePdf(pdf) {
  try { if (pdf.destroy) await pdf.destroy(); else if (pdf.loadingTask) await pdf.loadingTask.destroy(); } catch (e) { /* only frees memory */ }
}
async function openLib(bytes) {
  try { return await PDFDocument.load(bytes, { ignoreEncryption: true }); }
  catch (e) { throw new Error("!This PDF is damaged or password protected"); }
}

async function renderPage(page, scale) {
  const vp = page.getViewport({ scale });
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(vp.width));
  canvas.height = Math.max(1, Math.round(vp.height));
  const ctx = canvas.getContext("2d");
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  await page.render({ canvasContext: ctx, canvas, viewport: vp }).promise;
  return canvas;
}
const toBlob = (canvas, type, q) => new Promise((r) => canvas.toBlob(r, type, q));

// any image -> JPEG bytes, turned the right way up (phone photos keep their orientation)
async function imageToJpeg(file, q = 0.92) {
  const bmp = await createImageBitmap(file);
  const c = document.createElement("canvas");
  c.width = bmp.width; c.height = bmp.height;
  const ctx = c.getContext("2d");
  ctx.fillStyle = "#fff"; ctx.fillRect(0, 0, c.width, c.height);
  ctx.drawImage(bmp, 0, 0);
  bmp.close();
  return { bytes: new Uint8Array(await (await toBlob(c, "image/jpeg", q)).arrayBuffer()), w: c.width, h: c.height };
}

const SIZES = { a4: [595.28, 841.89], letter: [612, 792] };
function addImagePage(doc, img, w, h, size = "fit", margin = 0) {
  if (size === "fit") {
    const pw = w * 0.75 + margin * 2, ph = h * 0.75 + margin * 2;   // 96 dpi pixels -> points
    doc.addPage([pw, ph]).drawImage(img, { x: margin, y: margin, width: w * 0.75, height: h * 0.75 });
    return;
  }
  let [pw, ph] = SIZES[size];
  if (w > h) [pw, ph] = [ph, pw];   // landscape images get a landscape page
  const s = Math.min((pw - margin * 2) / w, (ph - margin * 2) / h);
  const dw = w * s, dh = h * s;
  doc.addPage([pw, ph]).drawImage(img, { x: (pw - dw) / 2, y: (ph - dh) / 2, width: dw, height: dh });
}

async function saveDoc(doc) {
  doc.setProducer("Floppa Converter (floppaconverter.pages.dev)");
  doc.setCreator("Floppa Converter");
  return new Blob([await doc.save({ useObjectStreams: true })], { type: "application/pdf" });
}

// "1-3, 6, 9-" -> [0,1,2,5,8,...] (0-based), within 1..n
function parseRange(text, n) {
  const out = [];
  for (const part of text.split(/[,;\s]+/).filter(Boolean)) {
    const m = /^(\d*)\s*-\s*(\d*)$/.exec(part);
    let a, b;
    if (m) { a = m[1] ? +m[1] : 1; b = m[2] ? +m[2] : n; }
    else if (/^\d+$/.test(part)) a = b = +part;
    else throw new Error(`!Could not read "${part}". Write pages like 1-3, 6.`);
    for (let i = Math.max(1, a); i <= Math.min(n, b); i++) if (!out.includes(i - 1)) out.push(i - 1);
  }
  return out;
}

// ---------------- page thumbnails (split, to images) ----------------
let thumbs = { file: null, count: 0 };
async function showPages(file) {
  const box = document.getElementById("pages");
  box.textContent = "";
  box.hidden = !file;
  thumbs = { file, count: 0 };
  if (!file) return;
  try {
    const pdf = await openPdfjs(file);
    if (thumbs.file !== file) return;
    thumbs.count = pdf.numPages;
    const preChecked = toolId === "pdf-to-img";
    for (let i = 1; i <= pdf.numPages; i++) {
      const label = document.createElement("label");
      const cb = document.createElement("input");
      cb.type = "checkbox"; cb.value = String(i - 1); cb.checked = preChecked; cb.setAttribute("aria-label", "Page " + i);
      const span = document.createElement("span");
      span.textContent = "Page " + i;
      label.appendChild(cb);
      box.appendChild(label);
      if (i <= 300) {
        const page = await pdf.getPage(i);
        const c = await renderPage(page, 150 / page.getViewport({ scale: 1 }).width);
        if (thumbs.file !== file) return;
        label.appendChild(c);
      }
      label.appendChild(span);
    }
    setStatus(`${pdf.numPages} page${pdf.numPages === 1 ? "" : "s"}. ` + (preChecked ? "All pages are picked." : "Click the pages you want."));
  } catch (e) {
    console.error(e);
    setStatus("This PDF could not be opened. It may be damaged or password protected.", true);
  }
}
function pickedPages(o) {
  if (o.range) return parseRange(o.range, thumbs.count);
  return [...document.querySelectorAll("#pages input:checked")].map((c) => +c.value);
}

// ---------------- tools ----------------
const TOOLS = {
  "pdf-merge": {
    min: 1,
    async processAll(files, o, progress) {
      const out = await PDFDocument.create();
      let n = 0;
      for (const f of files) {
        progress(n / files.length, `Adding ${f.name}...`);
        if (isPdf(f)) {
          const src = await openLib(await f.arrayBuffer());
          for (const p of await out.copyPages(src, src.getPageIndices())) out.addPage(p);
        } else if (isImg(f)) {
          const j = await imageToJpeg(f);
          addImagePage(out, await out.embedJpg(j.bytes), j.w, j.h, "fit", 0);
        }
        n++;
      }
      progress(1, "Saving...");
      return [{ blob: await saveDoc(out), name: files.length === 1 ? `${baseName(files[0].name)}-merged.pdf` : "merged.pdf" }];
    },
  },
  "pdf-split": {
    single: true,
    async processAll(files, o, progress) {
      const f = files[0];
      const src = await openLib(await f.arrayBuffer());
      const n = src.getPageCount();
      thumbs.count = thumbs.count || n;
      let pages = pickedPages(o);
      if (o.mode === "each" && !pages.length) pages = src.getPageIndices();
      if (!pages.length) throw new Error("!Pick at least one page first (click it, or type pages like 1-3).");
      if (o.mode === "each") {
        const res = [];
        for (const i of pages) {
          const d = await PDFDocument.create();
          const [p] = await d.copyPages(src, [i]);
          d.addPage(p);
          res.push({ blob: await saveDoc(d), name: `${baseName(f.name)}-page-${i + 1}.pdf` });
          progress(res.length / pages.length, `Page ${res.length} of ${pages.length}...`);
        }
        return res;
      }
      const d = await PDFDocument.create();
      for (const p of await d.copyPages(src, pages)) d.addPage(p);
      return [{ blob: await saveDoc(d), name: `${baseName(f.name)}-pages.pdf` }];
    },
  },
  "pdf-compress": {
    async process(file, o, progress) {
      const lvl = { light: [150, 0.8], medium: [120, 0.7], strong: [96, 0.6] }[o.level] || [120, 0.7];
      const pdf = await openPdfjs(file);
      const out = await PDFDocument.create();
      for (let i = 1; i <= pdf.numPages; i++) {
        const page = await pdf.getPage(i);
        const vp1 = page.getViewport({ scale: 1 });
        const c = await renderPage(page, lvl[0] / 72);
        const jpg = new Uint8Array(await (await toBlob(c, "image/jpeg", lvl[1])).arrayBuffer());
        c.width = c.height = 0;
        const img = await out.embedJpg(jpg);
        out.addPage([vp1.width, vp1.height]).drawImage(img, { x: 0, y: 0, width: vp1.width, height: vp1.height });
        progress(i / pdf.numPages);
        page.cleanup();
      }
      await closePdf(pdf);
      return { blob: await saveDoc(out), name: `${baseName(file.name)}-small.pdf` };
    },
  },
  "pdf-images": {
    min: 1,
    async processAll(files, o, progress) {
      const out = await PDFDocument.create();
      let n = 0;
      for (const f of files) {
        progress(n / files.length, `Adding ${f.name}...`);
        const j = await imageToJpeg(f);
        addImagePage(out, await out.embedJpg(j.bytes), j.w, j.h, o.size, Number(o.margin) || 0);
        n++;
      }
      return [{ blob: await saveDoc(out), name: files.length === 1 ? `${baseName(files[0].name)}.pdf` : "images.pdf" }];
    },
  },
  "pdf-to-img": {
    single: true,
    async processAll(files, o, progress) {
      const f = files[0];
      const pdf = await openPdfjs(f);
      thumbs.count = pdf.numPages;
      const pages = pickedPages(o);
      if (!pages.length) throw new Error("!Pick at least one page first.");
      const fmt = o.format === "png" ? "png" : "jpg";
      const res = [];
      for (const i of pages) {
        const page = await pdf.getPage(i + 1);
        const c = await renderPage(page, (Number(o.dpi) || 150) / 72);
        res.push({ blob: await toBlob(c, fmt === "png" ? "image/png" : "image/jpeg", 0.9), name: `${baseName(f.name)}-page-${i + 1}.${fmt}` });
        c.width = c.height = 0;
        progress(res.length / pages.length, `Page ${res.length} of ${pages.length}...`);
      }
      await closePdf(pdf);
      return res;
    },
  },
};

const t = TOOLS[toolId];
setup({
  ...t,
  zipName: toolId === "pdf-to-img" ? "pdf-pages" : toolId === "pdf-split" ? "split-pdf" : "pdfs",
  accept: toolId === "pdf-images" ? isImg : toolId === "pdf-merge" ? (f) => isPdf(f) || isImg(f) : isPdf,
  onFiles: (files) => { if (toolId === "pdf-split" || toolId === "pdf-to-img") showPages(files[0]); },
});
