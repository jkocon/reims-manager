//! A running VM's screen for the window's monitor: QMP's `screendump` of its display, as
//! `reims-ctl view` takes it (device `gfx`, head 0), written as a PPM into a runtime directory of
//! our own, read, scaled down and removed. The QMP socket is the one the VM's QEMU was started
//! with (`-qmp unix:PATH,...` in its command line), so its place is never guessed. QMP serves one
//! client at a time: the connection is opened for one capture and let go at once, so reims-ctl's
//! own commands get in between.

use anyhow::{Context, Result, bail};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The widest frame kept: the window's monitor is about 270 points wide, 540 pixels at 2×.
pub const MAX_WIDTH: usize = 640;

pub struct Frame {
    pub width: usize,
    pub height: usize,
    /// RGB, 3 bytes a pixel, row after row.
    pub rgb: Vec<u8>,
}

/// The QMP socket in QEMU's command line, from `/proc/PID/cmdline`.
pub fn qmp_socket(pid: u32) -> Option<PathBuf> {
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let args: Vec<String> =
        cmdline.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    socket_in_args(&args)
}

fn socket_in_args(args: &[String]) -> Option<PathBuf> {
    let i = args.iter().position(|a| a == "-qmp")?;
    let spec = args.get(i + 1)?;
    let path = spec.strip_prefix("unix:")?.split(',').next()?;
    Some(PathBuf::from(path))
}

pub fn capture(pid: u32) -> Result<Frame> {
    let socket = qmp_socket(pid).context("QEMU has no QMP socket")?;
    let dir = runtime_dir();
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("screen-{pid}.ppm"));
    let r = screendump(&socket, &file).and_then(|()| {
        let data = std::fs::read(&file).context("read the screendump")?;
        let (w, h, rgb) = parse_ppm(&data)?;
        Ok(downscale(w, h, rgb, MAX_WIDTH))
    });
    let _ = std::fs::remove_file(&file);
    r
}

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("reims-manager")
}

fn screendump(socket: &Path, file: &Path) -> Result<()> {
    let s = UnixStream::connect(socket).with_context(|| format!("connect {}", socket.display()))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut w = s.try_clone()?;
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line)?;
    if !line.contains("\"QMP\"") {
        bail!("no QMP greeting");
    }
    let mut execute = |cmd: serde_json::Value| -> Result<()> {
        writeln!(w, "{cmd}")?;
        loop {
            line.clear();
            if r.read_line(&mut line)? == 0 {
                bail!("QMP closed");
            }
            let v: serde_json::Value = serde_json::from_str(&line)?;
            if v.get("return").is_some() {
                return Ok(());
            }
            if let Some(e) = v.get("error") {
                bail!("QMP: {}", e["desc"].as_str().unwrap_or("error"));
            }
            // An event: read on.
        }
    };
    execute(serde_json::json!({ "execute": "qmp_capabilities" }))?;
    execute(serde_json::json!({
        "execute": "screendump",
        "arguments": { "filename": file, "format": "ppm", "device": "gfx", "head": 0 }
    }))
}

/// A binary PPM (P6, maxval 255): its width, height and RGB bytes.
fn parse_ppm(data: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    let mut fields = Vec::new();
    let mut i = 0;
    while fields.len() < 4 {
        while i < data.len() && data[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < data.len() && data[i] == b'#' {
            while i < data.len() && data[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < data.len() && !data[i].is_ascii_whitespace() {
            i += 1;
        }
        if start == i {
            bail!("short PPM header");
        }
        fields.push(String::from_utf8_lossy(&data[start..i]).into_owned());
    }
    i += 1; // the one whitespace byte before the pixels
    if fields[0] != "P6" || fields[3] != "255" {
        bail!("not an 8-bit P6 PPM");
    }
    let w: usize = fields[1].parse()?;
    let h: usize = fields[2].parse()?;
    let px = data.get(i..i + w * h * 3).context("short PPM")?;
    Ok((w, h, px.to_vec()))
}

/// Box-filtered down to at most `max_w` wide, keeping the aspect ratio.
fn downscale(w: usize, h: usize, rgb: Vec<u8>, max_w: usize) -> Frame {
    if w <= max_w || w == 0 || h == 0 {
        return Frame { width: w, height: h, rgb };
    }
    let nw = max_w;
    let nh = (h * nw / w).max(1);
    let mut out = vec![0u8; nw * nh * 3];
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1));
            let mut sum = [0u32; 3];
            for sy in y0..y1 {
                let row = sy * w * 3;
                for sx in x0..x1 {
                    let p = row + sx * 3;
                    sum[0] += rgb[p] as u32;
                    sum[1] += rgb[p + 1] as u32;
                    sum[2] += rgb[p + 2] as u32;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = (y * nw + x) * 3;
            out[o] = (sum[0] / n) as u8;
            out[o + 1] = (sum[1] / n) as u8;
            out[o + 2] = (sum[2] / n) as u8;
        }
    }
    Frame { width: nw, height: nh, rgb: out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_socket() {
        let a: Vec<String> = ["qemu", "-name", "mac", "-qmp", "unix:/x/qmp.sock,server=on,wait=off"]
            .map(String::from)
            .to_vec();
        assert_eq!(socket_in_args(&a), Some(PathBuf::from("/x/qmp.sock")));
        assert_eq!(socket_in_args(&a[..3]), None);
    }

    #[test]
    fn parses_and_scales() {
        let mut d = b"P6\n# c\n4 2\n255\n".to_vec();
        for i in 0..8u8 {
            d.extend([i * 10, 0, 255]);
        }
        let (w, h, rgb) = parse_ppm(&d).unwrap();
        assert_eq!((w, h, rgb.len()), (4, 2, 24));
        let f = downscale(w, h, rgb, 2);
        assert_eq!((f.width, f.height), (2, 1));
        // The left box: pixels 0, 1, 4, 5 → reds 0, 10, 40, 50.
        assert_eq!(&f.rgb[..3], &[25, 0, 255]);
    }
}
