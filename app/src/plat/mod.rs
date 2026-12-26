//! What Windows and Linux do differently. Both files offer the same functions.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(windows), path = "linux.rs")]
mod imp;
pub use imp::*;

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Drive {
    pub name: String,
    /// where its files are; None while it is not opened yet
    pub at: Option<PathBuf>,
    /// Linux: /dev/..., Windows: "D:"
    pub id: String,
    pub free: u64,
    pub total: u64,
    pub removable: bool,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum What {
    #[default]
    Disk,
    /// Linux: a folder on another computer
    Net,
    Phone,
}

/// Something in the trash.
#[derive(Clone, Debug, PartialEq)]
pub struct Trashed {
    pub file: PathBuf,
    pub info: PathBuf,
    pub from: PathBuf,
    pub when: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub name: String,
    pub id: String,
}

/// Puts these back. Something new at the old place is never replaced.
pub fn restore(items: &[Trashed]) -> Result<(), String> {
    for t in items {
        if let Some(dir) = t.from.parent() {
            std::fs::create_dir_all(dir).map_err(|e| crate::ops::plain(&e))?;
        }
        crate::ops::rename_new(&t.file, &t.from).map_err(|e| format!("{}: {}", crate::ops::name_of(&t.from), crate::ops::plain(&e)))?;
        let _ = std::fs::remove_file(&t.info);
    }
    Ok(())
}

/// Undo of "move to trash": for each old place, the newest thing that came from there.
pub fn restore_from(old: &[PathBuf]) -> Result<(), String> {
    let mut all = trash_list();
    all.sort_by_key(|t| -t.when);
    let items: Vec<Trashed> = old.iter().filter_map(|p| all.iter().find(|t| &t.from == p).cloned()).collect();
    if items.len() < old.len() {
        return Err("Not everything is in the trash any more".into());
    }
    restore(&items)
}

pub fn trash_delete(items: &[Trashed], job: &crate::ops::Job) -> crate::ops::Outcome {
    let files: Vec<PathBuf> = items.iter().map(|t| t.file.clone()).collect();
    let out = crate::ops::delete(job, &files);
    for t in items.iter().filter(|t| !crate::ops::there(&t.file)) {
        let _ = std::fs::remove_file(&t.info);
    }
    out
}
