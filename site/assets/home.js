// Home page: drop any file, see only the tools that fit, and open one with the file already in it.
// The tool page is put into this page (no reload), so the file never has to be copied or stored anywhere.
const $ = (id) => document.getElementById(id);
const box = $("bigdrop"), got = $("got"), ask = box.querySelector(".ask");
let files = [];

const AUDIO = /\.(flac|m4a|opus|mp3|wav|ogg|aac)$/i, VIDEO = /\.(mkv|mov|mp4|webm|avi|m4v)$/i, IMAGE = /\.(jpe?g|png|webp|avif|gif|bmp|ico|heic)$/i;
function kind(f) {
  const t = f.type || "";
  if (t === "application/pdf" || /\.pdf$/i.test(f.name)) return "pdf";
  for (const k of ["image", "video", "audio"]) if (t.startsWith(k + "/")) return k;
  return IMAGE.test(f.name) ? "image" : VIDEO.test(f.name) ? "video" : AUDIO.test(f.name) ? "audio" : "";
}
const size = (b) => (b < 1048576 ? Math.max(1, Math.round(b / 1024)) + " KB" : b < 1073741824 ? (b / 1048576).toFixed(1) + " MB" : (b / 1073741824).toFixed(2) + " GB");

function take(list) {
  files = [...list];
  if (!files.length) return;
  const key = [...new Set(files.map(kind))].sort().join("+");
  let n = 0;
  for (const a of $("fits").children) {
    const ok = a.dataset.takes.split(" ").includes(key) && !(files.length > 1 && "one" in a.dataset);
    a.hidden = !ok;
    if (ok) a.style.setProperty("--n", n++);
  }
  const first = files[0], ext = (first.name.split(".").pop() || "file").toUpperCase().slice(0, 4);
  $("got-ext").textContent = files.length > 1 ? files.length : ext;
  $("got-ext").className = "doc k-" + (kind(first) || "none");
  $("got-name").textContent = files.length > 1 ? `${files.length} files` : first.name;
  $("got-size").textContent = size(files.reduce((s, f) => s + f.size, 0));
  $("got-ask").textContent = n ? "What do you want to do?" : key.includes("+") ? "These don't fit together. Drop one kind of file at a time." : "This kind of file is not supported. Try an image, video, audio file or PDF.";
  ask.hidden = true; got.hidden = false;
}
function reset() { files = []; got.hidden = true; ask.hidden = false; }

async function open(href) {
  try {
    const res = await fetch(href);
    if (!res.ok) throw new Error(res.status);
    const doc = new DOMParser().parseFromString(await res.text(), "text/html");
    const src = doc.querySelector('script[type="module"]').getAttribute("src");
    document.querySelector("main").replaceWith(document.adoptNode(doc.querySelector("main")));
    document.querySelector(".top nav").replaceWith(document.adoptNode(doc.querySelector(".top nav")));
    document.title = doc.title;
    document.querySelector('link[rel="canonical"]').href = doc.querySelector('link[rel="canonical"]').href;
    history.pushState({}, "", href);
    addEventListener("popstate", () => location.reload());
    scrollTo(0, 0);
    window.ffFiles = files;   // picked up by setup() in common.js
    await import(src);
  } catch { location.href = href; }
}

$("anyfile").addEventListener("change", (e) => { take(e.target.files); e.target.value = ""; });
$("got-x").onclick = reset;
$("fits").addEventListener("click", (e) => {
  const a = e.target.closest("a");
  if (!a || e.ctrlKey || e.metaKey || e.shiftKey) return;
  e.preventDefault();
  open(a.getAttribute("href"));
});
const here = () => document.body.contains(box);
let depth = 0;
addEventListener("dragenter", () => { if (here()) { depth++; box.classList.add("over"); } });
addEventListener("dragleave", () => { if (here() && --depth <= 0) { depth = 0; box.classList.remove("over"); } });
addEventListener("dragover", (e) => e.preventDefault());
addEventListener("drop", (e) => { if (!here()) return; e.preventDefault(); depth = 0; box.classList.remove("over"); take(e.dataTransfer.files); });
addEventListener("paste", (e) => { if (here() && e.clipboardData && e.clipboardData.files.length) take(e.clipboardData.files); });

// the little example in the box: one file type turns into another
const PAIRS = [["PNG", "WEBP", "image"], ["MOV", "MP4", "video"], ["WAV", "MP3", "audio"], ["PDF", "JPG", "pdf"], ["MP4", "GIF", "video"], ["JPG", "PDF", "image"]];
if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
  let i = 0;
  const t = setInterval(() => {
    if (!here()) { clearInterval(t); return; }
    if (ask.hidden || document.hidden) return;
    const show = $("show");
    show.classList.add("swap");
    setTimeout(() => {
      i = (i + 1) % PAIRS.length;
      $("doc-a").textContent = PAIRS[i][0]; $("doc-b").textContent = PAIRS[i][1];
      show.dataset.k = PAIRS[i][2];
      show.classList.remove("swap");
    }, 260);
  }, 2400);
}
