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
