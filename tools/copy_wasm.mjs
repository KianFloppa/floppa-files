// Copies the WebAssembly codecs from node_modules into site/assets/wasm/ (the image worker loads them from there).
import { copyFileSync, mkdirSync, cpSync } from "node:fs";
const out = "site/assets/wasm/";
mkdirSync(out, { recursive: true });
const files = [
  "@jsquash/jpeg/codec/enc/mozjpeg_enc.wasm",
  "@jsquash/webp/codec/enc/webp_enc.wasm",
  "@jsquash/webp/codec/enc/webp_enc_simd.wasm",
  "@jsquash/avif/codec/enc/avif_enc.wasm",
  "@jsquash/avif/codec/enc/avif_enc_mt.wasm",
  "@jsquash/oxipng/codec/pkg/squoosh_oxipng_bg.wasm",
  "@jsquash/resize/lib/resize/pkg/squoosh_resize_bg.wasm",
];
for (const f of files) copyFileSync("node_modules/" + f, out + f.split("/").pop());
copyFileSync("node_modules/pdfjs-dist/build/pdf.worker.min.mjs", "site/assets/pdf.worker.min.mjs");
// PDF.js data: built-in PDF fonts, character maps and its image decoders
for (const d of ["standard_fonts", "cmaps", "wasm"]) cpSync("node_modules/pdfjs-dist/" + d, "site/assets/pdfjs/" + d, { recursive: true });
console.log(`copied ${files.length} wasm files + pdf.js worker`);
