#!/bin/bash
# Adds a "macOS (Reims)" entry to Limine's menu and a "macOS" entry to the UEFI boot menu: they
# boot this same Linux, straight into a full-screen session that asks which graphics macOS gets and starts the VM
# (`reims-manager --boot`, in cage). Nothing else changes: the usual entry still boots the desktop.
#
#   sudo ./boot/install.sh              install, or update after changes
#   sudo ./boot/install.sh --uninstall  remove the entry and the session
#
# The entry boots the kernel through its own EFI stub, with the initramfs and command line of
# the bootloader's entry for KERNEL (default linux-cachyos, read from /boot/limine.conf), plus
# systemd.unit=reims-boot.target. Kernel updates keep the file names, so the entry keeps working.
set -euo pipefail

LABEL="macOS"
KERNEL="${KERNEL:-linux-cachyos}"
here="$(cd "$(dirname "$0")" && pwd)"
user="${SUDO_USER:-}"

[ "$(id -u)" = 0 ] || { echo "Run as root: sudo $0 $*" >&2; exit 1; }

old_entries() {
    efibootmgr | sed -n "s/^Boot\([0-9A-Fa-f]\{4\}\)\*\{0,1\} $LABEL\t.*/\1/p"
}

remove_entries() {
    for n in $(old_entries); do
        efibootmgr -q -b "$n" -B
        echo "Removed UEFI entry Boot$n ($LABEL)"
    done
}

if [ "${1:-}" = "--uninstall" ]; then
    remove_entries
    [ -x /usr/local/bin/reims-boot-limine ] && /usr/local/bin/reims-boot-limine --remove
    rm -f /etc/pacman.d/hooks/95-reims-boot-limine.hook /usr/local/bin/reims-boot-limine
    rm -f /etc/systemd/system/reims-boot.service /etc/systemd/system/reims-boot.target \
        /usr/local/bin/reims-boot-session /etc/polkit-1/rules.d/50-reims-boot.rules
    systemctl daemon-reload
    echo "Uninstalled."
    exit 0
fi

[ -n "$user" ] && [ "$user" != root ] || { echo "Run it with sudo from your own account." >&2; exit 1; }
command -v efibootmgr >/dev/null || pacman -S --needed --noconfirm efibootmgr
command -v cage >/dev/null || pacman -S --needed --noconfirm cage

# --- the session
install -Dm755 "$here/reims-boot-session" /usr/local/bin/reims-boot-session
install -Dm644 "$here/reims-boot.target" /etc/systemd/system/reims-boot.target
sed "s/@USER@/$user/" "$here/reims-boot.service" > /etc/systemd/system/reims-boot.service
chmod 644 /etc/systemd/system/reims-boot.service
install -Dm644 "$here/50-reims-boot.rules" /etc/polkit-1/rules.d/50-reims-boot.rules
systemctl daemon-reload

# --- the entry in Limine's own menu, kept there after kernel updates by a pacman hook
if [ -f /boot/limine.conf ]; then
    install -Dm755 "$here/reims-boot-limine" /usr/local/bin/reims-boot-limine
    install -Dm644 "$here/95-reims-boot-limine.hook" /etc/pacman.d/hooks/95-reims-boot-limine.hook
    KERNEL="$KERNEL" /usr/local/bin/reims-boot-limine
fi

# --- the kernel, initramfs and command line of the bootloader's entry
conf=/boot/limine.conf
[ -r "$conf" ] || { echo "No $conf: give KERNEL_PATH, INITRD_PATH and CMDLINE yourself." >&2; }
read_entry() {
    # The first top-level "//$KERNEL" entry: its path, module_path and cmdline (no snapshots).
    awk -v k="//$KERNEL" '
        $1 == k { on = 1; next }
        on && /^ *\/\// { exit }
        on && $1 == "path:" { p = $2 }
        on && $1 == "module_path:" { m = $2 }
        on && $1 == "cmdline:" { sub(/^ *cmdline: */, ""); c = $0 }
        END { print p; print m; print c }' "$conf"
}
mapfile -t e < <(read_entry)
efi_path() { # boot():/a/b/vmlinuz#hash -> \a\b\vmlinuz
    local p="${1#boot():}"
    p="${p%%#*}"
    echo "${p//\//\\}"
}
KERNEL_PATH="${KERNEL_PATH:-$(efi_path "${e[0]:-}")}"
INITRD_PATH="${INITRD_PATH:-$(efi_path "${e[1]:-}")}"
CMDLINE="${CMDLINE:-${e[2]:-}}"
[ -n "$KERNEL_PATH" ] && [ -n "$INITRD_PATH" ] && [ -n "$CMDLINE" ] ||
    { echo "Could not read the $KERNEL entry from $conf." >&2; exit 1; }
for f in "$KERNEL_PATH" "$INITRD_PATH"; do
    [ -f "/boot${f//\\//}" ] || { echo "Missing /boot${f//\\//}" >&2; exit 1; }
done

# --- the EFI system partition holding them
src="$(findmnt -no SOURCE /boot)"
part="$(cat "/sys/class/block/$(basename "$src")/partition")"
disk="/dev/$(lsblk -no PKNAME "$src")"

remove_entries
order="$(efibootmgr | sed -n 's/^BootOrder: //p')"
efibootmgr -q -c -d "$disk" -p "$part" -L "$LABEL" -l "$KERNEL_PATH" \
    -u "initrd=$INITRD_PATH $CMDLINE systemd.unit=reims-boot.target"
new="$(old_entries | head -1)"
# Creating puts the entry first; the usual system stays the default.
efibootmgr -q -o "${order:+$order,}$new"
echo "Added UEFI entry Boot$new \"$LABEL\": $KERNEL_PATH"
echo "  initrd=$INITRD_PATH $CMDLINE systemd.unit=reims-boot.target"
efibootmgr | grep -E '^BootOrder'
echo "Pick \"macOS (Reims)\" in Limine's menu, or \"$LABEL\" in the firmware's boot menu"
echo "(on ASUS laptops: hold Esc or F8 at power on)."
