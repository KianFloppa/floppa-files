#!/bin/bash
# Network drives with real servers on this computer (Samba, SSH). For a test machine, as root: apt install samba
# openssh-server gvfs-fuse gvfs-backends gnome-keyring libsecret-tools.   tools/net-test.sh [command]   (default: the tests)
set -eu; cd "$(dirname "$0")/.."; t=$(mktemp -d); mkdir -p "$t"/{share,pub,priv,run,home} /run/sshd; mkdir -m700 "$t/xdg"; echo hallo > "$t/share/hallo.txt"; chmod 755 "$t"
id floppa >/dev/null 2>&1 || useradd -m floppa; mkdir -p /home/floppa; chown floppa /home/floppa; echo 'floppa:geheim' | chpasswd
g="workgroup=WORKGROUP
map to guest=Bad User
smb ports=445
load printers=no
disable spoolss=yes
log file=$t/log"
for d in lock state cache pid; do g="$g
$d directory=$t/run"; done
printf '[global]\nprivate dir=%s\nncalrpc dir=%s\n%s\n[Filme]\npath=%s\nread only=no\nvalid users=floppa\nforce user=root\n[Offen]\npath=%s\nguest ok=yes\nread only=no\nforce user=root\n' "$t/priv" "$t/run/nc" "$g" "$t/share" "$t/pub" > "$t/smb.conf"
printf 'geheim\ngeheim\n' | smbpasswd -c "$t/smb.conf" -s -a floppa >/dev/null
ssh-keygen -q -t ed25519 -N '' -f "$t/k"
smbd -F -s "$t/smb.conf" >/dev/null 2>&1 & a=$!; $(command -v sshd) -D -p 2222 -h "$t/k" -o PasswordAuthentication=yes -o UsePAM=no -o PidFile=none 2>/dev/null & b=$!
trap 'kill $a $b 2>/dev/null || true' EXIT; sleep 1
export XDG_RUNTIME_DIR="$t/xdg" CMD="${*:-cargo test real_server -- --ignored --nocapture}" T="$t"
dbus-run-session -- bash -c 'eval "$(printf x | HOME=$T/home gnome-keyring-daemon --unlock --components=secrets 2>/dev/null)"; d=/usr/libexec; [ -x $d/gvfsd ] || d=/usr/lib/gvfs; HOME=$T/home $d/gvfsd 2>/dev/null & sleep 1; $d/gvfsd-fuse "$XDG_RUNTIME_DIR/gvfs" -f 2>/dev/null & sleep 1; bash -c "$CMD"; r=$?; kill %1 %2 2>/dev/null; exit $r'
