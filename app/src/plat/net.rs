//! Network drives (Windows shares, SSH, FTP, WebDAV) and phones, through gvfs: the part of Linux desktops that opens
//! them and shows them as normal folders under /run/user/.../gvfs. Asked with its own small program "gio", in English.
//! Passwords go through its input, never on a command line, and are kept only in the system's password store.

use super::super::{Drive, What};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Login {
    pub user: String,
    pub password: String,
    pub keep: bool,
}

/// What came of an address.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// the folder, and the address with the user's name in it
    Open(PathBuf, String),
    /// only a computer was named: the shared folders it offers
    Shares(Vec<String>),
    /// true: what was typed is wrong
    Login(bool),
    /// an SSH server nobody has confirmed yet, with its fingerprint
    Trust(String),
    Failed(String),
}

/// The addresses in the rail, and where the open ones are.
static SAVED: Mutex<Vec<String>> = Mutex::new(vec![]);
/// what the folders of the open ones are called on screen
static NAMES: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());
static OPEN: Mutex<BTreeMap<String, PathBuf>> = Mutex::new(BTreeMap::new());

pub fn keep(list: &[String]) {
    *SAVED.lock().unwrap() = list.to_vec();
}

fn gio(args: &[&str]) -> Command {
    let mut c = Command::new("gio");
    c.args(args).env("LC_ALL", "C.UTF-8").env_remove("LANGUAGE").stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped());
    c
}

fn said(args: &[&str]) -> Option<String> {
    let o = gio(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

pub fn there() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| Command::new("gio").arg("version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()))
}

fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn unescape(s: &str) -> String {
    super::decode(s).to_string_lossy().into_owned()
}

/// What people type, as an address: "\\nas\Filme", "nas/Filme", "smb://nas/Filme", "sftp://me@pc:22/x". None: not one.
pub fn address(t: &str) -> Option<String> {
    let t = t.trim().replace('\\', "/");
    let (kind, rest) = t.split_once("://").unwrap_or(("smb", t.trim_start_matches('/')));
    let kind = match kind.to_ascii_lowercase().as_str() {
        "ssh" => "sftp".to_string(),
        k @ ("smb" | "sftp" | "ftp" | "ftps" | "dav" | "davs") => k.to_string(),
        _ => return None,
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (user, host) = host.rsplit_once('@').map_or((None, host), |(u, h)| (Some(u.split(':').next().unwrap_or(u)), h));
    if host.is_empty() || host.starts_with('-') || !host.chars().all(|c| c.is_alphanumeric() || "-._:[]".contains(c)) {
        return None;
    }
    let path: Vec<String> = path.split('/').filter(|p| !p.is_empty()).map(|p| escape(&unescape(p))).collect();
    let user = user.filter(|u| !u.is_empty()).map_or(String::new(), |u| escape(&unescape(u)) + "@");
    Some(format!("{kind}://{user}{}/{}", host.to_ascii_lowercase(), path.join("/")))
}

/// (kind, user, host with port, path) of an address made by `address`
fn parts(a: &str) -> (&str, String, &str, &str) {
    let (kind, rest) = a.split_once("://").unwrap_or(("", a));
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (user, host) = host.rsplit_once('@').map_or((String::new(), host), |(u, h)| (unescape(u), h));
    (kind, user, host, path)
}

fn with_user(a: &str, user: &str) -> String {
    let (kind, _, host, path) = parts(a);
    if user.is_empty() { a.to_string() } else { format!("{kind}://{}@{host}/{path}", escape(user)) }
}

/// "Filme on nas"
pub fn name(a: &str) -> String {
    let (_, _, host, path) = parts(a);
    match path.rsplit('/').find(|p| !p.is_empty()) {
        Some(p) => format!("{} on {host}", unescape(p)),
        None => host.to_string(),
    }
}

/// Is somebody listening there at all? Without this a wrong name ends in a question for a password.
fn reachable(a: &str) -> Result<(), String> {
    use std::net::ToSocketAddrs;
    let (kind, _, host, _) = parts(a);
    let port = match kind { "smb" => 445, "sftp" => 22, "ftp" => 21, "ftps" => 990, "dav" => 80, _ => 443 };
    let at = if host.rsplit_once(':').is_some_and(|(h, p)| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && !h.ends_with(':')) { host.to_string() } else { format!("{host}:{port}") };
    // a name only the Windows network knows can't be looked up here; then gvfs has to find it
    let Ok(list) = at.to_socket_addrs() else { return Ok(()) };
    let list: Vec<_> = list.collect();
    if list.is_empty() || list.iter().any(|s| std::net::TcpStream::connect_timeout(s, Duration::from_secs(3)).is_ok()) {
        return Ok(());
    }
    Err(format!("{host} doesn't answer. Is it on and in the same network?"))
}

/// Opens an address. Without a login it tries as a guest and with what the password store has.
pub fn connect(a: &str, login: Option<&Login>, trust: bool) -> Answer {
    if !there() {
        return Answer::Failed("The package gvfs is missing".into());
    }
    let user = login.map_or("", |l| l.user.trim());
    let a = with_user(a, user);
    if !a.starts_with("mtp:") && !a.starts_with("gphoto2:") && !a.starts_with("afc:") {
        if let Err(e) = reachable(&a) {
            return Answer::Failed(e);
        }
    }
    // no name given and it asks for one: perhaps it also lets guests in
    let guest = login.is_none() && (a.starts_with("smb:") || a.starts_with("ftp")) && !a.contains('@');
    let r = match mount(&a, login, trust, false) {
        Err(Answer::Login(false)) if guest => mount(&a, None, trust, true).map_err(|_| Answer::Login(false)),
        r => r,
    };
    match r {
        Ok(()) => {}
        Err(e) => return e,
    }
    if let Some(l) = login.filter(|l| l.keep && !l.user.trim().is_empty()) {
        remember(&a, l);
    }
    let (kind, who, _, path) = parts(&a);
    if kind == "smb" && path.is_empty() {
        let list = said(&["list", "-a", "standard::display-name", &a]).unwrap_or_default();
        // names with "$" at the end are Windows' hidden ones
        let mut l: Vec<String> = list.lines().filter_map(|l| l.split_once("standard::display-name=").map(|x| x.1.trim().to_string())).filter(|n| !n.is_empty() && !n.ends_with('$')).collect();
        l.sort_by_key(|n| n.to_lowercase());
        return if l.is_empty() && login.is_none() { Answer::Login(false) } else if l.is_empty() { Answer::Failed("It offers no shared folders. Type the folder's name too, like nas/Films".into()) } else { Answer::Shares(l) };
    }
    match local(&a) {
        Some(p) => {
            if let Err(e) = patient(|| std::fs::read_dir(&p).map(|_| ())) {
                return Answer::Failed(crate::ops::plain(&e));
            }
            // SSH opens the whole computer; what one wants is one's own folder
            let own = p.join("home").join(&who);
            let p = if kind == "sftp" && path.is_empty() && !who.is_empty() && own.is_dir() { own } else { p };
            call(&p, || name(&a));
            OPEN.lock().unwrap().insert(a.clone(), p.clone());
            Answer::Open(p, a)
        }
        None => Answer::Failed("It is open, but its folder was not found (gvfsd-fuse)".into()),
    }
}

/// Right after connecting, the folder sometimes answers with "input/output error" for a moment.
fn patient<T>(ask: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..15 {
        match ask() {
            Err(e) if e.raw_os_error() == Some(5) => std::thread::sleep(Duration::from_millis(100)),
            r => return r,
        }
    }
    ask()
}

fn local(a: &str) -> Option<PathBuf> {
    said(&["info", "-a", "standard::name", a])?.lines().find_map(|l| l.trim().strip_prefix("local path: ")).map(PathBuf::from)
}

fn mount(a: &str, login: Option<&Login>, trust: bool, guest: bool) -> Result<(), Answer> {
    let mut c = if guest { gio(&["mount", "-a", a]) } else { gio(&["mount", a]) };
    let mut child = c.stdin(Stdio::piped()).spawn().map_err(|e| Answer::Failed(crate::ops::plain(&e)))?;
    let (mut input, mut out, mut err) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let (send, got) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut b = [0u8; 1024];
        while let Ok(n @ 1..) = out.read(&mut b) {
            if send.send(b[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let errors = std::thread::spawn(move || {
        let mut s = vec![];
        let _ = err.read_to_end(&mut s);
        String::from_utf8_lossy(&s).into_owned()
    });
    let (mut text, mut asked, start) = (String::new(), false, Instant::now());
    let stop = |child: &mut std::process::Child, a: Answer| {
        let _ = child.kill();
        let _ = child.wait();
        Err(a)
    };
    loop {
        match got.recv_timeout(Duration::from_millis(200)) {
            Ok(b) => text += &String::from_utf8_lossy(&b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) if start.elapsed() > Duration::from_secs(60) => return stop(&mut child, Answer::Failed("It takes too long to answer".into())),
            Err(_) => {}
        }
        let line = text.rsplit('\n').next().unwrap_or("");
        let answer = if line.starts_with("User [") && line.ends_with("]: ") || line.ends_with("Password: ") && !line.contains("Domain") || line.starts_with("Domain [") && line.ends_with("]: ") {
            let Some(l) = login else { return stop(&mut child, Answer::Login(false)) };
            if line.ends_with("Password: ") {
                // one try for each login: a second question means it was wrong
                if std::mem::replace(&mut asked, true) {
                    return stop(&mut child, Answer::Login(true));
                }
                l.password.clone()
            } else if asked {
                return stop(&mut child, Answer::Login(true));
            } else if line.starts_with("User [") {
                l.user.trim().to_string()
            } else {
                String::new() // the workgroup it suggests
            }
        } else if line.ends_with("Choice: ") {
            if !trust {
                let q: Vec<&str> = text.lines().filter(|l| !l.starts_with('[') && !l.starts_with("Choice") && !l.trim().is_empty()).collect();
                return stop(&mut child, Answer::Trust(q.join("\n")));
            }
            "1".into()
        } else if line.starts_with("Connect as anonymous") || line.starts_with("Anonymous") {
            "n".into()
        } else {
            continue;
        };
        text.push('\n');
        if input.write_all(format!("{answer}\n").as_bytes()).is_err() {
            break;
        }
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    let e = errors.join().unwrap_or_default();
    if ok || e.contains("already mounted") {
        return Ok(());
    }
    if asked {
        return Err(Answer::Login(true));
    }
    let e = e.lines().rev().find(|l| l.starts_with("gio: ")).map_or("", |l| l.trim_start_matches("gio: ").trim_start_matches(a).trim_start_matches(": "));
    Err(Answer::Failed(match e {
        _ if e.contains("denied") => return Err(if login.is_some() { Answer::Failed("This user may not open it".into()) } else { Answer::Login(false) }),
        _ if e.contains("nvalid argument") || e.contains("No such file") => "There is no shared folder with that name".into(),
        "" => "That didn't work".into(),
        _ => e.to_string(),
    }))
}

// ------------------------------------------------------------ the password store

/// The way gvfs itself looks for passwords there (libsecret's schema for network passwords)
fn attributes(a: &str) -> Vec<String> {
    let (kind, user, host, _) = parts(a);
    let (host, port) = host.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map_or((host, None), |(h, p)| (h, Some(p)));
    let mut v = vec!["xdg:schema", "org.gnome.keyring.NetworkPassword", "user", &user, "server", host, "protocol", kind];
    if kind == "smb" {
        v.extend(["domain", "WORKGROUP"]);
    }
    if kind == "sftp" {
        v.extend(["authtype", "password"]);
    }
    if let Some(p) = port {
        v.extend(["port", p]);
    }
    v.into_iter().map(String::from).collect()
}

fn remember(a: &str, l: &Login) {
    let c = Command::new("secret-tool").arg("store").arg("--label").arg(format!("Floppa Files: {}", name(a))).args(attributes(a)).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    if let Ok(mut c) = c {
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(l.password.as_bytes());
        }
        let _ = c.wait();
    }
}

pub fn forget(a: &str) {
    let _ = Command::new("secret-tool").arg("clear").args(attributes(a)).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

// ------------------------------------------------------------ for the rail

fn root() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(|| format!("/run/user/{}", super::uid()).into(), PathBuf::from).join("gvfs")
}

/// The folder of the network drive or phone a path is on: .../gvfs/smb-share:server=...
pub fn of(p: &Path) -> Option<PathBuf> {
    let r = root();
    let first = p.strip_prefix(&r).ok()?.components().next()?;
    Some(r.join(first))
}

fn call(p: &Path, name: impl Fn() -> String) {
    NAMES.lock().unwrap().entry(of(p).unwrap_or_else(|| p.into())).or_insert_with(name);
}

/// "Filme on nas" for the top folder of a network drive or phone, whose real name is a riddle
pub fn title(p: &Path) -> Option<String> {
    NAMES.lock().unwrap().get(p).cloned()
}

/// Phones and cameras: everything is slow there, and files can only be sent or fetched as a whole.
pub fn phone(p: &Path) -> bool {
    of(p).and_then(|m| m.file_name().map(|n| n.to_string_lossy().into_owned())).is_some_and(|n| ["mtp:", "gphoto2:", "afc:"].iter().any(|k| n.starts_with(k)))
}

/// Something that could be a phone is plugged in. gvfs is only asked then: it starts seven programs for the answer.
fn phone_plugged() -> bool {
    std::fs::read_dir("/run/udev/data").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("c189:")).any(|e| {
        std::fs::read_to_string(e.path()).is_ok_and(|t| ["ID_MTP_DEVICE=1", "ID_GPHOTO2=1", "ID_MEDIA_PLAYER=", "ID_VENDOR_ID=05ac"].iter().any(|k| t.contains(k)))
    })
}

/// (name, address) of the phones in the answer of "gio mount -li"
fn phones_from(t: &str) -> Vec<(String, String)> {
    let (mut out, mut name): (Vec<(String, String)>, _) = (vec![], String::new());
    for l in t.lines().map(str::trim) {
        if let Some((_, n)) = l.split_once("): ").filter(|_| l.starts_with("Volume(")) {
            name = n.to_string();
        } else if let Some(a) = l.strip_prefix("activation_root=").filter(|a| ["mtp://", "gphoto2://", "afc://"].iter().any(|k| a.starts_with(k))) {
            // an iPhone is there twice, as a camera and as a phone
            let old = out.iter().position(|(n, _)| *n == name);
            match old {
                Some(i) if out[i].1.starts_with("gphoto2:") => out[i].1 = a.into(),
                Some(_) => {}
                None => out.push((name.clone(), a.into())),
            }
        }
    }
    out
}

pub fn drives() -> Vec<Drive> {
    if !there() {
        return vec![];
    }
    let open_now: Vec<PathBuf> = std::fs::read_dir(root()).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let mut list: Vec<(String, String, What)> = vec![];
    if phone_plugged() {
        list.extend(phones_from(&said(&["mount", "-li"]).unwrap_or_default()).into_iter().map(|(n, a)| (n, a, What::Phone)));
    }
    list.extend(SAVED.lock().unwrap().iter().map(|a| (name(a), a.clone(), What::Net)));
    list.into_iter()
        .map(|(name, a, what)| {
            let known = OPEN.lock().unwrap().get(&a).cloned();
            let at = known.or_else(|| {
                // open since before this program was started
                let p = (!open_now.is_empty()).then(|| local(&a)).flatten()?;
                OPEN.lock().unwrap().insert(a.clone(), p.clone());
                Some(p)
            });
            let at = at.filter(|p| of(p).is_none_or(|m| open_now.contains(&m)));
            if at.is_none() {
                OPEN.lock().unwrap().remove(&a);
            }
            if let Some(p) = &at {
                NAMES.lock().unwrap().insert(of(p).unwrap_or_else(|| p.clone()), name.clone());
            }
            let (free, total) = at.as_deref().and_then(super::free_space).unwrap_or_default();
            Drive { name, at, id: a, free, total, removable: true, what }
        })
        .collect()
}

pub fn close(a: &str) -> Result<(), String> {
    let o = gio(&["mount", "-u", a]).output().map_err(|e| crate::ops::plain(&e))?;
    OPEN.lock().unwrap().remove(a);
    let e = String::from_utf8_lossy(&o.stderr);
    if o.status.success() || e.contains("not mounted") {
        Ok(())
    } else if e.contains("busy") {
        Err("A program is still using it".into())
    } else {
        Err("It could not be closed".into())
    }
}

/// Copies one file with gvfs itself. Phones take no file in pieces, so the normal way of copying doesn't work there.
/// None: stopped. Nothing half stays, and "done" is only said when the size is right.
pub fn copy(from: &Path, to: &Path, size: u64, stop: &dyn Fn() -> bool) -> std::io::Result<Option<()>> {
    let wrong = |t: String| std::io::Error::other(t);
    let mut c = Command::new("gio");
    c.arg("copy").arg("--").arg(from).arg(to).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = c.spawn()?;
    let r = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if stop() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(to);
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let mut e = String::new();
    let _ = child.stderr.take().unwrap().read_to_string(&mut e);
    if !r.success() {
        let _ = std::fs::remove_file(to);
        return Err(wrong(e.lines().rev().find(|l| l.starts_with("gio: ")).and_then(|l| l.rsplit(": ").next()).unwrap_or("the phone didn't take it").to_string()));
    }
    if patient(|| std::fs::metadata(to))?.len() != size {
        let _ = std::fs::remove_file(to);
        return Err(wrong("the copy is shorter than the original".into()));
    }
    Ok(Some(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let a = |t: &str| address(t).unwrap_or_default();
        assert_eq!(a(r"\\NAS\Filme"), "smb://nas/Filme");
        assert_eq!(a("nas"), "smb://nas/");
        assert_eq!(a(" smb://kian:x@nas/Filme und Serien/A%20b/ "), "smb://kian@nas/Filme%20und%20Serien/A%20b", "a password in it is dropped");
        assert_eq!(a("ssh://me@pc:2222"), "sftp://me@pc:2222/");
        assert_eq!(a("nas/Größe"), "smb://nas/Gr%C3%B6%C3%9Fe");
        for bad in ["", "http://x/y", "file:///etc", "-o/x", "na s/x", "a;b/x", "smb://"] {
            assert_eq!(address(bad), None, "{bad}");
        }
        assert_eq!((name("smb://kian@nas/Filme%20und%20Serien"), name("sftp://me@pc:2222/")), ("Filme und Serien on nas".into(), "pc:2222".into()));
        assert_eq!(with_user("smb://nas/x", "kian e"), "smb://kian%20e@nas/x");
        assert_eq!(attributes("sftp://me@pc:2222/")[2..], ["user", "me", "server", "pc", "protocol", "sftp", "authtype", "password", "port", "2222"]);
    }

    #[test]
    fn phones_in_the_answer() {
        let t = "Drive(0): Samsung SSD\n  Type: GProxyDrive (GProxyVolumeMonitorUDisks2)\nVolume(0): Pixel 9\n  Type: GProxyVolume (GProxyVolumeMonitorMTP)\n  ids:\n   unix-device: '/dev/bus/usb/001/007'\n  activation_root=mtp://Google_Pixel_9_1/\n  can_mount=1\n\
                 Volume(1): iPhone\n  activation_root=gphoto2://Apple_1/\nVolume(2): iPhone\n  activation_root=afc://0000/\nVolume(3): Data\n  Type: GProxyVolume (GProxyVolumeMonitorUDisks2)\n";
        assert_eq!(phones_from(t), [("Pixel 9".to_string(), "mtp://Google_Pixel_9_1/".to_string()), ("iPhone".into(), "afc://0000/".into())]);
        let r = root();
        assert_eq!(of(&r.join("smb-share:server=a,share=b/x/y")), Some(r.join("smb-share:server=a,share=b")));
        assert!(phone(&r.join("mtp:host=x/DCIM")) && !phone(&r.join("smb-share:server=a,share=b/x")) && !phone(Path::new("/home/mtp:x")));
    }

    /// With a real server (tools/net-test.sh)
    #[test]
    #[ignore]
    fn real_server() {
        let l = |p: &str| Login { user: "floppa".into(), password: p.into(), keep: true };
        assert_eq!(connect("smb://127.0.0.1/", None, false), Answer::Shares(vec!["Filme".into(), "Offen".into()]));
        assert!(matches!(connect("smb://127.0.0.1/Offen", None, false), Answer::Open(p, _) if p.is_dir()));
        assert_eq!(connect("smb://127.0.0.1/Filme", None, false), Answer::Login(false));
        assert_eq!(connect("smb://127.0.0.1/Filme", Some(&l("falsch")), false), Answer::Login(true));
        let Answer::Open(p, a) = connect("smb://127.0.0.1/Filme", Some(&l("geheim")), false) else { panic!() };
        assert_eq!((a.as_str(), p.join("hallo.txt").is_file()), ("smb://floppa@127.0.0.1/Filme", true));
        assert!(matches!(connect(&a, None, false), Answer::Open(..)), "open already");
        keep(&[a.clone(), "smb://nas/x".into()]);
        let d = drives();
        assert!(d[0].at.as_ref() == Some(&p) && d[0].total > 0 && d[1].at.is_none(), "{d:?}");
        close(&a).unwrap();
        assert!(drives()[0].at.is_none());
        assert!(matches!(connect(&a, None, false), Answer::Open(..)), "the password was kept");
        close(&a).unwrap();
        forget(&a);
        assert_eq!(connect(&a, None, false), Answer::Login(false), "and forgotten");
        assert!(matches!(connect("smb://127.0.0.9:446/x", None, false), Answer::Failed(_)));
        let Answer::Open(p, a) = connect("sftp://127.0.0.1:2222/", Some(&l("geheim")), true) else { panic!() };
        assert!(p.ends_with("home/floppa") && p.is_dir(), "{p:?}");
        close(&a).unwrap();
        assert!(matches!(connect(&a, None, false), Answer::Open(..)), "SSH password kept");
        close(&a).unwrap();
        forget(&a);
        // the way phones are written to, tried on a share
        let Answer::Open(p, _) = connect("smb://127.0.0.1/Filme", Some(&l("geheim")), false) else { panic!() };
        let f = std::env::temp_dir().join("floppa-copy ä.txt");
        std::fs::write(&f, "12345").unwrap();
        assert_eq!(copy(&f, &p.join("copy ä.txt"), 5, &|| false).unwrap(), Some(()));
        assert_eq!(std::fs::read_to_string(p.join("copy ä.txt")).unwrap(), "12345");
        assert!(copy(&f, &p.join("b"), 6, &|| false).is_err() && !p.join("b").exists());
        // and the normal way, moving too
        let mut o = crate::ops::transfer(&crate::ops::Job::new(""), &[f.clone()], &p, true, &mut |_, _| crate::ops::Answer::Stop);
        assert!(o.errors.is_empty() && !f.exists() && p.join("floppa-copy ä.txt").is_file(), "{o:?}");
        assert!(super::super::trash(&o.made).is_err() && o.made[0].exists());
        o = crate::ops::transfer(&crate::ops::Job::new(""), &o.made, &std::env::temp_dir(), true, &mut |_, _| crate::ops::Answer::Stop);
        assert!(o.errors.is_empty() && f.is_file() && !p.join("floppa-copy ä.txt").exists(), "{o:?}");
    }
}
