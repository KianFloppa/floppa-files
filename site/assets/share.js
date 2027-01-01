// Share button: opens the share menu on phones and tablets, copies the link everywhere else. Nothing is loaded from other sites.
for (const b of document.querySelectorAll("[data-share]")) {
  const label = b.textContent;
  b.hidden = false;
  b.addEventListener("click", async () => {
    const url = (document.querySelector('link[rel="canonical"]') || location).href;
    const say = (t) => { b.textContent = t; setTimeout(() => { b.textContent = label; }, 2000); };
    if (navigator.share && matchMedia("(pointer: coarse)").matches) {
      try { await navigator.share({ title: document.title, url }); return; } catch (err) { if (err && err.name === "AbortError") return; }
    }
    try { await navigator.clipboard.writeText(url); say("Link copied"); } catch { prompt("Copy this link:", url); }
  });
}
