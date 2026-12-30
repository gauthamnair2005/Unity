//! Task Manager (`unity-task-manager`) — Native Rust Modern Unity App (MUA)
//! Live Processes table, 6-panel 60-sample Cairo Performance graphs (CPU, Memory & Swap,
//! GPU, Disk I/O, Network per-interface, NPU), and Startup Applications manager.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

const HISTORY_LEN: usize = 60;

#[derive(Clone, Default)]
struct CpuRaw {
    total: u64,
    idle: u64,
}

#[derive(Clone)]
struct ProcEntry {
    pid: u32,
    name: String,
    user: String,
    cpu_pct: f64,
    ram_mb: f64,
    state: String,
    cmdline: String,
}

#[derive(Clone)]
struct NetIfaceRate {
    name: String,
    kind: &'static str,
    rx_kbs: f64,
    tx_kbs: f64,
}

#[derive(Clone)]
struct PerfTelemetry {
    cpu_model: String,
    cpu_cores: usize,
    cpu_hist: VecDeque<f64>,
    load_avg: String,

    mem_hist: VecDeque<f64>,
    swap_hist: VecDeque<f64>,
    mem_used_gb: f64,
    mem_total_gb: f64,
    swap_used_gb: f64,
    swap_total_gb: f64,

    gpu_name: String,
    gpu_hist: VecDeque<f64>,
    gpu_extra: String,

    disk_read_hist: VecDeque<f64>,
    disk_write_hist: VecDeque<f64>,
    disk_read_mbs: f64,
    disk_write_mbs: f64,

    net_rx_hist: VecDeque<f64>,
    net_tx_hist: VecDeque<f64>,
    net_ifaces: Vec<NetIfaceRate>,

    npu_present: bool,
    npu_name: String,
    npu_status: String,
    npu_hist: VecDeque<f64>,
}

impl PerfTelemetry {
    fn new() -> Self {
        let (cpu_model, cpu_cores) = read_cpu_info();
        let gpu_name = detect_gpu_name();
        let (npu_present, npu_name, npu_status) = detect_npu();
        let zero = VecDeque::from(vec![0.0; HISTORY_LEN]);
        Self {
            cpu_model,
            cpu_cores,
            cpu_hist: zero.clone(),
            load_avg: "0.00 0.00 0.00".into(),
            mem_hist: zero.clone(),
            swap_hist: zero.clone(),
            mem_used_gb: 0.0,
            mem_total_gb: 0.0,
            swap_used_gb: 0.0,
            swap_total_gb: 0.0,
            gpu_name,
            gpu_hist: zero.clone(),
            gpu_extra: "Idle".into(),
            disk_read_hist: zero.clone(),
            disk_write_hist: zero.clone(),
            disk_read_mbs: 0.0,
            disk_write_mbs: 0.0,
            net_rx_hist: zero.clone(),
            net_tx_hist: zero.clone(),
            net_ifaces: Vec::new(),
            npu_present,
            npu_name,
            npu_status,
            npu_hist: zero,
        }
    }

    fn push_sample(q: &mut VecDeque<f64>, val: f64) {
        if q.len() >= HISTORY_LEN {
            q.pop_front();
        }
        q.push_back(val);
    }
}

fn read_cpu_info() -> (String, usize) {
    let mut model = "Linux Processor".to_string();
    let mut cores = 0usize;
    if let Ok(txt) = fs::read_to_string("/proc/cpuinfo") {
        for line in txt.lines() {
            if line.starts_with("model name") && model == "Linux Processor" {
                if let Some((_, v)) = line.split_once(':') {
                    model = v.trim().to_string();
                }
            } else if line.starts_with("processor") {
                cores += 1;
            }
        }
    }
    (model, cores.max(1))
}

fn read_cpu_raw() -> CpuRaw {
    let Ok(txt) = fs::read_to_string("/proc/stat") else {
        return CpuRaw::default();
    };
    let Some(first) = txt.lines().next() else {
        return CpuRaw::default();
    };
    let nums: Vec<u64> = first
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return CpuRaw::default();
    }
    let total: u64 = nums.iter().sum();
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    CpuRaw { total, idle }
}

fn read_meminfo() -> (f64, f64, f64, f64, f64, f64) {
    let mut map: HashMap<String, u64> = HashMap::new();
    if let Ok(txt) = fs::read_to_string("/proc/meminfo") {
        for line in txt.lines() {
            if let Some((k, rest)) = line.split_once(':') {
                if let Some(num) = rest.split_whitespace().next().and_then(|s| s.parse().ok()) {
                    map.insert(k.trim().to_string(), num);
                }
            }
        }
    }
    let mt = *map.get("MemTotal").unwrap_or(&1) as f64;
    let ma = *map
        .get("MemAvailable")
        .or_else(|| map.get("MemFree"))
        .unwrap_or(&0) as f64;
    let mu = (mt - ma).max(0.0);
    let mem_pct = if mt > 0.0 { (mu / mt) * 100.0 } else { 0.0 };

    let st = *map.get("SwapTotal").unwrap_or(&0) as f64;
    let sf = *map.get("SwapFree").unwrap_or(&0) as f64;
    let su = (st - sf).max(0.0);
    let swap_pct = if st > 0.0 { (su / st) * 100.0 } else { 0.0 };

    let kb_to_gb = 1024.0 * 1024.0;
    (
        mem_pct,
        mu / kb_to_gb,
        mt / kb_to_gb,
        swap_pct,
        su / kb_to_gb,
        st / kb_to_gb,
    )
}

fn detect_gpu_name() -> String {
    // Try nvidia-smi first
    if let Some(out) = cmd_output(
        "nvidia-smi",
        &["--query-gpu=name", "--format=csv,noheader"],
    ) {
        let name = out.lines().next().unwrap_or("").trim();
        if !name.is_empty() {
            return name.to_string();
        }
    }
    // Try lspci VGA/3D controller
    if let Some(out) = cmd_output("lspci", &[]) {
        for line in out.lines() {
            if line.contains("VGA compatible controller")
                || line.contains("3D controller")
                || line.contains("Display controller")
            {
                if let Some((_, rest)) = line.split_once(": ") {
                    return rest.trim().to_string();
                }
            }
        }
    }
    // Fallback to /sys/class/drm
    if let Ok(rd) = fs::read_dir("/sys/class/drm") {
        for ent in rd.flatten() {
            let n = ent.file_name().to_string_lossy().to_string();
            if n.starts_with("card") && !n.contains('-') {
                let uev = ent.path().join("device/uevent");
                if let Ok(txt) = fs::read_to_string(uev) {
                    for line in txt.lines() {
                        if let Some(drv) = line.strip_prefix("DRIVER=") {
                            return format!("DRM GPU ({drv} on {n})");
                        }
                    }
                }
            }
        }
    }
    "Integrated Graphics".to_string()
}

fn sample_gpu() -> (f64, String) {
    // 1. AMD / Intel Xe / modern DRM sysfs
    if let Ok(rd) = fs::read_dir("/sys/class/drm") {
        for ent in rd.flatten() {
            let n = ent.file_name().to_string_lossy().to_string();
            if !n.starts_with("card") || n.contains('-') {
                continue;
            }
            let busy_p = ent.path().join("device/gpu_busy_percent");
            if let Ok(raw) = fs::read_to_string(&busy_p) {
                if let Ok(v) = raw.trim().parse::<f64>() {
                    let vram_used = fs::read_to_string(ent.path().join("device/mem_info_vram_used"))
                        .ok()
                        .and_then(|s| s.trim().parse::<u64>().ok());
                    let vram_tot = fs::read_to_string(ent.path().join("device/mem_info_vram_total"))
                        .ok()
                        .and_then(|s| s.trim().parse::<u64>().ok());
                    let extra = match (vram_used, vram_tot) {
                        (Some(u), Some(t)) if t > 0 => {
                            format!("VRAM: {} / {}", format_bytes(u), format_bytes(t))
                        }
                        _ => format!("{n} DRM"),
                    };
                    return (v.clamp(0.0, 100.0), extra);
                }
            }
        }
    }
    // 2. NVIDIA nvidia-smi
    if let Some(out) = cmd_output(
        "nvidia-smi",
        &[
            "--query-gpu=utilization.gpu,memory.used,memory.total,temperature.gpu",
            "--format=csv,noheader,nounits",
        ],
    ) {
        if let Some(line) = out.lines().next() {
            let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
            if let Some(pct) = parts.first().and_then(|s| s.parse::<f64>().ok()) {
                let extra = if parts.len() >= 4 {
                    format!("VRAM {} / {} MiB • {}°C", parts[1], parts[2], parts[3])
                } else {
                    "NVIDIA GPU".to_string()
                };
                return (pct.clamp(0.0, 100.0), extra);
            }
        }
    }
    // 3. Intel i915 frequency ratio fallback
    if let Ok(rd) = fs::read_dir("/sys/class/drm") {
        for ent in rd.flatten() {
            let n = ent.file_name().to_string_lossy().to_string();
            if !n.starts_with("card") || n.contains('-') {
                continue;
            }
            let cur = fs::read_to_string(ent.path().join("gt_cur_freq_mhz"))
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok());
            let max = fs::read_to_string(ent.path().join("gt_max_freq_mhz"))
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok());
            let min = fs::read_to_string(ent.path().join("gt_min_freq_mhz"))
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or(0.0);
            if let (Some(c), Some(m)) = (cur, max) {
                if m > min {
                    let pct = ((c - min) / (m - min) * 100.0).clamp(0.0, 100.0);
                    return (pct, format!("{c:.0} / {m:.0} MHz ({n})"));
                }
            }
        }
    }
    (0.0, "No hardware GPU utilization counter".to_string())
}

fn read_disk_sectors() -> (u64, u64) {
    let Ok(txt) = fs::read_to_string("/proc/diskstats") else {
        return (0, 0);
    };
    let mut read_sec = 0u64;
    let mut write_sec = 0u64;
    for line in txt.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 10 {
            continue;
        }
        let dev = p[2];
        // Physical whole block devices only (avoid double-counting partitions)
        let is_whole = (dev.starts_with("sd") && dev.len() == 3)
            || (dev.starts_with("vd") && dev.len() == 3)
            || (dev.starts_with("nvme") && !dev.contains('p'))
            || (dev.starts_with("mmcblk") && !dev.contains('p'));
        if is_whole {
            read_sec += p[5].parse::<u64>().unwrap_or(0);
            write_sec += p[9].parse::<u64>().unwrap_or(0);
        }
    }
    (read_sec, write_sec)
}

fn classify_net_iface(name: &str) -> &'static str {
    if name.starts_with("wl") || name.starts_with("wlan") {
        "Wi-Fi"
    } else if name.starts_with("en") || name.starts_with("eth") {
        "Ethernet"
    } else if name.starts_with("usb") || name.starts_with("ww") {
        "USB / Cellular"
    } else if name.starts_with("bnep") || name.starts_with("bt") {
        "Bluetooth"
    } else if name.starts_with("tun") || name.starts_with("wg") {
        "VPN"
    } else {
        "Virtual"
    }
}

fn read_net_bytes() -> HashMap<String, (u64, u64)> {
    let mut map = HashMap::new();
    let Ok(txt) = fs::read_to_string("/proc/net/dev") else {
        return map;
    };
    for line in txt.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let name = iface.trim();
        if name == "lo" {
            continue;
        }
        let nums: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if nums.len() >= 9 {
            map.insert(name.to_string(), (nums[0], nums[8]));
        }
    }
    map
}

fn detect_npu() -> (bool, String, String) {
    let accel_dir = Path::new("/sys/class/accel");
    if accel_dir.is_dir() {
        if let Ok(rd) = fs::read_dir(accel_dir) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                let uev = ent.path().join("device/uevent");
                let drv = fs::read_to_string(uev)
                    .ok()
                    .and_then(|txt| {
                        txt.lines()
                            .find_map(|l| l.strip_prefix("DRIVER=").map(|s| s.to_string()))
                    })
                    .unwrap_or_else(|| "accel".to_string());
                return (
                    true,
                    format!("Neural Processing Unit ({drv})"),
                    format!("Active on /dev/accel/{name}"),
                );
            }
        }
    }
    if Path::new("/dev/accel").is_dir() {
        if let Ok(mut rd) = fs::read_dir("/dev/accel") {
            if let Some(Ok(ent)) = rd.next() {
                let n = ent.file_name().to_string_lossy().to_string();
                return (
                    true,
                    "Hardware AI Accelerator".into(),
                    format!("Ready (/dev/accel/{n})"),
                );
            }
        }
    }
    (
        false,
        "No NPU Detected".into(),
        "No /dev/accel or /sys/class/accel device present".into(),
    )
}

fn sample_npu_util() -> f64 {
    if let Ok(rd) = fs::read_dir("/sys/class/accel") {
        for ent in rd.flatten() {
            for metric in ["device/npu_busy_percent", "device/busy_percent", "device/utilization"] {
                if let Ok(raw) = fs::read_to_string(ent.path().join(metric)) {
                    if let Ok(v) = raw.trim().parse::<f64>() {
                        return v.clamp(0.0, 100.0);
                    }
                }
            }
        }
    }
    0.0
}

fn load_uid_map() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    if let Ok(txt) = fs::read_to_string("/etc/passwd") {
        for line in txt.lines() {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() >= 3 {
                if let Ok(uid) = parts[2].parse::<u32>() {
                    map.insert(uid, parts[0].to_string());
                }
            }
        }
    }
    map
}

fn state_label(code: &str) -> &'static str {
    match code {
        "R" => "Running",
        "S" => "Sleeping",
        "D" => "Disk Sleep",
        "Z" => "Zombie",
        "T" | "t" => "Stopped",
        "I" => "Idle",
        _ => "Other",
    }
}

fn scan_processes(
    uid_map: &HashMap<u32, String>,
    prev_proc_ticks: &mut HashMap<u32, u64>,
    cpu_delta: u64,
    num_cpus: usize,
) -> Vec<ProcEntry> {
    let mut list = Vec::new();
    let mut next_ticks = HashMap::new();
    let Ok(rd) = fs::read_dir("/proc") else {
        return list;
    };
    for ent in rd.flatten() {
        let fname = ent.file_name().to_string_lossy().to_string();
        let Ok(pid) = fname.parse::<u32>() else {
            continue;
        };
        let pdir = ent.path();
        let Ok(stat_txt) = fs::read_to_string(pdir.join("stat")) else {
            continue;
        };
        let Some(lparen) = stat_txt.find('(') else {
            continue;
        };
        let Some(rparen) = stat_txt.rfind(')') else {
            continue;
        };
        let comm = stat_txt[lparen + 1..rparen].to_string();
        let rest: Vec<&str> = stat_txt[rparen + 2..].split_whitespace().collect();
        if rest.len() < 15 {
            continue;
        }
        let st_code = rest[0];
        let utime: u64 = rest[11].parse().unwrap_or(0);
        let stime: u64 = rest[12].parse().unwrap_or(0);
        let proc_ticks = utime + stime;
        next_ticks.insert(pid, proc_ticks);

        let cpu_pct = if cpu_delta > 0 {
            if let Some(&old_t) = prev_proc_ticks.get(&pid) {
                let d = proc_ticks.saturating_sub(old_t);
                (d as f64 / cpu_delta as f64) * 100.0 * (num_cpus as f64)
            } else {
                0.0
            }
        } else {
            0.0
        };

        let mut uid = 0u32;
        let mut rss_kb = 0u64;
        if let Ok(status_txt) = fs::read_to_string(pdir.join("status")) {
            for line in status_txt.lines() {
                if let Some(v) = line.strip_prefix("Uid:") {
                    uid = v
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                } else if let Some(v) = line.strip_prefix("VmRSS:") {
                    rss_kb = v
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                }
            }
        }
        let user = uid_map
            .get(&uid)
            .cloned()
            .unwrap_or_else(|| uid.to_string());
        let cmdline = fs::read(pdir.join("cmdline"))
            .ok()
            .map(|b| {
                b.split(|&c| c == 0)
                    .filter(|s| !s.is_empty())
                    .map(|s| String::from_utf8_lossy(s).to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| comm.clone());

        list.push(ProcEntry {
            pid,
            name: comm,
            user,
            cpu_pct: cpu_pct.min(100.0 * num_cpus as f64),
            ram_mb: rss_kb as f64 / 1024.0,
            state: state_label(st_code).to_string(),
            cmdline,
        });
    }
    *prev_proc_ticks = next_ticks;
    list.sort_by(|a, b| {
        b.cpu_pct
            .partial_cmp(&a.cpu_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                b.ram_mb
                    .partial_cmp(&a.ram_mb)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    list
}

fn draw_live_graph(
    cr: &cairo::Context,
    w: f64,
    h: f64,
    title: &str,
    value_str: &str,
    subtitle: &str,
    series1: &VecDeque<f64>,
    series2: Option<&VecDeque<f64>>,
    max_val: f64,
    color1: (f64, f64, f64),
    color2: (f64, f64, f64),
) {
    if w < 40.0 || h < 40.0 {
        return;
    }
    // Glass chart panel background
    rounded_rect_path(cr, 0.5, 0.5, w - 1.0, h - 1.0, 8.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.30);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
    cr.set_line_width(1.0);
    let _ = cr.stroke();

    // Header text
    cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(12.5);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.94);
    cr.move_to(12.0, 20.0);
    let _ = cr.show_text(title);

    cr.set_source_rgba(color1.0, color1.1, color1.2, 0.98);
    if let Ok(ext) = cr.text_extents(value_str) {
        cr.move_to(w - 12.0 - ext.width(), 20.0);
        let _ = cr.show_text(value_str);
    }

    cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    cr.set_font_size(10.5);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.65);
    cr.move_to(12.0, 34.0);
    let _ = cr.show_text(subtitle);

    let gx = 10.0;
    let gy = 44.0;
    let gw = (w - 20.0).max(10.0);
    let gh = (h - 54.0).max(16.0);

    // Subtle horizontal grid lines
    cr.set_line_width(0.8);
    for i in 0..=4 {
        let y = gy + gh * (i as f64 / 4.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, if i == 4 { 0.18 } else { 0.08 });
        cr.move_to(gx, y);
        cr.line_to(gx + gw, y);
        let _ = cr.stroke();
    }

    let plot_series = |data: &VecDeque<f64>, col: (f64, f64, f64), fill_alpha: f64| {
        if data.len() < 2 {
            return;
        }
        let n = data.len();
        let denom = max_val.max(0.001);
        let step = gw / (n - 1) as f64;

        // Filled area
        if fill_alpha > 0.0 {
            cr.move_to(gx, gy + gh);
            for (i, &val) in data.iter().enumerate() {
                let x = gx + i as f64 * step;
                let y = gy + gh - (val / denom).clamp(0.0, 1.0) * gh;
                cr.line_to(x, y);
            }
            cr.line_to(gx + gw, gy + gh);
            cr.close_path();
            let grad = cairo::LinearGradient::new(0.0, gy, 0.0, gy + gh);
            grad.add_color_stop_rgba(0.0, col.0, col.1, col.2, fill_alpha);
            grad.add_color_stop_rgba(1.0, col.0, col.1, col.2, 0.02);
            let _ = cr.set_source(&grad);
            let _ = cr.fill();
        }

        // Stroke line
        for (i, &val) in data.iter().enumerate() {
            let x = gx + i as f64 * step;
            let y = gy + gh - (val / denom).clamp(0.0, 1.0) * gh;
            if i == 0 {
                cr.move_to(x, y);
            } else {
                cr.line_to(x, y);
            }
        }
        cr.set_source_rgba(col.0, col.1, col.2, 0.96);
        cr.set_line_width(2.0);
        let _ = cr.stroke();
    };

    if let Some(s2) = series2 {
        plot_series(s2, color2, 0.16);
    }
    plot_series(series1, color1, 0.32);
}

#[derive(Clone)]
struct StartupItem {
    filename: String,
    name: String,
    comment: String,
    exec: String,
    enabled: bool,
    source_path: PathBuf,
}

fn user_autostart_dir() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"));
    let dir = base.join("autostart");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn load_startup_apps() -> Vec<StartupItem> {
    let mut map: HashMap<String, StartupItem> = HashMap::new();
    for dir in [PathBuf::from("/etc/xdg/autostart"), user_autostart_dir()] {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let fname = ent.file_name().to_string_lossy().to_string();
            let Ok(txt) = fs::read_to_string(&p) else {
                continue;
            };
            let mut name = fname.trim_end_matches(".desktop").to_string();
            let mut comment = String::new();
            let mut exec = String::new();
            let mut hidden = false;
            let mut enabled_flag = true;
            for line in txt.lines() {
                if let Some(v) = line.strip_prefix("Name=") {
                    name = v.trim().to_string();
                } else if let Some(v) = line.strip_prefix("Comment=") {
                    comment = v.trim().to_string();
                } else if let Some(v) = line.strip_prefix("Exec=") {
                    exec = v.trim().to_string();
                } else if let Some(v) = line.strip_prefix("Hidden=") {
                    hidden = v.trim().eq_ignore_ascii_case("true");
                } else if let Some(v) = line.strip_prefix("X-GNOME-Autostart-enabled=") {
                    enabled_flag = !v.trim().eq_ignore_ascii_case("false");
                }
            }
            map.insert(
                fname.clone(),
                StartupItem {
                    filename: fname,
                    name,
                    comment,
                    exec,
                    enabled: !hidden && enabled_flag,
                    source_path: p,
                },
            );
        }
    }
    let mut items: Vec<StartupItem> = map.into_values().collect();
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    items
}

fn set_startup_enabled(item: &StartupItem, enabled: bool) {
    let dst = user_autostart_dir().join(&item.filename);
    let mut content = fs::read_to_string(&dst)
        .or_else(|_| fs::read_to_string(&item.source_path))
        .unwrap_or_else(|_| {
            format!(
                "[Desktop Entry]\nType=Application\nName={}\nExec={}\n",
                item.name, item.exec
            )
        });
    let mut lines: Vec<String> = content
        .lines()
        .filter(|l| {
            !l.starts_with("Hidden=") && !l.starts_with("X-GNOME-Autostart-enabled=")
        })
        .map(|l| l.to_string())
        .collect();
    lines.push(format!("Hidden={}", if enabled { "false" } else { "true" }));
    lines.push(format!(
        "X-GNOME-Autostart-enabled={}",
        if enabled { "true" } else { "false" }
    ));
    content = format!("{}\n", lines.join("\n"));
    let _ = fs::write(&dst, content);
}

struct TaskMgrState {
    win: Rc<MuaWindow>,
    telemetry: RefCell<PerfTelemetry>,
    prev_cpu: RefCell<CpuRaw>,
    prev_disk: RefCell<(u64, u64)>,
    prev_net: RefCell<HashMap<String, (u64, u64)>>,
    last_sample: RefCell<Instant>,

    uid_map: HashMap<u32, String>,
    prev_proc_ticks: RefCell<HashMap<u32, u64>>,
    prev_proc_cpu: RefCell<CpuRaw>,
    processes: RefCell<Vec<ProcEntry>>,
    proc_query: RefCell<String>,
    only_my_procs: Cell<bool>,
    current_user: String,

    proc_store: gtk::ListStore,
    proc_tree: gtk::TreeView,
    proc_summary: gtk::Label,
    net_ifaces_lbl: gtk::Label,
    perf_areas: Vec<gtk::DrawingArea>,
    startup_box: gtk::Box,
    active_menu: RefCell<Option<gtk::Menu>>,
}

impl TaskMgrState {
    fn sample_performance(&self) {
        let now = Instant::now();
        let dt = now
            .duration_since(*self.last_sample.borrow())
            .as_secs_f64()
            .max(0.2);
        *self.last_sample.borrow_mut() = now;

        // CPU
        let cur_cpu = read_cpu_raw();
        let prev_cpu = self.prev_cpu.borrow().clone();
        let total_d = cur_cpu.total.saturating_sub(prev_cpu.total);
        let idle_d = cur_cpu.idle.saturating_sub(prev_cpu.idle);
        let cpu_pct = if total_d > 0 {
            ((total_d.saturating_sub(idle_d)) as f64 / total_d as f64 * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        *self.prev_cpu.borrow_mut() = cur_cpu;

        let load_avg = fs::read_to_string("/proc/loadavg")
            .ok()
            .map(|s| s.split_whitespace().take(3).collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|| "—".into());

        // Memory & Swap
        let (mem_pct, mem_u, mem_t, swap_pct, swap_u, swap_t) = read_meminfo();

        // GPU
        let (gpu_pct, gpu_extra) = sample_gpu();

        // Disk I/O (512-byte sectors)
        let (r_sec, w_sec) = read_disk_sectors();
        let (pr, pw) = *self.prev_disk.borrow();
        let r_mbs = (r_sec.saturating_sub(pr) as f64 * 512.0) / (1024.0 * 1024.0) / dt;
        let w_mbs = (w_sec.saturating_sub(pw) as f64 * 512.0) / (1024.0 * 1024.0) / dt;
        *self.prev_disk.borrow_mut() = (r_sec, w_sec);

        // Network per interface
        let cur_net = read_net_bytes();
        let prev_net = self.prev_net.borrow().clone();
        let mut total_rx_kbs = 0.0;
        let mut total_tx_kbs = 0.0;
        let mut ifaces = Vec::new();
        for (name, &(rx, tx)) in &cur_net {
            let (prx, ptx) = prev_net.get(name).copied().unwrap_or((rx, tx));
            let rx_kbs = (rx.saturating_sub(prx) as f64) / 1024.0 / dt;
            let tx_kbs = (tx.saturating_sub(ptx) as f64) / 1024.0 / dt;
            total_rx_kbs += rx_kbs;
            total_tx_kbs += tx_kbs;
            ifaces.push(NetIfaceRate {
                name: name.clone(),
                kind: classify_net_iface(name),
                rx_kbs,
                tx_kbs,
            });
        }
        ifaces.sort_by(|a, b| a.name.cmp(&b.name));
        *self.prev_net.borrow_mut() = cur_net;

        // NPU
        let npu_pct = sample_npu_util();

        let iface_summary = if ifaces.is_empty() {
            "No active network interfaces".to_string()
        } else {
            ifaces
                .iter()
                .map(|i| {
                    format!(
                        "{} ({}): ↓{:.1} KB/s  ↑{:.1} KB/s",
                        i.name, i.kind, i.rx_kbs, i.tx_kbs
                    )
                })
                .collect::<Vec<_>>()
                .join("   •   ")
        };
        self.net_ifaces_lbl.set_text(&iface_summary);

        {
            let mut t = self.telemetry.borrow_mut();
            PerfTelemetry::push_sample(&mut t.cpu_hist, cpu_pct);
            t.load_avg = load_avg;
            PerfTelemetry::push_sample(&mut t.mem_hist, mem_pct);
            PerfTelemetry::push_sample(&mut t.swap_hist, swap_pct);
            t.mem_used_gb = mem_u;
            t.mem_total_gb = mem_t;
            t.swap_used_gb = swap_u;
            t.swap_total_gb = swap_t;
            PerfTelemetry::push_sample(&mut t.gpu_hist, gpu_pct);
            t.gpu_extra = gpu_extra;
            PerfTelemetry::push_sample(&mut t.disk_read_hist, r_mbs);
            PerfTelemetry::push_sample(&mut t.disk_write_hist, w_mbs);
            t.disk_read_mbs = r_mbs;
            t.disk_write_mbs = w_mbs;
            PerfTelemetry::push_sample(&mut t.net_rx_hist, total_rx_kbs);
            PerfTelemetry::push_sample(&mut t.net_tx_hist, total_tx_kbs);
            t.net_ifaces = ifaces;
            PerfTelemetry::push_sample(&mut t.npu_hist, npu_pct);
        }

        for area in &self.perf_areas {
            area.queue_draw();
        }
    }

    fn refresh_processes(&self) {
        let cur_cpu = read_cpu_raw();
        let prev = self.prev_proc_cpu.borrow().clone();
        let delta = cur_cpu.total.saturating_sub(prev.total);
        *self.prev_proc_cpu.borrow_mut() = cur_cpu;

        let cores = self.telemetry.borrow().cpu_cores;
        let procs = scan_processes(
            &self.uid_map,
            &mut self.prev_proc_ticks.borrow_mut(),
            delta,
            cores,
        );
        *self.processes.borrow_mut() = procs;
        self.render_processes();
    }

    fn render_processes(&self) {
        let selected_pid = self.selected_pid();
        let q = self.proc_query.borrow().to_lowercase();
        let only_me = self.only_my_procs.get();
        let all = self.processes.borrow();

        self.proc_store.clear();
        let mut shown = 0usize;
        let mut total_ram = 0.0f64;
        let mut select_iter = None;

        for p in all.iter() {
            if only_me && p.user != self.current_user {
                continue;
            }
            if !q.is_empty()
                && !p.name.to_lowercase().contains(&q)
                && !p.pid.to_string().contains(&q)
                && !p.user.to_lowercase().contains(&q)
            {
                continue;
            }
            shown += 1;
            total_ram += p.ram_mb;
            let cpu_s = format!("{:.1}%", p.cpu_pct);
            let ram_s = format!("{:.1} MB", p.ram_mb);
            let iter = self.proc_store.insert_with_values(
                None,
                &[
                    (0, &p.name),
                    (1, &p.pid),
                    (2, &p.user),
                    (3, &cpu_s),
                    (4, &ram_s),
                    (5, &p.state),
                ],
            );
            if selected_pid == Some(p.pid) {
                select_iter = Some(iter);
            }
        }
        if let Some(it) = select_iter {
            self.proc_tree.selection().select_iter(&it);
        }
        let cpu_now = self
            .telemetry
            .borrow()
            .cpu_hist
            .back()
            .copied()
            .unwrap_or(0.0);
        self.proc_summary.set_text(&format!(
            "Showing {} of {} processes  •  CPU: {:.1}%  •  Visible RSS: {:.0} MB",
            shown,
            all.len(),
            cpu_now,
            total_ram
        ));
    }

    fn selected_pid(&self) -> Option<u32> {
        let (model, iter) = self.proc_tree.selection().selected()?;
        model.value(&iter, 1).get::<u32>().ok()
    }

    fn signal_selected(&self, sig: &str, label: &str) {
        let Some(pid) = self.selected_pid() else {
            self.win.show_toast("Select a process first", 2000);
            return;
        };
        let pstr = pid.to_string();
        match Command::new("kill").args([sig, &pstr]).status() {
            Ok(s) if s.success() => {
                self.win
                    .show_toast(&format!("Sent {label} to PID {pid}"), 2200);
                self.refresh_processes();
            }
            _ => self.win.show_toast(
                &format!("Failed to send {label} to PID {pid} (permission denied?)"),
                3000,
            ),
        }
    }

    fn show_selected_details(&self) {
        let Some(pid) = self.selected_pid() else {
            self.win.show_toast("Select a process first", 2000);
            return;
        };
        let procs = self.processes.borrow();
        let Some(p) = procs.iter().find(|e| e.pid == pid) else {
            return;
        };
        let exe = fs::read_link(format!("/proc/{pid}/exe"))
            .map(|x| x.to_string_lossy().to_string())
            .unwrap_or_else(|_| "N/A".into());
        let fd_cnt = fs::read_dir(format!("/proc/{pid}/fd"))
            .map(|rd| rd.count())
            .unwrap_or(0);
        let msg = format!(
            "PID: {}\nUser: {}\nState: {}\nCPU: {:.1}%\nMemory (RSS): {:.1} MB\nOpen File Descriptors: {}\nExecutable: {}\nCommand Line: {}",
            p.pid, p.user, p.state, p.cpu_pct, p.ram_mb, fd_cnt, exe, p.cmdline
        );
        show_mua_dialog(
            &self.win.window,
            &self.win.chameleon,
            &format!("Process Details — {}", p.name),
            &msg,
        );
    }

    fn rebuild_startup(self: &Rc<Self>) {
        for ch in self.startup_box.children() {
            self.startup_box.remove(&ch);
        }
        let items = load_startup_apps();
        if items.is_empty() {
            let l = gtk::Label::new(Some("No autostart entries found."));
            l.style_context().add_class("mua-dim");
            self.startup_box.pack_start(&l, false, false, 8);
        } else {
            for item in items {
                let sub = if item.comment.is_empty() {
                    item.exec.clone()
                } else {
                    format!("{}  —  {}", item.comment, item.exec)
                };
                let win_c = self.win.clone();
                let item_c = item.clone();
                let row = mua_switch_row(&item.name, &sub, item.enabled, move |active| {
                    set_startup_enabled(&item_c, active);
                    win_c.show_toast(
                        &format!(
                            "{} startup for {}",
                            if active { "Enabled" } else { "Disabled" },
                            item_c.name
                        ),
                        2000,
                    );
                });
                let card = MuaGlassCard::new(4);
                card.widget.pack_start(&row, false, false, 2);
                self.startup_box.pack_start(&card.widget, false, false, 4);
            }
        }
        self.startup_box.show_all();
    }

    fn popup_proc_menu(self: &Rc<Self>, ev: &gdk::EventButton) {
        let st1 = self.clone();
        let st2 = self.clone();
        let st3 = self.clone();
        let st4 = self.clone();
        let st5 = self.clone();
        let menu = build_context_menu(vec![
            Some((
                "Terminate (SIGTERM)".into(),
                Box::new(move || st1.signal_selected("-TERM", "SIGTERM")),
            )),
            Some((
                "Force Kill (SIGKILL)".into(),
                Box::new(move || st2.signal_selected("-KILL", "SIGKILL")),
            )),
            None,
            Some((
                "Stop Process (SIGSTOP)".into(),
                Box::new(move || st3.signal_selected("-STOP", "SIGSTOP")),
            )),
            Some((
                "Continue Process (SIGCONT)".into(),
                Box::new(move || st4.signal_selected("-CONT", "SIGCONT")),
            )),
            None,
            Some((
                "Process Details…".into(),
                Box::new(move || st5.show_selected_details()),
            )),
        ]);
        menu.popup_at_pointer(Some(ev));
        *self.active_menu.borrow_mut() = Some(menu);
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.TaskManager");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Task Manager", 1080, 700, 10.0));
        win.set_icon_name("org.gnome.SystemMonitor");

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        win.content_area.pack_start(&stack, true, true, 0);

        // ======================== LENS 1: PROCESSES ========================
        let proc_vb = gtk::Box::new(gtk::Orientation::Vertical, 8);
        proc_vb.set_border_width(12);

        let proc_top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let btn_my_procs = gtk::ToggleButton::with_label("My Processes");
        btn_my_procs.style_context().add_class("mua-btn");
        let btn_term = gtk::Button::with_label("Terminate");
        btn_term.style_context().add_class("mua-btn");
        let btn_kill = gtk::Button::with_label("Force Kill");
        btn_kill.style_context().add_class("mua-btn");
        btn_kill.style_context().add_class("mua-btn-accent");

        let proc_store = gtk::ListStore::new(&[
            String::static_type(),
            u32::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
        ]);
        let proc_tree = gtk::TreeView::with_model(&proc_store);
        proc_tree.set_headers_visible(true);
        for (title, col_id, expand, min_w) in [
            ("Process Name", 0, true, 220),
            ("PID", 1, false, 78),
            ("User", 2, false, 110),
            ("CPU %", 3, false, 82),
            ("Memory", 4, false, 100),
            ("State", 5, false, 95),
        ] {
            let col = gtk::TreeViewColumn::new();
            col.set_title(title);
            col.set_expand(expand);
            col.set_min_width(min_w);
            col.set_resizable(true);
            let cell = gtk::CellRendererText::new();
            cell.set_ellipsize(pango::EllipsizeMode::End);
            TreeViewColumnExt::pack_start(&col, &cell, true);
            TreeViewColumnExt::add_attribute(&col, &cell, "text", col_id);
            proc_tree.append_column(&col);
        }

        let proc_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        proc_sc.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        proc_sc.add(&proc_tree);

        let proc_summary = gtk::Label::new(Some("Scanning /proc…"));
        proc_summary.set_xalign(0.0);
        proc_summary.style_context().add_class("mua-dim");

        // ======================== LENS 2: PERFORMANCE (6 CAIRO GRAPHS) ========================
        let perf_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        perf_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let perf_vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
        perf_vb.set_border_width(12);

        let grid = gtk::Grid::new();
        grid.set_row_spacing(10);
        grid.set_column_spacing(10);
        grid.set_row_homogeneous(true);
        grid.set_column_homogeneous(true);

        let area_cpu = gtk::DrawingArea::new();
        let area_mem = gtk::DrawingArea::new();
        let area_gpu = gtk::DrawingArea::new();
        let area_disk = gtk::DrawingArea::new();
        let area_net = gtk::DrawingArea::new();
        let area_npu = gtk::DrawingArea::new();
        for a in [
            &area_cpu, &area_mem, &area_gpu, &area_disk, &area_net, &area_npu,
        ] {
            a.set_size_request(300, 170);
            a.set_hexpand(true);
            a.set_vexpand(true);
        }
        grid.attach(&area_cpu, 0, 0, 1, 1);
        grid.attach(&area_mem, 1, 0, 1, 1);
        grid.attach(&area_gpu, 0, 1, 1, 1);
        grid.attach(&area_disk, 1, 1, 1, 1);
        grid.attach(&area_net, 0, 2, 1, 1);
        grid.attach(&area_npu, 1, 2, 1, 1);
        perf_vb.pack_start(&grid, true, true, 0);

        let net_card = MuaGlassCard::new(4);
        net_card.widget.pack_start(
            &mua_section_header("Network Interfaces", Some("network-transmit-receive-symbolic")),
            false,
            false,
            0,
        );
        let net_ifaces_lbl = gtk::Label::new(Some("Sampling network interfaces…"));
        net_ifaces_lbl.set_xalign(0.0);
        net_ifaces_lbl.set_line_wrap(true);
        net_ifaces_lbl.style_context().add_class("mua-dim");
        net_card.widget.pack_start(&net_ifaces_lbl, false, false, 2);
        perf_vb.pack_start(&net_card.widget, false, false, 0);
        perf_sc.add(&perf_vb);

        // ======================== LENS 3: STARTUP ========================
        let start_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        start_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let start_wrap = gtk::Box::new(gtk::Orientation::Vertical, 8);
        start_wrap.set_border_width(14);
        start_wrap.pack_start(
            &mua_section_header("Startup Applications", Some("system-run-symbolic")),
            false,
            false,
            4,
        );
        let startup_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        start_wrap.pack_start(&startup_box, true, true, 0);
        start_sc.add(&start_wrap);

        let perf_areas = vec![
            area_cpu.clone(),
            area_mem.clone(),
            area_gpu.clone(),
            area_disk.clone(),
            area_net.clone(),
            area_npu.clone(),
        ];

        let state = Rc::new(TaskMgrState {
            win: win.clone(),
            telemetry: RefCell::new(PerfTelemetry::new()),
            prev_cpu: RefCell::new(read_cpu_raw()),
            prev_disk: RefCell::new(read_disk_sectors()),
            prev_net: RefCell::new(read_net_bytes()),
            last_sample: RefCell::new(Instant::now()),
            uid_map: load_uid_map(),
            prev_proc_ticks: RefCell::new(HashMap::new()),
            prev_proc_cpu: RefCell::new(read_cpu_raw()),
            processes: RefCell::new(Vec::new()),
            proc_query: RefCell::new(String::new()),
            only_my_procs: Cell::new(false),
            current_user: std::env::var("USER").unwrap_or_default(),
            proc_store,
            proc_tree: proc_tree.clone(),
            proc_summary: proc_summary.clone(),
            net_ifaces_lbl,
            perf_areas,
            startup_box,
            active_menu: RefCell::new(None),
        });

        // Finish Processes top bar
        let proc_search = {
            let st = state.clone();
            mua_search_bar("Filter by process name, PID, or user…", move |q| {
                *st.proc_query.borrow_mut() = q.trim().to_string();
                st.render_processes();
            })
        };
        proc_top.pack_start(&proc_search, true, true, 0);
        proc_top.pack_start(&btn_my_procs, false, false, 0);
        proc_top.pack_start(&btn_term, false, false, 0);
        proc_top.pack_start(&btn_kill, false, false, 0);
        proc_vb.pack_start(&proc_top, false, false, 0);
        proc_vb.pack_start(&proc_sc, true, true, 0);
        proc_vb.pack_start(&proc_summary, false, false, 0);

        stack.add_named(&proc_vb, "processes");
        stack.add_named(&perf_sc, "performance");
        stack.add_named(&start_sc, "startup");

        // Wire Cairo graph draw handlers
        {
            let st = state.clone();
            let ch = win.chameleon.clone();
            area_cpu.connect_draw(move |w, cr| {
                let a = w.allocation();
                let t = st.telemetry.borrow();
                let cur = t.cpu_hist.back().copied().unwrap_or(0.0);
                let acc = hex_to_rgb(&ch.accent_hex());
                draw_live_graph(
                    cr,
                    a.width() as f64,
                    a.height() as f64,
                    "CPU",
                    &format!("{cur:.1}%"),
                    &format!("{} ({} cores) • Load {}", t.cpu_model, t.cpu_cores, t.load_avg),
                    &t.cpu_hist,
                    None,
                    100.0,
                    acc,
                    acc,
                );
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            area_mem.connect_draw(move |w, cr| {
                let a = w.allocation();
                let t = st.telemetry.borrow();
                let cur = t.mem_hist.back().copied().unwrap_or(0.0);
                draw_live_graph(
                    cr,
                    a.width() as f64,
                    a.height() as f64,
                    "Memory & Swap",
                    &format!("{cur:.1}%"),
                    &format!(
                        "RAM {:.1}/{:.1} GB  •  Swap {:.1}/{:.1} GB",
                        t.mem_used_gb, t.mem_total_gb, t.swap_used_gb, t.swap_total_gb
                    ),
                    &t.mem_hist,
                    Some(&t.swap_hist),
                    100.0,
                    (0.24, 0.78, 0.96),
                    (0.95, 0.65, 0.25),
                );
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            area_gpu.connect_draw(move |w, cr| {
                let a = w.allocation();
                let t = st.telemetry.borrow();
                let cur = t.gpu_hist.back().copied().unwrap_or(0.0);
                draw_live_graph(
                    cr,
                    a.width() as f64,
                    a.height() as f64,
                    "GPU",
                    &format!("{cur:.0}%"),
                    &format!("{} • {}", t.gpu_name, t.gpu_extra),
                    &t.gpu_hist,
                    None,
                    100.0,
                    (0.45, 0.88, 0.45),
                    (0.45, 0.88, 0.45),
                );
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            area_disk.connect_draw(move |w, cr| {
                let a = w.allocation();
                let t = st.telemetry.borrow();
                let peak = t
                    .disk_read_hist
                    .iter()
                    .chain(t.disk_write_hist.iter())
                    .copied()
                    .fold(10.0_f64, f64::max);
                draw_live_graph(
                    cr,
                    a.width() as f64,
                    a.height() as f64,
                    "Disk I/O",
                    &format!("R {:.1} / W {:.1} MB/s", t.disk_read_mbs, t.disk_write_mbs),
                    &format!("Scale: 0 – {peak:.0} MB/s  (Green Read / Orange Write)"),
                    &t.disk_read_hist,
                    Some(&t.disk_write_hist),
                    peak,
                    (0.32, 0.85, 0.56),
                    (0.96, 0.56, 0.24),
                );
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            area_net.connect_draw(move |w, cr| {
                let a = w.allocation();
                let t = st.telemetry.borrow();
                let rx = t.net_rx_hist.back().copied().unwrap_or(0.0);
                let tx = t.net_tx_hist.back().copied().unwrap_or(0.0);
                let peak = t
                    .net_rx_hist
                    .iter()
                    .chain(t.net_tx_hist.iter())
                    .copied()
                    .fold(64.0_f64, f64::max);
                draw_live_graph(
                    cr,
                    a.width() as f64,
                    a.height() as f64,
                    "Network",
                    &format!("↓{rx:.1} / ↑{tx:.1} KB/s"),
                    &format!("{} active interfaces  •  Scale 0 – {peak:.0} KB/s", t.net_ifaces.len()),
                    &t.net_rx_hist,
                    Some(&t.net_tx_hist),
                    peak,
                    (0.54, 0.68, 1.0),
                    (0.95, 0.44, 0.72),
                );
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            area_npu.connect_draw(move |w, cr| {
                let a = w.allocation();
                let t = st.telemetry.borrow();
                let cur = t.npu_hist.back().copied().unwrap_or(0.0);
                let val_str = if t.npu_present {
                    format!("{cur:.0}%")
                } else {
                    "Not Present".to_string()
                };
                draw_live_graph(
                    cr,
                    a.width() as f64,
                    a.height() as f64,
                    "NPU / AI Accelerator",
                    &val_str,
                    &format!("{} • {}", t.npu_name, t.npu_status),
                    &t.npu_hist,
                    None,
                    100.0,
                    (0.76, 0.48, 0.98),
                    (0.76, 0.48, 0.98),
                );
                glib::Propagation::Proceed
            });
        }

        // Wire process buttons & right-click menu
        {
            let st = state.clone();
            btn_my_procs.connect_toggled(move |b| {
                st.only_my_procs.set(b.is_active());
                st.render_processes();
            });
        }
        {
            let st = state.clone();
            btn_term.connect_clicked(move |_| st.signal_selected("-TERM", "SIGTERM"));
        }
        {
            let st = state.clone();
            btn_kill.connect_clicked(move |_| st.signal_selected("-KILL", "SIGKILL"));
        }
        {
            let st = state.clone();
            proc_tree.connect_button_press_event(move |tv, ev| {
                if ev.button() == 3 {
                    let (x, y) = ev.position();
                    if let Some((Some(tp), _, _, _)) = tv.path_at_pos(x as i32, y as i32) {
                        tv.selection().select_path(&tp);
                        st.popup_proc_menu(ev);
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
        }

        // Bottom MuaLensBar
        let st_stack = stack.clone();
        let st_for_lens = state.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("processes", "Processes", "view-list-symbolic"),
                ("performance", "Performance", "utilities-system-monitor-symbolic"),
                ("startup", "Startup", "system-run-symbolic"),
            ],
            move |lid| {
                st_stack.set_visible_child_name(lid);
                if lid == "startup" {
                    st_for_lens.rebuild_startup();
                }
            },
        );
        win.set_lens_bar(&lens_bar);
        lens_bar.select("performance");

        // Global Menu: _System, _Process, _View, _Help
        {
            let st_r = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_System",
                vec![
                    MuaMenuItem::action("_Refresh Now", "refresh", Some("F5"), move || {
                        st_r.sample_performance();
                        st_r.refresh_processes();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Ctrl>q"), move || w_q.close()),
                ],
            );

            let st_t = state.clone();
            let st_k = state.clone();
            let st_d = state.clone();
            win.add_menu(
                gtk_app,
                "_Process",
                vec![
                    MuaMenuItem::action("_Terminate (SIGTERM)", "term", Some("<Ctrl>e"), move || {
                        st_t.signal_selected("-TERM", "SIGTERM");
                    }),
                    MuaMenuItem::action("Force _Kill (SIGKILL)", "kill", Some("<Ctrl>k"), move || {
                        st_k.signal_selected("-KILL", "SIGKILL");
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("Process _Details…", "details", Some("<Alt>Return"), move || {
                        st_d.show_selected_details();
                    }),
                ],
            );

            let lb1 = lens_bar.clone();
            let lb2 = lens_bar.clone();
            let lb3 = lens_bar.clone();
            win.add_menu(
                gtk_app,
                "_View",
                vec![
                    MuaMenuItem::action("_Processes", "view-proc", Some("<Ctrl>1"), move || lb1.select("processes")),
                    MuaMenuItem::action("P_erformance", "view-perf", Some("<Ctrl>2"), move || lb2.select("performance")),
                    MuaMenuItem::action("_Startup", "view-start", Some("<Ctrl>3"), move || lb3.select("startup")),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Task Manager", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Task Manager (Unity 7.8 Rust MUA)",
                        "Native Rust System Monitor with 60-sample live Cairo graphs (CPU, Memory & Swap, GPU, Disk I/O, Network, NPU), /proc process control, and Startup manager.",
                    );
                })],
            );
        }

        // Initial load + 1s Performance timer + 2s Process timer
        state.sample_performance();
        state.refresh_processes();
        state.rebuild_startup();

        {
            let st_w = Rc::downgrade(&state);
            glib::timeout_add_local(Duration::from_secs(1), move || {
                if let Some(s) = st_w.upgrade() {
                    s.sample_performance();
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            });
        }
        {
            let st_w = Rc::downgrade(&state);
            glib::timeout_add_local(Duration::from_secs(2), move || {
                if let Some(s) = st_w.upgrade() {
                    s.refresh_processes();
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            });
        }

        win.show_all();
    })
}
