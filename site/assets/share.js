// Share button in the top bar: opens the share menu on phones and tablets, copies the link everywhere else. Nothing is loaded from other sites.
for (const b of document.querySelectorAll("[data-share]")) {
  const tip = b.querySelector(".share-tip");
  let timer = 0;
  b.hidden = false;
  b.addEventListener("click", async () => {
    const url = (document.querySelector('link[rel="canonical"]') || location).href;
    if (navigator.share && matchMedia("(pointer: coarse)").matches) {
      try { await navigator.share({ title: document.title, url }); return; } catch (err) { if (err && err.name === "AbortError") return; }
    }
    try { await navigator.clipboard.writeText(url); } catch { prompt("Copy this link:", url); return; }
    clearTimeout(timer);
    b.classList.add("done"); tip.textContent = "Link copied";
    timer = setTimeout(() => { b.classList.remove("done"); tip.textContent = ""; }, 1800);
  });
}
