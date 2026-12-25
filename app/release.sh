#!/usr/bin/env bash
# Takes the two files that .github/workflows/app.yml built and tested (branch app-build) and makes the website with them.
# Usage: ./release.sh "what changed, in plain language"      Needs: Python with fonttools, brotli and Pillow.
set -euo pipefail
cd "$(dirname "$0")"
B=$(mktemp -d); trap 'rm -rf "$B"' EXIT
git clone -q --depth 1 -b app-build https://github.com/KianFloppa/floppa-files "$B"
git -C "$B" log -1 --format=%s
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
strings "$B/linux/FloppaFiles" | grep -c "$VER" >/dev/null || { echo "that build is not version $VER"; exit 1; }
cp "$B/windows/target/release/FloppaFiles.exe" site/FloppaFiles.exe
cp "$B/linux/FloppaFiles" site/floppa-files-linux-x86_64
python3 - "$VER" "${1:-}" "$(TZ=Europe/Berlin date +%F)" <<'PY'
import json, sys, os, hashlib
v, notes, date = sys.argv[1:4]
h = lambda f: hashlib.sha256(open("site/" + f, "rb").read()).hexdigest()
w, l = "FloppaFiles.exe", "floppa-files-linux-x86_64"
json.dump({"version": v, "notes": notes, "date": date, "windows": {"file": w, "sha256": h(w)}, "linux": {"file": l, "sha256": h(l)}},
          open("site/version.json", "w"), indent=2)
p = "site/changelog.json"
log = [e for e in (json.load(open(p)) if os.path.exists(p) else []) if e.get("version") != v]
log.insert(0, {"version": v, "date": date, "notes": notes})
json.dump(log, open(p, "w"), indent=1, ensure_ascii=False)
PY
python3 tools/build_site.py
