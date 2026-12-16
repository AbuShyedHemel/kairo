// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::sparkline::{Scale, Sparkline};
pub use crate::views::widgets::clear_box;
use crate::views::widgets::{
    BigValue, Card, Level, card, meter, set_level_class, set_meter, set_text_if_changed,
    split_value_unit, stat_row,
};
use gtk4::pango::EllipsizeMode;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Grid, Label, LevelBar, Orientation, PolicyType, ScrolledWindow,
};
use kairo_core::config::{KairoConfig, TempUnit};
use kairo_core::metrics::{
    ListeningPort, ProcessInfo, TelemetrySnapshot, format_bytes, format_rate,
};
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const CPU_RGB: (f64, f64, f64) = (0.21, 0.52, 0.89);
const MEM_RGB: (f64, f64, f64) = (0.18, 0.76, 0.49);
const NET_RX_RGB: (f64, f64, f64) = (0.13, 0.66, 0.78);
const NET_TX_RGB: (f64, f64, f64) = (0.65, 0.38, 0.86);

/// Process list auto-refresh cadence while the System tab is visible.
const PROC_REFRESH: Duration = Duration::from_secs(3);
/// Listening ports change rarely and are more expensive to resolve (fd scan).
const PORTS_REFRESH: Duration = Duration::from_secs(15);

struct CoreRow {
    bar: LevelBar,
    pct: Label,
}

struct SensorRow {
    name: Label,
    value: Label,
}

struct VolumeRow {
    title: Label,
    detail: Label,
    used: Label,
    bar: LevelBar,
}

struct ProcRow {
    name: Label,
    pid: Label,
    cpu: Label,
    mem: Label,
    pid_cell: Rc<Cell<i32>>,
    name_cell: Rc<RefCell<String>>,
}

struct PortRow {
    proto: Label,
    addr: Label,
    owner: Label,
}

struct Widgets {
    cpu: Card,
    cpu_value: BigValue,
    cpu_spark: Sparkline,
    cpu_stats: Vec<Label>,
    cores_grid: Grid,
    cores: Vec<CoreRow>,

    mem: Card,
    mem_value: BigValue,
    mem_spark: Sparkline,
    mem_stats: Vec<Label>,
    swap_bar: LevelBar,
    swap_label: Label,

    temp: Card,
    temp_value: BigValue,
    temp_primary: Label,
    sensors_box: GtkBox,
    sensors: Vec<SensorRow>,

    net: Card,
    net_down: BigValue,
    net_up: BigValue,
    net_spark: Sparkline,
    net_stats: Vec<Label>,

    storage: Card,
    volumes_box: GtkBox,
    volumes: Vec<VolumeRow>,

    power: Card,
    power_value: BigValue,
    power_bar: LevelBar,
    power_stats: Vec<Label>,

    procs: Card,
    procs_grid: Grid,
    proc_rows: Vec<ProcRow>,
    ports: Card,
    ports_grid: Grid,
    port_rows: Vec<PortRow>,
}

#[derive(Clone)]
pub struct SystemTab {
    pub root: ScrolledWindow,
    client: KairoClient,
    toast: adw::ToastOverlay,
    w: Rc<RefCell<Widgets>>,
    last_timestamp: Rc<Cell<i64>>,
    last_procs: Rc<Cell<Option<Instant>>>,
    last_ports: Rc<Cell<Option<Instant>>>,
}

impl SystemTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .margin_top(18)
            .margin_bottom(24)
            .margin_start(20)
            .margin_end(20)
            .build();

        let grid = Grid::builder()
            .column_spacing(14)
            .row_spacing(14)
            .column_homogeneous(true)
            .build();

        // ── CPU ────────────────────────────────────────────────────────────────
        let cpu = card(
            "Processor",
            &["kairo-cpu-symbolic", "computer-symbolic"],
            "accent-blue",
        );
        let cpu_value = BigValue::new();
        let cpu_spark = Sparkline::with_series(&[CPU_RGB], Scale::Percent, 60, 64);
        let (cpu_stats_row, cpu_stats) = stat_row(&["Frequency", "Load 1 · 5 · 15m"]);
        let cores_grid = Grid::builder()
            .column_spacing(14)
            .row_spacing(6)
            .column_homogeneous(true)
            .build();
        cpu.root.append(&cpu_value.root);
        cpu.root.append(&cpu_spark.widget);
        cpu.root.append(&cpu_stats_row);
        cpu.root.append(&cores_grid);

        // ── Memory ─────────────────────────────────────────────────────────────
        let mem = card(
            "Memory",
            &["kairo-ram-symbolic", "drive-multidisk-symbolic"],
            "accent-green",
        );
        let mem_value = BigValue::new();
        let mem_spark = Sparkline::with_series(&[MEM_RGB], Scale::Percent, 60, 64);
        let (mem_stats_row, mem_stats) = stat_row(&["Used", "Available", "Cache"]);
        let swap_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(10)
            .build();
        let swap_key = Label::builder()
            .label("Swap")
            .css_classes(["kairo-stat-key"])
            .build();
        let swap_bar = meter();
        let swap_label = Label::builder()
            .css_classes(["kairo-stat-value", "numeric"])
            .build();
        swap_row.append(&swap_key);
        swap_row.append(&swap_bar);
        swap_row.append(&swap_label);
        mem.root.append(&mem_value.root);
        mem.root.append(&mem_spark.widget);
        mem.root.append(&mem_stats_row);
        mem.root.append(&swap_row);

        // ── Temperatures ───────────────────────────────────────────────────────
        let temp = card(
            "Temperatures & Fans",
            &["kairo-temp-symbolic", "weather-clear-symbolic"],
            "accent-orange",
        );
        let temp_value = BigValue::new();
        let temp_primary = Label::builder()
            .halign(Align::Start)
            .css_classes(["dim-label", "caption"])
            .build();
        let sensors_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .css_classes(["kairo-list"])
            .build();
        temp.root.append(&temp_value.root);
        temp.root.append(&temp_primary);
        temp.root.append(&sensors_box);

        // ── Network ────────────────────────────────────────────────────────────
        let net = card(
            "Network",
            &[
                "network-transmit-receive-symbolic",
                "network-wired-symbolic",
            ],
            "accent-teal",
        );
        let rates = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(24)
            .build();
        let (down_box, net_down) = labelled_rate("Download", "rx");
        let (up_box, net_up) = labelled_rate("Upload", "tx");
        rates.append(&down_box);
        rates.append(&up_box);
        let net_spark = Sparkline::with_series(
            &[NET_RX_RGB, NET_TX_RGB],
            Scale::Auto { floor: 4096.0 },
            60,
            64,
        );
        let (net_stats_row, net_stats) = stat_row(&["Local address", "Received", "Sent"]);
        net.root.append(&rates);
        net.root.append(&net_spark.widget);
        net.root.append(&net_stats_row);

        // ── Storage ────────────────────────────────────────────────────────────
        let storage = card(
            "Storage",
            &["kairo-disk-symbolic", "drive-harddisk-symbolic"],
            "accent-yellow",
        );
        let volumes_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12)
            .build();
        storage.root.append(&volumes_box);

        // ── Power ──────────────────────────────────────────────────────────────
        let power = card(
            "Power",
            &["kairo-battery-symbolic", "battery-full-charged-symbolic"],
            "accent-purple",
        );
        let power_value = BigValue::new();
        let power_bar = meter();
        let (power_stats_row, power_stats) = stat_row(&["Source", "Draw", "Time left"]);
        power.root.append(&power_value.root);
        power.root.append(&power_bar);
        power.root.append(&power_stats_row);

        grid.attach(&cpu.root, 0, 0, 1, 1);
        grid.attach(&mem.root, 1, 0, 1, 1);
        grid.attach(&temp.root, 0, 1, 1, 1);
        grid.attach(&net.root, 1, 1, 1, 1);
        grid.attach(&storage.root, 0, 2, 1, 1);
        grid.attach(&power.root, 1, 2, 1, 1);
        content.append(&grid);

        // ── Processes & ports ──────────────────────────────────────────────────
        let procs = card(
            "Top Processes",
            &["view-list-symbolic", "utilities-system-monitor-symbolic"],
            "accent-blue",
        );
        let procs_grid = table_grid(&["Process", "PID", "CPU", "Memory", ""]);
        procs.root.append(&procs_grid);

        let ports = card(
            "Listening Ports",
            &["network-server-symbolic", "network-workgroup-symbolic"],
            "accent-teal",
        );
        let ports_grid = table_grid(&["Protocol", "Address", "Owner"]);
        ports.root.append(&ports_grid);

        let refresh_btn = Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Refresh processes and ports")
            .valign(Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        if let Some(header) = procs.root.first_child().and_downcast::<GtkBox>() {
            header.append(&refresh_btn);
        }

        content.append(&procs.root);
        content.append(&ports.root);

        let clamp = adw::Clamp::builder()
            .maximum_size(1180)
            .tightening_threshold(900)
            .child(&content)
            .build();
        let root = ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(PolicyType::Never)
            .child(&clamp)
            .build();

        let w = Widgets {
            cpu,
            cpu_value,
            cpu_spark,
            cpu_stats,
            cores_grid,
            cores: Vec::new(),
            mem,
            mem_value,
            mem_spark,
            mem_stats,
            swap_bar,
            swap_label,
            temp,
            temp_value,
            temp_primary,
            sensors_box,
            sensors: Vec::new(),
            net,
            net_down,
            net_up,
            net_spark,
            net_stats,
            storage,
            volumes_box,
            volumes: Vec::new(),
            power,
            power_value,
            power_bar,
            power_stats,
            procs,
            procs_grid,
            proc_rows: Vec::new(),
            ports,
            ports_grid,
            port_rows: Vec::new(),
        };

        let this = Self {
            root,
            client,
            toast,
            w: Rc::new(RefCell::new(w)),
            last_timestamp: Rc::new(Cell::new(0)),
            last_procs: Rc::new(Cell::new(None)),
            last_ports: Rc::new(Cell::new(None)),
        };

        let t = this.clone();
        refresh_btn.connect_clicked(move |_| t.refresh_processes_and_ports());

        this
    }

    pub fn update(&self, snap: &TelemetrySnapshot, cfg: &KairoConfig) {
        // The daemon samples on its own cadence; skip redundant re-renders.
        if snap.timestamp_ms != 0 && snap.timestamp_ms == self.last_timestamp.get() {
            self.maybe_refresh_lists();
            return;
        }
        self.last_timestamp.set(snap.timestamp_ms);

        {
            let mut w = self.w.borrow_mut();
            update_cpu(&mut w, snap);
            update_memory(&w, snap);
            update_temps(&mut w, snap, cfg);
            update_network(&w, snap, cfg);
            update_storage(&mut w, snap, cfg);
            update_power(&w, snap);
        }
        self.maybe_refresh_lists();
    }

    fn maybe_refresh_lists(&self) {
        let due = |c: &Cell<Option<Instant>>, every: Duration| {
            c.get().is_none_or(|t| t.elapsed() >= every)
        };
        if due(&self.last_procs, PROC_REFRESH) {
            self.refresh_processes();
        }
        if due(&self.last_ports, PORTS_REFRESH) {
            self.refresh_ports();
        }
    }

    pub fn refresh_processes_and_ports(&self) {
        self.refresh_processes();
        self.refresh_ports();
    }

    fn refresh_processes(&self) {
        self.last_procs.set(Some(Instant::now()));
        let procs = self.client.processes(8).unwrap_or_default();
        let mut w = self.w.borrow_mut();
        let w = &mut *w;
        if procs.is_empty() {
            w.procs.set_note(Some("Process sampling is unavailable."));
        } else {
            w.procs.set_note(None);
        }
        w.procs.set_badge(
            &if procs.is_empty() {
                String::new()
            } else {
                "Live".to_string()
            },
            Level::Ok,
        );
        while w.proc_rows.len() < procs.len() {
            let row = self.make_proc_row(&w.procs_grid, w.proc_rows.len() as i32 + 1);
            w.proc_rows.push(row);
        }
        for (i, row) in w.proc_rows.iter().enumerate() {
            let visible = i < procs.len();
            for l in [&row.name, &row.pid, &row.cpu, &row.mem] {
                l.set_visible(visible);
            }
            if let Some(btn) = w.procs_grid.child_at(4, i as i32 + 1) {
                btn.set_visible(visible);
            }
            if let Some(p) = procs.get(i) {
                fill_proc_row(row, p);
            }
        }
    }

    fn make_proc_row(&self, grid: &Grid, r: i32) -> ProcRow {
        let name = cell_label(true);
        name.add_css_class("kairo-strong");
        let pid = cell_label(false);
        pid.add_css_class("dim-label");
        let cpu = cell_label(false);
        let mem = cell_label(false);
        let end = Button::builder()
            .icon_name("process-stop-symbolic")
            .tooltip_text("End process (SIGTERM)")
            .halign(Align::End)
            .css_classes(["flat", "circular", "kairo-row-action"])
            .build();
        grid.attach(&name, 0, r, 1, 1);
        grid.attach(&pid, 1, r, 1, 1);
        grid.attach(&cpu, 2, r, 1, 1);
        grid.attach(&mem, 3, r, 1, 1);
        grid.attach(&end, 4, r, 1, 1);

        let pid_cell = Rc::new(Cell::new(0));
        let name_cell = Rc::new(RefCell::new(String::new()));
        let (client, toast, this) = (self.client.clone(), self.toast.clone(), self.clone());
        let (pc, nc) = (pid_cell.clone(), name_cell.clone());
        end.connect_clicked(move |_| {
            let (pid, pname) = (pc.get(), nc.borrow().clone());
            let msg = if client.kill_process(pid, false).unwrap_or(false) {
                format!("Asked {pname} ({pid}) to quit")
            } else {
                format!("Cannot end {pname} ({pid}) — not owned by you")
            };
            toast.add_toast(adw::Toast::new(&msg));
            this.refresh_processes();
        });

        ProcRow {
            name,
            pid,
            cpu,
            mem,
            pid_cell,
            name_cell,
        }
    }

    fn refresh_ports(&self) {
        self.last_ports.set(Some(Instant::now()));
        let mut ports = self.client.ports().unwrap_or_default();
        ports.truncate(12);
        let mut w = self.w.borrow_mut();
        let w = &mut *w;
        let total = ports.len();
        w.ports.set_badge(
            &if total == 0 {
                String::new()
            } else {
                format!("{total} open")
            },
            Level::Neutral,
        );
        w.ports
            .set_note((total == 0).then_some("No listening sockets detected."));
        while w.port_rows.len() < ports.len() {
            let r = w.port_rows.len() as i32 + 1;
            let proto = cell_label(false);
            proto.add_css_class("kairo-tag");
            proto.set_halign(Align::Start);
            let addr = cell_label(false);
            addr.set_xalign(0.0);
            let owner = cell_label(true);
            w.ports_grid.attach(&proto, 0, r, 1, 1);
            w.ports_grid.attach(&addr, 1, r, 1, 1);
            w.ports_grid.attach(&owner, 2, r, 1, 1);
            w.port_rows.push(PortRow { proto, addr, owner });
        }
        for (i, row) in w.port_rows.iter().enumerate() {
            let visible = i < ports.len();
            for l in [&row.proto, &row.addr, &row.owner] {
                l.set_visible(visible);
            }
            if let Some(p) = ports.get(i) {
                fill_port_row(row, p);
            }
        }
    }
}

// ── Per-card updates ─────────────────────────────────────────────────────────

fn update_cpu(w: &mut Widgets, snap: &TelemetrySnapshot) {
    let Some(cpu) = &snap.cpu else {
        w.cpu_value.set("—", "");
        w.cpu.set_badge("Off", Level::Neutral);
        w.cpu
            .set_note(Some("CPU monitoring is turned off in Features."));
        return;
    };
    w.cpu.set_note(None);
    w.cpu_value.set(&format!("{:.0}", cpu.total_pct), "%");
    w.cpu_value
        .set_level(Level::from_thresholds(cpu.total_pct, 70.0, 90.0));
    w.cpu.set_badge(
        &format!(
            "{} {}",
            cpu.core_count,
            if cpu.core_count == 1 { "core" } else { "cores" }
        ),
        Level::Neutral,
    );
    w.cpu_spark.update(&cpu.history);
    set_text_if_changed(
        &w.cpu_stats[0],
        &cpu.freq_mhz
            .map(|m| format!("{:.2} GHz", m as f32 / 1000.0))
            .unwrap_or_else(|| "—".into()),
    );
    set_text_if_changed(
        &w.cpu_stats[1],
        &format!(
            "{:.2} · {:.2} · {:.2}",
            cpu.load_avg_1m, cpu.load_avg_5m, cpu.load_avg_15m
        ),
    );

    // Per-core meters, two columns; rebuilt only when the core count changes.
    if w.cores.len() != cpu.per_core_pct.len() {
        clear_grid(&w.cores_grid);
        w.cores.clear();
        for i in 0..cpu.per_core_pct.len() {
            let cell = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(8)
                .build();
            let name = Label::builder()
                .label(format!("Core {i}"))
                .width_chars(7)
                .xalign(0.0)
                .css_classes(["kairo-stat-key"])
                .build();
            let bar = meter();
            let pct = Label::builder()
                .width_chars(4)
                .xalign(1.0)
                .css_classes(["kairo-stat-value", "numeric"])
                .build();
            cell.append(&name);
            cell.append(&bar);
            cell.append(&pct);
            w.cores_grid
                .attach(&cell, (i % 2) as i32, (i / 2) as i32, 1, 1);
            w.cores.push(CoreRow { bar, pct });
        }
    }
    for (row, &p) in w.cores.iter().zip(&cpu.per_core_pct) {
        set_meter(
            &row.bar,
            p as f64 / 100.0,
            Level::from_thresholds(p, 70.0, 90.0),
        );
        set_text_if_changed(&row.pct, &format!("{p:.0}%"));
    }
}

fn update_memory(w: &Widgets, snap: &TelemetrySnapshot) {
    let Some(mem) = &snap.memory else {
        w.mem_value.set("—", "");
        w.mem.set_badge("Off", Level::Neutral);
        w.mem
            .set_note(Some("Memory monitoring is turned off in Features."));
        return;
    };
    w.mem.set_note(None);
    w.mem_value.set(&format!("{:.0}", mem.used_pct), "%");
    let level = Level::from_thresholds(mem.used_pct, 70.0, 88.0);
    w.mem_value.set_level(level);
    w.mem
        .set_badge(&format!("{} pressure", mem.pressure_label()), level);
    w.mem_spark.update(&mem.history);
    set_text_if_changed(
        &w.mem_stats[0],
        &format!(
            "{} of {}",
            format_bytes(mem.used_bytes),
            format_bytes(mem.total_bytes)
        ),
    );
    set_text_if_changed(&w.mem_stats[1], &format_bytes(mem.available_bytes));
    set_text_if_changed(&w.mem_stats[2], &format_bytes(mem.cached_bytes));
    if mem.swap_total_bytes > 0 {
        let frac = mem.swap_used_bytes as f64 / mem.swap_total_bytes as f64;
        set_meter(
            &w.swap_bar,
            frac,
            Level::from_thresholds(frac as f32 * 100.0, 50.0, 80.0),
        );
        set_text_if_changed(
            &w.swap_label,
            &format!(
                "{} / {}",
                format_bytes(mem.swap_used_bytes),
                format_bytes(mem.swap_total_bytes)
            ),
        );
    } else {
        set_meter(&w.swap_bar, 0.0, Level::Neutral);
        set_text_if_changed(&w.swap_label, "Not configured");
    }
}

fn temp_parts(celsius: f32, unit: TempUnit) -> (String, &'static str) {
    match unit {
        TempUnit::Celsius => (format!("{celsius:.0}"), "°C"),
        TempUnit::Fahrenheit => (format!("{:.0}", celsius * 9.0 / 5.0 + 32.0), "°F"),
    }
}

fn update_temps(w: &mut Widgets, snap: &TelemetrySnapshot, cfg: &KairoConfig) {
    let Some(th) = &snap.thermals else {
        w.temp_value.set("—", "");
        w.temp.set_badge("Off", Level::Neutral);
        w.temp
            .set_note(Some("Temperature monitoring is turned off in Features."));
        w.sensors_box.set_visible(false);
        return;
    };
    w.temp.set_note(None);
    w.sensors_box.set_visible(true);
    let unit = cfg.monitor.temp_unit;
    match th.primary_celsius {
        Some(c) => {
            let (v, u) = temp_parts(c, unit);
            w.temp_value.set(&v, u);
            let level = Level::from_thresholds(c, 75.0, 90.0);
            w.temp_value.set_level(level);
            w.temp.set_badge(
                match level {
                    Level::Crit => "Hot",
                    Level::Warn => "Warm",
                    _ => "Normal",
                },
                level,
            );
            set_text_if_changed(
                &w.temp_primary,
                &format!("Primary sensor · {}", th.primary_label),
            );
        }
        None => {
            w.temp_value.set("—", "");
            w.temp.set_badge("No sensor", Level::Neutral);
            set_text_if_changed(&w.temp_primary, "No readable hwmon or thermal-zone sensor");
        }
    }

    let mut rows: Vec<(String, String, Level)> = th
        .sensors
        .iter()
        .take(8)
        .map(|s| {
            let (v, u) = temp_parts(s.celsius, unit);
            let warn = s.high_celsius.filter(|h| *h > 40.0).unwrap_or(80.0);
            let crit = s.crit_celsius.filter(|c| *c > warn).unwrap_or(95.0);
            let name = if s.label.contains(&s.chip) {
                s.label.clone()
            } else {
                format!("{}  ·  {}", s.label, s.chip)
            };
            (
                name,
                format!("{v}{u}"),
                Level::from_thresholds(s.celsius, warn, crit),
            )
        })
        .collect();
    rows.extend(th.fans.iter().take(4).map(|f| {
        (
            format!("Fan · {}", f.label),
            format!("{} RPM", f.rpm),
            if f.rpm == 0 {
                Level::Neutral
            } else {
                Level::Ok
            },
        )
    }));

    if w.sensors.len() != rows.len() {
        clear_box(&w.sensors_box);
        w.sensors.clear();
        for _ in 0..rows.len() {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(8)
                .css_classes(["kairo-list-row"])
                .build();
            let name = Label::builder()
                .hexpand(true)
                .xalign(0.0)
                .ellipsize(EllipsizeMode::End)
                .css_classes(["kairo-row-label"])
                .build();
            let value = Label::builder()
                .xalign(1.0)
                .css_classes(["kairo-stat-value", "numeric"])
                .build();
            row.append(&name);
            row.append(&value);
            w.sensors_box.append(&row);
            w.sensors.push(SensorRow { name, value });
        }
    }
    for (row, (name, val, level)) in w.sensors.iter().zip(&rows) {
        set_text_if_changed(&row.name, name);
        set_text_if_changed(&row.value, val);
        set_level_class(&row.value, *level);
    }
}

fn update_network(w: &Widgets, snap: &TelemetrySnapshot, cfg: &KairoConfig) {
    let Some(net) = &snap.network else {
        w.net_down.set("—", "");
        w.net_up.set("—", "");
        w.net.set_badge("Off", Level::Neutral);
        w.net
            .set_note(Some("Network monitoring is turned off in Features."));
        return;
    };
    w.net.set_note(None);
    let unit = cfg.monitor.network_unit;
    let (dv, du) = split_value_unit(&format_rate(net.rx_bytes_per_sec, unit));
    let (uv, uu) = split_value_unit(&format_rate(net.tx_bytes_per_sec, unit));
    w.net_down.set(&dv, &du);
    w.net_up.set(&uv, &uu);
    w.net_spark.push(0, net.rx_bytes_per_sec as f32);
    w.net_spark.push(1, net.tx_bytes_per_sec as f32);
    match &net.active_interface {
        Some(iface) => w.net.set_badge(iface, Level::Ok),
        None => w.net.set_badge("Offline", Level::Neutral),
    }
    set_text_if_changed(
        &w.net_stats[0],
        net.local_ipv4.as_deref().unwrap_or("Not connected"),
    );
    set_text_if_changed(&w.net_stats[1], &format_bytes(net.session_rx_bytes));
    set_text_if_changed(&w.net_stats[2], &format_bytes(net.session_tx_bytes));
}

fn volume_title(mount: &str) -> String {
    match mount {
        "/" => "System".to_string(),
        "/home" => "Home".to_string(),
        "/boot" | "/boot/efi" => format!("Boot ({mount})"),
        m => m
            .rsplit('/')
            .find(|s| !s.is_empty())
            .unwrap_or(m)
            .to_string(),
    }
}

fn update_storage(w: &mut Widgets, snap: &TelemetrySnapshot, cfg: &KairoConfig) {
    let Some(disks) = &snap.disks else {
        w.storage.set_badge("Off", Level::Neutral);
        w.storage
            .set_note(Some("Disk monitoring is turned off in Features."));
        w.volumes_box.set_visible(false);
        return;
    };
    w.storage.set_note(None);
    w.volumes_box.set_visible(true);
    let vols: Vec<_> = disks.volumes.iter().take(6).collect();
    w.storage.set_badge(
        &format!(
            "{} {}",
            vols.len(),
            if vols.len() == 1 { "volume" } else { "volumes" }
        ),
        Level::Neutral,
    );
    if w.volumes.len() != vols.len() {
        clear_box(&w.volumes_box);
        w.volumes.clear();
        for _ in 0..vols.len() {
            let row = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(5)
                .build();
            let top = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(8)
                .build();
            let title = Label::builder()
                .xalign(0.0)
                .css_classes(["kairo-strong"])
                .build();
            let detail = Label::builder()
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(EllipsizeMode::Middle)
                .css_classes(["dim-label", "caption"])
                .build();
            let used = Label::builder()
                .xalign(1.0)
                .css_classes(["kairo-stat-value", "numeric"])
                .build();
            top.append(&title);
            top.append(&detail);
            top.append(&used);
            let bar = meter();
            row.append(&top);
            row.append(&bar);
            w.volumes_box.append(&row);
            w.volumes.push(VolumeRow {
                title,
                detail,
                used,
                bar,
            });
        }
    }
    let warn = cfg.alerts.disk_threshold_pct.min(95.0) - 10.0;
    let crit = cfg.alerts.disk_threshold_pct.min(95.0);
    for (row, v) in w.volumes.iter().zip(&vols) {
        set_text_if_changed(&row.title, &volume_title(&v.mount_point));
        row.title.set_tooltip_text(Some(&v.mount_point));
        row.detail.set_tooltip_text(Some(&v.mount_point));
        set_text_if_changed(&row.detail, &format!("{} · {}", v.device, v.fs_type));
        set_text_if_changed(
            &row.used,
            &format!(
                "{} free of {}",
                format_bytes(v.available_bytes),
                format_bytes(v.total_bytes)
            ),
        );
        set_meter(
            &row.bar,
            v.used_pct as f64 / 100.0,
            Level::from_thresholds(v.used_pct, warn, crit),
        );
    }
}

fn update_power(w: &Widgets, snap: &TelemetrySnapshot) {
    let Some(pwr) = &snap.power else {
        w.power_value.set("—", "");
        w.power.set_badge("Off", Level::Neutral);
        w.power
            .set_note(Some("Power monitoring is turned off in Features."));
        return;
    };
    w.power.set_note(None);
    let source = match pwr.ac_online {
        Some(true) => "AC adapter",
        Some(false) => "Battery",
        None => "Mains",
    };
    set_text_if_changed(&w.power_stats[0], source);
    match pwr.batteries.first() {
        Some(b) => {
            w.power_value.set(&format!("{:.0}", b.capacity_pct), "%");
            let level = if b.status == "Discharging" {
                match b.capacity_pct {
                    p if p <= 10.0 => Level::Crit,
                    p if p <= 25.0 => Level::Warn,
                    _ => Level::Ok,
                }
            } else {
                Level::Ok
            };
            w.power_value.set_level(level);
            set_meter(&w.power_bar, b.capacity_pct as f64 / 100.0, level);
            w.power_bar.set_visible(true);
            w.power.set_badge(&b.status, level);
            set_text_if_changed(
                &w.power_stats[1],
                &b.power_watts
                    .map(|p| format!("{p:.1} W"))
                    .unwrap_or_else(|| "—".into()),
            );
            set_text_if_changed(
                &w.power_stats[2],
                &b.time_remaining_mins
                    .map(|m| format!("{}h {:02}m", m / 60, m % 60))
                    .unwrap_or_else(|| "—".into()),
            );
        }
        None => {
            w.power_value.set(
                if pwr.ac_online == Some(false) {
                    "On battery"
                } else {
                    "Plugged in"
                },
                "",
            );
            w.power_value.set_level(Level::Neutral);
            w.power_bar.set_visible(false);
            w.power.set_badge("No battery data", Level::Neutral);
            set_text_if_changed(&w.power_stats[1], "—");
            set_text_if_changed(&w.power_stats[2], "—");
        }
    }
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn labelled_rate(caption: &str, class: &str) -> (GtkBox, BigValue) {
    let b = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(0)
        .build();
    let cap = Label::builder()
        .label(caption)
        .halign(Align::Start)
        .css_classes(["kairo-stat-key", "kairo-legend", class])
        .build();
    let v = BigValue::new();
    b.append(&cap);
    b.append(&v.root);
    (b, v)
}

fn table_grid(headers: &[&str]) -> Grid {
    let grid = Grid::builder()
        .column_spacing(16)
        .row_spacing(4)
        .css_classes(["kairo-table"])
        .build();
    for (i, h) in headers.iter().enumerate() {
        let l = Label::builder()
            .label(*h)
            .xalign(if i == 0 { 0.0 } else { 1.0 })
            .hexpand(i == 0)
            .css_classes(["kairo-stat-key"])
            .build();
        if headers.len() == 3 {
            // Ports table: left-align everything.
            l.set_xalign(0.0);
            l.set_hexpand(i == 2);
        }
        grid.attach(&l, i as i32, 0, 1, 1);
    }
    grid
}

fn cell_label(expand: bool) -> Label {
    Label::builder()
        .xalign(if expand { 0.0 } else { 1.0 })
        .hexpand(expand)
        .ellipsize(EllipsizeMode::End)
        .css_classes(["numeric", "kairo-cell"])
        .build()
}

fn fill_proc_row(row: &ProcRow, p: &ProcessInfo) {
    set_text_if_changed(&row.name, &p.name);
    set_text_if_changed(&row.pid, &p.pid.to_string());
    set_text_if_changed(&row.cpu, &format!("{:.1}%", p.cpu_pct));
    set_level_class(&row.cpu, Level::from_thresholds(p.cpu_pct, 50.0, 90.0));
    set_text_if_changed(&row.mem, &format_bytes(p.memory_bytes));
    row.pid_cell.set(p.pid);
    *row.name_cell.borrow_mut() = p.name.clone();
}

fn fill_port_row(row: &PortRow, p: &ListeningPort) {
    set_text_if_changed(&row.proto, &p.protocol);
    set_text_if_changed(&row.addr, &format!("{}:{}", p.local_addr, p.port));
    let owner = match (&p.process_name, p.pid) {
        (Some(n), Some(pid)) => format!("{n}  ({pid})"),
        _ => "System / another user".to_string(),
    };
    set_text_if_changed(&row.owner, &owner);
    row.owner.set_css_classes(if p.pid.is_some() {
        &["kairo-cell"]
    } else {
        &["kairo-cell", "dim-label"]
    });
}

fn clear_grid(grid: &Grid) {
    while let Some(child) = grid.first_child() {
        grid.remove(&child);
    }
}
