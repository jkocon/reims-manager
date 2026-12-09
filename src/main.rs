// Reims Manager: a desktop window for reims-vgpu's macOS VMs on Linux. reims-ctl does the work;
// this file wires its commands to the window (ui/app.slint), running each off the UI thread.

mod boot;
mod ctl;
mod extras;
mod host;
mod notify;
mod screen;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

slint::include_modules!();

/// How many lines of a running command's output the window keeps.
const LOG_LINES: usize = 400;

#[derive(Default)]
struct State {
    entries: Vec<ctl::ListEntry>,
    /// The VM on the VM page, by name, so it stays selected as the list changes.
    selected: Option<String>,
    loaded: ctl::Settings,
    loaded_gpu: i32,
    gpus: Vec<ctl::Gpu>,
    creating: Option<ctl::Running>,
    create_lines: Vec<String>,
    downloads: Vec<Download>,
    /// The selected VM's forwarded ports, as vm.toml has them.
    forwards: Vec<extras::Fwd>,
    /// Each VM's latest screen, by name, kept while the window is open.
    frames: std::collections::HashMap<String, slint::SharedPixelBuffer<slint::Rgb8Pixel>>,
}

/// A screen capture is under way: the next waits for it.
static CAPTURING: AtomicBool = AtomicBool::new(false);

/// Shows the selected VM's latest screen on the monitor, or its wallpaper where there is none.
fn show_frame(ui: &AppWindow) {
    let frame = STATE.with_borrow(|s| s.selected.as_ref().and_then(|n| s.frames.get(n).cloned()));
    match frame {
        Some(buf) => {
            ui.set_vm_screen(slint::Image::from_rgb8(buf));
            ui.set_vm_has_screen(true);
        }
        None => ui.set_vm_has_screen(false),
    }
}

/// Captures the selected VM's screen, where its page shows and it runs.
fn capture_screen(ui: &AppWindow) {
    if ui.get_page() != 0 {
        return;
    }
    let Some(e) = selected(ui) else { return };
    let Some(pid) = e.pid.filter(|_| e.state == "running") else { return };
    if CAPTURING.swap(true, Ordering::SeqCst) {
        return;
    }
    let name = e.name.clone();
    background(ui, move || screen::capture(pid), move |ui, r| {
        CAPTURING.store(false, Ordering::SeqCst);
        // A guest that has not drawn yet, or a display reims-ctl is busy with: try next time.
        let Ok(f) = r else { return };
        let buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::clone_from_slice(
            &f.rgb,
            f.width as u32,
            f.height as u32,
        );
        STATE.with_borrow_mut(|s| s.frames.insert(name.clone(), buf.clone()));
        show_frame(ui);
        // The sidebar's thumbnail too.
        let vms = ui.get_vms();
        for i in 0..vms.row_count() {
            if let Some(mut item) = vms.row_data(i)
                && item.name == name.as_str()
            {
                item.shot = slint::Image::from_rgb8(buf.clone());
                item.has_shot = true;
                vms.set_row_data(i, item);
            }
        }
    });
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

static LISTING: AtomicBool = AtomicBool::new(false);
/// Set once the first list arrived: the window then opens on the first VM, if there is one.
static LISTED: AtomicBool = AtomicBool::new(false);

/// Runs `work` on a thread of its own and hands its result to `then` on the UI thread.
fn background<T: Send + 'static>(
    ui: &AppWindow,
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(&AppWindow, T) + Send + 'static,
) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let r = work();
        let _ = weak.upgrade_in_event_loop(move |ui| then(&ui, r));
    });
}

fn status(ui: &AppWindow, s: impl Into<SharedString>) {
    ui.set_status(s.into());
}

fn first_line(e: &anyhow::Error) -> String {
    let t = format!("{e:#}");
    t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").to_string()
}

/// A reims-ctl command for the selected VM, with the window busy while it runs.
fn vm_command(ui: &AppWindow, args: Vec<String>, doing: String, done_text: String) {
    ui.set_busy(true);
    status(ui, doing);
    background(
        ui,
        move || ctl::run(&args),
        move |ui, r| {
            ui.set_busy(false);
            match r {
                Ok(out) => {
                    let last = out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
                    status(ui, if done_text.is_empty() { last.to_string() } else { done_text });
                }
                Err(e) => status(ui, format!("✘ {}", first_line(&e))),
            }
            refresh_list(ui);
        },
    );
}

fn refresh_list(ui: &AppWindow) {
    if ctl::binary().is_none() {
        if ui.get_ctl_installed() {
            ui.set_ctl_installed(false);
            ui.set_page(3);
        }
        return;
    }
    if !ui.get_ctl_installed() {
        // The installer finished in its terminal: say hello to the new reims-ctl.
        ui.set_ctl_installed(true);
        ui.set_page(2);
        load_static(ui);
        run_doctor(ui);
    }
    if LISTING.swap(true, Ordering::SeqCst) {
        return;
    }
    background(ui, ctl::list, |ui, r| {
        LISTING.store(false, Ordering::SeqCst);
        match r {
            Ok(list) => apply_list(ui, list),
            Err(e) => status(ui, format!("✘ {}", first_line(&e))),
        }
    });
}

fn apply_list(ui: &AppWindow, list: Vec<ctl::ListEntry>) {
    let (changed, selected, old) = STATE.with_borrow_mut(|s| {
        let changed = s.entries != list;
        let old = std::mem::replace(&mut s.entries, list);
        (changed, s.selected.clone(), old)
    });
    let first = !LISTED.swap(true, Ordering::SeqCst);
    if changed && !first {
        STATE.with_borrow(|s| notify::changes(&old, &s.entries));
        // The selected VM started or stopped: its displays and snapshots read again.
        load_extras(ui);
    }
    if !changed && !first {
        return;
    }
    let items: Vec<VmItem> = STATE.with_borrow(|s| {
        s.entries
            .iter()
            .map(|e| {
                let shot = s.frames.get(&e.name).cloned();
                VmItem {
                    name: e.name.clone().into(),
                    state: e.state.clone().into(),
                    why: e.why.clone().unwrap_or_default().into(),
                    headless: e.headless,
                    has_shot: shot.is_some(),
                    shot: shot.map(slint::Image::from_rgb8).unwrap_or_default(),
                }
            })
            .collect()
    });
    ui.set_vms(ModelRc::new(VecModel::from(items)));
    let idx = selected.and_then(|n| STATE.with_borrow(|s| s.entries.iter().position(|e| e.name == n)));
    match idx {
        Some(i) => {
            ui.set_selected(i as i32);
            // A VM just made by the window: show it.
            if ui.get_page() == 0 && ui.get_info().dir.is_empty() {
                select(ui, i as i32);
            }
        }
        None => {
            STATE.with_borrow_mut(|s| s.selected = None);
            ui.set_selected(-1);
            let any = STATE.with_borrow(|s| !s.entries.is_empty());
            let forced = std::env::var("REIMS_MANAGER_PAGE").ok();
            let page = ui.get_page();
            if first && any && (page == 0 || (page == 2 && forced.is_none())) {
                ui.set_page(0);
                select(ui, 0);
            }
        }
    }
}

fn select(ui: &AppWindow, i: i32) {
    let Some(entry) = STATE.with_borrow(|s| s.entries.get(i as usize).cloned()) else { return };
    STATE.with_borrow_mut(|s| s.selected = Some(entry.name.clone()));
    ui.set_selected(i);
    status(ui, "");
    match ctl::settings(&entry.dir) {
        Ok(set) => {
            let gpu = STATE.with_borrow(|s| {
                if set.gpu_name.is_empty() {
                    0
                } else {
                    s.gpus.iter().position(|g| g.name == set.gpu_name).map(|p| p as i32 + 1).unwrap_or(0)
                }
            });
            STATE.with_borrow_mut(|s| {
                s.loaded = set.clone();
                s.loaded_gpu = gpu;
            });
            show_settings(ui, &set, gpu);
        }
        Err(e) => status(ui, format!("✘ {}", first_line(&e))),
    }
    show_frame(ui);
    capture_screen(ui);
    load_log(ui);
    load_extras(ui);
}

/// Snapshots, USB devices, forwarded ports and plugged displays of the selected VM, read off the
/// UI thread (reims-ctl takes a moment for each).
fn load_extras(ui: &AppWindow) {
    let Some(e) = selected(ui) else { return };
    let live = e.state == "running" && !STATE.with_borrow(|s| s.loaded.arm64);
    background(
        ui,
        move || {
            let snaps = ctl::run(&["snapshot".into(), "list".into(), e.name.clone()])
                .map(|t| extras::parse_snapshots(&t))
                .unwrap_or_default();
            let usb = ctl::run(&["usb".into(), e.name.clone()]).map(|t| extras::parse_usb(&t)).unwrap_or_default();
            let fwd = extras::forwards(&e.dir);
            let disks = ctl::run(&["disks".into(), e.name.clone()]).map(|t| extras::parse_disks(&t)).unwrap_or_default();
            let disp = if live {
                ctl::run(&["displays".into(), e.name.clone()]).ok().map(|t| extras::parse_displays(&t))
            } else {
                None
            };
            (e.name, snaps, usb, fwd, disp, disks)
        },
        |ui, (name, snaps, usb, fwd, disp, disks)| {
            // The user went to another VM meanwhile.
            if selected(ui).map(|e| e.name) != Some(name) {
                return;
            }
            ui.set_snapshots(ModelRc::new(VecModel::from(
                snaps
                    .into_iter()
                    .map(|s| SnapshotItem { name: s.name.into(), taken: s.taken.into(), space: s.space.into() })
                    .collect::<Vec<_>>(),
            )));
            ui.set_usb_locked(usb.iter().any(|u| u.note.contains("can't open")));
            ui.set_usb_devices(ModelRc::new(VecModel::from(
                usb.into_iter()
                    .map(|u| UsbItem {
                        id: u.id.into(),
                        name: u.name.into(),
                        kind: u.kind.into(),
                        given: u.given,
                        note: u.note.into(),
                    })
                    .collect::<Vec<_>>(),
            )));
            ui.set_forwards(ModelRc::new(VecModel::from(
                fwd.iter()
                    .map(|f| ForwardItem {
                        label: format!(
                            "{}  {}:{}  →  {}{}",
                            if f.udp { "UDP" } else { "TCP" },
                            if f.lan { "0.0.0.0" } else { "127.0.0.1" },
                            f.host_port,
                            if f.guest_addr.is_empty() { String::new() } else { format!("{}:", f.guest_addr) },
                            f.guest_port
                        )
                        .into(),
                        lan: f.lan,
                    })
                    .collect::<Vec<_>>(),
            )));
            STATE.with_borrow_mut(|s| s.forwards = fwd);
            ui.set_host_disks(ModelRc::new(VecModel::from(
                disks
                    .into_iter()
                    .map(|d| DiskItem {
                        name: d.name.into(),
                        path: d.path.into(),
                        given: d.given,
                        held: d.held,
                        note: if d.note.contains("can't open") && boot::polish() {
                            "brak uprawnień do otwarcia".into()
                        } else {
                            d.note.into()
                        },
                    })
                    .collect::<Vec<_>>(),
            )));
            match disp {
                Some(d) => {
                    ui.set_displays_on(ModelRc::new(VecModel::from(d.to_vec())));
                    ui.set_displays_live(true);
                }
                None => ui.set_displays_live(false),
            }
        },
    );
}

/// Asks for an installer image with the desktop's own file dialog (kdialog, else zenity).
fn pick_installer() -> Option<String> {
    let home = ctl::home().display().to_string();
    let out = if ctl::which("kdialog") {
        std::process::Command::new("kdialog")
            .args(["--title", "Reims Manager", "--getopenfilename", &home, "*.dmg *.img *.iso *.raw|macOS installers"])
            .output()
            .ok()?
    } else if ctl::which("zenity") {
        std::process::Command::new("zenity")
            .args(["--file-selection", "--title=Reims Manager", "--file-filter=macOS installers | *.dmg *.img *.iso *.raw"])
            .output()
            .ok()?
    } else {
        return None;
    };
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !p.is_empty()).then_some(p)
}

/// A reims-ctl command for the extras: busy while it runs, its last line as the status, then the
/// extras read again.
fn extras_command(ui: &AppWindow, args: Vec<String>) {
    ui.set_busy(true);
    background(
        ui,
        move || ctl::run(&args),
        |ui, r| {
            ui.set_busy(false);
            match r {
                Ok(t) => status(ui, t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("✔").to_string()),
                Err(e) => status(ui, format!("✘ {}", first_line(&e))),
            }
            load_extras(ui);
        },
    );
}

fn show_settings(ui: &AppWindow, s: &ctl::Settings, gpu: i32) {
    ui.set_set_cpus(s.cpus as i32);
    ui.set_set_memory(s.memory_gib as i32);
    ui.set_set_displays(s.displays as i32);
    ui.set_set_resolution(s.resolution.clone().into());
    ui.set_set_borderless(s.borderless);
    ui.set_set_audio(s.audio);
    ui.set_set_network(s.network);
    ui.set_set_ssh_port(s.ssh_port.clone().into());
    ui.set_set_gpu(gpu);
    ui.set_set_refresh(s.refresh_rate.clone().into());
    ui.set_set_controller(match s.disk_controller.as_str() {
        "ahci" => 0,
        "virtio" => 2,
        _ => 1,
    });
    ui.set_set_audio_backend(AUDIO_BACKENDS.iter().position(|b| *b == s.audio_backend).unwrap_or(0) as i32);
    ui.set_set_stop_timeout(s.stop_timeout.clone().into());
    ui.set_set_mac(s.mac.clone().into());
    ui.set_set_extra_args(s.extra_args.clone().into());
    ui.set_vm_arm64(s.arm64);
    ui.set_settings_dirty(false);
    let dir = selected(ui).map(|e| e.dir).unwrap_or_default();
    let (used, total) = host::disk_usage(std::path::Path::new(&s.disk)).unwrap_or((0, 0));
    let gpu = STATE.with_borrow(|st| {
        if gpu > 0 {
            st.gpus.get(gpu as usize - 1).map(|g| g.name.clone())
        } else {
            st.gpus.first().map(|g| g.name.clone())
        }
    });
    ui.set_info(VmInfo {
        cpus: s.cpus as i32,
        memory: format!("{} GB", s.memory_gib).into(),
        disk_used: host::size(used).into(),
        disk_total: host::size(total).into(),
        disk_frac: if total > 0 { used as f32 / total as f32 } else { 0.0 },
        gpu: short_gpu(&gpu.unwrap_or_else(|| "GPU".into())).into(),
        resolution: s.resolution.split(',').next().unwrap_or("").to_string().into(),
        displays: s.displays as i32,
        network: s.network,
        audio: s.audio,
        ssh_port: s.ssh_port.clone().into(),
        installer: !s.installer.is_empty(),
        dir: tilde(&dir).into(),
    });
}

/// "AMD Radeon 680M (RADV REMBRANDT)" → "AMD Radeon 680M": the driver's part says little here.
fn short_gpu(name: &str) -> String {
    name.split(" (").next().unwrap_or(name).trim().to_string()
}

fn tilde(p: &std::path::Path) -> String {
    let home = ctl::home();
    match p.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => p.display().to_string(),
    }
}

fn edited_settings(ui: &AppWindow) -> ctl::Settings {
    let mut s = STATE.with_borrow(|s| s.loaded.clone());
    s.cpus = ui.get_set_cpus() as i64;
    s.memory_gib = ui.get_set_memory() as i64;
    s.displays = ui.get_set_displays() as i64;
    s.resolution = ui.get_set_resolution().to_string();
    s.borderless = ui.get_set_borderless();
    s.audio = ui.get_set_audio();
    s.network = ui.get_set_network();
    s.ssh_port = ui.get_set_ssh_port().to_string();
    s.refresh_rate = ui.get_set_refresh().trim().to_string();
    if !s.arm64 {
        s.disk_controller = ["ahci", "nvme", "virtio"][ui.get_set_controller().clamp(0, 2) as usize].into();
    }
    s.audio_backend = AUDIO_BACKENDS[ui.get_set_audio_backend().clamp(0, 4) as usize].into();
    s.stop_timeout = ui.get_set_stop_timeout().trim().to_string();
    s.mac = ui.get_set_mac().trim().to_string();
    s.extra_args = ui.get_set_extra_args().trim().to_string();
    s
}

/// The audio outputs in the settings' list, as `--audio-backend` takes them.
const AUDIO_BACKENDS: [&str; 5] = ["auto", "pipewire", "pa", "alsa", "none"];

fn selected(ui: &AppWindow) -> Option<ctl::ListEntry> {
    let _ = ui;
    STATE.with_borrow(|s| {
        let n = s.selected.as_ref()?;
        s.entries.iter().find(|e| &e.name == n).cloned()
    })
}

fn load_log(ui: &AppWindow) {
    let Some(e) = selected(ui) else { return };
    background(
        ui,
        move || ctl::run(&["logs".into(), e.name, "-n".into(), "80".into()]),
        |ui, r| {
            ui.set_vm_log(
                match r {
                    Ok(t) if t.trim().is_empty() => "—".to_string(),
                    Ok(t) => t,
                    Err(e) => format!("{e:#}"),
                }
                .into(),
            );
        },
    );
}

fn run_doctor(ui: &AppWindow) {
    if ctl::binary().is_none() {
        return;
    }
    background(
        ui,
        || match ctl::run(&["doctor".into()]) {
            Ok(t) => t,
            Err(e) => format!("{e:#}"),
        },
        |ui, t| {
            let checks = parse_checks(&t);
            ui.set_host_ok(checks.iter().all(|c| c.level < 2));
            ui.set_checks(ModelRc::new(VecModel::from(checks)));
        },
    );
}

fn load_downloads(ui: &AppWindow) {
    if ctl::binary().is_none() {
        return;
    }
    background(
        ui,
        || match ctl::run(&["downloads".into()]) {
            Ok(t) => t,
            Err(e) => format!("{e:#}"),
        },
        |ui, t| {
            let (rows, total) = parse_downloads(&t);
            STATE.with_borrow_mut(|s| s.downloads = rows.clone());
            ui.set_downloads(ModelRc::new(VecModel::from(rows)));
            ui.set_downloads_total(total.into());
        },
    );
}

/// `reims-ctl downloads`' table (NAME, SIZE, WHAT, columns two spaces apart) and the line
/// below it that sums them up.
fn parse_downloads(table: &str) -> (Vec<Download>, String) {
    let cols = regex::Regex::new(r"\s{2,}").unwrap();
    let mut rows = Vec::new();
    let mut total = String::new();
    let mut in_table = false;
    for l in table.lines() {
        if l.starts_with("NAME ") {
            in_table = true;
            continue;
        }
        if in_table {
            let parts: Vec<&str> = cols.splitn(l.trim(), 3).collect();
            if parts.len() == 3 {
                rows.push(Download {
                    name: parts[0].into(),
                    size: parts[1].into(),
                    what: parts[2].into(),
                });
                continue;
            }
            in_table = false;
        }
        if !rows.is_empty() && !l.trim().is_empty() && total.is_empty() {
            total = l.split(". reims-ctl").next().unwrap_or(l).trim().to_string();
        }
    }
    (rows, total)
}

/// `reims-ctl doctor`'s lines, `ok   name: detail`, `warn ...` or `FAIL ...`; a line that
/// starts with spaces carries on the one above.
fn parse_checks(text: &str) -> Vec<Check> {
    let mut out: Vec<Check> = Vec::new();
    for l in text.lines() {
        if l.trim().is_empty() {
            continue;
        }
        let t = l.trim_start();
        let (word, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
        let level = match word.to_ascii_lowercase().as_str() {
            "ok" => 0,
            "warn" | "warning" | "note" | "info" => 1,
            "fail" | "error" | "missing" => 2,
            _ => -1,
        };
        if level < 0 || l.starts_with(' ') && !out.is_empty() && level < 0 {
            if let Some(last) = out.last_mut() {
                let d = format!("{} {}", last.detail, t);
                last.detail = d.into();
            }
            continue;
        }
        let rest = rest.trim();
        let (name, detail) = rest.split_once(": ").unwrap_or((rest, ""));
        out.push(Check { level, name: name.into(), detail: detail.into() });
    }
    out
}

fn host_info(ui: &AppWindow) {
    let dir = ctl::vms_dir();
    background(ui, move || host::read(&dir), |ui, h| {
        let used = h.mem_total.saturating_sub(h.mem_avail);
        ui.set_host(HostInfo {
            kvm: h.kvm,
            kernel: h.kernel.into(),
            cpu_model: h.cpu_model.into(),
            cores: h.cores as i32,
            threads: h.threads as i32,
            mem_used: host::size(used).into(),
            mem_total: host::size(h.mem_total).into(),
            mem_avail: host::size(h.mem_avail).into(),
            mem_frac: if h.mem_total > 0 { used as f32 / h.mem_total as f32 } else { 0.0 },
            disk_free: host::size(h.disk_free).into(),
            disk_total: host::size(h.disk_total).into(),
        });
    });
}

/// What doesn't change while the window is open: reims-ctl's version, the GPUs, the host's size.
fn load_static(ui: &AppWindow) {
    background(
        ui,
        || {
            let v = ctl::run(&["--version".into()]).unwrap_or_default();
            (v.lines().next().unwrap_or("").to_string(), ctl::gpus())
        },
        |ui, (v, gpus)| {
            ui.set_ctl_version(v.into());
            let mut names: Vec<SharedString> = vec![tr_auto()];
            names.extend(gpus.iter().map(|g| SharedString::from(g.name.as_str())));
            ui.set_gpu_names(ModelRc::new(VecModel::from(names)));
            STATE.with_borrow_mut(|s| s.gpus = gpus);
            let i = ui.get_selected();
            if ui.get_page() == 0 && i >= 0 {
                select(ui, i);
            }
        },
    );
}

fn tr_auto() -> SharedString {
    if std::env::var("LANG").unwrap_or_default().starts_with("pl") {
        "Automatycznie (najlepsza)".into()
    } else {
        "Automatic (best)".into()
    }
}

fn host_memory_gib() -> i32 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| {
            t.lines()
                .find(|l| l.starts_with("MemTotal:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        })
        .map(|kib| (kib / 1024 / 1024) as i32)
        .unwrap_or(16)
}

fn create(ui: &AppWindow) {
    let name = ui.get_new_name().trim().to_string();
    let mut args = vec!["create".to_string(), name.clone()];
    args.push(format!("--cpus={}", ui.get_new_cpus().round() as i64));
    args.push(format!("--memory={}G", ui.get_new_memory().round() as i64));
    args.push(format!("--disk-size={}G", ui.get_new_disk().round() as i64));
    let res = ui.get_new_resolution().trim().to_string();
    if !res.is_empty() {
        args.push(format!("--resolution={res}"));
    }
    if ui.get_new_source() == 1 {
        let rel = ui.get_new_release().trim().to_string();
        args.push(format!("--macos={}", if rel.is_empty() { "tahoe".into() } else { rel }));
        args.push("--offline".into());
    } else {
        args.push("--macos=tahoe".into());
    }
    if ui.get_new_lang() == 1 {
        args.push("--prev-lang=en-US:0".into());
    }
    if ui.get_new_start() {
        args.push("--start".into());
    }
    STATE.with_borrow_mut(|s| s.create_lines = vec![format!("$ reims-ctl {}", args.join(" "))]);
    ui.set_create_log(STATE.with_borrow(|s| s.create_lines.join("\n")).into());
    ui.set_creating(true);
    ui.set_created(false);
    ui.set_create_progress(-1.0);
    ui.set_create_step("".into());
    status(ui, "");
    let w1: Weak<AppWindow> = ui.as_weak();
    let w2 = ui.as_weak();
    let r = ctl::stream(
        args,
        move |line| {
            let _ = w1.upgrade_in_event_loop(move |ui| {
                let text = STATE.with_borrow_mut(|s| {
                    s.create_lines.push(line);
                    let over = s.create_lines.len().saturating_sub(LOG_LINES);
                    s.create_lines.drain(..over);
                    s.create_lines.join("\n")
                });
                ui.set_create_log(text.into());
                let last = STATE.with_borrow(|s| s.create_lines.last().cloned().unwrap_or_default());
                let pct = regex::Regex::new(r"(\d+)% of").unwrap();
                match pct.captures(&last) {
                    Some(c) => ui.set_create_progress(c[1].parse::<f32>().unwrap_or(0.0) / 100.0),
                    None => ui.set_create_progress(-1.0),
                }
                let step = last.split_once(": ").map(|(_, r)| r.to_string()).unwrap_or(last);
                ui.set_create_step(step.into());
            });
        },
        move |r| {
            let _ = w2.upgrade_in_event_loop(move |ui| {
                STATE.with_borrow_mut(|s| s.creating = None);
                ui.set_creating(false);
                match r {
                    Ok(()) => {
                        ui.set_created(true);
                        status(&ui, format!("✔ {name}"));
                        notify::created(&name);
                        STATE.with_borrow_mut(|s| s.selected = Some(name));
                        // Open the new VM's page once the list has it.
                        ui.set_info(VmInfo::default());
                        ui.set_create_progress(1.0);
                        ui.set_page(0);
                        refresh_list(&ui);
                    }
                    Err(e) => status(&ui, format!("✘ {}", first_line(&e))),
                }
            });
        },
    );
    match r {
        Ok(run) => STATE.with_borrow_mut(|s| s.creating = Some(run)),
        Err(e) => {
            ui.set_creating(false);
            status(ui, format!("✘ {}", first_line(&e)));
        }
    }
}

fn main() -> anyhow::Result<()> {
    if std::env::args().any(|a| a == "--boot") {
        return boot::run();
    }
    let ui = AppWindow::new()?;
    let cpus = std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(8);
    let mem = host_memory_gib();
    ui.set_host_cpus(cpus);
    ui.set_host_memory(mem.max(4));
    // A new VM's defaults, as reims-ctl's own: half the host's memory, 4 to 16 GiB.
    ui.set_new_cpus((cpus / 2).clamp(2, 8) as f32);
    ui.set_new_memory((mem / 2).clamp(4, 16) as f32);

    let installed = ctl::binary().is_some();
    ui.set_ctl_installed(installed);
    ui.set_page(if installed { 2 } else { 3 });
    // REIMS_MANAGER_PAGE=1 opens on another page (0 VMs, 1 new VM, 2 system), for screenshots.
    if let Some(p) = std::env::var("REIMS_MANAGER_PAGE").ok().and_then(|p| p.parse().ok())
        && installed
        && [0, 1, 2, 4].contains(&p)
    {
        ui.set_page(p);
    }
    // For screenshots: REIMS_MANAGER_ON_TOP=1 keeps the window above others, REIMS_MANAGER_DIALOG=settings
    // opens the VM's settings.
    if std::env::var("REIMS_MANAGER_ON_TOP").as_deref() == Ok("1") {
        ui.set_on_top(true);
    }
    if let Some(px) = std::env::var("REIMS_MANAGER_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
        ui.set_test_scroll(px);
    }
    if std::env::var("REIMS_MANAGER_DIALOG").as_deref() == Ok("settings") {
        ui.set_show_settings(true);
    }
    // REIMS_MANAGER_THEME=dark|light overrides the desktop's scheme at start.
    match std::env::var("REIMS_MANAGER_THEME").as_deref() {
        Ok("dark") => ui.invoke_set_dark(true),
        Ok("light") => ui.invoke_set_dark(false),
        _ => {}
    }
    host_info(&ui);
    if installed {
        load_static(&ui);
        run_doctor(&ui);
        load_downloads(&ui);
    }

    ui.on_select({
        let w = ui.as_weak();
        move |i| select(&w.unwrap(), i)
    });
    ui.on_settings_edited({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let (loaded, gpu) = STATE.with_borrow(|s| (s.loaded.clone(), s.loaded_gpu));
            ui.set_settings_dirty(edited_settings(&ui) != loaded || ui.get_set_gpu() != gpu);
        }
    });
    ui.on_revert_settings({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let (loaded, gpu) = STATE.with_borrow(|s| (s.loaded.clone(), s.loaded_gpu));
            show_settings(&ui, &loaded, gpu);
        }
    });
    ui.on_save_settings({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let (loaded, loaded_gpu, gpus) =
                STATE.with_borrow(|s| (s.loaded.clone(), s.loaded_gpu, s.gpus.clone()));
            let g = ui.get_set_gpu();
            let gpu = (g != loaded_gpu).then(|| {
                if g <= 0 { "auto".to_string() } else { gpus[(g - 1) as usize].number.to_string() }
            });
            let args = ctl::set_args(&e.name, &loaded, &edited_settings(&ui), gpu);
            if args.len() <= 2 {
                return;
            }
            ui.set_busy(true);
            background(
                &ui,
                move || ctl::run(&args),
                |ui, r| {
                    ui.set_busy(false);
                    match r {
                        Ok(_) => status(ui, "✔"),
                        Err(e) => status(ui, format!("✘ {}", first_line(&e))),
                    }
                    select(ui, ui.get_selected());
                },
            );
        }
    });
    ui.on_start({
        let w = ui.as_weak();
        move |headless| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let mut a = vec!["start".to_string(), e.name.clone()];
            if headless {
                a.push("--headless".into());
            }
            vm_command(&ui, a, "…".into(), String::new());
        }
    });
    ui.on_stop({
        let w = ui.as_weak();
        move |force| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let mut a = vec!["stop".to_string(), e.name.clone()];
            if force {
                a.push("--force".into());
            }
            vm_command(&ui, a, "…".into(), String::new());
        }
    });
    ui.on_resume({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            vm_command(&ui, vec!["resume".into(), e.name], "…".into(), String::new());
        }
    });
    ui.on_eject({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            ui.set_busy(true);
            background(
                &ui,
                move || ctl::run(&["eject".into(), e.name]),
                |ui, r| {
                    ui.set_busy(false);
                    match r {
                        Ok(t) => status(ui, t.lines().last().unwrap_or("✔").to_string()),
                        Err(e) => status(ui, format!("✘ {}", first_line(&e))),
                    }
                    select(ui, ui.get_selected());
                },
            );
        }
    });
    ui.on_delete_vm({
        let w = ui.as_weak();
        move |keep| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let mut a = vec!["delete".to_string(), e.name.clone(), "--yes".into()];
            if keep {
                a.push("--keep-files".into());
            }
            vm_command(&ui, a, "…".into(), format!("✔ {}", e.name));
        }
    });
    ui.on_report({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            vm_command(&ui, vec!["report".into(), e.name], "…".into(), String::new());
        }
    });
    ui.on_open_folder({
        let w = ui.as_weak();
        move || {
            if let Some(e) = selected(&w.unwrap()) {
                ctl::open_path(&e.dir);
            }
        }
    });
    ui.on_load_log({
        let w = ui.as_weak();
        move || load_log(&w.unwrap())
    });
    ui.on_create({
        let w = ui.as_weak();
        move || create(&w.unwrap())
    });
    ui.on_cancel_create(|| {
        STATE.with_borrow(|s| {
            if let Some(r) = &s.creating {
                r.cancel();
            }
        })
    });
    ui.on_run_doctor({
        let w = ui.as_weak();
        move || run_doctor(&w.unwrap())
    });
    ui.on_load_downloads({
        let w = ui.as_weak();
        move || load_downloads(&w.unwrap())
    });
    ui.on_delete_download({
        let w = ui.as_weak();
        move |name| {
            let ui = w.unwrap();
            let a = vec!["downloads".to_string(), "delete".into(), name.to_string(), "--yes".into()];
            background(
                &ui,
                move || ctl::run(&a),
                |ui, r| {
                    match r {
                        Ok(_) => status(ui, "✔"),
                        Err(e) => status(ui, format!("✘ {}", first_line(&e))),
                    }
                    load_downloads(ui);
                    host_info(ui);
                },
            );
        }
    });
    ui.on_copy({
        let w = ui.as_weak();
        move |text| {
            let ui = w.unwrap();
            match ctl::copy_to_clipboard(&text) {
                Ok(()) => status(&ui, format!("✔ {text}")),
                Err(e) => status(&ui, format!("✘ {}", first_line(&e))),
            }
        }
    });
    ui.on_ssh_terminal({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let port = ui.get_info().ssh_port.to_string();
            if let Err(e) = ctl::in_terminal("ssh", &format!("ssh -p {port} 127.0.0.1")) {
                status(&ui, format!("✘ {}", first_line(&e)));
            }
        }
    });
    ui.on_enable_ssh({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let port = ctl::free_ssh_port(&STATE.with_borrow(|s| s.entries.clone()));
            ui.set_busy(true);
            background(
                &ui,
                move || ctl::run(&["set".into(), e.name, format!("--ssh-port={port}")]),
                |ui, r| {
                    ui.set_busy(false);
                    match r {
                        Ok(_) => status(ui, "✔ SSH"),
                        Err(e) => status(ui, format!("✘ {}", first_line(&e))),
                    }
                    select(ui, ui.get_selected());
                },
            );
        }
    });
    ui.on_take_snapshot({
        let w = ui.as_weak();
        move |name| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            ui.set_new_snapshot("".into());
            extras_command(&ui, vec!["snapshot".into(), "take".into(), e.name, name.trim().to_string()]);
        }
    });
    ui.on_restore_snapshot({
        let w = ui.as_weak();
        move |name| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            extras_command(&ui, vec!["snapshot".into(), "restore".into(), e.name, name.to_string(), "--yes".into()]);
        }
    });
    ui.on_delete_snapshot({
        let w = ui.as_weak();
        move |name| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            extras_command(&ui, vec!["snapshot".into(), "delete".into(), e.name, name.to_string(), "--yes".into()]);
        }
    });
    ui.on_usb_set({
        let w = ui.as_weak();
        move |id, give| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let flag = if give { "--add" } else { "--remove" };
            extras_command(&ui, vec!["usb".into(), e.name, flag.into(), id.to_string()]);
        }
    });
    ui.on_install_usb_rule(|| {
        // The rule reims-ctl's install script writes (`reims-ctl usb --help`).
        let script = r#"echo 'Installing /etc/udev/rules.d/70-reims-ctl-usb.rules (USB devices to the kvm group and to you):'
printf '%s\n' 'SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ATTR{bDeviceClass}!="09", GROUP="kvm", MODE="0664", TAG+="uaccess"' | sudo tee /etc/udev/rules.d/70-reims-ctl-usb.rules >/dev/null &&
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=usb"#;
        let _ = ctl::in_terminal("Reims Manager: USB", script);
    });
    ui.on_add_forward({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let (Ok(host), Ok(guest)) = (ui.get_fwd_host().trim().parse::<u16>(), ui.get_fwd_guest().trim().parse::<u16>())
            else {
                status(&ui, "✘ 1–65535");
                return;
            };
            let mut list = STATE.with_borrow(|s| s.forwards.clone());
            list.push(extras::Fwd {
                udp: ui.get_fwd_proto() == 1,
                lan: ui.get_fwd_lan(),
                host_port: host,
                guest_addr: String::new(),
                guest_port: guest,
            });
            ui.set_fwd_host("".into());
            ui.set_fwd_guest("".into());
            extras_command(&ui, extras::forward_args(&e.name, &list));
        }
    });
    ui.on_remove_forward({
        let w = ui.as_weak();
        move |i| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let mut list = STATE.with_borrow(|s| s.forwards.clone());
            if (i as usize) < list.len() {
                list.remove(i as usize);
                extras_command(&ui, extras::forward_args(&e.name, &list));
            }
        }
    });
    ui.on_plug_display({
        let w = ui.as_weak();
        move |d, on| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let flag = if on { "--connect" } else { "--disconnect" };
            extras_command(&ui, vec!["displays".into(), e.name, flag.into(), d.to_string()]);
        }
    });
    ui.on_disk_set({
        let w = ui.as_weak();
        move |path, give| {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            let flag = if give { "--add" } else { "--remove" };
            extras_command(&ui, vec!["disks".into(), e.name, flag.into(), path.to_string()]);
        }
    });
    ui.on_choose_installer({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            ui.set_busy(true);
            status(&ui, "…");
            background(
                &ui,
                move || -> anyhow::Result<Option<String>> {
                    let Some(path) = pick_installer() else { return Ok(None) };
                    // A DMG is converted to a raw image in the VM's directory: it takes a while.
                    ctl::run(&["insert".into(), e.name, path]).map(Some)
                },
                |ui, r| {
                    ui.set_busy(false);
                    match r {
                        Ok(Some(t)) => status(ui, t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("✔").to_string()),
                        Ok(None) => status(ui, ""),
                        Err(e) => status(ui, format!("✘ {}", first_line(&e))),
                    }
                    select(ui, ui.get_selected());
                },
            );
        }
    });
    ui.on_update_opencore({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(e) = selected(&ui) else { return };
            vm_command(&ui, vec!["update-opencore".into(), e.name], "…".into(), String::new());
        }
    });
    ui.on_update_ctl({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let Some(bin) = ctl::binary() else { return };
            let script = format!("{} update", ctl::shell_quote(&bin.display().to_string()));
            if let Err(e) = ctl::in_terminal("reims-ctl update", &script) {
                status(&ui, format!("✘ {}", first_line(&e)));
            }
        }
    });
    ui.on_install_ctl({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            match ctl::in_terminal("Install reims-vgpu", &ctl::install_script()) {
                Ok(()) => status(&ui, "…"),
                Err(e) => status(&ui, format!("✘ {}", first_line(&e))),
            }
        }
    });

    refresh_list(&ui);
    let host_timer = slint::Timer::default();
    {
        let w = ui.as_weak();
        host_timer.start(slint::TimerMode::Repeated, Duration::from_secs(5), move || {
            if let Some(ui) = w.upgrade() {
                host_info(&ui);
            }
        });
    }
    let screen_timer = slint::Timer::default();
    {
        let w = ui.as_weak();
        screen_timer.start(slint::TimerMode::Repeated, Duration::from_secs(3), move || {
            if let Some(ui) = w.upgrade() {
                capture_screen(&ui);
            }
        });
    }
    let timer = slint::Timer::default();
    {
        let w = ui.as_weak();
        timer.start(slint::TimerMode::Repeated, Duration::from_secs(2), move || {
            if let Some(ui) = w.upgrade() {
                refresh_list(&ui);
            }
        });
    }

    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_downloads() {
        let t = "NAME                SIZE  WHAT\ntahoe-recovery    1.0 GB  macOS Tahoe recovery\n26.6.2             15 GB  macOS 26.6.2 offline\n\n16 GB in ~/.local/share/reims-ctl/installers. reims-ctl downloads delete NAME deletes one.\n";
        let (rows, total) = parse_downloads(t);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "tahoe-recovery");
        assert_eq!(rows[0].size, "1.0 GB");
        assert_eq!(rows[1].what, "macOS 26.6.2 offline");
        assert_eq!(total, "16 GB in ~/.local/share/reims-ctl/installers");
    }

    #[test]
    fn reads_checks() {
        let t = "ok   kernel: Linux 7.3\nFAIL reims-util: not installed\n     run reims-ctl update\nwarn usb: 3 devices\n";
        let c = parse_checks(t);
        assert_eq!(c.len(), 3);
        assert_eq!((c[0].level, c[0].name.as_str(), c[0].detail.as_str()), (0, "kernel", "Linux 7.3"));
        assert_eq!(c[1].level, 2);
        assert_eq!(c[1].detail, "not installed run reims-ctl update");
        assert_eq!(c[2].level, 1);
    }
}
