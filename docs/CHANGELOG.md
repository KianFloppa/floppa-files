# Changelog

## 1.0.0 (2026-12-13)
First version: 15 tools.
- Image: compress, convert (JPG, PNG, WebP, AVIF), resize
- Video: compress (with target sizes 8/10/25/50 MB), convert (MP4, WebM, MOV, MKV), trim, video to GIF
- Audio: convert (MP3, M4A, OGG, WAV), trim, video to MP3
- PDF: merge (also with images), split (picked pages or one per page), compress, images to PDF, PDF to JPG/PNG

## 1.0.1 (2026-12-15)
- Image tools show each file's size live while you change the settings: width x height, the new size when resizing
  ("800 x 600, becomes 1600 x 1200") and the estimated file size ("about 3.3 KB as PNG").
- The Quality slider hides when it can't change anything (every file ends up as PNG, which is lossless).
- Changing a setting after a run clears the old results, so a download always matches the settings shown.

## 1.1.0 (2026-12-31)
- New name and address: **Floppa Converter**, https://floppaconverter.pages.dev (before: Floppa Files, floppafiles.pages.dev, which redirects).
  Floppa Files is the file manager in `app/`.
- New icon (two arrows) and share picture.
- The voice recorder (added after 1.0.1) is now named on the home page, the audio page and in the descriptions.
- Privacy page says that the recorder remembers the chosen microphone in the browser.
- Removed the claim that tools work offline: codecs are loaded when a tool first needs them.
- Mediabunny 1.66.8.

## 1.2.0 (2027-01-01)
- Voice recorder: a Cancel button next to Pause throws the take away (Esc too), with "Bring it back" in case of a wrong click.
- The countdown covers only the waveform, so Cancel is always clear and clickable.
- Black pages; the top bar and the footer stay gray.
- A small Share button on the home page and every tool: share menu on phones, copies the link on PC.
- Changed pages are sent to Bing, DuckDuckGo and co. after every update (IndexNow).
- Takes show when they finished, can be sorted (newest, oldest, biggest, smallest) and are marked until you download them.
  The browser asks before you leave only while something is really unsaved.

## 1.3.0 (2027-01-01)
- New home page: drop any file and it shows only the tools that fit, then opens one with the file already in it (no upload, no copy).
  A recorder card and icon tiles replace the long texts.
- Share is an icon in the top bar of every page, with a check mark and "Link copied".
- Impressum link in the footer. Patreon is only the icon in the footer now.

## 1.3.1 (2027-01-01)
- Top menu: white, clearly clickable, with a drop-down of all tools for image, video, audio and PDF.
- Home: the drop box shows all kinds of files instead of one example and is as wide as the recorder; "No upload, no ads..." moved to the top;
  "Open source: see the code" is a button to GitHub.
- Footer 1.4.0, the same as on finals-data.app: the name only once, Impressum built in.

## 1.3.2 (2027-01-02)
- Other names (Floppa's Converter, Floppa File Converter, FF Converter, F File Converter) on the About page, in the search data and in llms.txt.
