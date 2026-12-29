//! What is remembered between starts: a small text file, one "key=value" per line.

use crate::fsx::Sort;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Debug)]
pub struct Prefs {
    pub grid: bool,
    /// side of a picture in the grid
    pub zoom: f32,
    pub sort: Sort,
    pub desc: bool,
    pub hidden: bool,
    /// the panel that shows the selected file
    pub preview: bool,
    pub pins: Vec<PathBuf>,
    /// network drives, as addresses without a password
    pub net: Vec<String>,
    pub width: f32,
    pub height: f32,
    /// look for a newer version, and on which day (since 1970) that was last
    pub updates: bool,
    /// "Allow automatic updates?" was answered
    pub asked: bool,
    pub looked: i64,
    /// the version that ran last
    pub version: String,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { grid: true, zoom: 88.0, sort: Sort::Name, desc: false, hidden: false, preview: false, pins: vec![], net: vec![], width: 1180.0, height: 740.0, updates: true, asked: false, looked: 0, version: String::new() }
    }
}

const SORTS: [(Sort, &str); 4] = [(Sort::Name, "name"), (Sort::Date, "date"), (Sort::Kind, "kind"), (Sort::Size, "size")];

impl Prefs {
    pub fn write(&self) -> String {
        let sort = SORTS.iter().find(|s| s.0 == self.sort).unwrap().1;
        let mut t = format!("grid={}\nzoom={}\nsort={sort}\ndesc={}\nhidden={}\npreview={}\nwidth={}\nheight={}\nupdates={}\nasked={}\nlooked={}\nversion={}\n", self.grid, self.zoom, self.desc, self.hidden, self.preview, self.width, self.height, self.updates, self.asked, self.looked, self.version);
        for p in &self.pins {
            // a name with a line break can't be kept in a file of lines
            if let Some(s) = p.to_str().filter(|s| !s.contains('\n')) {
                t += &format!("pin={s}\n");
            }
        }
        for a in self.net.iter().filter(|a| !a.contains('\n')) {
            t += &format!("net={a}\n");
        }
        t
    }
    pub fn read(text: &str) -> Prefs {
        let mut p = Prefs::default();
        let num = |v: &str, lo: f32, hi: f32, or: f32| v.parse::<f32>().ok().filter(|v| (lo..=hi).contains(v)).unwrap_or(or);
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match k {
                "grid" => p.grid = v == "true",
                "zoom" => p.zoom = num(v, 48.0, 256.0, p.zoom),
                "sort" => p.sort = SORTS.iter().find(|s| s.1 == v).map_or(p.sort, |s| s.0),
                "desc" => p.desc = v == "true",
                "hidden" => p.hidden = v == "true",
                "preview" => p.preview = v == "true",
                "width" => p.width = num(v, 640.0, 8000.0, p.width),
                "height" => p.height = num(v, 400.0, 5000.0, p.height),
                "updates" => p.updates = v == "true",
                "asked" => p.asked = v == "true",
                "looked" => p.looked = v.parse().unwrap_or(0),
                "version" => p.version = v.into(),
                "net" => p.net.push(v.into()),
                "pin" => p.pins.push(v.into()),
                _ => {}
            }
        }
        p
    }
    fn file() -> PathBuf {
        crate::plat::config_dir().join("settings.txt")
    }
    pub fn load() -> Prefs {
        Prefs::read(&std::fs::read_to_string(Prefs::file()).unwrap_or_default())
    }
    pub fn save(&self) {
        let f = Prefs::file();
        let _ = std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(f, self.write()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn survive_a_restart_and_a_damaged_file() {
        let p = Prefs { grid: false, zoom: 120.0, sort: Sort::Size, desc: true, hidden: true, preview: true, pins: vec!["/a=b".into(), "/ä c".into()], net: vec!["smb://a@b/c%20d".into()], width: 900.0, height: 600.0, updates: false, asked: true, looked: 20000, version: "1.2.3".into() };
        assert_eq!(Prefs::read(&p.write()), p);
        assert_eq!(Prefs::read("zoom=NaN\nwidth=1\nsort=x\nblah"), Prefs::default());
    }
}
