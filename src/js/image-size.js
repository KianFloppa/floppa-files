// Output size for the resize tool, shared by the page (live preview) and the image worker (real work).
export function fitSize(w, h, o) {
  if (!o) return [w, h];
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
