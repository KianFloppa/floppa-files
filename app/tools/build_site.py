#!/usr/bin/env python3
"""Builds the Floppa Files website (https://floppafilemanager.pages.dev) into site/.

Same design system as the other KianFloppa tool sites. Version and patch notes come from site/version.json and
site/changelog.json (written by release.sh). Usage: python3 tools/build_site.py
"""
import datetime
import hashlib
import html
import io
import json
import pathlib
import zoneinfo

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "site"
SRC = ROOT / "tools" / "site"
HOST = "https://floppafilemanager.pages.dev"
PATREON = "https://www.patreon.com/c/kianfloppa"
IMPRINT = "https://mein.online-impressum.de/kianfloppa/"
CONTACT = "https://floppaland.com/contact/"
DISCORD = "https://discord.gg/eMkAEEGpPB"
GITHUB = "https://github.com/KianFloppa/floppa-files/tree/main/app"
ISSUES = "https://github.com/KianFloppa/floppa-files/issues"
TOOLS = "https://floppafiles.pages.dev/"
BING = "9A0A752A0233CA00ADC194C65C154B3F"  # same Bing Webmaster code on every KianFloppa site
INDEXNOW_KEY = "7c41e9d2a85b4f03b6d8e1f47a2c90b5"
GOOGLE_FILE = "googlee3e2342532254b80.html"  # same Google Search Console verification file as the other KianFloppa sites
EXE = "FloppaFiles.exe"
LIN = "floppa-files-linux-x86_64"
TODAY = datetime.datetime.now(zoneinfo.ZoneInfo("Europe/Berlin")).date()
MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]

e = html.escape


# Platform icons in the download buttons (2026-12-22, Kian's pick): Windows (Devicon, MIT), Tux (Simple Icons, CC0). Styled by svg.osi in site.css.
WIN_SVG = '<svg class="osi" viewBox="0 0 128 128" aria-hidden="true"><path d="M67.328 67.331h60.669V128H67.328zm-67.325 0h60.669V128H.003zM67.328 0h60.669v60.669H67.328zM.003 0h60.669v60.669H.003z"/></svg>'
TUX_SVG = '<svg class="osi" viewBox="0 0 24 24" aria-hidden="true"><path d="M12.504 0c-.155 0-.315.008-.48.021-4.226.333-3.105 4.807-3.17 6.298-.076 1.092-.3 1.953-1.05 3.02-.885 1.051-2.127 2.75-2.716 4.521-.278.832-.41 1.684-.287 2.489a.424.424 0 00-.11.135c-.26.268-.45.6-.663.839-.199.199-.485.267-.797.4-.313.136-.658.269-.864.68-.09.189-.136.394-.132.602 0 .199.027.4.055.536.058.399.116.728.04.97-.249.68-.28 1.145-.106 1.484.174.334.535.47.94.601.81.2 1.91.135 2.774.6.926.466 1.866.67 2.616.47.526-.116.97-.464 1.208-.946.587-.003 1.23-.269 2.26-.334.699-.058 1.574.267 2.577.2.025.134.063.198.114.333l.003.003c.391.778 1.113 1.132 1.884 1.071.771-.06 1.592-.536 2.257-1.306.631-.765 1.683-1.084 2.378-1.503.348-.199.629-.469.649-.853.023-.4-.2-.811-.714-1.376v-.097l-.003-.003c-.17-.2-.25-.535-.338-.926-.085-.401-.182-.786-.492-1.046h-.003c-.059-.054-.123-.067-.188-.135a.357.357 0 00-.19-.064c.431-1.278.264-2.55-.173-3.694-.533-1.41-1.465-2.638-2.175-3.483-.796-1.005-1.576-1.957-1.56-3.368.026-2.152.236-6.133-3.544-6.139zm.529 3.405h.013c.213 0 .396.062.584.198.19.135.33.332.438.533.105.259.158.459.166.724 0-.02.006-.04.006-.06v.105a.086.086 0 01-.004-.021l-.004-.024a1.807 1.807 0 01-.15.706.953.953 0 01-.213.335.71.71 0 00-.088-.042c-.104-.045-.198-.064-.284-.133a1.312 1.312 0 00-.22-.066c.05-.06.146-.133.183-.198.053-.128.082-.264.088-.402v-.02a1.21 1.21 0 00-.061-.4c-.045-.134-.101-.2-.183-.333-.084-.066-.167-.132-.267-.132h-.016c-.093 0-.176.03-.262.132a.8.8 0 00-.205.334 1.18 1.18 0 00-.09.4v.019c.002.089.008.179.02.267-.193-.067-.438-.135-.607-.202a1.635 1.635 0 01-.018-.2v-.02a1.772 1.772 0 01.15-.768c.082-.22.232-.406.43-.533a.985.985 0 01.594-.2zm-2.962.059h.036c.142 0 .27.048.399.135.146.129.264.288.344.465.09.199.14.4.153.667v.004c.007.134.006.2-.002.266v.08c-.03.007-.056.018-.083.024-.152.055-.274.135-.393.2.012-.09.013-.18.003-.267v-.015c-.012-.133-.04-.2-.082-.333a.613.613 0 00-.166-.267.248.248 0 00-.183-.064h-.021c-.071.006-.13.04-.186.132a.552.552 0 00-.12.27.944.944 0 00-.023.33v.015c.012.135.037.2.08.334.046.134.098.2.166.268.01.009.02.018.034.024-.07.057-.117.07-.176.136a.304.304 0 01-.131.068 2.62 2.62 0 01-.275-.402 1.772 1.772 0 01-.155-.667 1.759 1.759 0 01.08-.668 1.43 1.43 0 01.283-.535c.128-.133.26-.2.418-.2zm1.37 1.706c.332 0 .733.065 1.216.399.293.2.523.269 1.052.468h.003c.255.136.405.266.478.399v-.131a.571.571 0 01.016.47c-.123.31-.516.643-1.063.842v.002c-.268.135-.501.333-.775.465-.276.135-.588.292-1.012.267a1.139 1.139 0 01-.448-.067 3.566 3.566 0 01-.322-.198c-.195-.135-.363-.332-.612-.465v-.005h-.005c-.4-.246-.616-.512-.686-.71-.07-.268-.005-.47.193-.6.224-.135.38-.271.483-.336.104-.074.143-.102.176-.131h.002v-.003c.169-.202.436-.47.839-.601.139-.036.294-.065.466-.065zm2.8 2.142c.358 1.417 1.196 3.475 1.735 4.473.286.534.855 1.659 1.102 3.024.156-.005.33.018.513.064.646-1.671-.546-3.467-1.089-3.966-.22-.2-.232-.335-.123-.335.59.534 1.365 1.572 1.646 2.757.13.535.16 1.104.021 1.67.067.028.135.06.205.067 1.032.534 1.413.938 1.23 1.537v-.043c-.06-.003-.12 0-.18 0h-.016c.151-.467-.182-.825-1.065-1.224-.915-.4-1.646-.336-1.77.465-.008.043-.013.066-.018.135-.068.023-.139.053-.209.064-.43.268-.662.669-.793 1.187-.13.533-.17 1.156-.205 1.869v.003c-.02.334-.17.838-.319 1.35-1.5 1.072-3.58 1.538-5.348.334a2.645 2.645 0 00-.402-.533 1.45 1.45 0 00-.275-.333c.182 0 .338-.03.465-.067a.615.615 0 00.314-.334c.108-.267 0-.697-.345-1.163-.345-.467-.931-.995-1.788-1.521-.63-.4-.986-.87-1.15-1.396-.165-.534-.143-1.085-.015-1.645.245-1.07.873-2.11 1.274-2.763.107-.065.037.135-.408.974-.396.751-1.14 2.497-.122 3.854a8.123 8.123 0 01.647-2.876c.564-1.278 1.743-3.504 1.836-5.268.048.036.217.135.289.202.218.133.38.333.59.465.21.201.477.335.876.335.039.003.075.006.11.006.412 0 .73-.134.997-.268.29-.134.52-.334.74-.4h.005c.467-.135.835-.402 1.044-.7zm2.185 8.958c.037.6.343 1.245.882 1.377.588.134 1.434-.333 1.791-.765l.211-.01c.315-.007.577.01.847.268l.003.003c.208.199.305.53.391.876.085.4.154.78.409 1.066.486.527.645.906.636 1.14l.003-.007v.018l-.003-.012c-.015.262-.185.396-.498.595-.63.401-1.746.712-2.457 1.57-.618.737-1.37 1.14-2.036 1.191-.664.053-1.237-.2-1.574-.898l-.005-.003c-.21-.4-.12-1.025.056-1.69.176-.668.428-1.344.463-1.897.037-.714.076-1.335.195-1.814.12-.465.308-.797.641-.984l.045-.022zm-10.814.049h.01c.053 0 .105.005.157.014.376.055.706.333 1.023.752l.91 1.664.003.003c.243.533.754 1.064 1.189 1.637.434.598.77 1.131.729 1.57v.006c-.057.744-.48 1.148-1.125 1.294-.645.135-1.52.002-2.395-.464-.968-.536-2.118-.469-2.857-.602-.369-.066-.61-.2-.723-.4-.11-.2-.113-.602.123-1.23v-.004l.002-.003c.117-.334.03-.752-.027-1.118-.055-.401-.083-.71.043-.94.16-.334.396-.4.69-.533.294-.135.64-.202.915-.47h.002v-.002c.256-.268.445-.601.668-.838.19-.201.38-.336.663-.336zm7.159-9.074c-.435.201-.945.535-1.488.535-.542 0-.97-.267-1.28-.466-.154-.134-.28-.268-.373-.335-.164-.134-.144-.333-.074-.333.109.016.129.134.199.2.096.066.215.2.36.333.292.2.68.467 1.167.467.485 0 1.053-.267 1.398-.466.195-.135.445-.334.648-.467.156-.136.149-.267.279-.267.128.016.034.134-.147.332a8.097 8.097 0 01-.69.468zm-1.082-1.583V5.64c-.006-.02.013-.042.029-.05.074-.043.18-.027.26.004.063 0 .16.067.15.135-.006.049-.085.066-.135.066-.055 0-.092-.043-.141-.068-.052-.018-.146-.008-.163-.065zm-.551 0c-.02.058-.113.049-.166.066-.047.025-.086.068-.14.068-.05 0-.13-.02-.136-.068-.01-.066.088-.133.15-.133.08-.031.184-.047.259-.005.019.009.036.03.03.05v.02h.003z"/></svg>'

def nice_date(iso):
    y, m, d = (int(x) for x in iso.split("-"))
    return f"{d} {MONTHS[m - 1]} {y}"


VERSION = json.loads((OUT / "version.json").read_text(encoding="utf-8"))
LOG = json.loads((OUT / "changelog.json").read_text(encoding="utf-8"))
VER = VERSION["version"]
UPDATED = nice_date(VERSION.get("date") or LOG[0]["date"])


def mb(name):
    return f"{(OUT / name).stat().st_size / 1_000_000:.1f} MB"


SIZE = mb(EXE)
LSIZE = mb(LIN)


# copy the shared assets first: page templates below hash them for cache busting
(OUT / "assets").mkdir(parents=True, exist_ok=True)
for _f in ("site.css", "kf-footer.css", "kf-footer.js"):
    (OUT / "assets" / _f).write_text((SRC / _f).read_text(encoding="utf-8"), encoding="utf-8")


def asset_v(name):
    return hashlib.sha256((OUT / "assets" / name).read_bytes()).hexdigest()[:10]


# ---------------------------------------------------------------- page frame

NAV = [("/features/", "Features"), ("/shortcuts/", "Shortcuts"), ("/patch-notes/", "Patch notes")]


def header(path):
    links = "".join(f'<a href="{h}"{" aria-current=\"page\"" if path == h else ""}>{t}</a>' for h, t in NAV)
    dl_cur = ' aria-current="page"' if path == "/download/" else ""
    return f"""<header class="top"><div class="wrap">
<a class="brand" href="/"><img src="/icon.png?v=2" alt="" width="32" height="32"><span>FLOPPA FILES</span></a>
<nav aria-label="Main">{links}</nav>
<a class="top-dl" href="/download/"{dl_cur}>Download</a>
</div></header>"""


FOOTER = f"""<footer class="foot"><div class="wrap">
<div id="kf-footer" data-by="Made by" data-links="Legal imprint|{IMPRINT};Privacy|/privacy/;Terms|/legal/;Source code|{GITHUB}" data-note="Only official download: floppafilemanager.pages.dev. Not affiliated with Microsoft. Windows is a trademark of Microsoft Corporation."></div>
</div></footer>
<script src="/assets/kf-footer.js?v={asset_v('kf-footer.js')}" defer></script>
<script src="/now/count.js" defer></script>"""


def breadcrumbs(path, name):
    return {"@context": "https://schema.org", "@type": "BreadcrumbList", "itemListElement": [
        {"@type": "ListItem", "position": 1, "name": "Floppa Files", "item": HOST + "/"},
        {"@type": "ListItem", "position": 2, "name": name, "item": HOST + path}]}


PAGES = {}


def page(path, title, desc, main, crumb=None, ld=None, noindex=False, extra_head=""):
    assert len(title) <= 70, title
    assert 50 <= len(desc) <= 160, (path, len(desc))
    canonical = HOST + path
    lds = list(ld or [])
    if crumb:
        lds.append(breadcrumbs(path, crumb))
    ld_html = "".join(f'<script type="application/ld+json">{json.dumps(x, ensure_ascii=False)}</script>\n' for x in lds)
    robots = '<meta name="robots" content="noindex">\n' if noindex else ""
    PAGES[path] = f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{e(title)}</title>
<meta name="description" content="{e(desc)}">
{robots}<link rel="canonical" href="{canonical}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Floppa Files">
<meta property="og:title" content="{e(title)}">
<meta property="og:description" content="{e(desc)}">
<meta property="og:url" content="{canonical}">
<meta property="og:image" content="{HOST}/assets/og.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="Floppa Files for Windows and Linux">
<meta name="twitter:card" content="summary_large_image">
<meta name="theme-color" content="#000000">
<link rel="icon" type="image/png" href="/favicon.png?v=2">
<link rel="preload" href="/fonts/chakra-petch-latin-700-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/fonts/atkinson-hyperlegible-latin-400-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/assets/site.css?v={asset_v('site.css')}">
<link rel="stylesheet" href="/assets/kf-footer.css?v={asset_v('kf-footer.css')}">
{extra_head}{ld_html}</head>
<body>
<a class="skip" href="#main">Skip to content</a>
{header(path)}
<main id="main">
{main}
</main>
{FOOTER}
</body>
</html>
"""


# ---------------------------------------------------------------- pages

GH_SVG = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z"/></svg>'
AUTHOR = {"@type": "Person", "name": "KianFloppa", "url": "https://kianfloppa.pages.dev/"}
NAME = "Floppa Files"
SHORT = "Floppa Files: a free, open-source file manager for Windows 11 and Linux, written in Rust. Tabs, previews, zip built in, true black."
APP_LD = {"@context": "https://schema.org", "@type": "SoftwareApplication", "name": NAME, "description": SHORT,
          "applicationCategory": "UtilitiesApplication", "operatingSystem": "Windows 11, Windows 10, Linux", "softwareVersion": VER,
          "isAccessibleForFree": True, "license": "https://opensource.org/license/mit", "sameAs": [GITHUB],
          "offers": {"@type": "Offer", "price": "0", "priceCurrency": "EUR"}, "author": AUTHOR, "url": HOST + "/"}
SHOTS = ""
if (OUT / "assets/grid.png").exists():
    SHOTS = '<img class="shot wide" src="/assets/grid.png" width="1180" height="740" alt="Floppa Files showing a folder with pictures, a video and documents">'


def ticks(rows):
    return '<ul class="ticks">' + "".join(f"<li><b>{a}</b><span>{b}</span></li>" for a, b in rows) + "</ul>"


FEATURES = [
    ("Tabs", "Several folders in one window. Drag files onto a tab to put them there."),
    ("Two folders side by side", "F3 splits the window. Drag files from one side to the other."),
    ("Previews", "Pictures and videos show what is inside, from small to very large (Ctrl and the mouse wheel)."),
    ("Search that starts when you type", "Just type. It looks in this folder and in everything below it."),
    ("Search by kind, size and date", "The funnel next to the search finds videos over 1 GB or files from today, and looks inside text and Office files."),
    ("Preview", "Alt+P shows the selected picture or the first lines of a text, large, next to the list."),
    ("Network drives and phones on Linux", "Connect to a NAS, a shared Windows folder, SSH, FTP or WebDAV; the drive stays in the list on the left. Phones connected by cable show up there too. On Windows, shared folders work like any folder."),
    ("Zip built in", "Open a zip file like a folder and take out what you need, put files in or delete them. Unpack zip, 7z, rar and tar files, also with a password, and make new zip files."),
    ("Safe copying", "Speed and time left, and Stop at any moment. A half copied file never takes the real name, and nothing is replaced without asking."),
    ("Rename many at once", "Select them, press F2, type one name: Clip 1, Clip 2, Clip 3."),
    ("Undo", "Ctrl+Z takes back moving, renaming, copying and deleting to the trash. Ctrl+Y does it again."),
    ("Drag and drop", "Into other programs and back, also on Linux with Wayland."),
    ("Your drives", "How full each one is, and one click before you unplug a USB stick."),
    ("Rests when you do", "While nothing happens it uses no processor time at all."),
]


def home():
    main = f"""<div class="wrap narrow prose">
<h1>One file manager. Windows and Linux.</h1>
<p class="lede">Fast, simple and true black, and the same on both systems. Free, open source, written in Rust.</p>
<p><a class="btn-dl" href="/download/">Download for free</a> <a class="btn-src" href="{GITHUB}" rel="noopener">{GH_SVG}Source code</a></p>
<p class="meta">Version {VER}, updated {UPDATED}. An early first version.</p>
{SHOTS}
<h2>What it does</h2>
{ticks(FEATURES)}
<p>Looking for the tools that compress and convert files in your browser? They are at <a href="{TOOLS}" rel="noopener">floppafiles.pages.dev</a>.</p>
</div>
<div class="wrap"><div class="support">
<p><b>Free, no ads, no account.</b> Made by KianFloppa. Support on Patreon means more time for Floppa Files and other game projects and content.</p>
<a class="btn-line" href="{PATREON}" rel="noopener">Support on Patreon</a>
</div></div>"""
    page("/", "Floppa Files: free file manager for Windows and Linux", SHORT, main, ld=[APP_LD])


def download():
    main = f"""<div class="wrap narrow prose">
<h1>Download</h1>
<p class="lede">Version {VER}, updated {UPDATED}. One file, no installer. It tells you when there is a new version.</p>
<div class="os">
<div class="dl-card"><h2>Windows</h2><a class="btn-dl" href="/{EXE}" download>{WIN_SVG}Download for Windows</a><p class="meta">{EXE}, {SIZE}. 64-bit.</p></div>
<div class="dl-card"><h2>Linux</h2><a class="btn-dl" href="/{LIN}" download>{TUX_SVG}Download for Linux</a><p class="meta">{LIN}, {LSIZE}. 64-bit. Run <code>chmod +x {LIN}</code> first.</p></div>
</div>
<div class="warn"><h2>Windows may warn you once</h2><p>The app is new and not code-signed. In the SmartScreen window choose <b>More info</b>, then <b>Run anyway</b>.</p></div>
<h2>Check your file (SHA-256)</h2>
<p>Windows: <code class="hash">{VERSION["windows"]["sha256"]}</code></p>
<p>Linux: <code class="hash">{VERSION["linux"]["sha256"]}</code></p>
</div>"""
    page("/download/", "Download – Floppa Files", "Download Floppa Files free for Windows or Linux: one file, no installer, with checksums to verify it.", main, crumb="Download")


def features():
    main = f"""<div class="wrap narrow prose"><h1>Features</h1>
{ticks(FEATURES)}
<h2>Two folders</h2>
<img class="shot wide" src="/assets/two.png" width="1180" height="740" loading="lazy" alt="Floppa Files with two folders side by side">
<h2>List view</h2>
<img class="shot wide" src="/assets/list.png" width="1180" height="740" loading="lazy" alt="Floppa Files in list view with date, kind and size">
<h2>Not in this version yet</h2>
{ticks([("Phones on Windows", "Phones connected by cable don't show up there yet. On Linux they do."), ("Looking into 7z and rar files", "They are unpacked as a whole. Zip files open like folders.")])}
</div>"""
    page("/features/", "Features – Floppa Files", "What Floppa Files does on Windows and Linux, and what the first version does not have yet.", main, crumb="Features")


KEYS = [("Just type", "Search"), ("Enter", "Open"), ("Backspace", "Up one folder"), ("Alt+Left, Alt+Right", "Back and forward (also the side buttons of your mouse)"),
        ("F2", "Rename, also several at once"), ("Delete", "Move to trash"), ("Shift+Delete", "Delete for good"), ("Ctrl+Z", "Undo"), ("Ctrl+Y", "Do it again"), ("Ctrl+Shift+T", "Bring back the closed tab"), ("Ctrl+C, Ctrl+X, Ctrl+V", "Copy, cut, paste. A copied picture becomes a file."),
        ("Ctrl+Shift+N", "New folder"), ("Ctrl+T, Ctrl+W, Ctrl+Tab", "New tab, close tab, next tab"), ("F3", "Two folders side by side, or one again"), ("Alt+P", "Preview of the selected file"), ("Tab", "The other side"), ("Ctrl+L", "Type a path"), ("Ctrl+H", "Show hidden files"),
        ("Ctrl+1, Ctrl+2", "Pictures or list"), ("Ctrl and mouse wheel", "Bigger or smaller"), ("Middle click", "Open a folder in a new tab"), ("Alt+Enter", "Properties")]


def shortcuts():
    page("/shortcuts/", "Keyboard shortcuts – Floppa Files", "All keyboard and mouse shortcuts of Floppa Files on Windows and Linux: search, tabs, copy, undo and more.",
         f'<div class="wrap narrow prose"><h1>Shortcuts</h1>{ticks(KEYS)}</div>', crumb="Shortcuts")


def patch_notes():
    items = "".join(f'<li><div class="ver">Version {e(x["version"])}<small>{nice_date(x["date"])}</small></div><p>{e(x["notes"])}</p></li>' for x in LOG)
    page("/patch-notes/", "Patch notes – Floppa Files", "Every Floppa Files version in plain language, with the newest version listed first.",
         f'<div class="wrap narrow"><h1>Patch notes</h1><ul class="notes">{items}</ul></div>', crumb="Patch notes")


def privacy():
    main = f"""<div class="wrap narrow prose"><h1>Privacy</h1>
<h2>The app</h2><p>It shows and changes the files you tell it to. It stores its settings on your computer, and on Linux small previews in the folder all programs share for that. It connects to network drives only when you enter their address, and hands passwords to your system's password store only if you tick that. Apart from that it goes online for one thing: once a day it asks this website if there is a newer version (also when you click Check for updates), and downloads it only when you click Update. You can switch that off in its menu. On FloppaOS the system updates it, so it only asks when you click Check for updates.</p>
<h2>This website</h2><p>No cookies, no ads. Cloudflare Pages hosts it and processes your IP address to deliver the pages (<a href="https://www.cloudflare.com/privacypolicy/" rel="noopener">Cloudflare privacy policy</a>).</p>
<p>Live visitor counter: while a page is open, it keeps a connection to our counter, which holds your country (as Cloudflare reports it) and the page you are on, only in memory. To count each device once per day, a one-way code is made from your IP address, your browser name and a random value that changes every day; the codes are deleted every day at midnight UTC. Kept are only totals: visits per country and day for 30 days, and the most people online at once. No IP address, cookie or identifier is stored. Legal basis: Art. 6(1)(f) GDPR (visitor statistics without personal profiles); you can object under Art. 21 GDPR.</p>
<p>Responsible: KianFloppa, see the <a href="{IMPRINT}" rel="noopener">legal imprint</a>.</p></div>"""
    page("/privacy/", "Privacy policy – Floppa Files", "Privacy policy of Floppa Files and its website: no cookies, no tracking, and the app only looks for updates.", main, crumb="Privacy")


def legal():
    main = f"""<div class="wrap narrow prose"><h1>Terms and legal</h1>
<h2>Legal imprint</h2><p><a href="{IMPRINT}" rel="noopener">{IMPRINT}</a></p>
<h2>License</h2><p>Free and open source under the <a href="https://github.com/KianFloppa/floppa-files/blob/main/LICENSE" rel="noopener">MIT license</a>.</p>
<h2>Use</h2><p>Deleting for good can't be undone, so keep backups of what matters. The app is given away for free; liability is limited as far as the law allows (intent and gross negligence, &sect; 521 BGB).</p>
<h2>Trademarks</h2><p>Not affiliated with Microsoft. Windows is a trademark of Microsoft Corporation. Linux is a trademark of Linus Torvalds.</p></div>"""
    page("/legal/", "Terms – Floppa Files", "Legal imprint, license, terms of use and trademark notes for Floppa Files on Windows and Linux.", main, crumb="Terms")


def contact():
    main = f"""<div class="wrap narrow prose"><h1>Contact</h1>
{ticks([("Bugs and ideas", f'<a href="{ISSUES}" rel="noopener">GitHub issues</a> or the <a href="{DISCORD}" rel="noopener">Floppa Discord</a>.'), ("Email and business", f'The <a href="{CONTACT}" rel="noopener">contact page</a>.')])}</div>"""
    page("/contact/", "Contact – Floppa Files", "How to reach KianFloppa about Floppa Files: GitHub issues, the Floppa Discord and the contact page.", main, crumb="Contact")


def not_found():
    page("/404/", "Page not found – Floppa Files", "This page of the Floppa Files website does not exist. Go to the home page or download.",
         '<div class="wrap narrow prose"><h1>Page not found</h1><p><a class="btn-dl" href="/download/">Download Floppa Files</a></p></div>', noindex=True)


def icons():
    from PIL import Image
    src = Image.open(ROOT / "assets" / "icon256.png").convert("RGBA")
    for name, size in (("icon.png", 128), ("favicon.png", 48)):
        buf = io.BytesIO()
        src.resize((size, size), Image.LANCZOS).save(buf, "PNG")
        write(name, buf.getvalue())


def og_image():
    from fontTools.ttLib import TTFont
    from PIL import Image, ImageDraw, ImageFont

    def font(name, size):
        f = TTFont(str(OUT / "fonts" / name))
        f.flavor = None
        b = io.BytesIO()
        f.save(b)
        b.seek(0)
        return ImageFont.truetype(b, size)
    img = Image.new("RGB", (1200, 630), "#000000")
    d = ImageDraw.Draw(img)
    d.rectangle([0, 0, 1200, 8], fill="#e06c4c")
    big = font("chakra-petch-latin-700-normal.woff2", 76)
    d.text((80, 220), "FLOPPA", font=big, fill="#eceef0")
    d.text((80, 306), "FILES", font=big, fill="#eceef0")
    d.text((80, 440), "Free file manager. Windows and Linux.", font=font("atkinson-hyperlegible-latin-400-normal.woff2", 34), fill="#a3abb4")
    icon = Image.open(ROOT / "assets" / "icon256.png").convert("RGBA")
    img.paste(icon, (860, 190), icon)
    buf = io.BytesIO()
    img.save(buf, "PNG")
    write("assets/og.png", buf.getvalue())


def write(rel, data):
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    b = data.encode("utf-8") if isinstance(data, str) else data
    if not p.exists() or p.read_bytes() != b:
        p.write_bytes(b)


HEADERS = f"""# Security headers (same rules as the other KianFloppa sites: SECURITY.md in floppatreasure-site).
# The only script is the shared footer, so script-src stays 'self' only.
/*
  Strict-Transport-Security: max-age=31536000; includeSubDomains
  Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-src 'none'; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'; upgrade-insecure-requests
  X-Frame-Options: SAMEORIGIN
  X-Content-Type-Options: nosniff
  Referrer-Policy: strict-origin-when-cross-origin
  Permissions-Policy: camera=(), microphone=(), geolocation=(), payment=(), usb=(), serial=(), bluetooth=(), interest-cohort=(), browsing-topics=()
  Cross-Origin-Opener-Policy: same-origin-allow-popups
  X-Permitted-Cross-Domain-Policies: none

/version.json
  Cache-Control: no-cache, no-store, must-revalidate
  Access-Control-Allow-Origin: *
/{EXE}
  Cache-Control: no-cache
  Content-Type: application/vnd.microsoft.portable-executable
/{LIN}
  Cache-Control: no-cache
  Content-Type: application/octet-stream
  Content-Disposition: attachment; filename="{LIN}"
"""


def sitemap_and_more():
    lm_path = ROOT / "tools" / "site_lastmod.json"
    lm = json.loads(lm_path.read_text()) if lm_path.exists() else {}
    urls = []
    for path, htm in sorted(PAGES.items()):
        if path == "/404/":
            continue
        h = hashlib.sha256(htm.encode()).hexdigest()
        old = lm.get(path) or {}
        if old.get("hash") != h:
            lm[path] = {"hash": h, "date": TODAY.isoformat()}
        urls.append(f"<url><loc>{HOST}{path}</loc><lastmod>{lm[path]['date']}</lastmod></url>")
    lm_path.write_text(json.dumps(lm, indent=1, sort_keys=True) + "\n")
    write("sitemap.xml", '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' + "\n".join(urls) + "\n</urlset>\n")
    write("robots.txt", f"User-agent: *\nAllow: /\nDisallow: /api/\n\nSitemap: {HOST}/sitemap.xml\n")
    write(INDEXNOW_KEY + ".txt", INDEXNOW_KEY)
    write(GOOGLE_FILE, "google-site-verification: " + GOOGLE_FILE)
    write("llms.txt", f"# Floppa Files\n\n> {SHORT}\n\nVersion {VER}, updated {UPDATED}. Free and open source (MIT). Windows 10 and 11, and Linux.\n\n"
          f"- [Download]({HOST}/download/)\n- [Features]({HOST}/features/)\n- [Shortcuts]({HOST}/shortcuts/)\n- [Patch notes]({HOST}/patch-notes/)\n- [Privacy policy]({HOST}/privacy/)\n- [Source code]({GITHUB})\n")
    write(".well-known/security.txt", f"Contact: {CONTACT}\nExpires: {(TODAY + datetime.timedelta(days=365)).isoformat()}T00:00:00.000Z\nPreferred-Languages: en, de\nCanonical: {HOST}/.well-known/security.txt\n")
    write("_headers", HEADERS)


def main():
    (OUT / "assets").mkdir(parents=True, exist_ok=True)
    write("assets/site.css", (SRC / "site.css").read_text(encoding="utf-8"))
    for f in ("kf-footer.css", "kf-footer.js"):
        write("assets/" + f, (SRC / f).read_text(encoding="utf-8"))
    icons()
    og_image()
    home(); download(); features(); shortcuts(); patch_notes(); privacy(); legal(); contact(); not_found()
    for path, htm in PAGES.items():
        write("404.html" if path == "/404/" else (path.strip("/") + "/index.html" if path != "/" else "index.html"), htm)
    sitemap_and_more()
    print(f"site: {len(PAGES)} pages, version {VER}, Windows {SIZE}, Linux {LSIZE}")


if __name__ == "__main__":
    main()
