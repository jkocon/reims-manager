//! What the window shows about this computer and the VMs' disks, read from /proc, /sys and the
//! files themselves: nothing here runs a program.

use std::os::unix::fs::MetadataExt;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct Host {
    pub kvm: bool,
    pub kernel: String,
    pub cpu_model: String,
    pub cores: usize,
    pub threads: usize,
    pub mem_total: u64,
    pub mem_avail: u64,
    pub disk_free: u64,
    pub disk_total: u64,
}

pub fn read(vms_dir: &Path) -> Host {
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let field = |k: &str| {
        cpuinfo
            .lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_default()
    };
    let threads = cpuinfo.lines().filter(|l| l.starts_with("processor")).count();
    // Physical cores: distinct (physical id, core id) pairs.
    let mut cores = std::collections::BTreeSet::new();
    let (mut phys, mut core) = (String::new(), String::new());
    for l in cpuinfo.lines() {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim() {
                "physical id" => phys = v.trim().into(),
                "core id" => {
                    core = v.trim().into();
                    cores.insert((phys.clone(), core.clone()));
                }
                _ => {}
            }
        }
    }
    let _ = core;
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mem = |k: &str| {
        meminfo
            .lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
            .map(|kib| kib * 1024)
            .unwrap_or(0)
    };
    let (disk_free, disk_total) = statvfs(existing_parent(vms_dir));
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    Host {
        kvm: std::fs::OpenOptions::new().read(true).write(true).open("/dev/kvm").is_ok(),
        kernel: format!("Linux {}", kernel.trim()),
        cpu_model: field("model name"),
        cores: if cores.is_empty() { threads } else { cores.len() },
        threads,
        mem_total: mem("MemTotal:"),
        mem_avail: mem("MemAvailable:"),
        disk_free,
        disk_total,
    }
}

fn existing_parent(p: &Path) -> &Path {
    let mut p = p;
    while !p.exists() {
        match p.parent() {
            Some(q) => p = q,
            None => break,
        }
    }
    p
}

#[repr(C)]
struct StatVfs {
    f_bsize: u64,
    f_frsize: u64,
    f_blocks: u64,
    f_bfree: u64,
    f_bavail: u64,
    f_files: u64,
    f_ffree: u64,
    f_favail: u64,
    f_fsid: u64,
    f_flag: u64,
    f_namemax: u64,
    spare: [i32; 6],
}

unsafe extern "C" {
    #[link_name = "statvfs"]
    fn c_statvfs(path: *const std::ffi::c_char, buf: *mut StatVfs) -> i32;
}

/// Free and total bytes of the file system holding `p` (x86-64/aarch64 glibc layout).
fn statvfs(p: &Path) -> (u64, u64) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else { return (0, 0) };
    let mut s: StatVfs = unsafe { std::mem::zeroed() };
    if unsafe { c_statvfs(c.as_ptr(), &mut s) } != 0 {
        return (0, 0);
    }
    (s.f_bavail * s.f_frsize, s.f_blocks * s.f_frsize)
}

/// A disk image's size as the guest sees it, and the bytes it takes on the host: a qcow2's
/// virtual size is in its header; a raw image's is its length. Both are sparse, so what it
/// takes is its allocated blocks.
pub fn disk_usage(p: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(p).ok()?;
    let used = meta.blocks() * 512;
    let mut header = [0u8; 32];
    let virtual_size = match std::fs::File::open(p).and_then(|mut f| {
        use std::io::Read;
        f.read_exact(&mut header)
    }) {
        Ok(()) if &header[..4] == b"QFI\xfb" => u64::from_be_bytes(header[24..32].try_into().ok()?),
        _ => meta.len(),
    };
    Some((used, virtual_size))
}

/// Bytes as people read them: "16 GB", "2.3 GB", "918 MB" (powers of 1024, the units VMs use).
pub fn size(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if v >= 100.0 || u == 0 || (v - v.round()).abs() < 0.05 {
        format!("{:.0} {}", v, UNITS[u])
    } else {
        format!("{:.1} {}", v, UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(16 << 30), "16 GB");
        assert_eq!(size(2_469_606_195), "2.3 GB");
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1_610_612_736_000), "1.5 TB");
    }

    #[test]
    fn reads_qcow2_virtual_size() {
        let d = std::env::temp_dir().join(format!("reims-manager-q-{}", std::process::id()));
        let mut h = vec![0u8; 512];
        h[..4].copy_from_slice(b"QFI\xfb");
        h[24..32].copy_from_slice(&(128u64 << 30).to_be_bytes());
        std::fs::write(&d, &h).unwrap();
        let (_, v) = disk_usage(&d).unwrap();
        assert_eq!(v, 128 << 30);
        std::fs::remove_file(&d).unwrap();
    }

    #[test]
    fn reads_this_host() {
        let h = read(Path::new("/tmp/does/not/exist"));
        assert!(h.threads > 0 && h.mem_total > 0 && h.disk_total > 0);
    }
}
