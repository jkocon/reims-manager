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
- lista maszyn ze stanem, start / wyłączenie / wznowienie / usunięcie,
- ustawienia: CPU, RAM, ekrany, rozdzielczość, GPU, dźwięk, sieć, port SSH,
- kreator nowej maszyny z postępem pobierania i instrukcją instalacji macOS,
- `reims-ctl doctor`, pobrane instalatory, aktualizacja reims-vgpu.

Instalacja: `./install.sh` (buduje przez cargo, instaluje do `~/.local`).
