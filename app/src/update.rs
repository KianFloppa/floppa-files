//! Newer versions from the website, for people without a package of the system. Looks once a day and installs, but only
//! after a yes to "Allow automatic updates?"; else only by hand.

use crate::ops::plain;
use std::path::{Path, PathBuf};

const SITE: &str = "https://floppafilemanager.pages.dev/";
pub const FILE: &str = if cfg!(windows) { "FloppaFiles.exe" } else { "floppa-files-linux-x86_64" };

/// Where this program is, looked up once at the start: after an update the running one has another name
pub fn exe() -> std::io::Result<PathBuf> {
    static EXE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    if let Some(p) = EXE.get() {
        return Ok(p.clone());
    }
    let p = std::env::current_exe()?;
    Ok(EXE.get_or_init(|| p).clone())
}

/// Where this program is, if it may replace itself: not when the system's package manager put it there.
pub fn own_file() -> Option<PathBuf> {
    let p = exe().ok()?;
    let system = !cfg!(windows) && ["/usr", "/opt", "/nix", "/app", "/snap"].iter().any(|s| p.starts_with(s));
    (!system && !cfg!(debug_assertions)).then_some(p)
}

fn get(name: &str) -> std::process::Command {
    // part of Windows since 2018, and of every Linux
    let mut c = std::process::Command::new(if cfg!(windows) { "C:\\Windows\\System32\\curl.exe" } else { "curl" });
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c.args(["-fsSL", "--proto", "=https", "--retry", "2", "--max-time", "300"]).arg(format!("{SITE}{name}")).stdin(std::process::Stdio::null());
    c
}

/// The text after `"key": "` in our own small file
fn field(text: &str, key: &str) -> Option<String> {
    let r = text.split_once(&format!("\"{key}\""))?.1.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(r[..r.find('"')?].to_string())
}

pub fn newer(there: &str, here: &str) -> bool {
    let n = |v: &str| v.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(there) > n(here)
}

/// The newest version on the website and its checksum. None: no answer.
pub fn newest() -> Option<(String, String)> {
    let o = get("version.json").arg("--connect-timeout").arg("10").output().ok().filter(|o| o.status.success())?;
    read(&String::from_utf8_lossy(&o.stdout))
}

/// (version, checksum) when there is a newer one
pub fn look() -> Option<(String, String)> {
    newest().filter(|(v, _)| newer(v, crate::VERSION))
}

fn read(t: &str) -> Option<(String, String)> {
    let v = field(t, "version").filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.'))?;
    let mine = t.split_once(if cfg!(windows) { "\"windows\"" } else { "\"linux\"" })?.1;
    let sum = field(mine, "sha256").filter(|s| s.len() == 64)?;
    Some((v, sum))
}

fn left_over(own: &Path) -> PathBuf {
    own.with_file_name(format!("{}.old", crate::ops::name_of(own)))
}

/// Downloads it next to this file, checks it and puts it in place. The running program stays the old one until it is started again.
pub fn put_in(own: &Path, sum: &str) -> Result<(), String> {
    let new = own.with_file_name(format!("{}.new", crate::ops::name_of(own)));
    let ok = get(FILE).arg("-o").arg(&new).status().is_ok_and(|s| s.success());
    let r = if ok { swap(own, &new, sum) } else { Err("The download didn't work. Is this folder writable, and the internet there?".into()) };
    if r.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    r
}

fn swap(own: &Path, new: &Path, sum: &str) -> Result<(), String> {
    use sha2::Digest;
    let bytes = std::fs::read(new).map_err(|e| plain(&e))?;
    let is: String = sha2::Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if !is.eq_ignore_ascii_case(sum) {
        return Err("The download arrived damaged. Try again.".into());
    }
    if let Ok(m) = std::fs::metadata(own) {
        let _ = std::fs::set_permissions(new, m.permissions());
    }
    // Windows doesn't let a running program be replaced, but it may be renamed
    let old = left_over(own);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(own, &old).map_err(|e| plain(&e))?;
    std::fs::rename(new, own).map_err(|e| {
        let _ = std::fs::rename(&old, own);
        plain(&e)
    })
}

pub fn clean() {
    if let Some(p) = own_file() {
        let _ = std::fs::remove_file(left_over(&p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_newer_and_only_undamaged() {
        assert!(newer("0.10.0", "0.9.9") && !newer("0.1.1", "0.1.1") && !newer("0.1", "0.1.1"));
        let s = "a".repeat(64);
        let t = |v: &str| format!("{{\n \"version\": \"{v}\", \"notes\": \"x \\\"sha256\\\"\",\n \"windows\": {{\"file\": \"w\", \"sha256\": \"{s}\"}}, \"linux\": {{\"file\": \"l\", \"sha256\": \"{s}\"}}}}");
        assert_eq!(read(&t("99.0.0")), Some(("99.0.0".into(), s.clone())));
        assert_eq!((read(&t("1.<b>")), read("<html>")), (None, None));
        let d = crate::ops::tests::Dir::new("update");
        let (own, new) = (d.put("app", "old"), d.put("app.new", "new"));
        assert!(swap(&own, &new, &s).is_err());
        assert_eq!(d.read("app"), "old");
        swap(&own, &new, "11507a0e2f5e69d5dfa40a62a1bd7b6ee57e6bcd85c67c9b8431b36fff21c437").unwrap();
        assert_eq!((d.read("app"), d.read("app.old")), ("new".into(), "old".into()));
    }
}
