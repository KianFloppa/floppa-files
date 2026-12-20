// Bundles the page scripts in src/js/ into site/assets/ (ES modules, shared code split into chunks).
import { build } from "esbuild";
import { rmSync } from "node:fs";
rmSync("site/assets/chunks", { recursive: true, force: true });
await build({
  entryPoints: { image: "src/js/image.js", "image-worker": "src/js/image-worker.js", media: "src/js/media.js", pdf: "src/js/pdf.js", record: "src/js/record.js", "rec-worklet": "src/js/rec-worklet.js" },
  outdir: "site/assets",
  chunkNames: "chunks/[name]-[hash]",
  bundle: true, splitting: true, format: "esm", minify: true, target: ["chrome110", "safari16.4", "firefox115"],
  legalComments: "linked", logLevel: "warning",
  external: ["fs", "path", "module", "worker_threads", "url", "crypto"],
});
console.log("bundled scripts");
