# Reims Manager

A desktop app for GPU-accelerated **macOS virtual machines on Linux**: create, start, stop and
configure them from one window, instead of a terminal.

It is a front end for [reims-vgpu](https://github.com/steelbrain/reims-vgpu), the virtual GPU
that gives x86-64 macOS guests in QEMU/KVM Metal acceleration on your GPU's Vulkan driver. All the
work is done by reims-vgpu's own tool, `reims-ctl`; Reims Manager runs its commands and reads its
VMs' settings, so the window, `reims-ctl`'s TUI and its CLI always agree.

Inspired by [Reims-Go](https://github.com/Nwflower/Reims-Go), which does the same for Windows.
Not affiliated with reims-vgpu, Reims-Go or Apple.

🇵🇱 [Po polsku niżej](#po-polsku).

![Reims Manager: a running macOS VM](docs/screenshot.png)

<img src="docs/new-vm.png" width="49%" alt="New VM">

## What it does

- **First run**: no `reims-ctl` yet? One button opens a terminal that clones reims-vgpu and runs
  its installer (which asks before it installs packages).
- **VMs**: the list with live state (running, paused, stopped); start (with or without a window),
  shut down, power off, resume a VM paused on a full disk, open its folder, delete it.
- **Live screen**: the VM page's monitor (and its sidebar thumbnail) shows the guest's screen,
  captured every 3 s through QEMU's QMP `screendump` while the VM runs, as `reims-ctl view` does.
- **Settings**: CPUs, memory, displays (1–4), resolution, borderless, GPU, audio, network, SSH
  port. Only what you changed is passed to `reims-ctl set`; it applies at the next start.
- **New VM**: name, macOS (the newest Tahoe through Apple's recovery image, or one exact release
  offline), CPUs, memory, disk, resolution, installer language. The progress streams into the
  window; the steps to finish the install in macOS are shown beside it.
- **Installer**: a banner while the installer is attached, with *Eject installer*.
- **System**: `reims-ctl doctor`, downloaded installers (and deleting them), updating reims-vgpu.
- **Snapshots**: take, restore and delete them (`reims-ctl snapshot`), with the VM shut down.
- **USB devices**: give the VM a device of this host, or take it back, with a switch each
  (`reims-ctl usb`); a button installs reims-ctl's udev rule where it is missing.
- **Port forwarding** besides SSH, TCP or UDP, from this host or the LAN (`set --forward`).
- **Displays**: plug a running VM's displays 2–4 in or out (`reims-ctl displays`).
- **Connection**: SSH forwarding with a copyable command and a terminal button, the VM's folder.
- The QEMU log of each VM, and a bug-report zip (`reims-ctl report`).
- Light and dark theme (follows the desktop, toggle in the corner); English and Polish, picked
  from your locale.

## Requirements

- x86-64 Linux 7.2 or later, KVM (`/dev/kvm`), a Vulkan driver for your GPU
  (see [reims-vgpu's README](https://github.com/steelbrain/reims-vgpu#set-up-a-vm)).
- macOS 26.4 (Tahoe) or later in the guest, for reims-vgpu's drivers.
- Around 16 GB of RAM and 150 GB of free disk space are comfortable.

## Install

```sh
git clone https://github.com/jkocon/reims-manager.git
cd reims-manager
./install.sh            # builds with cargo, installs into ~/.local
```

Then open **Reims Manager** from the menu. `./install.sh --uninstall` removes it.

To build only: `cargo build --release` (Rust 1.85 or later).

## Boot straight into macOS (optional)

`sudo ./boot/install.sh` adds **macOS (Reims)** to Limine's boot menu (kept there after kernel
updates by a pacman hook) and a **macOS** entry to the computer's UEFI boot menu (on ASUS
laptops: hold Esc or F8 at power on). It boots this same Linux, but instead of the desktop a
full-screen screen (`reims-manager --boot` in [cage](https://github.com/cage-kiosk/cage)) asks
which graphics macOS gets, then starts the VM full screen:

![Boot screen: choose the graphics](docs/boot-choose.png)

<img src="docs/boot-switching.png" width="49%" alt="Switching to the XG Mobile"> <img src="docs/boot-after.png" width="49%" alt="After macOS shuts down">

- **XG Mobile**, **Built-in RTX** or **Radeon** on ASUS laptops with
  [Asus GPU Tray](https://github.com/jkocon/Asus_GPU_Tray): the dock and the built-in dGPU are
  switched live (~40 s) through its `asus-gpu-live@` unit; elsewhere, the dedicated or the
  integrated GPU. Only GPUs that are there now are shown (no XG Mobile card without the dock);
  with a single one, macOS starts at once. Number keys and Enter work too.
- The VM is given that GPU (`reims-ctl set --gpu`) and started.
- When macOS shuts down, the screen asks again, with **Linux desktop (KDE)** and **Turn off**
  beside it; the computer turns off by itself after 60 s.

The entry boots the kernel's EFI stub with the bootloader's own initramfs and command line plus
`systemd.unit=reims-boot.target`; the usual entry stays the default. `boot/` holds the session
(`reims-boot.service`, `reims-boot.target`, `reims-boot-session`) and a polkit rule that lets the
"Linux desktop" button start `graphical.target`. `sudo ./boot/install.sh --uninstall` removes it
all. The VM's name comes from `~/.config/reims-manager/boot.conf` (`vm=NAME`), else the first VM.

## Notes

- macOS's license allows it to run on Apple hardware only; whether you may run it elsewhere is
  between you and Apple.
- Reims Manager never edits a VM's files itself: every change goes through `reims-ctl`.

## License

Apache-2.0.

---

## Po polsku

**Reims Manager** to okienkowa aplikacja do maszyn wirtualnych **macOS na Linuksie**
z akceleracją GPU — nakładka na [reims-vgpu](https://github.com/steelbrain/reims-vgpu)
(`reims-ctl`), linuksowy odpowiednik [Reims-Go](https://github.com/Nwflower/Reims-Go).

- pierwsze uruchomienie: instalacja reims-vgpu jednym przyciskiem (w terminalu),
- podgląd ekranu maszyny na żywo na monitorze (QMP `screendump` co 3 s),
- migawki, urządzenia USB, przekierowanie portów i podłączanie monitorów na żywo,
- lista maszyn ze stanem, start / wyłączenie / wznowienie / usunięcie,
- ustawienia: CPU, RAM, ekrany, rozdzielczość, GPU, dźwięk, sieć, port SSH,
- kreator nowej maszyny z postępem pobierania i instrukcją instalacji macOS,
- `reims-ctl doctor`, pobrane instalatory, aktualizacja reims-vgpu.

Instalacja: `./install.sh` (buduje przez cargo, instaluje do `~/.local`).

### Start prosto do macOS

`sudo ./boot/install.sh` dodaje pozycję **macOS (Reims)** do menu Limine oraz **macOS** do menu
startowego UEFI (w laptopach ASUS: Esc albo F8 przy włączaniu). Startuje ten sam Linux, ale zamiast pulpitu pokazuje ekran wyboru
grafiki (XG Mobile / wbudowany RTX / Radeon; tylko podłączone karty, przy jednej od razu startuje;
przełączanie przez Asus GPU Tray na żywo), ustawia
kartę maszynie i uruchamia macOS na pełnym ekranie. Po wyłączeniu macOS: wybór ponownie, pulpit
Linuxa albo wyłączenie komputera (samo po 60 s). `--uninstall` usuwa wszystko.

![Ekran startowy](docs/boot-choose.png)
