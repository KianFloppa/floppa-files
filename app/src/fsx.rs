//! One folder as a list: reading, sorting, and sizes, dates and kinds in words.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    Folder,
    Picture,
    Video,
    Music,
    Text,
    Document,
    Packed,
    Program,
    #[default]
    Other,
}

impl Kind {
    pub fn word(self) -> &'static str {
        ["Folder", "Picture", "Video", "Music", "Text", "Document", "Packed file", "Program", "File"][self as usize]
    }
}

pub fn ext(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

pub fn kind(name: &str) -> Kind {
    match ext(name).as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "avif" | "heic" | "jxl" | "svg" | "psd" | "tga" | "dds" => Kind::Picture,
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "wmv" | "flv" | "m4v" | "mpg" | "mpeg" | "ts" | "3gp" | "ogv" => Kind::Video,
        "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" | "wma" | "mid" | "aiff" => Kind::Music,
        "txt" | "md" | "log" | "ini" | "cfg" | "conf" | "json" | "xml" | "yml" | "yaml" | "toml" | "csv" | "rs" | "py" | "js" | "css" | "html" | "htm" | "c" | "h" | "cpp" | "cs" | "gd" | "lua"
        | "sh" | "bat" | "ps1" | "srt" => Kind::Text,
        "pdf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" | "epub" | "rtf" => Kind::Document,
        "exe" | "msi" | "appimage" | "lnk" | "desktop" | "run" | "x86_64" | "flatpakref" | "deb" | "rpm" => Kind::Program,
        _ if crate::ops::is_packed(name) => Kind::Packed,
        _ => Kind::Other,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// for sorting and searching
    low: String,
    pub dir: bool,
    pub link: bool,
    pub kind: Kind,
    pub size: u64,
    /// seconds since 1970
    pub time: i64,
    pub hidden: bool,
    /// search results: the folder it is in; trash: where it was
    pub place: String,
}

impl Entry {
    pub fn new(path: PathBuf, name: String, meta: &std::fs::Metadata) -> Entry {
        // a link shows as what it leads to; a broken one as a file
        let link = meta.file_type().is_symlink();
        let goal = if link { std::fs::metadata(&path).ok() } else { None };
        let m = goal.as_ref().unwrap_or(meta);
        let dir = m.is_dir();
        Entry {
            low: name.to_lowercase(),
            kind: if dir { Kind::Folder } else { kind(&name) },
            size: if dir { 0 } else { m.len() },
            time: m.modified().ok().map_or(0, secs),
            hidden: crate::plat::hidden(&name, meta),
            dir,
            link,
            path,
            name,
            place: String::new(),
        }
    }
    /// Something that is not on the disk by itself (inside a zip file).
    pub fn made_up(path: PathBuf, name: String, dir: bool, size: u64, time: i64) -> Entry {
        Entry { low: name.to_lowercase(), kind: if dir { Kind::Folder } else { kind(&name) }, dir, size, time, path, name, ..Entry::default() }
    }
    pub fn of(path: &Path) -> Option<Entry> {
        Some(Entry::new(path.to_path_buf(), crate::ops::name_of(path), &std::fs::symlink_metadata(path).ok()?))
    }
    /// Another name than the file has (the trash renames things).
    pub fn rename_shown(&mut self, name: String) {
        self.low = name.to_lowercase();
        if !self.dir {
            self.kind = kind(&name);
        }
        self.name = name;
    }
    pub fn has(&self, words: &[String]) -> bool {
        words.iter().all(|w| self.low.contains(w))
    }
    pub fn word(&self) -> String {
        let e = ext(&self.name);
        if self.dir || e.is_empty() || e.len() > 8 {
            self.kind.word().into()
        } else {
            format!("{} ({e})", self.kind.word())
        }
    }
}

pub fn secs(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

pub fn read(dir: &Path) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).map_err(|e| crate::ops::plain(&e))?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // our own unfinished files
        if name.starts_with(".floppa-files-") {
            continue;
        }
        if let Ok(m) = e.metadata() {
            out.push(Entry::new(e.path(), name, &m));
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort {
    Name,
    Date,
    Kind,
    Size,
}

pub fn sort(list: &mut [Entry], by: Sort, desc: bool) {
    list.sort_by(|a, b| {
        // folders first, whatever the direction
        b.dir.cmp(&a.dir).then_with(|| {
            let o = match by {
                Sort::Name => natural(&a.low, &b.low),
                Sort::Date => a.time.cmp(&b.time),
                Sort::Kind => (a.kind as u8).cmp(&(b.kind as u8)).then_with(|| ext(&a.name).cmp(&ext(&b.name))),
                Sort::Size => a.size.cmp(&b.size),
            };
            let o = if desc { o.reverse() } else { o };
            o.then_with(|| natural(&a.low, &b.low)).then_with(|| a.path.cmp(&b.path))
        })
    });
}

/// "clip 2" comes before "clip 10".
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    loop {
        let (Some(c), Some(d)) = (x.chars().next(), y.chars().next()) else { return x.len().cmp(&y.len()) };
        if c.is_ascii_digit() && d.is_ascii_digit() {
            let cut = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            let ((n, x2), (m, y2)) = (x.split_at(cut(x)), y.split_at(cut(y)));
            let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
            let o = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
            if o != Ordering::Equal {
                return o;
            }
            (x, y) = (x2, y2);
        } else {
            if c != d {
                return c.cmp(&d);
            }
            (x, y) = (&x[c.len_utf8()..], &y[d.len_utf8()..]);
        }
    }
}

/// What a search leaves out, next to the words
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Filter {
    pub kind: Option<Kind>,
    /// at least this many bytes
    pub size: u64,
    /// changed after this many days ago; 0 = any time
    pub days: i64,
    /// looks for the words inside files as well
    pub inside: bool,
}

impl Filter {
    /// Something to look for even without words
    pub fn on(&self) -> bool {
        self.kind.is_some() || self.size > 0 || self.days > 0
    }
    fn fits(&self, e: &Entry, now: i64) -> bool {
        // text and documents are the same thing to most people
        self.kind.is_none_or(|k| e.kind == k || k == Kind::Document && e.kind == Kind::Text)
            && (self.size == 0 || !e.dir && e.size >= self.size)
            && (self.days == 0 || !e.dir && e.time >= now - self.days * 86400)
    }
}

/// Are all the words (small letters) in this file? Text files up to 32 MB, and Word, Excel, PowerPoint and LibreOffice files.
fn inside(p: &Path, name: &str, size: u64, want: &[String]) -> bool {
    use std::io::Read;
    if size == 0 || size > 32 << 20 {
        return false;
    }
    let mut text = Vec::new();
    if matches!(ext(name).as_str(), "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp") {
        let Some(mut z) = std::fs::File::open(p).ok().and_then(|f| zip::ZipArchive::new(f).ok()) else { return false };
        for i in 0..z.len() {
            let Ok(f) = z.by_index(i) else { continue };
            let n = f.name().map(|n| n.to_string()).unwrap_or_default();
            if n.ends_with(".xml") && (n == "content.xml" || n.contains("document") || n.contains("sharedStrings") || n.contains("slides/")) {
                let _ = f.take(32 << 20).read_to_end(&mut text);
            }
        }
        // without the <marks>; a word can have some in its middle
        let mut mark = false;
        text.retain(|b| match b {
            b'<' => { mark = true; false }
            b'>' => { mark = false; false }
            _ => !mark,
        });
    } else {
        let Ok(mut f) = std::fs::File::open(p) else { return false };
        let mut first = [0u8; 4096];
        let n = f.read(&mut first).unwrap_or(0);
        // pictures, programs and the like have zeros in them, text never does
        if first[..n].contains(&0) {
            return false;
        }
        text.extend_from_slice(&first[..n]);
        let _ = f.read_to_end(&mut text);
    }
    let low = String::from_utf8_lossy(&text).to_lowercase();
    want.iter().all(|w| low.contains(w))
}

/// Goes through all folders below. `found` gets results in portions and says if it should go on.
pub fn search(root: &Path, words: &str, only: Filter, hidden: bool, found: &mut dyn FnMut(Vec<Entry>) -> bool) {
    let want: Vec<String> = words.to_lowercase().split_whitespace().map(String::from).collect();
    let mut todo = std::collections::VecDeque::from([root.to_path_buf()]);
    let (mut batch, mut count) = (Vec::new(), 0);
    let mut last = std::time::Instant::now();
    let today = now();
    while let Some(dir) = todo.pop_front() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if crate::plat::hidden(&name, &m) && !hidden {
                continue;
            }
            if m.is_dir() && !crate::plat::not_searched(&e.path()) {
                todo.push_back(e.path());
            }
            let low = name.to_lowercase();
            let named = want.iter().all(|w| low.contains(w));
            if !named && !(only.inside && m.is_file()) {
                continue;
            }
            let mut x = Entry::new(e.path(), name, &m);
            if only.fits(&x, today) && (named || inside(&x.path, &x.name, x.size, &want)) {
                x.place = dir.strip_prefix(root).unwrap_or(&dir).to_string_lossy().into_owned();
                batch.push(x);
                count += 1;
            }
            if last.elapsed().as_millis() > 120 {
                last = std::time::Instant::now();
                if !found(std::mem::take(&mut batch)) {
                    return;
                }
            }
        }
        if count > 5000 {
            break;
        }
    }
    found(batch);
}

pub fn size(b: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB", "PB"];
    let (mut v, mut u) = (b as f64, 0);
    while v >= 999.5 && u + 1 < units.len() {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 || v >= 99.95 {
        format!("{v:.0} {}", units[u])
    } else {
        format!("{v:.1} {}", units[u])
    }
}

/// "Today 20:15", "Yesterday 08:01", "25.12.2026 20:15"
pub fn date(t: i64, now: i64) -> String {
    let (y, mo, d, h, mi) = crate::plat::local(t);
    let day = |t: i64| {
        let (y, m, d, ..) = crate::plat::local(t);
        (y, m, d)
    };
    if (y, mo, d) == day(now) {
        format!("Today {h:02}:{mi:02}")
    } else if (y, mo, d) == day(now - 86400) {
        format!("Yesterday {h:02}:{mi:02}")
    } else {
        format!("{d:02}.{mo:02}.{y} {h:02}:{mi:02}")
    }
}

pub fn now() -> i64 {
    secs(SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::tests::Dir;

    #[test]
    fn order() {
        let mut v = vec!["clip 10", "Clip 2", "clip 002b", "a", "ä", "clip"];
        v.sort_by(|a, b| natural(&a.to_lowercase(), &b.to_lowercase()));
        assert_eq!(v, ["a", "clip", "Clip 2", "clip 002b", "clip 10", "ä"]);
        let d = Dir::new("order");
        d.put("b.txt", "12345");
        d.put("a.txt", "1");
        d.put("z/x.txt", "");
        d.put(".floppa-files-1.part", "");
        let mut l = read(&d.0).unwrap();
        sort(&mut l, Sort::Size, true);
        assert_eq!(l.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["z", "b.txt", "a.txt"]);
    }

    #[test]
    fn words() {
        assert_eq!((size(0), size(1023), size(1536), size(5 << 30), size(1000)), ("0 B".into(), "1.0 KB".into(), "1.5 KB".into(), "5.0 GB".into(), "1.0 KB".into()));
        assert_eq!((kind("A.JPG"), kind("x.tar.gz"), kind(".png"), kind("run.exe")), (Kind::Picture, Kind::Packed, Kind::Other, Kind::Program));
        assert!(date(now(), now()).starts_with("Today "));
        assert!(date(0, now()).contains(".19"));
    }

    #[test]
    fn searching_goes_into_folders() {
        let d = Dir::new("search");
        d.put("a/b/Final Clip.mp4", "");
        d.put("clip final.txt", "");
        d.put("other.txt", "");
        let mut got = vec![];
        search(&d.0, "final CLIP", Filter::default(), false, &mut |b| {
            got.extend(b);
            true
        });
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(got.iter().map(|e| (e.name.as_str(), e.place.replace('\\', "/"))).collect::<Vec<_>>(), [("Final Clip.mp4", "a/b".to_string()), ("clip final.txt", String::new())]);
    }

    #[test]
    fn searching_by_size_date_kind_and_inside() {
        let d = Dir::new("filter");
        d.put("big.mp4", &"x".repeat(3000));
        d.put("notes.txt", "Buy MILK and bread");
        d.put("sub/letter.md", "milk is out");
        d.put("raw.bin", "milk\0milk");
        let f = std::fs::File::create(d.0.join("cv.docx")).unwrap();
        let mut z = zip::ZipWriter::new(f);
        z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, b"<w:t>oat mi</w:t><w:t>lk</w:t>").unwrap();
        z.finish().unwrap();
        let look = |words: &str, only: Filter| {
            let mut got = vec![];
            search(&d.0, words, only, false, &mut |b| {
                got.extend(b.into_iter().map(|e| e.name));
                true
            });
            got.sort();
            got
        };
        let f = Filter::default();
        assert_eq!(look("milk", f), Vec::<String>::new());
        assert_eq!(look("milk", Filter { inside: true, ..f }), ["cv.docx", "letter.md", "notes.txt"]);
        assert_eq!(look("milk bread", Filter { inside: true, ..f }), ["notes.txt"]);
        assert_eq!(look("", Filter { size: 2000, ..f }), ["big.mp4"]);
        assert_eq!(look("", Filter { kind: Some(Kind::Document), ..f }), ["cv.docx", "letter.md", "notes.txt"]);
        assert_eq!(look("", Filter { days: 1, kind: Some(Kind::Video), ..f }), ["big.mp4"]);
        std::fs::File::options().write(true).open(d.0.join("big.mp4")).unwrap().set_modified(SystemTime::now() - std::time::Duration::from_secs(9 * 86400)).unwrap();
        assert!(look("big", Filter { days: 7, ..f }).is_empty() && look("big", Filter { days: 30, ..f }).len() == 1);
    }
}
