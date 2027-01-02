#!/usr/bin/env python3
"""Builds the Floppa Converter website (https://floppaconverter.pages.dev) into site/.

Until 2026-12-31 it was called Floppa Files (floppafiles.pages.dev, now a redirect: see redirect/). That name belongs to the file manager in app/.

Same design system as floppaboost.pages.dev and floppastreamchat.pages.dev (fonts, header, sizes), orange accent,
and the KianFloppa universal footer (site/shared/kf-footer.*, "Made by" variant).

Every tool runs in the visitor's browser: files are never uploaded. Each tool gets its own page (one page per search,
e.g. /image/compress/), plus a page per category, the home page, privacy and about.
Page scripts come from src/js/ and are bundled by esbuild (npm run build runs both steps).
Also writes sitemap.xml (lastmod = the day a page really changed, kept in tools/site_lastmod.json), robots.txt,
llms.txt and 404.html.

Usage: npm run build
"""
import datetime
import hashlib
import html
import json
import pathlib
import shutil
import zoneinfo

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "site"
SRC = ROOT / "src"
HOST = "https://floppaconverter.pages.dev"
NAME = "Floppa Converter"
MANAGER = "https://floppafilemanager.pages.dev/"  # Floppa Files, the file manager (app/)
GITHUB = "https://github.com/KianFloppa/floppa-files"
INDEXNOW = "7c1e5b0f4a9d4e26b8f3d2a6c05e91b7"  # public key file for IndexNow (Bing, DuckDuckGo, Yandex)
BING = "9A0A752A0233CA00ADC194C65C154B3F"  # same Bing Webmaster code on every KianFloppa site
TODAY = datetime.datetime.now(zoneinfo.ZoneInfo("Europe/Berlin")).date().isoformat()
e = html.escape


# ---------- option controls (plain HTML, read by src/js/common.js through the name attribute) ----------
def seg(name, label, choices, default, hint=""):
    items = "".join(
        f'<label><input type="radio" name="{name}" value="{v}"{" checked" if v == default else ""}><span>{e(t)}</span></label>'
        for v, t in choices)
    h = f'<p class="hint">{hint}</p>' if hint else ""
    return f'<div class="opt" data-opt="{name}"><span class="lab">{e(label)}</span><div class="seg" role="radiogroup" aria-label="{e(label)}">{items}</div>{h}</div>'


def rng(name, label, lo, hi, step, val, suffix="", hint=""):
    h = f'<p class="hint">{hint}</p>' if hint else ""
    return (f'<div class="opt" data-opt="{name}"><label for="o-{name}">{e(label)} <output id="v-{name}" data-suffix="{suffix}">{val}{suffix}</output></label>'
            f'<input type="range" id="o-{name}" name="{name}" min="{lo}" max="{hi}" step="{step}" value="{val}">{h}</div>')


def num(name, label, val="", ph="", hint="", step="any", kind="number"):
    h = f'<p class="hint">{hint}</p>' if hint else ""
    extra = ' min="0" inputmode="decimal"' if kind == "number" else ""
    return (f'<div class="opt" data-opt="{name}"><label for="o-{name}">{e(label)}</label>'
            f'<input type="{kind}" id="o-{name}" name="{name}"{extra} step="{step}" value="{val}" placeholder="{e(ph)}">{h}</div>')


def pair(a, b):
    return f'<div class="opt pair">{a}{b}</div>'


def check(name, label, on=False):
    return f'<div class="opt"><label class="check"><input type="checkbox" name="{name}"{" checked" if on else ""}>{e(label)}</label></div>'


def color(name, label, val):
    return f'<div class="opt" data-opt="{name}"><label for="o-{name}">{e(label)}</label><input type="text" id="o-{name}" name="{name}" value="{val}" maxlength="7" pattern="#[0-9a-fA-F]{{6}}"></div>'


MARKS = '<div class="opt"><div class="related"><button type="button" class="btn-line btn-small" data-mark="start">Start at playhead</button><button type="button" class="btn-line btn-small" data-mark="end">End at playhead</button></div></div>'
IMG_FORMATS = [("jpg", "JPG"), ("png", "PNG"), ("webp", "WebP"), ("avif", "AVIF")]
QUALITY_HINT = "Lower means smaller files. 75 to 85 looks the same as the original for most photos."

# ---------- the tools ----------
CATS = {
    "image": {"name": "Image tools", "short": "Image", "tag": "IMG",
              "desc": "Compress, convert and resize images in your browser. JPG, PNG, WebP and AVIF, no upload."},
    "video": {"name": "Video tools", "short": "Video", "tag": "VID",
              "desc": "Compress, convert, trim videos and turn them into GIFs in your browser. No upload, no watermark."},
    "audio": {"name": "Audio tools", "short": "Audio", "tag": "AUD",
              "desc": "Convert and trim audio, record your voice and pull the sound out of videos in your browser. MP3, WAV, M4A, OGG."},
    "pdf": {"name": "PDF tools", "short": "PDF", "tag": "PDF",
            "desc": "Merge, split and compress PDFs, turn images into a PDF and PDF pages into images. All in your browser."},
}

TOOLS = [
    # ---------------- image ----------------
    dict(cat="image", slug="compress", tool="img-compress", nav="Compress image",
         title="Compress images online without uploading (JPG, PNG, WebP, AVIF)",
         h1="Compress images", short="Make JPG, PNG, WebP and AVIF files smaller",
         lede="Drop your images and get much smaller files that look the same. Everything runs on your device, so even big batches stay private and fast.",
         accept="image/*", multi=True,
         opts=seg("format", "Save as", [("same", "Same as original")] + IMG_FORMATS, "same")
         + rng("quality", "Quality", 1, 100, 1, 78, "", QUALITY_HINT),
         notice="PNG files are made smaller without losing any detail, so the quality setting does not change them. Hidden photo info (camera, location) is always removed.",
         steps=["Drop your images in the box, or click to pick them.", "Pick the format and quality. Same as original keeps the file type.", "Press Compress and download the smaller files one by one or all at once as a ZIP."],
         faq=[("Are my images uploaded?", "No. They are read and compressed by your own browser. Nothing is sent to a server."),
              ("Which format makes the smallest files?", "AVIF, then WebP, then JPG. AVIF takes a bit longer to make, and very old programs may not open it. JPG works everywhere."),
              ("Why did a file get bigger?", "That happens when an image was already compressed very well. Floppa Converter then marks it and you can just keep the original.")]),
    dict(cat="image", slug="convert", tool="img-convert", nav="Convert image",
         title="Convert images online: WebP to JPG, PNG to WebP, AVIF and more, no upload",
         h1="Convert images", short="Turn images into JPG, PNG, WebP or AVIF",
         lede="Turn any image your browser can open into JPG, PNG, WebP or AVIF. WebP to JPG, PNG to WebP, AVIF to PNG and more, in big batches, on your own device.",
         accept="image/*", multi=True,
         opts=seg("format", "Convert to", IMG_FORMATS, "jpg")
         + rng("quality", "Quality", 1, 100, 1, 90, "", "Only for JPG, WebP and AVIF.")
         + color("bg", "Background for transparent parts (JPG only)", "#ffffff"),
         steps=["Drop your images in the box.", "Pick the format you need.", "Press Convert and download."],
         faq=[("Which images can I convert?", "Everything your browser can show: JPG, PNG, WebP, AVIF, GIF (first frame), BMP and ICO. HEIC photos from iPhones work in Safari."),
              ("What happens to transparency?", "PNG, WebP and AVIF keep it. JPG has no transparency, so those parts get the background color you pick.")]),
    dict(cat="image", slug="resize", tool="img-resize", nav="Resize image",
         title="Resize images online: change width, height or size in percent, no upload",
         h1="Resize images", short="Change the width and height of images",
         lede="Make images smaller or bigger by percent or to an exact size, with sharp high-quality scaling. Great for profile pictures, thumbnails and uploads with size limits.",
         accept="image/*", multi=True,
         opts=seg("mode", "Resize by", [("percent", "Percent"), ("px", "Width and height")], "percent")
         + rng("percent", "Size", 5, 200, 5, 50, "%")
         + pair(num("width", "Width (px)", "", "auto", step="1"), num("height", "Height (px)", "", "auto", step="1"))
         + check("fit", "Keep the shape (fit inside the size)", True)
         + seg("format", "Save as", [("same", "Same as original")] + IMG_FORMATS, "same")
         + rng("quality", "Quality", 1, 100, 1, 88, ""),
         steps=["Drop your images in the box.", "Pick percent, or type a width and/or height. Leave one empty to keep the shape.", "Press Resize and download."],
         faq=[("Does resizing make images blurry?", "Making images smaller stays sharp: Floppa Converter uses the Lanczos3 filter that photo editors use. Making them much bigger cannot add detail that was never there."),
              ("Can I resize many images at once?", "Yes, drop as many as you like. They all get the same settings.")]),
    # ---------------- video ----------------
    dict(cat="video", slug="compress", tool="vid-compress", nav="Compress video",
         title="Compress video online without uploading (MP4, MOV, WebM), no watermark",
         h1="Compress videos", short="Make videos smaller, also to a target size",
         lede="Shrink videos for chats, email or uploads with a size limit. Pick a target size like 10 MB and Floppa Converter does the math, right in your browser with your graphics chip.",
         accept="video/*,.mkv,.mov", multi=True,
         opts=seg("target", "Target size", [("0", "Quality"), ("8", "8 MB"), ("10", "10 MB"), ("25", "25 MB"), ("50", "50 MB")], "10",
                  "Quality keeps the look and just removes waste. A size makes sure the file fits that limit.")
         + seg("level", "Quality", [("low", "Small"), ("medium", "Balanced"), ("high", "High")], "medium")
         + seg("res", "Resolution", [("0", "Original"), ("1080", "1080p"), ("720", "720p"), ("480", "480p")], "0")
         + check("mute", "Remove the sound"),
         steps=["Drop your video in the box.", "Pick a target size, or Quality to just make it lighter.", "Press Compress and download the MP4."],
         faq=[("Is there a file size limit?", "Only your device's memory. Videos of a few GB work on most PCs, phones handle less."),
              ("Why is it so fast?", "It uses the video encoder of your graphics chip through your browser (WebCodecs), the same hardware games and streaming apps use."),
              ("Which browsers work?", "Chrome, Edge, Opera, Brave and Safari 17 or newer, on PC and phone. Firefox works too but can be slower.")]),
    dict(cat="video", slug="convert", tool="vid-convert", nav="Convert video",
         title="Convert video online: MOV to MP4, MKV to MP4, WebM to MP4, no upload",
         h1="Convert videos", short="MOV, MKV, WebM to MP4 and back",
         lede="Change the video format in your browser: MOV to MP4, MKV to MP4, MP4 to WebM and more. When the streams already fit, it copies them without losing any quality.",
         accept="video/*,.mkv,.mov", multi=True,
         opts=seg("format", "Convert to", [("mp4", "MP4"), ("webm", "WebM"), ("mov", "MOV"), ("mkv", "MKV")], "mp4"),
         steps=["Drop your videos in the box.", "Pick the format.", "Press Convert and download."],
         faq=[("Will the quality drop?", "Not when only the container changes (for example MKV to MP4 with the same H.264 video): the video is copied as it is. It is re-encoded only when the new format needs a different codec."),
              ("Which format should I use?", "MP4 plays everywhere. WebM is great for websites. MOV is for Apple editing apps, MKV for media players.")]),
    dict(cat="video", slug="trim", tool="vid-trim", nav="Trim video",
         title="Trim video online: cut the start and end of MP4 or MOV, no upload",
         h1="Trim videos", short="Cut the start and end off a video",
         lede="Play your video, set where it should start and end, and save just that part. No upload, no watermark, no account.",
         accept="video/*,.mkv,.mov", multi=False, trim=True,
         opts=pair(num("start", "Start (seconds)", "0", "0"), num("end", "End (seconds)", "", "end")) + MARKS
         + seg("format", "Save as", [("mp4", "MP4"), ("webm", "WebM")], "mp4"),
         steps=["Drop your video in the box.", "Play it and press Start at playhead and End at playhead, or type the seconds.", "Press Trim and download."],
         faq=[("Does trimming lower the quality?", "The kept part is encoded again once at high quality, so the cut is frame-exact. You will not see a difference in normal viewing.")]),
    dict(cat="video", slug="to-gif", tool="vid-gif", nav="Video to GIF",
         title="Video to GIF converter online: MP4 to GIF in your browser, no upload",
         h1="Video to GIF", short="Turn a part of a video into a GIF",
         lede="Turn a short part of a video into a looping GIF for chats and memes. Pick the part, the size and the smoothness.",
         accept="video/*,.mkv,.mov", multi=False, trim=True,
         opts=pair(num("start", "Start (seconds)", "0", "0"), num("end", "End (seconds)", "", "max 30")) + MARKS
         + seg("width", "Width", [("320", "320 px"), ("480", "480 px"), ("640", "640 px")], "480")
         + seg("fps", "Smoothness", [("10", "10 fps"), ("15", "15 fps"), ("20", "20 fps"), ("25", "25 fps")], "15"),
         notice="GIFs are big files: keep them short. 3 to 6 seconds at 480 px is a good size for chats.",
         steps=["Drop your video in the box.", "Pick the part (up to 30 seconds), the width and the smoothness.", "Press Make GIF and download."],
         faq=[("Why is my GIF bigger than the video?", "GIF is a very old format without real video compression. Shorter, smaller and fewer frames per second make it lighter.")]),
    # ---------------- audio ----------------
    dict(cat="audio", slug="convert", tool="aud-convert", nav="Convert audio",
         title="Convert audio online: WAV to MP3, M4A to MP3, FLAC to MP3, no upload",
         h1="Convert audio", short="MP3, WAV, M4A and OGG",
         lede="Convert audio files between MP3, WAV, M4A and OGG in your browser. WAV to MP3, M4A to MP3, FLAC to MP3 and more, in batches.",
         accept="audio/*,.flac,.m4a,.opus", multi=True,
         opts=seg("format", "Convert to", [("mp3", "MP3"), ("m4a", "M4A"), ("ogg", "OGG"), ("wav", "WAV")], "mp3")
         + seg("bitrate", "Quality", [("96", "96 kbps"), ("128", "128 kbps"), ("192", "192 kbps"), ("320", "320 kbps")], "192", "Not used for WAV, which is always uncompressed."),
         steps=["Drop your audio files in the box.", "Pick the format and quality.", "Press Convert and download."],
         faq=[("Which bitrate should I pick?", "192 kbps sounds the same as the original for almost everyone. 128 is fine for voice and podcasts, 320 is the highest MP3 quality.")]),
    dict(cat="audio", slug="trim", tool="aud-trim", nav="Trim audio",
         title="Trim audio online: cut MP3, WAV and M4A files, make ringtones, no upload",
         h1="Trim audio", short="Cut a part out of a song or recording",
         lede="Cut the part you need out of a song, a voice message or a recording. Perfect for ringtones and clips.",
         accept="audio/*,.flac,.m4a,.opus", multi=False, trim=True,
         opts=pair(num("start", "Start (seconds)", "0", "0"), num("end", "End (seconds)", "", "end")) + MARKS
         + seg("format", "Save as", [("mp3", "MP3"), ("m4a", "M4A"), ("wav", "WAV")], "mp3"),
         steps=["Drop your audio file in the box.", "Play it and set the start and end.", "Press Trim and download."],
         faq=[("Can I make an iPhone ringtone?", "Save as M4A, then rename the file ending from .m4a to .m4r. Ringtones can be up to 40 seconds long.")]),
    dict(cat="audio", slug="extract", tool="aud-extract", nav="Video to MP3",
         title="Video to MP3: extract audio from MP4, MOV and MKV online, no upload",
         h1="Video to MP3", short="Get the sound out of a video",
         lede="Pull the audio track out of any video and save it as MP3, M4A or WAV. The video is never uploaded.",
         accept="video/*,.mkv,.mov", multi=True,
         opts=seg("format", "Save as", [("mp3", "MP3"), ("m4a", "M4A"), ("wav", "WAV")], "mp3")
         + seg("bitrate", "Quality", [("128", "128 kbps"), ("192", "192 kbps"), ("320", "320 kbps")], "192"),
         steps=["Drop your videos in the box.", "Pick MP3, M4A or WAV.", "Press Extract audio and download."],
         faq=[("Can I download audio from YouTube here?", "No. Floppa Converter only works with files that are already on your device.")]),
    dict(cat="audio", slug="record", tool="aud-record", nav="Record voice", rec=True, bundle="record",
         title="Voice recorder online: record your microphone in high quality, free, no upload",
         h1="Record voice", short="Record a voiceover with your microphone",
         lede="Record voiceovers, voice messages and podcasts with your microphone, right in your browser. Clean, unfiltered sound, saved as WAV, MP3 or M4A.",
         accept="", multi=False,
         opts='<div class="opt"><label for="mic">Microphone</label><select id="mic" name="mic"><option value="">Default microphone</option></select></div>'
         + seg("format", "Save as", [("wav", "WAV"), ("mp3", "MP3"), ("m4a", "M4A")], "wav", "WAV is lossless (24-bit), the best for voiceovers you edit later. MP3 is saved at 320 kbps.")
         + check("countin", "Count down 3 seconds before recording", True)
         + check("clean", "Voice filters (noise and echo removal, auto volume)", False),
         notice="Voice filters are off by default: they can make a voice sound thin and muffled. Turn them on for calls in noisy rooms.",
         steps=["Pick your microphone and allow the browser to use it.", "Press Start recording (or Space) and speak. Watch the meter: stay out of the red.", "Press Stop and save, listen to it and download the best take. Messed up? Cancel throws the take away."],
         faq=[("Is my recording uploaded?", "No. The sound goes from your microphone into this page and stays in your browser until you download it."),
              ("Why is my voice too quiet or clipped?", "Each take shows its loudest level. Aim for the meter to peak around three quarters. If a take says clipped, move back a bit or turn the microphone down in your system sound settings."),
              ("Can I record several takes?", "Yes. Every take is kept in the list until you close or reload the page, so you can record again and download the best one. Takes you have not downloaded are marked, and the browser asks before you leave while there are any.")]),
    # ---------------- pdf ----------------
    dict(cat="pdf", slug="merge", tool="pdf-merge", nav="Merge PDF",
         title="Merge PDF files online for free, without uploading",
         h1="Merge PDFs", short="Join several PDFs into one",
         lede="Combine PDFs into one file in the order you want. Contracts, scans and homework stay on your device.",
         accept="application/pdf,.pdf,image/jpeg,image/png", multi=True, order=True,
         opts='<p class="muted" style="font-size:15px;margin:0 0 14px">Use Up and Down to change the order. JPG and PNG images can be added too and become a page.</p>',
         steps=["Drop your PDFs in the box.", "Put them in the right order with Up and Down.", "Press Merge and download the new PDF."],
         faq=[("Is there a limit?", "No page or file limit. Only very big files can be slow on phones.")]),
    dict(cat="pdf", slug="split", tool="pdf-split", nav="Split PDF",
         title="Split PDF online: extract pages or save every page as its own PDF",
         h1="Split PDFs", short="Pick pages, or one PDF per page",
         lede="Take only the pages you need out of a PDF, or split it into one file per page. Click the pages to pick them.",
         accept="application/pdf,.pdf", multi=False, pages=True,
         opts=seg("mode", "Split into", [("pick", "One PDF, picked pages"), ("each", "One PDF per page")], "pick")
         + num("range", "Or type pages", "", "for example 1-3, 6", "Overrides the clicked pages.", kind="text"),
         steps=["Drop your PDF in the box.", "Click the pages you want, or type them like 1-3, 6.", "Press Split and download."],
         faq=[]),
    dict(cat="pdf", slug="compress", tool="pdf-compress", nav="Compress PDF",
         title="Compress PDF online: make PDF files smaller without uploading",
         h1="Compress PDFs", short="Make PDF files smaller",
         lede="Make big PDFs, like scans and photo documents, small enough to email or upload. The PDF never leaves your device.",
         accept="application/pdf,.pdf", multi=True,
         opts=seg("level", "Compression", [("light", "Light"), ("medium", "Medium"), ("strong", "Strong")], "medium",
                  "Light: 150 dpi, best quality. Medium: 120 dpi. Strong: 96 dpi, smallest files."),
         notice="Compressing turns every page into a picture. It works best for scans and photos. Text in the new PDF can no longer be selected or searched.",
         steps=["Drop your PDF in the box.", "Pick how strong.", "Press Compress and download."],
         faq=[("Why can I not select the text anymore?", "To make a PDF much smaller, each page is saved again as a well-compressed picture. For PDFs that are mostly text the original is often already small.")]),
    dict(cat="pdf", slug="images-to-pdf", tool="pdf-images", nav="Images to PDF",
         title="Images to PDF: convert JPG and PNG to PDF online, no upload",
         h1="Images to PDF", short="Turn photos and scans into one PDF",
         lede="Turn photos, screenshots and scans into one PDF, one image per page. JPG, PNG, WebP and more.",
         accept="image/*", multi=True, order=True,
         opts=seg("size", "Page size", [("fit", "Same as image"), ("a4", "A4"), ("letter", "Letter")], "a4")
         + seg("margin", "Margin", [("0", "None"), ("20", "Small"), ("40", "Big")], "20"),
         steps=["Drop your images in the box.", "Put them in order and pick the page size.", "Press Make PDF and download."],
         faq=[]),
    dict(cat="pdf", slug="to-images", tool="pdf-to-img", nav="PDF to JPG",
         title="PDF to JPG: convert PDF pages to images online, no upload",
         h1="PDF to JPG", short="Save PDF pages as JPG or PNG",
         lede="Save every page of a PDF as a JPG or PNG image, in sharp quality. Download them one by one or as a ZIP.",
         accept="application/pdf,.pdf", multi=False, pages=True,
         opts=seg("format", "Save as", [("jpg", "JPG"), ("png", "PNG")], "jpg")
         + seg("dpi", "Sharpness", [("100", "100 dpi"), ("150", "150 dpi"), ("200", "200 dpi"), ("300", "300 dpi")], "150"),
         steps=["Drop your PDF in the box.", "Pick the pages (all are picked first), the format and sharpness.", "Press Convert and download."],
         faq=[]),
]

RUN_LABEL = {"img-compress": "Compress", "img-convert": "Convert", "img-resize": "Resize", "vid-compress": "Compress",
             "vid-convert": "Convert", "vid-trim": "Trim", "vid-gif": "Make GIF", "aud-convert": "Convert", "aud-trim": "Trim",
             "aud-extract": "Extract audio", "aud-record": "Record", "pdf-merge": "Merge", "pdf-split": "Split", "pdf-compress": "Compress",
             "pdf-images": "Make PDF", "pdf-to-img": "Convert"}
BUNDLE = {"image": "image", "video": "media", "audio": "media", "pdf": "pdf"}


def url(t):
    return f"/{t['cat']}/{t['slug']}/"


# ---------- page shell ----------
def asset_v(path):
    p = OUT / path.lstrip("/")
    return hashlib.sha256(p.read_bytes()).hexdigest()[:10] if p.exists() else "0"


def head(title, desc, path, ld, scripts=()):
    full = HOST + path
    ldj = "".join(f'<script type="application/ld+json">{json.dumps(x, ensure_ascii=False)}</script>\n' for x in ld)
    sc = "".join(f'<script type="module" src="{s}?v={asset_v(s)}"></script>\n' for s in scripts)
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{e(title)}</title>
<meta name="description" content="{e(desc)}">
<link rel="canonical" href="{full}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="{NAME}">
<meta property="og:title" content="{e(title)}">
<meta property="og:description" content="{e(desc)}">
<meta property="og:url" content="{full}">
<meta property="og:image" content="{HOST}/assets/og.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta name="twitter:card" content="summary_large_image">
<meta name="theme-color" content="#1a1d21">
<link rel="icon" type="image/png" href="/favicon.png">
<link rel="preload" href="/fonts/chakra-petch-latin-700-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/fonts/atkinson-hyperlegible-latin-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/assets/site.css?v={asset_v('/assets/site.css')}">
<script src="/assets/share.js?v={asset_v('/assets/share.js')}" defer></script>
<link rel="stylesheet" href="/shared/kf-footer.css?v={asset_v('/shared/kf-footer.css')}">
<meta name="msvalidate.01" content="{BING}">
{ldj}{sc}</head>
<body>
<a class="skip" href="#main">Skip to content</a>
"""


def header(active=""):
    links = "".join(
        f'<div class="m c-{k}"><a class="m-top" href="/{k}/"' + (' aria-current="page"' if k == active else "")
        + f'>{c["short"]}<svg viewBox="0 0 12 8" aria-hidden="true"><path d="M1.5 1.5L6 6l4.5-4.5"/></svg></a><div class="m-drop">'
        + "".join(f'<a href="{url(t)}">{icon(t)}{e(t["nav"])}</a>' for t in TOOLS if t["cat"] == k) + "</div></div>"
        for k, c in CATS.items())
    return f"""<header class="top"><div class="wrap">
<a class="brand" href="/"><img src="/icon.png" alt="" width="32" height="32">FLOPPA <span>CONVERTER</span></a>
<nav aria-label="Main">{links}</nav>
<button type="button" class="share" data-share hidden aria-label="Share this page" title="Share"><svg viewBox="0 0 24 24" aria-hidden="true"><g class="s-net"><path d="M8.6 10.7l6.8-3.9M8.6 13.3l6.8 3.9"/><circle cx="6" cy="12" r="2.8"/><circle cx="18" cy="5.3" r="2.8"/><circle cx="18" cy="18.7" r="2.8"/></g><path class="s-ok" d="M5 12.8l4.6 4.6L19.4 7.2"/></svg><span class="share-tip" role="status"></span></button>
</div></header>
"""


def foot():
    return f"""<footer id="kf-footer" data-by="Made by" data-links="All tools|/;Privacy|/privacy/;About|/about/;Source code|{GITHUB}"
  data-note="Your files never leave your device."></footer>
<script src="/shared/kf-footer.js?v={asset_v('/shared/kf-footer.js')}" defer></script>
</body>
</html>
"""


AUTHOR = {"@type": "Person", "name": "KianFloppa", "url": "https://kianfloppa.pages.dev/"}


def crumbs_ld(items):
    return {"@context": "https://schema.org", "@type": "BreadcrumbList",
            "itemListElement": [{"@type": "ListItem", "position": i + 1, "name": n, "item": HOST + p} for i, (n, p) in enumerate(items)]}


def write(path, text):
    f = OUT / path.lstrip("/") / "index.html"
    f.parent.mkdir(parents=True, exist_ok=True)
    f.write_text(text, encoding="utf-8")


def short_desc(text):
    return text if len(text) <= 158 else text[:155].rsplit(" ", 1)[0].rstrip(",.") + "."


# ---------- pages ----------
def tool_page(t):
    c = CATS[t["cat"]]
    path = url(t)
    desc = short_desc(t["lede"])
    ld = [{"@context": "https://schema.org", "@type": "WebApplication", "name": f"{t['h1']} - {NAME}", "url": HOST + path,
           "description": desc, "applicationCategory": "MultimediaApplication", "operatingSystem": "Any (runs in the browser)",
           "isAccessibleForFree": True, "offers": {"@type": "Offer", "price": "0", "priceCurrency": "EUR"}, "author": AUTHOR},
          crumbs_ld([(NAME, "/"), (c["name"], f"/{t['cat']}/"), (t["h1"], path)])]
    if t["faq"]:
        ld.append({"@context": "https://schema.org", "@type": "FAQPage", "mainEntity": [
            {"@type": "Question", "name": q, "acceptedAnswer": {"@type": "Answer", "text": a}} for q, a in t["faq"]]})
    multi = " multiple" if t["multi"] else ""
    drop_text = "Drop files here" if t["multi"] else "Drop a file here"
    notice = f'<p class="notice">{e(t["notice"])}</p>' if t.get("notice") else ""
    extra = ""
    if t.get("trim"):
        extra += '<div class="trimbox" id="trimbox" hidden></div>'
    if t.get("pages"):
        extra += '<div class="pages" id="pages" hidden></div>'
    steps = "".join(f"<li>{e(s)}</li>" for s in t["steps"])
    faq = "".join(f"<details><summary>{e(q)}</summary><p>{e(a)}</p></details>" for q, a in t["faq"])
    faq_block = (f'<div><h2>Questions</h2>{faq}</div>' if faq else
                 '<div><h2>Private by design</h2><p>Your files are opened and changed by your own browser. Nothing is uploaded, nothing is stored, and there is no account.</p></div>')
    related = "".join(f'<a class="btn-line btn-small" href="{url(o)}">{e(o["nav"])}</a>' for o in TOOLS if o is not t and o["cat"] == t["cat"])
    order = ' data-order="1"' if t.get("order") else ""
    if t.get("rec"):
        left = """<div class="recbox" id="rec-box" data-state="idle">
<div class="rec-top"><span class="rec-dot"></span><b class="rec-time" id="rec-time">0:00.0</b><span class="err" id="rec-clip" hidden>Too loud: clipping</span></div>
<div class="rec-stage"><canvas id="rec-wave" width="900" height="120" aria-hidden="true"></canvas><div class="rec-count" id="rec-count" hidden>3</div></div>
<div class="rec-meter" id="rec-meter" aria-hidden="true"><i></i></div>
<div class="rec-acts"><button type="button" class="btn" id="rec-btn">Start recording</button> <button type="button" class="btn-line" id="rec-pause" hidden>Pause</button> <button type="button" class="btn-line rec-cancel" id="rec-cancel" hidden>Cancel</button></div>
<p class="rec-info muted" id="rec-info"></p>
<p class="muted rec-key">Space starts and stops, Esc cancels. Nothing is uploaded.</p>
</div>
<div class="takebar" id="takebar" hidden><span id="take-sum"></span><label id="take-sortbox">Sort <select id="take-sort"><option value="new">Newest first</option><option value="old">Oldest first</option><option value="big">Biggest first</option><option value="small">Smallest first</option></select></label></div>
<ul class="files takes" id="takes" aria-live="polite"></ul>"""
        run_btn = ""
    else:
        left = f"""<label class="drop" id="drop"><input type="file" id="file" accept="{t['accept']}"{multi}>
<b>{drop_text}</b><span class="muted">or click to pick. Nothing is uploaded.</span><span class="btn-line btn-small pick">Choose {"files" if t["multi"] else "a file"}</span></label>
{extra}
<ul class="files" id="files" aria-live="polite"></ul>
<div class="allbar" id="allbar" hidden><span class="muted" id="total"></span><span><button type="button" class="btn-line btn-small" id="clear">Clear</button> <button type="button" class="btn-line btn-small" id="zip" hidden>Download all (ZIP)</button></span></div>"""
        run_btn = f'<button type="button" class="btn run" id="run" disabled>{RUN_LABEL[t["tool"]]}</button>' 
    body = f"""<main id="main" class="tool" data-tool="{t['tool']}"{order}>
<div class="wrap">
<p class="crumbs"><a href="/">{NAME}</a> / <a href="/{t['cat']}/">{c['name']}</a></p>
<h1>{e(t['h1'])}</h1>
<p class="lede">{e(t['lede'])}</p>
<div class="tool-grid">
<div>
{left}
</div>
<form class="panel" id="opts" autocomplete="off">
<h2>Settings</h2>
{t['opts']}
{run_btn}
<p class="status" id="status" role="status"></p>
{notice}
</form>
</div>
<section class="how">
<div class="two">
<div><h2>How it works</h2><ol>{steps}</ol></div>
{faq_block}
</div>
<h2 style="margin-top:30px">More {c['short'].lower() if c['short'] != 'PDF' else 'PDF'} tools</h2>
<div class="related">{related}</div>
</section>
</div>
</main>
"""
    return head(f"{t['title']} | {NAME}", desc, path, ld, [f"/assets/{t.get('bundle') or BUNDLE[t['cat']]}.js"]) + header(t["cat"]) + body + foot()


# line icons, 24 x 24, drawn in the text color
ICON = {
    "compress": '<path d="M4 9h5V4M20 9h-5V4M4 15h5v5M20 15h-5v5"/>',
    "convert": '<path d="M4 8h14M14 4l4 4-4 4M20 16H6M10 12l-4 4 4 4"/>',
    "resize": '<path d="M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7"/>',
    "trim": '<circle cx="6" cy="6.5" r="2.5"/><circle cx="6" cy="17.5" r="2.5"/><path d="M8.2 8L20 17.5M8.2 16L20 6.5"/>',
    "to-gif": '<rect x="3" y="5" width="18" height="14" rx="2.5"/><path d="M10 9.5v5l4.5-2.5z"/>',
    "extract": '<path d="M9 18V6l11-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>',
    "record": '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11.5a7 7 0 0 0 14 0M12 18.5V21"/>',
    "merge": '<path d="M5 4v4a4 4 0 0 0 4 4h11M5 20v-4a4 4 0 0 1 4-4M16 8l4 4-4 4"/>',
    "split": '<path d="M4 12h7M11 12l6-6h3M11 12l6 6h3M17 3l3 3-3 3M17 15l3 3-3 3"/>',
    "images-to-pdf": '<rect x="3" y="4" width="18" height="16" rx="2.5"/><circle cx="8.5" cy="9.5" r="1.6"/><path d="M4 17l5-4 3.5 3 3-2.5L21 18"/>',
    "to-images": '<path d="M13 3H6.5A1.5 1.5 0 0 0 5 4.5v15A1.5 1.5 0 0 0 6.5 21h11a1.5 1.5 0 0 0 1.5-1.5V9zM13 3v6h6"/>',
}
# which dropped files a tool can take (home page drop box)
KINDS = {"image": "image", "video": "video", "audio": "audio", "pdf": "pdf"}
TAKES = {"aud-extract": "video", "pdf-images": "image", "pdf-merge": "pdf image+pdf", "aud-record": ""}


def icon(t):
    return f'<svg viewBox="0 0 24 24" aria-hidden="true">{ICON[t["slug"]]}</svg>'


def home():
    desc = "Free file converter in your browser: convert and compress images, videos, audio and PDFs, or record your voice. No upload, no ads, no account."
    ld = [{"@context": "https://schema.org", "@type": "WebSite", "name": NAME, "alternateName": ALSO, "url": HOST + "/", "author": AUTHOR},
          {"@context": "https://schema.org", "@type": "WebApplication", "name": NAME, "alternateName": ALSO, "url": HOST + "/", "description": desc,
           "applicationCategory": "MultimediaApplication", "operatingSystem": "Any (runs in the browser)", "isAccessibleForFree": True,
           "offers": {"@type": "Offer", "price": "0", "priceCurrency": "EUR"}, "author": AUTHOR, "sameAs": [GITHUB]}]
    fits = "".join(f'<a href="{url(t)}" data-takes="{TAKES.get(t["tool"], KINDS[t["cat"]])}"{"" if t["multi"] else " data-one"} hidden>{icon(t)}{e(t["nav"])}</a>'
                   for t in TOOLS if not t.get("rec"))
    rows = "".join(f'<section class="row c-{k}"><h2><a href="/{k}/">{c["short"]}</a></h2><div class="tiles">'
                   + "".join(f'<a class="tile" href="{url(t)}">{icon(t)}<b>{e(t["nav"])}</b></a>' for t in TOOLS if t["cat"] == k)
                   + "</div></section>" for k, c in CATS.items())
    bars = "".join(f'<i style="--i:{i}"></i>' for i in range(28))
    fan = "".join(f'<span class="doc k-{k}" style="--i:{i}">{n}</span>' for i, (n, k) in enumerate(
        [("JPG", "image"), ("MP4", "video"), ("MP3", "audio"), ("PDF", "pdf"), ("PNG", "image"), ("MOV", "video"), ("WAV", "audio")]))
    body = f"""<main id="main" class="home">
<div class="wrap">
<h1>Drop your file. <em>It stays on your device.</em></h1>
<ul class="promise"><li>No upload</li><li>No ads</li><li>No account</li><li>No watermark</li><li class="src"><a href="{GITHUB}" target="_blank" rel="noopener"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 7l-5 5 5 5M15 7l5 5-5 5"/></svg>Open source: see the code<svg class="ext" viewBox="0 0 24 24" aria-hidden="true"><path d="M8 16L17 7M9.5 7H17v7.5"/></svg></a></li></ul>
<div class="stage">
<div class="bigdrop" id="bigdrop">
<label class="ask"><input type="file" id="anyfile" multiple accept="image/*,video/*,audio/*,application/pdf,.pdf,.mkv,.mov,.flac,.m4a,.opus">
<span class="fan" aria-hidden="true">{fan}</span>
<b>Drop a file here</b><span class="ask-sub">Images, videos, audio or PDFs</span><span class="btn">Choose a file</span></label>
<div class="got" id="got" hidden><div class="got-file"><span class="doc" id="got-ext"></span><div><b id="got-name"></b><span id="got-size"></span></div><button type="button" class="x" id="got-x" aria-label="Pick another file">X</button></div>
<p id="got-ask">What do you want to do?</p><div class="fits" id="fits">{fits}</div></div>
</div>
<a class="reccard" href="/audio/record/"><span class="bars" aria-hidden="true">{bars}</span><b>Record your voice</b><span class="ask-sub">WAV, MP3 or M4A</span><span class="go"><span class="rec-dot"></span>Open recorder</span></a>
</div>
<div class="rows">{rows}</div>
</div>
</main>
"""
    return head(f"{NAME}: free image, video, audio and PDF converter, no upload", desc, "/", ld, ["/assets/home.js"]) + header() + body + foot()


def cat_page(k, c):
    path = f"/{k}/"
    ld = [crumbs_ld([(NAME, "/"), (c["name"], path)])]
    cards = "".join(
        f'<section class="cat"><h2><a href="{url(t)}" style="text-decoration:none">{e(t["h1"])}</a></h2>'
        f'<p class="muted" style="font-size:15px">{e(t["short"])}</p><p style="margin:12px 0 6px"><a class="btn-line btn-small" href="{url(t)}">Open</a></p></section>'
        for t in TOOLS if t["cat"] == k)
    body = f"""<main id="main"><div class="wrap">
<p class="crumbs"><a href="/">{NAME}</a></p>
<h1>{c['name']}</h1>
<p class="lede">{e(c['desc'])}</p>
<div class="cats" style="grid-template-columns:repeat(auto-fill,minmax(240px,1fr))">{cards}</div>
</div></main>
"""
    return head(f"Free {c['name'].replace('PDF', 'PDF').lower().replace('pdf', 'PDF')} online, no upload | {NAME}", c["desc"], path, ld) + header(k) + body + foot()


def text_page(path, title, h1, desc, inner):
    body = f'<main id="main"><div class="wrap narrow prose"><h1>{h1}</h1>{inner}</div></main>\n'
    return head(f"{title} | {NAME}", desc, path, [crumbs_ld([(NAME, "/"), (h1, path)])]) + header() + body + foot()


PRIVACY = f"""<p class="lede">Short version: your files never leave your device, and this site does not track you.</p>
<h2>Your files</h2>
<p>Every tool on {NAME} runs inside your browser. When you pick or drop a file, your browser reads it from your device, changes it with code that was loaded with this page, and hands you the result as a download. The file and the result are never sent to a server, never stored by me and never seen by anyone. Closing the tab removes everything from memory.</p>
<h2>What the server sees</h2>
<p>The site is hosted on Cloudflare Pages. Like every web host, Cloudflare handles the requests for the pages, scripts and fonts of this site, and with them technical data such as your IP address, for security and to deliver the site. {NAME} itself sets no cookies, uses no analytics or ad trackers and loads nothing from other companies: fonts and scripts come from this site.</p>
<h2>What stays in your browser</h2>
<p>The voice recorder remembers which microphone you picked, in your browser on your device. Your recordings are not stored: they are gone when you close the page, so download the ones you want to keep.</p>
<h2>Contact</h2>
<p>For questions about privacy, write to the email address at the bottom of this page. Legal imprint: <a href="https://mein.online-impressum.de/kianfloppa/" rel="noopener">mein.online-impressum.de/kianfloppa</a>.</p>
<p class="muted" style="margin-top:24px">Last changed 2026-12-31.</p>
"""

# other names people may search for; shown on the About page, in the search data and in llms.txt
ALSO = ["Floppa's Converter", "Floppa File Converter", "FF Converter", "F File Converter"]
ABOUT = f"""<p class="lede">{NAME} is a free, open-source set of file tools for images, videos, audio and PDFs, with a voice recorder, that run entirely in your browser.</p>
<h2>Why</h2>
<p>Most "free" online converters upload your files to their servers, show ads, add watermarks or stop you after a few files a day. Modern browsers can do this work themselves, so {NAME} does exactly that: no upload, no limits, no ads.</p>
<h2>The name</h2>
<p>Until December 2026 this site was called Floppa Files. Now that is the name of my <a href="{MANAGER}" rel="noopener">file manager for Windows 11 and Linux</a>. The old address still brings you here.</p>
<h2>What it uses</h2>
<ul>
<li>Images: MozJPEG, libwebp and libavif (WebAssembly), OxiPNG and a Lanczos3 resizer written in Rust (WebAssembly).</li>
<li>Videos and audio: Mediabunny with your browser's WebCodecs, so your graphics chip does the work. MP3 through LAME (WebAssembly), GIFs through gifenc.</li>
<li>PDFs: pdf-lib and PDF.js.</li>
</ul>
<p>The full source code and the licenses are on <a href="{GITHUB}" rel="noopener">GitHub</a>.</p>
"""


# Security headers, same rules as the other KianFloppa sites. Nothing is loaded from other sites.
# 'wasm-unsafe-eval' lets the page run WebAssembly codecs (it does NOT allow eval of JavaScript);
# blob: in media-src/img-src shows previews of your own files; workers come only from this site.
CSP = ("default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; style-src 'self' 'unsafe-inline'; "
       "img-src 'self' data: blob:; media-src 'self' blob:; font-src 'self'; connect-src 'self' data: blob:; frame-src 'none'; "
       "object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'; upgrade-insecure-requests")
HEADERS = f"""# Security headers (generated by tools/build_site.py, edit it there)
/*
  Strict-Transport-Security: max-age=31536000; includeSubDomains
  Content-Security-Policy: {CSP}
  X-Frame-Options: SAMEORIGIN
  X-Content-Type-Options: nosniff
  Referrer-Policy: strict-origin-when-cross-origin
  Permissions-Policy: camera=(), microphone=(self), geolocation=(), payment=(), usb=(), serial=(), interest-cohort=(), browsing-topics=()
  Cross-Origin-Opener-Policy: same-origin
  X-Permitted-Cross-Domain-Policies: none

# page scripts keep their names (the worker is loaded by name), so the browser checks them for changes;
# chunks have a content hash in their name and wasm files only change with a library update (also renamed then)
/assets/*
  Cache-Control: public, max-age=0, must-revalidate
/assets/chunks/*
  ! Cache-Control
  Cache-Control: public, max-age=31536000, immutable
/assets/wasm/*
  ! Cache-Control
  Cache-Control: public, max-age=604800
  Content-Type: application/wasm
/fonts/*
  Cache-Control: public, max-age=31536000, immutable
"""


def build():
    (OUT / "assets").mkdir(parents=True, exist_ok=True)
    shutil.copy(SRC / "css" / "site.css", OUT / "assets" / "site.css")
    for js in ("share.js", "home.js"):
        shutil.copy(SRC / "js" / js, OUT / "assets" / js)
    pages = {"/": home()}
    for k, c in CATS.items():
        pages[f"/{k}/"] = cat_page(k, c)
    for t in TOOLS:
        pages[url(t)] = tool_page(t)
    pages["/privacy/"] = text_page("/privacy/", "Privacy policy", "Privacy policy",
                                   "Floppa Converter runs in your browser: your files are never uploaded or stored. No cookies, no analytics, no trackers.", PRIVACY)
    pages["/about/"] = text_page("/about/", "About", f"About {NAME}",
                                 "What Floppa Converter is, why it never uploads your files and which open-source codecs it uses.", ABOUT + f"<h2>Other names</h2><p>{NAME} is also called {', '.join(ALSO[:-1])} or {ALSO[-1]}. It is the same website: {HOST.split('//')[1]}.</p>")
    for p, h in pages.items():
        write(p, h)
    nf = head(f"Page not found | {NAME}", "This page does not exist.", "/404", []) + header() + \
        '<main id="main"><div class="wrap narrow"><h1>Page not found</h1><p class="lede">This page does not exist (anymore). All tools are on the <a href="/">home page</a>.</p></div></main>\n' + foot()
    nf = nf.replace(f'<link rel="canonical" href="{HOST}/404">', '<meta name="robots" content="noindex">')
    (OUT / "404.html").write_text(nf, encoding="utf-8")

    # sitemap with real change dates
    lm_file = ROOT / "tools" / "site_lastmod.json"
    lm = json.loads(lm_file.read_text()) if lm_file.exists() else {}
    for p, h in pages.items():
        hsh = hashlib.sha256(h.encode()).hexdigest()[:16]
        if lm.get(p, {}).get("hash") != hsh:
            lm[p] = {"hash": hsh, "date": TODAY}
    lm_file.write_text(json.dumps(lm, indent=1, sort_keys=True) + "\n")
    urls = "".join(f"<url><loc>{HOST}{p}</loc><lastmod>{lm[p]['date']}</lastmod></url>\n" for p in pages)
    (OUT / "sitemap.xml").write_text(f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n{urls}</urlset>\n')
    (OUT / "_headers").write_text(HEADERS)
    (OUT / f"{INDEXNOW}.txt").write_text(INDEXNOW)  # .github/workflows/indexnow.yml tells Bing & co. about changed pages
    (OUT / "robots.txt").write_text(f"User-agent: *\nAllow: /\n\nSitemap: {HOST}/sitemap.xml\n")
    llms = f"# {NAME}\n\n> Free, open-source file tools that run fully in the browser (no upload): convert and compress images, videos, audio and PDFs, record your voice. Also called {', '.join(ALSO)}. Formerly called Floppa Files.\n\n"
    for k, c in CATS.items():
        llms += f"## {c['name']}\n" + "".join(f"- [{t['h1']}]({HOST}{url(t)}): {t['short']}\n" for t in TOOLS if t["cat"] == k) + "\n"
    (OUT / "llms.txt").write_text(llms)
    print(f"built {len(pages)} pages")


if __name__ == "__main__":
    build()
