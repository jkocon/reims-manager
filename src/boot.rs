//! `reims-manager --boot`: the screen of the "macOS" boot entry, full screen in cage. It asks
//! which graphics macOS gets (the XG Mobile, the laptop's own RTX, or the Radeon), puts the ASUS
//! hardware in that mode through Asus GPU Tray's live switch where needed, gives the VM that GPU,
//! starts it, and when macOS shuts down asks again, with the Linux desktop and power off beside
//! it (the computer turns off by itself after a while).
//!
//! The ASUS modes are read from asus-armoury's firmware attributes; a switch is
//! `systemctl start asus-gpu-live@<Hybrid|AsusEgpu>.service` (Asus GPU Tray's polkit rule lets an
//! administrator's active session start it), whose steps it writes to
//! /var/lib/asus-gpu-tray/live-progress. Nothing here touches the hardware itself.

use crate::ctl;
use crate::{BootOption, BootWindow};
use anyhow::{Context, Result, bail};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const ATTRS: &str = "/sys/class/firmware-attributes/asus-armoury/attributes";
const LIVE_UNIT: &str = "/etc/systemd/system/asus-gpu-live@.service";
const PROGRESS: &str = "/var/lib/asus-gpu-tray/live-progress";
/// Seconds after macOS shuts down before the computer turns off, unless a key or click stops it.
const POWER_OFF_AFTER: i32 = 60;

#[derive(Clone, Copy, Debug, Default)]
struct Hw {
    asus: bool,
    egpu_enable: bool,
    egpu_connected: bool,
    dgpu_disable: bool,
    /// gpu_mux_mode 0: the screen is wired to the dGPU.
    mux_dgpu: bool,
}

fn attr(name: &str) -> Option<String> {
    std::fs::read_to_string(format!("{ATTRS}/{name}/current_value")).ok().map(|s| s.trim().to_string())
}

fn hw() -> Hw {
    Hw {
        asus: attr("egpu_enable").is_some(),
        egpu_enable: attr("egpu_enable").as_deref() == Some("1"),
        egpu_connected: attr("egpu_connected").as_deref() == Some("1"),
        dgpu_disable: attr("dgpu_disable").as_deref() == Some("1"),
        mux_dgpu: attr("gpu_mux_mode").as_deref() == Some("0"),
    }
}

/// What the hardware runs now, as an option key.
fn active(h: &Hw) -> &'static str {
    if h.egpu_enable {
        "xg"
    } else if !h.dgpu_disable {
        "dgpu"
    } else {
        "igpu"
    }
}

// ---------------------------------------------------------------- remembered choices

fn conf_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| ctl::home().join(".config"))
        .join("reims-manager/boot.conf")
}

fn load_conf() -> BTreeMap<String, String> {
    std::fs::read_to_string(conf_path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect()
}

fn save_conf(c: &BTreeMap<String, String>) {
    let p = conf_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let text: String = c.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let _ = std::fs::write(p, text);
}

fn remember(key: &str, value: &str) {
    let mut c = load_conf();
    if c.get(key).map(String::as_str) != Some(value) {
        c.insert(key.into(), value.into());
        save_conf(&c);
    }
}

/// Notes the name of the NVIDIA GPU there is now, as the XG Mobile's or the laptop's own, for the
/// cards' captions (only the one the hardware runs is visible at a time).
fn learn_names(h: &Hw, gpus: &[ctl::Gpu]) {
    if let Some(g) = gpus.iter().find(|g| g.vendor == "10de") {
        remember(if h.egpu_enable { "xg_name" } else { "dgpu_name" }, &g.name);
    }
    if let Some(g) = gpus.iter().find(|g| g.vendor == "1002" || g.vendor == "8086") {
        remember("igpu_name", &g.name);
    }
}

// ---------------------------------------------------------------- the options

fn options(h: &Hw) -> Vec<BootOption> {
    let c = load_conf();
    let name = |k: &str, d: &str| c.get(k).cloned().unwrap_or_else(|| d.to_string());
    let live = Path::new(LIVE_UNIT).exists();
    let now = active(h);
    let mut v = Vec::new();
    if h.asus {
        let (ok, why) = if h.egpu_enable {
            (true, String::new())
        } else if !h.egpu_connected {
            (false, tr("The XG Mobile is not connected and locked."))
        } else if h.mux_dgpu {
            (false, tr("Not in MUX mode (dGPU only); switch in Asus GPU Tray."))
        } else if !live {
            (false, tr("Asus GPU Tray's live switch is not installed."))
        } else {
            (true, String::new())
        };
        v.push(BootOption {
            key: "xg".into(),
            title: "XG Mobile".into(),
            sub: name("xg_name", &tr("The dock's NVIDIA GPU")).into(),
            available: ok,
            reason: why.into(),
            active: now == "xg",
        });
        let (ok, why) = if (!h.egpu_enable && !h.dgpu_disable) || (h.egpu_enable && live) {
            (true, String::new())
        } else if h.egpu_enable {
            (false, tr("Asus GPU Tray's live switch is not installed."))
        } else {
            (false, tr("Turned off (Integrated mode); switch in Asus GPU Tray."))
        };
        v.push(BootOption {
            key: "dgpu".into(),
            title: tr("Built-in RTX").into(),
            sub: name("dgpu_name", &tr("The laptop's NVIDIA GPU, no dock")).into(),
            available: ok,
            reason: why.into(),
            active: now == "dgpu",
        });
    } else {
        v.push(BootOption {
            key: "dgpu".into(),
            title: tr("Dedicated GPU").into(),
            sub: name("dgpu_name", "NVIDIA").into(),
            available: true,
            reason: SharedString::new(),
            active: false,
        });
    }
    v.push(BootOption {
        key: "igpu".into(),
        title: "Radeon".into(),
        sub: name("igpu_name", &tr("Integrated graphics; cool and quiet, best on battery")).into(),
        available: true,
        reason: SharedString::new(),
        active: h.asus && now == "igpu",
    });
    // Only what can be used now: an XG Mobile that is not docked, or a dGPU turned off, is left out.
    v.retain(|o| o.available);
    v
}

/// The messages' language is Polish: the window's @tr strings come from the bundled catalogue;
/// the few written from Rust follow the same language by hand.
pub(crate) fn polish() -> bool {
    std::env::var("LANGUAGE")
        .ok()
        .filter(|l| !l.is_empty())
        .or_else(|| std::env::var("LC_ALL").ok().filter(|l| !l.is_empty()))
        .or_else(|| std::env::var("LC_MESSAGES").ok().filter(|l| !l.is_empty()))
        .or_else(|| std::env::var("LANG").ok())
        .is_some_and(|l| l.starts_with("pl"))
}

fn tr(s: &str) -> String {
    if !polish() {
        return s.to_string();
    }
    match s {
        "The XG Mobile is not connected and locked." => "XG Mobile nie jest podłączony i zablokowany.",
        "Not in MUX mode (dGPU only); switch in Asus GPU Tray." => {
            "Niedostępne w trybie MUX (tylko dGPU); przełącz w Asus GPU Tray."
        }
        "Asus GPU Tray's live switch is not installed." => "Brak przełączania na żywo z Asus GPU Tray.",
        "The dock's NVIDIA GPU" => "Karta NVIDIA w stacji",
        "Built-in RTX" => "Wbudowany RTX",
        "The laptop's NVIDIA GPU, no dock" => "Karta NVIDIA laptopa, bez stacji",
        "Turned off (Integrated mode); switch in Asus GPU Tray." => {
            "Wyłączona (tryb Integrated); przełącz w Asus GPU Tray."
        }
        "Dedicated GPU" => "Karta dedykowana",
        "Integrated graphics; cool and quiet, best on battery" => {
            "Zintegrowana; chłodno i cicho, najlepsza na baterii"
        }
        "Switching to the XG Mobile…" => "Przełączam na XG Mobile…",
        "Switching to the built-in RTX…" => "Przełączam na wbudowany RTX…",
        "Waiting for the GPU…" => "Czekam na kartę graficzną…",
        "Starting macOS…" => "Uruchamiam macOS…",
        "macOS is running" => "macOS działa",
        "No virtual machine: make one in Reims Manager first." => {
            "Brak maszyny wirtualnej: najpierw utwórz ją w Reims Managerze."
        }
        "The GPU did not show up in Vulkan." => "Karta nie pojawiła się w Vulkanie.",
        "The switch failed" => "Przełączenie nie powiodło się",
        "Takes about 40 s; the screen may blink." => "Trwa ok. 40 s; ekran może mrugnąć.",
        _ => s,
    }
    .to_string()
}

// ---------------------------------------------------------------- the work

/// The VM the boot entry starts: boot.conf's `vm`, else the first one.
fn vm() -> Result<ctl::ListEntry> {
    let list = ctl::list()?;
    let want = load_conf().get("vm").cloned();
    want.and_then(|w| list.iter().find(|e| e.name == w).cloned())
        .or_else(|| list.first().cloned())
        .context(tr("No virtual machine: make one in Reims Manager first."))
}

/// Runs Asus GPU Tray's live switch to `mode`, handing its progress lines to `step`.
fn live_switch(mode: &str, step: &dyn Fn(String)) -> Result<()> {
    let before = std::fs::metadata(PROGRESS).and_then(|m| m.modified()).ok();
    let mut child = Command::new("systemctl")
        .args(["start", &format!("asus-gpu-live@{mode}.service")])
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("systemctl")?;
    loop {
        if let Some(st) = child.try_wait()? {
            if st.success() {
                return Ok(());
            }
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use std::io::Read;
                let _ = e.read_to_string(&mut err);
            }
            let last = std::fs::read_to_string(PROGRESS).unwrap_or_default();
            let last = last.lines().last().unwrap_or("").to_string();
            bail!("{}: {}", tr("The switch failed"), if last.is_empty() { err.trim().to_string() } else { last });
        }
        let fresh = std::fs::metadata(PROGRESS).and_then(|m| m.modified()).ok() != before;
        if fresh
            && let Ok(t) = std::fs::read_to_string(PROGRESS)
            && let Some(l) = t.lines().last()
        {
            // "22:10:35 egpu_enable -> 1": the step without its time.
            let l = l.split_once(' ').map(|(_, r)| r).unwrap_or(l);
            step(l.to_string());
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

/// The Vulkan GPU for `key`, waiting up to 30 s for a GPU the switch just brought up.
fn wait_gpu(key: &str) -> Result<ctl::Gpu> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let gpus = ctl::gpus();
        learn_names(&hw(), &gpus);
        let found = gpus.iter().find(|g| match key {
            "igpu" => g.vendor == "1002" || g.vendor == "8086",
            _ => g.vendor == "10de",
        });
        if let Some(g) = found {
            return Ok(g.clone());
        }
        if Instant::now() > deadline {
            bail!(tr("The GPU did not show up in Vulkan."));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

enum Msg {
    Phase(&'static str, String),
    Progress(String),
}

/// Everything from the choice to macOS running, off the UI thread.
fn bring_up(key: &str, say: &dyn Fn(Msg)) -> Result<String> {
    let entry = vm()?;
    let h = hw();
    if h.asus {
        let mode = match key {
            "xg" if !h.egpu_enable => Some(("AsusEgpu", tr("Switching to the XG Mobile…"))),
            "dgpu" if h.egpu_enable => Some(("Hybrid", tr("Switching to the built-in RTX…"))),
            _ => None,
        };
        if let Some((mode, text)) = mode {
            say(Msg::Phase("switching", text));
            say(Msg::Progress(tr("Takes about 40 s; the screen may blink.")));
            live_switch(mode, &|l| say(Msg::Progress(l)))?;
        }
    }
    say(Msg::Phase("starting", tr("Waiting for the GPU…")));
    let gpu = wait_gpu(key)?;
    let set = ctl::settings(&entry.dir)?;
    if set.gpu_name != gpu.name {
        ctl::run(&["set".into(), entry.name.clone(), "--gpu".into(), gpu.number.to_string()])?;
    }
    say(Msg::Phase("starting", tr("Starting macOS…")));
    say(Msg::Progress(gpu.name.clone()));
    if entry.state != "running" && entry.state != "paused" {
        ctl::run(&["start".into(), entry.name.clone()])?;
    }
    Ok(entry.name)
}

// ---------------------------------------------------------------- the window

pub fn run() -> Result<()> {
    let ui = BootWindow::new()?;
    ui.global::<crate::Theme>().set_dark(true);
    let h = hw();
    learn_names(&h, &ctl::gpus());
    let name = vm().map(|e| e.name).unwrap_or_default();
    ui.set_vm_name(name.into());
    refresh_options(&ui);
    let preferred = load_conf().get("last").cloned().unwrap_or_else(|| active(&hw()).to_string());
    ui.set_preferred(preferred.into());
    fix_preferred(&ui);

    ui.on_choose({
        let w = ui.as_weak();
        move |key| {
            let ui = w.unwrap();
            if ui.get_phase() != "choose" && ui.get_phase() != "after" {
                return;
            }
            remember("last", &key);
            ui.set_preferred(key.clone());
            ui.set_error("".into());
            ui.set_countdown(-1);
            ui.set_progress("".into());
            ui.set_phase("starting".into());
            ui.set_message(tr("Starting macOS…").into());
            let weak = ui.as_weak();
            let key = key.to_string();
            std::thread::spawn(move || {
                let say = |m: Msg| {
                    let _ = weak.upgrade_in_event_loop(move |ui| match m {
                        Msg::Phase(p, t) => {
                            ui.set_phase(p.into());
                            ui.set_message(t.into());
                        }
                        Msg::Progress(t) => ui.set_progress(t.into()),
                    });
                };
                let r = bring_up(&key, &say);
                let _ = weak.upgrade_in_event_loop(move |ui| match r {
                    Ok(name) => {
                        ui.set_vm_name(name.into());
                        ui.set_phase("running".into());
                        ui.set_message(tr("macOS is running").into());
                        ui.set_progress("".into());
                    }
                    Err(e) => {
                        refresh_options(&ui);
                        ui.set_phase("choose".into());
                        ui.set_error(format!("✘ {e:#}").into());
                    }
                });
            });
        }
    });
    ui.on_desktop(|| {
        // Leaves this boot's target for the usual one: the login screen, and KDE.
        let _ = Command::new("systemctl").args(["isolate", "graphical.target"]).status();
    });
    ui.on_power_off(|| {
        let _ = Command::new("systemctl").arg("poweroff").status();
    });
    ui.on_stay({
        let w = ui.as_weak();
        move || w.unwrap().set_countdown(-1)
    });

    // macOS ends: back to the choice, and the computer turns off after a while.
    let watch = slint::Timer::default();
    {
        let w = ui.as_weak();
        watch.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            let Some(ui) = w.upgrade() else { return };
            let c = ui.get_countdown();
            if c > 0 {
                ui.set_countdown(c - 1);
                if c == 1 {
                    let _ = Command::new("systemctl").arg("poweroff").status();
                }
            }
            if ui.get_phase() != "running" {
                return;
            }
            let name = ui.get_vm_name().to_string();
            let w2 = ui.as_weak();
            std::thread::spawn(move || {
                let running = ctl::list()
                    .ok()
                    .and_then(|l| l.into_iter().find(|e| e.name == name))
                    .is_some_and(|e| e.state == "running" || e.state == "paused");
                if !running {
                    let _ = w2.upgrade_in_event_loop(|ui| {
                        if ui.get_phase() == "running" {
                            refresh_options(&ui);
                            ui.set_phase("after".into());
                            ui.set_countdown(POWER_OFF_AFTER);
                        }
                    });
                }
            });
        });
    }

    // One GPU only: nothing to ask, macOS starts at once. REIMS_BOOT_AUTO=1 (for tests) takes the
    // remembered choice at once too.
    let single = {
        use slint::Model;
        ui.get_options().row_count() == 1
    };
    let forced = std::env::var("REIMS_BOOT_PHASE").is_ok();
    if (single && !forced) || std::env::var("REIMS_BOOT_AUTO").as_deref() == Ok("1") {
        let k = ui.get_preferred();
        ui.invoke_choose(k);
    }
    // REIMS_BOOT_PHASE=switching|after (for screenshots): shows that screen, doing nothing.
    match std::env::var("REIMS_BOOT_PHASE").as_deref() {
        Ok("switching") => {
            ui.set_phase("switching".into());
            ui.set_message(tr("Switching to the XG Mobile…").into());
            ui.set_progress("egpu_enable -> 1".into());
        }
        Ok("after") => {
            ui.set_phase("after".into());
            ui.set_countdown(42);
        }
        _ => {}
    }
    // REIMS_BOOT_WINDOWED=1 (for screenshots): a window, not the whole screen.
    if std::env::var("REIMS_BOOT_WINDOWED").as_deref() != Ok("1") {
        ui.window().set_fullscreen(true);
    } else {
        ui.window().set_size(slint::LogicalSize::new(1100.0, 720.0));
        ui.set_on_top(true);
    }
    ui.run()?;
    Ok(())
}

fn refresh_options(ui: &BootWindow) {
    ui.set_options(ModelRc::new(VecModel::from(options(&hw()))));
    fix_preferred(ui);
}

/// Keeps the highlighted choice on one that is available.
fn fix_preferred(ui: &BootWindow) {
    use slint::Model;
    let opts = ui.get_options();
    let p = ui.get_preferred();
    let ok = (0..opts.row_count()).filter_map(|i| opts.row_data(i)).any(|o| o.key == p && o.available);
    if !ok && let Some(o) = (0..opts.row_count()).filter_map(|i| opts.row_data(i)).find(|o| o.available) {
        ui.set_preferred(o.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_mode() {
        let mut h = Hw { asus: true, ..Default::default() };
        assert_eq!(active(&h), "dgpu");
        h.egpu_enable = true;
        assert_eq!(active(&h), "xg");
        h.egpu_enable = false;
        h.dgpu_disable = true;
        assert_eq!(active(&h), "igpu");
    }

    #[test]
    fn xg_needs_the_dock() {
        let h = Hw { asus: true, ..Default::default() };
        let o = options(&h);
        assert_eq!(o.iter().map(|o| o.key.as_str()).collect::<Vec<_>>(), ["dgpu", "igpu"]);
        assert!(o[0].active);
        let docked = Hw { asus: true, egpu_connected: true, ..Default::default() };
        if Path::new(LIVE_UNIT).exists() {
            assert_eq!(options(&docked)[0].key, "xg");
        }
        let alone = Hw { asus: true, dgpu_disable: true, ..Default::default() };
        assert_eq!(options(&alone).len(), 1);
    }
}
