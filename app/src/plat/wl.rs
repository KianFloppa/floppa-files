//! Files over the desktop's clipboard and by dragging, on Wayland. The window toolkit only knows text there, so this
//! listens on the same connection with a queue of its own.

use super::{from_uri, uri};
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use wayland_client::protocol::{
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::{self, WlDataOffer},
    wl_data_source::{self, WlDataSource},
    wl_keyboard::{self, WlKeyboard},
    wl_pointer::{self, WlPointer},
    wl_registry::{self, WlRegistry},
    wl_seat::{self, WlSeat},
    wl_surface::WlSurface,
};
use wayland_client::{backend::ObjectId, event_created_child, Connection, Dispatch, Proxy, QueueHandle, WEnum};

const URIS: &str = "text/uri-list";
const KDE_CUT: &str = "application/x-kde-cutselection";
const GNOME: &str = "x-special/gnome-copied-files";

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// something with files is over the window, at this point
    Over(f32, f32),
    Left,
    /// the files, where, and if they are to be moved
    Dropped(Vec<PathBuf>, f32, f32, bool),
    /// our own drag is over
    DragEnd,
    /// another program copied something, so nothing is cut here any more
    NotCut,
}

#[derive(Default)]
struct Shared {
    serial: u32,
    clip: Option<WlDataOffer>,
    over: Option<WlDataOffer>,
    /// our own copy, answered without asking the desktop
    own: Option<(Vec<PathBuf>, bool)>,
}

struct State {
    shared: Arc<Mutex<Shared>>,
    manager: Option<WlDataDeviceManager>,
    seat: Option<WlSeat>,
    device: Option<WlDataDevice>,
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    at: (f32, f32),
    moving: bool,
    tell: Box<dyn Fn(Event) + Send>,
    surface: ObjectId,
}

pub struct Wayland {
    conn: Connection,
    qh: QueueHandle<State>,
    shared: Arc<Mutex<Shared>>,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    surface: WlSurface,
}

/// What we offer: the files, and if they are cut.
struct Offer {
    files: Vec<PathBuf>,
    cut: bool,
    drag: bool,
}

impl Offer {
    fn text(&self, mime: &str) -> String {
        let lines = |sep: &str, f: &dyn Fn(&PathBuf) -> String| self.files.iter().map(f).collect::<Vec<_>>().join(sep);
        match mime {
            URIS => lines("\r\n", &|p| uri(p)) + "\r\n",
            KDE_CUT => (self.cut as u8).to_string(),
            GNOME => format!("{}\n{}", if self.cut { "cut" } else { "copy" }, lines("\n", &|p| uri(p))),
            _ => lines("\n", &|p| p.to_string_lossy().into_owned()),
        }
    }
}

pub fn uris(text: &str) -> Vec<PathBuf> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(from_uri).filter(|p| p.is_absolute()).collect()
}

fn read_offer(conn: &Connection, o: &WlDataOffer, mime: &str) -> Option<String> {
    let (mut r, w) = std::io::pipe().ok()?;
    o.receive(mime.into(), w.as_fd());
    conn.flush().ok()?;
    drop(w);
    // a program that never answers must not hang the window
    let (send, got) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut s = vec![];
        let _ = r.read_to_end(&mut s);
        let _ = send.send(String::from_utf8_lossy(&s).into_owned());
    });
    got.recv_timeout(std::time::Duration::from_secs(2)).ok()
}

impl Wayland {
    /// # Safety
    /// Both pointers must be this program's live Wayland display and window for as long as it runs.
    pub unsafe fn new(display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void, tell: impl Fn(Event) + Send + 'static) -> Option<Wayland> {
        let backend = unsafe { wayland_backend::client::Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
        let surface = WlSurface::from_id(&conn, id.clone()).ok()?;
        let mut queue = conn.new_event_queue::<State>();
        let qh = queue.handle();
        let shared: Arc<Mutex<Shared>> = Arc::default();
        conn.display().get_registry(&qh, ());
        let mut st = State { shared: shared.clone(), manager: None, seat: None, device: None, pointer: None, keyboard: None, at: (0.0, 0.0), moving: false, tell: Box::new(tell), surface: id };
        queue.roundtrip(&mut st).ok()?;
        let manager = st.manager.clone()?;
        let device = manager.get_data_device(st.seat.as_ref()?, &qh, ());
        st.device = Some(device.clone());
        conn.flush().ok()?;
        std::thread::spawn(move || while queue.blocking_dispatch(&mut st).is_ok() {});
        Some(Wayland { conn, qh, shared, manager, device, surface })
    }

    fn source(&self, o: Offer) -> WlDataSource {
        let mimes: &[&str] = if o.drag { &[URIS] } else { &[URIS, KDE_CUT, GNOME, "text/plain;charset=utf-8", "text/plain", "UTF8_STRING"] };
        let s = self.manager.create_data_source(&self.qh, o);
        mimes.iter().for_each(|m| s.offer(m.to_string()));
        s
    }

    pub fn copy(&self, files: &[PathBuf], cut: bool) {
        let s = self.source(Offer { files: files.to_vec(), cut, drag: false });
        let mut sh = self.shared.lock().unwrap();
        self.device.set_selection(Some(&s), sh.serial);
        sh.own = Some((files.to_vec(), cut));
        let _ = self.conn.flush();
    }

    /// Files on the clipboard, and if they were cut.
    pub fn paste(&self) -> Option<(Vec<PathBuf>, bool)> {
        let (offer, own) = {
            let s = self.shared.lock().unwrap();
            (s.clip.clone(), s.own.clone())
        };
        if own.is_some() {
            return own;
        }
        let offer = offer?;
        let mimes = offer.data::<Mutex<Vec<String>>>()?.lock().unwrap().clone();
        let has = |m: &str| mimes.iter().any(|x| x == m);
        if !has(URIS) {
            return None;
        }
        let cut = if has(KDE_CUT) {
            read_offer(&self.conn, &offer, KDE_CUT).is_some_and(|t| t.starts_with('1'))
        } else {
            has(GNOME) && read_offer(&self.conn, &offer, GNOME).is_some_and(|t| t.starts_with("cut"))
        };
        Some((uris(&read_offer(&self.conn, &offer, URIS)?), cut)).filter(|l| !l.0.is_empty())
    }

    pub fn clear(&self) {
        let mut sh = self.shared.lock().unwrap();
        self.device.set_selection(None, sh.serial);
        sh.own = None;
        let _ = self.conn.flush();
    }

    pub fn drag(&self, files: &[PathBuf]) {
        let s = self.source(Offer { files: files.to_vec(), cut: false, drag: true });
        s.set_actions(DndAction::Copy | DndAction::Move);
        let serial = self.shared.lock().unwrap().serial;
        self.device.start_drag(Some(&s), &self.surface, None, serial);
        let _ = self.conn.flush();
    }

    /// What would happen if it is dropped here: None (not possible), Some(true) move, Some(false) copy.
    pub fn answer(&self, what: Option<bool>) {
        if let Some(o) = &self.shared.lock().unwrap().over {
            let want = match what {
                None => DndAction::None,
                Some(true) => DndAction::Move,
                Some(false) => DndAction::Copy,
            };
            o.set_actions(if what.is_some() { DndAction::Copy | DndAction::Move } else { DndAction::None }, want);
            let _ = self.conn.flush();
        }
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(s: &mut State, r: &WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<State>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            match interface.as_str() {
                "wl_data_device_manager" if version >= 3 => s.manager = Some(r.bind(name, 3, qh, ())),
                "wl_seat" if s.seat.is_none() => s.seat = Some(r.bind(name, version.min(5), qh, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(s: &mut State, seat: &WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<State>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e {
            // unplugged and plugged in again: the old ones stay silent, so new ones are needed
            match (c.contains(wl_seat::Capability::Pointer), &s.pointer) {
                (true, None) => s.pointer = Some(seat.get_pointer(qh, ())),
                (false, Some(p)) => {
                    p.release();
                    s.pointer = None;
                }
                _ => {}
            }
            match (c.contains(wl_seat::Capability::Keyboard), &s.keyboard) {
                (true, None) => s.keyboard = Some(seat.get_keyboard(qh, ())),
                (false, Some(k)) => {
                    k.release();
                    s.keyboard = None;
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(s: &mut State, _: &WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {
        // a drag and a copy have to name the click or key press they come from
        if let wl_pointer::Event::Button { serial, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } = e {
            s.shared.lock().unwrap().serial = serial;
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(s: &mut State, _: &WlKeyboard, e: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {
        if let wl_keyboard::Event::Key { serial, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = e {
            s.shared.lock().unwrap().serial = serial;
        }
    }
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(_: &mut State, _: &WlDataDeviceManager, _: <WlDataDeviceManager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<State>) {}
}

impl Dispatch<WlDataOffer, Mutex<Vec<String>>> for State {
    fn event(s: &mut State, _: &WlDataOffer, e: wl_data_offer::Event, mimes: &Mutex<Vec<String>>, _: &Connection, _: &QueueHandle<State>) {
        match e {
            wl_data_offer::Event::Offer { mime_type } => mimes.lock().unwrap().push(mime_type),
            wl_data_offer::Event::Action { dnd_action: WEnum::Value(a) } => s.moving = a.contains(DndAction::Move),
            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, Offer> for State {
    fn event(s: &mut State, src: &WlDataSource, e: wl_data_source::Event, o: &Offer, _: &Connection, _: &QueueHandle<State>) {
        match e {
            wl_data_source::Event::Send { mime_type, fd } => {
                let text = o.text(&mime_type);
                std::thread::spawn(move || std::fs::File::from(fd).write_all(text.as_bytes()));
            }
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                src.destroy();
                if o.drag {
                    (s.tell)(Event::DragEnd);
                } else {
                    // somebody else copied something
                    let mut sh = s.shared.lock().unwrap();
                    if sh.own.as_ref().is_some_and(|own| own.0 == o.files && own.1 == o.cut) {
                        sh.own = None;
                        drop(sh);
                        (s.tell)(Event::NotCut);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(s: &mut State, _: &WlDataDevice, e: wl_data_device::Event, _: &(), conn: &Connection, _: &QueueHandle<State>) {
        let mimes = |o: &WlDataOffer| o.data::<Mutex<Vec<String>>>().map(|m| m.lock().unwrap().clone()).unwrap_or_default();
        match e {
            wl_data_device::Event::Selection { id } => {
                let old = std::mem::replace(&mut s.shared.lock().unwrap().clip, id);
                if let Some(o) = old {
                    o.destroy();
                }
            }
            wl_data_device::Event::Enter { serial, surface, x, y, id } => {
                s.at = (x as f32, y as f32);
                let Some(o) = id else { return };
                if surface.id() == s.surface && mimes(&o).iter().any(|m| m == URIS) {
                    o.accept(serial, Some(URIS.into()));
                    o.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
                    s.shared.lock().unwrap().over = Some(o);
                    (s.tell)(Event::Over(s.at.0, s.at.1));
                } else {
                    o.accept(serial, None);
                    o.destroy();
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                s.at = (x as f32, y as f32);
                if s.shared.lock().unwrap().over.is_some() {
                    (s.tell)(Event::Over(s.at.0, s.at.1));
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(o) = s.shared.lock().unwrap().over.take() {
                    o.destroy();
                }
                (s.tell)(Event::Left);
            }
            wl_data_device::Event::Drop => {
                let Some(o) = s.shared.lock().unwrap().over.take() else { return };
                // when we are both ends, this thread also has to answer: so the reading is not done here
                let (mut r, w) = match std::io::pipe() {
                    Ok(p) => p,
                    Err(_) => return,
                };
                o.receive(URIS.into(), w.as_fd());
                let _ = conn.flush();
                drop(w);
                let (send, got) = std::sync::mpsc::channel();
                DROPS.lock().unwrap().push((got, o, s.at, s.moving));
                std::thread::spawn(move || {
                    let mut b = vec![];
                    let _ = r.read_to_end(&mut b);
                    let _ = send.send(String::from_utf8_lossy(&b).into_owned());
                });
                (s.tell)(Event::Left);
            }
            _ => {}
        }
    }
    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Mutex::default()),
    ]);
}

type Drop = (std::sync::mpsc::Receiver<String>, WlDataOffer, (f32, f32), bool);
/// Dropped, but the files' names are still on the way.
static DROPS: Mutex<Vec<Drop>> = Mutex::new(Vec::new());

impl Wayland {
    /// Files that arrived. Called while something is waiting.
    pub fn arrived(&self) -> Vec<Event> {
        let mut out = vec![];
        DROPS.lock().unwrap().retain(|(got, o, at, moving)| match got.try_recv() {
            Ok(t) => {
                o.finish();
                o.destroy();
                out.push(Event::Dropped(uris(&t), at.0, at.1, *moving));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        if !out.is_empty() {
            let _ = self.conn.flush();
        }
        out
    }
    pub fn waiting(&self) -> bool {
        !DROPS.lock().unwrap().is_empty()
    }
}
