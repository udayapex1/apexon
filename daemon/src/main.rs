use std::fs;
use std::thread;
use std::time::Duration;

fn read_mem_usage_pct() -> Option<(u64, u64, u64)> {
    let meminfo = fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in meminfo.lines() {
        if line.starts_with("MemTotal:") {
            total_kb = line.split_whitespace().nth(1)?.parse().ok()?;
        } else if line.starts_with("MemAvailable:") {
            avail_kb = line.split_whitespace().nth(1)?.parse().ok()?;
        }
    }
    if total_kb == 0 {
        return None;
    }
    let used_kb = total_kb.saturating_sub(avail_kb);
    let pct = (used_kb * 100) / total_kb;
    Some((used_kb / 1024, total_kb / 1024, pct))
}

fn read_load_avg() -> String {
    fs::read_to_string("/proc/loadavg")
        .unwrap_or_default()
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() {
    println!("[apexon-healthd] Starting APEXON System Telemetry Daemon v0.1");
    loop {
        if let Some((used_mb, total_mb, pct)) = read_mem_usage_pct() {
            let load = read_load_avg();
            if pct >= 85 {
                eprintln!(
                    "[WARN] High memory pressure: {} MiB / {} MiB ({}%) | Load: {}",
                    used_mb, total_mb, pct, load
                );
            } else {
                println!(
                    "[INFO] Healthy | RAM: {} MiB / {} MiB ({}%) | Load: {}",
                    used_mb, total_mb, pct, load
                );
            }
        }
        thread::sleep(Duration::from_secs(30));
    }
}
