//! Linux: the desktop's own standards (trash, thumbnails, programs), UDisks for drives, inotify for changes.

#[path = "wl.rs"]
pub mod wl;

#[path = "net.rs"]
pub mod net;

use super::{Drive, Program, Trashed};
use std::collections::HashMap;
use std::ffi::{CString, OsString};
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use zbus::zvariant::Value;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from)
}

fn xdg(var: &str, or: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(or))
}

pub fn config_dir() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("floppa-files")
}

pub fn hidden(name: &str, _m: &fs::Metadata) -> bool {
    name.starts_with('.')
}

/// Not real folders: searching them never ends.
pub fn not_searched(p: &Path) -> bool {
    ["/proc", "/sys", "/dev", "/run/user", "/.snapshots"].iter().any(|s| p == Path::new(s))
}

pub fn local(t: i64) -> (i32, u32, u32, u32, u32) {
    // SAFETY: localtime_r only writes into the struct it is given
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&(t as libc::time_t), &mut tm);
        (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32)
    }
}

/// Local time as seconds since 1970
pub fn from_local(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    // SAFETY: mktime only reads and corrects the struct it is given
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_isdst) = (y - 1900, mo as i32 - 1, d as i32, h as i32, mi as i32, -1);
        libc::mktime(&mut tm) as i64
    }
}

/// (free, all) bytes
pub fn free_space(p: &Path) -> Option<(u64, u64)> {
    let c = CString::new(p.as_os_str().as_bytes()).ok()?;
    // SAFETY: valid C string, and statvfs only writes into the struct
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(c.as_ptr(), &mut s) == 0).then(|| (s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64))
    }
}

/// Home, Desktop, Downloads... in the user's language
pub fn places() -> Vec<(String, PathBuf)> {
    let text = fs::read_to_string(xdg("XDG_CONFIG_HOME", ".config").join("user-dirs.dirs")).unwrap_or_default();
    let mut out = vec![("Home".to_string(), home())];
    for (key, name) in [("DESKTOP", "Desktop"), ("DOWNLOAD", "Downloads"), ("DOCUMENTS", "Documents"), ("PICTURES", "Pictures"), ("VIDEOS", "Videos"), ("MUSIC", "Music")] {
        let line = text.lines().find_map(|l| l.trim().strip_prefix(&format!("XDG_{key}_DIR=")));
        let p = line.map_or_else(|| home().join(name), |v| PathBuf::from(v.trim_matches('"').replace("$HOME", &home().to_string_lossy())));
        // a folder that is switched off points to the home folder itself
        if p.is_dir() && p != home() {
            out.push((name.to_string(), p));
        }
    }
    let games = xdg("XDG_DATA_HOME", ".local/share").join("Steam/steamapps/common");
    if games.is_dir() {
        out.push(("Steam games".into(), games));
    }
    out
}

pub fn computer() -> PathBuf {
    "/".into()
}

// ---------------------------------------------------------------- trash (freedesktop.org trash specification)

fn trash_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("Trash")
}

fn uid() -> u32 {
    // SAFETY: getuid can't fail
    unsafe { libc::getuid() }
}

/// The top folder of the drive that `p` is on.
fn top_of(p: &Path) -> Option<PathBuf> {
    let dev = fs::symlink_metadata(p).ok()?.dev();
    let mut top = p.to_path_buf();
    while let Some(up) = top.parent() {
        if fs::symlink_metadata(up).ok()?.dev() != dev {
            break;
        }
        top = up.to_path_buf();
    }
    Some(top)
}

fn encode(p: &Path) -> String {
    p.as_os_str().as_bytes().iter().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn decode(s: &str) -> PathBuf {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    PathBuf::from(OsString::from_vec(out))
}

pub fn uri(p: &Path) -> String {
    format!("file://{}", encode(p))
}

/// "file:///a%20b" or a plain path
pub fn from_uri(s: &str) -> Option<PathBuf> {
    match s.strip_prefix("file://") {
        Some(r) => Some(decode(&r[r.find('/')?..])),
        None if s.contains("://") => None,
        None => Some(s.into()),
    }
}

fn trash_one(p: &Path) -> Result<(), String> {
    let e = |e: std::io::Error| crate::ops::plain(&e);
    let home_trash = trash_home();
    fs::create_dir_all(&home_trash).map_err(e)?;
    let dev = fs::symlink_metadata(p.parent().unwrap_or(p)).map_err(e)?.dev();
    let own_dev = fs::symlink_metadata(p).map_err(e)?.dev();
    if dev != own_dev {
        return Err("this is a drive, not a folder".into());
    }
    let (dir, written) = if fs::metadata(&home_trash).map_err(e)?.dev() == dev {
        (home_trash, p.to_path_buf())
    } else {
        let top = top_of(p.parent().unwrap_or(p)).ok_or("the drive is gone")?;
        let shared = top.join(".Trash");
        // the shared folder counts only when it is a real folder with the sticky bit
        let ok = fs::symlink_metadata(&shared).is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0);
        let dir = if ok { shared.join(uid().to_string()) } else { top.join(format!(".Trash-{}", uid())) };
        (dir, p.strip_prefix(&top).unwrap_or(p).to_path_buf())
    };
    for d in [&dir, &dir.join("files"), &dir.join("info")] {
        if !d.is_dir() {
            fs::create_dir(d).map_err(|_| "this drive has no trash".to_string())?;
            let _ = fs::set_permissions(d, fs::Permissions::from_mode(0o700));
        }
    }
    let name = crate::ops::name_of(p);
    let (y, mo, d, h, mi) = local(crate::fsx::now());
    let text = format!("[Trash Info]\nPath={}\nDeletionDate={y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{:02}\n", encode(&written), crate::fsx::now().rem_euclid(60));
    for n in 1..10_000 {
        let as_name = if n == 1 { name.clone() } else { format!("{name}.{n}") };
        let info = dir.join("info").join(format!("{as_name}.trashinfo"));
        // the info file reserves the name, as the specification asks for
        match fs::File::options().write(true).create_new(true).open(&info) {
            Ok(mut f) => {
                std::io::Write::write_all(&mut f, text.as_bytes()).map_err(e)?;
                return match crate::ops::rename_new(p, &dir.join("files").join(&as_name)) {
                    Ok(()) => Ok(()),
                    Err(x) => {
                        let _ = fs::remove_file(&info);
                        if x.kind() == std::io::ErrorKind::AlreadyExists {
                            continue;
                        }
                        Err(crate::ops::plain(&x))
                    }
                };
            }
            Err(x) if x.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(x) => return Err(crate::ops::plain(&x)),
        }
    }
    Err("the trash is full".into())
}

pub fn trash(list: &[PathBuf]) -> Result<(), String> {
    if list.iter().any(|p| net::of(p).is_some()) {
        return Err("network drives and phones have none".into());
    }
    for p in list {
        trash_one(p).map_err(|e| format!("{}: {e}", crate::ops::name_of(p)))?;
    }
    Ok(())
}

fn trash_in(dir: &Path, top: Option<&Path>, out: &mut Vec<Trashed>) {
    for e in fs::read_dir(dir.join("info")).into_iter().flatten().flatten() {
        let n = e.file_name();
        let Some(name) = n.as_bytes().strip_suffix(b".trashinfo") else { continue };
        let file = dir.join("files").join(std::ffi::OsStr::from_bytes(name));
        let Ok(text) = fs::read_to_string(e.path()) else { continue };
        let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k));
        let Some(from) = get("Path=").map(decode) else { continue };
        if !crate::ops::there(&file) {
            continue;
        }
        let when = e.metadata().ok().map_or(0, |m| m.mtime());
        let from = match top {
            // "../" in a stick's trash must not lead somewhere else
            Some(t) if !from.is_absolute() => crate::ops::tidy(&Path::new("/").join(from)).strip_prefix("/").map(|r| t.join(r)).unwrap_or_default(),
            Some(_) => continue,
            None if from.is_absolute() => from,
            None => continue,
        };
        out.push(Trashed { file, info: e.path(), from, when });
    }
}

pub fn trash_list() -> Vec<Trashed> {
    let mut out = vec![];
    trash_in(&trash_home(), None, &mut out);
    for top in mounts().into_iter().filter(|m| m != Path::new("/")) {
        trash_in(&top.join(format!(".Trash-{}", uid())), Some(&top), &mut out);
        trash_in(&top.join(".Trash").join(uid().to_string()), Some(&top), &mut out);
    }
    out
}

/// Where real drives are mounted.
fn mounts() -> Vec<PathBuf> {
    let text = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    text.lines()
        .filter(|l| l.starts_with("/dev/"))
        .filter_map(|l| l.split(' ').nth(1))
        .map(|m| PathBuf::from(m.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\")))
        .collect()
}

// ---------------------------------------------------------------- drives

/// One line of `lsblk -P`: KEY="value" pairs, with \x20 for special letters
fn pairs(line: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut rest = line;
    while let Some((k, r)) = rest.split_once("=\"") {
        let Some((v, r)) = r.split_once('"') else { break };
        let (b, mut val, mut i) = (v.as_bytes(), Vec::new(), 0);
        while i < b.len() {
            match (b[i] == b'\\').then(|| v.get(i + 2..i + 4)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(x) => {
                    val.push(x);
                    i += 4;
                }
                None => {
                    val.push(b[i]);
                    i += 1;
                }
            }
        }
        out.insert(k.trim().to_string(), String::from_utf8_lossy(&val).into_owned());
        rest = r;
    }
    out
}

fn drives_from(text: &str, udev: &dyn Fn(&str) -> String) -> Vec<Drive> {
    let mut out: Vec<Drive> = vec![];
    for l in text.lines() {
        let p = pairs(l);
        let g = |k: &str| p.get(k).map_or("", |s| s.as_str());
        let at: Vec<&str> = g("MOUNTPOINTS").split('\n').filter(|m| m.starts_with('/')).collect();
        let root = at.contains(&"/");
        let fs = g("FSTYPE");
        let part = g("PARTTYPE").to_ascii_lowercase();
        // the start partition, Windows' reserved and rescue partitions, swap, parts of encrypted or combined drives
        let system = ["c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "e3c9e316-0b5c-4db8-817d-f92df00215ae", "de94bba4-06d1-4d40-a16a-bfd50179d6ac", "0x27", "0xef"].contains(&part.as_str());
        if fs.is_empty() || system || matches!(fs, "swap" | "crypto_LUKS" | "LVM2_member" | "linux_raid_member" | "squashfs" | "BitLocker" | "zfs_member") {
            continue;
        }
        if (g("TYPE") == "loop" && at.is_empty()) || at.iter().any(|m| m.starts_with("/boot") || m.starts_with("/efi")) {
            continue;
        }
        let u = udev(g("MAJ:MIN"));
        if u.contains("UDISKS_IGNORE=1") {
            continue;
        }
        let total: u64 = g("SIZE").parse().unwrap_or(0);
        let named = u.lines().find_map(|l| l.strip_prefix("E:UDISKS_NAME=")).unwrap_or("");
        let name = if root {
            "FloppaOS".to_string()
        } else if !g("LABEL").is_empty() {
            g("LABEL").to_string()
        } else if !named.is_empty() {
            named.to_string()
        } else {
            format!("{} drive", crate::fsx::size(total))
        };
        let at = if root { Some(PathBuf::from("/")) } else { at.iter().min_by_key(|m| m.len()).map(PathBuf::from) };
        let removable = !root && (g("RM") == "1" || g("HOTPLUG") == "1");
        let d = Drive { name, at, id: g("NAME").into(), free: 0, total, removable, ..Drive::default() };
        if root {
            out.insert(0, d);
        } else {
            out.push(d);
        }
    }
    out
}

pub fn drives() -> Vec<Drive> {
    let text = Command::new("lsblk").args(["-Pbpo", "NAME,LABEL,FSTYPE,SIZE,MOUNTPOINTS,RM,HOTPLUG,PARTTYPE,TYPE,MAJ:MIN"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut list = drives_from(&text, &|n| fs::read_to_string(format!("/run/udev/data/b{n}")).unwrap_or_default());
    if list.iter().all(|d| d.at.as_deref() != Some(Path::new("/"))) {
        list.insert(0, Drive { name: "System".into(), at: Some("/".into()), ..Drive::default() });
    }
    let os = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let os = os.lines().find_map(|l| l.strip_prefix("NAME=")).map_or("System", |n| n.trim_matches('"')).to_string();
    for d in &mut list {
        if d.at.as_deref() == Some(Path::new("/")) {
            d.name = os.clone();
        }
        if let Some((free, all)) = d.at.as_deref().and_then(free_space) {
            (d.free, d.total) = (free, all);
        }
    }
    list.extend(net::drives());
    list
}

fn udisks(args: &[&str]) -> Result<String, String> {
    let o = Command::new("udisksctl").args(args).stdin(Stdio::null()).output().map_err(|_| "udisksctl is missing".to_string())?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
    }
    let e = String::from_utf8_lossy(&o.stderr).into_owned();
    Err(if e.contains("busy") {
        "A program is still using this drive".into()
    } else if e.contains("NotAuthorized") || e.contains("Not authorized") {
        "Not allowed without the password".into()
    } else {
        e.lines().last().unwrap_or("That didn't work").rsplit(": ").next().unwrap_or("").to_string()
    })
}

/// Opens a drive that is there but not mounted yet.
///
/// Windows drives need more than one try: Linux' own driver (ntfs3) refuses a drive that Windows did not close, and with
/// "fast startup" Windows never does. ntfs-3g opens it, for looking only if Windows is asleep on it. All tries go over one
/// connection, so the password is asked once.
pub fn mount(id: &str) -> Result<PathBuf, String> {
    let bus = system().ok_or("The system service for drives (udisks2) doesn't answer")?;
    let block = call(bus, "/org/freedesktop/UDisks2/Manager", "org.freedesktop.UDisks2.Manager", "ResolveDevice", &(HashMap::from([("path", Value::from(id))]), options(&[])))
        .and_then(|m| m.body().deserialize::<Vec<zbus::zvariant::OwnedObjectPath>>().map_err(Refused::from))
        .map_err(|e| e.1)?
        .into_iter()
        .next()
        .ok_or("The drive is gone")?;
    let fs = |m: &str, o: &[(&'static str, &'static str)]| call(bus, block.as_str(), "org.freedesktop.UDisks2.Filesystem", m, &(options(o),));
    let open = |o: &[(&'static str, &'static str)]| fs("Mount", o).and_then(|m| m.body().deserialize::<String>().map_err(Refused::from)).map(PathBuf::from);
    let ntfs = Command::new("lsblk").args(["-dno", "FSTYPE", id]).output().is_ok_and(|o| o.stdout.trim_ascii() == b"ntfs");
    let first = open(&[]);
    if !ntfs {
        return first.map_err(|e| e.1);
    }
    let at = match first {
        Err(e) if e.0 => return Err(e.1),
        Err(_) => open(&[("fstype", "ntfs")]).or_else(|_| open(&[("options", "ro")])).map_err(|_| "Windows has not closed this drive. Start Windows, choose Restart there, then try again.".to_string())?,
        Ok(p) => p,
    };
    // Windows would write its old state over everything changed here
    if asleep(&at) && !read_only(&at) {
        fs("Unmount", &[]).map_err(|e| e.1)?;
        return open(&[("options", "ro")]).map_err(|e| e.1);
    }
    Ok(at)
}

/// (nobody allowed it: no use in trying again, what to tell)
struct Refused(bool, String);

impl From<zbus::Error> for Refused {
    fn from(e: zbus::Error) -> Refused {
        let name = if let zbus::Error::MethodError(n, _, _) = &e { n.as_str() } else { "" };
        if name.contains("NotAuthorized") {
            Refused(true, "Not allowed without the password".into())
        } else {
            Refused(name.ends_with("AlreadyMounted"), e.to_string().rsplit(": ").next().unwrap_or("").trim().to_string())
        }
    }
}

fn system() -> Option<&'static zbus::blocking::Connection> {
    static BUS: std::sync::OnceLock<Option<zbus::blocking::Connection>> = std::sync::OnceLock::new();
    BUS.get_or_init(|| zbus::blocking::Connection::system().ok()).as_ref()
}

fn options(o: &[(&'static str, &'static str)]) -> HashMap<&'static str, Value<'static>> {
    o.iter().map(|(k, v)| (*k, Value::from(*v))).collect()
}

/// Asks udisks2, which may show the window for the password.
fn call<B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType>(bus: &zbus::blocking::Connection, path: &str, face: &str, method: &str, body: &B) -> Result<zbus::Message, Refused> {
    let m = zbus::Message::method_call(path, method).and_then(|m| m.destination("org.freedesktop.UDisks2")).and_then(|m| m.interface(face)).and_then(|m| m.with_flags(zbus::message::Flags::AllowInteractiveAuth)).and_then(|m| m.build(body))?;
    let n = m.primary_header().serial_num();
    // before sending, or a quick answer is missed
    let answers = zbus::blocking::MessageIterator::from(bus);
    bus.send(&m)?;
    for a in answers {
        let a = a?;
        if a.header().reply_serial() == Some(n) {
            return if a.message_type() == zbus::message::Type::Error { Err(zbus::Error::from(a).into()) } else { Ok(a) };
        }
    }
    Err(Refused(true, "The system service for drives doesn't answer".into()))
}

/// Windows sleeps on this drive ("fast startup" or hibernated).
pub fn asleep(at: &Path) -> bool {
    let mut b = [0u8; 4];
    fs::File::open(at.join("hiberfil.sys")).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b)).is_ok() && b.eq_ignore_ascii_case(b"hibr")
}

pub fn read_only(at: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(at.as_os_str().as_bytes()) else { return false };
    // SAFETY: a valid path and a struct of the right size, filled by the call
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        libc::statvfs(c.as_ptr(), &mut s) == 0 && s.f_flag & libc::ST_RDONLY != 0
    }
}

pub fn eject(d: &Drive) -> Result<(), String> {
    if d.what != super::What::Disk {
        return net::close(&d.id);
    }
    if d.at.is_some() {
        udisks(&["unmount", "-b", &d.id])?;
    }
    if d.removable {
        // off is the last step; a card reader can't, and that is fine
        let _ = udisks(&["power-off", "-b", &d.id]);
    }
    Ok(())
}

// ---------------------------------------------------------------- programs

fn start(mut c: Command) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().map_err(|e| crate::ops::plain(&e))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub fn open(p: &Path) -> Result<(), String> {
    let mut c = Command::new("xdg-open");
    c.arg(p).current_dir(home());
    start(c)
}

pub fn open_address(a: &str) -> Result<(), String> {
    let mut c = Command::new("xdg-open");
    c.arg(a);
    start(c)
}

/// Can this be started, not only opened? ELF, AppImage or a script with "#!".
pub fn runnable(p: &Path) -> bool {
    let mut b = [0u8; 4];
    let n = fs::File::open(p).and_then(|mut f| std::io::Read::read(&mut f, &mut b)).unwrap_or(0);
    fs::metadata(p).is_ok_and(|m| m.is_file()) && (n == 4 && &b == b"\x7fELF" || n >= 2 && b.starts_with(b"#!") && fs::metadata(p).is_ok_and(|m| m.mode() & 0o111 != 0))
}

pub fn run(p: &Path) -> Result<(), String> {
    let m = fs::metadata(p).map_err(|e| crate::ops::plain(&e))?;
    if m.mode() & 0o100 == 0 {
        fs::set_permissions(p, fs::Permissions::from_mode(m.mode() | 0o100)).map_err(|e| crate::ops::plain(&e))?;
    }
    let mut c = Command::new(p);
    c.current_dir(p.parent().unwrap_or(Path::new("/")));
    start(c)
}

pub fn terminal(dir: &Path) -> Result<(), String> {
    for t in ["floppa-terminal", "konsole", "ptyxis", "gnome-terminal", "kitty", "alacritty", "xfce4-terminal", "foot", "xterm"] {
        let mut c = Command::new(t);
        c.current_dir(dir);
        if start(c).is_ok() {
            return Ok(());
        }
    }
    Err("No terminal is installed".into())
}

fn data_dirs() -> Vec<PathBuf> {
    let mut v = vec![xdg("XDG_DATA_HOME", ".local/share")];
    let more = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    v.extend(more.split(':').map(PathBuf::from));
    v
}

/// "text/plain" for a file name, from the system's own list
pub fn mime(name: &str) -> Option<String> {
    use std::sync::OnceLock;
    static LIST: OnceLock<HashMap<String, (u32, String)>> = OnceLock::new();
    let list = LIST.get_or_init(|| {
        let mut m: HashMap<String, (u32, String)> = HashMap::new();
        for d in data_dirs() {
            for l in fs::read_to_string(d.join("mime/globs2")).unwrap_or_default().lines() {
                let mut s = l.split(':');
                if let (Some(w), Some(t), Some(g)) = (s.next().and_then(|w| w.parse().ok()), s.next(), s.next().and_then(|g| g.strip_prefix("*."))) {
                    if m.get(g).is_none_or(|(old, _)| *old < w) {
                        m.insert(g.to_ascii_lowercase(), (w, t.to_string()));
                    }
                }
            }
        }
        m
    });
    // "a.tar.gz": the longest ending wins
    let low = name.to_ascii_lowercase();
    low.match_indices('.').find_map(|(i, _)| list.get(&low[i + 1..])).map(|x| x.1.clone())
}

struct Desktop {
    name: String,
    exec: String,
    shown: bool,
}

fn desktop(id: &str) -> Option<Desktop> {
    let text = data_dirs().iter().find_map(|d| fs::read_to_string(d.join("applications").join(id)).ok())?;
    let main = text.split("\n[").next()?;
    let get = |k: &str| main.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    Some(Desktop { name: get("Name=")?, exec: get("Exec=")?, shown: get("Hidden=").as_deref() != Some("true") })
}

/// Programs for "Open with", the usual one first.
pub fn programs(p: &Path) -> Vec<Program> {
    let name = crate::ops::name_of(p);
    let Some(t) = (if p.is_dir() { Some("inode/directory".to_string()) } else { mime(&name) }) else { return vec![] };
    let mut types = vec![t.clone()];
    if t != "text/plain" && crate::fsx::kind(&name) == crate::fsx::Kind::Text {
        types.push("text/plain".into());
    }
    let mut ids: Vec<String> = vec![];
    if let Ok(o) = Command::new("xdg-mime").args(["query", "default", &t]).output() {
        ids.push(String::from_utf8_lossy(&o.stdout).trim().to_string());
    }
    for t in types {
        for d in data_dirs() {
            let cache = fs::read_to_string(d.join("applications/mimeinfo.cache")).unwrap_or_default();
            ids.extend(cache.lines().filter_map(|l| l.strip_prefix(&format!("{t}="))).flat_map(|v| v.split(';')).map(String::from));
        }
    }
    let mut out: Vec<Program> = vec![];
    for id in ids.into_iter().filter(|i| !i.is_empty()) {
        if out.iter().all(|p| p.id != id) {
            if let Some(d) = desktop(&id).filter(|d| d.shown) {
                out.push(Program { name: d.name, id });
            }
        }
    }
    out
}

/// A desktop file's Exec line as program and arguments.
fn exec_words(exec: &str, files: &[PathBuf]) -> Vec<OsString> {
    let (mut words, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut it = exec.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' if quoted => cur.extend(it.next()),
            '"' => (quoted, any) = (!quoted, true),
            ' ' if !quoted => {
                if any || !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        words.push(cur);
    }
    let mut out: Vec<OsString> = vec![];
    for w in words {
        match w.as_str() {
            "%f" => out.extend(files.first().map(|p| p.clone().into())),
            "%F" => out.extend(files.iter().map(|p| p.clone().into())),
            "%u" => out.extend(files.first().map(|p| uri(p).into())),
            "%U" => out.extend(files.iter().map(|p| uri(p).into())),
            "%i" | "%c" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            _ if w.contains("%u") || w.contains("%f") => out.extend(files.first().map(|p| w.replace("%u", &uri(p)).replace("%f", &p.to_string_lossy()).into())),
            _ => out.push(w.replace("%%", "%").into()),
        }
    }
    out
}

pub fn open_with(id: &str, files: &[PathBuf]) -> Result<(), String> {
    let d = desktop(id).ok_or("This program is gone")?;
    let many = d.exec.contains("%F") || d.exec.contains("%U");
    for part in files.chunks(if many { files.len().max(1) } else { 1 }) {
        let w = exec_words(&d.exec, part);
        let mut c = Command::new(w.first().ok_or("This program can't be started")?);
        c.args(&w[1..]).current_dir(home());
        start(c)?;
    }
    Ok(())
}

/// From now on this kind of file opens with that program.
pub fn make_default(id: &str, p: &Path) -> Result<(), String> {
    let t = mime(&crate::ops::name_of(p)).ok_or("The system doesn't know this kind of file")?;
    let ok = Command::new("xdg-mime").args(["default", id, &t]).status().is_ok_and(|s| s.success());
    if ok { Ok(()) } else { Err("The system didn't take the change".into()) }
}

pub const LINK: &str = "Make a link here";

pub fn link(to: &Path, dir: &Path) -> Result<PathBuf, String> {
    let at = crate::ops::free_name(dir, &format!("Link to {}", crate::ops::name_of(to)), to.is_dir());
    std::os::unix::fs::symlink(to, &at).map_err(|e| crate::ops::plain(&e)).map(|_| at)
}

/// (can only be read, may be run as a program). None when it isn't ours to change.
pub fn rights(p: &Path) -> Option<(bool, Option<bool>)> {
    let m = fs::symlink_metadata(p).ok().filter(|m| !m.file_type().is_symlink())?;
    // SAFETY: only asks who we are
    let ours = m.uid() == unsafe { libc::geteuid() };
    ours.then(|| (m.mode() & 0o200 == 0, m.is_file().then_some(m.mode() & 0o100 != 0)))
}

pub fn set_rights(p: &Path, read_only: bool, run: Option<bool>) -> Result<(), String> {
    let old = fs::metadata(p).map_err(|e| crate::ops::plain(&e))?.mode() & 0o7777;
    let mut m = if read_only { old & !0o222 } else { old | 0o200 };
    if let Some(run) = run {
        // whoever may read it may also run it
        m = if run { m | (m & 0o444) >> 2 } else { m & !0o111 };
    }
    fs::set_permissions(p, fs::Permissions::from_mode(m)).map_err(|e| crate::ops::plain(&e))
}

/// Linux has the list above; Windows asks with its own window.
pub fn ask_program(_p: &Path) -> bool {
    false
}

/// A typed path that is complete by itself.
pub fn typed(t: &str) -> Option<PathBuf> {
    from_uri(t).filter(|p| p.is_absolute())
}

pub fn same_drive(a: &Path, b: &Path) -> bool {
    // all network drives look like one to the system
    net::of(a) == net::of(b) && matches!((fs::symlink_metadata(a), fs::metadata(b)), (Ok(x), Ok(y)) if x.dev() == y.dev())
}

/// Where the mouse is while another program drags over the window; the window toolkit knows it here.
pub fn pointer(_: &eframe::egui::Context) -> Option<eframe::egui::Pos2> {
    None
}

// ---------------------------------------------------------------- small pictures (freedesktop.org thumbnail specification)

pub fn thread_start() {}

pub fn wants_thumb(e: &crate::fsx::Entry) -> bool {
    // a preview would fetch the whole file from the phone
    matches!(e.kind, crate::fsx::Kind::Picture | crate::fsx::Kind::Video) && !net::phone(&e.path)
}

pub fn thumb(p: &Path, time: i64) -> Option<image::RgbaImage> {
    let store = xdg("XDG_CACHE_HOME", ".cache").join("thumbnails");
    let (u, inside) = (uri(p), p.starts_with(&store));
    let name = format!("{:x}.png", md5::compute(&u));
    for size in ["large", "x-large"] {
        if let Some(i) = stored(&store.join(size).join(&name), time).filter(|_| !inside) {
            return Some(i);
        }
    }
    let kind = crate::fsx::kind(&crate::ops::name_of(p));
    let img = match kind {
        crate::fsx::Kind::Picture => crate::thumbs::picture(p).or_else(|| by_ffmpeg(p, "0")),
        _ => by_ffmpeg(p, "3").or_else(|| by_ffmpeg(p, "0")),
    }?;
    // small pictures are read faster than their thumbnail would be
    let worth = kind == crate::fsx::Kind::Video || fs::metadata(p).is_ok_and(|m| m.len() > 200_000);
    if !inside && worth {
        store_it(&store.join("large"), &name, &u, time, &img);
    }
    Some(img)
}

fn stored(f: &Path, time: i64) -> Option<image::RgbaImage> {
    let r = png::Decoder::new(std::io::BufReader::new(fs::File::open(f).ok()?)).read_info().ok()?;
    let ok = r.info().uncompressed_latin1_text.iter().any(|t| t.keyword == "Thumb::MTime" && t.text.split('.').next().and_then(|t| t.parse().ok()) == Some(time));
    ok.then(|| crate::thumbs::picture(f)).flatten()
}

fn store_it(dir: &Path, name: &str, u: &str, time: i64, i: &image::RgbaImage) {
    let _ = fs::create_dir_all(dir);
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    let write = || -> Option<()> {
        let f = fs::File::options().write(true).create(true).truncate(true).mode(0o600).open(&part).ok()?;
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), i.width(), i.height());
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.add_text_chunk("Thumb::URI".into(), u.into()).ok()?;
        e.add_text_chunk("Thumb::MTime".into(), time.to_string()).ok()?;
        let mut w = e.write_header().ok()?;
        w.write_image_data(i.as_raw()).ok()?;
        w.finish().ok()
    };
    if write().and_then(|_| fs::rename(&part, dir.join(name)).ok()).is_none() {
        let _ = fs::remove_file(&part);
    }
}

fn by_ffmpeg(p: &Path, second: &str) -> Option<image::RgbaImage> {
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-threads", "1", "-ss", second, "-i"]).arg(std::path::absolute(p).ok()?);
    c.args(["-frames:v", "1", "-an", "-vf", "scale=256:256:force_original_aspect_ratio=decrease", "-f", "image2pipe", "-c:v", "png", "-"]);
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let read = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = std::io::Read::read_to_end(&mut out, &mut b);
        b
    });
    // a broken video can keep it busy forever
    let start = std::time::Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed().as_secs() >= 10 {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    image::load_from_memory(&read.join().ok()?).ok().map(|i| i.into_rgba8())
}

// ---------------------------------------------------------------- changes in the folder on screen

pub struct Watch {
    fd: i32,
    wd: i32,
}

impl Watch {
    pub fn new(changed: impl Fn() + Send + 'static) -> Watch {
        // SAFETY: plain system calls; the buffer belongs to the thread and is as long as said
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd >= 0 {
            std::thread::spawn(move || {
                let mut b = [0u8; 8192];
                loop {
                    let n = unsafe { libc::read(fd, b.as_mut_ptr().cast(), b.len()) };
                    if n <= 0 {
                        break;
                    }
                    // the note that a folder is not watched any more is an answer to ourselves, not a change
                    let (mut at, mut real) = (0, false);
                    while at + 16 <= n as usize {
                        let num = |o: usize| u32::from_ne_bytes(b[at + o..at + o + 4].try_into().unwrap());
                        real |= num(4) & libc::IN_IGNORED == 0;
                        at += 16 + num(12) as usize;
                    }
                    if !real {
                        continue;
                    }
                    // many changes at once are one change for us
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    let mut more: libc::c_int = 0;
                    unsafe { libc::ioctl(fd, libc::FIONREAD, &mut more) };
                    while more > 0 && unsafe { libc::read(fd, b.as_mut_ptr().cast(), b.len()) } > 0 {
                        unsafe { libc::ioctl(fd, libc::FIONREAD, &mut more) };
                    }
                    changed();
                }
            });
        }
        Watch { fd, wd: -1 }
    }
    pub fn follow(&mut self, dir: Option<&Path>) {
        use libc::*;
        // SAFETY: valid C string for the time of the call
        unsafe {
            // the same folder again gives the same number and disturbs nothing
            let new = dir.and_then(|d| CString::new(d.as_os_str().as_bytes()).ok()).map_or(-1, |c| {
                inotify_add_watch(self.fd, c.as_ptr(), IN_CREATE | IN_DELETE | IN_MOVED_FROM | IN_MOVED_TO | IN_CLOSE_WRITE | IN_ATTRIB | IN_DELETE_SELF | IN_MOVE_SELF | IN_ONLYDIR)
            });
            if self.wd >= 0 && self.wd != new {
                inotify_rm_watch(self.fd, self.wd);
            }
            self.wd = new;
        }
    }
}

/// Changes when a drive is plugged in, opened or removed.
pub fn drives_mark() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    fs::read_to_string("/proc/self/mounts").unwrap_or_default().hash(&mut h);
    fs::read_to_string("/proc/partitions").unwrap_or_default().hash(&mut h);
    // phones: something plugged into a USB port
    for bus in fs::read_dir("/dev/bus/usb").into_iter().flatten().flatten() {
        fs::read_dir(bus.path()).map_or(0, Iterator::count).hash(&mut h);
    }
    h.finish()
}

pub fn from_arg(a: &str) -> Option<PathBuf> {
    from_uri(a)
}

/// "Show in folder" of browsers, Steam and others: they ask for org.freedesktop.FileManager1 on the session bus, which
/// starts this and lets it go again after half a minute.
pub fn show_in_folder_service() {
    struct Manager(std::sync::Arc<std::sync::Mutex<std::time::Instant>>);
    impl Manager {
        fn show(&self, uris: Vec<String>, select: bool) {
            *self.0.lock().unwrap() = std::time::Instant::now();
            let mut by_folder: Vec<(PathBuf, Vec<PathBuf>)> = vec![];
            for p in uris.iter().filter_map(|u| from_uri(u)) {
                let dir = if select { p.parent().unwrap_or(&p).to_path_buf() } else { p.clone() };
                match by_folder.iter_mut().find(|f| f.0 == dir) {
                    Some(f) => f.1.push(p),
                    None => by_folder.push((dir, vec![p])),
                }
            }
            for (dir, files) in by_folder.into_iter().take(10) {
                let mut c = Command::new(crate::update::exe().unwrap_or("floppa-files".into()));
                if select {
                    c.arg("--select").args(files);
                } else {
                    c.arg(dir);
                }
                let _ = start(c);
            }
        }
    }
    #[zbus::interface(name = "org.freedesktop.FileManager1")]
    impl Manager {
        fn show_items(&self, uris: Vec<String>, _startup_id: String) {
            self.show(uris, true);
        }
        fn show_folders(&self, uris: Vec<String>, _startup_id: String) {
            self.show(uris, false);
        }
        fn show_item_properties(&self, uris: Vec<String>, _startup_id: String) {
            self.show(uris, true);
        }
    }
    let last = std::sync::Arc::new(std::sync::Mutex::new(std::time::Instant::now()));
    let bus = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.serve_at("/org/freedesktop/FileManager1", Manager(last.clone())))
        .and_then(|b| b.name("org.freedesktop.FileManager1"))
        .and_then(|b| b.build());
    if let Err(e) = bus {
        return eprintln!("show in folder: {e}");
    }
    while last.lock().unwrap().elapsed().as_secs() < 30 {
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::tests::Dir;

    #[test]
    fn drives_as_lsblk_says() {
        let t = r#"NAME="/dev/nvme0n1p1" LABEL="" FSTYPE="vfat" SIZE="1073741824" MOUNTPOINTS="/boot/efi" RM="0" HOTPLUG="0" PARTTYPE="c12a7328-f81f-11d2-ba4b-00a0c93ec93b" TYPE="part" MAJ:MIN="259:1"
NAME="/dev/nvme0n1p3" LABEL="" FSTYPE="ntfs" SIZE="500000000000" MOUNTPOINTS="" RM="0" HOTPLUG="0" PARTTYPE="ebd0a0a2-b9e5-4433-87c0-68b6b72699c7" TYPE="part" MAJ:MIN="259:3"
NAME="/dev/nvme0n1p5" LABEL="FloppaOS" FSTYPE="btrfs" SIZE="200000000000" MOUNTPOINTS="/home\x0a/" RM="0" HOTPLUG="0" PARTTYPE="x" TYPE="part" MAJ:MIN="259:5"
NAME="/dev/sda1" LABEL="My\x20Stick" FSTYPE="exfat" SIZE="64000000000" MOUNTPOINTS="/run/media/k/My\x20Stick" RM="1" HOTPLUG="1" PARTTYPE="0x7" TYPE="part" MAJ:MIN="8:1"
NAME="/dev/sdb1" LABEL="FLOPPASETUP" FSTYPE="vfat" SIZE="1" MOUNTPOINTS="" RM="0" HOTPLUG="0" PARTTYPE="" TYPE="part" MAJ:MIN="8:17"
NAME="/dev/zram0" LABEL="zram0" FSTYPE="swap" SIZE="1" MOUNTPOINTS="[SWAP]" RM="0" HOTPLUG="0" PARTTYPE="" TYPE="disk" MAJ:MIN="253:0""#;
        let d = drives_from(t, &|n| match n {
            "8:17" => "E:UDISKS_IGNORE=1".into(),
            "259:3" => "E:X=1\nE:UDISKS_NAME=Windows drive".into(),
            _ => String::new(),
        });
        let short: Vec<_> = d.iter().map(|d| (d.name.as_str(), d.at.as_deref().and_then(|p| p.to_str()), d.removable)).collect();
        assert_eq!(short, [("FloppaOS", Some("/"), false), ("Windows drive", None, false), ("My Stick", Some("/run/media/k/My Stick"), true)]);
    }

    #[test]
    fn one_change_is_heard_once() {
        let d = Dir::new("watch");
        let e = Dir::new("watch2");
        let (send, got) = std::sync::mpsc::channel();
        let mut w = Watch::new(move || {
            let _ = send.send(());
        });
        w.follow(Some(&d.0));
        d.put("new.txt", "x");
        let wait = |ms| got.recv_timeout(std::time::Duration::from_millis(ms)).is_ok();
        assert!(wait(3000));
        // looking again must not be a change by itself, or the window would never rest
        w.follow(Some(&d.0));
        w.follow(Some(&e.0));
        assert!(!wait(500));
        d.put("old place.txt", "x");
        assert!(!wait(400));
        e.put("a.txt", "x");
        assert!(wait(3000));
    }

    #[test]
    fn trash_and_back() {
        let d = Dir::new("trash");
        std::env::set_var("XDG_DATA_HOME", d.0.join("data"));
        let a = d.put("x/50% ä.txt", "one");
        trash(&[a.clone()]).unwrap();
        d.put("x/50% ä.txt", "two");
        trash(&[a.clone()]).unwrap();
        let l = trash_list().into_iter().filter(|t| t.from == a).collect::<Vec<_>>();
        assert_eq!(l.len(), 2, "same name twice");
        assert!(!a.exists());
        super::super::restore(&l[..1]).unwrap();
        assert!(super::super::restore(&l[1..]).is_err(), "never over a new file");
        assert!(a.exists() && l[1].file.exists());
        fs::remove_file(&a).unwrap();
        super::super::restore_from(&[a.clone()]).unwrap();
        assert!(a.exists() && trash_list().iter().all(|t| t.from != a));
        std::env::remove_var("XDG_DATA_HOME");
    }

    #[test]
    fn times() {
        let t = 1_766_000_000 / 60 * 60;
        let (y, mo, d, h, mi) = local(t);
        assert_eq!(from_local(y, mo, d, h, mi), t);
    }

    #[test]
    fn exec_lines() {
        let f = [PathBuf::from("/a b"), PathBuf::from("/c")];
        assert_eq!(exec_words(r#""/opt/My App/x" --new %U"#, &f), ["/opt/My App/x", "--new", "file:///a%20b", "file:///c"]);
        assert_eq!(exec_words("env X=1 app %f %i 100%%", &f), ["env", "X=1", "app", "/a b", "100%"]);
        assert_eq!(from_uri("file:///a%20b%C3%A4"), Some("/a bä".into()));
        assert_eq!(from_uri("file://host/x"), Some("/x".into()));
        assert_eq!((from_uri("smb://x"), from_uri("/p")), (None, Some("/p".into())));
    }

    /// With the real udisks2 and a test drive (tools/ntfs-test.sh): what is in FLOPPA_NTFS is /dev/loopX
    #[test]
    #[ignore]
    fn real_windows_drive() {
        let id = std::env::var("FLOPPA_NTFS").unwrap();
        let want = std::env::var("WANT").unwrap();
        let r = mount(&id).map(|p| (p.join("a.txt").is_file(), read_only(&p), asleep(&p)));
        assert_eq!(format!("{r:?}"), want);
    }
}
