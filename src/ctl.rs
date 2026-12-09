//! Everything reims-manager knows about VMs comes from reims-ctl: `list --json` for their states,
//! each VM's `vm.toml` (read only) for its settings, and reims-ctl's own commands for every
//! change. reims-manager never writes a VM's files itself, so whatever reims-ctl's TUI or CLI does
//! stays in step with what this window shows.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// Where reims-ctl is: on PATH, else where scripts/install-ctl.sh puts it (~/.cargo/bin).
pub fn binary() -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join("reims-ctl");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let p = home().join(".cargo/bin/reims-ctl");
    p.is_file().then_some(p)
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

/// The checkout reims-manager installs reims-vgpu into when there is no reims-ctl yet.
pub fn checkout_dir() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"));
    data.join("reims-manager/reims-vgpu")
}

fn command() -> Result<Command> {
    let bin = binary().context("reims-ctl is not installed")?;
    let mut c = Command::new(bin);
    // reims-ctl colours its output on a terminal only, but be sure: the window shows plain text.
    c.env("NO_COLOR", "1").stdin(Stdio::null());
    // The boot session pins its own EGL to Mesa and cage to the integrated GPU, so Asus GPU Tray
    // can switch the NVIDIA GPUs under them; the VM's QEMU must see every GPU as usual.
    c.env_remove("__EGL_VENDOR_LIBRARY_FILENAMES").env_remove("WLR_DRM_DEVICES");
    Ok(c)
}

/// Runs reims-ctl with `args` and returns what it printed, stdout then stderr; an exit other
/// than 0 is an error carrying that text.
pub fn run(args: &[String]) -> Result<String> {
    let out = command()?
        .args(args)
        .output()
        .with_context(|| format!("run reims-ctl {}", args.join(" ")))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr);
    if !err.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&err);
    }
    if !out.status.success() {
        bail!("{}", text.trim());
    }
    Ok(text)
}

/// A reims-ctl that runs while its output lines reach `line` (stdout and stderr both), which
/// [`Running::cancel`] can stop. `done` gets its result once it has exited.
pub struct Running {
    child: Arc<Mutex<Option<Child>>>,
}

impl Running {
    pub fn cancel(&self) {
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            // SIGINT first, as Ctrl-C would, so reims-ctl cleans up its half-made VM.
            unsafe { libc_kill(c.id() as i32, 2) };
        }
    }
}

unsafe extern "C" {
    #[link_name = "kill"]
    fn libc_kill(pid: i32, sig: i32) -> i32;
}

pub fn stream(
    args: Vec<String>,
    line: impl Fn(String) + Send + Sync + 'static,
    done: impl FnOnce(Result<()>) + Send + 'static,
) -> Result<Running> {
    let mut child = command()?
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("run reims-ctl {}", args.join(" ")))?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let child = Arc::new(Mutex::new(Some(child)));
    let line = Arc::new(line);
    let l2 = line.clone();
    let err_thread = std::thread::spawn(move || read_lines(stderr, &*l2));
    let c2 = child.clone();
    std::thread::spawn(move || {
        read_lines(stdout, &*line);
        let _ = err_thread.join();
        let status = c2.lock().unwrap().take().map(|mut c| c.wait());
        done(match status {
            Some(Ok(s)) if s.success() => Ok(()),
            Some(Ok(s)) => Err(anyhow::anyhow!("reims-ctl ended with {s}")),
            Some(Err(e)) => Err(e.into()),
            None => Err(anyhow::anyhow!("reims-ctl was lost")),
        });
    });
    Ok(Running { child })
}

/// Lines as they come; a carriage return (a progress bar redrawing itself) ends a line too.
fn read_lines(r: impl std::io::Read, line: &(dyn Fn(String) + Send + Sync)) {
    let mut r = BufReader::new(r);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        // Read up to \n, then split what came on \r.
        match r.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let text = String::from_utf8_lossy(&buf);
                for part in text.split(['\r', '\n']).filter(|p| !p.trim().is_empty()) {
                    line(part.to_string());
                }
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ListEntry {
    pub name: String,
    pub dir: PathBuf,
    pub state: String,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub why: Option<String>,
    #[serde(default)]
    pub headless: bool,
}

pub fn list() -> Result<Vec<ListEntry>> {
    let text = run(&["list".into(), "--json".into()])?;
    serde_json::from_str(&text).context("read reims-ctl list --json")
}

/// The settings reims-manager shows and edits, read from a VM's `vm.toml`. Keys reims-ctl
/// may add later are read past; a missing one is its default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub cpus: i64,
    pub memory_gib: i64,
    pub displays: i64,
    pub resolution: String,
    pub borderless: bool,
    pub audio: bool,
    pub network: bool,
    pub ssh_port: String,
    pub gpu_name: String,
    pub installer: String,
    pub disk: String,
    pub arm64: bool,
    /// Hz as typed, or empty for auto (the screen's).
    pub refresh_rate: String,
    /// ahci, nvme or virtio; empty on arm64.
    pub disk_controller: String,
    /// pipewire, pa, alsa, none, or auto.
    pub audio_backend: String,
    pub stop_timeout: String,
    pub mac: String,
    /// QEMU's extra arguments, shell-quoted into one line.
    pub extra_args: String,
}

pub fn settings(dir: &Path) -> Result<Settings> {
    let file = dir.join("vm.toml");
    let text = std::fs::read_to_string(&file).with_context(|| format!("read {}", file.display()))?;
    let v: toml::Value = toml::from_str(&text).with_context(|| format!("parse {}", file.display()))?;
    let get = |path: &str| -> Option<&toml::Value> {
        path.split('.').try_fold(&v, |v, k| v.get(k))
    };
    let int = |p: &str, d: i64| get(p).and_then(|v| v.as_integer()).unwrap_or(d);
    let boolean = |p: &str, d: bool| get(p).and_then(|v| v.as_bool()).unwrap_or(d);
    let string = |p: &str| get(p).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let path_in = |p: &str| {
        let s = string(p);
        if s.is_empty() || Path::new(&s).is_absolute() {
            s
        } else {
            dir.join(s).display().to_string()
        }
    };
    Ok(Settings {
        cpus: int("cpus", 4),
        memory_gib: (int("memory_mib", 8192) + 512) / 1024,
        displays: int("display.count", 1),
        resolution: {
            let r = string("display.resolution");
            if r.is_empty() { "1920x1080".into() } else { r }
        },
        borderless: boolean("display.borderless", false),
        audio: boolean("audio.enabled", true),
        network: boolean("network.enabled", true),
        ssh_port: get("network.ssh_port")
            .and_then(|v| v.as_integer())
            .map(|p| p.to_string())
            .unwrap_or_default(),
        gpu_name: string("gpu.name"),
        installer: path_in("q35.installer"),
        disk: path_in("disk"),
        arm64: get("vmapple").is_some(),
        refresh_rate: get("display.refresh_rate")
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            .map(|r| if r.fract() == 0.0 { format!("{r:.0}") } else { r.to_string() })
            .unwrap_or_default(),
        disk_controller: if get("vmapple").is_some() {
            String::new()
        } else {
            let c = string("q35.disk_controller");
            if c.is_empty() { "nvme".into() } else { c }
        },
        audio_backend: {
            let b = string("audio.backend");
            if b.is_empty() { "auto".into() } else { b }
        },
        stop_timeout: int("stop_timeout_secs", 90).to_string(),
        mac: string("network.mac"),
        extra_args: get("extra_args")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .map(|x| if x.chars().all(|c| c.is_ascii_alphanumeric() || "-_=.,:/+@".contains(c)) && !x.is_empty() {
                        x.to_string()
                    } else {
                        shell_quote(x)
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default(),
    })
}

/// The arguments of `reims-ctl set` that turn `old` into `new`: only what changed.
pub fn set_args(name: &str, old: &Settings, new: &Settings, gpu: Option<String>) -> Vec<String> {
    let mut a = vec!["set".to_string(), name.to_string()];
    let mut push = |k: &str, v: String| a.push(format!("--{k}={v}"));
    if old.cpus != new.cpus {
        push("cpus", new.cpus.to_string());
    }
    if old.memory_gib != new.memory_gib {
        push("memory", format!("{}G", new.memory_gib));
    }
    if old.displays != new.displays {
        push("displays", new.displays.to_string());
    }
    if old.resolution != new.resolution {
        push("resolution", new.resolution.trim().to_string());
    }
    if old.borderless != new.borderless {
        push("borderless", new.borderless.to_string());
    }
    if old.audio != new.audio {
        push("audio", new.audio.to_string());
    }
    if old.network != new.network {
        push("network", new.network.to_string());
    }
    if old.ssh_port != new.ssh_port && !new.ssh_port.trim().is_empty() {
        push("ssh-port", new.ssh_port.trim().to_string());
    }
    if old.refresh_rate != new.refresh_rate {
        let r = new.refresh_rate.trim();
        push("refresh-rate", if r.is_empty() { "auto".into() } else { r.to_string() });
    }
    if old.disk_controller != new.disk_controller && !new.disk_controller.is_empty() {
        push("disk-controller", new.disk_controller.clone());
    }
    if old.audio_backend != new.audio_backend {
        push("audio-backend", new.audio_backend.clone());
    }
    if old.stop_timeout != new.stop_timeout && !new.stop_timeout.trim().is_empty() {
        push("stop-timeout", new.stop_timeout.trim().to_string());
    }
    if old.mac != new.mac && !new.mac.trim().is_empty() {
        push("mac", new.mac.trim().to_string());
    }
    if old.extra_args != new.extra_args {
        push("extra-args", new.extra_args.trim().to_string());
    }
    if let Some(g) = gpu {
        push("gpu", g);
    }
    a
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    /// Its number in `reims-ctl gpus`, which `set --gpu` takes.
    pub number: usize,
    pub name: String,
    /// Its PCI vendor id, lower case: 10de NVIDIA, 1002 AMD, 8086 Intel.
    pub vendor: String,
}

pub fn gpus() -> Vec<Gpu> {
    let Ok(text) = run(&["gpus".into()]) else {
        return Vec::new();
    };
    let re = regex::Regex::new(r"^\s*(\d+)\.\s+(.+?)\s+\[([0-9a-fA-F]{4}):[0-9a-fA-F]{4}\]").unwrap();
    text.lines()
        .filter_map(|l| {
            let c = re.captures(l)?;
            Some(Gpu { number: c[1].parse().ok()?, name: c[2].to_string(), vendor: c[3].to_lowercase() })
        })
        .collect()
}

/// A program that opens a terminal running `script` (bash), for what asks the user things, such
/// as sudo's password: the install and updates.
pub fn in_terminal(title: &str, script: &str) -> Result<()> {
    let wrapped = format!(
        "{script}\nrc=$?\necho\nif [ $rc -eq 0 ]; then echo '✔ Done.'; else echo \"✘ Failed (exit $rc).\"; fi\nread -r -p 'Press Enter to close… ' _\n"
    );
    let candidates: [(&str, &[&str]); 7] = [
        ("konsole", &["-p", "tabtitle=TITLE", "-e", "bash", "-c"]),
        ("kgx", &["--title", "TITLE", "--", "bash", "-c"]),
        ("gnome-terminal", &["--title", "TITLE", "--", "bash", "-c"]),
        ("alacritty", &["--title", "TITLE", "-e", "bash", "-c"]),
        ("kitty", &["--title", "TITLE", "bash", "-c"]),
        ("foot", &["--title", "TITLE", "bash", "-c"]),
        ("xterm", &["-T", "TITLE", "-e", "bash", "-c"]),
    ];
    for (prog, args) in candidates {
        if which(prog) {
            let mut c = Command::new(prog);
            for a in args {
                c.arg(a.replace("TITLE", title));
            }
            c.arg(&wrapped).spawn().with_context(|| format!("start {prog}"))?;
            return Ok(());
        }
    }
    bail!("no terminal found (konsole, gnome-terminal, alacritty, kitty, foot or xterm)")
}

pub fn which(prog: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file()))
        .unwrap_or(false)
}

pub fn open_path(p: &Path) {
    let _ = Command::new("xdg-open").arg(p).spawn();
}

/// The script that installs reims-vgpu from its repository: clone (or pull) and run its own
/// installer, which asks before it changes anything.
pub fn install_script() -> String {
    let dir = checkout_dir();
    let d = shell_quote(&dir.display().to_string());
    format!(
        "set -e\nmkdir -p \"$(dirname {d})\"\nif [ -d {d}/.git ]; then git -C {d} pull --ff-only; else git clone https://github.com/steelbrain/reims-vgpu.git {d}; fi\ncd {d}\nscripts/install-ctl.sh"
    )
}

/// Where reims-ctl keeps VMs by default (paths.rs: XDG_DATA_HOME/reims-ctl/vms).
pub fn vms_dir() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/share"));
    data.join("reims-ctl/vms")
}

/// Puts `text` on the clipboard through wl-copy (Wayland) or xclip/xsel (X11).
pub fn copy_to_clipboard(text: &str) -> Result<()> {
    use std::io::Write;
    let tools: [(&str, &[&str]); 3] = [
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    for (prog, args) in tools {
        if which(prog) {
            let mut c = Command::new(prog).args(args).stdin(Stdio::piped()).spawn()?;
            c.stdin.take().unwrap().write_all(text.as_bytes())?;
            // wl-copy forks and stays to serve the clipboard; the first process exits at once.
            c.wait()?;
            return Ok(());
        }
    }
    bail!("no clipboard tool found (wl-copy, xclip or xsel)")
}

/// The first port from 2222 that no VM forwards SSH from.
pub fn free_ssh_port(entries: &[ListEntry]) -> u16 {
    let taken: Vec<String> = entries
        .iter()
        .filter_map(|e| settings(&e.dir).ok())
        .map(|s| s.ssh_port)
        .collect();
    (2222..2300).find(|p| !taken.contains(&p.to_string())).unwrap_or(2222)
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_settings_and_defaults() {
        let d = std::env::temp_dir().join(format!("reims-manager-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("vm.toml"),
            "name = \"mac\"\ncpus = 8\nmemory_mib = 16384\ndisk = \"disk.qcow2\"\nextra_args = [\"-device\", \"usb-kbd,id=k 1\"]\n\
             [display]\ncount = 2\nresolution = \"2560x1440\"\n[network]\nenabled = true\nssh_port = 2222\n\
             [gpu]\nname = \"NVIDIA GeForce RTX 3050 Ti\"\n[q35]\ninstaller = \"/x/BaseSystem.img\"\n",
        )
        .unwrap();
        let s = settings(&d).unwrap();
        assert_eq!(s.cpus, 8);
        assert_eq!(s.memory_gib, 16);
        assert_eq!(s.displays, 2);
        assert_eq!(s.resolution, "2560x1440");
        assert!(s.audio);
        assert_eq!(s.ssh_port, "2222");
        assert_eq!(s.disk, d.join("disk.qcow2").display().to_string());
        assert_eq!(s.installer, "/x/BaseSystem.img");
        assert!(!s.arm64);
        assert_eq!((s.refresh_rate.as_str(), s.disk_controller.as_str(), s.audio_backend.as_str()), ("", "nvme", "auto"));
        assert_eq!(s.stop_timeout, "90");
        assert_eq!(s.extra_args, "-device 'usb-kbd,id=k 1'");
        let mut n = s.clone();
        n.refresh_rate = "120".into();
        n.audio_backend = "pipewire".into();
        assert_eq!(set_args("mac", &s, &n, None), ["set", "mac", "--refresh-rate=120", "--audio-backend=pipewire"]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn set_sends_only_changes() {
        let old = Settings { cpus: 4, memory_gib: 8, resolution: "1920x1080".into(), ..Default::default() };
        let mut new = old.clone();
        new.memory_gib = 12;
        new.borderless = true;
        assert_eq!(
            set_args("mac", &old, &new, None),
            ["set", "mac", "--memory=12G", "--borderless=true"]
        );
    }

    #[test]
    fn quotes_for_shell() {
        assert_eq!(shell_quote("a'b"), r"'a'\''b'");
    }
}
