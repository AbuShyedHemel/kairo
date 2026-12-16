// SPDX-License-Identifier: GPL-3.0-or-later

use gtk4::DrawingArea;
use gtk4::cairo;
use gtk4::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

pub type Rgb = (f64, f64, f64);

/// How the vertical axis is scaled.
#[derive(Clone, Copy)]
pub enum Scale {
    /// Values are percentages in `0..=100`.
    Percent,
    /// Scale to the largest value currently shown (with a floor so idle traffic
    /// does not look like a full-height spike).
    Auto { floor: f32 },
}

struct Series {
    color: Rgb,
    data: Vec<f32>,
}

struct Inner {
    series: Vec<Series>,
    scale: Scale,
    capacity: usize,
}

/// Lightweight Cairo area chart. Draws only when data changes (`queue_draw`), keeps
/// no per-frame allocations, and supports one or more overlaid series.
#[derive(Clone)]
pub struct Sparkline {
    pub widget: DrawingArea,
    inner: Rc<RefCell<Inner>>,
}

impl Sparkline {
    pub fn with_series(colors: &[Rgb], scale: Scale, capacity: usize, height: i32) -> Self {
        let inner = Rc::new(RefCell::new(Inner {
            series: colors
                .iter()
                .map(|&color| Series {
                    color,
                    data: Vec::with_capacity(capacity),
                })
                .collect(),
            scale,
            capacity: capacity.max(2),
        }));
        let area = DrawingArea::builder()
            .content_height(height)
            .hexpand(true)
            .css_classes(["kairo-chart"])
            .build();

        let draw_inner = inner.clone();
        area.set_draw_func(move |area, cr, width, height| {
            draw(area, cr, width as f64, height as f64, &draw_inner.borrow());
        });

        Self {
            widget: area,
            inner,
        }
    }

    /// Replace the first series with a full history (used for daemon-provided history).
    pub fn update(&self, values: &[f32]) {
        self.set_series(0, values);
    }

    pub fn set_series(&self, idx: usize, values: &[f32]) {
        {
            let mut inner = self.inner.borrow_mut();
            let cap = inner.capacity;
            if let Some(s) = inner.series.get_mut(idx) {
                if s.data == values {
                    return;
                }
                s.data.clear();
                let skip = values.len().saturating_sub(cap);
                s.data.extend_from_slice(&values[skip..]);
            }
        }
        self.widget.queue_draw();
    }

    /// Append one sample to a series (used for UI-side histories such as network rates).
    pub fn push(&self, idx: usize, value: f32) {
        {
            let mut inner = self.inner.borrow_mut();
            let cap = inner.capacity;
            if let Some(s) = inner.series.get_mut(idx) {
                if s.data.len() >= cap {
                    s.data.remove(0);
                }
                s.data.push(value);
            }
        }
        self.widget.queue_draw();
    }
}

fn draw(area: &DrawingArea, cr: &cairo::Context, w: f64, h: f64, inner: &Inner) {
    if w <= 4.0 || h <= 4.0 {
        return;
    }
    let fg = area.color();
    let (fr, fgc, fb) = (fg.red() as f64, fg.green() as f64, fg.blue() as f64);

    // Faint horizontal guides at 25/50/75%.
    cr.set_line_width(1.0);
    cr.set_source_rgba(fr, fgc, fb, 0.07);
    for frac in [0.25, 0.5, 0.75] {
        let y = (h * frac).round() + 0.5;
        cr.move_to(0.0, y);
        cr.line_to(w, y);
    }
    let _ = cr.stroke();

    let max = match inner.scale {
        Scale::Percent => 100.0,
        Scale::Auto { floor } => {
            inner
                .series
                .iter()
                .flat_map(|s| s.data.iter().copied())
                .fold(floor, f32::max)
                * 1.15
        }
    } as f64;

    let pad_top = 3.0;
    let usable = h - pad_top - 1.5;
    let cap = inner.capacity;
    let step = w / (cap - 1) as f64;

    for s in &inner.series {
        let n = s.data.len();
        let (r, g, b) = s.color;
        if n < 2 {
            continue;
        }
        // Right-align so the newest sample is always at the right edge and the chart
        // scrolls in from the left while history fills up.
        let x0 = w - (n - 1) as f64 * step;
        let point = |i: usize, v: f32| {
            let norm = (v.max(0.0) as f64 / max).clamp(0.0, 1.0);
            (x0 + i as f64 * step, pad_top + (1.0 - norm) * usable)
        };

        // Fill with a vertical gradient.
        let (sx, sy) = point(0, s.data[0]);
        cr.move_to(sx, h);
        cr.line_to(sx, sy);
        for (i, &v) in s.data.iter().enumerate().skip(1) {
            let (x, y) = point(i, v);
            cr.line_to(x, y);
        }
        cr.line_to(w, h);
        cr.close_path();
        let grad = cairo::LinearGradient::new(0.0, pad_top, 0.0, h);
        grad.add_color_stop_rgba(0.0, r, g, b, 0.28);
        grad.add_color_stop_rgba(1.0, r, g, b, 0.02);
        let _ = cr.set_source(&grad);
        let _ = cr.fill();

        // Line.
        cr.set_line_join(cairo::LineJoin::Round);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.move_to(sx, sy);
        for (i, &v) in s.data.iter().enumerate().skip(1) {
            let (x, y) = point(i, v);
            cr.line_to(x, y);
        }
        cr.set_source_rgba(r, g, b, 1.0);
        cr.set_line_width(1.75);
        let _ = cr.stroke();

        // Highlight the latest value.
        let (lx, ly) = point(n - 1, s.data[n - 1]);
        cr.arc(lx - 1.5, ly, 2.75, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }
}
