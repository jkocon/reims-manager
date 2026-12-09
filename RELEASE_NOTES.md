## Reims Manager 0.3.0

- **Whole disks**: give one of this host's disks to the VM or take it back (`reims-ctl disks`),
  with a second click to confirm; disks this host uses are shown but cannot be given.
- **Installer**: choose a DMG or image for the next start (`reims-ctl insert`) from the VM page.
- **Advanced settings**: refresh rate, disk controller, audio output, stop timeout, MAC address and
  extra QEMU arguments, in a second column of the settings dialog.
- **Rebuild OpenCore** in the ⋯ menu (`reims-ctl update-opencore`).
- **Notifications**: a VM shut down, was paused because the disk is full (with a Resume button),
  or broke; a new VM is ready.
- Snapshots, USB devices, port forwarding and live displays on the VM page (since 0.2.0's tag).

**Install**

Download `reims-manager-0.3.0-x86_64.tar.gz`, unpack it and run `./install.sh` (prebuilt binary,
glibc 2.35 or newer; no Rust needed). Optional: `sudo ./boot/install.sh` for the macOS boot entry.
