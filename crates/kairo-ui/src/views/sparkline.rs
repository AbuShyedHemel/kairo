// SPDX-License-Identifier: GPL-3.0-or-later

use gtk4::DrawingArea;
use gtk4::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct Sparkline {
    pub widget: DrawingArea,
    data: Rc<RefCell<Vec<f32>>>,
}

impl Sparkline {
    pub fn new(color: (f64, f64, f64)) -> Self {
        let data: Rc<RefCell<Vec<f32>>> = Rc::new(RefCell::new(Vec::new()));
        let area = DrawingArea::builder()
            .content_height(46)
            .hexpand(true)
            .build();

        let data_draw = data.clone();
        area.set_draw_func(move |_area, cr, width, height| {
            let w = width as f64;
            let h = height as f64;
            let samples = data_draw.borrow();
            if samples.len() < 2 || w <= 2.0 || h <= 2.0 {
                cr.set_source_rgba(color.0, color.1, color.2, 0.15);
                cr.move_to(0.0, h - 2.0);
                cr.line_to(w, h - 2.0);
                let _ = cr.stroke();
                return;
            }

            let n = samples.len();
            let step = w / (n - 1) as f64;

            cr.move_to(0.0, h);
            for (i, &val) in samples.iter().enumerate() {
                let x = i as f64 * step;
                let norm = (val.clamp(0.0, 100.0) as f64) / 100.0;
                let y = h - 3.0 - norm * (h - 6.0);
                cr.line_to(x, y);
            }
            cr.line_to(w, h);
            cr.close_path();
            cr.set_source_rgba(color.0, color.1, color.2, 0.16);
            let _ = cr.fill();

            for (i, &val) in samples.iter().enumerate() {
                let x = i as f64 * step;
                let norm = (val.clamp(0.0, 100.0) as f64) / 100.0;
                let y = h - 3.0 - norm * (h - 6.0);
                if i == 0 {
                    cr.move_to(x, y);
                } else {
                    cr.line_to(x, y);
                }
            }
            cr.set_source_rgba(color.0, color.1, color.2, 0.95);
            cr.set_line_width(2.0);
            let _ = cr.stroke();
        });

        Self { widget: area, data }
    }

    pub fn update(&self, values: &[f32]) {
        *self.data.borrow_mut() = values.to_vec();
        self.widget.queue_draw();
    }
}
