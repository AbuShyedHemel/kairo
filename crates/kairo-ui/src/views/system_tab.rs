// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::sparkline::Sparkline;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, ProgressBar, ScrolledWindow};
use kairo_core::config::KairoConfig;
use kairo_core::metrics::{TelemetrySnapshot, format_bytes, format_rate, format_temp};
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct SystemTab {
    pub root: ScrolledWindow,
    client: KairoClient,
    cpu_val: Label,
    cpu_sub: Label,
    cpu_spark: Sparkline,
    cores_box: GtkBox,
    mem_val: Label,
    mem_sub: Label,
    mem_spark: Sparkline,
    temp_val: Label,
    temp_sub: Label,
    sensors_list: GtkBox,
    net_val: Label,
    net_sub: Label,
    disks_list: GtkBox,
    power_label: Label,
    procs_box: GtkBox,
    ports_box: GtkBox,
    toast: adw::ToastOverlay,
    loaded_procs_once: Rc<RefCell<bool>>,
}

impl SystemTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .margin_top(14)
            .margin_bottom(18)
            .margin_start(16)
            .margin_end(16)
            .build();

        // Top Grid: CPU & Memory Sparkline Cards
        let row1 = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(12)
            .homogeneous(true)
            .build();

        let (cpu_card, cpu_val, cpu_sub) = make_metric_card("CPU");
        let cpu_spark = Sparkline::new((0.22, 0.74, 0.97));
        let cores_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(4)
            .margin_top(6)
            .build();
        cpu_card.append(&cpu_spark.widget);
        cpu_card.append(&cores_box);

        let (mem_card, mem_val, mem_sub) = make_metric_card("Memory");
        let mem_spark = Sparkline::new((0.20, 0.83, 0.60));
        mem_card.append(&mem_spark.widget);

        row1.append(&cpu_card);
        row1.append(&mem_card);
        content.append(&row1);

        // Second Grid: Temperature & Network
        let row2 = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(12)
            .homogeneous(true)
            .build();

        let (temp_card, temp_val, temp_sub) = make_metric_card("Temperatures & Fans");
        let sensors_list = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(4)
            .margin_top(4)
            .build();
        temp_card.append(&sensors_list);

        let (net_card, net_val, net_sub) = make_metric_card("Network");
        row2.append(&temp_card);
        row2.append(&net_card);
        content.append(&row2);

        // Disks & Power Card
        let disks_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .css_classes(["kairo-card"])
            .build();
        let disk_hdr = Label::builder()
            .label("Storage & Power")
            .halign(Align::Start)
            .css_classes(["heading"])
            .build();
        let power_label = Label::builder()
            .label("Power: checking...")
            .halign(Align::Start)
            .css_classes(["dim-label"])
            .build();
        let disks_list = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .build();
        disks_card.append(&disk_hdr);
        disks_card.append(&power_label);
        disks_card.append(&disks_list);
        content.append(&disks_card);

        // Processes & Listening Ports
        let proc_hdr_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        let proc_title = Label::builder()
            .label("Top Processes & Listening Ports")
            .hexpand(true)
            .halign(Align::Start)
            .css_classes(["heading"])
            .build();
        let refresh_procs_btn = Button::with_label("Refresh Processes & Ports");
        proc_hdr_row.append(&proc_title);
        proc_hdr_row.append(&refresh_procs_btn);
        content.append(&proc_hdr_row);

        let procs_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .css_classes(["kairo-card"])
            .build();
        let ports_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .css_classes(["kairo-card"])
            .build();
        content.append(&procs_box);
        content.append(&ports_box);

        let root = ScrolledWindow::builder()
            .vexpand(true)
            .child(&content)
            .build();

        let this = Self {
            root,
            client,
            cpu_val,
            cpu_sub,
            cpu_spark,
            cores_box,
            mem_val,
            mem_sub,
            mem_spark,
            temp_val,
            temp_sub,
            sensors_list,
            net_val,
            net_sub,
            disks_list,
            power_label,
            procs_box,
            ports_box,
            toast,
            loaded_procs_once: Rc::new(RefCell::new(false)),
        };

        let weak = this.clone();
        refresh_procs_btn.connect_clicked(move |_| {
            weak.refresh_processes_and_ports();
        });

        this
    }

    pub fn update(&self, snap: &TelemetrySnapshot, cfg: &KairoConfig) {
        if let Some(ref cpu) = snap.cpu {
            self.cpu_val.set_text(&format!("{:.0}%", cpu.total_pct));
            let freq = cpu
                .freq_mhz
                .map(|m| format!("{:.2} GHz", m as f32 / 1000.0))
                .unwrap_or_else(|| "—".to_string());
            self.cpu_sub.set_text(&format!(
                "{} cores · {} · Load {:.2} {:.2}",
                cpu.core_count, freq, cpu.load_avg_1m, cpu.load_avg_5m
            ));
            self.cpu_spark.update(&cpu.history);
            clear_box(&self.cores_box);
            let core_line: String = cpu
                .per_core_pct
                .iter()
                .enumerate()
                .map(|(i, p)| format!("C{i}:{p:.0}%"))
                .collect::<Vec<_>>()
                .join("  ");
            if !core_line.is_empty() {
                let lbl = Label::builder()
                    .label(&core_line)
                    .halign(Align::Start)
                    .wrap(true)
                    .css_classes(["caption", "dim-label", "kairo-mono"])
                    .build();
                self.cores_box.append(&lbl);
            }
        } else {
            self.cpu_val.set_text("Disabled");
            self.cpu_sub.set_text("Enable in Features Hub");
            clear_box(&self.cores_box);
        }

        if let Some(ref mem) = snap.memory {
            self.mem_val.set_text(&format!("{:.0}%", mem.used_pct));
            self.mem_sub.set_text(&format!(
                "{} / {} · {} pressure · Swap {}",
                format_bytes(mem.used_bytes),
                format_bytes(mem.total_bytes),
                mem.pressure_label(),
                format_bytes(mem.swap_used_bytes)
            ));
            self.mem_spark.update(&mem.history);
        } else {
            self.mem_val.set_text("Disabled");
            self.mem_sub.set_text("Enable in Features Hub");
        }

        clear_box(&self.sensors_list);
        if let Some(ref th) = snap.thermals {
            if let Some(c) = th.primary_celsius {
                self.temp_val
                    .set_text(&format_temp(c, cfg.monitor.temp_unit));
                self.temp_sub
                    .set_text(&format!("Primary: {}", th.primary_label));
            } else {
                self.temp_val.set_text("N/A");
                self.temp_sub.set_text("No active hwmon sensor found");
            }
            for s in th.sensors.iter().take(5) {
                let lbl = Label::builder()
                    .label(format!(
                        "{} ({}) — {}",
                        s.label,
                        s.chip,
                        format_temp(s.celsius, cfg.monitor.temp_unit)
                    ))
                    .halign(Align::Start)
                    .css_classes(["caption", "dim-label", "kairo-mono"])
                    .build();
                self.sensors_list.append(&lbl);
            }
            for fan in th.fans.iter().take(2) {
                let lbl = Label::builder()
                    .label(format!("Fan {}: {} RPM", fan.label, fan.rpm))
                    .halign(Align::Start)
                    .css_classes(["caption", "dim-label", "kairo-mono"])
                    .build();
                self.sensors_list.append(&lbl);
            }
        } else {
            self.temp_val.set_text("Disabled");
            self.temp_sub.set_text("Enable in Features Hub");
        }

        if let Some(ref net) = snap.network {
            self.net_val.set_text(&format!(
                "↓ {}   ↑ {}",
                format_rate(net.rx_bytes_per_sec, cfg.monitor.network_unit),
                format_rate(net.tx_bytes_per_sec, cfg.monitor.network_unit)
            ));
            let iface = net.active_interface.as_deref().unwrap_or("idle");
            let ip = net.local_ipv4.as_deref().unwrap_or("—");
            self.net_sub.set_text(&format!(
                "{iface} ({ip}) · Session ↓{} ↑{}",
                format_bytes(net.session_rx_bytes),
                format_bytes(net.session_tx_bytes)
            ));
        } else {
            self.net_val.set_text("Disabled");
            self.net_sub.set_text("Enable in Features Hub");
        }

        if let Some(ref pwr) = snap.power {
            let ac = match pwr.ac_online {
                Some(true) => "AC Connected",
                Some(false) => "On Battery",
                None => "Desktop AC",
            };
            if let Some(b) = pwr.batteries.first() {
                let watts = b
                    .power_watts
                    .map(|w| format!(" · {w:.1}W"))
                    .unwrap_or_default();
                let eta = b
                    .time_remaining_mins
                    .map(|m| format!(" · {}h {:02}m left", m / 60, m % 60))
                    .unwrap_or_default();
                self.power_label.set_text(&format!(
                    "{ac} · {} {:.0}% ({}){watts}{eta}",
                    b.name, b.capacity_pct, b.status
                ));
            } else {
                self.power_label.set_text(ac);
            }
        } else {
            self.power_label.set_text("Power monitoring disabled");
        }

        clear_box(&self.disks_list);
        if let Some(ref disks) = snap.disks {
            for vol in disks.volumes.iter().take(4) {
                let row = GtkBox::builder()
                    .orientation(Orientation::Vertical)
                    .spacing(3)
                    .build();
                let top = Label::builder()
                    .label(format!(
                        "{} ({}) — {:.0}% used · {} free of {}",
                        vol.mount_point,
                        vol.fs_type,
                        vol.used_pct,
                        format_bytes(vol.available_bytes),
                        format_bytes(vol.total_bytes)
                    ))
                    .halign(Align::Start)
                    .css_classes(["caption", "kairo-mono"])
                    .build();
                let bar = ProgressBar::builder()
                    .fraction((vol.used_pct / 100.0).clamp(0.0, 1.0) as f64)
                    .build();
                row.append(&top);
                row.append(&bar);
                self.disks_list.append(&row);
            }
        }

        if !*self.loaded_procs_once.borrow() {
            *self.loaded_procs_once.borrow_mut() = true;
            self.refresh_processes_and_ports();
        }
    }

    pub fn refresh_processes_and_ports(&self) {
        clear_box(&self.procs_box);
        let procs = self.client.processes(8).unwrap_or_default();
        if procs.is_empty() {
            self.procs_box
                .append(&Label::new(Some("No process samples available")));
        } else {
            let hdr = Label::builder()
                .label("Top Processes (User-owned can be terminated)")
                .halign(Align::Start)
                .css_classes(["caption", "dim-label"])
                .build();
            self.procs_box.append(&hdr);
            for p in procs {
                let row = GtkBox::builder()
                    .orientation(Orientation::Horizontal)
                    .spacing(8)
                    .build();
                let lbl = Label::builder()
                    .label(format!(
                        "[{}] {} — {:.1}% CPU · {}",
                        p.pid,
                        p.name,
                        p.cpu_pct,
                        format_bytes(p.memory_bytes)
                    ))
                    .hexpand(true)
                    .halign(Align::Start)
                    .css_classes(["kairo-mono"])
                    .build();
                let kill_btn = Button::with_label("End");
                kill_btn.add_css_class("flat");
                let client = self.client.clone();
                let toast = self.toast.clone();
                let this = self.clone();
                let pid = p.pid;
                let pname = p.name.clone();
                kill_btn.connect_clicked(move |_| {
                    if client.kill_process(pid, false).unwrap_or(false) {
                        toast.add_toast(adw::Toast::new(&format!(
                            "Sent SIGTERM to {pname} ({pid})"
                        )));
                        this.refresh_processes_and_ports();
                    } else {
                        toast.add_toast(adw::Toast::new(&format!("Cannot end {pname} ({pid})")));
                    }
                });
                row.append(&lbl);
                row.append(&kill_btn);
                self.procs_box.append(&row);
            }
        }

        clear_box(&self.ports_box);
        let ports = self.client.ports().unwrap_or_default();
        let hdr = Label::builder()
            .label("Active Listening Ports")
            .halign(Align::Start)
            .css_classes(["caption", "dim-label"])
            .build();
        self.ports_box.append(&hdr);
        if ports.is_empty() {
            self.ports_box
                .append(&Label::new(Some("No listening ports detected")));
        } else {
            for pt in ports.into_iter().take(12) {
                let owner = match (&pt.process_name, pt.pid) {
                    (Some(n), Some(pid)) => format!("{n} ({pid})"),
                    _ => "system/other user".to_string(),
                };
                let lbl = Label::builder()
                    .label(format!(
                        "{:<4}  {}:{}  —  {}",
                        pt.protocol, pt.local_addr, pt.port, owner
                    ))
                    .halign(Align::Start)
                    .css_classes(["caption", "kairo-mono"])
                    .build();
                self.ports_box.append(&lbl);
            }
        }
    }
}

fn make_metric_card(title: &str) -> (GtkBox, Label, Label) {
    let card = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(4)
        .css_classes(["kairo-card"])
        .build();
    let title_lbl = Label::builder()
        .label(title)
        .halign(Align::Start)
        .css_classes(["dim-label", "caption"])
        .build();
    let val_lbl = Label::builder()
        .label("—")
        .halign(Align::Start)
        .css_classes(["kairo-metric-big"])
        .build();
    let sub_lbl = Label::builder()
        .label("")
        .halign(Align::Start)
        .wrap(true)
        .css_classes(["caption", "dim-label"])
        .build();
    card.append(&title_lbl);
    card.append(&val_lbl);
    card.append(&sub_lbl);
    (card, val_lbl, sub_lbl)
}

pub fn clear_box(bx: &GtkBox) {
    while let Some(child) = bx.first_child() {
        bx.remove(&child);
    }
}
