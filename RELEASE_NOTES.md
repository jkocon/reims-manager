## Reims Manager 0.2.0

A desktop app for [reims-vgpu](https://github.com/steelbrain/reims-vgpu) macOS VMs on Linux.

**New since 0.1.0**
- New look: sidebar with VMs and system pages, a monitor showing the VM, info and connection
  cards, host checks, installers, a new-VM wizard with a progress bar; light and dark theme with
  the app's own text fields, steppers, drop-downs, sliders and toggles (no more white text on the
  light theme).
- Snapshots, USB devices, port forwarding and live display plugging on the VM page.
- Live VM screen on the monitor and in the sidebar thumbnail (QMP `screendump` every 3 s).
- **Boot straight into macOS**: `sudo ./boot/install.sh` adds *macOS (Reims)* to Limine's menu and
  a *macOS* UEFI entry. They start a full-screen screen that asks for the graphics (XG Mobile,
  built-in RTX or Radeon on ASUS laptops with Asus GPU Tray, switched live; only GPUs that are
  there now, and none asked for when there is one), then runs the VM full
  screen; after macOS shuts down, choose again, go to the Linux desktop, or power off.

**Install**

Download `reims-manager-0.2.0-x86_64.tar.gz`, unpack it and run `./install.sh` (uses the prebuilt
binary, glibc 2.35 or newer; no Rust needed). Optional: `sudo ./boot/install.sh` for the boot
entry. From a checkout, `./install.sh` builds it with cargo.
