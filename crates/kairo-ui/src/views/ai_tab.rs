// SPDX-License-Identifier: GPL-3.0-or-later

//! "AI Usage" page: Claude Code tokens and estimated cost, read by the daemon from
//! local session logs.

use crate::dbus_client::KairoClient;
use crate::views::widgets::{
    BigValue, Card, Level, card, clear_box, meter, set_meter, set_text_if_changed, stat_row,
};
use gtk4::cairo;
use gtk4::pango::EllipsizeMode;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DrawingArea, DropDown, Grid, Label, Orientation, PolicyType,
    ScrolledWindow, SpinButton, Stack, Switch,
};
use kairo_core::ai_usage::{
    AiDayUsage, AiPlanLimitSample, AiPlanLimits, AiUsageSummary, AiUsageTotals, format_tokens,
    format_usd, model_display_name,
};
use kairo_core::config::{AiUsageConfig, KairoConfig, TopBarWidget};
use kairo_core::features::KairoFeature;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const AI_RGB: (f64, f64, f64) = (0.64, 0.38, 0.84);
const WEEK_RGB: (f64, f64, f64) = (0.29, 0.56, 0.93);
/// The limits chart shows the last day: long enough to see several 5-hour windows.
const CHART_SPAN_MS: i64 = 86_400_000;

/// Units offered for the update interval, as (label, milliseconds per unit).
const INTERVAL_UNITS: [(&str, u64); 3] = [("ms", 1), ("seconds", 1000), ("minutes", 60_000)];

/// Picks the largest unit that shows `ms` as a whole number.
fn interval_unit_for(ms: u64) -> usize {
    INTERVAL_UNITS
        .iter()
        .rposition(|(_, per)| ms >= *per && ms.is_multiple_of(*per))
        .unwrap_or(0)
}

/// Spin range for a unit, keeping the total within what the daemon accepts.
fn interval_range(unit: usize) -> (f64, f64, f64) {
    let per = INTERVAL_UNITS[unit].1;
    let min = AiUsageConfig::MIN_REFRESH_MS.div_ceil(per).max(1);
    let max = AiUsageConfig::MAX_REFRESH_MS / per;
    let step = if unit == 0 { 50.0 } else { 1.0 };
    (min as f64, max as f64, step)
}

struct LimitColumn {
    value: BigValue,
    bar: gtk4::LevelBar,
}

/// Picks one limit's percentage out of a reading.
type LimitGetter = fn(&AiPlanLimitSample) -> Option<f64>;

/// What the limits history chart draws: readings plus the time they are plotted up to.
#[derive(Default)]
struct LimitHistory {
    samples: Vec<AiPlanLimitSample>,
    now_ms: i64,
}

struct WindowCard {
    card: Card,
    value: BigValue,
    stats: Vec<Label>,
}

struct MixRow {
    bar: gtk4::LevelBar,
    value: Label,
}

struct Widgets {
    stack: Stack,
    empty_title: Label,
    empty_body: Label,
    enable_btn: Button,
    limits_card: Card,
    limits_body: GtkBox,
    limits_empty: Label,
    five_hour: LimitColumn,
    weekly: LimitColumn,
    limits_chart: DrawingArea,
    limits_caption: Label,
    today: WindowCard,
    week: WindowCard,
    month: WindowCard,
    chart: DrawingArea,
    chart_caption: Label,
    mix: [MixRow; 4],
    models_box: GtkBox,
    sessions_grid: Grid,
    footnote: Label,
    topbar_switch: Switch,
    limits_switch: Switch,
    interval_spin: SpinButton,
    interval_unit: DropDown,
    interval_note: Label,
}

#[derive(Clone)]
pub struct AiTab {
    pub root: ScrolledWindow,
    client: KairoClient,
    toast: adw::ToastOverlay,
    w: Rc<Widgets>,
    days: Rc<RefCell<Vec<AiDayUsage>>>,
    limit_history: Rc<RefCell<LimitHistory>>,
    last_generated: Rc<Cell<i64>>,
    syncing_switch: Rc<Cell<bool>>,
    /// Set by the Enable button so the page does not flash back to the "disabled"
    /// view while the window's cached config catches up.
    just_enabled: Rc<Cell<Option<Instant>>>,
}

impl AiTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .margin_top(18)
            .margin_bottom(24)
            .margin_start(20)
            .margin_end(20)
            .build();

        let stack = Stack::builder()
            .transition_type(gtk4::StackTransitionType::None)
            .vhomogeneous(false)
            .build();

        // ── Empty / disabled state ─────────────────────────────────────────────
        let empty = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .margin_top(60)
            .halign(Align::Center)
            .build();
        let empty_icon = gtk4::Image::from_icon_name(crate::views::widgets::themed_icon(&[
            "kairo-ai-symbolic",
            "starred-symbolic",
        ]));
        empty_icon.set_pixel_size(56);
        empty_icon.add_css_class("dim-label");
        let empty_title = Label::builder().css_classes(["title-2"]).build();
        let empty_body = Label::builder()
            .wrap(true)
            .justify(gtk4::Justification::Center)
            .max_width_chars(60)
            .css_classes(["dim-label"])
            .build();
        let enable_btn = Button::builder()
            .label("Enable AI Usage")
            .halign(Align::Center)
            .margin_top(8)
            .css_classes(["suggested-action", "pill"])
            .build();
        empty.append(&empty_icon);
        empty.append(&empty_title);
        empty.append(&empty_body);
        empty.append(&enable_btn);
        stack.add_named(&empty, Some("empty"));

        // ── Data view ──────────────────────────────────────────────────────────
        let data = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .build();
        let grid = Grid::builder()
            .column_spacing(14)
            .row_spacing(14)
            .column_homogeneous(true)
            .build();

        // Plan limits (from the Claude desktop app)
        let limits_card = card(
            "Plan limits",
            &[
                "kairo-ai-limit-symbolic",
                "speedometer-symbolic",
                "kairo-ai-symbolic",
            ],
            "accent-purple",
        );
        let limits_body = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12)
            .build();
        let columns = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(28)
            .homogeneous(true)
            .build();
        let five_hour = limit_column(&columns, "Current session", "Rolling 5-hour window");
        let weekly = limit_column(&columns, "Weekly", "All models · resets weekly");
        limits_body.append(&columns);
        let limit_history: Rc<RefCell<LimitHistory>> = Rc::default();
        let limits_chart = DrawingArea::builder()
            .content_height(96)
            .hexpand(true)
            .css_classes(["kairo-chart"])
            .build();
        let draw_hist = limit_history.clone();
        limits_chart.set_draw_func(move |area, cr, w, h| {
            draw_limit_history(area, cr, w as f64, h as f64, &draw_hist.borrow());
        });
        limits_body.append(&limits_chart);
        let limits_caption = Label::builder()
            .halign(Align::Start)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label", "caption"])
            .build();
        limits_body.append(&limits_caption);
        let limits_empty = Label::builder()
            .halign(Align::Start)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label"])
            .label(
                "Plan limits come from the Claude desktop app. Open it and sign in; your \
                 5-hour and weekly usage appear here within about 15 minutes.",
            )
            .build();
        limits_card.root.append(&limits_body);
        limits_card.root.append(&limits_empty);
        data.append(&limits_card.root);

        let today = window_card("Today", "accent-purple");
        let week = window_card("Last 7 days", "accent-blue");
        let month = window_card("Last 30 days", "accent-teal");
        grid.attach(&today.card.root, 0, 0, 1, 1);
        grid.attach(&week.card.root, 1, 0, 1, 1);
        grid.attach(&month.card.root, 2, 0, 1, 1);

        // Daily chart
        let daily = card(
            "Daily cost",
            &["x-office-calendar-symbolic", "kairo-ai-symbolic"],
            "accent-purple",
        );
        let days: Rc<RefCell<Vec<AiDayUsage>>> = Rc::new(RefCell::new(Vec::new()));
        let chart = DrawingArea::builder()
            .content_height(150)
            .hexpand(true)
            .css_classes(["kairo-chart"])
            .build();
        let draw_days = days.clone();
        chart.set_draw_func(move |area, cr, w, h| {
            draw_bars(area, cr, w as f64, h as f64, &draw_days.borrow());
        });
        let chart_caption = Label::builder()
            .halign(Align::Start)
            .css_classes(["dim-label", "caption"])
            .build();
        daily.root.append(&chart);
        daily.root.append(&chart_caption);
        grid.attach(&daily.root, 0, 1, 2, 1);

        // Token mix
        let mix_card = card(
            "Token mix · 30 days",
            &["view-list-bullet-symbolic", "kairo-ai-symbolic"],
            "accent-blue",
        );
        let mix_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .build();
        let mix = ["Input", "Output", "Cache write", "Cache read"].map(|name| {
            let row = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(4)
                .build();
            let head = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .build();
            head.append(
                &Label::builder()
                    .label(name)
                    .halign(Align::Start)
                    .hexpand(true)
                    .css_classes(["kairo-stat-key"])
                    .build(),
            );
            let value = Label::builder()
                .halign(Align::End)
                .css_classes(["kairo-stat-value", "numeric"])
                .build();
            head.append(&value);
            let bar = meter();
            row.append(&head);
            row.append(&bar);
            mix_box.append(&row);
            MixRow { bar, value }
        });
        mix_card.root.append(&mix_box);
        grid.attach(&mix_card.root, 2, 1, 1, 1);

        // Models
        let models = card(
            "By model · 30 days",
            &["application-x-addon-symbolic", "kairo-ai-symbolic"],
            "accent-teal",
        );
        let models_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .css_classes(["kairo-list"])
            .build();
        models.root.append(&models_box);
        grid.attach(&models.root, 0, 2, 3, 1);

        // Sessions
        let sessions = card(
            "Recent sessions",
            &["document-open-recent-symbolic", "kairo-ai-symbolic"],
            "accent-orange",
        );
        let sessions_grid = Grid::builder()
            .column_spacing(16)
            .row_spacing(4)
            .css_classes(["kairo-table"])
            .build();
        sessions.root.append(&sessions_grid);
        grid.attach(&sessions.root, 0, 3, 3, 1);
        data.append(&grid);

        // Footer: top-bar toggle + accuracy note
        let footer = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(12)
            .css_classes(["kairo-card"])
            .build();
        let footer_text = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        footer_text.append(
            &Label::builder()
                .label("Show today's cost in the top bar")
                .halign(Align::Start)
                .css_classes(["kairo-strong"])
                .build(),
        );
        let footnote = Label::builder()
            .halign(Align::Start)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label", "caption"])
            .build();
        footer_text.append(&footnote);
        let topbar_switch = Switch::builder().valign(Align::Center).build();
        footer.append(&footer_text);
        footer.append(&topbar_switch);
        data.append(&footer);

        let limits_footer = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(12)
            .css_classes(["kairo-card"])
            .build();
        let limits_footer_text = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        limits_footer_text.append(
            &Label::builder()
                .label("Show plan limits in the top bar")
                .halign(Align::Start)
                .css_classes(["kairo-strong"])
                .build(),
        );
        limits_footer_text.append(
            &Label::builder()
                .label("Shows “5h 42% · Wk 18%” next to your other items.")
                .halign(Align::Start)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
        let limits_switch = Switch::builder().valign(Align::Center).build();
        limits_footer.append(&limits_footer_text);
        limits_footer.append(&limits_switch);
        data.append(&limits_footer);

        // Update interval
        let interval_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(12)
            .css_classes(["kairo-card"])
            .build();
        let interval_text = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .build();
        interval_text.append(
            &Label::builder()
                .label("Update interval")
                .halign(Align::Start)
                .css_classes(["kairo-strong"])
                .build(),
        );
        let interval_note = Label::builder()
            .halign(Align::Start)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label", "caption"])
            .build();
        interval_text.append(&interval_note);
        let interval_spin = SpinButton::with_range(1.0, 3600.0, 1.0);
        interval_spin.set_valign(Align::Center);
        interval_spin.set_numeric(true);
        interval_spin.set_width_chars(6);
        let interval_unit = DropDown::from_strings(&INTERVAL_UNITS.map(|(label, _)| label));
        interval_unit.set_valign(Align::Center);
        interval_row.append(&interval_text);
        interval_row.append(&interval_spin);
        interval_row.append(&interval_unit);
        data.append(&interval_row);
        stack.add_named(&data, Some("data"));

        content.append(&stack);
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

        let w = Rc::new(Widgets {
            stack,
            empty_title,
            empty_body,
            enable_btn: enable_btn.clone(),
            limits_card,
            limits_body,
            limits_empty,
            five_hour,
            weekly,
            limits_chart,
            limits_caption,
            today,
            week,
            month,
            chart,
            chart_caption,
            mix,
            models_box,
            sessions_grid,
            footnote,
            topbar_switch,
            limits_switch,
            interval_spin,
            interval_unit,
            interval_note,
        });

        let tab = Self {
            root,
            client,
            toast,
            w,
            days,
            limit_history,
            last_generated: Rc::new(Cell::new(0)),
            syncing_switch: Rc::new(Cell::new(false)),
            just_enabled: Rc::new(Cell::new(None)),
        };

        let t = tab.clone();
        enable_btn.connect_clicked(move |_| {
            match t
                .client
                .set_feature_enabled(KairoFeature::AiUsage.descriptor().id, true)
            {
                Ok(()) => {
                    t.just_enabled.set(Some(Instant::now()));
                    t.notify("AI Usage enabled — reading Claude Code logs…");
                }
                Err(e) => t.notify(&format!("Could not enable AI Usage: {e}")),
            }
            t.last_generated.set(0);
            t.refresh(None);
        });

        let t = tab.clone();
        tab.w
            .interval_spin
            .connect_value_changed(move |_| t.save_interval(false));
        let t = tab.clone();
        tab.w
            .interval_unit
            .connect_selected_notify(move |_| t.save_interval(true));

        for (sw, widget) in [
            (&tab.w.topbar_switch, TopBarWidget::AiUsage),
            (&tab.w.limits_switch, TopBarWidget::AiLimits),
        ] {
            let t = tab.clone();
            sw.connect_active_notify(move |sw| t.set_top_bar_item(widget, sw.is_active()));
        }

        tab
    }

    /// Shows `ms` in the interval controls without saving anything.
    fn show_interval(&self, ms: u64) {
        let w = &self.w;
        let unit = interval_unit_for(ms);
        let (min, max, step) = interval_range(unit);
        self.syncing_switch.set(true);
        w.interval_unit.set_selected(unit as u32);
        w.interval_spin.set_range(min, max);
        w.interval_spin.set_increments(step, step * 10.0);
        w.interval_spin
            .set_value((ms / INTERVAL_UNITS[unit].1) as f64);
        self.syncing_switch.set(false);
        set_text_if_changed(&w.interval_note, &interval_note(ms));
    }

    /// Saves the interval the controls show. After a unit change the old duration is
    /// kept as closely as the new unit allows (20 seconds becomes 20000 ms).
    fn save_interval(&self, unit_changed: bool) {
        if self.syncing_switch.get() {
            return;
        }
        let Ok(mut cfg) = self.client.config() else {
            return;
        };
        let w = &self.w;
        let unit = (w.interval_unit.selected() as usize).min(INTERVAL_UNITS.len() - 1);
        let per = INTERVAL_UNITS[unit].1;
        let (min, max, step) = interval_range(unit);
        let value = if unit_changed {
            (cfg.ai_usage.refresh_interval_ms as f64 / per as f64).round()
        } else {
            w.interval_spin.value()
        }
        .clamp(min, max);
        self.syncing_switch.set(true);
        w.interval_spin.set_range(min, max);
        w.interval_spin.set_increments(step, step * 10.0);
        w.interval_spin.set_value(value);
        self.syncing_switch.set(false);

        let ms = (value as u64 * per)
            .clamp(AiUsageConfig::MIN_REFRESH_MS, AiUsageConfig::MAX_REFRESH_MS);
        set_text_if_changed(&w.interval_note, &interval_note(ms));
        if cfg.ai_usage.refresh_interval_ms == ms {
            return;
        }
        cfg.ai_usage.refresh_interval_ms = ms;
        if self.client.save_config(&cfg).is_err() {
            self.notify("Could not save the update interval");
        }
    }

    fn set_top_bar_item(&self, widget: TopBarWidget, show: bool) {
        if self.syncing_switch.get() {
            return;
        }
        let Ok(mut cfg) = self.client.config() else {
            return;
        };
        let has = cfg.top_bar.widgets.contains(&widget);
        if show && !has {
            cfg.top_bar.widgets.push(widget);
        } else if !show && has {
            cfg.top_bar.widgets.retain(|w| *w != widget);
        } else {
            return;
        }
        if self.client.save_config(&cfg).is_err() {
            self.notify("Could not update the top bar");
        }
    }

    fn notify(&self, msg: &str) {
        self.toast.add_toast(adw::Toast::new(msg));
    }

    /// Pulls the latest summary. `cfg` is the cached config when available.
    pub fn refresh(&self, cfg: Option<&KairoConfig>) {
        let fetched;
        let cfg = match cfg {
            Some(c) => c,
            None => match self.client.config() {
                Ok(c) => {
                    fetched = c;
                    &fetched
                }
                Err(_) => return,
            },
        };
        let w = &self.w;

        self.syncing_switch.set(true);
        w.topbar_switch
            .set_active(cfg.top_bar.widgets.contains(&TopBarWidget::AiUsage));
        w.limits_switch
            .set_active(cfg.top_bar.widgets.contains(&TopBarWidget::AiLimits));
        self.syncing_switch.set(false);
        let ms = cfg.ai_usage.refresh_interval_ms;
        let shown = w.interval_spin.value() as u64
            * INTERVAL_UNITS[(w.interval_unit.selected() as usize).min(2)].1;
        // Leave the controls alone while someone is typing in them.
        if shown != ms && !w.interval_spin.has_focus() {
            self.show_interval(ms);
        }

        let enabled = cfg.is_enabled(KairoFeature::AiUsage)
            || self
                .just_enabled
                .get()
                .is_some_and(|t| t.elapsed() < Duration::from_secs(10));
        if !enabled {
            self.last_generated.set(0);
            set_text_if_changed(&w.empty_title, "Track your AI coding usage");
            set_text_if_changed(
                &w.empty_body,
                "Kairo can total the tokens and estimated cost of your Claude Code sessions \
                 by reading its log files on this computer. Nothing is uploaded and the logs \
                 are never modified.",
            );
            w.enable_btn.set_visible(true);
            w.stack.set_visible_child_name("empty");
            return;
        }

        let summary = match self.client.ai_usage() {
            Ok(Some(s)) => s,
            Ok(None) => {
                set_text_if_changed(&w.empty_title, "Reading Claude Code logs…");
                set_text_if_changed(&w.empty_body, "The first scan takes a moment.");
                self.show_empty_without_button();
                return;
            }
            Err(_) => return,
        };

        if summary.sources.is_empty() || summary.last_30_days.requests == 0 {
            set_text_if_changed(&w.empty_title, "No Claude Code activity yet");
            set_text_if_changed(
                &w.empty_body,
                if summary.sources.is_empty() {
                    "No logs were found in ~/.claude/projects. Usage appears here after you \
                     run Claude Code on this computer."
                } else {
                    "No sessions in the last 30 days. New activity appears here within seconds."
                },
            );
            self.show_empty_without_button();
            return;
        }

        if summary.generated_ms == self.last_generated.get() {
            return;
        }
        self.last_generated.set(summary.generated_ms);
        w.stack.set_visible_child_name("data");
        self.render(&summary);
    }

    fn show_empty_without_button(&self) {
        self.last_generated.set(0);
        self.w.enable_btn.set_visible(false);
        self.w.stack.set_visible_child_name("empty");
    }

    fn render(&self, s: &AiUsageSummary) {
        let w = &self.w;
        let now = s.generated_ms;

        self.render_limits(s.plan_limits.as_ref(), now);

        fill_window(&w.today, &s.today);
        fill_window(&w.week, &s.last_7_days);
        fill_window(&w.month, &s.last_30_days);
        let active = s
            .last_activity_ms
            .is_some_and(|t| now - t <= kairo_core::ai_usage::ACTIVE_WINDOW_MS);
        if active {
            w.today.card.set_badge(
                &format!("Active · {} last hour", format_usd(s.last_hour.cost_usd)),
                Level::Ok,
            );
        } else {
            w.today.card.set_badge("", Level::Neutral);
        }
        w.week.card.set_badge(
            &format!("{} / day", format_usd(s.last_7_days.cost_usd / 7.0)),
            Level::Neutral,
        );
        w.month.card.set_badge(
            &format!("{} / day", format_usd(s.last_30_days.cost_usd / 30.0)),
            Level::Neutral,
        );

        // Daily chart
        *self.days.borrow_mut() = s.daily.clone();
        w.chart.queue_draw();
        let peak = s
            .daily
            .iter()
            .max_by(|a, b| a.totals.cost_usd.total_cmp(&b.totals.cost_usd));
        let active_days = s.daily.iter().filter(|d| d.totals.requests > 0).count();
        set_text_if_changed(
            &w.chart_caption,
            &match peak {
                Some(p) if p.totals.cost_usd > 0.0 => format!(
                    "Last {} days · busiest {} ({}) · active on {active_days} days",
                    s.daily.len(),
                    short_date(&p.date),
                    format_usd(p.totals.cost_usd)
                ),
                _ => format!("Last {} days", s.daily.len()),
            },
        );

        // Token mix
        let t = &s.last_30_days;
        let total = t.total_tokens().max(1) as f64;
        let parts = [
            t.input_tokens,
            t.output_tokens,
            t.cache_write_tokens,
            t.cache_read_tokens,
        ];
        for (row, n) in w.mix.iter().zip(parts) {
            let frac = n as f64 / total;
            set_meter(&row.bar, frac, Level::Neutral);
            row.bar.remove_css_class("neutral");
            row.bar.add_css_class("ai");
            set_text_if_changed(
                &row.value,
                &format!("{} · {:.0}%", format_tokens(n), frac * 100.0),
            );
        }

        // Models
        clear_box(&w.models_box);
        let model_total = s.last_30_days.cost_usd.max(1e-9);
        for m in &s.models {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(14)
                .css_classes(["kairo-list-row"])
                .build();
            let name = Label::builder()
                .label(&m.display_name)
                .halign(Align::Start)
                .width_chars(12)
                .xalign(0.0)
                .tooltip_text(&m.model)
                .css_classes(["kairo-strong"])
                .build();
            let bar = meter();
            set_meter(&bar, m.totals.cost_usd / model_total, Level::Neutral);
            bar.remove_css_class("neutral");
            bar.add_css_class("ai");
            let detail = Label::builder()
                .label(format!(
                    "{} tokens · {} requests",
                    format_tokens(m.totals.total_tokens()),
                    m.totals.requests
                ))
                .halign(Align::End)
                .css_classes(["dim-label", "numeric", "caption"])
                .build();
            let cost = Label::builder()
                .label(if s.unpriced_models.contains(&m.model) {
                    "no price".to_string()
                } else {
                    format_usd(m.totals.cost_usd)
                })
                .width_chars(8)
                .xalign(1.0)
                .css_classes(["kairo-stat-value", "numeric"])
                .build();
            row.append(&name);
            row.append(&bar);
            row.append(&detail);
            row.append(&cost);
            w.models_box.append(&row);
        }

        // Sessions
        let g = &w.sessions_grid;
        while let Some(c) = g.first_child() {
            g.remove(&c);
        }
        for (i, h) in [
            "Project",
            "Model",
            "Last active",
            "Duration",
            "Tokens",
            "Cost",
        ]
        .iter()
        .enumerate()
        {
            g.attach(
                &Label::builder()
                    .label(*h)
                    .xalign(if i < 2 { 0.0 } else { 1.0 })
                    .hexpand(i == 0)
                    .css_classes(["kairo-stat-key"])
                    .build(),
                i as i32,
                0,
                1,
                1,
            );
        }
        for (r, sess) in s.sessions.iter().take(8).enumerate() {
            let project = if sess.project.is_empty() {
                "(unknown)".to_string()
            } else {
                sess.project.clone()
            };
            let cells = [
                project,
                model_display_name(&sess.model),
                relative_time(now, sess.last_ms),
                duration_text(sess.last_ms - sess.first_ms),
                format_tokens(sess.totals.total_tokens()),
                format_usd(sess.totals.cost_usd),
            ];
            for (c, text) in cells.iter().enumerate() {
                let l = Label::builder()
                    .label(text)
                    .xalign(if c < 2 { 0.0 } else { 1.0 })
                    .hexpand(c == 0)
                    .ellipsize(EllipsizeMode::End)
                    .css_classes(["numeric", "kairo-cell"])
                    .build();
                if c == 0 {
                    l.add_css_class("kairo-strong");
                    l.set_tooltip_text(Some(&sess.session_id));
                } else if c == 1 || c == 3 {
                    l.add_css_class("dim-label");
                }
                g.attach(&l, c as i32, r as i32 + 1, 1, 1);
            }
        }

        let mut note = String::from(
            "Costs are estimates at Anthropic API list prices (cache reads and writes, \
             1-hour cache and fast mode included). Pro and Max plans are not billed per \
             token. Read locally from ",
        );
        note.push_str(&s.sources.join(", "));
        note.push('.');
        if !s.unpriced_models.is_empty() {
            note.push_str(&format!(
                " No price known for: {}.",
                s.unpriced_models.join(", ")
            ));
        }
        set_text_if_changed(&w.footnote, &note);
    }
}

impl AiTab {
    fn render_limits(&self, limits: Option<&AiPlanLimits>, now: i64) {
        let w = &self.w;
        let Some(p) = limits else {
            w.limits_body.set_visible(false);
            w.limits_empty.set_visible(true);
            w.limits_card.set_badge("Not available", Level::Neutral);
            *self.limit_history.borrow_mut() = LimitHistory::default();
            return;
        };
        w.limits_body.set_visible(true);
        w.limits_empty.set_visible(false);

        fill_limit(&w.five_hour, p.five_hour_now(now));
        fill_limit(&w.weekly, p.seven_day_now(now));

        let age_ms = (now - p.latest.ts_ms).max(0);
        let stale = age_ms > 45 * 60_000;
        w.limits_card.set_badge(
            &format!("Updated {}", ago(age_ms)),
            if stale { Level::Warn } else { Level::Neutral },
        );
        let mut caption = String::from(
            "From the Claude desktop app, which checks about every 15 minutes while it is open. \
             Covers all Claude use on your plan: chat, Claude Code and the desktop app.",
        );
        if p.five_hour_now(now).is_none() && p.latest.five_hour_pct.is_some() {
            caption.push_str(" The 5-hour window has rolled over since the last reading.");
        } else if stale {
            caption.push_str(" Open the desktop app for a fresh reading.");
        }
        set_text_if_changed(&w.limits_caption, &caption);

        *self.limit_history.borrow_mut() = LimitHistory {
            samples: p.history.clone(),
            now_ms: now,
        };
        w.limits_chart.queue_draw();
    }
}

fn limit_column(parent: &GtkBox, title: &str, subtitle: &str) -> LimitColumn {
    let col = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(6)
        .build();
    let head = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .build();
    head.append(
        &Label::builder()
            .label(title)
            .halign(Align::Start)
            .css_classes(["kairo-strong"])
            .build(),
    );
    head.append(
        &Label::builder()
            .label(subtitle)
            .halign(Align::Start)
            .hexpand(true)
            .ellipsize(EllipsizeMode::End)
            .css_classes(["dim-label", "caption"])
            .build(),
    );
    let value = BigValue::new();
    let bar = meter();
    col.append(&head);
    col.append(&value.root);
    col.append(&bar);
    parent.append(&col);
    LimitColumn { value, bar }
}

fn fill_limit(col: &LimitColumn, pct: Option<f64>) {
    match pct {
        Some(p) => {
            let level = Level::from_thresholds(p as f32, 75.0, 90.0);
            col.value.set(&format!("{p:.0}"), "% used");
            col.value.set_level(level);
            set_meter(&col.bar, p / 100.0, level);
        }
        None => {
            col.value.set("—", "");
            col.value.set_level(Level::Neutral);
            set_meter(&col.bar, 0.0, Level::Neutral);
        }
    }
}

fn interval_note(ms: u64) -> String {
    let every = match ms {
        ms if ms.is_multiple_of(60_000) => {
            let m = ms / 60_000;
            if m == 1 {
                "minute".to_string()
            } else {
                format!("{m} minutes")
            }
        }
        ms if ms.is_multiple_of(1000) => {
            let s = ms / 1000;
            if s == 1 {
                "second".to_string()
            } else {
                format!("{s} seconds")
            }
        }
        ms => format!("{ms} ms"),
    };
    let mut note = format!(
        "Kairo re-reads Claude Code's logs and the plan limits every {every}. \
         Plan limits themselves change only when the desktop app checks, about every 15 minutes."
    );
    if ms < 1000 {
        note.push_str(" The top bar and this page still redraw once a second.");
    }
    note
}

fn ago(ms: i64) -> String {
    let min = ms / 60_000;
    match min {
        0 => "just now".to_string(),
        1..=59 => format!("{min} min ago"),
        60..=2879 => format!("{} h ago", min / 60),
        _ => format!("{} days ago", min / 1440),
    }
}

/// Both limits over the last 24 hours. Lines break where the desktop app was closed.
fn draw_limit_history(
    area: &DrawingArea,
    cr: &cairo::Context,
    w: f64,
    h: f64,
    hist: &LimitHistory,
) {
    if w <= 40.0 || h <= 30.0 {
        return;
    }
    let fg = area.color();
    let (fr, fgc, fb) = (fg.red() as f64, fg.green() as f64, fg.blue() as f64);
    let (left, right, top, bottom) = (30.0, 4.0, 6.0, 16.0);
    let plot_w = w - left - right;
    let plot_h = h - top - bottom;
    let start = hist.now_ms - CHART_SPAN_MS;
    let x_of = |t: i64| left + ((t - start) as f64 / CHART_SPAN_MS as f64).clamp(0.0, 1.0) * plot_w;
    let y_of = |p: f64| top + plot_h * (1.0 - p / 100.0);

    // Guides at 0 / 50 / 100 %.
    cr.set_line_width(1.0);
    cr.set_font_size(9.0);
    for pct in [0.0, 50.0, 100.0] {
        let y = y_of(pct).round() + 0.5;
        cr.set_source_rgba(fr, fgc, fb, if pct == 0.0 { 0.18 } else { 0.08 });
        cr.move_to(left, y);
        cr.line_to(w - right, y);
        let _ = cr.stroke();
        cr.set_source_rgba(fr, fgc, fb, 0.45);
        cr.move_to(2.0, y + 3.0);
        let _ = cr.show_text(&format!("{pct:.0}%"));
    }
    // Hour labels every 6 hours.
    cr.set_source_rgba(fr, fgc, fb, 0.45);
    for (i, label) in ["24h ago", "18h", "12h", "6h", "now"].iter().enumerate() {
        let x = left + plot_w * i as f64 / 4.0;
        let ext_w = cr.text_extents(label).map(|e| e.width()).unwrap_or(0.0);
        let x = (x - ext_w / 2.0).clamp(left, w - right - ext_w);
        cr.move_to(x, h - 3.0);
        let _ = cr.show_text(label);
    }

    // A reading stands for the next ~15 min; longer gaps mean no data.
    const GAP_MS: i64 = 40 * 60_000;
    let series: [(LimitGetter, (f64, f64, f64)); 2] = [
        (|s| s.seven_day_pct, WEEK_RGB),
        (|s| s.five_hour_pct, AI_RGB),
    ];
    for (get, (r, g, b)) in series {
        cr.set_source_rgba(r, g, b, 0.95);
        cr.set_line_width(2.0);
        cr.set_line_join(cairo::LineJoin::Round);
        let mut prev: Option<(i64, f64)> = None;
        for s in hist.samples.iter().filter(|s| s.ts_ms >= start) {
            let Some(v) = get(s) else {
                prev = None;
                continue;
            };
            let (x, y) = (x_of(s.ts_ms), y_of(v));
            match prev {
                Some((pt, _)) if s.ts_ms - pt <= GAP_MS => cr.line_to(x, y),
                _ => {
                    let _ = cr.stroke();
                    cr.move_to(x, y);
                    cr.line_to(x + 0.01, y);
                }
            }
            prev = Some((s.ts_ms, v));
        }
        let _ = cr.stroke();
    }

    // Legend.
    let mut lx = left + 6.0;
    for (name, (r, g, b)) in [("5-hour", AI_RGB), ("Weekly", WEEK_RGB)] {
        cr.set_source_rgba(r, g, b, 1.0);
        cr.rectangle(lx, top + 2.0, 10.0, 3.0);
        let _ = cr.fill();
        cr.set_source_rgba(fr, fgc, fb, 0.7);
        cr.move_to(lx + 14.0, top + 7.0);
        let _ = cr.show_text(name);
        lx += 14.0 + cr.text_extents(name).map(|e| e.width()).unwrap_or(30.0) + 14.0;
    }
}

fn window_card(title: &str, accent: &str) -> WindowCard {
    let c = card(title, &["kairo-ai-symbolic", "starred-symbolic"], accent);
    let value = BigValue::new();
    let (row, stats) = stat_row(&["Tokens", "Requests", "Output"]);
    c.root.append(&value.root);
    c.root.append(&row);
    WindowCard {
        card: c,
        value,
        stats,
    }
}

fn fill_window(wc: &WindowCard, t: &AiUsageTotals) {
    let usd = format_usd(t.cost_usd);
    wc.value.set(&usd, "est.");
    set_text_if_changed(&wc.stats[0], &format_tokens(t.total_tokens()));
    set_text_if_changed(&wc.stats[1], &t.requests.to_string());
    set_text_if_changed(&wc.stats[2], &format_tokens(t.output_tokens));
}

fn short_date(iso: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut it = iso.split('-').skip(1);
    match (
        it.next().and_then(|m| m.parse::<usize>().ok()),
        it.next().and_then(|d| d.parse::<u32>().ok()),
    ) {
        (Some(m @ 1..=12), Some(d)) => format!("{} {d}", MONTHS[m - 1]),
        _ => iso.to_string(),
    }
}

fn relative_time(now_ms: i64, ts_ms: i64) -> String {
    let mins = (now_ms - ts_ms).max(0) / 60_000;
    match mins {
        0 => "just now".to_string(),
        1..=59 => format!("{mins} min ago"),
        60..=1439 => format!("{} h ago", mins / 60),
        1440..=2879 => "yesterday".to_string(),
        _ => format!("{} days ago", mins / 1440),
    }
}

fn duration_text(ms: i64) -> String {
    let mins = ms.max(0) / 60_000;
    if mins < 1 {
        "<1 min".to_string()
    } else if mins < 60 {
        format!("{mins} min")
    } else {
        format!("{}h {:02}m", mins / 60, mins % 60)
    }
}

fn draw_bars(area: &DrawingArea, cr: &cairo::Context, w: f64, h: f64, days: &[AiDayUsage]) {
    if w <= 8.0 || h <= 30.0 || days.is_empty() {
        return;
    }
    let fg = area.color();
    let (fr, fgc, fb) = (fg.red() as f64, fg.green() as f64, fg.blue() as f64);
    let label_h = 16.0;
    let top = 14.0;
    let plot_h = h - label_h - top;
    let max = days
        .iter()
        .map(|d| d.totals.cost_usd)
        .fold(0.0_f64, f64::max)
        .max(0.01);

    // Guides at 50% and 100% of the peak, labelled with their dollar value.
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    cr.set_font_size(10.0);
    cr.set_line_width(1.0);
    for frac in [0.5, 1.0] {
        let y = (top + plot_h * (1.0 - frac)).round() + 0.5;
        cr.set_source_rgba(fr, fgc, fb, 0.08);
        cr.move_to(0.0, y);
        cr.line_to(w, y);
        let _ = cr.stroke();
        cr.set_source_rgba(fr, fgc, fb, 0.45);
        cr.move_to(2.0, y - 3.0);
        let _ = cr.show_text(&format_usd(max * frac));
    }

    let n = days.len() as f64;
    let slot = w / n;
    let bar_w = (slot * 0.62).clamp(4.0, 34.0);
    let (r, g, b) = AI_RGB;
    for (i, d) in days.iter().enumerate() {
        let x = slot * i as f64 + (slot - bar_w) / 2.0;
        let v = d.totals.cost_usd;
        let is_today = i + 1 == days.len();
        if v > 0.0 {
            let bh = (plot_h * v / max).max(2.0);
            let y = top + plot_h - bh;
            rounded_top_rect(cr, x, y, bar_w, bh, (bar_w / 2.0).min(4.0));
            cr.set_source_rgba(r, g, b, if is_today { 1.0 } else { 0.62 });
            let _ = cr.fill();
        } else {
            cr.set_source_rgba(fr, fgc, fb, 0.10);
            cr.rectangle(x, top + plot_h - 2.0, bar_w, 2.0);
            let _ = cr.fill();
        }

        // Day-of-month under every other bar (and always under today).
        if is_today || (days.len() - 1 - i).is_multiple_of(2) {
            let label = d
                .date
                .rsplit('-')
                .next()
                .unwrap_or("")
                .trim_start_matches('0');
            let text = if is_today { "Today" } else { label };
            if let Ok(ext) = cr.text_extents(text) {
                let tx = (x + bar_w / 2.0 - ext.width() / 2.0).clamp(0.0, w - ext.width());
                cr.set_source_rgba(fr, fgc, fb, if is_today { 0.85 } else { 0.5 });
                cr.move_to(tx, h - 3.0);
                let _ = cr.show_text(text);
            }
        }
    }
}

fn rounded_top_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(h);
    cr.new_sub_path();
    cr.move_to(x, y + h);
    cr.line_to(x, y + r);
    cr.arc(
        x + r,
        y + r,
        r,
        std::f64::consts::PI,
        1.5 * std::f64::consts::PI,
    );
    cr.line_to(x + w - r, y);
    cr.arc(x + w - r, y + r, r, 1.5 * std::f64::consts::PI, 0.0);
    cr.line_to(x + w, y + h);
    cr.close_path();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_shows_in_largest_whole_unit() {
        assert_eq!(interval_unit_for(250), 0); // 250 ms
        assert_eq!(interval_unit_for(1500), 0); // 1500 ms
        assert_eq!(interval_unit_for(20_000), 1); // 20 seconds
        assert_eq!(interval_unit_for(90_000), 1); // 90 seconds
        assert_eq!(interval_unit_for(300_000), 2); // 5 minutes
        // Ranges never allow less than the daemon's minimum or more than an hour.
        assert_eq!(interval_range(0).0, 250.0);
        assert_eq!(interval_range(1), (1.0, 3600.0, 1.0));
        assert_eq!(interval_range(2), (1.0, 60.0, 1.0));
        assert!(interval_note(500).contains("500 ms"));
        assert!(interval_note(60_000).contains("every minute"));
    }
}
