// Reims Manager: a desktop window for reims-vgpu's macOS VMs on Linux. reims-ctl does the work;
// this file wires its commands to the window (ui/app.slint), running each off the UI thread.

mod ctl;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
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
    let (changed, selected) = STATE.with_borrow_mut(|s| {
        let changed = s.entries != list;
        s.entries = list;
        (changed, s.selected.clone())
    });
    let first = !LISTED.swap(true, Ordering::SeqCst);
    if !changed && !first {
        return;
    }
    let items: Vec<VmItem> = STATE.with_borrow(|s| {
        s.entries
            .iter()
            .map(|e| VmItem {
                name: e.name.clone().into(),
                state: e.state.clone().into(),
                why: e.why.clone().unwrap_or_default().into(),
                headless: e.headless,
            })
            .collect()
    });
    ui.set_vms(ModelRc::new(VecModel::from(items)));
    let idx = selected.and_then(|n| STATE.with_borrow(|s| s.entries.iter().position(|e| e.name == n)));
    match idx {
        Some(i) => {
            ui.set_selected(i as i32);
            // A VM just made by the window: show it.
            if ui.get_page() == 0 && ui.get_vm_disk().is_empty() {
                select(ui, i as i32);
            }
        }
        None => {
            STATE.with_borrow_mut(|s| s.selected = None);
            ui.set_selected(-1);
            let any = STATE.with_borrow(|s| !s.entries.is_empty());
            if first && any && ui.get_page() == 2 && std::env::var_os("REIMS_MANAGER_PAGE").is_none() {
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
    load_log(ui);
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
    ui.set_vm_disk(s.disk.clone().into());
    ui.set_vm_installer(s.installer.clone().into());
    ui.set_vm_arm64(s.arm64);
    ui.set_settings_dirty(false);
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
    s
}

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
    ui.set_doctor_text("…".into());
    background(
        ui,
        || match ctl::run(&["doctor".into()]) {
            Ok(t) => t,
            Err(e) => format!("{e:#}"),
        },
        |ui, t| ui.set_doctor_text(t.into()),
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
            ui.set_has_downloads(!download_names(&t).is_empty());
            ui.set_downloads_text(t.into());
        },
    );
}

/// The names in `reims-ctl downloads`' table: its first column, below the NAME header.
fn download_names(table: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_table = false;
    for l in table.lines() {
        if l.starts_with("NAME ") {
            in_table = true;
            continue;
        }
        if in_table {
            match l.split_whitespace().next() {
                Some(n) if !l.starts_with(' ') => names.push(n.to_string()),
                _ => break,
            }
        }
    }
    names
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
    args.push(format!("--cpus={}", ui.get_new_cpus()));
    args.push(format!("--memory={}G", ui.get_new_memory()));
    args.push(format!("--disk-size={}G", ui.get_new_disk()));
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
                        STATE.with_borrow_mut(|s| s.selected = Some(name));
                        // Open the new VM's page once the list has it.
                        ui.set_vm_disk("".into());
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
    let ui = AppWindow::new()?;
    let cpus = std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(8);
    let mem = host_memory_gib();
    ui.set_host_cpus(cpus);
    ui.set_host_memory(mem.max(4));
    // A new VM's defaults, as reims-ctl's own: half the host's memory, 4 to 16 GiB.
    ui.set_new_cpus((cpus / 2).clamp(2, 8));
    ui.set_new_memory((mem / 2).clamp(4, 16));

    let installed = ctl::binary().is_some();
    ui.set_ctl_installed(installed);
    ui.set_page(if installed { 2 } else { 3 });
    // REIMS_MANAGER_PAGE=1 opens on another page (0 VMs, 1 new VM, 2 system), for screenshots.
    if let Some(p) = std::env::var("REIMS_MANAGER_PAGE").ok().and_then(|p| p.parse().ok())
        && installed
        && (0..=2).contains(&p)
    {
        ui.set_page(p);
    }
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
    ui.on_clear_downloads({
        let w = ui.as_weak();
        move || {
            let ui = w.unwrap();
            let names = download_names(&ui.get_downloads_text());
            if names.is_empty() {
                return;
            }
            let mut a = vec!["downloads".to_string(), "delete".into()];
            a.extend(names);
            a.push("--yes".into());
            background(
                &ui,
                move || ctl::run(&a),
                |ui, r| {
                    if let Err(e) = r {
                        status(ui, format!("✘ {}", first_line(&e)));
                    }
                    load_downloads(ui);
                },
            );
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
    fn reads_download_names() {
        let t = "NAME                SIZE  WHAT\ntahoe-recovery    1.0 GB  macOS Tahoe recovery\n26.6.2             15 GB  macOS 26.6.2 offline\n\n16 GB in ~/.local/share/reims-ctl/installers. reims-ctl downloads delete NAME deletes one.\n";
        assert_eq!(download_names(t), ["tahoe-recovery", "26.6.2"]);
    }
}
