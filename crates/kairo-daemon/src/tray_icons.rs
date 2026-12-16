// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

const ICON_SIZE: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuIcon {
    Cpu,
    Memory,
    Temperature,
    NetworkDown,
    NetworkUp,
    Disk,
    Battery,
    KeepAwake(bool),
    Mic(bool),
    Clipboard,
    Ai,
    Audio,
    Brightness,
    Tools,
    Hide,
    Settings,
    Quit,
    Hub,
}

/// Returns cached 24x24 RGBA PNG bytes suitable for DBusMenu `icon-data`.
pub fn menu_icon_png(kind: MenuIcon) -> Vec<u8> {
    static CPU: OnceLock<Vec<u8>> = OnceLock::new();
    static RAM: OnceLock<Vec<u8>> = OnceLock::new();
    static TEMP: OnceLock<Vec<u8>> = OnceLock::new();
    static DOWN: OnceLock<Vec<u8>> = OnceLock::new();
    static UP: OnceLock<Vec<u8>> = OnceLock::new();
    static DISK: OnceLock<Vec<u8>> = OnceLock::new();
    static BAT: OnceLock<Vec<u8>> = OnceLock::new();
    static AWAKE_ON: OnceLock<Vec<u8>> = OnceLock::new();
    static AWAKE_OFF: OnceLock<Vec<u8>> = OnceLock::new();
    static MIC_LIVE: OnceLock<Vec<u8>> = OnceLock::new();
    static MIC_MUTE: OnceLock<Vec<u8>> = OnceLock::new();
    static CLIP: OnceLock<Vec<u8>> = OnceLock::new();
    static AI: OnceLock<Vec<u8>> = OnceLock::new();
    static AUDIO: OnceLock<Vec<u8>> = OnceLock::new();
    static BRIGHT: OnceLock<Vec<u8>> = OnceLock::new();
    static TOOLS: OnceLock<Vec<u8>> = OnceLock::new();
    static HIDE: OnceLock<Vec<u8>> = OnceLock::new();
    static SETTINGS: OnceLock<Vec<u8>> = OnceLock::new();
    static QUIT: OnceLock<Vec<u8>> = OnceLock::new();
    static HUB: OnceLock<Vec<u8>> = OnceLock::new();

    match kind {
        MenuIcon::Cpu => CPU.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Memory => RAM.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Temperature => TEMP.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::NetworkDown => DOWN.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::NetworkUp => UP.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Disk => DISK.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Battery => BAT.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::KeepAwake(true) => AWAKE_ON.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::KeepAwake(false) => AWAKE_OFF.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Mic(true) => MIC_MUTE.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Mic(false) => MIC_LIVE.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Clipboard => CLIP.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Ai => AI.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Audio => AUDIO.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Brightness => BRIGHT.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Tools => TOOLS.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Hide => HIDE.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Settings => SETTINGS.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Quit => QUIT.get_or_init(|| render_png(kind)).clone(),
        MenuIcon::Hub => HUB.get_or_init(|| render_png(kind)).clone(),
    }
}

struct Canvas {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            rgba: vec![0u8; w * h * 4],
        }
    }

    fn blend_px(&mut self, x: usize, y: usize, color: [u8; 3], cov: f32) {
        if x >= self.w || y >= self.h || cov <= 0.01 {
            return;
        }
        let cov = cov.clamp(0.0, 1.0);
        let idx = (y * self.w + x) * 4;
        let sa = cov;
        let da = self.rgba[idx + 3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.001 {
            return;
        }
        for c in 0..3 {
            let sc = color[c] as f32;
            let dc = self.rgba[idx + c] as f32;
            let blended = (sc * sa + dc * da * (1.0 - sa)) / out_a;
            self.rgba[idx + c] = blended.round().clamp(0.0, 255.0) as u8;
        }
        self.rgba[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    fn fill_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [u8; 3]) {
        for y in 0..self.h {
            for x in 0..self.w {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let dx = (x0 - px).max(px - x1).max(0.0);
                let dy = (y0 - py).max(py - y1).max(0.0);
                let d = (dx * dx + dy * dy).sqrt();
                if dx == 0.0 && dy == 0.0 {
                    let edge = (px - x0).min(x1 - px).min(py - y0).min(y1 - py).min(0.8);
                    self.blend_px(x, y, color, (edge + 0.5).clamp(0.0, 1.0));
                } else if d < 0.8 {
                    self.blend_px(x, y, color, 0.8 - d);
                }
            }
        }
    }

    fn stroke_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, color: [u8; 3]) {
        let half = thickness * 0.5;
        self.fill_rect(x0 - half, y0 - half, x1 + half, y0 + half, color);
        self.fill_rect(x0 - half, y1 - half, x1 + half, y1 + half, color);
        self.fill_rect(x0 - half, y0 - half, x0 + half, y1 + half, color);
        self.fill_rect(x1 - half, y0 - half, x1 + half, y1 + half, color);
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: [u8; 3]) {
        for y in 0..self.h {
            for x in 0..self.w {
                let dx = (x as f32 + 0.5) - cx;
                let dy = (y as f32 + 0.5) - cy;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = (r + 0.6 - d).clamp(0.0, 1.0);
                self.blend_px(x, y, color, cov);
            }
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, color: [u8; 3]) {
        let half = thickness * 0.5;
        for y in 0..self.h {
            for x in 0..self.w {
                let dx = (x as f32 + 0.5) - cx;
                let dy = (y as f32 + 0.5) - cy;
                let d = ((dx * dx + dy * dy).sqrt() - r).abs();
                let cov = (half + 0.6 - d).clamp(0.0, 1.0);
                self.blend_px(x, y, color, cov);
            }
        }
    }

    fn draw_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, color: [u8; 3]) {
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;
        let half = thickness * 0.5;
        for y in 0..self.h {
            for x in 0..self.w {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let t = if len_sq > 0.0001 {
                    (((px - x0) * vx + (py - y0) * vy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let proj_x = x0 + t * vx;
                let proj_y = y0 + t * vy;
                let d = ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt();
                let cov = (half + 0.6 - d).clamp(0.0, 1.0);
                self.blend_px(x, y, color, cov);
            }
        }
    }

    /// Subtle dark perimeter contrast shadow so icons remain visible on both light & dark themes.
    fn apply_contrast_halo(&mut self) {
        let orig = self.rgba.clone();
        let mut halo = vec![0u8; self.w * self.h * 4];
        for y in 0..self.h {
            for x in 0..self.w {
                let idx = (y * self.w + x) * 4;
                if orig[idx + 3] > 20 {
                    halo[idx] = orig[idx];
                    halo[idx + 1] = orig[idx + 1];
                    halo[idx + 2] = orig[idx + 2];
                    halo[idx + 3] = orig[idx + 3];
                    continue;
                }
                let mut max_neighbor = 0u8;
                for ny in y.saturating_sub(1)..=(y + 1).min(self.h - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(self.w - 1) {
                        max_neighbor = max_neighbor.max(orig[(ny * self.w + nx) * 4 + 3]);
                    }
                }
                if max_neighbor > 40 {
                    halo[idx] = 18;
                    halo[idx + 1] = 18;
                    halo[idx + 2] = 24;
                    halo[idx + 3] = (max_neighbor as f32 * 0.42) as u8;
                }
            }
        }
        self.rgba = halo;
    }
}

fn render_png(kind: MenuIcon) -> Vec<u8> {
    const FG: [u8; 3] = [242, 243, 247];
    const ACCENT_CYAN: [u8; 3] = [56, 189, 248];
    const ACCENT_TEAL: [u8; 3] = [45, 212, 191];
    const ACCENT_AMBER: [u8; 3] = [251, 191, 36];
    const ACCENT_RED: [u8; 3] = [248, 113, 113];

    let mut c = Canvas::new(ICON_SIZE, ICON_SIZE);
    match kind {
        MenuIcon::Cpu => {
            c.stroke_rect(5.5, 5.5, 18.5, 18.5, 2.0, FG);
            c.fill_rect(9.0, 9.0, 15.0, 15.0, ACCENT_CYAN);
            for p in [8.0, 12.0, 16.0] {
                c.draw_line(p, 2.0, p, 5.0, 1.8, FG);
                c.draw_line(p, 19.0, p, 22.0, 1.8, FG);
                c.draw_line(2.0, p, 5.0, p, 1.8, FG);
                c.draw_line(19.0, p, 22.0, p, 1.8, FG);
            }
        }
        MenuIcon::Memory => {
            c.stroke_rect(2.5, 6.0, 21.5, 16.0, 2.0, FG);
            for x in [5.5, 10.5, 15.5] {
                c.fill_rect(x, 8.8, x + 3.0, 13.2, ACCENT_TEAL);
            }
            for x in [4.5, 8.0, 12.0, 16.0, 19.5] {
                c.draw_line(x, 16.2, x, 19.5, 1.8, FG);
            }
        }
        MenuIcon::Temperature => {
            c.stroke_circle(12.0, 17.0, 4.2, 2.0, FG);
            c.stroke_rect(9.8, 3.0, 14.2, 13.5, 1.8, FG);
            c.fill_circle(12.0, 17.0, 2.6, ACCENT_AMBER);
            c.draw_line(12.0, 7.0, 12.0, 16.5, 2.0, ACCENT_AMBER);
        }
        MenuIcon::NetworkDown => {
            c.draw_line(12.0, 4.0, 12.0, 18.5, 2.4, ACCENT_CYAN);
            c.draw_line(6.0, 13.0, 12.0, 19.2, 2.4, ACCENT_CYAN);
            c.draw_line(18.0, 13.0, 12.0, 19.2, 2.4, ACCENT_CYAN);
            c.draw_line(5.0, 21.0, 19.0, 21.0, 2.0, FG);
        }
        MenuIcon::NetworkUp => {
            c.draw_line(12.0, 19.5, 12.0, 5.5, 2.4, ACCENT_TEAL);
            c.draw_line(6.0, 11.0, 12.0, 4.8, 2.4, ACCENT_TEAL);
            c.draw_line(18.0, 11.0, 12.0, 4.8, 2.4, ACCENT_TEAL);
            c.draw_line(5.0, 21.0, 19.0, 21.0, 2.0, FG);
        }
        MenuIcon::Disk => {
            c.stroke_rect(4.0, 4.0, 20.0, 20.0, 2.0, FG);
            c.draw_line(4.5, 15.0, 19.5, 15.0, 1.8, FG);
            c.fill_circle(12.0, 9.5, 2.3, ACCENT_CYAN);
            c.fill_circle(16.5, 17.5, 1.4, ACCENT_TEAL);
        }
        MenuIcon::Battery => {
            c.fill_rect(9.0, 2.2, 15.0, 4.2, FG);
            c.stroke_rect(5.5, 4.5, 18.5, 21.0, 2.0, FG);
            c.fill_rect(8.0, 8.5, 16.0, 18.5, ACCENT_TEAL);
        }
        MenuIcon::KeepAwake(active) => {
            let cup = if active { ACCENT_AMBER } else { FG };
            c.stroke_rect(4.5, 9.5, 16.5, 19.0, 2.0, cup);
            c.stroke_circle(18.0, 13.5, 2.4, 1.8, cup);
            c.draw_line(8.0, 4.0, 8.0, 7.5, 1.8, cup);
            c.draw_line(12.5, 3.0, 12.5, 7.5, 1.8, cup);
        }
        MenuIcon::Mic(muted) => {
            let body = if muted { ACCENT_RED } else { FG };
            c.fill_rect(9.5, 3.5, 14.5, 12.0, body);
            c.stroke_circle(12.0, 11.5, 5.2, 1.8, body);
            c.draw_line(12.0, 17.0, 12.0, 20.5, 2.0, body);
            c.draw_line(8.0, 20.5, 16.0, 20.5, 2.0, body);
            if muted {
                c.draw_line(4.0, 4.0, 20.0, 20.0, 2.4, ACCENT_RED);
            }
        }
        MenuIcon::Clipboard => {
            c.stroke_rect(4.5, 4.5, 19.5, 21.0, 2.0, FG);
            c.fill_rect(8.5, 2.5, 15.5, 5.8, ACCENT_CYAN);
            c.draw_line(8.0, 10.5, 16.0, 10.5, 2.0, FG);
            c.draw_line(8.0, 14.5, 15.5, 14.5, 2.0, FG);
            c.draw_line(8.0, 18.0, 13.0, 18.0, 2.0, FG);
        }
        MenuIcon::Ai => {
            const ACCENT_VIOLET: [u8; 3] = [192, 132, 252];
            // Four-point sparkle: long cross with a bright core, plus a small companion.
            c.draw_line(10.0, 2.5, 10.0, 19.5, 2.0, ACCENT_VIOLET);
            c.draw_line(1.5, 11.0, 18.5, 11.0, 2.0, ACCENT_VIOLET);
            c.draw_line(7.0, 8.0, 13.0, 14.0, 1.6, ACCENT_VIOLET);
            c.draw_line(13.0, 8.0, 7.0, 14.0, 1.6, ACCENT_VIOLET);
            c.fill_circle(10.0, 11.0, 2.6, FG);
            c.draw_line(19.0, 15.5, 19.0, 22.0, 1.6, FG);
            c.draw_line(15.8, 18.8, 22.2, 18.8, 1.6, FG);
        }
        MenuIcon::Audio => {
            c.fill_rect(4.0, 9.0, 8.5, 15.0, FG);
            c.draw_line(8.0, 9.0, 13.0, 5.0, 2.4, FG);
            c.draw_line(8.0, 15.0, 13.0, 19.0, 2.4, FG);
            c.draw_line(13.0, 5.0, 13.0, 19.0, 2.4, FG);
            c.draw_line(16.5, 8.5, 18.5, 12.0, 2.0, ACCENT_CYAN);
            c.draw_line(18.5, 12.0, 16.5, 15.5, 2.0, ACCENT_CYAN);
        }
        MenuIcon::Brightness => {
            c.fill_circle(12.0, 12.0, 4.2, ACCENT_AMBER);
            for (dx, dy) in [
                (0.0, -1.0),
                (0.0, 1.0),
                (-1.0, 0.0),
                (1.0, 0.0),
                (-0.7, -0.7),
                (0.7, -0.7),
                (-0.7, 0.7),
                (0.7, 0.7),
            ] {
                c.draw_line(
                    12.0 + dx * 6.4,
                    12.0 + dy * 6.4,
                    12.0 + dx * 9.0,
                    12.0 + dy * 9.0,
                    2.0,
                    ACCENT_AMBER,
                );
            }
        }
        MenuIcon::Tools => {
            c.draw_line(5.0, 19.0, 15.5, 8.5, 2.6, FG);
            c.stroke_circle(16.5, 7.5, 3.6, 2.0, ACCENT_CYAN);
        }
        MenuIcon::Hide => {
            c.stroke_circle(12.0, 12.0, 6.2, 2.0, FG);
            c.fill_circle(12.0, 12.0, 2.2, FG);
            c.draw_line(4.5, 19.5, 19.5, 4.5, 2.4, ACCENT_AMBER);
        }
        MenuIcon::Settings => {
            c.stroke_circle(12.0, 12.0, 4.8, 2.2, FG);
            c.fill_circle(12.0, 12.0, 1.8, ACCENT_CYAN);
            for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                c.draw_line(
                    12.0 + dx * 6.0,
                    12.0 + dy * 6.0,
                    12.0 + dx * 8.8,
                    12.0 + dy * 8.8,
                    2.4,
                    FG,
                );
            }
        }
        MenuIcon::Quit => {
            c.stroke_circle(12.0, 13.0, 6.4, 2.2, ACCENT_RED);
            c.draw_line(12.0, 3.5, 12.0, 12.0, 2.4, ACCENT_RED);
        }
        MenuIcon::Hub => {
            c.stroke_circle(12.0, 12.0, 7.5, 2.2, ACCENT_CYAN);
            c.fill_circle(12.0, 12.0, 3.2, ACCENT_TEAL);
        }
    }

    c.apply_contrast_halo();
    encode_rgba_png(c.w as u32, c.h as u32, &c.rgba)
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row_bytes = width as usize * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0); // filter type None
        raw.extend_from_slice(row);
    }

    assert!(raw.len() <= u16::MAX as usize);
    let len_le = (raw.len() as u16).to_le_bytes();
    let nlen_le = (!(raw.len() as u16)).to_le_bytes();
    let adler = adler32(&raw).to_be_bytes();

    let mut zlib = Vec::with_capacity(2 + 5 + raw.len() + 4);
    zlib.extend_from_slice(&[0x78, 0x01]);
    zlib.push(0x01); // BFINAL=1, BTYPE=00 (uncompressed stored block)
    zlib.extend_from_slice(&len_le);
    zlib.extend_from_slice(&nlen_le);
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA

    let mut png = Vec::with_capacity(8 + 25 + zlib.len() + 12 + 12);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32_tag_and_data(tag, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32_tag_and_data(tag: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in tag.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_nonempty_pngs_for_every_menu_icon() {
        let all = [
            MenuIcon::Cpu,
            MenuIcon::Memory,
            MenuIcon::Temperature,
            MenuIcon::NetworkDown,
            MenuIcon::NetworkUp,
            MenuIcon::Disk,
            MenuIcon::Battery,
            MenuIcon::KeepAwake(true),
            MenuIcon::KeepAwake(false),
            MenuIcon::Mic(true),
            MenuIcon::Mic(false),
            MenuIcon::Clipboard,
            MenuIcon::Ai,
            MenuIcon::Audio,
            MenuIcon::Brightness,
            MenuIcon::Tools,
            MenuIcon::Hide,
            MenuIcon::Settings,
            MenuIcon::Quit,
            MenuIcon::Hub,
        ];
        for icon in all {
            let bytes = menu_icon_png(icon);
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(bytes.ends_with(b"IEND\xAE\x42\x60\x82"));
            assert!(bytes.len() > 200);
        }
    }
}
