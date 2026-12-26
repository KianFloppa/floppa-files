#!/bin/bash
# Opens a Windows drive (a file on a loop device) with the real udisks2: normal, refused by the first driver, asleep, both.
# For a test machine, as root: apt install udisks2 ntfs-3g. A bus, udevd, polkitd and udisksd have to run.
set -eu; cd "$(dirname "$0")/.."; img=$(mktemp); d=$(mktemp -d); truncate -s 60M "$img"; L=$(losetup -f --show "$img"); C=/etc/udisks2/mount_options.conf
off() { udisksctl unmount -b "$L" >/dev/null 2>&1 || true; }
trap 'off; losetup -d "$L"; rm -f "$img" "$C"; rmdir "$d"' EXIT
mkfs.ntfs -q -F -L TestWin "$L" 2>/dev/null; ntfs-3g "$L" "$d"; echo hi > "$d/a.txt"; umount "$d"; udevadm trigger --settle "$L"
t() { echo "== $1"; FLOPPA_NTFS="$L" WANT="$2" cargo test -q real_windows -- --ignored 2>&1 | grep -E "test result|left|right|panicked" | cut -c1-200; off; }
rm -f "$C"
t "closed by Windows" 'Ok((true, false, false))'
# what ntfs3 does with a drive that was not closed: the default way fails
printf '[defaults]\nntfs_drivers=ntfs3\n' > "$C"
t "refused by the first driver" 'Ok((true, false, false))'
rm "$C"; ntfs-3g "$L" "$d"; printf 'hibr%4092s' x > "$d/hiberfil.sys"; umount "$d"
t "Windows asleep" 'Ok((true, true, true))'
printf '[defaults]\nntfs_drivers=ntfs3\n' > "$C"
t "asleep and refused" 'Ok((true, true, true))'
