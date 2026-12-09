//! Desktop notifications (notify-send, from libnotify): a VM that shut down, one QEMU paused
//! because the disk is full (with a Resume button), one that broke, and a new VM that is ready.
//! Nothing happens where notify-send is missing.

use std::process::Command;

/// A notification's button: its label, and what a click on it does.
type Action = (&'static str, Box<dyn FnOnce() + Send>);

fn t(en: &'static str, pl: &'static str) -> &'static str {
    if crate::boot::polish() { pl } else { en }
}

/// Shows a notification; with `action`, waits off the UI thread for its button and calls `then`
/// when it is clicked.
fn send(title: String, body: String, urgent: bool, action: Option<Action>) {
    if !crate::ctl::which("notify-send") {
        return;
    }
    let mut c = Command::new("notify-send");
    c.args(["--app-name=Reims Manager", "--icon=reims-manager"]);
    if urgent {
        c.arg("--urgency=critical");
    }
    match action {
        None => {
            let _ = c.arg(&title).arg(&body).spawn();
        }
        Some((label, then)) => {
            c.arg(format!("--action=go={label}")).arg(&title).arg(&body);
            std::thread::spawn(move || {
                if let Ok(out) = c.output()
                    && String::from_utf8_lossy(&out.stdout).trim() == "go"
                {
                    then();
                }
            });
        }
    }
}

/// What changed between two listings of the VMs that is worth telling.
pub fn changes(old: &[crate::ctl::ListEntry], new: &[crate::ctl::ListEntry]) {
    for n in new {
        let Some(o) = old.iter().find(|o| o.name == n.name) else { continue };
        if o.state == n.state {
            continue;
        }
        let why = n.why.clone().unwrap_or_default();
        match (o.state.as_str(), n.state.as_str()) {
            ("running" | "paused", "stopped") => send(
                format!("{} — {}", n.name, t("shut down", "wyłączona")),
                t("macOS has shut down.", "macOS się wyłączył.").into(),
                false,
                None,
            ),
            (_, "paused") => {
                let name = n.name.clone();
                send(
                    format!("{} — {}", n.name, t("paused", "wstrzymana")),
                    if why.is_empty() {
                        t("QEMU paused the VM: this computer's disk is full. Free some space, then resume.", "QEMU wstrzymał maszynę: dysk komputera jest pełny. Zwolnij miejsce i wznów.").into()
                    } else {
                        why
                    },
                    true,
                    Some((
                        t("Resume", "Wznów"),
                        Box::new(move || {
                            let _ = crate::ctl::run(&["resume".into(), name]);
                        }),
                    )),
                )
            }
            (_, "broken") => send(
                format!("{} — {}", n.name, t("broken", "uszkodzona")),
                why,
                true,
                None,
            ),
            _ => {}
        }
    }
}

pub fn created(name: &str) {
    send(
        format!("{name} — {}", t("ready", "gotowa")),
        t("The new VM is made.", "Nowa maszyna jest utworzona.").into(),
        false,
        None,
    );
}
