use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, Entry, HeaderBar,
    Image, InputPurpose, Label, Orientation, ProgressBar, ScrolledWindow, Stack,
    StackTransitionType, TextView,
};
use std::cell::Cell;
use std::fs;
use std::process::Command;
use std::rc::Rc;
use std::time::Instant;

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

struct SystemStats {
    os_name: String,
    kernel: String,
    cpu: String,
    uptime: String,
    used_mb: u64,
    total_mb: u64,
    mem_fraction: f64,
}

fn get_system_stats() -> SystemStats {
    let os_release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let os_name = os_release
        .lines()
        .find(|l| l.starts_with("PRETTY_NAME="))
        .map(|l| l.trim_start_matches("PRETTY_NAME=").trim_matches('"'))
        .unwrap_or("APEXON 0.1")
        .to_string();

    let kernel = fs::read_to_string("/proc/version")
        .unwrap_or_default()
        .split_whitespace()
        .nth(2)
        .unwrap_or("unknown")
        .to_string();

    let cpu = fs::read_to_string("/proc/cpuinfo")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("model name"))
        .and_then(|l| l.split(':').nth(1))
        .unwrap_or("Unknown CPU")
        .trim()
        .to_string();

    let uptime_secs: u64 = fs::read_to_string("/proc/uptime")
        .unwrap_or_default()
        .split_whitespace()
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .map(|f| f as u64)
        .unwrap_or(0);
    let hours = uptime_secs / 3600;
    let mins = (uptime_secs % 3600) / 60;
    let uptime = format!("{}h {}m", hours, mins);

    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in meminfo.lines() {
        if line.starts_with("MemTotal:") {
            total_kb = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if line.starts_with("MemAvailable:") {
            avail_kb = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        }
    }
    let used_mb = total_kb.saturating_sub(avail_kb) / 1024;
    let total_mb = total_kb / 1024;
    let mem_fraction = if total_mb > 0 {
        (used_mb as f64 / total_mb as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };

    SystemStats { os_name, kernel, cpu, uptime, used_mb, total_mb, mem_fraction }
}

#[derive(Clone, Copy)]
enum Status {
    Ok,
    Warn,
    Bad,
    Idle,
}

impl Status {
    fn css(self) -> &'static str {
        match self {
            Status::Ok => "dot-ok",
            Status::Warn => "dot-warn",
            Status::Bad => "dot-bad",
            Status::Idle => "dot-idle",
        }
    }
}

struct Row {
    name: String,
    detail: String,
    status: Status,
}

fn check_toolchain() -> Vec<Row> {
    let tools = [
        ("git", "--version"),
        ("node", "-v"),
        ("npm", "-v"),
        ("rustc", "--version"),
        ("cargo", "--version"),
        ("code", "--version"),
        ("zsh", "--version"),
        ("starship", "--version"),
    ];
    tools
        .into_iter()
        .map(|(bin, flag)| match Command::new(bin).arg(flag).output() {
            Ok(res) if res.status.success() => {
                let raw = String::from_utf8_lossy(&res.stdout);
                let ver = raw.lines().next().unwrap_or("installed").trim().to_string();
                Row { name: bin.to_string(), detail: ver, status: Status::Ok }
            }
            _ => Row { name: bin.to_string(), detail: "Not installed".into(), status: Status::Warn },
        })
        .collect()
}

fn check_services() -> Vec<Row> {
    ["docker", "postgresql", "redis-server", "ssh", "NetworkManager"]
        .into_iter()
        .map(|svc| {
            let state = Command::new("systemctl")
                .args(["is-active", svc])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|_| "unknown".into());
            let status = match state.as_str() {
                "active" => Status::Ok,
                "failed" => Status::Bad,
                _ => Status::Idle,
            };
            let detail = if state.is_empty() { "unknown".to_string() } else { state };
            Row { name: svc.to_string(), detail, status }
        })
        .collect()
}

fn get_ports() -> String {
    match Command::new("ss").args(["-tulnp"]).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
        Err(e) => format!("Error querying ports: {}", e),
    }
}

fn kill_port(port: &str) -> String {
    let clean_port = port.trim();
    if clean_port.is_empty() || !clean_port.chars().all(|c| c.is_ascii_digit()) {
        return "Invalid port number. Enter digits only (e.g., 3000).".into();
    }
    match Command::new("fuser")
        .args(["-k", &format!("{}/tcp", clean_port)])
        .output()
    {
        Ok(o) if o.status.success() => format!("Killed process listening on TCP port {}.", clean_port),
        Ok(_) => format!("No active user process found on TCP port {}.", clean_port),
        Err(e) => format!("Failed to execute fuser: {}", e),
    }
}

/// Returns (primes found, elapsed milliseconds).
fn run_benchmark() -> (usize, f64) {
    let start = Instant::now();
    let n = 2_000_000usize;
    let mut is_prime = vec![true; n + 1];
    is_prime[0] = false;
    is_prime[1] = false;
    let mut i = 2;
    while i * i <= n {
        if is_prime[i] {
            let mut j = i * i;
            while j <= n {
                is_prime[j] = false;
                j += i;
            }
        }
        i += 1;
    }
    let count = is_prime.into_iter().filter(|&p| p).count();
    (count, start.elapsed().as_secs_f64() * 1000.0)
}

// ---------------------------------------------------------------------------
// Widget helpers
// ---------------------------------------------------------------------------

fn page_header(title: &str, sub: &str) -> GtkBox {
    let head = GtkBox::new(Orientation::Vertical, 4);
    head.add_css_class("page-head");

    let t = Label::new(Some(title));
    t.add_css_class("page-title");
    t.set_xalign(0.0);

    let s = Label::new(Some(sub));
    s.add_css_class("page-sub");
    s.set_xalign(0.0);
    s.set_wrap(true);

    head.append(&t);
    head.append(&s);
    head
}

/// Bottom bar: a muted summary on the left, one action on the right.
fn footer(summary: &Label, button: &Button) -> GtkBox {
    let bar = GtkBox::new(Orientation::Horizontal, 12);
    bar.add_css_class("footer");

    summary.add_css_class("note");
    summary.set_xalign(0.0);
    summary.set_hexpand(true);
    summary.set_wrap(true);

    button.set_valign(Align::Center);

    bar.append(summary);
    bar.append(button);
    bar
}

fn kv_row(key: &str) -> (GtkBox, Label) {
    let line = GtkBox::new(Orientation::Horizontal, 14);
    line.add_css_class("item-row");

    let k = Label::new(Some(key));
    k.add_css_class("row-key");
    k.set_xalign(0.0);
    k.set_width_chars(10);

    let v = Label::new(None);
    v.add_css_class("row-detail");
    v.set_xalign(0.0);
    v.set_hexpand(true);
    v.set_selectable(true);
    v.set_ellipsize(gtk4::pango::EllipsizeMode::End);

    line.append(&k);
    line.append(&v);
    (line, v)
}

fn make_list() -> (ScrolledWindow, GtkBox) {
    let list = GtkBox::new(Orientation::Vertical, 0);
    let scroll = ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&list));
    (scroll, list)
}

fn render_rows(list: &GtkBox, rows: &[Row]) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    for row in rows {
        let line = GtkBox::new(Orientation::Horizontal, 14);
        line.add_css_class("item-row");

        let dot = Label::new(Some("●"));
        dot.add_css_class("dot");
        dot.add_css_class(row.status.css());

        let name = Label::new(Some(&row.name));
        name.add_css_class("row-name");
        name.set_xalign(0.0);
        name.set_width_chars(16);

        let detail = Label::new(Some(&row.detail));
        detail.add_css_class("row-detail");
        detail.set_xalign(0.0);
        detail.set_hexpand(true);
        detail.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        line.append(&dot);
        line.append(&name);
        line.append(&detail);
        list.append(&line);
    }
}

fn make_output_view(initial_text: &str) -> (ScrolledWindow, TextView) {
    let tv = TextView::new();
    tv.set_editable(false);
    tv.set_cursor_visible(false);
    tv.set_monospace(true);
    tv.set_left_margin(14);
    tv.set_right_margin(14);
    tv.set_top_margin(12);
    tv.set_bottom_margin(12);
    tv.add_css_class("output-box");
    tv.buffer().set_text(initial_text);

    let scroll = ScrolledWindow::new();
    scroll.add_css_class("output-frame");
    scroll.set_vexpand(true);
    scroll.set_child(Some(&tv));
    (scroll, tv)
}

#[derive(Clone)]
struct Overview {
    pct: Label,
    detail: Label,
    bar: ProgressBar,
    cpu_pct: Label,
    cpu_detail: Label,
    cpu_sample: Rc<Cell<Option<(u64, u64)>>>,
    os: Label,
    kernel: Label,
    cpu: Label,
    uptime: Label,
}

impl Overview {
    fn update(&self, s: &SystemStats) {
        self.pct.set_text(&format!("{:.0}%", s.mem_fraction * 100.0));
        self.detail.set_text(&format!("{:.1} / {:.1} GB", s.used_mb as f64 / 1024.0, s.total_mb as f64 / 1024.0));
        self.bar.set_fraction(s.mem_fraction);

        let (total, idle) = read_cpu_counters();
        if let Some((old_total, old_idle)) = self.cpu_sample.replace(Some((total, idle))) {
            let elapsed = total.saturating_sub(old_total);
            let idle_elapsed = idle.saturating_sub(old_idle);
            let usage = if elapsed > 0 { 1.0 - idle_elapsed as f64 / elapsed as f64 } else { 0.0 };
            self.cpu_pct.set_text(&format!("{:.0}%", (usage * 100.0).clamp(0.0, 100.0)));
        } else {
            self.cpu_pct.set_text("—");
        }
        let load = fs::read_to_string("/proc/loadavg").unwrap_or_default();
        let load = load.split_whitespace().take(3).collect::<Vec<_>>().join("  ");
        self.cpu_detail.set_text(&format!("Load average  {}", if load.is_empty() { "—" } else { &load }));

        for level in ["warn", "crit"] {
            self.bar.remove_css_class(level);
            self.pct.remove_css_class(level);
        }
        let level = if s.mem_fraction >= 0.9 {
            Some("crit")
        } else if s.mem_fraction >= 0.75 {
            Some("warn")
        } else {
            None
        };
        if let Some(l) = level {
            self.bar.add_css_class(l);
            self.pct.add_css_class(l);
        }

        self.os.set_text(&s.os_name);
        self.kernel.set_text(&s.kernel);
        self.cpu.set_text(&s.cpu);
        self.uptime.set_text(&s.uptime);
    }
}

fn read_cpu_counters() -> (u64, u64) {
    let line = fs::read_to_string("/proc/stat").unwrap_or_default();
    let values: Vec<u64> = line.lines().next().unwrap_or("").split_whitespace().skip(1)
        .filter_map(|v| v.parse().ok()).collect();
    let total = values.iter().sum();
    let idle = values.get(3).copied().unwrap_or(0) + values.get(4).copied().unwrap_or(0);
    (total, idle)
}

// ---------------------------------------------------------------------------
// UI
// ---------------------------------------------------------------------------

fn build_ui(app: &Application) {
    let provider = CssProvider::new();
    provider.load_from_data(include_str!("style.css"));
    gtk4::style_context_add_provider_for_display(
        &gtk4::gdk::Display::default().expect("Could not connect to display"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_USER,
    );

    // Native header bar keeps the window controls in the desktop title row.
    let header = HeaderBar::new();
    let window_title = Label::new(Some("Apexon Control Center"));
    window_title.add_css_class("window-title");
    header.set_title_widget(Some(&window_title));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Apexon Control Center")
        .default_width(1120)
        .default_height(720)
        .build();
    window.set_titlebar(Some(&header));

    let root = GtkBox::new(Orientation::Horizontal, 0);

    // ---- Sidebar ----
    let sidebar = GtkBox::new(Orientation::Vertical, 4);
    sidebar.add_css_class("sidebar");
    sidebar.set_width_request(220);

    let brand = Label::new(Some("Apexon"));
    brand.add_css_class("brand-title");
    brand.set_xalign(0.0);

    let brand_sub = Label::new(Some("Control Center · v0.2"));
    brand_sub.add_css_class("brand-sub");
    brand_sub.set_xalign(0.0);

    sidebar.append(&brand);
    sidebar.append(&brand_sub);

    let nav_caption = Label::new(Some("WORKSPACE"));
    nav_caption.add_css_class("nav-caption");
    nav_caption.set_xalign(0.0);
    sidebar.append(&nav_caption);

    // ---- Stack: the content panel ----
    let stack = Stack::new();
    stack.add_css_class("panel");
    stack.set_transition_type(StackTransitionType::Crossfade);
    stack.set_hexpand(true);
    stack.set_margin_bottom(16);
    stack.set_margin_end(16);

    // Page 1: Overview
    let page_overview = GtkBox::new(Orientation::Vertical, 16);
    let overview_head = GtkBox::new(Orientation::Horizontal, 12);
    overview_head.add_css_class("overview-head");
    let head_text = GtkBox::new(Orientation::Vertical, 4);
    let ov_title = Label::new(Some("Overview"));
    ov_title.add_css_class("page-title");
    ov_title.set_xalign(0.0);
    let ov_sub = Label::new(Some("System status and hardware summary"));
    ov_sub.add_css_class("page-sub");
    ov_sub.set_xalign(0.0);
    head_text.append(&ov_title);
    head_text.append(&ov_sub);
    head_text.set_hexpand(true);
    let updated_label = Label::new(Some("Updated just now"));
    updated_label.add_css_class("updated-label");
    let btn_refresh_ov = Button::new();
    btn_refresh_ov.add_css_class("btn-quiet");
    let refresh_content = GtkBox::new(Orientation::Horizontal, 6);
    let refresh_icon = Image::from_icon_name("view-refresh-symbolic");
    refresh_icon.set_pixel_size(14);
    refresh_content.append(&refresh_icon);
    refresh_content.append(&Label::new(Some("Refresh")));
    btn_refresh_ov.set_child(Some(&refresh_content));
    overview_head.append(&head_text);
    overview_head.append(&updated_label);
    overview_head.append(&btn_refresh_ov);
    page_overview.append(&overview_head);

    let pct = Label::new(None);
    pct.add_css_class("big-num");
    pct.set_xalign(0.0);

    let cap_title = Label::new(Some("Memory in use"));
    cap_title.add_css_class("caption-strong");
    cap_title.set_xalign(0.0);

    let mem_detail = Label::new(None);
    mem_detail.add_css_class("note");
    mem_detail.set_xalign(0.0);

    let caption = GtkBox::new(Orientation::Vertical, 2);
    caption.set_valign(Align::End);
    caption.append(&cap_title);
    caption.append(&mem_detail);

    let mem_top = GtkBox::new(Orientation::Horizontal, 18);
    mem_top.append(&pct);
    mem_top.append(&caption);

    let mem_bar = ProgressBar::new();
    mem_bar.add_css_class("mem");

    let mem_block = GtkBox::new(Orientation::Vertical, 6);
    mem_block.add_css_class("metric-card");
    mem_block.set_hexpand(true);
    mem_block.append(&mem_top);
    mem_block.append(&mem_bar);

    let cpu_pct = Label::new(Some("—"));
    cpu_pct.add_css_class("big-num");
    cpu_pct.set_xalign(0.0);
    let cpu_title = Label::new(Some("CPU utilization"));
    cpu_title.add_css_class("caption-strong");
    cpu_title.set_xalign(0.0);
    let cpu_detail = Label::new(Some("Load average  —"));
    cpu_detail.add_css_class("note");
    cpu_detail.set_xalign(0.0);
    let cpu_card = GtkBox::new(Orientation::Vertical, 5);
    cpu_card.add_css_class("metric-card");
    cpu_card.set_hexpand(true);
    cpu_card.append(&cpu_pct);
    cpu_card.append(&cpu_title);
    cpu_card.append(&cpu_detail);

    let metrics = GtkBox::new(Orientation::Horizontal, 12);
    metrics.add_css_class("metric-grid");
    metrics.append(&mem_block);
    metrics.append(&cpu_card);

    let (row_os, lbl_os) = kv_row("OS");
    let (row_kernel, lbl_kernel) = kv_row("Kernel");
    let (row_cpu, lbl_cpu) = kv_row("Processor");
    let (row_uptime, lbl_uptime) = kv_row("Uptime");
    let kv = GtkBox::new(Orientation::Vertical, 0);
    kv.append(&row_os);
    kv.append(&row_kernel);
    kv.append(&row_cpu);
    kv.append(&row_uptime);

    let overview = Overview {
        pct,
        detail: mem_detail,
        bar: mem_bar,
        cpu_pct,
        cpu_detail,
        cpu_sample: Rc::new(Cell::new(None)),
        os: lbl_os,
        kernel: lbl_kernel,
        cpu: lbl_cpu,
        uptime: lbl_uptime,
    };
    overview.update(&get_system_stats());

    {
        let ov = overview.clone();
        let updated = updated_label.clone();
        btn_refresh_ov.connect_clicked(move |_| {
            ov.update(&get_system_stats());
            updated.set_text("Updated just now");
        });
    }
    {
        let ov = overview.clone();
        let updated = updated_label.clone();
        gtk4::glib::timeout_add_seconds_local(2, move || {
            ov.update(&get_system_stats());
            updated.set_text("Updated just now");
            gtk4::glib::ControlFlow::Continue
        });
    }

    page_overview.append(&metrics);
    page_overview.append(&kv);
    stack.add_named(&page_overview, Some("overview"));

    // Page 2: Toolchain
    let page_dev = GtkBox::new(Orientation::Vertical, 18);
    page_dev.append(&page_header("Toolchain", "Developer tools found on your PATH."));
    let (scroll_dev, list_dev) = make_list();
    let sum_dev = Label::new(None);
    let btn_scan_dev = Button::with_label("Scan again");
    btn_scan_dev.add_css_class("btn-quiet");

    let scan_dev = {
        let list = list_dev.clone();
        let sum = sum_dev.clone();
        move || {
            let rows = check_toolchain();
            let ok = rows.iter().filter(|r| matches!(r.status, Status::Ok)).count();
            render_rows(&list, &rows);
            sum.set_text(&format!("{} of {} tools installed", ok, rows.len()));
        }
    };
    scan_dev();
    btn_scan_dev.connect_clicked(move |_| scan_dev());

    page_dev.append(&scroll_dev);
    page_dev.append(&footer(&sum_dev, &btn_scan_dev));
    stack.add_named(&page_dev, Some("toolchain"));

    // Page 3: Services
    let page_svc = GtkBox::new(Orientation::Vertical, 18);
    page_svc.append(&page_header("Services", "Background services managed by systemd."));
    let (scroll_svc, list_svc) = make_list();
    let sum_svc = Label::new(None);
    let btn_refresh_svc = Button::with_label("Refresh");
    btn_refresh_svc.add_css_class("btn-quiet");

    let scan_svc = {
        let list = list_svc.clone();
        let sum = sum_svc.clone();
        move || {
            let rows = check_services();
            let ok = rows.iter().filter(|r| matches!(r.status, Status::Ok)).count();
            render_rows(&list, &rows);
            sum.set_text(&format!("{} of {} services active", ok, rows.len()));
        }
    };
    scan_svc();
    btn_refresh_svc.connect_clicked(move |_| scan_svc());

    page_svc.append(&scroll_svc);
    page_svc.append(&footer(&sum_svc, &btn_refresh_svc));
    stack.add_named(&page_svc, Some("services"));

    // Page 4: Ports
    let page_ports = GtkBox::new(Orientation::Vertical, 18);
    page_ports.append(&page_header(
        "Ports",
        "Listening sockets. Free a port by killing the process that holds it.",
    ));

    let kill_bar = GtkBox::new(Orientation::Horizontal, 8);
    let port_entry = Entry::new();
    port_entry.set_placeholder_text(Some("Port number, e.g. 3000"));
    port_entry.set_input_purpose(InputPurpose::Digits);
    port_entry.set_max_length(5);
    port_entry.set_width_chars(22);
    let btn_kill = Button::with_label("Kill process");
    btn_kill.add_css_class("btn-danger");
    kill_bar.append(&port_entry);
    kill_bar.append(&btn_kill);

    let (scroll_ports, tv_ports) = make_output_view(&get_ports());
    let kill_msg = Label::new(None);
    let btn_refresh_ports = Button::with_label("Refresh");
    btn_refresh_ports.add_css_class("btn-quiet");

    {
        let tv = tv_ports.clone();
        btn_refresh_ports.connect_clicked(move |_| {
            tv.buffer().set_text(&get_ports());
        });
    }
    {
        let tv = tv_ports.clone();
        let entry = port_entry.clone();
        let msg_lbl = kill_msg.clone();
        btn_kill.connect_clicked(move |_| {
            msg_lbl.set_text(&kill_port(&entry.text()));
            tv.buffer().set_text(&get_ports());
        });
    }

    page_ports.append(&kill_bar);
    page_ports.append(&scroll_ports);
    page_ports.append(&footer(&kill_msg, &btn_refresh_ports));
    stack.add_named(&page_ports, Some("ports"));

    // Page 5: Benchmark
    let page_bench = GtkBox::new(Orientation::Vertical, 18);
    page_bench.append(&page_header(
        "Benchmark",
        "Single-thread prime sieve up to 2,000,000. Run it again to compare.",
    ));

    let bench_num = Label::new(Some("–"));
    bench_num.add_css_class("big-num");
    bench_num.set_xalign(0.0);
    let bench_unit = Label::new(Some("ms"));
    bench_unit.add_css_class("big-unit");
    bench_unit.set_valign(Align::End);
    let bench_row = GtkBox::new(Orientation::Horizontal, 10);
    bench_row.add_css_class("mem-block");
    bench_row.append(&bench_num);
    bench_row.append(&bench_unit);

    let bench_detail = Label::new(Some("No run yet."));
    bench_detail.add_css_class("row-detail");
    bench_detail.set_xalign(0.0);

    let spacer2 = GtkBox::new(Orientation::Vertical, 0);
    spacer2.set_vexpand(true);

    let best_lbl = Label::new(None);
    let btn_bench = Button::with_label("Run benchmark");
    btn_bench.add_css_class("btn-primary");

    let best: Rc<Cell<f64>> = Rc::new(Cell::new(f64::MAX));
    {
        let num = bench_num.clone();
        let detail = bench_detail.clone();
        let best_lbl = best_lbl.clone();
        let best = best.clone();
        btn_bench.connect_clicked(move |_| {
            let (primes, ms) = run_benchmark();
            if ms < best.get() {
                best.set(ms);
            }
            num.set_text(&format!("{:.1}", ms));
            detail.set_text(&format!("{} primes found", primes));
            best_lbl.set_text(&format!("Best this session: {:.1} ms", best.get()));
        });
    }

    page_bench.append(&bench_row);
    page_bench.append(&bench_detail);
    page_bench.append(&spacer2);
    page_bench.append(&footer(&best_lbl, &btn_bench));
    stack.add_named(&page_bench, Some("diagnostics"));

    // ---- Sidebar navigation with an active state ----
    let nav_items = [
        ("Overview", "overview", "view-grid-symbolic"),
        ("Toolchain", "toolchain", "applications-engineering-symbolic"),
        ("Services", "services", "system-run-symbolic"),
        ("Ports", "ports", "network-wired-symbolic"),
        ("Benchmark", "diagnostics", "utilities-system-monitor-symbolic"),
    ];

    let buttons: Vec<Button> = nav_items
        .iter()
        .map(|(label_text, _, icon_name)| {
            let btn = Button::new();
            btn.add_css_class("nav-btn");
            let content = GtkBox::new(Orientation::Horizontal, 10);
            let icon = Image::from_icon_name(icon_name);
            icon.set_pixel_size(16);
            icon.add_css_class("nav-icon");
            let label = Label::new(Some(label_text));
            label.set_xalign(0.0);
            label.set_hexpand(true);
            content.append(&icon);
            content.append(&label);
            btn.set_child(Some(&content));
            btn
        })
        .collect();
    buttons[0].add_css_class("active");

    for (btn, (_, page_name, _)) in buttons.iter().zip(nav_items.iter()) {
        let all = buttons.clone();
        let me = btn.clone();
        let stack_clone = stack.clone();
        let page_name = *page_name;
        btn.connect_clicked(move |_| {
            for b in &all {
                b.remove_css_class("active");
            }
            me.add_css_class("active");
            stack_clone.set_visible_child_name(page_name);
        });
        sidebar.append(btn);
    }

    let side_spacer = GtkBox::new(Orientation::Vertical, 0);
    side_spacer.set_vexpand(true);
    sidebar.append(&side_spacer);

    let system_state = GtkBox::new(Orientation::Horizontal, 8);
    system_state.add_css_class("system-state");
    let state_dot = Label::new(Some("●"));
    state_dot.add_css_class("dot");
    state_dot.add_css_class("dot-ok");
    let state_text = Label::new(Some("LOCAL SYSTEM"));
    state_text.add_css_class("state-label");
    system_state.append(&state_dot);
    system_state.append(&state_text);
    sidebar.append(&system_state);

    root.append(&sidebar);
    root.append(&stack);
    window.set_child(Some(&root));
    window.present();
}

fn main() {
    let app = Application::builder()
        .application_id("online.udayapex.apexon.center")
        .build();
    app.connect_activate(build_ui);
    app.run();
}
