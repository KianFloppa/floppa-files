//! The window: places on the left, one folder on the right, in true black like all Floppa apps.

use crate::fsx::{self, Entry, Kind, Sort};
use crate::icons::{self, Glyph, ACCENT, GREEN};
use crate::ops::{self, Answer, Job, Outcome, Undo};
use crate::plat::{self, Drive, Program, Trashed};
use crate::prefs::Prefs;
use crate::thumbs::Thumbs;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const BG: Color32 = Color32::BLACK;
const RAIL: Color32 = Color32::from_rgb(0x0C, 0x0C, 0x0E);
const LINE: Color32 = Color32::from_rgb(0x24, 0x24, 0x28);
const HOVER: Color32 = Color32::from_rgb(0x1A, 0x1A, 0x1E);
const PICKED: Color32 = Color32::from_rgb(0x3A, 0x22, 0x1B);
const TEXT: Color32 = Color32::from_rgb(0xE8, 0xE8, 0xE8);
const DIM: Color32 = Color32::from_rgb(0x94, 0x94, 0x9C);
const ROW: f32 = 28.0;
const HEAD: f32 = 28.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    Dir(PathBuf),
    /// a zip file, and the folder in it
    Zip(PathBuf, PathBuf),
    Trash,
}

impl Place {
    fn dir(&self) -> Option<&Path> {
        match self {
            Place::Dir(p) => Some(p),
            _ => None,
        }
    }
    fn title(&self) -> String {
        match self {
            Place::Trash => "Trash".into(),
            Place::Zip(z, i) => ops::name_of(if i.as_os_str().is_empty() { z } else { i }),
            Place::Dir(p) if *p == plat::home() => "Home".into(),
            #[cfg(target_os = "linux")]
            Place::Dir(p) if plat::net::title(p).is_some() => plat::net::title(p).unwrap(),
            Place::Dir(p) => ops::name_of(p),
        }
    }
}

struct Tab {
    place: Place,
    back: Vec<Place>,
    fwd: Vec<Place>,
    scroll: f32,
    picked: HashSet<PathBuf>,
}

impl Tab {
    fn new(place: Place) -> Tab {
        Tab { place, back: vec![], fwd: vec![], scroll: 0.0, picked: HashSet::new() }
    }
}

impl Side {
    fn new(start: Place, pick: Vec<PathBuf>, tell: impl Fn(Msg) + Send + Sync + 'static) -> Side {
        let id = next();
        let watch = plat::Watch::new(move || tell(Msg::Changed(id)));
        Side {
            id,
            tabs: vec![Tab::new(start)],
            cur: 0,
            all: vec![],
            shown: vec![],
            trashed: HashMap::new(),
            error: None,
            loading: false,
            round: Arc::default(),
            pick_next: pick,
            see_picked: true,
            cursor: None,
            anchor: None,
            search: String::new(),
            searched: String::new(),
            only: Default::default(),
            search_since: None,
            searching: false,
            find: Arc::default(),
            typing: None,
            focus_search: false,
            focus_path: false,
            rename: None,
            watch,
            pressed_on: None,
            box_from: None,
            box_before: HashSet::new(),
            columns: 1,
            page: 10,
        }
    }
}

/// A number for every reading, search and side, so that late answers find the right place, or none.
static SIDES: AtomicU64 = AtomicU64::new(1);

fn next() -> u64 {
    SIDES.fetch_add(1, Relaxed)
}

/// From the threads that work to the window.
enum Msg {
    /// the inside of a file for the preview
    Peek(PathBuf, i64, Peek),
    Listed(u64, Result<Vec<Entry>, String>, Vec<Trashed>),
    Found(u64, Vec<Entry>, bool),
    Changed(u64),
    Drives(Vec<Drive>),
    DriveOpen(Result<PathBuf, String>, bool),
    Ask(PathBuf, PathBuf, Sender<Answer>),
    Done(u64, What, Outcome),
    Say(String),
    Password(PathBuf, bool),
    Zip(ZipFor, Vec<PathBuf>),
    Update(String, String),
    Updated(Result<(), String>),
    /// Asked with the button: the newest version, or no answer
    Newest(Option<(String, String)>),
    /// what came of an address; true: in a new tab
    #[cfg(target_os = "linux")]
    Net(String, plat::net::Answer, bool),
    /// the folders in a folder, for the address bar
    Dirs(PathBuf, Vec<String>),
    Programs(PathBuf, Vec<Program>),
    #[cfg(target_os = "linux")]
    Drag(plat::wl::Event),
}

/// Why something is taken out of a zip file.
enum ZipFor {
    Open,
    Copy,
    Drag,
    Beside,
}

/// What a finished job was, for undo and for what to select.
enum What {
    Transfer(bool),
    Delete,
    Pack,
    Unpack,
}

struct Running {
    id: u64,
    job: Arc<Job>,
    since: Instant,
}

enum Dialog {
    Ask { from: Entry, to: Entry, reply: Sender<Answer>, all: bool },
    Delete(Vec<PathBuf>, String),
    EmptyTrash,
    Password { file: PathBuf, text: String, wrong: bool },
    Run(PathBuf),
    /// a Windows drive that can only be looked at
    #[cfg(target_os = "linux")]
    HalfOff(String),
    New { name: String, folder: bool },
    Names { list: Vec<PathBuf>, name: String },
    Info(Info),
    #[cfg(target_os = "linux")]
    Net(Net),
}

/// "Connect to a network drive"
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Net {
    address: String,
    login: plat::net::Login,
    ask: bool,
    trust: bool,
    busy: bool,
    tab: bool,
    /// the first field gets the keyboard once
    ready: bool,
    say: String,
    shares: Vec<String>,
}

struct Info {
    e: Entry,
    many: usize,
    sum: Arc<(AtomicU64, AtomicU64, AtomicBool)>,
    stop: Arc<AtomicBool>,
    rights: Option<(bool, Option<bool>)>,
    /// asked for with the button; empty while it is being worked out
    check: Option<Arc<std::sync::Mutex<String>>>,
}

impl Drop for Info {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

struct Rename {
    path: PathBuf,
    text: String,
    fresh: bool,
}

/// Files held with the mouse.
struct Held {
    files: Vec<PathBuf>,
    /// the desktop carries them, so they can leave the window
    outside: bool,
}

/// One folder view with its tabs. There are two of them when the window is split.
struct Side {
    id: u64,
    tabs: Vec<Tab>,
    cur: usize,
    /// everything in the folder, and what of it is shown
    all: Vec<Entry>,
    shown: Vec<Entry>,
    trashed: HashMap<PathBuf, Trashed>,
    error: Option<String>,
    loading: bool,
    round: Arc<AtomicU64>,
    /// selected after the next reading
    pick_next: Vec<PathBuf>,
    see_picked: bool,
    cursor: Option<usize>,
    anchor: Option<usize>,
    search: String,
    searched: String,
    /// size, date and kind for the search
    only: fsx::Filter,
    search_since: Option<Instant>,
    searching: bool,
    find: Arc<AtomicU64>,
    typing: Option<String>,
    focus_search: bool,
    focus_path: bool,
    rename: Option<Rename>,
    watch: plat::Watch,
    pressed_on: Option<usize>,
    box_from: Option<Pos2>,
    box_before: HashSet<PathBuf>,
    /// (columns, cell) of the last frame, for the arrow keys
    columns: usize,
    page: usize,
}

impl Side {
    /// The list shows what a search found, not the folder
    fn looking(&self) -> bool {
        !self.search.is_empty() || self.only.on()
    }
}

/// What the preview shows of a file
enum Peek {
    Wait,
    None,
    /// with the size of the real picture
    Picture(egui::ColorImage, (u32, u32)),
    Shown(egui::TextureHandle, (u32, u32)),
    Text(String),
}

/// The picture or the beginning of a text
fn peek(p: &Path) -> Peek {
    use std::io::Read;
    if fsx::kind(&ops::name_of(p)) == Kind::Picture {
        let size = image::ImageReader::open(p).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.into_dimensions().ok());
        return match (size, crate::thumbs::picture_of(p, 1400)) {
            (Some(s), Some(i)) => Peek::Picture(crate::thumbs::to_image(&i), s),
            _ => Peek::None,
        };
    }
    let mut b = Vec::new();
    let read = std::fs::File::open(p).and_then(|f| f.take(24 << 10).read_to_end(&mut b));
    if read.is_err() || b.is_empty() || b.contains(&0) {
        return Peek::None;
    }
    let t = String::from_utf8_lossy(&b);
    Peek::Text(t.lines().take(300).map(|l| l.chars().take(300).collect::<String>().replace('\t', "    ")).collect::<Vec<_>>().join("\n"))
}

pub struct App {
    /// the one that keys and menus belong to
    s: Side,
    /// the second one, when the window is split
    other: Option<Side>,
    /// `s` is the one on the right
    right: bool,
    /// where the two were drawn last
    halves: [Rect; 2],
    ctx: egui::Context,
    send: Sender<Msg>,
    recv: Receiver<Msg>,
    prefs: Prefs,
    saved: Prefs,
    places: Vec<(String, PathBuf)>,
    drives: Vec<Drive>,
    dialog: Option<Dialog>,
    waiting: Vec<Msg>,
    running: Vec<Running>,
    next_job: u64,
    undo: Vec<Undo>,
    redo: Vec<Undo>,
    /// closed tabs, the last one at the end
    closed: Vec<Place>,
    /// for the address being typed: a folder, the folders in it, and which one is chosen
    dirs: (PathBuf, Vec<String>, Option<usize>),
    typed: bool,
    cut: HashSet<PathBuf>,
    message: Option<(String, Instant)>,
    /// a newer version: number and checksum
    update: Option<(String, String)>,
    /// what the last check for updates said
    checked: Option<(String, Color32)>,
    thumbs: Thumbs,
    peek: Option<(PathBuf, i64, Peek)>,
    programs: Option<(PathBuf, Vec<Program>)>,
    held: Option<Held>,
    /// files from another program over the window
    over: Option<Pos2>,
    target: Option<PathBuf>,
    last_target: Option<PathBuf>,
    /// X11 and Windows; on X11 what was copied is gone when this is
    clip: Option<arboard::Clipboard>,
    let_go: bool,
    /// Windows kept the "button let go" for itself
    released: bool,
    title: String,
    v_known: bool,
    big_font: bool,
    #[cfg(target_os = "linux")]
    wl: Option<plat::wl::Wayland>,
}

fn fonts(ctx: &egui::Context, big: bool) {
    let files: &[&str] = if cfg!(windows) { &["C:\\Windows\\Fonts\\segoeui.ttf"] } else { &["/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf"] };
    let more: &[&str] = if cfg!(windows) {
        &["C:\\Windows\\Fonts\\YuGothM.ttc", "C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\malgun.ttf", "C:\\Windows\\Fonts\\seguisym.ttf"]
    } else {
        &["/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf", "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf"]
    };
    let mut d = egui::FontDefinitions::default();
    let mut add = |name: &str, f: &str, first: bool| {
        let Ok(b) = std::fs::read(f) else { return false };
        d.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(b)));
        let l = d.families.get_mut(&egui::FontFamily::Proportional).unwrap();
        l.insert(if first { 0 } else { l.len() }, name.into());
        true
    };
    files.iter().any(|f| add("ui", f, true));
    if big {
        // Japanese, Chinese, Korean...: 20 MB, so only when a name needs it
        more.iter().for_each(|f| {
            add(f, f, false);
        });
    }
    ctx.set_fonts(d);
}

fn needs_big_font(s: &str) -> bool {
    s.chars().any(|c| matches!(c as u32, 0x590..=0x1CFF | 0x2E80..=0xD7FF | 0xF900..=0xFAFF | 0xFE70..=0xFEFF | 0x20000..=0x3FFFF))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start: Place, pick: Vec<PathBuf>, unpack: bool) -> App {
        let ctx = cc.egui_ctx.clone();
        fonts(&ctx, false);
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|s| {
            let v = &mut s.visuals;
            v.panel_fill = BG;
            v.window_fill = RAIL;
            v.window_stroke = Stroke::new(1.0, LINE);
            v.extreme_bg_color = Color32::from_rgb(0x14, 0x14, 0x17);
            v.override_text_color = Some(TEXT);
            v.selection.bg_fill = Color32::from_rgb(0x6E, 0x34, 0x24);
            v.selection.stroke = Stroke::new(1.0, ACCENT);
            v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x17, 0x17, 0x1A);
            v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x26, 0x26, 0x2A);
            v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(160) };
            s.spacing.button_padding = vec2(12.0, 6.0);
        });
        let (send, recv) = channel();
        let tell = {
            let (send, ctx) = (send.clone(), ctx.clone());
            move |m: Msg| {
                let _ = send.send(m);
                ctx.request_repaint();
            }
        };
        let t = tell.clone();
        std::thread::spawn(move || {
            // a stick plugged in shows up within two seconds; asking costs nothing
            let mut mark = 0;
            for n in 0u32.. {
                let now = plat::drives_mark();
                if now != mark || n % 30 == 0 {
                    mark = now;
                    t(Msg::Drives(plat::drives()));
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        #[cfg(target_os = "linux")]
        let wl = {
            use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
            let of = floppa_window::handles().or_else(|| Some((cc.display_handle().ok()?.as_raw(), cc.window_handle().ok()?.as_raw())));
            match of {
                // SAFETY: the window's owner keeps both alive until the program ends
                Some((RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w))) => unsafe { plat::wl::Wayland::new(d.display.as_ptr(), w.surface.as_ptr(), move |e| tell(Msg::Drag(e))) },
                _ => None,
            }
        };
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(RawWindowHandle::Win32(w)) = cc.window_handle().map(|h| h.as_raw()) {
                plat::window(w.hwnd.get());
            }
        }
        let first = {
            let (send, ctx) = (std::sync::Mutex::new(send.clone()), ctx.clone());
            move |m: Msg| {
                let _ = send.lock().unwrap().send(m);
                ctx.request_repaint();
            }
        };
        let prefs = Prefs::load();
        #[cfg(target_os = "linux")]
        plat::net::keep(&prefs.net);
        let mut a = App {
            s: Side::new(start, pick.clone(), first),
            other: None,
            right: false,
            halves: [Rect::NOTHING; 2],
            thumbs: Thumbs::new(&ctx),
            peek: None,
            ctx,
            send,
            recv,
            saved: prefs.clone(),
            prefs,
            places: plat::places(),
            drives: vec![],
            dialog: None,
            waiting: vec![],
            running: vec![],
            next_job: 0,
            undo: vec![],
            redo: vec![],
            closed: vec![],
            dirs: Default::default(),
            typed: false,
            cut: HashSet::new(),
            message: None,
            update: None,
            programs: None,
            held: None,
            over: None,
            target: None,
            last_target: None,
            clip: None,
            let_go: false,
            released: false,
            title: String::new(),
            v_known: false,
            big_font: false,
            checked: None,
            #[cfg(target_os = "linux")]
            wl,
        };
        a.load();
        if unpack {
            a.unpack(&pick, None);
        }
        if a.prefs.version != crate::VERSION {
            // the logo may be a new one
            a.prefs.version = crate::VERSION.into();
            #[cfg(windows)]
            plat::refresh_icons();
        }
        if a.prefs.updates && a.prefs.asked && a.prefs.looked != fsx::now() / 86400 {
            a.update_alone();
        }
        a
    }

    /// Looks for a newer version and puts it in place; it counts from the next start
    fn update_alone(&mut self) {
        let Some(own) = crate::update::own_file() else { return };
        self.prefs.looked = fsx::now() / 86400;
        let tell = self.teller();
        std::thread::spawn(move || {
            if let Some((v, sum)) = crate::update::look() {
                match crate::update::put_in(&own, &sum) {
                    Ok(()) => tell(Msg::Updated(Ok(()))),
                    // by itself it didn't work: the button on the left offers it
                    Err(_) => tell(Msg::Update(v, sum)),
                }
            }
        });
    }

    /// The first start: may the app update itself? Until it is answered nothing is looked for.
    fn ask_updates(&mut self, ctx: &egui::Context) {
        if self.prefs.asked || !self.prefs.updates || crate::update::own_file().is_none() {
            return;
        }
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("ask-updates")).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(RichText::new("Allow automatic updates?").size(18.0).strong());
            ui.add_space(6.0);
            ui.label("Yes: Floppa Files looks for a new version once a day and installs it by itself. It counts from the next start, nothing closes while you use it.");
            ui.add_space(4.0);
            ui.label("No: it never looks. You click Check for updates in the menu and decide.");
            ui.add_space(4.0);
            ui.label(RichText::new("Every update is checked before it replaces anything. You can change this any time in the menu.").small().color(DIM));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Yes, update automatically").color(ACCENT)).clicked() {
                    answer = Some(true);
                }
                if ui.button("No, I update myself").clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(yes) = answer {
            (self.prefs.asked, self.prefs.updates) = (true, yes);
            self.prefs.save();
            if yes {
                self.update_alone();
            }
        }
    }

    fn teller(&self) -> impl Fn(Msg) + Send + Clone + 'static {
        let (send, ctx) = (self.send.clone(), self.ctx.clone());
        move |m| {
            let _ = send.send(m);
            ctx.request_repaint();
        }
    }

    /// The other half of the window becomes the active one.
    fn cross(&mut self) {
        if let Some(o) = &mut self.other {
            std::mem::swap(&mut self.s, o);
            self.right = !self.right;
        }
    }

    /// Does something for each half; the active one stays the active one.
    fn both(&mut self, mut f: impl FnMut(&mut App)) {
        f(self);
        if self.other.is_some() {
            self.cross();
            f(self);
            self.cross();
        }
    }

    /// Two folders side by side, or one again.
    fn split(&mut self) {
        if self.other.take().is_some() {
            self.right = false;
            return;
        }
        let place = self.place();
        let (send, ctx) = (std::sync::Mutex::new(self.send.clone()), self.ctx.clone());
        self.other = Some(Side::new(place, vec![], move |m| {
            let _ = send.lock().unwrap().send(m);
            ctx.request_repaint();
        }));
        // the new one is the one to choose a folder in
        self.right = false;
        self.cross();
        self.load();
    }

    fn say(&mut self, m: impl Into<String>) {
        self.message = Some((m.into(), Instant::now()));
    }

    fn tab(&self) -> &Tab {
        &self.s.tabs[self.s.cur]
    }

    fn place(&self) -> Place {
        self.tab().place.clone()
    }

    fn dir(&self) -> Option<PathBuf> {
        self.tab().place.dir().map(Path::to_path_buf)
    }

    // ------------------------------------------------------------ going places

    fn go(&mut self, place: Place) {
        let place = match place {
            Place::Dir(p) => Place::Dir(ops::tidy(&p)),
            t => t,
        };
        let cur = self.s.cur;
        let t = &mut self.s.tabs[cur];
        if t.place != place {
            t.back.push(std::mem::replace(&mut t.place, place));
            t.fwd.clear();
        }
        self.arrive();
    }

    fn step(&mut self, forward: bool) {
        let cur = self.s.cur;
        let t = &mut self.s.tabs[cur];
        let next = if forward { t.fwd.pop() } else { t.back.pop() };
        if let Some(p) = next {
            let old = std::mem::replace(&mut t.place, p);
            let came_from = old.dir().map(Path::to_path_buf);
            if forward { t.back.push(old) } else { t.fwd.push(old) }
            self.arrive();
            self.s.pick_next.extend(came_from);
        }
    }

    fn up(&mut self) {
        if let Place::Zip(z, i) = self.place() {
            let was = z.join(&i);
            self.go(match i.parent() {
                Some(p) => Place::Zip(z, p.to_path_buf()),
                None => Place::Dir(z.parent().unwrap_or(Path::new("/")).to_path_buf()),
            });
            self.s.pick_next.push(was);
        } else if let Some(d) = self.dir() {
            if let Some(p) = d.parent() {
                self.go(Place::Dir(p.to_path_buf()));
                self.s.pick_next.push(d);
            }
        }
    }

    fn arrive(&mut self) {
        let cur = self.s.cur;
        self.s.tabs[cur].scroll = 0.0;
        self.s.tabs[cur].picked.clear();
        self.stop_search();
        self.s.typing = None;
        self.s.rename = None;
        self.s.pick_next.clear();
        self.s.see_picked = true;
        (self.s.cursor, self.s.anchor) = (None, None);
        self.s.all.clear();
        self.s.shown.clear();
        self.thumbs.clear_queue();
        self.load();
    }

    fn switch(&mut self, to: usize) {
        self.s.cur = to;
        self.stop_search();
        self.s.typing = None;
        self.s.rename = None;
        (self.s.cursor, self.s.anchor) = (None, None);
        self.s.all.clear();
        self.s.shown.clear();
        self.load();
    }

    fn new_tab(&mut self, p: Place) {
        self.s.tabs.insert(self.s.cur + 1, Tab::new(p));
        self.switch(self.s.cur + 1);
    }

    fn close_tab(&mut self, i: usize) {
        if self.s.tabs.len() == 1 {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let t = self.s.tabs.remove(i);
        self.closed.push(t.place);
        let to = if i < self.s.cur { self.s.cur - 1 } else { self.s.cur.min(self.s.tabs.len() - 1) };
        self.switch(to);
    }

    /// Reads the folder on another thread: a sleeping drive must not freeze the window.
    fn load(&mut self) {
        let round = next();
        self.s.round.store(round, Relaxed);
        self.s.loading = true;
        let (tell, place) = (self.teller(), self.place());
        self.s.watch.follow(place.dir());
        std::thread::spawn(move || {
            let (r, t) = match place {
                Place::Dir(p) => (fsx::read(&p), vec![]),
                Place::Zip(z, i) => (crate::packed::list(&z, &i), vec![]),
                Place::Trash => {
                    let t = plat::trash_list();
                    let list = t.iter().filter_map(|t| {
                        let mut e = Entry::of(&t.file)?;
                        e.rename_shown(ops::name_of(&t.from));
                        e.place = t.from.parent().unwrap_or(Path::new("")).to_string_lossy().into_owned();
                        e.time = t.when;
                        e.hidden = false;
                        Some(e)
                    });
                    (Ok(list.collect()), t)
                }
            };
            tell(Msg::Listed(round, r, t));
        });
    }

    fn refilter(&mut self) {
        let words: Vec<String> = self.s.search.to_lowercase().split_whitespace().map(String::from).collect();
        if !self.s.looking() || self.dir().is_none() {
            let hidden = self.prefs.hidden;
            self.s.shown = self.s.all.iter().filter(|e| (hidden || !e.hidden) && e.has(&words)).cloned().collect();
        }
        fsx::sort(&mut self.s.shown, self.prefs.sort, self.prefs.desc);
        if !self.big_font && self.s.shown.iter().any(|e| needs_big_font(&e.name)) {
            self.big_font = true;
            fonts(&self.ctx, true);
        }
        let here: HashSet<&PathBuf> = self.s.shown.iter().map(|e| &e.path).collect();
        let cur = self.s.cur;
        self.s.tabs[cur].picked.retain(|p| here.contains(p));
        self.s.cursor = None;
    }

    fn listed(&mut self, r: Result<Vec<Entry>, String>, trash: Vec<Trashed>) {
        self.s.loading = false;
        match r {
            Ok(l) => {
                self.s.error = None;
                self.s.all = l;
                self.s.trashed = trash.into_iter().map(|t| (t.file.clone(), t)).collect();
            }
            Err(e) => {
                self.s.all.clear();
                self.s.error = Some(e);
            }
        }
        if !self.s.looking() || self.dir().is_none() {
            self.s.shown.clear();
            self.refilter();
        }
        self.take_picks();
    }

    fn take_picks(&mut self) {
        let want = std::mem::take(&mut self.s.pick_next);
        let found: HashSet<PathBuf> = self.s.shown.iter().filter(|e| want.contains(&e.path)).map(|e| e.path.clone()).collect();
        if !found.is_empty() {
            self.s.cursor = self.s.shown.iter().position(|e| found.contains(&e.path));
            self.s.anchor = self.s.cursor;
            let cur = self.s.cur;
            self.s.tabs[cur].picked = found;
            self.s.see_picked = true;
        }
    }

    // ------------------------------------------------------------ searching

    fn stop_search(&mut self) {
        self.s.find.store(next(), Relaxed);
        self.s.search.clear();
        self.s.only = Default::default();
        self.s.searched.clear();
        self.s.search_since = None;
        self.s.searching = false;
    }

    fn search_now(&mut self) {
        let n = next();
        self.s.find.store(n, Relaxed);
        self.s.searched = self.s.search.clone();
        self.s.search_since = None;
        let cur = self.s.cur;
        self.s.tabs[cur].scroll = 0.0;
        self.s.shown.clear();
        let words = self.s.search.trim().to_string();
        let Some(dir) = self.dir().filter(|_| !words.is_empty() || self.s.only.on()) else {
            self.s.searching = false;
            self.refilter();
            return;
        };
        self.s.searching = true;
        let (tell, find, hidden, only) = (self.teller(), self.s.find.clone(), self.prefs.hidden, self.s.only);
        std::thread::spawn(move || {
            fsx::search(&dir, &words, only, hidden, &mut |l| {
                let on = find.load(Relaxed) == n;
                if on && !l.is_empty() {
                    tell(Msg::Found(n, l, false));
                }
                on
            });
            tell(Msg::Found(n, vec![], true));
        });
    }

    // ------------------------------------------------------------ doing things

    fn picked(&self) -> Vec<PathBuf> {
        let p = &self.tab().picked;
        self.s.shown.iter().filter(|e| p.contains(&e.path)).map(|e| e.path.clone()).collect()
    }

    fn picked_entries(&self) -> Vec<Entry> {
        let p = &self.tab().picked;
        if p.is_empty() {
            return vec![];
        }
        self.s.shown.iter().filter(|e| p.contains(&e.path)).cloned().collect()
    }

    fn pick_only(&mut self, i: usize) {
        if let Some(e) = self.s.shown.get(i) {
            let p = e.path.clone();
            let cur = self.s.cur;
            self.s.tabs[cur].picked = HashSet::from([p]);
            (self.s.cursor, self.s.anchor) = (Some(i), Some(i));
        }
    }

    fn open_picked(&mut self) {
        let list = self.picked_entries();
        if self.tab().place == Place::Trash {
            return self.say("Restore it first, then it can be opened");
        }
        if let [e] = &list[..] {
            return self.open(&e.clone());
        }
        for e in list.iter().take(20) {
            let r = if e.dir { Ok(self.s.tabs.push(Tab::new(Place::Dir(e.path.clone())))) } else { plat::open(&e.path) };
            if let Err(m) = r {
                self.say(m);
            }
        }
    }

    /// Takes the selected things out of the zip into a folder for passing things on, then goes on with them.
    fn zip_out(&mut self, why: ZipFor) {
        let Place::Zip(z, _) = self.place() else { return };
        let what: Vec<PathBuf> = self.picked().iter().filter_map(|p| p.strip_prefix(&z).ok().map(Path::to_path_buf)).collect();
        if what.is_empty() {
            return;
        }
        let into = match &why {
            ZipFor::Beside => z.parent().unwrap_or(Path::new("/")).to_path_buf(),
            _ => {
                let d = hand_over().join(next().to_string());
                if let Err(e) = std::fs::create_dir_all(&d) {
                    return self.say(ops::plain(&e));
                }
                d
            }
        };
        if let ZipFor::Drag = why {
            // the mouse is held right now, so this can't wait for a thread
            match crate::packed::take(&Job::new(""), &z, &what, &into) {
                Ok(l) => self.drag_out(l),
                Err(e) => self.say(zip_words(&e)),
            }
            return;
        }
        self.job(format!("Unpacking from {}", ops::name_of(&z)), move |job, tell| {
            let mut out = Outcome::default();
            match crate::packed::take(job, &z, &what, &into) {
                Ok(l) if matches!(why, ZipFor::Beside) => out.made = l,
                Ok(l) => tell(Msg::Zip(why, l)),
                Err(e) if e.is_empty() => {}
                Err(e) => out.errors.push(zip_words(&e)),
            }
            Some((What::Unpack, out))
        });
    }

    fn open(&mut self, e: &Entry) {
        if let Place::Zip(z, _) = self.place() {
            return match e.path.strip_prefix(&z) {
                Ok(i) if e.dir => self.go(Place::Zip(z.clone(), i.to_path_buf())),
                _ => self.zip_out(ZipFor::Open),
            };
        }
        if !e.dir && crate::packed::can(&e.name) {
            return self.go(Place::Zip(e.path.clone(), PathBuf::new()));
        }
        if e.dir {
            // through a link: to the real place, or "up" would lead somewhere unexpected
            self.go(Place::Dir(e.path.clone()));
        } else if ops::is_packed(&e.name) && !e.name.to_lowercase().ends_with(".jar") {
            self.unpack(&[e.path.clone()], None);
        } else if plat::runnable(&e.path) {
            self.dialog = Some(Dialog::Run(e.path.clone()));
        } else if let Err(m) = plat::open(&e.path) {
            self.say(m);
        }
    }

    fn job(&mut self, title: String, work: impl FnOnce(&Job, &dyn Fn(Msg)) -> Option<(What, Outcome)> + Send + 'static) {
        let id = self.next_job;
        self.next_job += 1;
        let job = Arc::new(Job::new(title));
        self.running.push(Running { id, job: job.clone(), since: Instant::now() });
        let tell = self.teller();
        std::thread::spawn(move || {
            let (what, out) = work(&job, &tell).unwrap_or((What::Delete, Outcome::default()));
            tell(Msg::Done(id, what, out));
        });
    }

    fn transfer(&mut self, files: Vec<PathBuf>, to: PathBuf, moving: bool) {
        if files.is_empty() {
            return;
        }
        if let Some((z, inside)) = crate::packed::split(&to) {
            return self.zip_in(files, z, inside);
        }
        let n = files.len();
        let what = if n == 1 { ops::name_of(&files[0]) } else { format!("{n} items") };
        let title = format!("{} {what} to {}", if moving { "Moving" } else { "Copying" }, Place::Dir(to.clone()).title());
        self.job(title, move |job, tell| {
            let mut always: [Option<Answer>; 2] = [None; 2];
            let mut ask = |from: &Path, to: &Path| {
                let dirs = from.is_dir() && to.is_dir();
                if let Some(a) = always[dirs as usize] {
                    return a;
                }
                let (send, got) = channel();
                tell(Msg::Ask(from.to_path_buf(), to.to_path_buf(), send));
                let a = got.recv().unwrap_or(Answer::Stop);
                // "for all" is sent as a second answer
                if got.recv_timeout(Duration::from_millis(50)).is_ok() {
                    always = [Some(a); 2];
                }
                a
            };
            Some((What::Transfer(moving), ops::transfer(job, &files, &to, moving, &mut ask)))
        });
    }

    fn done(&mut self, id: u64, what: What, out: Outcome) {
        self.running.retain(|r| r.id != id);
        self.both(|a| {
            if a.dir().is_some_and(|d| out.made.iter().any(|m| m.parent() == Some(&d))) {
                a.s.pick_next = out.made.clone();
            }
        });
        let undo = match what {
            _ if out.mixed => None,
            What::Transfer(true) => Some(Undo::Moved(out.moved.clone())).filter(|_| !out.moved.is_empty()),
            What::Transfer(false) | What::Pack | What::Unpack => Some(Undo::Made(out.made.clone())).filter(|_| !out.made.is_empty()),
            What::Delete => None,
        };
        if let Some(u) = undo {
            self.did(u);
        }
        match &out.errors[..] {
            [] => {}
            [one] => self.say(one.clone()),
            [one, ..] => self.say(format!("{} things didn't work. {one}", out.errors.len())),
        }
        self.both(|a| a.load());
        let tell = self.teller();
        std::thread::spawn(move || tell(Msg::Drives(plat::drives())));
    }

    fn trash(&mut self) {
        let list = self.picked();
        if list.is_empty() {
            return;
        }
        if self.tab().place == Place::Trash {
            return self.ask_delete();
        }
        if self.dir().is_none() {
            return self.ask_delete();
        }
        match plat::trash(&list) {
            Ok(()) => {
                let n = list.len();
                self.did(Undo::Trashed(list));
                self.say(format!("{} in the trash. Ctrl+Z brings {} back.", if n == 1 { "It is".into() } else { format!("{n} items are") }, if n == 1 { "it" } else { "them" }));
            }
            Err(e) => {
                let left: Vec<PathBuf> = list.into_iter().filter(|p| ops::there(p)).collect();
                self.dialog = Some(Dialog::Delete(left, format!("It can't go to the trash: {e}")));
            }
        }
        self.load();
    }

    fn ask_delete(&mut self) {
        let why = if let Place::Zip(z, _) = self.place() { format!("This takes it out of {} for good.", ops::name_of(&z)) } else { String::new() };
        let l = self.picked();
        if !l.is_empty() {
            self.dialog = Some(Dialog::Delete(l, why));
        }
    }

    fn delete(&mut self, list: Vec<PathBuf>) {
        if let Place::Zip(z, _) = self.place() {
            let what: Vec<PathBuf> = list.iter().filter_map(|p| p.strip_prefix(&z).ok().filter(|i| !i.as_os_str().is_empty()).map(Path::to_path_buf)).collect();
            return self.job(format!("Changing {}", ops::name_of(&z)), move |job, _| {
                let mut out = Outcome::default();
                if let Err(e) = crate::packed::remove(job, &z, &what) {
                    out.errors.extend(Some(e).filter(|e| !e.is_empty()));
                }
                Some((What::Delete, out))
            });
        }
        let t: Vec<Trashed> = list.iter().filter_map(|p| self.s.trashed.get(p).cloned()).collect();
        let title = format!("Deleting {} item{}", list.len(), if list.len() == 1 { "" } else { "s" });
        self.job(title, move |job, _| Some((What::Delete, if t.is_empty() { ops::delete(job, &list) } else { plat::trash_delete(&t, job) })));
    }

    fn restore(&mut self) {
        let t: Vec<Trashed> = self.picked().iter().filter_map(|p| self.s.trashed.get(p).cloned()).collect();
        match plat::restore(&t) {
            Ok(()) => self.say(if t.len() == 1 { format!("Back in {}", Place::Dir(t[0].from.parent().unwrap_or(Path::new("/")).into()).title()) } else { format!("{} items are back", t.len()) }),
            Err(e) => self.say(e),
        }
        self.load();
    }

    /// A step that can be taken back. What was undone before can't be done again after it.
    fn did(&mut self, u: Undo) {
        self.undo.push(u);
        self.redo.clear();
    }

    fn undo(&mut self) {
        let Some(u) = self.undo.pop() else { return self.say("Nothing to undo") };
        match ops::undo(&u) {
            Ok(t) => {
                self.say(format!("{t}. Ctrl+Y does it again."));
                self.redo.push(u.clone());
            }
            Err(e) => self.say(format!("Couldn't undo: {e}")),
        }
        self.show_step(&u);
    }

    fn redo(&mut self) {
        let Some(u) = self.redo.pop() else { return self.say("Nothing to do again") };
        let again = ops::turned(&u);
        match ops::undo(&again) {
            Ok(_) => {
                self.say("Done again");
                self.undo.push(u);
            }
            Err(e) => self.say(format!("Couldn't do it again: {e}")),
        }
        self.show_step(&again);
    }

    fn show_step(&mut self, u: &Undo) {
        if let Undo::Moved(l) = u {
            self.s.pick_next = l.iter().map(|m| m.0.clone()).collect();
        }
        self.both(|a| a.load());
    }

    /// Puts files into a zip file. The originals always stay.
    fn zip_in(&mut self, files: Vec<PathBuf>, z: PathBuf, inside: PathBuf) {
        // taken out of this very zip a moment ago
        if files.iter().all(|f| f.starts_with(hand_over())) && matches!(self.place(), Place::Zip(here, _) if here == z) {
            return;
        }
        self.job(format!("Putting {} into {}", count(files.len(), "").trim(), ops::name_of(&z)), move |job, tell| {
            let mut out = Outcome::default();
            out.mixed = true;
            match crate::packed::put(job, &z, &inside, &files) {
                Ok(n) => tell(Msg::Say(format!("{} in {}. The originals stay.", if n == 1 { "It is".into() } else { format!("{n} items are") }, ops::name_of(&z)))),
                Err(e) if e.is_empty() => {}
                Err(e) => out.errors.push(e),
            }
            Some((What::Pack, out))
        });
    }

    fn link(&mut self) {
        let Some(d) = self.dir() else { return };
        let (mut made, mut bad) = (vec![], None);
        for p in self.picked() {
            match plat::link(&p, &d) {
                Ok(l) => made.push(l),
                Err(e) => bad = Some(e),
            }
        }
        if let Some(e) = bad {
            self.say(e);
        }
        if !made.is_empty() {
            self.s.pick_next = made.clone();
            self.did(Undo::Made(made));
        }
        self.load();
    }

    fn unpack(&mut self, files: &[PathBuf], password: Option<String>) {
        for f in files {
            let (f, password) = (f.clone(), password.clone());
            self.job(format!("Unpacking {}", ops::name_of(&f)), move |job, tell| {
                let into = f.parent()?;
                let mut out = Outcome::default();
                match ops::unpack(job, &f, into, password.as_deref()) {
                    Ok(p) => out.made.push(p),
                    Err(e) if e == "PASSWORD" => tell(Msg::Password(f.clone(), password.is_some())),
                    Err(e) if e.is_empty() => {}
                    Err(e) => out.errors.push(e),
                }
                Some((What::Unpack, out))
            });
        }
    }

    fn pack(&mut self) {
        let l = self.picked();
        self.job("Making a zip file".into(), move |job, _| {
            let mut out = Outcome::default();
            match ops::pack(job, &l) {
                Ok(p) => out.made.push(p),
                Err(e) if e.is_empty() => {}
                Err(e) => out.errors.push(e),
            }
            Some((What::Pack, out))
        });
    }

    fn start_rename(&mut self) {
        if self.dir().is_none() {
            return;
        }
        match &self.picked()[..] {
            [] => {}
            [p] => {
                self.s.rename = Some(Rename { text: ops::name_of(p), path: p.clone(), fresh: true });
                self.s.see_picked = true;
            }
            list => {
                let first = ops::name_of(&list[0]);
                self.dialog = Some(Dialog::Names { name: ops::split_name(&first).0.to_string(), list: list.to_vec() });
            }
        }
    }

    fn finish_rename(&mut self, r: Rename) {
        let name = r.text.trim().to_string();
        if name == ops::name_of(&r.path) {
            return;
        }
        if let Some(e) = ops::bad_name(&name) {
            return self.say(e);
        }
        let to = r.path.with_file_name(&name);
        match ops::rename_new(&r.path, &to) {
            Ok(()) => {
                self.did(Undo::Moved(vec![(r.path, to.clone())]));
                self.s.pick_next = vec![to];
                if !self.s.looking() { self.load() } else { self.search_now() }
            }
            Err(e) => self.say(ops::plain(&e)),
        }
    }

    fn make(&mut self, name: &str, folder: bool) {
        let Some(d) = self.dir() else { return };
        if let Some(e) = ops::bad_name(name.trim()) {
            return self.say(e);
        }
        let p = d.join(name.trim());
        let r = if folder { std::fs::create_dir(&p) } else { std::fs::File::options().write(true).create_new(true).open(&p).map(|_| ()) };
        match r {
            Ok(()) => {
                self.did(Undo::Made(vec![p.clone()]));
                self.stop_search();
                self.s.pick_next = vec![p];
                self.load();
            }
            Err(e) => self.say(ops::plain(&e)),
        }
    }

    // ------------------------------------------------------------ copy and paste

    fn copy(&mut self, cut: bool) {
        let l = self.picked();
        if let Place::Zip(..) = self.place() {
            return self.zip_out(ZipFor::Copy);
        }
        if l.is_empty() || self.tab().place == Place::Trash {
            return;
        }
        self.cut = if cut { l.iter().cloned().collect() } else { HashSet::new() };
        self.offer(&l, cut);
    }

    /// Puts files on the clipboard.
    fn offer(&mut self, l: &[PathBuf], cut: bool) {
        #[cfg(target_os = "linux")]
        if let Some(w) = &self.wl {
            w.copy(l, cut);
            return self.say(count(l.len(), if cut { "cut, ready to paste" } else { "copied, ready to paste" }));
        }
        let r = arboard::Clipboard::new().and_then(|mut c| c.set().file_list(l).map(|_| c));
        match r.map(|c| self.clip = Some(c)) {
            Ok(()) => self.say(count(l.len(), if cut { "cut, ready to paste" } else { "copied, ready to paste" })),
            Err(e) => self.say(format!("Couldn't copy: {e}")),
        }
    }

    /// Where new things go: this folder, or this place in a zip file.
    fn goal(&self) -> Option<PathBuf> {
        match self.place() {
            Place::Dir(d) => Some(d),
            Place::Zip(z, i) => Some(z.join(i)),
            Place::Trash => None,
        }
    }

    fn paste(&mut self) {
        let Some(to) = self.goal() else { return };
        #[cfg(target_os = "linux")]
        let got = match &self.wl {
            Some(w) => w.paste(),
            None => clip_files(&self.cut),
        };
        #[cfg(not(target_os = "linux"))]
        let got = clip_files(&self.cut);
        match got {
            Some((files, cut)) => {
                if cut && crate::packed::split(&to).is_none() {
                    self.cut.clear();
                    #[cfg(target_os = "linux")]
                    if let Some(w) = &self.wl {
                        w.clear();
                    }
                }
                self.transfer(files, to, cut);
            }
            None => self.paste_picture(to),
        }
    }

    /// A screenshot on the clipboard becomes a file.
    fn paste_picture(&mut self, to: PathBuf) {
        let Some(Ok(i)) = self.dir().map(|_| arboard::Clipboard::new().and_then(|mut c| c.get_image())) else { return self.say("There are no files to paste") };
        let Some(i) = image::RgbaImage::from_raw(i.width as u32, i.height as u32, i.bytes.into_owned()) else { return };
        let p = ops::free_name(&to, "Picture.png", false);
        match i.save(&p) {
            Ok(()) => {
                self.did(Undo::Made(vec![p.clone()]));
                self.s.pick_next = vec![p];
                self.load();
            }
            Err(e) => self.say(format!("Couldn't save the picture: {e}")),
        }
    }

    // ------------------------------------------------------------ dragging

    fn drag_out(&mut self, files: Vec<PathBuf>) {
        #[cfg(target_os = "linux")]
        if let Some(w) = &self.wl {
            w.drag(&files);
            self.held = Some(Held { files, outside: true });
            return;
        }
        #[cfg(windows)]
        {
            // returns when it is over; a drop into this window comes back as a dropped file
            plat::drag(&files);
            self.released = true;
            return;
        }
        #[allow(unreachable_code)]
        {
            self.held = Some(Held { files, outside: false });
        }
    }

    /// Move or copy, as every file manager does: same drive moves, another drive copies, Ctrl and Shift decide.
    fn moves(&self, files: &[PathBuf], to: &Path) -> bool {
        let m = self.ctx.input(|i| i.modifiers);
        if m.ctrl || m.shift {
            return m.shift;
        }
        files.first().is_some_and(|f| plat::same_drive(f, to))
    }

    fn drop_on(&mut self, files: Vec<PathBuf>, to: PathBuf, moving: Option<bool>) {
        // letting go where it was picked up is a change of mind, not a copy
        if files.iter().all(|f| f.parent() == Some(&to) || *f == to) {
            return;
        }
        let moving = moving.unwrap_or_else(|| self.moves(&files, &to));
        if to == trash_mark() {
            let cur = self.s.cur;
            if files.iter().all(|f| self.s.shown.iter().any(|e| e.path == *f)) {
                self.s.tabs[cur].picked = files.into_iter().collect();
                self.trash();
            }
            return;
        }
        self.transfer(files, to, moving);
    }

    /// Something a file can be dropped on, drawn by the caller. True while it is the target.
    fn drop_target(&mut self, r: Rect, to: &Path) -> bool {
        let at = match (&self.held, self.over) {
            (_, Some(p)) => Some(p),
            (Some(h), None) if !h.outside => self.ctx.pointer_latest_pos(),
            _ => None,
        };
        let on = at.is_some_and(|p| r.contains(p)) && self.held.as_ref().is_none_or(|h| !h.files.iter().any(|f| f == to));
        if on {
            self.target = Some(to.to_path_buf());
        }
        on
    }

    // ------------------------------------------------------------ messages

    fn hear(&mut self) {
        while let Ok(m) = self.recv.try_recv() {
            self.heard(m);
        }
        // one question at a time
        if self.dialog.is_none() && !self.waiting.is_empty() {
            let m = self.waiting.remove(0);
            self.heard(m);
        }
    }

    fn heard(&mut self, m: Msg) {
        match m {
            Msg::Peek(p, t, got) => {
                if let Some(x) = self.peek.as_mut().filter(|x| x.0 == p && x.1 == t) {
                    x.2 = got;
                }
            }
            Msg::Listed(n, r, t) => {
                let mut got = Some((r, t));
                self.both(|a| {
                    if a.s.round.load(Relaxed) == n {
                        if let Some((r, t)) = got.take() {
                            a.listed(r, t);
                        }
                    }
                });
            }
            Msg::Found(n, l, end) => {
                let mut got = Some(l);
                self.both(|a| {
                    if a.s.find.load(Relaxed) != n {
                        return;
                    }
                    a.s.shown.extend(got.take().into_iter().flatten());
                    a.s.searching = !end;
                    let picked = std::mem::take(&mut a.s.pick_next);
                    a.refilter();
                    a.s.pick_next = picked;
                    if end {
                        a.take_picks();
                    }
                });
            }
            Msg::Changed(id) => self.both(|a| {
                if a.s.id == id && !a.s.looking() {
                    a.load();
                }
            }),
            Msg::Drives(d) => self.drives = d,
            Msg::DriveOpen(Ok(p), tab) => {
                #[cfg(target_os = "linux")]
                if self.dialog.is_none() && plat::asleep(&p) {
                    self.dialog = Some(Dialog::HalfOff(ops::name_of(&p)));
                }
                if tab { self.new_tab(Place::Dir(p)) } else { self.go(Place::Dir(p)) }
            }
            Msg::DriveOpen(Err(e), _) | Msg::Say(e) => self.say(e),
            Msg::Done(id, what, out) => self.done(id, what, out),
            Msg::Programs(p, l) => self.programs = Some((p, l)),
            m @ (Msg::Ask(..) | Msg::Password(..)) if self.dialog.is_some() => self.waiting.push(m),
            Msg::Ask(from, to, reply) => match (Entry::of(&from), Entry::of(&to)) {
                (Some(from), Some(to)) => self.dialog = Some(Dialog::Ask { from, to, reply, all: false }),
                _ => {
                    let _ = reply.send(Answer::Skip);
                }
            },
            Msg::Zip(ZipFor::Copy, l) => self.offer(&l, false),
            Msg::Zip(_, l) => {
                for p in l.iter().take(20) {
                    // a program from a zip needs the files next to it, so that one is unpacked first
                    let r = if fsx::kind(&ops::name_of(p)) == Kind::Program { Err("Unpack the zip first to start a program in it".into()) } else { plat::open(p) };
                    if let Err(e) = r {
                        self.say(e);
                    }
                }
            }
            Msg::Update(v, sum) => self.update = Some((v, sum)),
            #[cfg(target_os = "linux")]
            Msg::Net(a, r, tab) => self.connected(a, r, tab),
            Msg::Dirs(d, l) => {
                if d == self.dirs.0 {
                    self.dirs.1 = l;
                }
            }
            Msg::Newest(None) => {
                self.checked = Some(("Could not check. Is the internet on?".into(), ACCENT));
                self.say("Could not check for updates. Is the internet on?");
            }
            Msg::Newest(Some((v, sum))) => {
                if !crate::update::newer(&v, crate::VERSION) {
                    self.checked = Some(("This is the newest version".into(), GREEN));
                    self.say(format!("Floppa Files {} is the newest version.", crate::VERSION));
                } else if crate::update::own_file().is_some() {
                    self.checked = Some((format!("{v} is there"), ACCENT));
                    self.say(format!("Floppa Files {v} is there. Click \"Update to {v}\" on the left."));
                    self.update = Some((v, sum));
                } else {
                    self.checked = Some((format!("{v} comes with the next system update"), ACCENT));
                    self.say(format!("Floppa Files {v} is there. It comes with the next update of your system."));
                }
            }
            Msg::Updated(r) => match r {
                Ok(()) => self.say("Updated. The new version runs from the next start on."),
                Err(e) => self.say(e),
            },
            Msg::Password(file, wrong) => self.dialog = Some(Dialog::Password { file, text: String::new(), wrong }),
            #[cfg(target_os = "linux")]
            Msg::Drag(e) => {
                use plat::wl::Event::*;
                match e {
                    Over(x, y) => self.over = Some(pos2(x, y)),
                    Left => self.over = None,
                    Dropped(..) => {}
                    DragEnd => self.held = None,
                    NotCut => self.cut.clear(),
                }
            }
        }
    }

    // ------------------------------------------------------------ keys

    /// Ctrl+V with only files on the clipboard: the window toolkit swallows the press, because it knows no files. What is
    /// left is a V that is let go without ever having been pressed.
    fn silent_paste(&mut self, ctx: &egui::Context) -> bool {
        let mut paste = false;
        ctx.input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Key { key: Key::V, pressed: true, .. } | egui::Event::Paste(_) | egui::Event::PasteImage(_) => self.v_known = true,
                    egui::Event::Key { key: Key::V, pressed: false, .. } => paste |= !std::mem::take(&mut self.v_known),
                    egui::Event::WindowFocused(_) => self.v_known = false,
                    _ => {}
                }
            }
        });
        paste
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let silent = self.silent_paste(ctx);
        if self.dialog.is_some() || self.s.rename.is_some() {
            return;
        }
        let ctrl = Modifiers::COMMAND;
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if hit(ctrl | Modifiers::SHIFT, Key::T) {
            match self.closed.pop() {
                Some(p) => self.new_tab(p),
                None => self.say("No tab was closed"),
            }
        }
        if hit(ctrl, Key::T) {
            self.new_tab(self.place());
        }
        if hit(ctrl, Key::W) {
            self.close_tab(self.s.cur);
        }
        // the longer one first: Ctrl+N also fits Ctrl+Shift+N
        if hit(ctrl | Modifiers::SHIFT, Key::N) {
            self.new_folder();
        }
        if hit(ctrl, Key::N) {
            self.new_window();
        }
        if hit(ctrl, Key::F) {
            self.s.focus_search = true;
        }
        if hit(ctrl, Key::L) {
            self.edit_path();
        }
        if hit(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) {
            self.switch((self.s.cur + self.s.tabs.len() - 1) % self.s.tabs.len());
        }
        if hit(Modifiers::CTRL, Key::Tab) {
            self.switch((self.s.cur + 1) % self.s.tabs.len());
        }
        if hit(Modifiers::ALT, Key::ArrowLeft) || ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
            self.step(false);
        }
        if hit(Modifiers::ALT, Key::ArrowRight) || ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2)) {
            self.step(true);
        }
        if hit(Modifiers::ALT, Key::ArrowUp) {
            self.up();
        }
        if hit(Modifiers::ALT, Key::P) {
            self.prefs.preview = !self.prefs.preview;
        }
        if hit(Modifiers::NONE, Key::F3) {
            self.split();
        }
        if self.other.is_some() && !ctx.egui_wants_keyboard_input() && hit(Modifiers::NONE, Key::Tab) {
            self.cross();
        }
        if hit(Modifiers::NONE, Key::F5) {
            self.load();
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if hit(ctrl, Key::H) {
            self.prefs.hidden = !self.prefs.hidden;
            self.both(|a| a.refilter());
        }
        if hit(ctrl, Key::A) {
            let all = self.s.shown.iter().map(|e| e.path.clone()).collect();
            let cur = self.s.cur;
            self.s.tabs[cur].picked = all;
        }
        if hit(ctrl | Modifiers::SHIFT, Key::Z) || hit(ctrl, Key::Y) {
            self.redo();
        }
        if hit(ctrl, Key::Z) {
            self.undo();
        }
        if hit(ctrl, Key::Num1) {
            self.prefs.grid = true;
        }
        if hit(ctrl, Key::Num2) {
            self.prefs.grid = false;
        }
        for (k, by) in [(Key::Plus, 16.0), (Key::Equals, 16.0), (Key::Minus, -16.0)] {
            if hit(ctrl, k) {
                self.prefs.zoom = (self.prefs.zoom + by).clamp(48.0, 256.0);
            }
        }
        if hit(Modifiers::SHIFT, Key::Delete) {
            self.ask_delete();
        }
        if hit(Modifiers::NONE, Key::Delete) {
            self.trash();
        }
        if hit(Modifiers::NONE, Key::F2) {
            self.start_rename();
        }
        if hit(Modifiers::ALT, Key::Enter) {
            self.info();
        }
        if hit(Modifiers::NONE, Key::Enter) {
            self.open_picked();
        }
        if hit(Modifiers::NONE, Key::Backspace) {
            self.up();
        }
        if hit(Modifiers::NONE, Key::Escape) {
            if self.s.looking() {
                self.stop_search();
                self.refilter();
            } else {
                let cur = self.s.cur;
                self.s.tabs[cur].picked.clear();
                self.cut.clear();
            }
        }
        let cols = if self.prefs.grid { self.s.columns as isize } else { 1 };
        let page = self.s.page as isize * cols;
        let far = self.s.shown.len() as isize;
        let moves = [(Key::ArrowDown, cols), (Key::ArrowUp, -cols), (Key::PageDown, page), (Key::PageUp, -page), (Key::Home, -far), (Key::End, far)];
        for (k, by) in moves.into_iter().chain(self.prefs.grid.then_some([(Key::ArrowRight, 1), (Key::ArrowLeft, -1)]).into_iter().flatten()) {
            let shift = hit(Modifiers::SHIFT, k);
            if (shift || hit(Modifiers::NONE, k)) && far > 0 {
                let to = self.s.cursor.map_or(if k == Key::End { far as usize - 1 } else { 0 }, |c| (c as isize + by).clamp(0, far - 1) as usize);
                self.s.see_picked = true;
                if shift {
                    self.pick_range(to, false);
                } else {
                    self.pick_only(to);
                }
            }
        }
        // copy, cut, paste come as events of their own; paste says nothing when only files are on the clipboard
        let (mut copy, mut cut, mut paste, mut typed) = (false, false, silent, String::new());
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                match e {
                    egui::Event::Copy => copy = true,
                    egui::Event::Cut => cut = true,
                    egui::Event::Paste(_) | egui::Event::PasteImage(_) => paste = true,
                    egui::Event::Text(t) if !t.starts_with(char::is_whitespace) => typed += t,
                    _ => return true,
                }
                false
            });
        });
        if copy || cut {
            self.copy(cut);
        }
        if paste {
            self.paste();
        }
        // Alt with a letter is a shortcut (AltGr, which types, comes with Ctrl on Windows and without Alt on Linux)
        if !typed.is_empty() && !ctx.input(|i| i.modifiers.alt && !i.modifiers.ctrl) {
            self.s.search += &typed;
            self.s.focus_search = true;
            self.s.search_since = Some(Instant::now());
        }
    }

    fn pick_range(&mut self, to: usize, add: bool) {
        let from = self.s.anchor.unwrap_or(to).min(self.s.shown.len().saturating_sub(1));
        let range: HashSet<PathBuf> = self.s.shown[from.min(to)..=from.max(to)].iter().map(|e| e.path.clone()).collect();
        let cur = self.s.cur;
        if add {
            self.s.tabs[cur].picked.extend(range);
        } else {
            self.s.tabs[cur].picked = range;
        }
        self.s.anchor = Some(from);
        self.s.cursor = Some(to);
    }

    fn new_window(&mut self) {
        let mut c = std::process::Command::new(crate::update::exe().unwrap_or("FloppaFiles".into()));
        c.args(self.dir());
        if let Ok(mut child) = c.spawn() {
            std::thread::spawn(move || child.wait());
        }
    }

    fn new_folder(&mut self) {
        if let Some(d) = self.dir() {
            self.dialog = Some(Dialog::New { name: ops::name_of(&ops::free_name(&d, "New folder", true)), folder: true });
        }
    }

    fn edit_path(&mut self) {
        self.typed = false;
        self.dirs = Default::default();
        self.s.typing = Some(self.dir().map_or_else(String::new, |d| d.to_string_lossy().into_owned()));
        self.s.focus_path = true;
    }

    fn typed_path(&mut self, t: &str) {
        let t = t.trim().trim_matches('"');
        #[cfg(target_os = "linux")]
        if let Some(a) = plat::net::address(t).filter(|_| t.contains("://") || t.starts_with("\\\\")) {
            return self.connect(a, None, false, false);
        }
        if t.contains("://") && !t.starts_with("file://") {
            if let Err(e) = plat::open_address(t) {
                self.say(e);
            }
            return;
        }
        let p = match t.strip_prefix('~') {
            Some(r) => plat::home().join(r.trim_start_matches(['/', '\\'])),
            None => plat::typed(t).unwrap_or_else(|| self.dir().unwrap_or_else(plat::home).join(t)),
        };
        if p.is_dir() {
            self.go(Place::Dir(p));
        } else if p.exists() {
            let dir = p.parent().unwrap_or(Path::new("/")).to_path_buf();
            self.go(Place::Dir(dir));
            self.s.pick_next.push(p);
        } else {
            self.say(format!("There is no \"{t}\""));
        }
    }

    fn info(&mut self) {
        let list = self.picked_entries();
        if self.dir().is_none() {
            return;
        }
        let e = match list.first().cloned().or_else(|| self.dir().and_then(|d| Entry::of(&d))) {
            Some(e) => e,
            None => return,
        };
        let sum: Arc<(AtomicU64, AtomicU64, AtomicBool)> = Arc::default();
        let stop: Arc<AtomicBool> = Arc::default();
        let paths: Vec<PathBuf> = if list.is_empty() { vec![e.path.clone()] } else { list.iter().map(|e| e.path.clone()).collect() };
        let (s, st, ctx) = (sum.clone(), stop.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let (b, n) = ops::measure(&paths, &st);
            s.0.store(b, Relaxed);
            s.1.store(n, Relaxed);
            s.2.store(true, Relaxed);
            ctx.request_repaint();
        });
        let rights = if list.len() == 1 { plat::rights(&e.path) } else { None };
        self.dialog = Some(Dialog::Info(Info { e, many: list.len(), sum, stop, rights, check: None }));
    }

    /// Opens an address on another thread; `heard` gets the answer.
    #[cfg(target_os = "linux")]
    fn connect(&mut self, a: String, login: Option<plat::net::Login>, trust: bool, tab: bool) {
        self.say(format!("Opening {}...", plat::net::name(&a)));
        let tell = self.teller();
        std::thread::spawn(move || {
            let r = plat::net::connect(&a, login.as_ref(), trust);
            tell(Msg::Net(a, r, tab));
        });
    }

    #[cfg(target_os = "linux")]
    fn connected(&mut self, a: String, r: plat::net::Answer, tab: bool) {
        use plat::net::Answer::*;
        // the dialog may have been closed meanwhile: then only a success counts
        let open = matches!(&self.dialog, Some(Dialog::Net(_)));
        let mut n = match self.dialog.take() {
            Some(Dialog::Net(n)) => n,
            other => {
                self.dialog = other;
                Net { address: a.clone(), tab, ..Net::default() }
            }
        };
        n.busy = false;
        match r {
            Open(p, full) => {
                self.message = None;
                let phone = plat::net::phone(&p);
                if !phone && !self.prefs.net.contains(&full) {
                    // the same place without a name, or with another one
                    let bare = |a: &str| a.split_once("://").map(|(k, r)| (k.to_string(), r.split_once('@').map_or(r, |x| x.1).to_string()));
                    self.prefs.net.retain(|x| bare(x) != bare(&full));
                    self.prefs.net.push(full);
                    plat::net::keep(&self.prefs.net);
                }
                if phone && std::fs::read_dir(&p).is_ok_and(|mut d| d.next().is_none()) {
                    self.say("The phone shows nothing yet. Unlock it and allow the access, or choose \"File transfer\" in its USB message.");
                }
                if tab { self.new_tab(Place::Dir(p)) } else { self.go(Place::Dir(p)) }
                let tell = self.teller();
                std::thread::spawn(move || tell(Msg::Drives(plat::drives())));
                return;
            }
            Failed(e) if !open => return self.say(e),
            Failed(e) => n.say = e,
            Login(wrong) => {
                (n.ask, n.ready) = (true, false);
                n.say = if wrong { "The name or the password is wrong.".into() } else { String::new() };
                if let Some((u, _)) = a.split_once("://").and_then(|x| x.1.split_once('@')).filter(|_| n.login.user.is_empty()) {
                    n.login.user = plat::decode(u).to_string_lossy().into_owned();
                }
            }
            Trust(q) => (n.trust, n.say) = (true, q),
            Shares(l) => (n.shares, n.say) = (l, String::new()),
        }
        self.message = None;
        n.address = a;
        if self.dialog.is_none() {
            self.dialog = Some(Dialog::Net(n));
        }
    }

    fn open_drive(&mut self, d: &Drive, tab: bool) {
        if let Some(p) = &d.at {
            return if tab { self.new_tab(Place::Dir(p.clone())) } else { self.go(Place::Dir(p.clone())) };
        }
        #[cfg(target_os = "linux")]
        if d.what != plat::What::Disk {
            return self.connect(d.id.clone(), None, false, tab);
        }
        self.say(format!("Opening {}...", d.name));
        let (tell, id) = (self.teller(), d.id.clone());
        std::thread::spawn(move || {
            let r = plat::mount(&id);
            tell(Msg::Drives(plat::drives()));
            tell(Msg::DriveOpen(r, tab));
        });
    }

    fn eject(&mut self, d: Drive) {
        // the window must not be the program that keeps it busy
        if let Some(at) = &d.at {
            self.both(|a| {
                for i in 0..a.s.tabs.len() {
                    if a.s.tabs[i].place.dir().is_some_and(|p| p.starts_with(at)) {
                        a.s.tabs[i].place = Place::Dir(plat::home());
                        if i == a.s.cur {
                            a.arrive();
                        }
                    }
                }
            });
        }
        self.say(if d.what == plat::What::Net { format!("Closing {}...", d.name) } else { format!("Finishing {}, don't unplug it yet...", d.name) });
        let tell = self.teller();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let r = plat::eject(&d);
            tell(Msg::Drives(plat::drives()));
            tell(Msg::Say(match r {
                Ok(()) if d.removable && d.what != plat::What::Net => format!("{} can be unplugged now", d.name),
                Ok(()) => format!("{} is closed", d.name),
                Err(e) => e,
            }));
        });
    }

    // ------------------------------------------------------------ the rail on the left

    fn rail(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(8.0);
            for (name, p) in self.places.clone() {
                let g = match name.as_str() {
                    "Home" => Glyph::Home,
                    "Desktop" => Glyph::Desktop,
                    "Downloads" => Glyph::Download,
                    "Documents" => Glyph::Document,
                    "Pictures" => Glyph::Picture,
                    "Videos" => Glyph::Video,
                    "Music" => Glyph::Music,
                    _ => Glyph::Games,
                };
                self.rail_place(ui, g, &name, &p);
            }
            let mut unpin = None;
            if !self.prefs.pins.is_empty() {
                rail_title(ui, "Pinned");
            }
            for p in self.prefs.pins.clone() {
                let r = self.rail_place(ui, Glyph::Pin, &ops::name_of(&p), &p);
                r.context_menu(|ui| {
                    if ui.button("Remove from here").clicked() {
                        unpin = Some(p.clone());
                    }
                });
            }
            if let Some(p) = unpin {
                self.prefs.pins.retain(|x| *x != p);
            }
            rail_title(ui, "Drives");
            for d in self.drives.clone().iter().filter(|d| d.what != plat::What::Net) {
                self.rail_drive(ui, d);
            }
            #[cfg(target_os = "linux")]
            if plat::net::there() {
                rail_title(ui, "Network");
                let mut gone = None;
                for d in self.drives.clone().iter().filter(|d| d.what == plat::What::Net) {
                    self.rail_drive(ui, d).context_menu(|ui| {
                        if d.at.is_some() && ui.button("Close").clicked() {
                            self.eject(d.clone());
                        }
                        if ui.button("Remove from here").clicked() {
                            gone = Some(d.clone());
                        }
                    });
                }
                if let Some(d) = gone {
                    self.prefs.net.retain(|a| *a != d.id);
                    plat::net::keep(&self.prefs.net);
                    self.drives.retain(|x| x.id != d.id);
                    let id = d.id.clone();
                    std::thread::spawn(move || plat::net::forget(&id));
                    if d.at.is_some() {
                        self.eject(d);
                    }
                }
                let (r, resp) = rail_row(ui, 32.0);
                rail_paint(ui, r, false, resp.hovered());
                icons::glyph(ui.painter(), Glyph::Plus, pos2(r.left() + 26.0, r.center().y), DIM);
                line_text(ui, pos2(r.left() + 46.0, r.center().y), r.width() - 56.0, "Connect...", 14.0, DIM);
                if resp.clicked() {
                    self.dialog = Some(Dialog::Net(Net::default()));
                }
            }
            ui.add_space(10.0);
            let on = self.tab().place == Place::Trash;
            let (r, resp) = rail_row(ui, 32.0);
            let target = self.drop_target(r, &trash_mark());
            rail_paint(ui, r, on, resp.hovered() || target);
            icons::glyph(ui.painter(), Glyph::Trash, pos2(r.left() + 26.0, r.center().y), if on { TEXT } else { DIM });
            ui.painter().text(pos2(r.left() + 46.0, r.center().y), Align2::LEFT_CENTER, "Trash", FontId::proportional(14.0), TEXT);
            if resp.clicked() {
                self.go(Place::Trash);
            }
            resp.context_menu(|ui| {
                if ui.button("Empty the trash").clicked() {
                    self.dialog = Some(Dialog::EmptyTrash);
                }
            });
            if let Some((v, sum)) = self.update.clone() {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    if ui.button(RichText::new(format!("Update to {v}")).color(ACCENT)).clicked() {
                        self.update = None;
                        self.say("Downloading the new version...");
                        let tell = self.teller();
                        std::thread::spawn(move || {
                            let r = crate::update::own_file().ok_or("The system updates this program".to_string()).and_then(|p| crate::update::put_in(&p, &sum));
                            tell(Msg::Updated(r));
                        });
                    }
                });
            }
            ui.add_space(8.0);
        });
    }

    fn rail_place(&mut self, ui: &mut Ui, g: Glyph, name: &str, p: &Path) -> egui::Response {
        let on = self.tab().place.dir() == Some(p);
        let (r, resp) = rail_row(ui, 32.0);
        let target = self.drop_target(r, p);
        rail_paint(ui, r, on, resp.hovered() || target);
        icons::glyph(ui.painter(), g, pos2(r.left() + 26.0, r.center().y), if on || target { ACCENT } else { DIM });
        line_text(ui, pos2(r.left() + 46.0, r.center().y), r.width() - 56.0, name, 14.0, TEXT);
        if resp.clicked() {
            self.go(Place::Dir(p.to_path_buf()));
        }
        if resp.middle_clicked() {
            self.new_tab(Place::Dir(p.to_path_buf()));
        }
        resp
    }

    fn rail_drive(&mut self, ui: &mut Ui, d: &Drive) -> egui::Response {
        let on = d.at.as_deref().is_some_and(|a| self.tab().place.dir() == Some(a));
        let (r, resp) = rail_row(ui, if d.at.is_some() { 46.0 } else { 32.0 });
        let target = d.at.as_deref().is_some_and(|a| self.drop_target(r, a));
        rail_paint(ui, r, on, resp.hovered() || target);
        let y = if d.at.is_some() { r.top() + 15.0 } else { r.center().y };
        let can_eject = d.at.is_some() && d.at.as_deref() != Some(&plat::computer()) && (d.removable || !cfg!(windows));
        icons::glyph(ui.painter(), match d.what {
            plat::What::Net => Glyph::Net,
            plat::What::Phone => Glyph::Phone,
            _ if d.removable => Glyph::Stick,
            _ => Glyph::Drive,
        }, pos2(r.left() + 26.0, y + 1.0), if on { ACCENT } else { DIM });
        line_text(ui, pos2(r.left() + 46.0, y), r.width() - if can_eject { 84.0 } else { 58.0 }, &d.name, 14.0, if d.at.is_some() { TEXT } else { DIM });
        if d.at.is_some() && d.total > 0 {
            let bar = Rect::from_min_size(pos2(r.left() + 46.0, r.top() + 27.0), vec2(r.width() - 62.0, 4.0));
            let used = 1.0 - d.free as f32 / d.total as f32;
            ui.painter().rect_filled(bar, 2.0, LINE);
            let col = if used > 0.95 { Color32::from_rgb(0xFF, 0x5C, 0x5C) } else if used > 0.88 { Color32::from_rgb(0xF5, 0xC5, 0x42) } else { ACCENT };
            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * used.clamp(0.0, 1.0), 4.0)), 2.0, col);
            ui.painter().text(pos2(bar.left(), r.top() + 38.5), Align2::LEFT_CENTER, format!("{} free", fsx::size(d.free)), FontId::proportional(10.5), DIM);
        }
        let mut eject = false;
        if can_eject {
            let b = Rect::from_center_size(pos2(r.right() - 22.0, y), vec2(24.0, 24.0));
            let br = ui.interact(b, ui.scope_id().with(("eject", &d.id)), Sense::click()).on_hover_text(if d.removable && d.what != plat::What::Net { "Finish, so it can be unplugged" } else { "Close this drive" });
            icons::glyph(ui.painter(), Glyph::Eject, b.center(), if br.hovered() { TEXT } else { DIM });
            eject = br.clicked();
        }
        if eject {
            self.eject(d.clone());
        } else if resp.clicked() || resp.middle_clicked() {
            self.open_drive(d, resp.middle_clicked());
        }
        resp
    }

    // ------------------------------------------------------------ the top

    fn tab_row(&mut self, ui: &mut Ui) {
        let (mut go, mut close) = (None, None);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let w = ((ui.available_width() - 40.0) / self.s.tabs.len() as f32 - 4.0).clamp(60.0, 200.0);
            for i in 0..self.s.tabs.len() {
                let on = i == self.s.cur;
                let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                let p = self.s.tabs[i].place.dir().map(Path::to_path_buf);
                let target = p.is_some_and(|p| self.drop_target(r, &p));
                ui.painter().rect_filled(r, 6.0, if on { HOVER } else if resp.hovered() || target { RAIL } else { BG });
                if on {
                    ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 8.0, r.bottom() - 2.0), pos2(r.right() - 8.0, r.bottom())), 1.0, ACCENT);
                }
                line_text(ui, pos2(r.left() + 10.0, r.center().y), w - 36.0, &self.s.tabs[i].place.title(), 13.0, if on { TEXT } else { DIM });
                let x = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(20.0, 20.0));
                let xr = ui.interact(x, ui.scope_id().with(("x", i)), Sense::click());
                if xr.hovered() {
                    ui.painter().rect_filled(x, 4.0, LINE);
                }
                icons::glyph(ui.painter(), Glyph::Close, x.center(), if xr.hovered() { TEXT } else { DIM });
                if xr.clicked() || resp.middle_clicked() {
                    close = Some(i);
                } else if resp.clicked() {
                    go = Some(i);
                }
            }
            if tool(ui, Glyph::Plus, true, false, "New tab (Ctrl+T)").clicked() {
                let p = self.place();
                self.s.tabs.push(Tab::new(p));
                go = Some(self.s.tabs.len() - 1);
            }
        });
        if let Some(i) = close {
            self.close_tab(i);
        } else if let Some(i) = go {
            self.switch(i);
        }
        ui.add_space(4.0);
    }

    fn bar(&mut self, ui: &mut Ui) {
        let narrow = ui.available_width() < 560.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let t = self.tab();
            let (b, f, u) = (!t.back.is_empty(), !t.fwd.is_empty(), t.place.dir().map_or(t.place != Place::Trash, |d| d.parent().is_some()));
            if tool(ui, Glyph::Back, b, false, "Back (Alt+Left)").clicked() {
                self.step(false);
            }
            if tool(ui, Glyph::Forward, f, false, "Forward (Alt+Right)").clicked() {
                self.step(true);
            }
            if tool(ui, Glyph::Up, u, false, "Up one folder (Backspace)").clicked() {
                self.up();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = tool(ui, Glyph::More, true, false, "More");
                egui::Popup::menu(&more).show(|ui| self.more_menu(ui));
                // with two folders the path needs the room; the menu has these as well
                if !narrow {
                    if tool(ui, Glyph::List, true, !self.prefs.grid, "List (Ctrl+2)").clicked() {
                        self.prefs.grid = false;
                    }
                    if tool(ui, Glyph::Grid, true, self.prefs.grid, "Pictures (Ctrl+1)").clicked() {
                        self.prefs.grid = true;
                    }
                    if tool(ui, Glyph::NewFolder, self.dir().is_some(), false, "New folder (Ctrl+Shift+N)").clicked() {
                        self.new_folder();
                    }
                }
                ui.add_space(4.0);
                if self.dir().is_some() {
                    let o = self.s.only;
                    let f = tool(ui, Glyph::Filter, true, o.on() || o.inside, "Search by kind, size or date, or inside files");
                    egui::Popup::menu(&f).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| self.filter_menu(ui));
                }
                let hint = "Search here and below";
                let e = ui.add(egui::TextEdit::singleline(&mut self.s.search).hint_text(hint).desired_width((ui.available_width() - 200.0).clamp(100.0, if narrow { 130.0 } else { 200.0 })).margin(egui::Margin::symmetric(10, 7)));
                if std::mem::take(&mut self.s.focus_search) {
                    e.request_focus();
                    // typing goes on after what is there
                    if let Some(mut s) = egui::TextEdit::load_state(ui.ctx(), e.id) {
                        s.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(self.s.search.chars().count()))));
                        s.store(ui.ctx(), e.id);
                    }
                }
                if e.changed() {
                    self.s.search_since = Some(Instant::now());
                }
                if e.has_focus() && ui.input(|i| i.key_pressed(Key::ArrowDown)) || e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    e.surrender_focus();
                    self.pick_only(0);
                }
                if e.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.stop_search();
                    self.refilter();
                }
                ui.add_space(4.0);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                self.path(ui, r, resp);
            });
        });
        if let Some(t) = self.s.search_since {
            // a moment after the last letter
            if t.elapsed() > Duration::from_millis(180) {
                if self.s.search != self.s.searched {
                    self.search_now();
                }
                self.s.search_since = None;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(60));
            }
        }
    }

    /// Folders that fit what is being typed. They are read on another thread and are there a moment later.
    fn suggest(&mut self, t: &str) -> Vec<String> {
        if !self.typed || t.contains("://") {
            return vec![];
        }
        let cut = t.rfind(['/', std::path::MAIN_SEPARATOR]).map_or(0, |i| i + 1);
        let (base, start) = t.split_at(cut);
        let dir = match base.strip_prefix('~') {
            Some(r) => plat::home().join(r.trim_start_matches(['/', '\\'])),
            None => self.dir().unwrap_or_else(plat::home).join(base),
        };
        if dir != self.dirs.0 {
            self.dirs = (dir.clone(), vec![], None);
            let tell = self.teller();
            std::thread::spawn(move || {
                let mut l: Vec<String> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
                l.sort_by(|a, b| fsx::natural(&a.to_lowercase(), &b.to_lowercase()));
                tell(Msg::Dirs(dir, l));
            });
        }
        let low = start.to_lowercase();
        let l: Vec<String> = self.dirs.1.iter().filter(|n| n.to_lowercase().starts_with(&low) && (!n.starts_with('.') || low.starts_with('.'))).take(10).cloned().collect();
        if l.len() == 1 && l[0] == start { vec![] } else { l }
    }

    /// Where we are, each part a button; a click next to them makes it text.
    fn path(&mut self, ui: &mut Ui, r: Rect, resp: egui::Response) {
        if let Some(mut t) = self.s.typing.take() {
            let list = self.suggest(&t);
            let step = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
            if !list.is_empty() {
                let at = self.dirs.2;
                if step(Key::ArrowDown) {
                    self.dirs.2 = Some(at.map_or(0, |a| (a + 1) % list.len()));
                }
                if step(Key::ArrowUp) {
                    self.dirs.2 = Some(at.map_or(list.len() - 1, |a| (a + list.len() - 1) % list.len()));
                }
            }
            let mut take = step(Key::Tab).then(|| list.get(self.dirs.2.unwrap_or(0)).cloned()).flatten();
            if self.dirs.2.is_some_and(|a| a < list.len()) && step(Key::Enter) {
                take = list.get(self.dirs.2.unwrap()).cloned();
            }
            if !list.is_empty() {
                egui::Area::new(ui.scope_id().with("folders")).order(egui::Order::Foreground).fixed_pos(r.left_bottom() + vec2(0.0, 4.0)).show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(r.width().min(420.0) - 14.0);
                        for (i, n) in list.iter().enumerate() {
                            // at the press: the click would come after the text has lost the keyboard
                            let b = ui.selectable_label(self.dirs.2 == Some(i), n);
                            if b.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()) {
                                take = Some(n.clone());
                            }
                        }
                    });
                });
            }
            let e = ui.put(r, egui::TextEdit::singleline(&mut t).lock_focus(true).margin(egui::Margin::symmetric(10, 7)));
            if e.changed() {
                self.typed = true;
                self.dirs.2 = None;
            }
            if let Some(n) = take {
                let cut = t.rfind(['/', std::path::MAIN_SEPARATOR]).map_or(0, |i| i + 1);
                t.truncate(cut);
                t += &n;
                t.push(std::path::MAIN_SEPARATOR);
                self.dirs.2 = None;
                e.request_focus();
                let mut s = egui::TextEdit::load_state(ui.ctx(), e.id).unwrap_or_default();
                s.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(t.chars().count()))));
                s.store(ui.ctx(), e.id);
                self.s.typing = Some(t);
                return;
            }
            if std::mem::take(&mut self.s.focus_path) {
                e.request_focus();
                if let Some(mut s) = egui::TextEdit::load_state(ui.ctx(), e.id) {
                    s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(t.chars().count()))));
                    s.store(ui.ctx(), e.id);
                }
            }
            if e.lost_focus() {
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.typed_path(&t);
                }
            } else {
                self.s.typing = Some(t);
            }
            return;
        }
        ui.painter().rect_filled(r, 6.0, Color32::from_rgb(0x14, 0x14, 0x17));
        let mut parts: Vec<(String, PathBuf)> = vec![];
        if let Some(d) = self.dir() {
            let mut p = Some(d.as_path());
            while let Some(x) = p {
                #[cfg(target_os = "linux")]
                if let Some(n) = plat::net::title(x) {
                    parts.push((n, x.to_path_buf()));
                    break;
                }
                let root = x.parent().is_none();
                let name = if x == plat::home() { "Home".into() } else if root { self.drives.first().filter(|_| !cfg!(windows)).map_or_else(|| ops::name_of(x), |d| d.name.clone()) } else { ops::name_of(x) };
                parts.push((name, x.to_path_buf()));
                if x == plat::home() {
                    break;
                }
                p = x.parent();
            }
        } else {
            let t = match self.place() {
                Place::Zip(z, i) => [vec![ops::name_of(&z)], i.iter().map(|p| p.to_string_lossy().into_owned()).collect()].concat().join("  >  "),
                p => p.title(),
            };
            line_text(ui, pos2(r.left() + 12.0, r.center().y), r.width() - 20.0, &t, 14.0, TEXT);
        }
        // from the right, so that where we are is always there
        let font = FontId::proportional(14.0);
        let (mut width, mut fit) = (24.0, 0);
        for (n, _) in &parts {
            width += ui.painter().layout_no_wrap(n.clone(), font.clone(), TEXT).size().x + 26.0;
            if width > r.width() && fit > 0 {
                break;
            }
            fit += 1;
        }
        let mut x = r.left() + 6.0;
        let mut go = None;
        if fit < parts.len() {
            ui.painter().text(pos2(x + 4.0, r.center().y), Align2::LEFT_CENTER, "...", font.clone(), DIM);
            x += 20.0;
        }
        for (i, (n, p)) in parts[..fit].iter().enumerate().rev() {
            let w = (ui.painter().layout_no_wrap(n.clone(), font.clone(), TEXT).size().x + 12.0).min(r.right() - x);
            let b = Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(w, r.height() - 6.0));
            let br = ui.interact(b, ui.scope_id().with(("part", i)), Sense::click());
            let target = self.drop_target(b, p);
            if br.hovered() || target {
                ui.painter().rect_filled(b, 4.0, LINE);
            }
            line_text(ui, pos2(x + 6.0, r.center().y), w - 6.0, n, 14.0, if i == 0 { TEXT } else { DIM });
            if br.clicked() {
                go = Some(p.clone());
            }
            x += w;
            if i > 0 {
                icons::glyph(ui.painter(), Glyph::Forward, pos2(x + 7.0, r.center().y), Color32::from_rgb(0x55, 0x55, 0x5C));
                x += 14.0;
            }
        }
        if let Some(p) = go {
            self.go(Place::Dir(p));
        } else if resp.clicked() {
            self.edit_path();
        }
    }

    fn more_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(230.0);
        if item(ui, "New folder", "Ctrl+Shift+N") {
            self.new_folder();
        }
        if item(ui, if self.prefs.grid { "Show as a list" } else { "Show as pictures" }, if self.prefs.grid { "Ctrl+2" } else { "Ctrl+1" }) {
            self.prefs.grid = !self.prefs.grid;
        }
        if item(ui, if self.other.is_some() { "One folder again" } else { "Two folders side by side" }, "F3") {
            self.split();
        }
        if item(ui, if self.prefs.preview { "Hide the preview" } else { "Preview of the selected file" }, "Alt+P") {
            self.prefs.preview = !self.prefs.preview;
        }
        ui.separator();
        self.sort_menu(ui);
        ui.separator();
        if ui.checkbox(&mut self.prefs.hidden, "Show hidden files (Ctrl+H)").changed() {
            self.both(|a| a.refilter());
        }
        if self.prefs.grid {
            ui.horizontal(|ui| {
                ui.label("Size");
                ui.add(egui::Slider::new(&mut self.prefs.zoom, 48.0..=256.0).show_value(false));
            });
        }
        ui.separator();
        if ui.button("New tab (Ctrl+T)").clicked() {
            self.new_tab(self.place());
        }
        if ui.button("New window (Ctrl+N)").clicked() {
            self.new_window();
        }
        ui.separator();
        if crate::update::own_file().is_some() {
            if ui.checkbox(&mut self.prefs.updates, "Update automatically").on_hover_text("Looks once a day. The new version counts from the next start").changed() {
                self.prefs.asked = true;
            }
        }
        if ui.button("Check for updates").clicked() {
            self.say("Looking for updates...");
            let tell = self.teller();
            std::thread::spawn(move || tell(Msg::Newest(crate::update::newest())));
        }
        ui.label(RichText::new(format!("Floppa Files {}", crate::VERSION)).small().color(DIM));
        if let Some((t, c)) = &self.checked {
            ui.label(RichText::new(t).small().color(*c));
        }
        ui.label(RichText::new("Made by KianFloppa").small().color(DIM));
    }

    fn sort_menu(&mut self, ui: &mut Ui) {
        let mut new = None;
        ui.label(RichText::new("Sort by").small().color(DIM));
        for (s, n) in [(Sort::Name, "Name"), (Sort::Date, "Date"), (Sort::Kind, "Kind"), (Sort::Size, "Size")] {
            if ui.radio(self.prefs.sort == s, n).clicked() {
                new = Some(s);
            }
        }
        if let Some(s) = new {
            self.sort_by(s);
        }
    }

    fn filter_menu(&mut self, ui: &mut Ui) {
        use fsx::Kind::*;
        let old = self.s.only;
        let o = &mut self.s.only;
        ui.checkbox(&mut o.inside, "Look inside files too").on_hover_text("Finds the words in text, Word, Excel, PowerPoint and LibreOffice files. Slower.");
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Kind").small().color(DIM));
                for (k, n) in [(None, "Any"), (Some(Folder), "Folders"), (Some(Picture), "Pictures"), (Some(Video), "Videos"), (Some(Music), "Music"), (Some(Document), "Documents"), (Some(Packed), "Packed files"), (Some(Program), "Programs")] {
                    ui.radio_value(&mut o.kind, k, n);
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Size").small().color(DIM));
                for (b, n) in [(0, "Any"), (10 << 20, "Over 10 MB"), (100 << 20, "Over 100 MB"), (1 << 30, "Over 1 GB"), (10 << 30, "Over 10 GB")] {
                    ui.radio_value(&mut o.size, b, n);
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Changed").small().color(DIM));
                for (d, n) in [(0, "Any time"), (1, "Last 24 hours"), (7, "Last 7 days"), (30, "Last 30 days"), (365, "Last year")] {
                    ui.radio_value(&mut o.days, d, n);
                }
            });
        });
        ui.add_space(4.0);
        if ui.add_enabled(*o != Default::default(), egui::Button::new("Reset")).clicked() {
            *o = Default::default();
        }
        if *o != old {
            self.search_now();
        }
    }

    fn sort_by(&mut self, s: Sort) {
        if self.prefs.sort == s {
            self.prefs.desc = !self.prefs.desc;
        } else {
            self.prefs.sort = s;
            // newest and biggest first is what one looks for
            self.prefs.desc = matches!(s, Sort::Date | Sort::Size);
        }
        let (by, desc) = (self.prefs.sort, self.prefs.desc);
        self.both(|a| {
            fsx::sort(&mut a.s.shown, by, desc);
            a.s.cursor = None;
        });
    }

    // ------------------------------------------------------------ the folder

    fn folder(&mut self, ui: &mut Ui) {
        if !self.prefs.grid {
            self.heads(ui);
        }
        let area = ui.available_rect_before_wrap();
        let grid = self.prefs.grid;
        let zoom = self.prefs.zoom;
        let width = area.width() - 10.0;
        let (cols, cell) = if grid {
            let cols = ((width / (zoom + 34.0)) as usize).max(1);
            (cols, vec2(width / cols as f32, zoom + if !self.s.looking() { 50.0 } else { 62.0 }))
        } else {
            (1, vec2(width, ROW))
        };
        self.s.columns = cols;
        self.s.page = ((area.height() / cell.y) as usize).max(1);
        let rows = self.s.shown.len().div_ceil(cols);
        let height = (rows as f32 * cell.y + 24.0).max(area.height());
        // Ctrl and the wheel: bigger and smaller
        let inside = ui.rect_contains_pointer(area);
        let wheel = ui.input(|i| if i.modifiers.command && inside { i.zoom_delta() } else { 1.0 });
        if grid && wheel != 1.0 {
            self.prefs.zoom = (zoom * wheel).clamp(48.0, 256.0);
        }
        let cur = self.s.cur;
        let mut scroll = egui::ScrollArea::vertical().id_salt(("folder", cur)).auto_shrink(false).animated(false).scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() });
        if self.s.see_picked && !self.s.shown.is_empty() {
            self.s.see_picked = false;
            let mut at = self.s.tabs[cur].scroll;
            if let Some(c) = self.s.cursor {
                let top = (c / cols) as f32 * cell.y;
                at = at.min(top).max(top + cell.y - area.height() + 8.0);
            }
            scroll = scroll.vertical_scroll_offset(at.max(0.0));
        }
        let out = scroll.show_viewport(ui, |ui, view| {
            ui.set_height(height);
            ui.set_width(width);
            let origin = ui.min_rect().min;
            let clip = ui.clip_rect();
            let resp = ui.interact(clip, ui.scope_id().with("files"), Sense::click_and_drag());
            let rect_of = |i: usize| Rect::from_min_size(origin + vec2((i % cols) as f32 * cell.x, (i / cols) as f32 * cell.y), cell);
            let len = self.s.shown.len();
            let at = |p: Pos2| {
                let v = p - origin;
                if v.x < 0.0 || v.y < 0.0 || v.x >= cell.x * cols as f32 {
                    return None;
                }
                let i = (v.y / cell.y) as usize * cols + (v.x / cell.x) as usize;
                // between two pictures is empty space, there a box can start
                let hit = if grid { rect_of(i).shrink2(vec2(((cell.x - zoom) / 2.0 - 8.0).max(3.0), 3.0)) } else { rect_of(i) };
                (i < len && hit.contains(p)).then_some(i)
            };
            self.mouse(ui, &resp, &at, &rect_of, origin);

            // painting: only what is on screen (the click may just have opened another folder)
            let len = self.s.shown.len();
            let first = (view.top() / cell.y).floor().max(0.0) as usize * cols;
            let last = (((view.bottom() / cell.y).ceil().max(0.0) as usize + 1) * cols).min(len);
            let hover = if self.dialog.is_none() && self.s.box_from.is_none() && self.held.is_none() && resp.hovered() { ui.input(|i| i.pointer.hover_pos()).and_then(at).filter(|i| *i < len) } else { None };
            // thumbnails are asked for from the bottom, because the last asked is made first
            for i in (first..last).rev() {
                let r = rect_of(i);
                self.one(ui, i, r, hover == Some(i), grid, zoom);
            }
            if let Some(from) = self.s.box_from {
                if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                    let b = Rect::from_two_pos(origin + from.to_vec2(), p).intersect(clip);
                    ui.painter().rect(b, 2.0, Color32::from_rgba_unmultiplied(0xE0, 0x6C, 0x4C, 30), Stroke::new(1.0, ACCENT), StrokeKind::Inside);
                }
            }
            if self.dialog.is_none() {
                resp.context_menu(|ui| self.menu(ui));
            }
        });
        self.s.tabs[cur].scroll = out.state.clamped_offset().y;
        // dropped anywhere that is not a folder: into this folder
        if let Some(d) = self.goal() {
            if self.target.is_none() && self.drop_target(area, &d) {
                ui.painter().rect_stroke(area.shrink(2.0), 6.0, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
            }
        }
        if self.s.shown.is_empty() {
            let text = match (&self.s.error, self.s.loading || self.s.searching) {
                (Some(e), _) => format!("This folder can't be opened: {e}"),
                (_, true) => String::new(),
                _ if self.s.looking() => "Nothing found".into(),
                _ if self.tab().place == Place::Trash => "The trash is empty".into(),
                _ if self.s.all.iter().any(|e| e.hidden) => "Only hidden files here".into(),
                _ => "This folder is empty".into(),
            };
            ui.painter().text(area.center(), Align2::CENTER_CENTER, text, FontId::proportional(15.0), DIM);
        }
    }

    fn mouse(&mut self, ui: &mut Ui, resp: &egui::Response, at: &dyn Fn(Pos2) -> Option<usize>, rect_of: &dyn Fn(usize) -> Rect, origin: Pos2) {
        let (m, pressed, pos) = ui.input(|i| (i.modifiers, i.pointer.primary_pressed(), i.pointer.latest_pos()));
        let cur = self.s.cur;
        if self.dialog.is_some() {
            return;
        }
        let on = pos.filter(|_| resp.contains_pointer()).and_then(at);
        if pressed && resp.contains_pointer() {
            // where it was pressed, not where a fast hand is by now
            let on = ui.input(|i| i.pointer.press_origin()).map_or(on, at);
            if let Some(r) = self.s.rename.take() {
                self.finish_rename(r);
            }
            ui.memory_mut(|m| m.stop_text_input());
            self.s.pressed_on = on;
            // pressing one of several selected keeps them, so they can be dragged together
            if let Some(i) = on {
                if !m.command && !m.shift && !self.s.tabs[cur].picked.contains(&self.s.shown[i].path) {
                    self.pick_only(i);
                }
            }
        }
        if resp.clicked() {
            match on {
                Some(i) if m.shift => self.pick_range(i, m.command),
                Some(i) if m.command => {
                    let p = self.s.shown[i].path.clone();
                    let picked = &mut self.s.tabs[cur].picked;
                    if !picked.remove(&p) {
                        picked.insert(p);
                    }
                    (self.s.cursor, self.s.anchor) = (Some(i), Some(i));
                }
                Some(i) => self.pick_only(i),
                None if !m.command && !m.shift => self.s.tabs[cur].picked.clear(),
                None => {}
            }
        }
        if resp.double_clicked() && on.is_some() && !m.command && !m.shift {
            self.open_picked();
        }
        if resp.middle_clicked() {
            if let Some(e) = on.map(|i| self.s.shown[i].clone()).filter(|e| e.dir) {
                self.s.tabs.push(Tab::new(Place::Dir(e.path)));
            }
        }
        if resp.secondary_clicked() {
            match on {
                Some(i) if !self.s.tabs[cur].picked.contains(&self.s.shown[i].path) => self.pick_only(i),
                None => self.s.tabs[cur].picked.clear(),
                _ => {}
            }
            self.programs = None;
            if let [p] = &self.picked()[..] {
                let (tell, p) = (self.teller(), p.clone());
                std::thread::spawn(move || {
                    let l = plat::programs(&p);
                    tell(Msg::Programs(p, l));
                });
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if self.s.pressed_on.is_some() {
                let l = self.picked();
                if let Place::Zip(..) = self.place() {
                    self.zip_out(ZipFor::Drag);
                } else if !l.is_empty() && self.tab().place != Place::Trash {
                    self.drag_out(l);
                }
            } else if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                self.s.box_from = Some(p - origin.to_vec2());
                self.s.box_before = if m.command || m.shift { self.s.tabs[cur].picked.clone() } else { HashSet::new() };
            }
        }
        if let (Some(from), Some(p)) = (self.s.box_from, pos) {
            if ui.input(|i| i.pointer.primary_down()) {
                let b = Rect::from_two_pos(origin + from.to_vec2(), p);
                let inner = if self.prefs.grid { vec2(12.0, 6.0) } else { Vec2::ZERO };
                let mut picked = self.s.box_before.clone();
                picked.extend((0..self.s.shown.len()).filter(|i| rect_of(*i).shrink2(inner).intersects(b)).map(|i| self.s.shown[i].path.clone()));
                self.s.tabs[cur].picked = picked;
                // at the edge the folder scrolls along
                let clip = ui.clip_rect();
                let by = if p.y > clip.bottom() - 20.0 { clip.bottom() - 20.0 - p.y } else if p.y < clip.top() + 20.0 { clip.top() + 20.0 - p.y } else { 0.0 };
                if by != 0.0 {
                    ui.scroll_with_delta(vec2(0.0, by.clamp(-30.0, 30.0)));
                    ui.ctx().request_repaint();
                }
            } else {
                self.s.box_from = None;
            }
        }
    }

    fn one(&mut self, ui: &mut Ui, i: usize, r: Rect, hover: bool, grid: bool, zoom: f32) {
        // renaming can empty the list in the middle of painting it
        let Some(e) = self.s.shown.get(i).cloned() else { return };
        let picked = self.tab().picked.contains(&e.path);
        let target = (e.dir && self.goal().is_some() || !e.dir && self.dir().is_some() && crate::packed::can(&e.name)) && self.drop_target(r, &e.path);
        let faint = e.hidden || self.cut.contains(&e.path);
        let col = if faint { DIM } else { TEXT };
        let back = if picked { PICKED } else if hover { HOVER } else { Color32::TRANSPARENT };
        let editing = self.s.rename.as_ref().is_some_and(|x| x.path == e.path);
        if grid {
            let b = r.shrink(3.0);
            ui.painter().rect_filled(b, 6.0, back);
            if picked || target {
                ui.painter().rect_stroke(b, 6.0, Stroke::new(if target { 2.0 } else { 1.0 }, if target { ACCENT } else { ACCENT.gamma_multiply(0.55) }), StrokeKind::Inside);
            }
            let pic = Rect::from_min_size(pos2(r.center().x - zoom / 2.0, r.top() + 8.0), vec2(zoom, zoom));
            self.picture(ui, &e, pic, faint);
            let names = Rect::from_min_max(pos2(b.left() + 4.0, pic.bottom() + 3.0), b.right_bottom() - vec2(4.0, 1.0));
            if editing {
                self.edit_name(ui, Rect::from_min_size(names.min, vec2(names.width(), 26.0)));
                return;
            }
            let mut job = egui::text::LayoutJob::simple(e.name.clone(), FontId::proportional(12.5), col, names.width());
            job.wrap.max_rows = 2;
            job.wrap.break_anywhere = e.name.split([' ', '-']).any(|w| w.len() > 14);
            job.halign = egui::Align::Center;
            let g = ui.painter().layout_job(job);
            let cut = g.elided;
            let h = g.size().y;
            ui.painter().galley(pos2(names.center().x, names.top()), g, col);
            if (self.s.looking() && self.dir().is_some()) || self.tab().place == Place::Trash {
                centered(ui, pos2(names.center().x, names.top() + h + 5.0), names.width(), &e.place, 10.5, DIM);
            }
            if hover && cut {
                egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.scope_id().with("name"), egui::PopupAnchor::Pointer).gap(14.0).show(|ui| {
                    ui.set_max_width(420.0);
                    ui.label(&e.name)
                });
            }
        } else {
            ui.painter().rect_filled(r.shrink2(vec2(2.0, 1.0)), 4.0, back);
            if target {
                ui.painter().rect_stroke(r.shrink2(vec2(2.0, 1.0)), 4.0, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
            }
            self.picture(ui, &e, Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(22.0, 22.0)), faint);
            let c = columns(r);
            if editing {
                self.edit_name(ui, Rect::from_min_max(pos2(r.left() + 36.0, r.top() + 1.0), pos2(c[1] - 8.0, r.bottom() - 1.0)));
            } else {
                let w = c[1] - r.left() - 48.0;
                let used = line_text(ui, pos2(r.left() + 38.0, r.center().y), w, &e.name, 13.5, col);
                if !e.place.is_empty() && used + 40.0 < w {
                    line_text(ui, pos2(r.left() + 38.0 + used + 12.0, r.center().y + 0.5), w - used - 12.0, &e.place, 11.5, DIM);
                }
            }
            line_text(ui, pos2(c[1], r.center().y), c[2] - c[1] - 8.0, &fsx::date(e.time, fsx::now()), 12.5, DIM);
            line_text(ui, pos2(c[2], r.center().y), c[3] - c[2] - 8.0, &e.word(), 12.5, DIM);
            if !e.dir {
                ui.painter().text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, fsx::size(e.size), FontId::proportional(12.5), DIM);
            }
        }
    }

    fn picture(&mut self, ui: &Ui, e: &Entry, r: Rect, faint: bool) {
        let inside = matches!(self.tab().place, Place::Zip(..));
        let Some(t) = (if inside { None } else { self.thumbs.get(e) }) else { return icons::entry(ui.painter(), e, r, faint) };
        let s = t.resolution_vec2();
        // never bigger than it is, never cut
        let by = (r.width() / s.x).min(r.height() / s.y).min((r.width() / 256.0).max(if e.kind == Kind::Program { 1.5 } else { 1.0 }));
        let b = Rect::from_center_size(r.center(), s * by);
        let tint = if faint { Color32::from_white_alpha(110) } else { Color32::WHITE };
        egui::Image::new((t.id(), s)).tint(tint).corner_radius(CornerRadius::same(if r.width() > 40.0 { 4 } else { 2 })).paint_at(ui, b);
        if e.kind == Kind::Video && b.width() > 40.0 {
            ui.painter().circle_filled(b.center(), 12.0, Color32::from_black_alpha(150));
            let c = b.center() + vec2(1.0, 0.0);
            ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-4.0, -5.5), c + vec2(6.0, 0.0), c + vec2(-4.0, 5.5)], Color32::WHITE, Stroke::NONE));
        }
    }

    fn edit_name(&mut self, ui: &mut Ui, r: Rect) {
        let Some(mut n) = self.s.rename.take() else { return };
        let e = ui.put(r, egui::TextEdit::singleline(&mut n.text).margin(egui::Margin::symmetric(4, 4)));
        if n.fresh {
            n.fresh = false;
            e.request_focus();
            // the ending stays unless one wants to change it
            let to = if n.path.is_dir() { n.text.chars().count() } else { ops::split_name(&n.text).0.chars().count() };
            let mut s = egui::TextEdit::load_state(ui.ctx(), e.id).unwrap_or_default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(to))));
            s.store(ui.ctx(), e.id);
            self.s.rename = Some(n);
        } else if ui.input(|i| i.key_pressed(Key::Escape)) {
        } else if e.lost_focus() {
            self.finish_rename(n);
        } else {
            self.s.rename = Some(n);
        }
    }

    fn heads(&mut self, ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 10.0, HEAD), Sense::hover());
        let c = columns(r);
        let ends = [c[1], c[2], c[3], r.right()];
        let trash = self.tab().place == Place::Trash;
        for (i, (s, n)) in [(Sort::Name, "Name"), (Sort::Date, if trash { "Deleted" } else { "Date" }), (Sort::Kind, "Kind"), (Sort::Size, "Size")].into_iter().enumerate() {
            let b = Rect::from_min_max(pos2(c[i] - if i == 0 { 0.0 } else { 6.0 }, r.top()), pos2(ends[i] - 6.0, r.bottom()));
            let resp = ui.interact(b, ui.scope_id().with(("head", i)), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(b, 4.0, HOVER);
            }
            let on = self.prefs.sort == s;
            let x = b.left() + if i == 0 { 38.0 } else { 6.0 };
            let w = line_text(ui, pos2(x, r.center().y), b.width(), n, 12.5, if on { TEXT } else { DIM });
            if on {
                let (cx, cy, d) = (x + w + 10.0, r.center().y, if self.prefs.desc { 1.0 } else { -1.0 });
                ui.painter().line_segment([pos2(cx - 3.5, cy - 1.8 * d), pos2(cx, cy + 1.8 * d)], Stroke::new(1.5, ACCENT));
                ui.painter().line_segment([pos2(cx + 3.5, cy - 1.8 * d), pos2(cx, cy + 1.8 * d)], Stroke::new(1.5, ACCENT));
            }
            if resp.clicked() {
                self.sort_by(s);
            }
        }
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, LINE));
    }

    // ------------------------------------------------------------ the menu

    fn menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(230.0);
        let list = self.picked_entries();
        if self.tab().place == Place::Trash {
            if !list.is_empty() {
                if item(ui, "Restore", "") {
                    self.restore();
                }
                if item(ui, "Delete for good", "Shift+Del") {
                    self.ask_delete();
                }
                ui.separator();
            }
            if item(ui, "Empty the trash", "") {
                self.dialog = Some(Dialog::EmptyTrash);
            }
            return;
        }
        if let Place::Zip(z, _) = self.place() {
            if !list.is_empty() {
                if item(ui, "Open", "Enter") {
                    self.open_picked();
                }
                if item(ui, "Copy", "Ctrl+C") {
                    self.copy(false);
                }
                if item(ui, "Unpack these next to the zip", "") {
                    self.zip_out(ZipFor::Beside);
                }
                ui.separator();
            }
            if !list.is_empty() && item(ui, "Delete out of the zip", "Del") {
                self.ask_delete();
            }
            if item(ui, "Paste", "Ctrl+V") {
                self.paste();
            }
            if item(ui, "Unpack everything", "") {
                self.unpack(&[z], None);
            }
            return;
        }
        if list.is_empty() {
            if item(ui, "New folder", "Ctrl+Shift+N") {
                self.new_folder();
            }
            if item(ui, "New text file", "") {
                let d = self.dir().unwrap_or_default();
                self.dialog = Some(Dialog::New { name: ops::name_of(&ops::free_name(&d, "New text file.txt", false)), folder: false });
            }
            ui.separator();
            if item(ui, "Paste", "Ctrl+V") {
                self.paste();
            }
            if item(ui, "Undo", "Ctrl+Z") {
                self.undo();
            }
            if !self.redo.is_empty() && item(ui, "Do it again", "Ctrl+Y") {
                self.redo();
            }
            ui.separator();
            self.sort_menu(ui);
            ui.separator();
            if ui.checkbox(&mut self.prefs.hidden, "Show hidden files").changed() {
                self.both(|a| a.refilter());
            }
            if item(ui, "Terminal here", "") {
                if let Some(Err(e)) = self.dir().map(|d| plat::terminal(&d)) {
                    self.say(e);
                }
            }
            if item(ui, "Properties", "Alt+Enter") {
                self.info();
            }
            return;
        }
        let one = (list.len() == 1).then(|| list[0].clone());
        if item(ui, "Open", "Enter") {
            self.open_picked();
        }
        if let Some(e) = &one {
            if e.dir && item(ui, "Open in a new tab", "") {
                self.new_tab(Place::Dir(e.path.clone()));
                return;
            }
            if !e.dir && ops::is_packed(&e.name) && item(ui, "Open with another program", "") {
                if let Err(m) = plat::open(&e.path) {
                    self.say(m);
                }
            }
            if self.s.looking() && item(ui, "Show in its folder", "") {
                let p = e.path.clone();
                self.go(Place::Dir(p.parent().unwrap_or(Path::new("/")).to_path_buf()));
                self.s.pick_next.push(p);
                return;
            }
            if let Some((_, l)) = self.programs.clone().filter(|(p, l)| *p == e.path && !l.is_empty()) {
                ui.menu_button("Open with", |ui| {
                    for p in l.iter().take(14) {
                        if item(ui, &p.name, "") {
                            if let Err(m) = plat::open_with(&p.id, &[e.path.clone()]) {
                                self.say(m);
                            }
                        }
                    }
                });
                if !e.dir && l.len() > 1 {
                    ui.menu_button("Always open this kind with", |ui| {
                        for (i, p) in l.iter().take(14).enumerate() {
                            if ui.radio(i == 0, &p.name).clicked() {
                                match plat::make_default(&p.id, &e.path) {
                                    Ok(()) => self.say(format!("Files like {} open with {} now", e.name, p.name)),
                                    Err(m) => self.say(m),
                                }
                                self.programs = None;
                                ui.close();
                            }
                        }
                    });
                }
            } else if !e.dir && cfg!(windows) && item(ui, "Open with...", "") {
                plat::ask_program(&e.path);
            }
        }
        ui.separator();
        if item(ui, "Cut", "Ctrl+X") {
            self.copy(true);
        }
        if item(ui, "Copy", "Ctrl+C") {
            self.copy(false);
        }
        if item(ui, "Copy the path", "") {
            let t: Vec<String> = list.iter().map(|e| e.path.to_string_lossy().into_owned()).collect();
            ui.ctx().copy_text(t.join("\n"));
        }
        ui.separator();
        if item(ui, if one.is_some() { "Rename" } else { "Rename all of them" }, "F2") {
            self.start_rename();
        }
        let packed: Vec<PathBuf> = list.iter().filter(|e| !e.dir && ops::is_packed(&e.name)).map(|e| e.path.clone()).collect();
        if packed.len() == list.len() && item(ui, "Unpack here", "") {
            self.unpack(&packed, None);
        }
        if item(ui, plat::LINK, "") {
            self.link();
        }
        if item(ui, "Make a zip file", "") {
            self.pack();
        }
        if let Some(e) = one.as_ref().filter(|e| e.dir) {
            let there = self.prefs.pins.contains(&e.path);
            if item(ui, if there { "Remove from the left side" } else { "Pin to the left side" }, "") {
                if there {
                    self.prefs.pins.retain(|p| *p != e.path);
                } else {
                    self.prefs.pins.push(e.path.clone());
                }
            }
        }
        ui.separator();
        if item(ui, "Move to trash", "Del") {
            self.trash();
        }
        if item(ui, "Delete for good", "Shift+Del") {
            self.ask_delete();
        }
        ui.separator();
        if item(ui, "Properties", "Alt+Enter") {
            self.info();
        }
    }

    // ------------------------------------------------------------ the bottom

    fn bottom(&mut self, ui: &mut Ui) {
        for r in &self.running {
            // short things don't need a bar that only flashes
            if r.since.elapsed() < Duration::from_millis(350) {
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                continue;
            }
            let (done, total) = (r.job.done.load(Relaxed), r.job.total.load(Relaxed));
            let part = if total > 0 { (done as f32 / total as f32).min(1.0) } else { 0.0 };
            let bytes = r.job.title.lock().unwrap().starts_with(['C', 'M']) && !r.job.title.lock().unwrap().starts_with("Making");
            ui.horizontal(|ui| {
                ui.label(r.job.title.lock().unwrap().as_str());
                let mut t = r.job.now.lock().unwrap().clone();
                let secs = r.since.elapsed().as_secs_f64();
                if bytes && total > 0 {
                    let speed = done as f64 / secs.max(0.1);
                    t = format!("{} of {}, {}/s", fsx::size(done), fsx::size(total), fsx::size(speed as u64));
                    if secs > 2.0 && speed > 0.0 && done < total {
                        t += &format!(", {} left", time((total - done) as f64 / speed));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Stop").clicked() {
                        r.job.stop.store(true, Relaxed);
                    }
                    ui.label(RichText::new(t).color(DIM));
                });
            });
            let (b, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
            ui.painter().rect_filled(b, 2.0, LINE);
            let fill = if total > 0 {
                Rect::from_min_size(b.min, vec2(b.width() * part, 4.0))
            } else {
                let x = (ui.input(|i| i.time) * 0.6).fract() as f32;
                Rect::from_min_size(pos2(b.left() + b.width() * 0.8 * x, b.top()), vec2(b.width() * 0.2, 4.0))
            };
            ui.painter().rect_filled(fill, 2.0, ACCENT);
            ui.add_space(6.0);
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        ui.horizontal(|ui| {
            let picked = self.picked_entries();
            let mut t = if self.s.searching { format!("{} found, still searching", self.s.shown.len()) } else { count(self.s.shown.len(), if !self.s.looking() { "" } else { "found" }) };
            if !picked.is_empty() {
                t = format!("{} of {} selected", picked.len(), self.s.shown.len());
                let bytes: u64 = picked.iter().map(|e| e.size).sum();
                if picked.iter().any(|e| !e.dir) {
                    t += &format!(", {}", fsx::size(bytes));
                }
            }
            ui.label(RichText::new(t).color(DIM));
            if self.message.as_ref().is_some_and(|m| m.1.elapsed().as_secs() >= 8) {
                self.message = None;
            }
            if let Some((m, since)) = &self.message {
                ui.add_space(12.0);
                ui.add(egui::Label::new(m.as_str()).truncate());
                ui.ctx().request_repaint_after(Duration::from_secs(8).saturating_sub(since.elapsed()));
            } else if let Some((free, _)) = self.free() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(format!("{} free", fsx::size(free))).color(DIM)));
            }
        });
    }

    fn free(&self) -> Option<(u64, u64)> {
        let d = self.tab().place.dir()?;
        let best = self.drives.iter().filter(|x| x.at.as_deref().is_some_and(|a| d.starts_with(a))).max_by_key(|x| x.at.as_ref().map_or(0, |a| a.as_os_str().len()))?;
        Some((best.free, best.total))
    }

    // ------------------------------------------------------------ questions

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.dialog.take() else { return };
        let (enter, esc) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        let title = match &d {
            Dialog::Ask { from, .. } if from.dir => "This folder is already there",
            Dialog::Ask { .. } => "This file is already there",
            Dialog::Delete(..) => "Delete for good?",
            Dialog::EmptyTrash => "Empty the trash?",
            Dialog::Password { .. } => "This file has a password",
            Dialog::Run(_) => "Start this program?",
            Dialog::New { folder: true, .. } => "New folder",
            Dialog::New { .. } => "New text file",
            Dialog::Names { .. } => "Rename all of them",
            Dialog::Info(_) => "Properties",
            #[cfg(target_os = "linux")]
            Dialog::HalfOff(_) => "Windows is only half shut down",
            #[cfg(target_os = "linux")]
            Dialog::Net(_) => "Connect to a network drive",
        };
        // the rest of the window rests meanwhile
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("shade")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(140));
            ui.allocate_rect(screen, Sense::click_and_drag());
        });
        let mut keep = true;
        egui::Window::new(title).collapsible(false).resizable(false).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.add_space(4.0);
            keep = self.dialog_body(ui, &mut d, enter, esc);
        });
        if keep && self.dialog.is_none() {
            self.dialog = Some(d);
        }
    }

    /// False when it is answered.
    fn dialog_body(&mut self, ui: &mut Ui, d: &mut Dialog, enter: bool, esc: bool) -> bool {
        match d {
            Dialog::Ask { from, to, reply, all } => {
                ui.label(RichText::new(&to.name).strong());
                ui.add_space(6.0);
                for (n, e, other) in [("There now", &*to, &*from), ("The new one", &*from, &*to)] {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                        self.picture(ui, e, r, false);
                        let mut t = format!("{n}\n{}", fsx::date(e.time, fsx::now()));
                        if !e.dir {
                            t += &format!(", {}", fsx::size(e.size));
                        }
                        if e.time > other.time + 1 {
                            t += " (newer)";
                        }
                        ui.label(t);
                    });
                }
                ui.add_space(6.0);
                ui.checkbox(all, "Do the same for all others");
                ui.add_space(6.0);
                let mut a = None;
                ui.horizontal(|ui| {
                    if ui.button(if from.dir && to.dir { "Put together" } else { "Replace" }).clicked() {
                        a = Some(Answer::Replace);
                    }
                    if ui.button("Keep both").clicked() {
                        a = Some(Answer::KeepBoth);
                    }
                    if ui.button("Skip").clicked() {
                        a = Some(Answer::Skip);
                    }
                    if ui.button("Stop").clicked() || esc {
                        a = Some(Answer::Stop);
                    }
                });
                if let Some(a) = a {
                    let _ = reply.send(a);
                    if *all {
                        let _ = reply.send(a);
                    }
                }
                a.is_none()
            }
            Dialog::Delete(list, why) => {
                if !why.is_empty() {
                    ui.label(why.as_str());
                }
                let what = if list.len() == 1 { self.s.trashed.get(&list[0]).map_or_else(|| ops::name_of(&list[0]), |t| ops::name_of(&t.from)) } else { format!("{} items", list.len()) };
                ui.label(RichText::new(what).strong());
                ui.label("This can't be undone.");
                match yes_no(ui, "Delete", esc) {
                    Some(true) => {
                        self.delete(std::mem::take(list));
                        false
                    }
                    a => a.is_none(),
                }
            }
            Dialog::EmptyTrash => {
                ui.label("Everything in it is deleted for good. This can't be undone.");
                match yes_no(ui, "Empty it", esc) {
                    Some(true) => {
                        self.job("Emptying the trash".into(), |job, _| Some((What::Delete, plat::trash_delete(&plat::trash_list(), job))));
                        false
                    }
                    a => a.is_none(),
                }
            }
            Dialog::Password { file, text, wrong } => {
                ui.label(if *wrong { "That was not the right one. Try again:" } else { "Type it to unpack the file:" });
                let e = ui.add(egui::TextEdit::singleline(text).password(true).desired_width(f32::INFINITY));
                e.request_focus();
                match yes_no(ui, "Unpack", esc) {
                    Some(false) => false,
                    a if (a.is_some() || enter) && !text.is_empty() => {
                        self.unpack(&[file.clone()], Some(std::mem::take(text)));
                        false
                    }
                    _ => true,
                }
            }
            #[cfg(target_os = "linux")]
            Dialog::Net(n) => {
                let (dim, first) = (|t: &str| RichText::new(t).color(DIM), !std::mem::replace(&mut n.ready, true));
                let field = |ui: &mut Ui, t: &mut String, hint: &str, secret: bool| ui.add(egui::TextEdit::singleline(t).hint_text(hint).password(secret).desired_width(f32::INFINITY));
                let mut go = None;
                if !n.shares.is_empty() {
                    ui.label(format!("Which folder on {}?", plat::net::name(&n.address)));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for s in &n.shares {
                            if ui.add_sized([ui.available_width(), 28.0], egui::Button::new(s)).clicked() {
                                go = plat::net::address(&format!("{}{}", n.address, s.replace('%', "%25")));
                            }
                        }
                    });
                } else if n.trust && !n.ask && !n.say.is_empty() {
                    ui.label("This PC sees this server for the first time. Go on only if you know it:");
                    ui.label(dim(&n.say));
                } else {
                    ui.label("Address");
                    let e = ui.add_enabled_ui(!n.busy && !n.ask, |ui| field(ui, &mut n.address, "nas/Films  or  sftp://pc", false)).inner;
                    if !n.ask {
                        ui.label(dim("The name of the NAS or PC is enough, then its folders are shown."));
                        if first {
                            e.request_focus();
                        }
                    } else {
                        ui.add_space(4.0);
                        ui.label("User name");
                        let e = field(ui, &mut n.login.user, "", false);
                        ui.label("Password");
                        let p = field(ui, &mut n.login.password, "", true);
                        if first {
                            if n.login.user.is_empty() { e.request_focus() } else { p.request_focus() }
                        }
                        ui.checkbox(&mut n.login.keep, "Remember the password (in the system's password store)");
                    }
                    if !n.say.is_empty() {
                        ui.colored_label(Color32::from_rgb(0xFF, 0x8A, 0x7A), &n.say);
                    }
                }
                ui.add_space(4.0);
                if n.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Connecting...");
                    });
                    return !(ui.button("Cancel").clicked() || esc);
                }
                if !n.shares.is_empty() && go.is_none() {
                    return !(ui.button("Cancel").clicked() || esc);
                }
                match if go.is_some() { None } else { yes_no(ui, "Connect", esc) } {
                    Some(false) => return false,
                    a if (a.is_some() || enter) && go.is_none() => match plat::net::address(&n.address) {
                        Some(a) if !n.ask || !n.login.user.trim().is_empty() => go = Some(a),
                        Some(_) => n.say = "Type a user name.".into(),
                        None => n.say = "That is no address. Examples: nas, nas/Films, sftp://name@pc".into(),
                    },
                    _ => {}
                }
                if let Some(a) = go {
                    n.busy = true;
                    n.shares.clear();
                    n.say.clear();
                    n.address = a.clone();
                    self.connect(a, n.ask.then(|| n.login.clone()), n.trust, n.tab);
                }
                true
            }
            #[cfg(target_os = "linux")]
            Dialog::HalfOff(name) => {
                ui.label(format!("You can look at \"{name}\" and copy files from it, but not change it: Windows is still asleep on it, and changes could break it."));
                ui.add_space(6.0);
                ui.label(RichText::new("To change files here").strong());
                ui.label("1. Start Windows.\n2. Choose Restart there, not Shut down.\n3. Start FloppaOS again.");
                ui.add_space(6.0);
                ui.label(RichText::new("So it doesn't come back").strong());
                ui.label("In Windows, right-click the Start button, open Terminal (Admin) and type:  powercfg /h off");
                ui.add_space(8.0);
                !(ui.button("OK").clicked() || esc || enter)
            }
            Dialog::Run(p) => {
                ui.label(RichText::new(ops::name_of(p)).strong());
                ui.label("A program can do anything you can do. Only start it if you know where it comes from.");
                ui.add_space(8.0);
                let mut keep = !esc;
                ui.horizontal(|ui| {
                    let mut r = Ok(());
                    if ui.button("Start").clicked() {
                        r = plat::run(p);
                        keep = false;
                    }
                    if fsx::kind(&ops::name_of(p)) == Kind::Text && ui.button("Open as text").clicked() {
                        r = plat::open(p);
                        keep = false;
                    }
                    keep &= !ui.button("Cancel").clicked();
                    if let Err(e) = r {
                        self.say(e);
                    }
                });
                keep
            }
            Dialog::New { name, folder } => {
                let e = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                if !e.has_focus() && !e.lost_focus() {
                    e.request_focus();
                    let mut s = egui::TextEdit::load_state(ui.ctx(), e.id).unwrap_or_default();
                    let to = if *folder { name.chars().count() } else { ops::split_name(name).0.chars().count() };
                    s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(to))));
                    s.store(ui.ctx(), e.id);
                }
                match yes_no(ui, "Create", esc) {
                    Some(false) => false,
                    a if a.is_some() || enter => {
                        let (n, f) = (name.clone(), *folder);
                        self.make(&n, f);
                        false
                    }
                    _ => true,
                }
            }
            Dialog::Names { list, name } => {
                let e = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                if !e.has_focus() && !e.lost_focus() {
                    e.request_focus();
                    let mut s = egui::TextEdit::load_state(ui.ctx(), e.id).unwrap_or_default();
                    s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(name.chars().count()))));
                    s.store(ui.ctx(), e.id);
                }
                let n = name.trim().to_string();
                let bad = ops::bad_name(&n);
                let ext = |p: &PathBuf| if p.is_dir() { String::new() } else { ops::split_name(&ops::name_of(p)).1.to_string() };
                let digits = list.len().to_string().len();
                ui.label(RichText::new(bad.map_or_else(|| format!("{n} {:0digits$}{} to {n} {}{}", 1, ext(&list[0]), list.len(), ext(&list[list.len() - 1])), String::from)).color(DIM));
                match yes_no(ui, "Rename", esc) {
                    Some(false) => false,
                    a if (a.is_some() || enter) && bad.is_none() => {
                        let (done, e) = ops::rename_many(list, &n);
                        self.s.pick_next = done.iter().map(|m| m.1.clone()).collect();
                        match e {
                            Some(e) => self.say(e),
                            None => self.say(format!("{} renamed. Ctrl+Z takes it back.", count(done.len(), ""))),
                        }
                        if !done.is_empty() {
                            self.did(Undo::Moved(done));
                        }
                        if !self.s.looking() { self.load() } else { self.search_now() }
                        false
                    }
                    _ => true,
                }
            }
            Dialog::Info(i) => {
                let done = i.sum.2.load(Relaxed);
                let size = if done { fsx::size(i.sum.0.load(Relaxed)) } else { "Counting...".into() };
                let files = i.sum.1.load(Relaxed);
                egui::Grid::new("info").num_columns(2).spacing([18.0, 8.0]).show(ui, |ui| {
                    let mut line = |a: &str, b: String| {
                        ui.label(RichText::new(a).color(DIM));
                        ui.add(egui::Label::new(b).wrap());
                        ui.end_row();
                    };
                    if i.many > 1 {
                        line("Selected", format!("{} items", i.many));
                    } else {
                        line("Name", i.e.name.clone());
                        line("Kind", if i.e.link { format!("Link to {}", std::fs::read_link(&i.e.path).unwrap_or_default().display()) } else { i.e.word() });
                        line("Changed", fsx::date(i.e.time, fsx::now()));
                    }
                    line("Size", if done && (i.e.dir || i.many > 1) { format!("{size} in {}", if files == 1 { "1 file".into() } else { format!("{files} files") }) } else { size });
                    if let Some(p) = i.e.path.parent() {
                        line("In", p.display().to_string());
                    }
                });
                if let Some((mut only, mut run)) = i.rights {
                    ui.add_space(8.0);
                    let mut new = ui.checkbox(&mut only, "Can only be read, not changed").changed();
                    if let Some(r) = &mut run {
                        new |= ui.checkbox(r, "May be run as a program").changed();
                    }
                    if new {
                        if let Err(e) = plat::set_rights(&i.e.path, only, run) {
                            self.say(e);
                        }
                        i.rights = plat::rights(&i.e.path);
                    }
                }
                if i.many <= 1 && !i.e.dir {
                    ui.add_space(8.0);
                    match &i.check {
                        None => {
                            if ui.button("Work out the checksum").on_hover_text("SHA-256. Websites name it so that you can see if a download is complete and unchanged.").clicked() {
                                let c: Arc<std::sync::Mutex<String>> = Arc::default();
                                i.check = Some(c.clone());
                                let (p, stop, ctx) = (i.e.path.clone(), i.stop.clone(), self.ctx.clone());
                                std::thread::spawn(move || {
                                    let t = ops::checksum(&p, &stop).unwrap_or_else(|e| e);
                                    *c.lock().unwrap() = t;
                                    ctx.request_repaint();
                                });
                            }
                        }
                        Some(c) => {
                            let t = c.lock().unwrap().clone();
                            if t.is_empty() {
                                ui.label(RichText::new("Working out the checksum...").color(DIM));
                            } else {
                                ui.label(RichText::new("Checksum (SHA-256)").color(DIM));
                                ui.add(egui::Label::new(RichText::new(&t).monospace().size(11.5)).wrap());
                                if ui.button("Copy the checksum").clicked() {
                                    ui.ctx().copy_text(t);
                                    self.say("Copied");
                                }
                            }
                        }
                    }
                }
                ui.add_space(8.0);
                !(ui.button("Close").clicked() || esc || enter)
            }
        }
    }

    /// A drop that arrived, or the mouse let go inside the window.
    fn drops(&mut self, ctx: &egui::Context) {
        let target = self.target.clone();
        #[cfg(target_os = "linux")]
        if let Some(w) = &self.wl {
            if self.over.is_some() {
                let moving = target.as_ref().map(|t| {
                    let m = ctx.input(|i| i.modifiers);
                    // into a zip is always a copy: a program that hears "move" deletes its file
                    if crate::packed::split(t).is_some() {
                        return false;
                    }
                    let same = self.held.as_ref().and_then(|h| h.files.first()).is_some_and(|f| plat::same_drive(f, t));
                    if m.ctrl || m.shift { m.shift } else { same }
                });
                w.answer(moving);
            }
            if w.waiting() {
                ctx.request_repaint_after(Duration::from_millis(10));
            }
            for e in w.arrived() {
                if let (plat::wl::Event::Dropped(files, _, _, moving), Some(to)) = (e, self.last_target.take()) {
                    self.drop_on(files, to, Some(moving));
                }
            }
            if self.over.is_some() {
                self.last_target = target;
            }
            return;
        }
        // X11 and Windows
        let (hovered, dropped, released) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>(), i.pointer.any_released()));
        if hovered {
            self.over = plat::pointer(ctx).or(ctx.pointer_latest_pos());
            self.last_target = target.clone().or(self.last_target.take());
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            self.over = None;
        }
        if !dropped.is_empty() {
            if let Some(to) = self.last_target.take().or_else(|| self.goal()) {
                self.drop_on(dropped, to, None);
            }
        } else if self.held.as_ref().is_some_and(|h| !h.outside) && released {
            let h = self.held.take().unwrap();
            if let Some(to) = target {
                self.drop_on(h.files, to, None);
            }
        }
    }
}

impl App {
    /// The selected file: its picture or first lines, and what is known about it
    fn preview(&mut self, ui: &mut Ui) {
        ui.set_min_size(ui.available_size());
        let l = self.picked_entries();
        let [e] = &l[..] else {
            let t = if l.is_empty() { "Select a file to see it here".into() } else { format!("{} selected", l.len()) };
            ui.painter().text(ui.max_rect().center(), Align2::CENTER_CENTER, t, FontId::proportional(13.5), DIM);
            return;
        };
        let looks = !e.dir && matches!(e.kind, Kind::Picture | Kind::Text) && !matches!(self.tab().place, Place::Zip(..));
        if looks && self.peek.as_ref().is_none_or(|p| p.0 != e.path || p.1 != e.time) {
            self.peek = Some((e.path.clone(), e.time, Peek::Wait));
            let (tell, p, t) = (self.teller(), e.path.clone(), e.time);
            std::thread::spawn(move || {
                let got = peek(&p);
                tell(Msg::Peek(p, t, got))
            });
        }
        let wide = ui.available_width();
        let mut size = None;
        let mut small = true;
        if let Some((_, _, p)) = self.peek.as_mut().filter(|p| looks && p.0 == e.path) {
            if let Peek::Picture(i, s) = p {
                *p = Peek::Shown(ui.ctx().load_texture("preview", std::mem::take(i), egui::TextureOptions::LINEAR), *s);
            }
            match p {
                Peek::Shown(t, s) => {
                    size = Some(*s);
                    small = false;
                    let real = vec2(s.0 as f32, s.1 as f32) / ui.ctx().pixels_per_point();
                    let by = (wide / real.x).min((ui.available_height() - 130.0).max(80.0) / real.y).min(1.0);
                    ui.vertical_centered(|ui| ui.add(egui::Image::new((t.id(), real * by)).corner_radius(4.0)));
                }
                Peek::Text(t) => {
                    small = false;
                    let h = (ui.available_height() - 120.0).max(80.0);
                    egui::ScrollArea::vertical().id_salt(&e.path).max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(t.as_str()).monospace().size(11.5)).wrap());
                    });
                }
                Peek::Wait => small = false,
                _ => {}
            }
        }
        if small {
            let side = wide.min(220.0);
            let (r, _) = ui.allocate_exact_size(vec2(wide, side), Sense::hover());
            self.picture(ui, e, Rect::from_center_size(r.center(), vec2(side, side)), false);
        }
        ui.add_space(12.0);
        ui.add(egui::Label::new(RichText::new(&e.name).strong()).wrap());
        ui.add_space(4.0);
        let mut rows = vec![e.kind.word().to_string()];
        if !e.dir {
            rows.push(fsx::size(e.size));
        }
        if let Some((w, h)) = size {
            rows.push(format!("{w} x {h}"));
        }
        ui.label(RichText::new(rows.join(", ")).color(DIM));
        ui.label(RichText::new(format!("Changed: {}", fsx::date(e.time, fsx::now()))).color(DIM));
    }

    fn half(&mut self, ui: &mut Ui, name: &str) {
        ui.push_id(name, |ui| {
            if self.s.tabs.len() > 1 {
                self.tab_row(ui);
            }
            self.bar(ui);
            ui.add_space(6.0);
            self.folder(ui);
        });
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = std::fs::remove_dir_all(hand_over());
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // while the desktop carries the files, the window never hears that the button was let go
        let held = self.held.as_ref().is_some_and(|h| h.outside) || std::mem::take(&mut self.released);
        if held && !self.let_go {
            self.let_go = true;
            raw.events.push(egui::Event::PointerButton { pos: pos2(-1.0, -1.0), button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        } else if !held {
            self.let_go = false;
        }
    }

    fn ui(&mut self, root: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.hear();
        self.ask_updates(&ctx);
        self.thumbs.tick(&ctx);
        // the half that is clicked is the active one, before anything reacts to the click
        if self.other.is_some() && self.dialog.is_none() && !egui::Popup::is_any_open(&ctx) {
            let at = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.latest_pos()).flatten());
            if at.is_some_and(|p| self.halves[!self.right as usize].contains(p)) {
                if let Some(r) = self.s.rename.take() {
                    self.finish_rename(r);
                }
                self.cross();
            }
        }
        self.keys(&ctx);
        self.target = None;
        egui::Panel::left("rail").resizable(false).exact_size(204.0).frame(egui::Frame::new().fill(RAIL)).show(root, |ui| self.rail(ui));
        egui::Panel::bottom("low").frame(egui::Frame::new().fill(RAIL).inner_margin(egui::Margin::symmetric(12, 7))).show(root, |ui| self.bottom(ui));
        // only where there is room for it
        if self.prefs.preview && root.available_width() > if self.other.is_some() { 1100.0 } else { 620.0 } {
            egui::Panel::right("preview").resizable(true).default_size(320.0).size_range(220.0..=700.0).frame(egui::Frame::new().fill(RAIL).inner_margin(14.0)).show(root, |ui| self.preview(ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin { left: 12, right: 6, top: 8, bottom: 0 })).show(root, |ui| {
            let all = ui.available_rect_before_wrap();
            if self.other.is_none() {
                self.halves = [all, Rect::NOTHING];
                return self.half(ui, "left");
            }
            let mid = all.center().x;
            self.halves = [Rect::from_min_max(all.min, pos2(mid - 8.0, all.bottom())), Rect::from_min_max(pos2(mid + 8.0, all.top()), all.max)];
            ui.painter().vline(mid, all.y_range(), Stroke::new(1.0, LINE));
            let active = self.right;
            for (i, name) in ["left", "right"].into_iter().enumerate() {
                let r = self.halves[i];
                if i == active as usize {
                    ui.painter().rect_filled(Rect::from_min_size(pos2(r.left(), all.top() - 6.0), vec2(r.width(), 2.0)), 1.0, ACCENT);
                }
                // draws the half that lies there, whichever is active
                let other = (i == 1) != self.right;
                if other {
                    self.cross();
                }
                let mut child = ui.new_child(egui::UiBuilder::new().id_salt(name).max_rect(r));
                child.set_clip_rect(r.expand2(vec2(4.0, 0.0)));
                self.half(&mut child, name);
                if other {
                    self.cross();
                }
            }
            ui.allocate_rect(all, Sense::hover());
        });
        self.dialogs(&ctx);
        if let Some(h) = &self.held {
            let at = if h.outside { self.over } else { ctx.pointer_latest_pos() };
            if let Some(at) = at {
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("held")));
                let t = if h.files.len() == 1 { ops::name_of(&h.files[0]) } else { format!("{} items", h.files.len()) };
                let t: String = if t.chars().count() > 32 { t.chars().take(30).chain("...".chars()).collect() } else { t };
                let g = p.layout_no_wrap(t, FontId::proportional(12.5), TEXT);
                let r = Rect::from_min_size(at + vec2(16.0, 14.0), g.size() + vec2(16.0, 10.0));
                p.rect(r, 6.0, RAIL, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
                p.galley(r.min + vec2(8.0, 5.0), g, TEXT);
            }
            if !h.outside {
                ctx.set_cursor_icon(CursorIcon::Grabbing);
            }
        }
        self.drops(&ctx);
        let title = format!("{} - Floppa Files", self.tab().place.title());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        let (size, whole) = ctx.input(|i| (i.content_rect().size(), i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true)));
        if !whole {
            (self.prefs.width, self.prefs.height) = (size.x.round(), size.y.round());
        }
        // written when the mouse is let go, not on every step of a slider or an edge
        if self.prefs != self.saved && !ctx.input(|i| i.pointer.any_down()) {
            self.prefs.save();
            self.saved = self.prefs.clone();
        }
    }
}

/// For files from a zip that are opened, copied or dragged. Emptied when the window closes.
fn hand_over() -> PathBuf {
    std::env::temp_dir().join(format!("floppa-files-{}", std::process::id()))
}

fn zip_words(e: &str) -> String {
    if e == "PASSWORD" { "It has a password. Use \"Unpack everything\", which asks for it".into() } else { e.to_string() }
}

/// Not a folder: the trash as something to drop on.
fn trash_mark() -> PathBuf {
    "::trash::".into()
}

fn clip_files(cut: &HashSet<PathBuf>) -> Option<(Vec<PathBuf>, bool)> {
    let l = arboard::Clipboard::new().and_then(|mut c| c.get().file_list()).ok().filter(|l| !l.is_empty())?;
    let was_cut = !cut.is_empty() && l.len() == cut.len() && l.iter().all(|p| cut.contains(p));
    Some((l, was_cut))
}

fn count(n: usize, more: &str) -> String {
    format!("{n} item{}{}{more}", if n == 1 { "" } else { "s" }, if more.is_empty() { "" } else { " " })
}

fn time(s: f64) -> String {
    match s as u64 {
        s @ 0..=59 => format!("{} seconds", s.max(1)),
        s @ 60..=3599 => format!("{} minutes", s.div_ceil(60)),
        s => format!("{:.1} hours", s as f64 / 3600.0),
    }
}

/// Left edges of the four columns of the list.
fn columns(r: Rect) -> [f32; 4] {
    let w = r.width();
    let (size, kind, date) = (92.0, (w * 0.16).clamp(80.0, 170.0), 140.0);
    [r.left(), r.right() - size - kind - date, r.right() - size - kind, r.right() - size]
}

/// One line, cut with "…" when it is too long. Gives the width it took.
fn line_text(ui: &Ui, at: Pos2, width: f32, text: &str, size: f32, col: Color32) -> f32 {
    let mut j = egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), col);
    j.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let g = ui.painter().layout_job(j);
    let s = g.size();
    ui.painter().galley(pos2(at.x, at.y - s.y / 2.0), g, col);
    s.x
}

fn centered(ui: &Ui, at: Pos2, width: f32, text: &str, size: f32, col: Color32) {
    let mut j = egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), col);
    j.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let g = ui.painter().layout_job(j);
    let s = g.size();
    ui.painter().galley(at - s / 2.0, g, col);
}

fn rail_row(ui: &mut Ui, h: f32) -> (Rect, egui::Response) {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click())
}

fn rail_paint(ui: &Ui, r: Rect, on: bool, hover: bool) {
    if on || hover {
        ui.painter().rect_filled(r.shrink2(vec2(6.0, 1.0)), 5.0, HOVER);
    }
    if on {
        ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 6.0, r.center().y - 8.0), vec2(3.0, 16.0)), 2.0, ACCENT);
    }
}

fn rail_title(ui: &mut Ui, t: &str) {
    ui.add_space(10.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 18.0, r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(11.5), DIM);
}

fn tool(ui: &mut Ui, g: Glyph, can: bool, on: bool, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), if can { Sense::click() } else { Sense::hover() });
    if on || (can && resp.hovered()) {
        ui.painter().rect_filled(r, 6.0, HOVER);
    }
    icons::glyph(ui.painter(), g, r.center(), if !can { Color32::from_rgb(0x44, 0x44, 0x4A) } else if on { ACCENT } else { TEXT });
    resp.on_hover_text(tip)
}

fn item(ui: &mut Ui, text: &str, key: &str) -> bool {
    let b = ui.add(egui::Button::new(text).shortcut_text(RichText::new(key).color(DIM)));
    if b.clicked() {
        ui.close();
    }
    b.clicked()
}

fn yes_no(ui: &mut Ui, yes: &str, esc: bool) -> Option<bool> {
    ui.add_space(8.0);
    let mut a = esc.then_some(false);
    ui.horizontal(|ui| {
        if ui.add(egui::Button::new(RichText::new(yes).color(Color32::WHITE)).fill(Color32::from_rgb(0xA8, 0x47, 0x2E))).clicked() {
            a = Some(true);
        }
        if ui.button("Cancel").clicked() {
            a = Some(false);
        }
    });
    a
}
