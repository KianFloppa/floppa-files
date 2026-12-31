# Floppa Converter

(Formerly Floppa Files. That is now the name of the file manager for Windows 11 and Linux in [`app/`](app/), https://floppafilemanager.pages.dev.)

Free file tools that run entirely in your browser: **your files are never uploaded**.
Live at **https://floppaconverter.pages.dev**. No ads, no account, no watermark, no limits.

| Category | Tools |
|---|---|
| Image | Compress, convert (JPG, PNG, WebP, AVIF), resize |
| Video | Compress (also to a target size like 10 MB), convert (MP4, WebM, MOV, MKV), trim, video to GIF |
| Audio | Convert (MP3, M4A, OGG, WAV), trim, video to MP3, record voice (WAV 24-bit, MP3, M4A) |
| PDF | Merge, split, compress, images to PDF, PDF to JPG/PNG |

## How it works

Nothing is sent to a server. The page loads the tools, your browser opens the file from your device, changes it and hands you the result as a download.

- **Images** run in a Web Worker (`src/js/image-worker.js`): the browser decodes, then WebAssembly codecs encode: MozJPEG, libwebp, libavif, OxiPNG (Rust) and a Lanczos3 resizer (Rust), all from [jSquash](https://github.com/jamsinclair/jSquash).
- **Video and audio** use [Mediabunny](https://mediabunny.dev) with the browser's WebCodecs, so the graphics chip encodes. MP3 uses LAME as WebAssembly (`@mediabunny/mp3-encoder`, loaded only when the browser has no MP3 encoder). GIFs use [gifenc](https://github.com/mattdesl/gifenc).
- **PDFs** use [pdf-lib](https://pdf-lib.js.org) to write and [PDF.js](https://mozilla.github.io/pdf.js/) to draw pages (thumbnails, compress, PDF to images).
- ZIP downloads use [fflate](https://github.com/101arrowz/fflate).

## Project layout

```
src/css/site.css         design (same system as floppaboost / floppastreamchat, orange accent)
src/js/common.js         shared tool page: drop zone, file list, settings, run, downloads, ZIP, trim player
src/js/image.js          image tools page script  -> site/assets/image.js
src/js/image-worker.js   image work in a worker   -> site/assets/image-worker.js
src/js/media.js          video + audio tools      -> site/assets/media.js
src/js/pdf.js            PDF tools                -> site/assets/pdf.js
src/js/record.js         voice recorder (mic, takes, meter) -> site/assets/record.js
src/js/rec-worklet.js    AudioWorklet that taps the mic   -> site/assets/rec-worklet.js
tools/build_site.py      writes every page, sitemap.xml, robots.txt, llms.txt, 404.html and _headers
tools/bundle.mjs         esbuild: bundles src/js into site/assets (chunks with content hashes)
tools/copy_wasm.mjs      copies the .wasm codecs and the PDF.js worker/fonts into site/assets
tools/draw_art.py        draws icon.png, favicon.png and the share picture assets/og.png
tools/serve.py           local test server that also sends the _headers security headers
site/                    the built website (what Cloudflare Pages serves)
redirect/                 all that floppafiles.pages.dev serves now: a redirect to the new address
site/shared/kf-footer.*  KianFloppa universal footer v1.4.0 (data-by="Made by" here)
```

All tools and their texts (titles, descriptions, FAQ, settings) are defined in one list, `TOOLS` in `tools/build_site.py`.
Adding a tool = one entry there + its function in the matching page script.

## Build and test

```
npm install
npm run build              # copy wasm, bundle scripts, write pages
python3 tools/serve.py     # http://127.0.0.1:8787
```

The built `site/` folder is committed. Cloudflare Pages (project `floppaconverter`) deploys it as it is on every push to `main`
(no build step on Cloudflare, same as floppastreamchat), so run `npm run build` before you commit.

## Security

`site/_headers` (written by the build) sets a strict Content Security Policy: everything loads from this site only.
`'wasm-unsafe-eval'` is there so WebAssembly codecs can run; it does not allow JavaScript `eval`. No cookies, no analytics.

## Browser support

Current Chrome, Edge, Opera, Brave, Firefox and Safari 17+, on PC and phone. Video tools need WebCodecs.
Browsers without an AAC encoder (for example some Linux builds) save M4A/MP4 sound as Opus instead.

## License

MIT, see `LICENSE`. The bundled libraries keep their own licenses (jSquash/Squoosh codecs Apache-2.0 and others,
Mediabunny MPL-2.0, pdf-lib MIT, PDF.js Apache-2.0, gifenc MIT, fflate MIT); esbuild writes them next to each bundle (`*.LEGAL.txt`).
