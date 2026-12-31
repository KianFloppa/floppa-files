#!/usr/bin/env python3
"""Draws the Floppa Converter icon (site/icon.png 128 px, site/favicon.png 48 px) and the share picture (site/assets/og.png 1200x630),
in the same layout as the Floppa StreamChat / Floppa Boost ones. Needs cairocffi and the site fonts installed as TTF."""
import math
import cairocffi as cairo

OR, OR2, BG, PAGE, TXT, MUT = (1, .624, .263), (1, .78, .55), (.102, .114, .129), (.137, .153, .176), (.925, .933, .941), (.639, .671, .706)


def rrect(c, x, y, w, h, r):
    c.new_sub_path()
    c.arc(x + w - r, y + r, r, -math.pi / 2, 0); c.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    c.arc(x + r, y + h - r, r, math.pi / 2, math.pi); c.arc(x + r, y + r, r, math.pi, 1.5 * math.pi); c.close_path()


def doc(c, x, y, w, h, fold, col, lines=True):
    # a page with a folded top right corner
    c.move_to(x + 6, y); c.line_to(x + w - fold, y); c.line_to(x + w, y + fold); c.line_to(x + w, y + h - 6)
    c.curve_to(x + w, y + h, x + w, y + h, x + w - 6, y + h); c.line_to(x + 6, y + h)
    c.curve_to(x, y + h, x, y + h, x, y + h - 6); c.line_to(x, y + 6); c.curve_to(x, y, x, y, x + 6, y); c.close_path()
    c.set_source_rgb(*col); c.fill()
    c.move_to(x + w - fold, y); c.line_to(x + w - fold, y + fold - 4); c.curve_to(x + w - fold, y + fold, x + w - fold, y + fold, x + w - fold + 4, y + fold); c.line_to(x + w, y + fold); c.close_path()
    c.set_source_rgba(0, 0, 0, .28); c.fill()
    if lines:
        c.set_source_rgba(.16, .08, .01, .75)
        for i, lw in enumerate((.62, .7, .48)):
            rrect(c, x + w * .16, y + h * (.42 + i * .16), w * lw, h * .07, h * .035); c.fill()


def arrow(c, x0, x1, y, w, head, col):
    # straight arrow from x0 to x1
    d = 1 if x1 > x0 else -1
    c.set_source_rgb(*col); c.set_line_width(w); c.set_line_cap(cairo.LINE_CAP_ROUND); c.set_line_join(cairo.LINE_JOIN_ROUND)
    c.move_to(x0, y); c.line_to(x1, y); c.stroke()
    c.move_to(x1 - d * head, y - head); c.line_to(x1, y); c.line_to(x1 - d * head, y + head); c.stroke()


def mark(c, s):
    # two arrows in opposite directions = convert (the file manager Floppa Files keeps the page icon)
    arrow(c, s * .22, s * .78, s * .37, s * .105, s * .15, OR)
    arrow(c, s * .78, s * .22, s * .65, s * .105, s * .15, OR2)


def icon(size, path):
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, size, size)
    c = cairo.Context(surf)
    rrect(c, 0, 0, size, size, size * .2); c.set_source_rgb(.09, .1, .114); c.fill()
    c.scale(size / 128, size / 128); mark(c, 128)
    surf.write_to_png(path)


def og(path):
    W, H = 1200, 630
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, W, H)
    c = cairo.Context(surf)
    c.set_source_rgb(*BG); c.paint()
    c.set_source_rgb(*OR); c.rectangle(0, 0, W, 8); c.fill()
    c.save(); c.translate(92, 104); c.scale(.62, .62); mark(c, 128); c.restore()
    c.select_font_face("Chakra Petch", 0, 1); c.set_font_size(64)
    c.move_to(198, 168); c.set_source_rgb(*TXT); c.show_text("FLOPPA ")
    c.set_source_rgb(*OR); c.show_text("CONVERTER")
    c.set_font_size(76); c.set_source_rgb(*TXT)
    c.move_to(80, 326); c.show_text("Convert, compress, record.")
    c.move_to(80, 412); c.show_text("Nothing gets uploaded.")
    c.select_font_face("Atkinson Hyperlegible", 0, 0); c.set_font_size(30); c.set_source_rgb(*MUT)
    c.move_to(80, 502); c.show_text("Images, videos, audio and PDFs. No ads, no account, free.")
    c.select_font_face("Atkinson Hyperlegible", 0, 1); c.set_source_rgb(*OR2)
    c.move_to(80, 552); c.show_text("floppaconverter.pages.dev")
    surf.write_to_png(path)


if __name__ == "__main__":
    icon(128, "site/icon.png"); icon(48, "site/favicon.png"); icon(512, "site/assets/icon-512.png"); og("site/assets/og.png")
    print("drew icon and share picture")
