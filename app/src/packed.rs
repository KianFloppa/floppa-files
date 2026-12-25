//! Looking into zip files without unpacking them. Everything else (7z, rar, tar) is unpacked by `ops::unpack`.

use crate::fsx::Entry;
use crate::ops::{free_name, plain, Job};
use std::collections::BTreeMap;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

pub fn can(name: &str) -> bool {
    crate::fsx::ext(name) == "zip"
}

fn open(file: &Path) -> Result<zip::ZipArchive<io::BufReader<std::fs::File>>, String> {
    let f = std::fs::File::open(file).map_err(|e| plain(&e))?;
    zip::ZipArchive::new(io::BufReader::new(f)).map_err(|_| "this zip file is damaged".into())
}

/// A name from inside as a safe path: never absolute, never "../", so nothing can land outside.
fn safe(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(name.replace('\\', "/"));
    let ok = p.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) && !(cfg!(windows) && name.contains(':'));
    ok.then(|| p.components().filter(|c| matches!(c, Component::Normal(_))).collect::<PathBuf>()).filter(|p| !p.as_os_str().is_empty())
}

/// The folder `inside` of the zip file.
pub fn list(file: &Path, inside: &Path) -> Result<Vec<Entry>, String> {
    let mut z = open(file)?;
    let mut out: BTreeMap<String, Entry> = BTreeMap::new();
    for i in 0..z.len() {
        let Ok(e) = z.by_index_raw(i) else { continue };
        let Some(p) = e.name().ok().and_then(|n| safe(&n)) else { continue };
        let Ok(rest) = p.strip_prefix(inside) else { continue };
        let mut parts = rest.components();
        let Some(first) = parts.next() else { continue };
        let name = first.as_os_str().to_string_lossy().into_owned();
        let dir = e.is_dir() || parts.next().is_some();
        // the zip's dates are local time without a zone
        let time = e.last_modified().map_or(0, |t| crate::plat::from_local(t.year() as i32, t.month() as u32, t.day() as u32, t.hour() as u32, t.minute() as u32));
        let old = out.get(&name).map_or(0, |o| o.time);
        out.insert(name.clone(), Entry::made_up(file.join(inside).join(&name), name, dir, if dir { 0 } else { e.size() }, time.max(if dir { old } else { 0 })));
    }
    Ok(out.into_values().collect())
}

/// Takes these (paths inside the zip) out into a folder. A name that is taken gets a number. Gives where they are now.
pub fn take(job: &Job, file: &Path, what: &[PathBuf], into: &Path) -> Result<Vec<PathBuf>, String> {
    let mut z = open(file)?;
    let list: Vec<(usize, PathBuf, bool, u64)> = (0..z.len())
        .filter_map(|i| {
            let e = z.by_index_raw(i).ok()?;
            Some((i, safe(&e.name().ok()?)?, e.is_dir(), e.size()))
        })
        .collect();
    job.total.store(list.iter().filter(|l| what.iter().any(|w| l.1.starts_with(w))).map(|l| l.3).sum(), Relaxed);
    let mut made = vec![];
    for w in what {
        let is_dir = list.iter().any(|l| (l.1 == *w && l.2) || (l.1 != *w && l.1.starts_with(w)));
        let to = free_name(into, &crate::ops::name_of(w), is_dir);
        made.push(to.clone());
        for (i, p, dir, _) in list.iter().filter(|l| l.1.starts_with(w)) {
            let rest = p.strip_prefix(w).unwrap();
            let at = if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
            let r = (|| -> Result<(), String> {
                if *dir {
                    return std::fs::create_dir_all(&at).map_err(|e| plain(&e));
                }
                std::fs::create_dir_all(at.parent().unwrap()).map_err(|e| plain(&e))?;
                let mut e = z.by_index(*i).map_err(|e| if matches!(&e, zip::result::ZipError::UnsupportedArchive(m) if m.to_lowercase().contains("password")) { "PASSWORD".into() } else { "a file inside is packed in a way this can't read. \"Unpack here\" may work".to_string() })?;
                *job.now.lock().unwrap() = crate::ops::name_of(&at);
                let mut f = std::fs::File::options().write(true).create_new(true).open(&at).map_err(|e| plain(&e))?;
                let mut buf = vec![0u8; 256 << 10];
                loop {
                    if job.stop.load(Relaxed) {
                        return Err(String::new());
                    }
                    let n = io::Read::read(&mut e, &mut buf).map_err(|_| "a file inside is damaged".to_string())?;
                    if n == 0 {
                        return Ok(());
                    }
                    io::Write::write_all(&mut f, &buf[..n]).map_err(|e| plain(&e))?;
                    job.done.fetch_add(n as u64, Relaxed);
                }
            })();
            if let Err(e) = r {
                // nothing half stays: these names were free before, so all of it is ours
                for m in &made {
                    let _ = if m.is_dir() { std::fs::remove_dir_all(m) } else { std::fs::remove_file(m) };
                }
                return Err(e);
            }
        }
    }
    Ok(made)
}

/// "/a/b.zip/in/side" -> ("/a/b.zip", "in/side"). None when no part of the path is a zip file.
pub fn split(p: &Path) -> Option<(PathBuf, PathBuf)> {
    let p: PathBuf = p.components().collect(); // "a.zip/" is no file, "a.zip" is
    let z = p.ancestors().find(|a| can(&crate::ops::name_of(a)) && a.is_file())?;
    Some((z.to_path_buf(), p.strip_prefix(z).ok()?.to_path_buf()))
}

fn inner(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// Changes a zip file by way of a second one, which takes its place only when it is complete.
fn renew(job: &Job, file: &Path, make: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let part = free_name(file.parent().unwrap_or(Path::new("/")), &format!(".floppa-files-{}.zip", std::process::id()), false);
    let r = make(&part).and_then(|()| {
        if job.stop.load(Relaxed) {
            return Err(String::new());
        }
        if let Ok(m) = std::fs::metadata(file) {
            let _ = std::fs::set_permissions(&part, m.permissions());
        }
        std::fs::rename(&part, file).map_err(|e| plain(&e))
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    r
}

fn pump(job: &Job, from: &mut impl io::Read, to: &mut impl io::Write) -> Result<(), String> {
    let mut buf = vec![0u8; 256 << 10];
    loop {
        if job.stop.load(Relaxed) {
            return Err(String::new());
        }
        let n = from.read(&mut buf).map_err(|e| plain(&e))?;
        if n == 0 {
            return Ok(());
        }
        to.write_all(&buf[..n]).map_err(|e| plain(&e))?;
        job.done.fetch_add(n as u64, Relaxed);
    }
}

/// Puts files and folders into the folder `inside` of a zip file. A name that is taken gets a number. Gives how many.
pub fn put(job: &Job, file: &Path, inside: &Path, what: &[PathBuf]) -> Result<usize, String> {
    let mut taken: std::collections::HashSet<String> = list(file, inside)?.into_iter().map(|e| e.name.to_lowercase()).collect();
    let old = std::fs::metadata(file).map_err(|e| plain(&e))?.len();
    job.total.store(old + crate::ops::measure(what, &job.stop).1, Relaxed);
    let own = std::fs::canonicalize(file).ok();
    let mut added = 0;
    renew(job, file, |part| {
        let mut out = std::fs::File::options().read(true).write(true).create_new(true).open(part).map_err(|e| plain(&e))?;
        pump(job, &mut std::fs::File::open(file).map_err(|e| plain(&e))?, &mut out)?;
        let bad = |_| "this zip file can't be changed".to_string();
        let mut z = zip::ZipWriter::new_append(out).map_err(bad)?;
        for w in what {
            if std::fs::canonicalize(w).ok() == own {
                return Err("a zip file can't go into itself".into());
            }
            let name = crate::ops::name_of(w);
            let (stem, end) = if w.is_dir() { (name.as_str(), "") } else { crate::ops::split_name(&name) };
            let free = (1..).map(|n| if n == 1 { name.clone() } else { format!("{stem} ({n}){end}") }).find(|n| !taken.contains(&n.to_lowercase())).unwrap();
            taken.insert(free.to_lowercase());
            // links inside are left out: they would lead nowhere in a zip
            let mut todo = vec![(w.clone(), inside.join(free))];
            while let Some((p, at)) = todo.pop() {
                let Ok(m) = std::fs::metadata(&p) else { continue };
                let (y, mo, d, h, mi) = crate::plat::local(crate::fsx::secs(m.modified().unwrap_or(std::time::UNIX_EPOCH)));
                let mut o = zip::write::SimpleFileOptions::default().large_file(m.len() >= u32::MAX as u64);
                if let Ok(t) = zip::DateTime::from_date_and_time(y as u16, mo as u8, d as u8, h as u8, mi as u8, 0) {
                    o = o.last_modified_time(t);
                }
                if m.is_dir() {
                    z.add_directory(inner(&at), o).map_err(bad)?;
                    for e in std::fs::read_dir(&p).map_err(|e| plain(&e))?.flatten() {
                        if !e.file_type().is_ok_and(|t| t.is_symlink()) {
                            todo.push((e.path(), at.join(e.file_name())));
                        }
                    }
                } else if m.is_file() {
                    *job.now.lock().unwrap() = crate::ops::name_of(&p);
                    let mut f = std::fs::File::open(&p).map_err(|e| format!("{}: {}", crate::ops::name_of(&p), plain(&e)))?;
                    z.start_file(inner(&at), o).map_err(bad)?;
                    pump(job, &mut f, &mut z)?;
                }
            }
            added += 1;
        }
        z.finish().map_err(bad)?.sync_all().map_err(|e| plain(&e))
    })?;
    Ok(added)
}

/// Takes these (paths inside) out of the zip file for good.
pub fn remove(job: &Job, file: &Path, what: &[PathBuf]) -> Result<(), String> {
    let mut old = open(file)?;
    job.total.store(old.len() as u64, Relaxed);
    renew(job, file, |part| {
        let bad = |_| "this zip file can't be changed".to_string();
        let mut z = zip::ZipWriter::new(std::fs::File::options().read(true).write(true).create_new(true).open(part).map_err(|e| plain(&e))?);
        for i in 0..old.len() {
            if job.stop.load(Relaxed) {
                return Err(String::new());
            }
            let e = old.by_index_raw(i).map_err(|_| "this zip file is damaged".to_string())?;
            if e.encrypted() {
                return Err("this zip file has a password. Unpack it to change it".into());
            }
            job.done.fetch_add(1, Relaxed);
            let gone = e.name().ok().and_then(|n| safe(&n)).is_some_and(|p| what.iter().any(|w| p.starts_with(w)));
            if !gone {
                z.raw_copy_file(e).map_err(bad)?;
            }
        }
        z.finish().map_err(bad)?.sync_all().map_err(|e| plain(&e))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::tests::Dir;
    use std::io::Write;

    #[test]
    fn look_inside_and_take_out() {
        let d = Dir::new("packed");
        let z = d.0.join("a.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (n, t) in [("top.txt", "1"), ("deep/er/ä.txt", "22"), ("deep/b.txt", "3"), ("../evil.txt", "x"), ("/etc/evil", "x")] {
            w.start_file(n, o).unwrap();
            w.write_all(t.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        let names = |i: &str| list(&z, Path::new(i)).unwrap().iter().map(|e| format!("{}{}", e.name, if e.dir { "/" } else { "" })).collect::<Vec<_>>();
        assert_eq!(names(""), ["deep/", "top.txt"], "what leads outside is not shown");
        assert_eq!(names("deep"), ["b.txt", "er/"]);
        d.put("out/deep/old.txt", "old");
        let job = Job::new("");
        let got = take(&job, &z, &["deep".into(), "top.txt".into()], &d.0.join("out")).unwrap();
        assert_eq!(got, [d.0.join("out/deep (2)"), d.0.join("out/top.txt")]);
        assert_eq!((d.read("out/deep (2)/er/ä.txt"), d.read("out/deep/old.txt"), job.done.load(Relaxed)), ("22".into(), "old".into(), 4));
        assert!(!d.0.join("evil.txt").exists());
        assert!(list(&d.put("bad.zip", "no"), Path::new("")).is_err());
    }

    #[test]
    fn put_in_and_remove() {
        let d = Dir::new("packed2");
        let z = d.0.join("a.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
        for (n, t) in [("a.txt", "old"), ("deep/b.txt", "3")] {
            w.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(t.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        assert_eq!(split(&z.join("deep/x")), Some((z.clone(), "deep/x".into())));
        assert_eq!((split(&z), split(&d.0)), (Some((z.clone(), "".into())), None));
        assert_eq!(split(&z.join("")), Some((z.clone(), "".into())));
        let (f, _) = (d.put("A.txt", "new"), d.put("dir/ü/c.txt", "ccc"));
        let job = Job::new("");
        assert_eq!(put(&job, &z, Path::new("deep"), &[d.0.join("dir")]), Ok(1));
        assert_eq!(put(&job, &z, Path::new(""), std::slice::from_ref(&f)), Ok(1));
        let names = |i: &str| list(&z, Path::new(i)).unwrap().iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!((names(""), names("deep")), (vec!["A (2).txt".into(), "a.txt".into(), "deep".to_string()], vec!["b.txt".into(), "dir".to_string()]));
        let got = take(&job, &z, &["deep".into(), "a.txt".into(), "A (2).txt".into()], &d.0.join("dir")).unwrap();
        assert_eq!((d.read("dir/deep/dir/ü/c.txt"), d.read("dir/a.txt"), d.read("dir/A (2).txt"), got.len()), ("ccc".into(), "old".into(), "new".into(), 3));
        assert!(put(&job, &z, Path::new(""), std::slice::from_ref(&z)).is_err());
        remove(&job, &z, &["deep/dir".into(), "a.txt".into()]).unwrap();
        assert_eq!((names(""), names("deep")), (vec!["A (2).txt".into(), "deep".to_string()], vec!["b.txt".to_string()]));
        // stopped: the zip stays as it was, and nothing is left over
        let (before, stop) = (std::fs::read(&z).unwrap(), Job::new(""));
        stop.stop.store(true, Relaxed);
        assert!(put(&stop, &z, Path::new(""), &[f]).is_err() && remove(&stop, &z, &["deep".into()]).is_err());
        assert_eq!(std::fs::read(&z).unwrap(), before);
        assert!(!std::fs::read_dir(&d.0).unwrap().flatten().any(|e| crate::ops::name_of(&e.path()).starts_with(".floppa")));
    }
}
