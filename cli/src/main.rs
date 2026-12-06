use std::env;
use std::fs;
use std::process::{Command, Stdio};

fn print_help() {
    println!("APEXON OS Developer CLI v0.1");
    println!("Usage: apexon <command>\n");
    println!("Commands:");
    println!("  info     Show OS, Kernel, CPU, Memory & Sysctl tuning status");
    println!("  fetch    Show a branded APEXON system summary");
    println!("  doctor   Audit developer toolchain (git, node, npm, rustc, docker)");
    println!("  ports    List active TCP/UDP listening ports");
    println!("  bench    Run quick CPU & Kernel boot-time benchmark");
    println!("  ui       Launch APEXON Control Center GUI");
}

fn cmd_info() {
    let os = fs::read_to_string("/etc/os-release")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("PRETTY_NAME="))
        .map(|l| {
            l.trim_start_matches("PRETTY_NAME=")
                .trim_matches('"')
                .to_string()
        })
        .unwrap_or_else(|| "APEXON OS".into());

    let kernel = fs::read_to_string("/proc/version")
        .unwrap_or_default()
        .split_whitespace()
        .nth(2)
        .unwrap_or("unknown")
        .to_string();

    let swap = fs::read_to_string("/proc/sys/vm/swappiness").unwrap_or_default();
    let bbr = fs::read_to_string("/proc/sys/net/ipv4/tcp_congestion_control").unwrap_or_default();

    println!("=== APEXON SYSTEM PROFILE ===");
    println!("OS          : {}", os);
    println!("Kernel      : {}", kernel);
    println!("Swappiness  : {}", swap.trim());
    println!("TCP Control : {}", bbr.trim());
}

fn read_trimmed(path: &str, fallback: &str) -> String {
    fs::read_to_string(path)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn cpu_model() -> String {
    fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|contents| {
            contents.lines().find_map(|line| {
                if line.starts_with("model name") || line.starts_with("Hardware") {
                    line.split_once(':')
                        .map(|(_, value)| value.trim())
                        .filter(|value| !value.is_empty())
                        .map(str::to_string)
                } else {
                    None
                }
            })
        })
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|count| format!("{} logical CPUs", count))
                .unwrap_or_else(|_| "Unknown CPU".to_string())
        })
}

fn memory_summary() -> String {
    let Ok(contents) = fs::read_to_string("/proc/meminfo") else {
        return "Unknown".to_string();
    };

    let value_kib = |name: &str| {
        contents
            .lines()
            .find(|line| line.starts_with(name))
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse::<u64>().ok())
    };
    let (Some(total), Some(available)) = (value_kib("MemTotal:"), value_kib("MemAvailable:"))
    else {
        return "Unknown".to_string();
    };
    let used = total.saturating_sub(available);
    format!(
        "{:.1} / {:.1} GiB",
        used as f64 / 1_048_576.0,
        total as f64 / 1_048_576.0
    )
}

fn uptime_summary() -> String {
    let seconds = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|contents| contents.split_whitespace().next()?.parse::<f64>().ok())
        .map(|seconds| seconds as u64);
    let Some(seconds) = seconds else {
        return "Unknown".to_string();
    };

    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    if days > 0 {
        format!("{}d {}h {}m", days, hours, minutes)
    } else if hours > 0 {
        format!("{}h {}m", hours, minutes)
    } else {
        format!("{}m", minutes)
    }
}

fn healthd_status() -> String {
    Command::new("systemctl")
        .args(["is-active", "apexon-healthd.service"])
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|status| !status.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

fn cmd_fetch() {
    let os = fs::read_to_string("/etc/os-release")
        .unwrap_or_default()
        .lines()
        .find(|line| line.starts_with("PRETTY_NAME="))
        .map(|line| {
            line.trim_start_matches("PRETTY_NAME=")
                .trim_matches('"')
                .to_string()
        })
        .unwrap_or_else(|| "APEXON OS".to_string());
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|value| value.trim().to_string())
        .unwrap_or_else(|_| "Unknown".to_string());
    let hostname = read_trimmed("/etc/hostname", "apexon");
    let user = env::var("USER").unwrap_or_else(|_| "user".to_string());
    let swappiness = read_trimmed("/proc/sys/vm/swappiness", "Unknown");
    let congestion = read_trimmed("/proc/sys/net/ipv4/tcp_congestion_control", "Unknown");
    let bbr = if congestion.eq_ignore_ascii_case("bbr") {
        "bbr (active)".to_string()
    } else {
        format!("{} (not active)", congestion)
    };

    let rows = [
        ("OS", os),
        ("Host", format!("{}@{}", user, hostname)),
        ("Kernel", kernel),
        ("Uptime", uptime_summary()),
        ("CPU", cpu_model()),
        ("Memory", memory_summary()),
        ("vm.swappiness", swappiness),
        ("TCP BBR", bbr),
        ("Health daemon", healthd_status()),
    ];
   const GREEN: &str = "\x1b[1;92m";
const RESET: &str = "\x1b[0m";

// (left, x, right) so the x can be colored separately
let logo: [(&str, &str, &str); 4] = [
    ("╭───╮ ┬───╮ ╭───╮ ", "╲ ╱", " ╭───╮ ┌───╮"),
    ("╭───┤ │   │ ├───┘ ", " ╳ ", " │   │ │   │"),
    ("╰───┘ ├───╯ ╰───╯ ", "╱ ╲", " ╰───╯ ╵   ╵"),
    ("      │           ", "   ", ""),
];

// Visible width (chars, not bytes, since these are Unicode)
let logo_width = logo
    .iter()
    .map(|(l, x, r)| l.chars().count() + x.chars().count() + r.chars().count())
    .max()
    .unwrap_or(0);

for index in 0..logo.len().max(rows.len()) {
    let art = logo.get(index).copied();
    let padding = art
        .map(|(l, x, r)| {
            logo_width.saturating_sub(l.chars().count() + x.chars().count() + r.chars().count())
        })
        .unwrap_or(logo_width);

    if let Some((label, value)) = rows.get(index) {
        if let Some((l, x, r)) = art {
            println!(
                "\x1b[1;36m{l}{GREEN}{x}{RESET}{r}{}{RESET}    \x1b[36m{:<14}\x1b[0m {}",
                " ".repeat(padding), label, value
            );
        } else {
            println!(
                "{}    \x1b[36m{:<14}\x1b[0m {}",
                " ".repeat(logo_width), label, value
            );
        }
    } else if let Some((l, x, r)) = art {
        println!("\x1b[1;36m{l}{GREEN}{x}{RESET}{r}{:padding$}", "");
    }
}
println!();
}

fn cmd_doctor() {
    println!("=== APEXON DEV TOOLCHAIN AUDIT ===");
    for tool in ["git", "rustc", "cargo", "node", "npm", "python3", "docker"] {
        let ok = Command::new("which")
            .arg(tool)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        println!("[{}] {}", if ok { " OK " } else { "MISS" }, tool);
    }
}

fn cmd_ports() {
    let out = Command::new("ss").args(["-tulnp"]).output();
    match out {
        Ok(o) => println!("{}", String::from_utf8_lossy(&o.stdout)),
        Err(e) => eprintln!("Failed to query ports: {}", e),
    }
}

fn cmd_bench() {
    println!("=== APEXON SYSTEM BENCHMARK ===");
    if let Ok(out) = Command::new("systemd-analyze").output() {
        println!("{}", String::from_utf8_lossy(&out.stdout).trim());
    }
    let start = std::time::Instant::now();
    let mut primes = 0u64;
    for n in 2..150_000u64 {
        let mut is_p = true;
        let mut d = 2;
        while d * d <= n {
            if n % d == 0 {
                is_p = false;
                break;
            }
            d += 1;
        }
        if is_p {
            primes += 1;
        }
    }
    println!(
        "CPU Prime Sieve (150k -> {} primes): {:?}",
        primes,
        start.elapsed()
    );
}

fn cmd_ui() {
    let _ = Command::new("apexon-center")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    println!("Launched APEXON Control Center.");
}

fn main() {
    let args: Vec<String> = env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("info") => cmd_info(),
        Some("fetch") => cmd_fetch(),
        Some("doctor") => cmd_doctor(),
        Some("ports") => cmd_ports(),
        Some("bench") => cmd_bench(),
        Some("ui") => cmd_ui(),
        _ => print_help(),
    }
}
