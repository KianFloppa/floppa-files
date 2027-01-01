// Shared page logic for every Floppa Converter tool: drop zone, file list, settings, run button, downloads, ZIP.
// Each tool module calls setup({...}) with its own process function. Files never leave the browser.
import { zipSync } from "fflate";

const $ = (id) => document.getElementById(id);
export const main = document.querySelector("main.tool");
export const toolId = main ? main.dataset.tool : "";

export function fmtSize(b) {
  if (b < 1024) return b + " B";
  if (b < 1048576) return (b / 1024).toFixed(b < 10240 ? 1 : 0) + " KB";
  if (b < 1073741824) return (b / 1048576).toFixed(b < 10485760 ? 2 : 1) + " MB";
  return (b / 1073741824).toFixed(2) + " GB";
}
export function baseName(name) { const i = name.lastIndexOf("."); return i > 0 ? name.slice(0, i) : name; }
export function extOf(name) { const i = name.lastIndexOf("."); return i > 0 ? name.slice(i + 1).toLowerCase() : ""; }
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- settings ----
const form = $("opts");
export function getOpts() {
  const o = {};
  if (!form) return o;
  for (const el of form.elements) {
    if (!el.name) continue;
    if (el.type === "radio") { if (el.checked) o[el.name] = el.value; }
    else if (el.type === "checkbox") o[el.name] = el.checked;
    else if (el.type === "range" || el.type === "number") o[el.name] = el.value === "" ? null : Number(el.value);
    else o[el.name] = el.value.trim();
  }
  return o;
}
export function setOpt(name, value) {
  const el = form && form.elements[name];
  if (el) { el.value = value; el.dispatchEvent(new Event("input", { bubbles: true })); }
}
function showOpt(name, on) {
  const box = form.querySelector(`[data-opt="${name}"]`);
  if (!box) return;
  const target = box.parentElement.classList.contains("pair") ? box.parentElement : box;
  target.hidden = !on;
}

// ---- file list ----
const items = [];   // { file, li, result: [{blob, name}], state }
let tool = null;

function setStatus(text, err = false) {
  const s = $("status");
  s.textContent = text || "";
  s.classList.toggle("err", !!err);
}
export { setStatus };

function updateBar() {
  const done = items.filter((i) => i.result && i.result.length);
  $("allbar").hidden = items.length === 0;
  const outCount = done.reduce((n, i) => n + i.result.length, 0) + (tool.joined ? (tool.joined.length || 0) : 0);
  $("zip").hidden = outCount < 2;
  const inSize = items.reduce((n, i) => n + i.file.size, 0);
  let t = `${items.length} file${items.length === 1 ? "" : "s"}, ${fmtSize(inSize)}`;
  const outSize = done.reduce((n, i) => n + i.result.reduce((m, r) => m + r.blob.size, 0), 0);
  if (done.length && !tool.joined) {
    const pct = Math.round((1 - outSize / done.reduce((n, i) => n + i.file.size, 0)) * 100);
    t += ` · now ${fmtSize(outSize)}` + (pct > 0 ? ` (${pct}% smaller)` : "");
  }
  $("total").textContent = t;
  $("run").disabled = items.length === 0 || busy || (tool.min && items.length < tool.min);
}

function thumbFor(item) {
  const box = document.createElement("div");
  box.className = "thumb";
  const f = item.file;
  if (f.type.startsWith("image/")) {
    const img = new Image();
    img.alt = "";
    img.decoding = "async";
    img.src = item.url = URL.createObjectURL(f);
    img.onerror = () => { img.remove(); box.textContent = extOf(f.name).toUpperCase().slice(0, 4) || "IMG"; };
    box.appendChild(img);
  } else {
    box.textContent = (extOf(f.name) || (f.type.split("/")[1] || "FILE")).toUpperCase().slice(0, 4);
  }
  return box;
}

function render(item) {
  const li = item.li;
  li.textContent = "";
  li.appendChild(item.thumb);
  const mid = document.createElement("div");
  mid.style.minWidth = "0";
  const nm = document.createElement("div");
  nm.className = "name";
  nm.textContent = item.file.name;
  nm.title = item.file.name;
  const info = document.createElement("div");
  info.className = "info";
  info.textContent = fmtSize(item.file.size);
  if (item.extraInfo) info.textContent += " · " + item.extraInfo;
  if (item.estimate && !(item.result && item.result.length) && item.state !== "work") info.textContent += " · " + item.estimate;
  if (item.result && item.result.length) {
    const out = item.result.reduce((n, r) => n + r.blob.size, 0);
    if (item.result.length === 1) {
      info.append(", now ");
      const b = document.createElement("span");
      const diff = 1 - out / item.file.size;
      b.className = diff > 0.005 ? "smaller" : diff < -0.005 ? "bigger" : "";
      b.textContent = fmtSize(out) + (diff > 0.005 ? ` (-${Math.round(diff * 100)}%)` : diff < -0.005 ? " (bigger, keep the original)" : "");
      info.appendChild(b);
    } else {
      info.append(`, now ${item.result.length} files, ${fmtSize(out)}`);
    }
  } else if (item.error) {
    const b = document.createElement("span");
    b.className = "err";
    b.textContent = " · " + item.error;
    info.appendChild(b);
  } else if (item.state === "work") {
    info.append(" · working" + (item.pct ? ` ${Math.round(item.pct * 100)}%` : ""));
  }
  mid.appendChild(nm);
  mid.appendChild(info);
  li.appendChild(mid);
  const acts = document.createElement("div");
  acts.className = "acts";
  if (item.result && item.result.length === 1) {
    const a = document.createElement("a");
    a.className = "btn btn-small";
    a.style.fontSize = "14px";
    a.style.padding = "9px 14px";
    a.href = item.result[0].url || (item.result[0].url = URL.createObjectURL(item.result[0].blob));
    a.download = item.result[0].name;
    a.textContent = "Download";
    acts.appendChild(a);
  } else if (item.result && item.result.length > 1) {
    const a = document.createElement("button");
    a.type = "button";
    a.className = "btn btn-small";
    a.style.fontSize = "14px";
    a.style.padding = "9px 14px";
    a.textContent = "Download ZIP";
    a.onclick = () => downloadZip(item.result, baseName(item.file.name) + ".zip");
    acts.appendChild(a);
  }
  if (main.dataset.order) {
    for (const [d, lbl] of [[-1, "Move up"], [1, "Move down"]]) {
      // words, not arrow symbols: symbols do not look the same on every device
      const b = document.createElement("button");
      b.type = "button"; b.className = "x"; b.textContent = d < 0 ? "Up" : "Down"; b.setAttribute("aria-label", lbl); b.title = lbl;
      b.style.width = "auto"; b.style.padding = "0 8px"; b.style.fontSize = "13px";
      b.onclick = () => move(item, d);
      acts.appendChild(b);
    }
  }
  const x = document.createElement("button");
  x.type = "button"; x.className = "x"; x.textContent = "X"; x.setAttribute("aria-label", "Remove " + item.file.name); x.title = "Remove";
  x.onclick = () => remove(item);
  acts.appendChild(x);
  li.appendChild(acts);
  if (item.state === "work") {
    const p = document.createElement("div");
    p.className = "prog";
    const i = document.createElement("i");
    i.style.width = Math.round((item.pct || 0) * 100) + "%";
    p.appendChild(i);
    li.appendChild(p);
  }
}

function move(item, d) {
  const i = items.indexOf(item), j = i + d;
  if (j < 0 || j >= items.length) return;
  items.splice(i, 1);
  items.splice(j, 0, item);
  const ul = $("files");
  ul.textContent = "";
  for (const it of items) ul.appendChild(it.li);
  clearJoined();
}

function remove(item) {
  const i = items.indexOf(item);
  if (i < 0) return;
  items.splice(i, 1);
  item.li.remove();
  if (item.url) URL.revokeObjectURL(item.url);
  for (const r of item.result || []) if (r.url) URL.revokeObjectURL(r.url);
  clearJoined();
  if (tool.onFiles) tool.onFiles(items.map((x) => x.file), items);
  applyVisible();
  updateBar();
}

function clearJoined() {
  if (tool.joined) { $("joined") && $("joined").remove(); tool.joined = null; }
  updateBar();
}

function addFiles(list) {
  let files = [...list];
  if (!files.length) return;
  if (tool.single) { for (const it of [...items]) remove(it); files = files.slice(0, 1); }
  for (const f of files) {
    if (tool.accept && !tool.accept(f)) { setStatus(`${f.name} is not a supported file for this tool.`, true); continue; }
    const li = document.createElement("li");
    const item = { file: f, li, result: null, state: "new" };
    item.thumb = thumbFor(item);
    items.push(item);
    render(item);
    $("files").appendChild(li);
  }
  clearJoined();
  setStatus("");
  if (tool.onFiles) tool.onFiles(items.map((x) => x.file), items);
  applyVisible();
  updateBar();
}

export function refresh(item) { render(item); updateBar(); }
export const getItems = () => items;
export const isBusy = () => busy;

// ---- downloads ----
export async function downloadZip(results, name) {
  const files = {};
  const used = new Set();
  for (const r of results) {
    let n = r.name, k = 2;
    while (used.has(n)) n = `${baseName(r.name)} (${k++}).${extOf(r.name)}`;
    used.add(n);
    files[n] = [new Uint8Array(await r.blob.arrayBuffer()), { level: 0 }];
  }
  const blob = new Blob([zipSync(files)], { type: "application/zip" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 60000);
}

function showJoined(res) {
  // one result made from all files (merge, images to PDF, pdf split, ...)
  tool.joined = res;
  let box = $("joined");
  if (!box) {
    box = document.createElement("div");
    box.id = "joined";
    box.className = "panel";
    box.style.marginTop = "14px";
    $("allbar").after(box);
  }
  box.textContent = "";
  const h = document.createElement("h2");
  h.textContent = res.length === 1 ? "Done" : `Done: ${res.length} files`;
  box.appendChild(h);
  const p = document.createElement("p");
  p.className = "muted";
  p.style.marginBottom = "12px";
  const size = res.reduce((n, r) => n + r.blob.size, 0);
  p.textContent = res.length === 1 ? `${res[0].name}, ${fmtSize(size)}` : `${fmtSize(size)} in total`;
  box.appendChild(p);
  if (res.length === 1) {
    const a = document.createElement("a");
    a.className = "btn";
    a.href = res[0].url = URL.createObjectURL(res[0].blob);
    a.download = res[0].name;
    a.textContent = "Download";
    box.appendChild(a);
  } else {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "btn";
    b.textContent = "Download all (ZIP)";
    b.onclick = () => downloadZip(res, (tool.zipName || "floppa-files") + ".zip");
    box.appendChild(b);
    const ul = document.createElement("ul");
    ul.className = "files";
    for (const r of res.slice(0, 200)) {
      const li = document.createElement("li");
      li.style.gridTemplateColumns = "minmax(0,1fr) auto";
      const n = document.createElement("div");
      n.className = "name"; n.textContent = `${r.name} · ${fmtSize(r.blob.size)}`;
      const a = document.createElement("a");
      a.className = "btn-line btn-small"; a.textContent = "Download";
      a.href = r.url = URL.createObjectURL(r.blob); a.download = r.name;
      li.appendChild(n); li.appendChild(a);
      ul.appendChild(li);
    }
    box.appendChild(ul);
  }
  updateBar();
}

// ---- run ----
let busy = false;
async function run() {
  if (busy || !items.length) return;
  busy = true;
  updateBar();
  const opts = getOpts();
  const t0 = performance.now();
  try {
    if (tool.processAll) {
      clearJoined();
      setStatus("Working...");
      const res = await tool.processAll(items.map((i) => i.file), opts, (p, text) => setStatus(text || `Working... ${Math.round(p * 100)}%`), items);
      if (res && res.length) showJoined(res);
      setStatus(`Done in ${((performance.now() - t0) / 1000).toFixed(1)} s.`);
    } else {
      let ok = 0, n = 0;
      for (const item of items) {
        n++;
        for (const r of item.result || []) if (r.url) URL.revokeObjectURL(r.url);
        item.result = null; item.error = null; item.state = "work"; item.pct = 0;
        render(item);
        setStatus(items.length > 1 ? `Working on file ${n} of ${items.length}...` : "Working...");
        try {
          let last = 0;
          const out = await tool.process(item.file, opts, (p) => {
            item.pct = p;
            const now = performance.now();
            if (now - last > 150) { last = now; render(item); }
          }, item);
          item.result = Array.isArray(out) ? out : [out];
          item.state = "done";
          ok++;
        } catch (err) {
          console.error(err);
          item.state = "error";
          item.error = niceError(err);
        }
        render(item);
        updateBar();
      }
      const secs = ((performance.now() - t0) / 1000).toFixed(1);
      setStatus(ok === items.length ? `Done in ${secs} s.` : `${ok} of ${items.length} done. The others could not be read.`, ok !== items.length);
    }
  } catch (err) {
    console.error(err);
    setStatus(niceError(err), true);
  }
  busy = false;
  updateBar();
}

export function niceError(err) {
  const m = String((err && err.message) || err || "");
  if (/memory|allocation|RangeError/i.test(m)) return "Not enough memory for this file on this device.";
  if (m.startsWith("!")) return m.slice(1);
  return "Could not process this file" + (m ? ` (${m.slice(0, 120)})` : "") + ".";
}

// ---- setup ----
export function setup(t) {
  tool = t;
  const drop = $("drop"), input = $("file");
  input.addEventListener("change", () => { addFiles(input.files); input.value = ""; });
  for (const ev of ["dragenter", "dragover"]) drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.add("over"); });
  for (const ev of ["dragleave", "drop"]) drop.addEventListener(ev, () => drop.classList.remove("over"));
  drop.addEventListener("drop", (e) => { e.preventDefault(); addFiles(e.dataTransfer.files); });
  // dropping anywhere on the page works too, and never opens the file in the tab
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => { e.preventDefault(); if (!drop.contains(e.target)) addFiles(e.dataTransfer.files); });
  // paste images / files
  window.addEventListener("paste", (e) => { const f = [...(e.clipboardData && e.clipboardData.files || [])]; if (f.length) addFiles(f); });
  $("run").addEventListener("click", run);
  $("clear").addEventListener("click", () => { for (const it of [...items]) remove(it); setStatus(""); });
  $("zip").addEventListener("click", () => {
    const all = tool.joined ? tool.joined : items.flatMap((i) => i.result || []);
    downloadZip(all, (tool.zipName || "floppa-files") + ".zip");
  });
  form.addEventListener("submit", (e) => e.preventDefault());
  form.addEventListener("input", (e) => {
    const o = e.target.name && $("v-" + e.target.name);
    if (o) o.textContent = e.target.value + (o.dataset.suffix || "");
    applyVisible();
    if (tool.onOpts) tool.onOpts(getOpts(), e);
  });
  applyVisible();
  updateBar();
  // files dropped on the home page (src/js/home.js opens the tool with them)
  if (window.ffFiles) setTimeout(() => { const f = window.ffFiles; window.ffFiles = null; addFiles(f); }, 0);
}

function applyVisible() {
  if (!tool || !tool.visible) return;
  const vis = tool.visible(getOpts(), items);
  for (const [k, v] of Object.entries(vis)) showOpt(k, v);
}

// ---- trim box (video and audio tools): a player plus "start/end at playhead" buttons ----
export function trimBox(file, kind) {
  const box = $("trimbox");
  if (!box) return null;
  const old = box.querySelector("video,audio");
  if (old) { URL.revokeObjectURL(old.src); old.remove(); }
  if (!file) { box.hidden = true; return null; }
  const el = document.createElement(kind);
  el.controls = true;
  el.preload = "metadata";
  el.playsInline = true;
  el.src = URL.createObjectURL(file);
  box.appendChild(el);
  box.hidden = false;
  el.addEventListener("loadedmetadata", () => {
    if (isFinite(el.duration)) {
      const end = form.elements.end;
      if (end) { end.placeholder = el.duration.toFixed(1); if (tool.maxSeconds && el.duration > tool.maxSeconds) end.value = tool.maxSeconds; }
    }
  });
  for (const b of form.querySelectorAll("[data-mark]")) {
    b.onclick = () => setOpt(b.dataset.mark, el.currentTime.toFixed(2));
  }
  return el;
}

export function trimRange(opts, duration) {
  let start = Math.max(0, opts.start || 0);
  let end = opts.end == null || opts.end === 0 ? duration : Math.min(duration, opts.end);
  if (!(end > start)) throw new Error("!The end must be after the start.");
  return { start, end };
}
