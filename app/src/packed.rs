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
}
