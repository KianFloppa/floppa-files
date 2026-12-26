//! All pictures of the window, drawn from lines and shapes: sharp at every size and the same on Windows and Linux.

use crate::fsx::{ext, Entry, Kind};
use eframe::egui::{epaint::PathShape, pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

pub const ACCENT: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x4C);
pub const GREEN: Color32 = Color32::from_rgb(0x6E, 0xC8, 0x78);

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Home,
    Desktop,
    Download,
    Document,
    Picture,
    Video,
    Music,
    Games,
    Pin,
    Trash,
    Drive,
    Stick,
    Phone,
    Net,
    Eject,
    Back,
    Forward,
    Up,
    Close,
    Plus,
    Grid,
    List,
    NewFolder,
    More,
    Filter,
}

/// A 16 point line drawing around `c`.
pub fn glyph(p: &Painter, g: Glyph, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5, col);
    let at = |x: f32, y: f32| c + vec2(x, y);
    let path = |pts: &[(f32, f32)], closed: bool| {
        let v: Vec<Pos2> = pts.iter().map(|q| at(q.0, q.1)).collect();
        p.add(Shape::Path(PathShape { points: v, closed, fill: Color32::TRANSPARENT, stroke: s.into() }));
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], s);
    };
    let rect = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        p.rect_stroke(Rect::from_min_size(at(x, y), vec2(w, h)), r, s, StrokeKind::Middle);
    };
    match g {
        Glyph::Filter => path(&[(-7.0, -6.0), (7.0, -6.0), (1.8, 0.5), (1.8, 6.5), (-1.8, 4.5), (-1.8, 0.5)], true),
        Glyph::Home => {
            path(&[(-7.5, 0.0), (0.0, -7.0), (7.5, 0.0)], false);
            path(&[(-5.5, -1.5), (-5.5, 6.5), (5.5, 6.5), (5.5, -1.5)], false);
        }
        Glyph::Desktop => {
            rect(-7.5, -6.0, 15.0, 10.0, 1.5);
            line((-3.5, 7.0), (3.5, 7.0));
        }
        Glyph::Download => {
            line((0.0, -7.0), (0.0, 2.5));
            path(&[(-4.0, -1.0), (0.0, 3.0), (4.0, -1.0)], false);
            path(&[(-6.5, 3.5), (-6.5, 6.5), (6.5, 6.5), (6.5, 3.5)], false);
        }
        Glyph::Document => {
            path(&[(-5.0, -7.0), (2.0, -7.0), (5.5, -3.5), (5.5, 7.0), (-5.0, 7.0)], true);
            line((-2.0, 0.0), (2.5, 0.0));
            line((-2.0, 3.0), (2.5, 3.0));
        }
        Glyph::Picture => {
            rect(-7.5, -6.0, 15.0, 12.0, 1.5);
            p.circle_stroke(at(-3.2, -2.0), 1.5, s);
            path(&[(-7.0, 4.5), (-1.0, 0.5), (1.5, 2.5), (4.0, -0.5), (7.0, 3.0)], false);
        }
        Glyph::Video => {
            rect(-7.5, -5.5, 15.0, 11.0, 2.0);
            path(&[(-2.0, -2.8), (3.0, 0.0), (-2.0, 2.8)], true);
        }
        Glyph::Music => {
            path(&[(-3.0, 5.0), (-3.0, -5.5), (5.5, -7.0), (5.5, 3.5)], false);
            p.circle_stroke(at(-5.0, 5.0), 2.0, s);
            p.circle_stroke(at(3.5, 3.5), 2.0, s);
        }
        Glyph::Games => {
            rect(-8.0, -4.5, 16.0, 9.5, 4.5);
            line((-4.5, -1.8), (-4.5, 2.2));
            line((-6.5, 0.2), (-2.5, 0.2));
            p.circle_filled(at(3.0, 1.5), 1.1, col);
            p.circle_filled(at(5.2, -1.0), 1.1, col);
        }
        Glyph::Pin => {
            path(&[(-7.0, -5.0), (-2.0, -5.0), (0.0, -3.0), (7.0, -3.0), (7.0, 6.0), (-7.0, 6.0)], true);
        }
        Glyph::Trash => {
            line((-6.5, -4.5), (6.5, -4.5));
            path(&[(-2.5, -4.5), (-2.5, -7.0), (2.5, -7.0), (2.5, -4.5)], false);
            path(&[(-5.0, -4.5), (-4.0, 7.0), (4.0, 7.0), (5.0, -4.5)], false);
        }
        Glyph::Drive => {
            rect(-7.5, -5.0, 15.0, 10.0, 2.0);
            line((-7.0, 1.0), (7.0, 1.0));
            p.circle_filled(at(4.2, 3.1), 1.0, col);
        }
        Glyph::Stick => {
            rect(-3.5, -2.5, 7.0, 9.5, 1.5);
            rect(-2.0, -7.0, 4.0, 4.5, 0.5);
        }
        Glyph::Phone => {
            rect(-4.0, -7.0, 8.0, 14.0, 1.5);
            line((-1.0, 4.5), (1.0, 4.5));
        }
        Glyph::Net => {
            rect(-4.5, -6.5, 9.0, 6.0, 1.0);
            line((0.0, -0.5), (0.0, 4.5));
            line((-6.5, 4.5), (6.5, 4.5));
        }
        Glyph::Eject => {
            path(&[(-5.0, 1.0), (0.0, -5.0), (5.0, 1.0)], true);
            line((-5.0, 4.5), (5.0, 4.5));
        }
        Glyph::Back => path(&[(2.5, -5.5), (-3.0, 0.0), (2.5, 5.5)], false),
        Glyph::Forward => path(&[(-2.5, -5.5), (3.0, 0.0), (-2.5, 5.5)], false),
        Glyph::Up => {
            line((0.0, 6.0), (0.0, -5.0));
            path(&[(-4.5, -1.0), (0.0, -5.5), (4.5, -1.0)], false);
        }
        Glyph::Close => {
            line((-3.5, -3.5), (3.5, 3.5));
            line((3.5, -3.5), (-3.5, 3.5));
        }
        Glyph::Plus => {
            line((0.0, -5.0), (0.0, 5.0));
            line((-5.0, 0.0), (5.0, 0.0));
        }
        Glyph::Grid => {
            for (x, y) in [(-6.5, -6.5), (1.0, -6.5), (-6.5, 1.0), (1.0, 1.0)] {
                rect(x, y, 5.5, 5.5, 1.0);
            }
        }
        Glyph::List => {
            for y in [-5.0, 0.0, 5.0] {
                p.circle_filled(at(-6.0, y), 1.0, col);
                line((-3.0, y), (7.0, y));
            }
        }
        Glyph::NewFolder => {
            path(&[(-7.5, -5.5), (-2.5, -5.5), (-0.5, -3.5), (7.5, -3.5), (7.5, 6.0), (-7.5, 6.0)], true);
            line((0.0, -1.0), (0.0, 4.0));
            line((-2.5, 1.5), (2.5, 1.5));
        }
        Glyph::More => {
            for x in [-5.0, 0.0, 5.0] {
                p.circle_filled(at(x, 0.0), 1.3, col);
            }
        }
    }
}

fn shade(c: Color32, by: f32) -> Color32 {
    let f = |v: u8| (v as f32 * by).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

pub fn kind_color(k: Kind) -> Color32 {
    match k {
        Kind::Folder => ACCENT,
        Kind::Picture => Color32::from_rgb(0x3D, 0xB8, 0x8C),
        Kind::Video => Color32::from_rgb(0x9A, 0x6B, 0xE8),
        Kind::Music => Color32::from_rgb(0xE8, 0x5D, 0x9C),
        Kind::Text => Color32::from_rgb(0x8A, 0x93, 0xA3),
        Kind::Document => Color32::from_rgb(0x4C, 0x8D, 0xE8),
        Kind::Packed => Color32::from_rgb(0xD9, 0xA4, 0x41),
        Kind::Program => Color32::from_rgb(0x4F, 0xB3, 0xD9),
        Kind::Other => Color32::from_rgb(0x6E, 0x6E, 0x78),
    }
}

/// The picture of a file or folder, filling `r`. `faint` for hidden and cut ones.
pub fn entry(p: &Painter, e: &Entry, r: Rect, faint: bool) {
    let p = &{
        let mut q = p.clone();
        if faint {
            q.set_opacity(0.45);
        }
        q
    };
    let s = r.width().min(r.height());
    let r = Rect::from_center_size(r.center(), vec2(s, s));
    let q = |x: f32, y: f32| pos2(r.left() + x * s, r.top() + y * s);
    let col = kind_color(e.kind);
    if e.dir {
        let round = (s * 0.06).min(10.0);
        // the back with its tab, then the front, a little lighter
        p.rect_filled(Rect::from_min_max(q(0.08, 0.17), q(0.50, 0.45)), round, shade(col, 0.68));
        p.rect_filled(Rect::from_min_max(q(0.08, 0.25), q(0.92, 0.60)), round, shade(col, 0.68));
        p.rect_filled(Rect::from_min_max(q(0.08, 0.34), q(0.92, 0.84)), round, col);
        if s >= 40.0 {
            p.line_segment([q(0.13, 0.355), q(0.87, 0.355)], Stroke::new((s * 0.012).max(1.0), shade(col, 1.2)));
        }
    } else {
        let cut = 0.20;
        let page = [q(0.20, 0.06), q(0.80 - cut, 0.06), q(0.80, 0.06 + cut), q(0.80, 0.94), q(0.20, 0.94)];
        p.add(Shape::convex_polygon(page.to_vec(), Color32::from_rgb(0x26, 0x26, 0x2C), Stroke::new((s * 0.015).max(1.0), Color32::from_rgb(0x4A, 0x4A, 0x54))));
        p.add(Shape::convex_polygon(vec![q(0.80 - cut, 0.06), q(0.80, 0.06 + cut), q(0.80 - cut, 0.06 + cut)], Color32::from_rgb(0x4A, 0x4A, 0x54), Stroke::NONE));
        let label = ext(&e.name).to_uppercase();
        let band = Rect::from_min_max(q(0.20, 0.58), q(0.80, 0.80));
        if s >= 40.0 {
            p.rect_filled(band, 0.0, col);
            if !label.is_empty() && label.len() <= 5 {
                let size = s * if label.len() > 4 { 0.13 } else { 0.16 };
                p.text(band.center(), Align2::CENTER_CENTER, label, FontId::proportional(size), Color32::WHITE);
            }
        } else {
            p.rect_filled(Rect::from_min_max(q(0.20, 0.55), q(0.80, 0.78)), 0.0, col);
        }
    }
    if e.link {
        let b = Rect::from_min_size(q(0.08, 0.66), vec2(s * 0.26, s * 0.26));
        p.rect_filled(b, s * 0.03, Color32::from_rgb(0xE8, 0xE8, 0xE8));
        let w = Stroke::new((s * 0.03).max(1.0), Color32::BLACK);
        let (a, z) = (b.left_bottom() + vec2(b.width() * 0.25, -b.height() * 0.25), b.right_top() + vec2(-b.width() * 0.25, b.height() * 0.25));
        p.line_segment([a, z], w);
        p.line_segment([z, z + vec2(-b.width() * 0.35, 0.0)], w);
        p.line_segment([z, z + vec2(0.0, b.height() * 0.35)], w);
    }
}
