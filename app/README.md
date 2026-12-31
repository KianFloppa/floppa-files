# Floppa Files

A free file manager for **Windows and Linux**, written in Rust: the same on both, in true black. One small file, no installer.

**Website and download:** https://floppafilemanager.pages.dev

(The rest of this repository is https://floppaconverter.pages.dev (Floppa Converter), file tools that run in the browser.)

## Features
- Tabs, two folders side by side, picture and list view, previews of pictures and videos, search below the folder as soon as you type
- Copy and move with speed, time left and Stop; asks before anything is replaced
- Trash, undo and redo, rename in place or many at once, new folder, properties, checksum, links and shortcuts
- Look into zip files like into folders; unpack zip, 7z, rar and tar (zip also with a password; on Linux with 7-Zip installed 7z and rar too), make zip files, put files into a zip and delete them out of it
- Drag files into other programs and back, on Windows, X11 and Wayland; copy and paste files between programs
- Drives with free space, opening and ejecting; pinned folders; Steam games
- Linux: "Show in folder" of browsers and Steam (`org.freedesktop.FileManager1`)
- Linux: network drives (Windows shares, SSH, FTP, WebDAV) and phones by cable, through gvfs
- Looks for a newer version once a day (not when the system's package manager installed it)

Network drives need the packages `gvfs`, `gvfs-smb` and gvfsd-fuse, phones `gvfs-mtp` (Android) or `gvfs-afc` (iPhone); `libsecret`'s secret-tool keeps passwords. `tools/net-test.sh` tests network drives with real servers.

## How it is built
| File | What it does |
|---|---|
| `src/ops.rs` | everything that changes files: copy, move, delete, undo, zip. No window code, all of it tested |
| `src/fsx.rs` | reading a folder, sorting, searching, sizes and dates in words |
| `src/packed.rs` | looking into zip files and taking things out |
| `src/update.rs` | newer versions from the website |
| `src/plat/linux.rs`, `src/plat/windows.rs` | what differs: trash, drives, opening, previews, changes in a folder |
| `src/plat/wl.rs` | dragging and the clipboard for files on Wayland |
| `src/app.rs`, `src/icons.rs`, `src/thumbs.rs` | the window, its drawn icons, the previews |
| `tools/build_site.py` | the website (into `site/`) |

Rules for `ops.rs`: a file is written as `.floppa-files-*.part` and gets its name when it is complete; a move to another
drive deletes the original only after its copy is on the disk; links are never followed when deleting.

## Build and release
`.github/workflows/app.yml` tests and builds both files on every push and puts them on the branch `app-build`.
Raise `version` in Cargo.toml, push, wait for it, then `./release.sh "what changed"` and push `main`: Cloudflare Pages
(project `floppafilemanager`, folder `app/site`) publishes the website with the downloads.

## License
MIT
