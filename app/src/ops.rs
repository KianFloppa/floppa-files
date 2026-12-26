//! Everything that changes files: copy, move, rename, delete, unpack, pack. No window code in here, so all of it is tested.
//!
//! Rules: a file is written under a temporary name and takes its real name when it is complete, so stopping never leaves
//! half a file. A move to another drive deletes the original only after its copy is complete. Nothing is replaced
//! without asking.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Answer {
    /// files: replace; folders: put the contents together
    Replace,
    KeepBoth,
    Skip,
    Stop,
}

/// What the window shows while something runs, and the way to stop it.
#[derive(Default)]
pub struct Job {
    pub title: Mutex<String>,
    pub now: Mutex<String>,
    pub done: AtomicU64,
    /// 0 while it is not known
    pub total: AtomicU64,
    pub stop: AtomicBool,
}

impl Job {
    pub fn new(title: impl Into<String>) -> Job {
        Job { title: Mutex::new(title.into()), ..Job::default() }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
    fn at(&self, p: &Path) {
        *self.now.lock().unwrap() = name_of(p);
    }
}

/// What can be taken back.
#[derive(Clone, PartialEq, Debug)]
pub enum Undo {
    /// (from, to) of everything that was moved or renamed
    Moved(Vec<(PathBuf, PathBuf)>),
    /// new files and folders
    Made(Vec<PathBuf>),
    /// put into the trash from these places
    Trashed(Vec<PathBuf>),
}

#[derive(Default, Debug)]
pub struct Outcome {
    pub errors: Vec<String>,
    /// where the things are now
    pub made: Vec<PathBuf>,
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// something was replaced or put together with what was there: that can't be taken back in full
    pub mixed: bool,
    pub stopped: bool,
    skipped: usize,
}

impl Outcome {
    fn fail(&mut self, p: &Path, e: impl std::fmt::Display) {
        self.errors.push(format!("{}: {e}", name_of(p)));
    }
}

pub fn name_of(p: &Path) -> String {
    p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

/// Is something there? A broken link counts, or it would be overwritten.
pub fn there(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// "photo.jpg" -> ("photo", ".jpg"), "a.tar.gz" -> ("a", ".tar.gz"), ".bashrc" -> (".bashrc", "")
pub fn split_name(name: &str) -> (&str, &str) {
    let low = name.to_ascii_lowercase();
    for e in [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"] {
        if low.ends_with(e) && name.len() > e.len() {
            return name.split_at(name.len() - e.len());
        }
    }
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name.split_at(i),
        _ => (name, ""),
    }
}

/// `name` in `dir`, or "name (2)", "name (3)" when that exists.
pub fn free_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let first = dir.join(name);
    if !there(&first) {
        return first;
    }
    let (stem, ext) = if is_dir { (name, "") } else { split_name(name) };
    // "photo (2).jpg" becomes "photo (3).jpg", not "photo (2) (2).jpg"
    let base = match stem.rfind(" (") {
        Some(i) if stem.ends_with(')') && stem[i + 2..stem.len() - 1].parse::<u32>().is_ok() => &stem[..i],
        _ => stem,
    };
    (2..).map(|n| dir.join(format!("{base} ({n}){ext}"))).find(|p| !there(p)).unwrap()
}

/// Says why a name can't be used, or None. The Windows rules count everywhere, so files can be shared.
pub fn bad_name(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() || name == "." || name == ".." {
        return Some("Type a name");
    }
    if name.contains('/') || name.contains('\0') {
        return Some("A name can't contain /");
    }
    if name.len() > 255 {
        return Some("That name is too long");
    }
    if cfg!(windows) {
        if name.chars().any(|c| "\\:*?\"<>|".contains(c) || c < ' ') {
            return Some("Windows doesn't allow \\ : * ? \" < > | in names");
        }
        if name.ends_with(' ') || name.ends_with('.') {
            return Some("Windows doesn't allow a space or a dot at the end");
        }
        let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let numbered = (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit();
        if numbered || ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) {
            return Some("Windows keeps that name for itself");
        }
    }
    None
}

/// Gives something a new name without ever replacing what is there.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
        let (a, b) = (c(from)?, c(to)?);
        // SAFETY: both are valid C strings for the time of the call
        if unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        // some file systems don't know "without replacing"
        if !matches!(e.raw_os_error(), Some(libc::EINVAL) | Some(libc::ENOSYS) | Some(libc::EOPNOTSUPP)) {
            return Err(e);
        }
    }
    // "a.txt" -> "A.txt" on a drive that doesn't tell them apart is the same file, not a second one
    if there(to) && !same_file(from, to) {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "something with that name is already there"));
    }
    fs::rename(from, to)
}

#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((fs::symlink_metadata(a), fs::symlink_metadata(b)), (Ok(x), Ok(y)) if (x.dev(), x.ino()) == (y.dev(), y.ino()))
}

#[cfg(not(unix))]
fn same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Several at once: "Clip" makes "Clip 1.mp4", "Clip 2.mp4"... in this order. Numbers that are taken are left out, the endings stay.
pub fn rename_many(list: &[PathBuf], name: &str) -> (Vec<(PathBuf, PathBuf)>, Option<String>) {
    let (mut done, mut n) = (vec![], 0);
    let digits = list.len().to_string().len();
    for p in list {
        let old = name_of(p);
        let ext = if p.is_dir() { "" } else { split_name(&old).1 };
        loop {
            n += 1;
            let to = p.with_file_name(format!("{name} {n:0digits$}{ext}"));
            if to == *p {
                break;
            }
            match rename_new(p, &to) {
                Ok(()) => {
                    done.push((p.clone(), to));
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return (done, Some(format!("{old}: {}", plain(&e)))),
            }
        }
    }
    (done, None)
}

/// Bytes and number of files below these, links not followed.
pub fn measure(paths: &[PathBuf], stop: &AtomicBool) -> (u64, u64) {
    let (mut bytes, mut count) = (0, 0);
    let mut todo: Vec<PathBuf> = paths.to_vec();
    while let Some(p) = todo.pop() {
        if stop.load(Relaxed) {
            break;
        }
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            todo.extend(fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
        } else {
            bytes += m.len();
            count += 1;
        }
    }
    (bytes, count)
}

fn crosses(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::CrossesDevices || e.raw_os_error() == Some(if cfg!(windows) { 17 } else { 18 })
}

struct Work<'a> {
    job: &'a Job,
    ask: &'a mut dyn FnMut(&Path, &Path) -> Answer,
    out: Outcome,
    moving: bool,
    parts: u64,
    buf: Vec<u8>,
}

/// Copies or moves `from` into the folder `to`. `ask` decides when a name is taken there.
pub fn transfer(job: &Job, from: &[PathBuf], to: &Path, moving: bool, ask: &mut dyn FnMut(&Path, &Path) -> Answer) -> Outcome {
    let mut w = Work { job, ask, out: Outcome::default(), moving, parts: 0, buf: vec![] };
    let real_to = fs::canonicalize(to).unwrap_or_else(|_| to.to_path_buf());
    if !real_to.is_dir() {
        w.out.fail(to, "this folder is not there any more");
        return w.out;
    }
    let mut list = Vec::new();
    for f in from {
        let is_dir = fs::symlink_metadata(f).is_ok_and(|m| m.is_dir());
        if !there(f) {
            w.out.fail(f, "it is not there any more");
        } else if is_dir && fs::canonicalize(f).is_ok_and(|r| real_to.starts_with(r)) {
            w.out.fail(f, "a folder can't go into itself");
        } else if moving && f.parent().and_then(|p| fs::canonicalize(p).ok()).is_some_and(|p| p == real_to) {
            // already there
        } else {
            list.push((f.clone(), is_dir));
        }
    }
    let same_drive = moving && list.iter().all(|(f, _)| on_same_drive(f, &real_to));
    if !same_drive {
        let paths: Vec<PathBuf> = list.iter().map(|l| l.0.clone()).collect();
        let (bytes, _) = measure(&paths, &job.stop);
        job.total.store(bytes, Relaxed);
        if let Some(free) = crate::plat::free_space(&real_to).map(|s| s.0) {
            if bytes > free && !paths.is_empty() {
                w.out.errors.push(format!("Not enough space: {} needed, {} free", crate::fsx::size(bytes), crate::fsx::size(free)));
                return w.out;
            }
        }
    }
    for (f, is_dir) in list {
        if job.stopped() {
            break;
        }
        // copying next to the original means a second one, no question needed
        let here = f.parent().and_then(|p| fs::canonicalize(p).ok()).is_some_and(|p| p == real_to);
        let target = if here { free_name(to, &name_of(&f), is_dir) } else { to.join(f.file_name().unwrap_or_default()) };
        w.one(&f, target, true);
    }
    w.out.stopped = job.stopped();
    w.out
}

/// Same drive: a move is only a new name.
fn on_same_drive(f: &Path, to: &Path) -> bool {
    #[cfg(unix)]
    {
        crate::plat::same_drive(f, to)
    }
    #[cfg(not(unix))]
    {
        let root = |p: &Path| fs::canonicalize(p).ok().and_then(|p| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase()));
        root(f).is_some() && root(f) == root(to)
    }
}

impl Work<'_> {
    /// One file or folder to exactly this place. True when all of it arrived.
    fn one(&mut self, from: &Path, mut to: PathBuf, top: bool) -> bool {
        if self.job.stopped() {
            return false;
        }
        self.job.at(from);
        let meta = match fs::symlink_metadata(from) {
            Ok(m) => m,
            Err(e) => {
                self.out.fail(from, plain(&e));
                return false;
            }
        };
        let mut replace = false;
        if let Ok(old) = fs::symlink_metadata(&to) {
            match (self.ask)(from, &to) {
                Answer::Skip => {
                    self.out.skipped += 1;
                    return false;
                }
                Answer::Stop => {
                    self.job.stop.store(true, Relaxed);
                    return false;
                }
                // a file never replaces a folder or the other way round
                Answer::Replace if old.is_dir() == meta.is_dir() && !same_file(from, &to) => {
                    replace = true;
                    self.out.mixed = true;
                }
                _ => {
                    let dir = to.parent().unwrap_or(Path::new("")).to_path_buf();
                    to = free_name(&dir, &name_of(from), meta.is_dir());
                }
            }
        }
        let merge = replace && meta.is_dir();
        if self.moving && !merge {
            let r = if replace { fs::rename(from, &to) } else { rename_new(from, &to) };
            match r {
                Ok(()) => {
                    self.finished(from, to, top);
                    return true;
                }
                Err(e) if crosses(&e) => {}
                Err(e) => {
                    self.out.fail(from, plain(&e));
                    return false;
                }
            }
        }
        let whole = if meta.is_dir() { self.folder(from, &to, &meta, merge) } else { self.file(from, &to, &meta, replace) };
        if whole && self.moving {
            // the copy is complete: now the original may go
            let gone = if meta.is_dir() { fs::remove_dir(from) } else { fs::remove_file(from) };
            if let Err(e) = gone {
                self.out.fail(from, format!("copied, but the original could not be deleted ({})", plain(&e)));
                return false;
            }
        }
        if whole {
            self.finished(from, to, top);
        }
        whole
    }

    fn finished(&mut self, from: &Path, to: PathBuf, top: bool) {
        if top {
            if self.moving {
                self.out.moved.push((from.to_path_buf(), to.clone()));
            }
            self.out.made.push(to);
        }
    }

    fn folder(&mut self, from: &Path, to: &Path, meta: &fs::Metadata, merge: bool) -> bool {
        if !merge {
            if let Err(e) = fs::create_dir(to) {
                self.out.fail(from, plain(&e));
                return false;
            }
        }
        let list: Vec<PathBuf> = match fs::read_dir(from).and_then(|d| d.map(|e| e.map(|e| e.path())).collect()) {
            Ok(l) => l,
            Err(e) => {
                self.out.fail(from, plain(&e));
                return false;
            }
        };
        let mut whole = true;
        for c in list {
            let t = to.join(c.file_name().unwrap_or_default());
            whole &= self.one(&c, t, false);
        }
        if !merge {
            // after the contents: writing into it would change its date, and a read-only folder takes nothing
            let _ = keep_date(to, meta);
            let _ = fs::set_permissions(to, meta.permissions());
        }
        whole && !self.job.stopped()
    }

    fn file(&mut self, from: &Path, to: &Path, meta: &fs::Metadata, replace: bool) -> bool {
        match self.copy_file(from, to, meta, replace) {
            Ok(done) => done,
            Err(e) => {
                self.out.fail(from, plain(&e));
                false
            }
        }
    }

    fn copy_file(&mut self, from: &Path, to: &Path, meta: &fs::Metadata, replace: bool) -> io::Result<bool> {
        if meta.file_type().is_symlink() {
            let goal = fs::read_link(from)?;
            if replace {
                fs::remove_file(to)?;
            }
            make_link(&goal, to, from)?;
            return Ok(true);
        }
        if !meta.is_file() {
            return Err(io::Error::other("this is not a normal file"));
        }
        #[cfg(target_os = "linux")]
        if crate::plat::net::phone(from) || crate::plat::net::phone(to) {
            if replace {
                fs::remove_file(to)?;
            }
            let done = crate::plat::net::copy(from, to, meta.len(), &|| self.job.stopped())?.is_some();
            self.job.done.fetch_add(meta.len(), Relaxed);
            return Ok(done);
        }
        let dir = to.parent().unwrap_or(Path::new(""));
        // a number of its own for every file: no need to ask the disk if the name is free
        self.parts += 1;
        let part = dir.join(format!(".floppa-files-{}-{}.part", std::process::id(), self.parts));
        let done = self.write_part(from, &part, meta);
        match done {
            Ok(true) => {
                let r = if replace { fs::rename(&part, to) } else { rename_new(&part, to) };
                if r.is_err() {
                    let _ = fs::remove_file(&part);
                }
                r.map(|_| true)
            }
            other => {
                let _ = fs::remove_file(&part);
                other
            }
        }
    }

    fn write_part(&mut self, from: &Path, part: &Path, meta: &fs::Metadata) -> io::Result<bool> {
        let mut src = fs::File::open(from)?;
        let mut dst = fs::File::options().write(true).create_new(true).open(part)?;
        let mut copied = 0u64;
        #[allow(unused_mut, unused_assignments)]
        let mut whole = false;
        #[cfg(target_os = "linux")]
        {
            // the kernel copies; on btrfs and XFS that takes no time and no space
            use std::os::fd::AsRawFd;
            loop {
                if self.job.stopped() {
                    return Ok(false);
                }
                // SAFETY: both files stay open during the call
                let n = unsafe { libc::copy_file_range(src.as_raw_fd(), std::ptr::null_mut(), dst.as_raw_fd(), std::ptr::null_mut(), 32 << 20, 0) };
                if n <= 0 {
                    // the end, or it can't: then the loop below reads on from here and finds the end itself
                    whole = n == 0 && copied > 0 && copied >= meta.len();
                    break;
                }
                copied += n as u64;
                self.job.done.fetch_add(n as u64, Relaxed);
            }
        }
        if !whole && self.buf.is_empty() {
            self.buf = vec![0u8; 1 << 20];
        }
        while !whole {
            if self.job.stopped() {
                return Ok(false);
            }
            let n = match src.read(&mut self.buf) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if n == 0 {
                break;
            }
            dst.write_all(&self.buf[..n])?;
            copied += n as u64;
            self.job.done.fetch_add(n as u64, Relaxed);
        }
        if copied < meta.len() {
            return Err(io::Error::other("the copy is shorter than the original"));
        }
        if self.moving {
            // the original gets deleted after this, so the copy has to be on the disk, not only in memory
            dst.sync_all()?;
        }
        if let Ok(t) = meta.modified() {
            let _ = dst.set_modified(t);
        }
        // through the open file: one step less for the disk
        let _ = dst.set_permissions(meta.permissions());
        Ok(true)
    }
}

fn keep_date(p: &Path, meta: &fs::Metadata) -> io::Result<()> {
    #[cfg(unix)]
    return fs::File::open(p)?.set_modified(meta.modified()?);
    #[cfg(not(unix))]
    {
        let _ = (p, meta);
        Ok(())
    }
}

#[cfg(unix)]
fn make_link(goal: &Path, at: &Path, _from: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(goal, at)
}

#[cfg(windows)]
fn make_link(goal: &Path, at: &Path, from: &Path) -> io::Result<()> {
    if fs::metadata(from).is_ok_and(|m| m.is_dir()) {
        std::os::windows::fs::symlink_dir(goal, at)
    } else {
        std::os::windows::fs::symlink_file(goal, at)
    }
}

/// Deletes for good. Links are removed, never what they point to.
pub fn delete(job: &Job, paths: &[PathBuf]) -> Outcome {
    let mut out = Outcome::default();
    job.total.store(paths.len() as u64, Relaxed);
    for p in paths {
        if job.stopped() {
            out.stopped = true;
            break;
        }
        job.at(p);
        let r = match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() => fs::remove_dir_all(p),
            Ok(_) => fs::remove_file(p).or_else(|e| fs::remove_dir(p).map_err(|_| e)), // Windows: a link to a folder
            Err(e) => Err(e),
        };
        if let Err(e) = r {
            out.fail(p, plain(&e));
        }
        job.done.fetch_add(1, Relaxed);
    }
    out
}

/// Takes the last step back. Gives a sentence for the window.
pub fn undo(u: &Undo) -> Result<String, String> {
    match u {
        Undo::Moved(list) => {
            for (from, to) in list.iter().rev() {
                if there(from) {
                    return Err(format!("There is a new \"{}\" at the old place", name_of(from)));
                }
                match rename_new(to, from) {
                    Err(e) if crosses(&e) => {
                        let job = Job::new("");
                        let back = from.parent().ok_or("The old folder is gone")?;
                        let r = transfer(&job, std::slice::from_ref(to), back, true, &mut |_, _| Answer::Stop);
                        if let Some(e) = r.errors.first() {
                            return Err(e.clone());
                        }
                    }
                    r => r.map_err(|e| format!("{}: {}", name_of(to), plain(&e)))?,
                }
            }
            Ok("Moved back".into())
        }
        Undo::Made(list) => crate::plat::trash(list).map(|_| "Undone, the new files are in the trash".into()),
        Undo::Trashed(list) => crate::plat::restore_from(list).map(|_| "Restored from the trash".into()),
    }
}

/// What does the step again after it was undone. Undoing that one leads back once more.
pub fn turned(u: &Undo) -> Undo {
    match u {
        Undo::Moved(l) => Undo::Moved(l.iter().rev().map(|(from, to)| (to.clone(), from.clone())).collect()),
        // new files go into the trash when undone, and come back from there
        Undo::Made(l) => Undo::Trashed(l.clone()),
        Undo::Trashed(l) => Undo::Made(l.clone()),
    }
}

/// The checksum (SHA-256) of a file. Empty when it was stopped.
pub fn checksum(p: &Path, stop: &AtomicBool) -> Result<String, String> {
    use sha2::Digest;
    let mut f = fs::File::open(p).map_err(|e| plain(&e))?;
    let (mut h, mut buf) = (sha2::Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        if stop.load(Relaxed) {
            return Ok(String::new());
        }
        match io::Read::read(&mut f, &mut buf).map_err(|e| plain(&e))? {
            0 => return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => h.update(&buf[..n]),
        }
    }
}

/// An error in words a person understands.
pub fn plain(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => "you don't have permission for that".into(),
        io::ErrorKind::NotFound => "it is not there any more".into(),
        io::ErrorKind::AlreadyExists => "something with that name is already there".into(),
        io::ErrorKind::StorageFull => "the drive is full".into(),
        io::ErrorKind::ReadOnlyFilesystem => "this drive can only be read".into(),
        io::ErrorKind::FileTooLarge => "too large for this drive (FAT32 takes files up to 4 GB)".into(),
        io::ErrorKind::InvalidFilename => "this drive doesn't allow that name".into(),
        io::ErrorKind::ResourceBusy | io::ErrorKind::ExecutableFileBusy => "a program is using it".into(),
        _ if cfg!(windows) && e.raw_os_error() == Some(32) => "a program is using it".into(),
        _ => e.to_string(),
    }
}

const PACKED: [&str; 14] = ["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "txz", "zst", "bz2", "tbz2", "cab", "iso", "jar"];

pub fn is_packed(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.rsplit_once('.').is_some_and(|(_, e)| PACKED.contains(&e))
}

/// Windows' own tar and Linux' bsdtar are the same program (libarchive): zip, 7z, rar, tar and more.
fn tar_tool() -> std::process::Command {
    let mut c = if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        std::process::Command::new(format!("{root}\\System32\\tar.exe"))
    } else {
        std::process::Command::new("bsdtar")
    };
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // no console window
    c.stdin(std::process::Stdio::null());
    c
}

fn run_tar(job: &Job, mut c: std::process::Command) -> Result<(), String> {
    // -v names one entry per line: that is the progress
    c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    let mut child = c.spawn().map_err(|_| if cfg!(windows) { "Windows' tar.exe is missing" } else { "bsdtar (package libarchive) is missing" }.to_string())?;
    let (send, lines) = std::sync::mpsc::channel::<String>();
    let err = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for l in io::BufReader::new(err).split(b'\n').map_while(Result::ok) {
            if send.send(String::from_utf8_lossy(&l).trim_end().to_string()).is_err() {
                break;
            }
        }
    });
    let (mut last, mut locked) = (String::new(), false);
    loop {
        if job.stopped() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(String::new());
        }
        match lines.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(l) => {
                if let Some(entry) = l.strip_prefix("x ").or_else(|| l.strip_prefix("a ")).or_else(|| l.strip_prefix("- ")) {
                    *job.now.lock().unwrap() = entry.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(entry).to_string();
                    job.done.fetch_add(1, Relaxed);
                } else if !l.is_empty() {
                    let low = l.to_ascii_lowercase();
                    // 7z says it in the middle and ends with a count of errors
                    locked |= low.contains("passphrase") || low.contains("encrypt") || low.contains("password");
                    last = l;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    let ok = child.wait().map_err(|e| e.to_string())?.success();
    if ok {
        return Ok(());
    }
    let low = last.to_ascii_lowercase();
    Err(if locked {
        "PASSWORD".into()
    } else if low.contains("no space") {
        "The drive is full".into()
    } else {
        format!("This file is damaged or of an unknown kind ({})", last.trim_start_matches("bsdtar: ").trim_start_matches("tar.exe: "))
    })
}

/// None when 7-Zip is not installed (Windows: the program people have for that opens such files itself).
fn seven_zip(job: &Job, file: &Path, into: &Path, password: Option<&str>) -> Option<Result<(), String>> {
    if cfg!(windows) || !Path::new("/usr/bin/7z").exists() {
        return None;
    }
    // what tar already put there
    for e in fs::read_dir(into).ok()?.flatten() {
        let p = e.path();
        let _ = if e.file_type().is_ok_and(|t| t.is_dir()) { fs::remove_dir_all(p) } else { fs::remove_file(p) };
    }
    let mut c = std::process::Command::new("/usr/bin/7z");
    // never asks (-y, and -p even without a password); all it says goes where run_tar reads. "../" is refused by 7z itself.
    c.args(["x", "-y", "-bb1", "-bd", "-bso2", "-bse2", "-spd"]).arg(format!("-p{}", password.unwrap_or("")));
    let mut out = std::ffi::OsString::from("-o");
    out.push(into);
    c.arg(out).arg("--").arg(file).stdin(std::process::Stdio::null());
    Some(run_tar(job, c))
}

/// Unpacks next to the packed file. One thing inside: that thing. Several: a folder with the file's name.
pub fn unpack(job: &Job, file: &Path, into: &Path, password: Option<&str>) -> Result<PathBuf, String> {
    let temp = free_name(into, &format!(".floppa-files-{}.unpack", std::process::id()), true);
    fs::create_dir(&temp).map_err(|e| plain(&e))?;
    let clean = |e: String| {
        let _ = fs::remove_dir_all(&temp);
        e
    };
    let mut c = tar_tool();
    if let Some(p) = password {
        c.arg("--passphrase").arg(p);
    }
    // paths that lead out of the folder ("../") and links that do are refused by bsdtar itself
    c.arg("-xvf").arg(file).arg("-C").arg(&temp);
    if let Err(e) = run_tar(job, c) {
        // 7z and rar files with a password, and a few rare kinds, are too much for tar: 7-Zip's program, where it is there
        match if e.is_empty() || e.contains("full") { None } else { seven_zip(job, file, &temp, password) } {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(clean(e)),
            None => return Err(clean(e)),
        }
    }
    let inside: Vec<PathBuf> = fs::read_dir(&temp).map_err(|e| clean(plain(&e)))?.flatten().map(|e| e.path()).collect();
    if inside.is_empty() {
        return Err(clean("There is nothing in this file".into()));
    }
    let (what, name) = if inside.len() == 1 {
        (inside[0].clone(), name_of(&inside[0]))
    } else {
        (temp.clone(), split_name(&name_of(file)).0.to_string())
    };
    let is_dir = what.is_dir();
    let to = free_name(into, &name, is_dir);
    rename_new(&what, &to).map_err(|e| clean(plain(&e)))?;
    let _ = fs::remove_dir(&temp);
    Ok(to)
}

/// Packs these (all in one folder) into a zip next to them.
pub fn pack(job: &Job, list: &[PathBuf]) -> Result<PathBuf, String> {
    let dir = list.first().and_then(|p| p.parent()).ok_or("Nothing is selected")?;
    let first = name_of(&list[0]);
    let base = if list.len() == 1 {
        if list[0].is_dir() { first } else { split_name(&first).0.to_string() }
    } else {
        name_of(dir)
    };
    let base = if base.is_empty() || base.contains(['/', '\\', ':']) { "Archive".to_string() } else { base };
    let to = free_name(dir, &format!("{base}.zip"), false);
    let part = free_name(dir, &format!(".floppa-files-{}.zip", std::process::id()), false);
    job.total.store(measure(list, &job.stop).1, Relaxed);
    let mut c = tar_tool();
    c.arg("--format").arg("zip").arg("-cvf").arg(&part).arg("-C").arg(dir).arg("--");
    for p in list {
        // "./" so that a file called "-x" or "@list" is not taken for an option
        c.arg(Path::new(".").join(p.file_name().unwrap_or_default()));
    }
    let r = run_tar(job, c).and_then(|_| rename_new(&part, &to).map_err(|e| plain(&e)));
    if r.is_err() {
        let _ = fs::remove_file(&part);
    }
    r.map(|_| to)
}

/// "/a/b/../c" -> "/a/c" without looking at the disk
pub fn tidy(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub struct Dir(pub PathBuf);
    impl Dir {
        pub fn new(n: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("ff-test-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        pub fn put(&self, p: &str, text: &str) -> PathBuf {
            let f = self.0.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(&f, text).unwrap();
            f
        }
        pub fn read(&self, p: &str) -> String {
            fs::read_to_string(self.0.join(p)).unwrap_or_else(|_| "-".into())
        }
        /// everything below, sorted
        pub fn list(&self) -> Vec<String> {
            let (mut todo, mut out) = (vec![self.0.clone()], vec![]);
            while let Some(d) = todo.pop() {
                for e in fs::read_dir(d).unwrap().flatten() {
                    out.push(e.path().strip_prefix(&self.0).unwrap().to_string_lossy().replace('\\', "/"));
                    if e.file_type().unwrap().is_dir() {
                        todo.push(e.path());
                    }
                }
            }
            out.sort();
            out
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn go(from: &[PathBuf], to: &Path, moving: bool, a: Answer) -> Outcome {
        transfer(&Job::new(""), from, to, moving, &mut |_, _| a)
    }
    fn never(_: &Path, _: &Path) -> Answer {
        panic!("asked without a reason")
    }

    #[test]
    fn undo_and_again() {
        let d = Dir::new("again");
        let (a, b, c) = (d.put("a", "1"), d.0.join("b"), d.0.join("c"));
        // a to b, then b to c, as one step
        let step = Undo::Moved(vec![(a.clone(), b.clone()), (b.clone(), c.clone())]);
        fs::rename(&a, &c).unwrap();
        undo(&step).unwrap();
        assert!(there(&a) && !there(&c));
        undo(&turned(&step)).unwrap();
        assert!(!there(&a) && there(&c));
        assert_eq!(turned(&turned(&step)), step);
        assert_eq!(checksum(&c, &AtomicBool::new(false)).unwrap(), "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b");
        #[cfg(windows)]
        {
            let l = crate::plat::link(&c, &d.0).unwrap();
            let raw = fs::read(&l).unwrap();
            assert_eq!((name_of(&l).as_str(), &raw[..4]), ("c - Shortcut.lnk", &[0x4c, 0, 0, 0][..]));
            crate::plat::set_rights(&c, true, None).unwrap();
            assert_eq!(crate::plat::rights(&c), Some((true, None)));
            crate::plat::set_rights(&c, false, None).unwrap();
            assert_eq!(crate::plat::rights(&c), Some((false, None)));
        }
        #[cfg(unix)]
        {
            let l = crate::plat::link(&c, &d.0).unwrap();
            assert_eq!((name_of(&l), fs::read_link(&l).unwrap()), ("Link to c".to_string(), c.clone()));
            crate::plat::set_rights(&c, true, Some(true)).unwrap();
            assert_eq!(crate::plat::rights(&c), Some((true, Some(true))));
            crate::plat::set_rights(&c, false, Some(false)).unwrap();
            assert_eq!(crate::plat::rights(&c), Some((false, Some(false))));
        }
    }

    #[test]
    fn names() {
        assert_eq!(split_name("a.tar.gz"), ("a", ".tar.gz"));
        assert_eq!(split_name(".bashrc"), (".bashrc", ""));
        assert_eq!(split_name("x.y.png"), ("x.y", ".png"));
        let d = Dir::new("names");
        d.put("p.jpg", "");
        assert_eq!(name_of(&free_name(&d.0, "p.jpg", false)), "p (2).jpg");
        d.put("p (2).jpg", "");
        assert_eq!(name_of(&free_name(&d.0, "p (2).jpg", false)), "p (3).jpg");
        assert!(bad_name("a/b").is_some() && bad_name("..").is_some() && bad_name(" ").is_some() && bad_name("ok.txt").is_none());
        assert_eq!(bad_name("con.txt").is_some(), cfg!(windows));
    }

    #[test]
    fn copy_a_folder_with_everything_in_it() {
        let d = Dir::new("copy");
        let f = d.put("a/x.txt", "one");
        d.put("a/deep/er/y.txt", "two");
        fs::create_dir(d.0.join("to")).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(90_000);
        fs::File::options().write(true).open(&f).unwrap().set_modified(old).unwrap();
        let job = Job::new("");
        let o = transfer(&job, &[d.0.join("a")], &d.0.join("to"), false, &mut never);
        assert!(o.errors.is_empty() && !o.mixed && o.moved.is_empty(), "{o:?}");
        assert_eq!((d.read("to/a/x.txt"), d.read("to/a/deep/er/y.txt"), d.read("a/x.txt")), ("one".into(), "two".into(), "one".into()));
        assert_eq!((job.done.load(Relaxed), job.total.load(Relaxed)), (6, 6));
        let got = fs::metadata(d.0.join("to/a/x.txt")).unwrap().modified().unwrap();
        assert!(got.duration_since(old).unwrap_or_default().as_secs() < 3, "the date stays");
        assert!(!d.list().iter().any(|n| n.contains(".floppa-files")), "{:?}", d.list());
    }

    #[test]
    fn copy_next_to_the_original_makes_a_second_one() {
        let d = Dir::new("dup");
        let f = d.put("x.txt", "1");
        let o = transfer(&Job::new(""), &[f.clone()], &d.0, false, &mut never);
        assert_eq!(o.made, vec![d.0.join("x (2).txt")]);
        let o = transfer(&Job::new(""), &[f], &d.0, true, &mut never);
        assert!(o.errors.is_empty() && o.made.is_empty(), "moving to where it is does nothing");
        assert_eq!(d.list(), ["x (2).txt", "x.txt"]);
    }

    #[test]
    fn each_answer_when_a_name_is_taken() {
        for (a, moving) in [(Answer::Replace, false), (Answer::Replace, true), (Answer::KeepBoth, true), (Answer::Skip, true), (Answer::Stop, true)] {
            let d = Dir::new(&format!("ans{a:?}{moving}"));
            let f = d.put("x.txt", "new");
            d.put("to/x.txt", "old");
            let o = go(&[f], &d.0.join("to"), moving, a);
            assert!(o.errors.is_empty(), "{o:?}");
            let kept = if a == Answer::Replace { "new" } else { "old" };
            assert_eq!(d.read("to/x.txt"), kept, "{a:?}");
            assert_eq!(d.read("to/x (2).txt") == "new", a == Answer::KeepBoth);
            let original_stays = !moving || matches!(a, Answer::Skip | Answer::Stop);
            assert_eq!(d.read("x.txt") == "new", original_stays, "{a:?}");
            assert_eq!((o.mixed, o.stopped), (a == Answer::Replace, a == Answer::Stop));
        }
    }

    #[test]
    fn folders_come_together_and_skipped_files_are_never_lost() {
        let d = Dir::new("merge");
        d.put("a/same.txt", "new");
        d.put("a/only-a.txt", "a");
        d.put("to/a/same.txt", "old");
        d.put("to/a/only-to.txt", "t");
        let o = transfer(&Job::new(""), &[d.0.join("a")], &d.0.join("to"), true, &mut |f, _| if f.ends_with("a") { Answer::Replace } else { Answer::Skip });
        assert!(o.mixed && o.moved.is_empty(), "{o:?}");
        assert_eq!(d.list(), ["a", "a/same.txt", "to", "to/a", "to/a/only-a.txt", "to/a/only-to.txt", "to/a/same.txt"]);
        assert_eq!((d.read("a/same.txt"), d.read("to/a/same.txt")), ("new".into(), "old".into()));
    }

    #[test]
    fn a_file_never_replaces_a_folder() {
        let d = Dir::new("kind");
        let f = d.put("x", "file");
        d.put("to/x/inside.txt", "keep me");
        go(&[f], &d.0.join("to"), true, Answer::Replace);
        assert_eq!((d.read("to/x/inside.txt"), d.read("to/x (2)")), ("keep me".into(), "file".into()));
    }

    #[test]
    fn not_into_itself() {
        let d = Dir::new("self");
        d.put("a/b/x.txt", "1");
        for moving in [false, true] {
            let o = go(&[d.0.join("a")], &d.0.join("a/b"), moving, Answer::Replace);
            assert_eq!(o.errors.len(), 1);
            let o = go(&[d.0.join("a")], &d.0.join("a"), moving, Answer::Replace);
            assert_eq!(o.errors.len(), 1);
        }
        assert_eq!(d.list(), ["a", "a/b", "a/b/x.txt"]);
    }

    #[test]
    fn stopped_leaves_no_half_file() {
        let d = Dir::new("stop");
        let f = d.put("x.txt", "1");
        fs::create_dir(d.0.join("to")).unwrap();
        let job = Job::new("");
        let mut w = Work { job: &job, ask: &mut never, out: Outcome::default(), moving: true, parts: 0, buf: vec![] };
        job.stop.store(true, Relaxed);
        let m = fs::metadata(&f).unwrap();
        assert!(!w.file(&f, &d.0.join("to/x.txt"), &m, false));
        assert_eq!(d.list(), ["to", "x.txt"]);
    }

    #[test]
    fn undo_puts_things_back_but_never_over_something_new() {
        let d = Dir::new("undo");
        let f = d.put("x.txt", "1");
        fs::create_dir(d.0.join("to")).unwrap();
        let o = go(&[f.clone()], &d.0.join("to"), true, Answer::Stop);
        let u = Undo::Moved(o.moved);
        let new = d.put("x.txt", "newer");
        assert!(undo(&u).is_err());
        assert_eq!(d.read("x.txt"), "newer");
        fs::remove_file(new).unwrap();
        undo(&u).unwrap();
        assert_eq!(d.list(), ["to", "x.txt"]);
        assert!(rename_new(&f, &d.put("y.txt", "y")).is_err(), "a new name never replaces");
        assert_eq!(d.read("y.txt"), "y");
    }

    #[test]
    fn many_new_names_and_back() {
        let d = Dir::new("many");
        let l = [d.put("x.mp4", "x"), d.put("y.tar.gz", "y"), d.put("z", "z")];
        d.put("Clip 2.tar.gz", "taken");
        let (done, e) = rename_many(&l, "Clip");
        assert!(e.is_none());
        assert_eq!(d.list(), ["Clip 1.mp4", "Clip 2.tar.gz", "Clip 3.tar.gz", "Clip 4"]);
        assert_eq!((d.read("Clip 2.tar.gz"), d.read("Clip 3.tar.gz")), ("taken".into(), "y".into()));
        undo(&Undo::Moved(done)).unwrap();
        assert_eq!(d.list(), ["Clip 2.tar.gz", "x.mp4", "y.tar.gz", "z"]);
    }

    #[cfg(unix)]
    #[test]
    fn links_stay_links_and_deleting_one_leaves_its_goal() {
        let d = Dir::new("links");
        d.put("real/x.txt", "1");
        fs::create_dir(d.0.join("to")).unwrap();
        std::os::unix::fs::symlink(d.0.join("real"), d.0.join("l")).unwrap();
        std::os::unix::fs::symlink("/nowhere", d.0.join("broken")).unwrap();
        let o = go(&[d.0.join("l"), d.0.join("broken")], &d.0.join("to"), false, Answer::Stop);
        assert!(o.errors.is_empty(), "{o:?}");
        assert_eq!(fs::read_link(d.0.join("to/l")).unwrap(), d.0.join("real"));
        assert_eq!(fs::read_link(d.0.join("to/broken")).unwrap(), Path::new("/nowhere"));
        assert!(delete(&Job::new(""), &[d.0.join("to/l"), d.0.join("broken")]).errors.is_empty());
        assert_eq!(d.read("real/x.txt"), "1");
    }

    /// /dev/shm is another drive than /tmp, so this is the real "copy, then delete"
    #[cfg(target_os = "linux")]
    #[test]
    fn move_to_another_drive() {
        let d = Dir::new("cross");
        let shm = PathBuf::from(format!("/dev/shm/ff-test-{}", std::process::id()));
        fs::create_dir_all(&shm).unwrap();
        if on_same_drive(&d.0, &shm) {
            return;
        }
        d.put("a/x.txt", "one");
        d.put("a/taken.txt", "new");
        fs::create_dir_all(shm.join("a")).unwrap();
        fs::write(shm.join("a/taken.txt"), "old").unwrap();
        let o = transfer(&Job::new(""), &[d.0.join("a")], &shm, true, &mut |f, _| if f.is_dir() { Answer::Replace } else { Answer::Skip });
        assert!(o.errors.is_empty(), "{o:?}");
        assert_eq!(d.list(), ["a", "a/taken.txt"], "what was skipped stays");
        assert_eq!(fs::read_to_string(shm.join("a/x.txt")).unwrap(), "one");
        // and the whole way back with undo
        let f = d.put("solo.txt", "s");
        let o = transfer(&Job::new(""), &[f], &shm, true, &mut never);
        undo(&Undo::Moved(o.moved)).unwrap();
        assert_eq!(d.read("solo.txt"), "s");
        assert!(!shm.join("solo.txt").exists());
        fs::remove_dir_all(shm).unwrap();
    }

    #[test]
    fn pack_and_unpack() {
        if tar_tool().arg("--version").output().is_err() {
            return;
        }
        let d = Dir::new("zip");
        d.put("Fotos/ä ö.txt", "umlaut");
        d.put("Fotos/sub/b.txt", "b");
        d.put("-x.txt", "dash");
        let z = pack(&Job::new(""), &[d.0.join("Fotos")]).unwrap();
        assert_eq!(name_of(&z), "Fotos.zip");
        fs::remove_dir_all(d.0.join("Fotos")).unwrap();
        let out = unpack(&Job::new(""), &z, &d.0, None).unwrap();
        assert_eq!(out, d.0.join("Fotos"), "one folder inside: that folder, not Fotos/Fotos");
        assert_eq!(d.read("Fotos/ä ö.txt"), "umlaut");
        let two = pack(&Job::new(""), &[d.0.join("Fotos"), d.0.join("-x.txt")]).unwrap();
        let out = unpack(&Job::new(""), &two, &d.0, None).unwrap();
        assert_eq!(fs::read_to_string(out.join("-x.txt")).unwrap(), "dash");
        if Path::new("/usr/bin/7z").exists() && cfg!(unix) {
            let (f, z) = (d.put("geheim.txt", "s"), d.0.join("a.7z"));
            let made = std::process::Command::new("/usr/bin/7z").args(["a", "-pabc", "-mhe=on"]).arg(&z).arg(&f).output().unwrap();
            assert!(made.status.success());
            fs::remove_file(&f).unwrap();
            assert_eq!(unpack(&Job::new(""), &z, &d.0, None).unwrap_err(), "PASSWORD");
            assert_eq!(unpack(&Job::new(""), &z, &d.0, Some("no")).unwrap_err(), "PASSWORD");
            unpack(&Job::new(""), &z, &d.0, Some("abc")).unwrap();
            assert_eq!(d.read("geheim.txt"), "s");
        }
        let bad = d.put("bad.zip", "this is no zip");
        assert!(unpack(&Job::new(""), &bad, &d.0, None).is_err());
        assert!(!d.list().iter().any(|n| n.starts_with(".floppa")), "{:?}", d.list());
        assert!(is_packed("A.ZIP") && is_packed("a.tar.gz") && !is_packed("zip"));
    }

    #[test]
    fn tidy_paths() {
        assert_eq!(tidy(Path::new("/a/b/../c/./d")), Path::new("/a/c/d"));
    }
}
