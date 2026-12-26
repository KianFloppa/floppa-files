//! Small pictures of pictures and videos. Two threads make them, the ones on screen first; the desktop's own store
//! (~/.cache/thumbnails) is read on Linux, so what was made once is there at once.

use crate::fsx::Entry;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};

pub const SIDE: u32 = 256;
type Key = (PathBuf, i64);

enum State {
    Waiting,
    None,
    Ready(TextureHandle),
}

pub struct Thumbs {
    map: HashMap<Key, (State, u64)>,
    wanted: Arc<(Mutex<Vec<Key>>, Condvar)>,
    done: Receiver<(Key, Option<ColorImage>)>,
    frame: u64,
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Thumbs {
        let wanted: Arc<(Mutex<Vec<Key>>, Condvar)> = Arc::default();
        let (send, done) = channel();
        for _ in 0..2 {
            let (wanted, send, ctx) = (wanted.clone(), send.clone(), ctx.clone());
            std::thread::spawn(move || {
                crate::plat::thread_start();
                loop {
                    let mut q = wanted.0.lock().unwrap();
                    let key = loop {
                        // the last one asked for is the one being looked at
                        match q.pop() {
                            Some(k) => break k,
                            None => q = wanted.1.wait(q).unwrap(),
                        }
                    };
                    drop(q);
                    // a damaged picture must not take the thread with it (release builds abort: the readers return errors)
                    let img = make(&key.0, key.1);
                    if send.send((key, img)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Thumbs { map: HashMap::new(), wanted, done, frame: 0 }
    }

    /// Once per frame: takes what is finished and lets go of what was not on screen for long.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok((key, img)) = self.done.try_recv() {
            let state = match img {
                Some(i) => State::Ready(ctx.load_texture("thumb", i, TextureOptions::LINEAR)),
                None => State::None,
            };
            self.map.insert(key, (state, self.frame));
        }
        if self.map.len() > 600 {
            let mut ages: Vec<u64> = self.map.values().map(|v| v.1).collect();
            ages.sort_unstable();
            let limit = ages[ages.len() - 300];
            self.map.retain(|_, v| v.1 >= limit);
        }
    }

    /// Forgets what waits; for a new folder.
    pub fn clear_queue(&mut self) {
        self.wanted.0.lock().unwrap().clear();
        self.map.retain(|_, v| !matches!(v.0, State::Waiting));
    }

    pub fn get(&mut self, e: &Entry) -> Option<TextureHandle> {
        if e.dir || !crate::plat::wants_thumb(e) {
            return None;
        }
        let key = (e.path.clone(), e.time);
        if let Some(s) = self.map.get_mut(&key) {
            s.1 = self.frame;
            return match &s.0 {
                State::Ready(t) => Some(t.clone()),
                _ => None,
            };
        }
        self.map.insert(key.clone(), (State::Waiting, self.frame));
        self.wanted.0.lock().unwrap().push(key);
        self.wanted.1.notify_one();
        None
    }
}

pub fn to_image(i: &image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
}

fn make(p: &Path, time: i64) -> Option<ColorImage> {
    crate::plat::thumb(p, time).as_ref().map(to_image)
}

/// A picture file, small and turned the way the camera held it.
pub fn picture(p: &Path) -> Option<image::RgbaImage> {
    picture_of(p, SIDE)
}

pub fn picture_of(p: &Path, side: u32) -> Option<image::RgbaImage> {
    use image::ImageDecoder;
    let mut r = image::ImageReader::open(p).ok()?.with_guessed_format().ok()?;
    let mut l = image::Limits::default();
    l.max_alloc = Some(400 << 20);
    r.limits(l);
    let mut d = r.into_decoder().ok()?;
    let turn = d.orientation().ok()?;
    let mut i = image::DynamicImage::from_decoder(d).ok()?;
    if i.width() > side || i.height() > side {
        i = i.thumbnail(side, side);
    }
    i.apply_orientation(turn);
    Some(i.into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_and_never_broken() {
        let d = crate::ops::tests::Dir::new("thumb");
        let f = d.0.join("a.png");
        image::RgbaImage::from_pixel(1000, 500, image::Rgba([255, 0, 0, 255])).save(&f).unwrap();
        let t = picture(&f).unwrap();
        assert_eq!((t.width(), t.height(), t.get_pixel(5, 5).0), (256, 128, [255, 0, 0, 255]));
        assert!(picture(&d.put("b.png", "no picture")).is_none());
        assert!(picture(&d.put("c.jpg", "\u{0}")).is_none());
    }
}
