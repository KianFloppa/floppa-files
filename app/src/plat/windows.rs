//! Windows: the shell does trash, small pictures, dragging and "open with", so everything behaves like Explorer.

use super::{Drive, Program, Trashed};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, GENERIC_READ, GENERIC_WRITE, HWND, POINT, SIZE, SYSTEMTIME, WAIT_OBJECT_0};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, IDataObject, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SW_SHOWNORMAL};

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn from_wide(w: &[u16]) -> PathBuf {
    std::ffi::OsString::from_wide(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())]).into()
}

fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the shell gives a string that is ours to free
    unsafe {
        let p: PWSTR = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let out = from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0 as _));
        Some(out)
    }
}

/// Windows keeps pictures of programs and goes on showing the old logo after an update. This makes it look again.
pub fn refresh_icons() {
    let Ok(own) = std::env::current_exe() else { return };
    let path: Vec<u16> = own.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path ends with a zero and lives through both calls
    unsafe {
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(path.as_ptr().cast()), None);
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map_or_else(computer, PathBuf::from)
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(home, PathBuf::from).join("Floppa Files")
}

pub fn computer() -> PathBuf {
    format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())).into()
}

pub fn hidden(_name: &str, m: &std::fs::Metadata) -> bool {
    m.file_attributes() & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0
}

pub fn not_searched(_: &Path) -> bool {
    false
}

pub fn local(t: i64) -> (i32, u32, u32, u32, u32) {
    let ticks = ((t + 11_644_473_600).max(0) as u64) * 10_000_000;
    let f = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: both only write into the structs they are given
    unsafe {
        let _ = FileTimeToSystemTime(&f, &mut utc);
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut here).is_err() {
            here = utc;
        }
    }
    (here.wYear as i32, here.wMonth as u32, here.wDay as u32, here.wHour as u32, here.wMinute as u32)
}

/// Local time as seconds since 1970
pub fn from_local(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    let here = SYSTEMTIME { wYear: y as u16, wMonth: mo as u16, wDay: d as u16, wHour: h as u16, wMinute: mi as u16, ..Default::default() };
    let (mut utc, mut f) = (SYSTEMTIME::default(), FILETIME::default());
    // SAFETY: both only write into the structs they are given
    unsafe {
        if TzSpecificLocalTimeToSystemTime(None, &here, &mut utc).is_err() || SystemTimeToFileTime(&utc, &mut f).is_err() {
            return 0;
        }
    }
    ((f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64) / 10_000_000 - 11_644_473_600
}

pub fn free_space(p: &Path) -> Option<(u64, u64)> {
    let (mut free, mut all) = (0, 0);
    // SAFETY: valid string and places to write to
    unsafe { GetDiskFreeSpaceExW(PCWSTR(wide(p).as_ptr()), Some(&mut free), Some(&mut all), None).ok()? };
    Some((free, all))
}

pub fn places() -> Vec<(String, PathBuf)> {
    let mut out = vec![("Home".to_string(), home())];
    for (id, name) in [(&FOLDERID_Desktop, "Desktop"), (&FOLDERID_Downloads, "Downloads"), (&FOLDERID_Documents, "Documents"), (&FOLDERID_Pictures, "Pictures"), (&FOLDERID_Videos, "Videos"), (&FOLDERID_Music, "Music")] {
        if let Some(p) = known(id).filter(|p| p.is_dir()) {
            out.push((name.into(), p));
        }
    }
    let games = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap_or_default()).join("Steam\\steamapps\\common");
    if games.is_dir() {
        out.push(("Steam games".into(), games));
    }
    out
}

// ---------------------------------------------------------------- recycle bin

pub fn trash(list: &[PathBuf]) -> Result<(), String> {
    let mut from: Vec<u16> = list.iter().flat_map(wide).collect();
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        // it asks only when something is too big for the bin and would be gone for good
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    // SAFETY: a list of strings with two zeros at its end, alive during the call
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 && !op.fAnyOperationsAborted.as_bool() {
        return Ok(());
    }
    if list.iter().all(|p| !crate::ops::there(p)) {
        return Ok(());
    }
    Err(match r {
        0x20 => "a program is using it".into(),
        0x05 | 0x78 => "you don't have permission for that".into(),
        _ => "Windows couldn't do it".into(),
    })
}

/// Explorer's note next to each thing in the bin: its size, when, and from where.
fn note(b: &[u8]) -> Option<(PathBuf, i64)> {
    let num = |at: usize| Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?));
    let text = match num(0)? {
        1 => b.get(24..)?,
        2 => b.get(28..)?,
        _ => return None,
    };
    let w: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some((from_wide(&w), (num(16)? / 10_000_000) as i64 - 11_644_473_600))
}

pub fn trash_list() -> Vec<Trashed> {
    let mut out = vec![];
    for d in letters() {
        // one folder for each user; the others can't be read
        for user in std::fs::read_dir(format!("{d}\\$Recycle.Bin")).into_iter().flatten().flatten() {
            for e in std::fs::read_dir(user.path()).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Some(rest) = name.strip_prefix("$I") else { continue };
                let file = user.path().join(format!("$R{rest}"));
                if let Some((from, when)) = std::fs::read(e.path()).ok().and_then(|b| note(&b)).filter(|_| crate::ops::there(&file)) {
                    out.push(Trashed { file, info: e.path(), from, when });
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- drives

fn letters() -> Vec<String> {
    // SAFETY: only gives a number
    let bits = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|n| bits >> n & 1 == 1).map(|n| format!("{}:", (b'A' + n) as char)).collect()
}

pub fn drives_mark() -> u64 {
    // SAFETY: only gives a number
    unsafe { GetLogicalDrives() as u64 + 1 }
}

pub fn drives() -> Vec<Drive> {
    let mut out = vec![];
    for d in letters() {
        let root = format!("{d}\\");
        let w = wide(&root);
        let mut name = [0u16; 261];
        // SAFETY: valid strings, and the buffer is as long as said
        let kind = unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) };
        let ready = unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut name), None, None, None, None) }.is_ok();
        if !ready {
            continue; // an empty card reader or DVD drive
        }
        let label = from_wide(&name).to_string_lossy().into_owned();
        let label = if label.is_empty() { if kind == 2 { "USB drive" } else { "Local disk" }.to_string() } else { label };
        let (free, total) = free_space(Path::new(&root)).unwrap_or_default();
        out.push(Drive { name: format!("{label} ({d})"), at: Some(root.into()), id: d, free, total, removable: kind == 2, ..Drive::default() });
    }
    out
}

pub fn mount(id: &str) -> Result<PathBuf, String> {
    Ok(format!("{id}\\").into())
}

pub fn eject(d: &Drive) -> Result<(), String> {
    let w = wide(format!("\\\\.\\{}", d.id));
    // SAFETY: the handle is closed on every way out
    unsafe {
        let h = CreateFileW(PCWSTR(w.as_ptr()), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).map_err(|_| "Windows doesn't allow it")?;
        let tell = |code: u32| DeviceIoControl(h, code, None, 0, None, 0, None, None).is_ok();
        let mut locked = false;
        for _ in 0..10 {
            locked = tell(FSCTL_LOCK_VOLUME);
            if locked {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let ok = locked && tell(FSCTL_DISMOUNT_VOLUME) && tell(IOCTL_STORAGE_EJECT_MEDIA);
        let _ = CloseHandle(h);
        if ok { Ok(()) } else { Err("A program is still using this drive".into()) }
    }
}

pub fn same_drive(a: &Path, b: &Path) -> bool {
    let root = |p: &Path| std::path::absolute(p).ok().and_then(|p| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase()));
    root(a).is_some() && root(a) == root(b)
}

// ---------------------------------------------------------------- programs

fn shell(verb: &str, what: &std::ffi::OsStr, args: &str, dir: &Path) -> Result<(), String> {
    let (v, f, a, d) = (wide(verb), wide(what), wide(args), wide(dir));
    // SAFETY: four valid strings
    let r = unsafe { ShellExecuteW(None, PCWSTR(v.as_ptr()), PCWSTR(f.as_ptr()), PCWSTR(a.as_ptr()), PCWSTR(d.as_ptr()), SW_SHOWNORMAL) };
    match r.0 as isize {
        33.. => Ok(()),
        31 => Err("No program for this kind of file. Use \"Open with...\"".into()),
        5 => Err("You don't have permission for that".into()),
        2 | 3 => Err("It is not there any more".into()),
        _ => Err("Windows couldn't open it".into()),
    }
}

pub fn open(p: &Path) -> Result<(), String> {
    shell("open", p.as_os_str(), "", p.parent().unwrap_or(p))
}

pub fn open_address(a: &str) -> Result<(), String> {
    shell("open", a.as_ref(), "", &home())
}

/// Windows asks by itself before it starts something from the internet.
pub fn runnable(_: &Path) -> bool {
    false
}

pub fn run(p: &Path) -> Result<(), String> {
    open(p)
}

pub fn terminal(dir: &Path) -> Result<(), String> {
    // a path that ends in "\" would swallow the quote after it
    let d = format!("-d \"{}\\.\"", dir.to_string_lossy().trim_end_matches('\\'));
    shell("open", "wt.exe".as_ref(), &d, dir).or_else(|_| shell("open", "powershell.exe".as_ref(), "", dir))
}

pub fn programs(_: &Path) -> Vec<Program> {
    vec![]
}

/// Windows' own "Open with" window has a tick for that.
pub fn make_default(_: &str, _: &Path) -> Result<(), String> {
    Ok(())
}

pub const LINK: &str = "Make a shortcut here";

pub fn link(to: &Path, dir: &Path) -> Result<PathBuf, String> {
    let at = crate::ops::free_name(dir, &format!("{} - Shortcut.lnk", crate::ops::name_of(to).trim_end_matches([':', '\\'])), false);
    let (goal, file) = (wide(to), wide(&at));
    let folder = wide(to.parent().unwrap_or(to));
    thread_start();
    // SAFETY: the texts end with a zero and live through the calls
    let r = unsafe {
        windows::Win32::System::Com::CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER).and_then(|l| {
            l.SetPath(PCWSTR(goal.as_ptr()))?;
            if to.is_file() {
                l.SetWorkingDirectory(PCWSTR(folder.as_ptr()))?;
            }
            windows::core::Interface::cast::<windows::Win32::System::Com::IPersistFile>(&l)?.Save(PCWSTR(file.as_ptr()), true)
        })
    };
    r.map(|_| at).map_err(|e| e.message())
}

/// (can only be read, may be run as a program: that is not a thing here)
pub fn rights(p: &Path) -> Option<(bool, Option<bool>)> {
    std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| (m.permissions().readonly(), None))
}

pub fn set_rights(p: &Path, read_only: bool, _: Option<bool>) -> Result<(), String> {
    let mut r = std::fs::metadata(p).map_err(|e| crate::ops::plain(&e))?.permissions();
    r.set_readonly(read_only);
    std::fs::set_permissions(p, r).map_err(|e| crate::ops::plain(&e))
}

pub fn open_with(_: &str, _: &[PathBuf]) -> Result<(), String> {
    Err("Use \"Open with...\"".into())
}

pub fn ask_program(p: &Path) -> bool {
    let w = wide(p);
    let info = OPENASINFO { pcszFile: PCWSTR(w.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION };
    // SAFETY: the string lives longer than the call
    unsafe { SHOpenWithDialog(None, &info).is_ok() }
}

pub fn typed(t: &str) -> Option<PathBuf> {
    let t = if t.len() == 2 && t.ends_with(':') { format!("{t}\\") } else { t.to_string() };
    from_arg(&t).filter(|p| p.is_absolute())
}

pub fn from_arg(a: &str) -> Option<PathBuf> {
    let Some(r) = a.strip_prefix("file:///") else { return Some(a.trim_end_matches('"').into()) };
    let b = r.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| r.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    Some(String::from_utf8_lossy(&out).replace('/', "\\").into())
}

// ---------------------------------------------------------------- dragging

static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn window(h: isize) {
    WINDOW.store(h, Relaxed);
}

/// Drags files like Explorer. Comes back when they are dropped.
pub fn drag(files: &[PathBuf]) {
    // SAFETY: the lists of names are freed after the last use; the window toolkit has set up OLE on this thread
    unsafe {
        let ids: Vec<_> = files.iter().map(|f| ILCreateFromPathW(PCWSTR(wide(f).as_ptr()))).filter(|i| !i.is_null()).collect();
        let list: Vec<_> = ids.iter().map(|i| *i as *const _).collect();
        if let Ok(a) = SHCreateShellItemArrayFromIDLists(&list) {
            if let Ok(d) = a.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) {
                let _ = SHDoDragDrop(Some(HWND(WINDOW.load(Relaxed) as _)), &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
            }
        }
        ids.iter().for_each(|i| ILFree(Some(*i)));
    }
}

/// While something is dragged over the window, Windows tells it nothing about the mouse.
pub fn pointer(ctx: &eframe::egui::Context) -> Option<eframe::egui::Pos2> {
    let mut p = POINT::default();
    // SAFETY: only writes into the point
    unsafe {
        GetCursorPos(&mut p).ok()?;
        ScreenToClient(HWND(WINDOW.load(Relaxed) as _), &mut p).ok().ok()?;
    }
    let s = ctx.pixels_per_point();
    Some(eframe::egui::pos2(p.x as f32 / s, p.y as f32 / s))
}

// ---------------------------------------------------------------- small pictures

pub fn thread_start() {
    // SAFETY: once per thread, before the shell is used on it
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

pub fn wants_thumb(e: &crate::fsx::Entry) -> bool {
    use crate::fsx::Kind::*;
    matches!(e.kind, Picture | Video | Program | Document)
}

pub fn thumb(p: &Path, _: i64) -> Option<image::RgbaImage> {
    let side = crate::thumbs::SIDE as i32;
    let w = wide(p);
    // SAFETY: the bitmap and the screen are given back at the end; the buffer has room for every line
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
        let program = crate::fsx::kind(&crate::ops::name_of(p)) == crate::fsx::Kind::Program;
        let bmp = f.GetImage(SIZE { cx: side, cy: side }, if program { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY }).ok()?;
        let mut info = BITMAP::default();
        let n = GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _));
        let (bw, bh) = (info.bmWidth, info.bmHeight.abs());
        let mut out = None;
        if n > 0 && bw > 0 && bh > 0 && bw <= 1024 && bh <= 1024 {
            let mut head = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: bw, biHeight: -bh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut px = vec![0u8; (bw * bh * 4) as usize];
            let dc = GetDC(None);
            if GetDIBits(dc, bmp, 0, bh as u32, Some(px.as_mut_ptr().cast()), &mut head, DIB_RGB_COLORS) > 0 {
                let solid = px.chunks_exact(4).all(|c| c[3] == 0);
                for c in px.chunks_exact_mut(4) {
                    c.swap(0, 2);
                    if solid {
                        c[3] = 255;
                    } else if c[3] > 0 {
                        // the shell multiplies the colors with the opacity
                        let a = c[3] as u32;
                        c[..3].iter_mut().for_each(|v| *v = (*v as u32 * 255 / a).min(255) as u8);
                    }
                }
                out = image::RgbaImage::from_raw(bw as u32, bh as u32, px);
            }
            ReleaseDC(None, dc);
        }
        let _ = DeleteObject(bmp.into());
        out
    }
}

// ---------------------------------------------------------------- changes in the folder on screen

pub struct Watch {
    changed: Arc<dyn Fn() + Send + Sync>,
    round: Arc<AtomicU64>,
    dir: Option<PathBuf>,
}

impl Watch {
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Watch {
        Watch { changed: Arc::new(changed), round: Arc::default(), dir: None }
    }
    pub fn follow(&mut self, dir: Option<&Path>) {
        // looking at the same folder again: the thread for it still runs
        if self.dir.as_deref() == dir && dir.is_some_and(Path::exists) {
            return;
        }
        self.dir = dir.map(Path::to_path_buf);
        let n = self.round.fetch_add(1, Relaxed) + 1;
        let (Some(dir), changed, round) = (dir.map(wide), self.changed.clone(), self.round.clone()) else { return };
        std::thread::spawn(move || {
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            // SAFETY: the handle is closed at the end of the loop
            unsafe {
                let Ok(h) = FindFirstChangeNotificationW(PCWSTR(dir.as_ptr()), false, what) else { return };
                while round.load(Relaxed) == n {
                    if WaitForSingleObject(h, 400) == WAIT_OBJECT_0 {
                        std::thread::sleep(std::time::Duration::from_millis(120));
                        if FindNextChangeNotification(h).is_err() {
                            break;
                        }
                        if round.load(Relaxed) == n {
                            changed();
                        }
                    }
                }
                let _ = FindCloseChangeNotification(h);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::tests::Dir;

    #[test]
    fn trash_and_back() {
        let d = Dir::new("bin");
        let a = d.put("x\\eins ä.txt", "one");
        // the bin notes the long form, test machines have RUNNER~1 in their path
        let a = PathBuf::from(std::fs::canonicalize(a).unwrap().to_string_lossy().trim_start_matches("\\\\?\\"));
        trash(&[a.clone()]).unwrap();
        assert!(!a.exists());
        assert!(trash_list().iter().any(|t| t.from == a), "{:?}", trash_list());
        super::super::restore_from(&[a.clone()]).unwrap();
        assert_eq!(d.read("x\\eins ä.txt"), "one");
        assert!(trash_list().iter().all(|t| t.from != a));
    }

    #[test]
    fn what_windows_says() {
        assert!(drives().iter().any(|d| d.at == Some(computer()) && d.total > 0), "{:?}", drives());
        assert!(places().len() > 2);
        assert_eq!(from_arg("file:///C:/a%20b").unwrap(), PathBuf::from("C:\\a b"));
        assert_eq!(typed("c:").unwrap(), PathBuf::from("c:\\"));
        let (y, mo, d, h, mi) = local(1_766_000_040);
        assert_eq!(from_local(y, mo, d, h, mi), 1_766_000_040);
        thread_start();
        let i = thumb(Path::new("C:\\Windows\\explorer.exe"), 0).expect("an icon");
        assert!(i.width() >= 32 && i.pixels().any(|p| p.0[3] > 0));
    }

    #[test]
    fn hears_changes() {
        let d = Dir::new("watch");
        let (send, got) = std::sync::mpsc::channel();
        let send = std::sync::Mutex::new(send);
        let mut w = Watch::new(move || {
            let _ = send.lock().unwrap().send(());
        });
        w.follow(Some(&d.0));
        std::thread::sleep(std::time::Duration::from_millis(300));
        d.put("new.txt", "");
        got.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    }
}
