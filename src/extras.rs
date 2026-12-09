//! What the VM page shows below its connection: snapshots (`reims-ctl snapshot`), USB devices
//! (`reims-ctl usb`), forwarded ports (vm.toml's `network.forwards`, changed with
//! `reims-ctl set --forward`) and, while an x86-64 VM runs, which of its displays are plugged in
//! (`reims-ctl displays`). Parsers of reims-ctl's plain output, kept apart so they are tested.

use regex::Regex;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    pub name: String,
    pub taken: String,
    pub space: String,
}

/// `reims-ctl snapshot list NAME`: a table "name  taken  space", or a sentence when there are none.
pub fn parse_snapshots(text: &str) -> Vec<Snap> {
    let split = Regex::new(r"\s{2,}").unwrap();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    match lines.next() {
        Some(h) if h.trim_start().starts_with("name") && h.contains("taken") => {}
        _ => return Vec::new(),
    }
    lines
        .filter_map(|l| {
            let c: Vec<&str> = split.split(l.trim()).collect();
            (c.len() >= 3).then(|| Snap {
                name: c[..c.len() - 2].join("  "),
                taken: c[c.len() - 2].to_string(),
                space: c[c.len() - 1].to_string(),
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Usb {
    pub id: String,
    pub name: String,
    /// What it is, as reims-ctl says ("mouse, keyboard").
    pub kind: String,
    /// The VM has it.
    pub given: bool,
    /// reims-ctl's note, such as "you can't open it" (no udev rule for this user).
    pub note: String,
}

/// `reims-ctl usb NAME`: " 3. [x] Logitech USB Receiver  [046d:c547]  mouse, keyboard, note".
pub fn parse_usb(text: &str) -> Vec<Usb> {
    let re = Regex::new(r"^\s*\d+\.\s+\[(.)\]\s+(.+?)\s+\[([0-9a-fA-F]{4}:[0-9a-fA-F]{4})\]\s*(.*)$").unwrap();
    text.lines()
        .filter_map(|l| {
            let c = re.captures(l)?;
            let rest = c[4].trim();
            let (kind, note) = match rest.rsplit_once(", ") {
                Some((k, n)) if n.starts_with("you ") || n.contains("not ") => (k.to_string(), n.to_string()),
                _ => (rest.to_string(), String::new()),
            };
            Some(Usb {
                id: c[3].to_lowercase(),
                name: c[2].to_string(),
                kind,
                given: &c[1] != " ",
                note,
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub name: String,
    /// Its link in /dev/disk/by-id, which `reims-ctl disks --add` takes.
    pub path: String,
    pub given: bool,
    /// This host uses it (mounted, swap, LVM, LUKS, RAID, or the VM's own image): not to give.
    pub held: bool,
    pub note: String,
}

/// `reims-ctl disks NAME`: " 2. [ ] Samsung SSD 970 EVO 1TB, 1 TB  /dev/disk/by-id/…  (notes)".
pub fn parse_disks(text: &str) -> Vec<Disk> {
    let re = Regex::new(r"^\s*\d+\.\s+\[(.)\]\s+(.+?)\s{2,}(/dev/\S+)\s*(?:\((.*)\))?\s*$").unwrap();
    text.lines()
        .filter_map(|l| {
            let c = re.captures(l)?;
            let note = c.get(4).map(|m| m.as_str().to_string()).unwrap_or_default();
            let held = ["mounted", "holds", "swap", "LVM", "LUKS", "RAID", "in use"].iter().any(|w| note.contains(w));
            Some(Disk { name: c[2].to_string(), path: c[3].to_string(), given: &c[1] != " ", held, note })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fwd {
    pub udp: bool,
    /// Every host interface (0.0.0.0), not this host alone.
    pub lan: bool,
    pub host_port: u16,
    pub guest_addr: String,
    pub guest_port: u16,
}

impl Fwd {
    /// As `reims-ctl set --forward` spells it.
    pub fn spec(&self) -> String {
        // QEMU's hostfwd: an empty guest address before the colon is the guest's own.
        let guest = if self.guest_addr.is_empty() {
            format!(":{}", self.guest_port)
        } else {
            format!("{}:{}", self.guest_addr, self.guest_port)
        };
        format!(
            "{}:{}:{}-{}",
            if self.udp { "udp" } else { "tcp" },
            if self.lan { "0.0.0.0" } else { "127.0.0.1" },
            self.host_port,
            guest
        )
    }
}

/// vm.toml's `[[network.forwards]]`.
pub fn forwards(dir: &Path) -> Vec<Fwd> {
    let Ok(text) = std::fs::read_to_string(dir.join("vm.toml")) else { return Vec::new() };
    forwards_in(&text)
}

fn forwards_in(text: &str) -> Vec<Fwd> {
    let Ok(v) = toml::from_str::<toml::Value>(text) else { return Vec::new() };
    let Some(list) = v.get("network").and_then(|n| n.get("forwards")).and_then(|f| f.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|f| {
            let s = |k: &str| f.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let port = |k: &str| f.get(k).and_then(|v| v.as_integer()).and_then(|p| u16::try_from(p).ok());
            Some(Fwd {
                udp: s("protocol") == "udp",
                lan: s("bind") == "all",
                host_port: port("host_port")?,
                guest_addr: s("guest_addr"),
                guest_port: port("guest_port")?,
            })
        })
        .collect()
}

/// `reims-ctl set NAME --forward …` for `list` (it replaces them all), `none` for no forwards.
pub fn forward_args(name: &str, list: &[Fwd]) -> Vec<String> {
    let mut a = vec!["set".to_string(), name.to_string()];
    if list.is_empty() {
        a.push("--forward=none".into());
    }
    for f in list {
        a.push(format!("--forward={}", f.spec()));
    }
    a
}

/// `reims-ctl displays NAME`: "mac: display 1 plugged in", one line each; four flags.
pub fn parse_displays(text: &str) -> [bool; 4] {
    let mut on = [false; 4];
    let re = Regex::new(r"display (\d) (plugged in|unplugged)").unwrap();
    for c in re.captures_iter(text) {
        if let Ok(d) = c[1].parse::<usize>()
            && d < 4
        {
            on[d] = &c[2] == "plugged in";
        }
    }
    on
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_snapshots() {
        assert!(parse_snapshots("mac has no snapshots: reims-ctl snapshot take mac takes one").is_empty());
        let s = parse_snapshots(
            "name               taken                space\n\
             test-gui           2026-12-09 23:16:58  1 MB\n\
             before the update  2026-12-10 08:00:00  2.1 GB\n",
        );
        assert_eq!(s.len(), 2);
        assert_eq!(s[1], Snap { name: "before the update".into(), taken: "2026-12-10 08:00:00".into(), space: "2.1 GB".into() });
    }

    #[test]
    fn reads_usb() {
        let u = parse_usb(
            " 1. [ ] ASUSTeK Computer Inc. N-KEY Device  [0b05:19b6]  keyboard, you can't open it\n \
             3. [x] Logitech USB Receiver  [046D:C547]  mouse, keyboard\n\
             Give mac one with: reims-ctl usb mac --add NUMBER",
        );
        assert_eq!(u.len(), 2);
        assert_eq!((u[0].kind.as_str(), u[0].note.as_str(), u[0].given), ("keyboard", "you can't open it", false));
        assert_eq!((u[1].id.as_str(), u[1].kind.as_str(), u[1].given), ("046d:c547", "mouse, keyboard", true));
    }

    #[test]
    fn reads_and_writes_forwards() {
        let f = forwards_in(
            "[network]\nenabled = true\n\n[[network.forwards]]\nhost_port = 8080\nguest_port = 80\n\n\
             [[network.forwards]]\nprotocol = \"udp\"\nbind = \"all\"\nhost_port = 5353\nguest_addr = \"10.0.2.15\"\nguest_port = 53\n",
        );
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].spec(), "tcp:127.0.0.1:8080-:80");
        assert_eq!(f[1].spec(), "udp:0.0.0.0:5353-10.0.2.15:53");
        assert_eq!(forward_args("mac", &[]), ["set", "mac", "--forward=none"]);
    }

    #[test]
    fn reads_disks() {
        let d = parse_disks(
            " 1. [ ] ADATA LEGEND 800, 2 TB  /dev/disk/by-id/nvme-ADATA_X  (holds this VM's own disk, nvme0n1p1 mounted at /boot, you can't open it)\n \
             2. [x] Samsung SSD 970 EVO 1TB, 1 TB  /dev/disk/by-id/nvme-Samsung_Y  (you can't open it)\n \
             3. [ ] Stick, 32 GB  /dev/disk/by-id/usb-Stick_Z\n\
             Give mac one with: reims-ctl disks mac --add NUMBER",
        );
        assert_eq!(d.len(), 3);
        assert!(d[0].held && !d[0].given);
        assert!(!d[1].held && d[1].given && d[1].note == "you can't open it");
        assert_eq!((d[2].name.as_str(), d[2].path.as_str(), d[2].note.as_str()), ("Stick, 32 GB", "/dev/disk/by-id/usb-Stick_Z", ""));
    }

    #[test]
    fn reads_displays() {
        let d = parse_displays("mac: display 0 plugged in\nmac: display 1 unplugged\nmac: display 2 plugged in\nmac: display 3 unplugged");
        assert_eq!(d, [true, false, true, false]);
    }
}
