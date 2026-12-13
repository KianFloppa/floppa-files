#!/usr/bin/env python3
"""Local test server for site/ that also sends the security headers from site/_headers (the /* block), like Cloudflare Pages."""
import http.server, functools, pathlib, sys
SITE = pathlib.Path(__file__).resolve().parent.parent / "site"
hdrs = []
block = False
for line in (SITE / "_headers").read_text().splitlines():
    if line.startswith("/"): block = line.strip() == "/*"; continue
    if block and line.startswith("  ") and ":" in line: k, v = line.strip().split(":", 1); hdrs.append((k, v.strip()))
class H(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        for k, v in hdrs: self.send_header(k, v)
        super().end_headers()
    def log_message(self, *a): pass
H.extensions_map[".mjs"] = "text/javascript"; H.extensions_map[".wasm"] = "application/wasm"
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 8787), functools.partial(H, directory=str(SITE))).serve_forever()
