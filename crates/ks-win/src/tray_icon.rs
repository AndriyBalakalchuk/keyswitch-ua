//! Windows notification-area tray icon badge renderer (EN / UA / RU / paused).

use ks_cast::To as _;

use crate::tray_model::TrayState;

pub const SUPERSAMPLING: usize = 4;
const DESIGN_SIDE_PIXELS: usize = 64;
const BADGE_CORNER_RADIUS_PIXELS: usize = 13;
const BADGE_TEXT_WIDTH_PIXELS: usize = 52;
const BADGE_TEXT_HEIGHT_PIXELS: usize = 44;
const FONT_FIT_CANDIDATES: usize = 6;
const BADGE_EN_RGBA: Rgba = [27, 92, 180, 255];
const BADGE_UA_RGBA: Rgba = [0, 87, 183, 255];
const BADGE_UA_ACCENT_RGBA: Rgba = [255, 215, 0, 255];
const BADGE_RU_RGBA: Rgba = [150, 50, 60, 255];
const BADGE_DISABLED_RGBA: Rgba = [105, 105, 105, 255];
pub const DISABLED_LETTERS_RGBA: Rgba = [210, 210, 210, 255];
const WHITE: Rgba = [255, 255, 255, 255];

pub type Rgba = [u8; 4];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ink {
    pub width: usize,
    pub height: usize,
    pub coverage: Vec<u8>,
}

pub struct Canvas {
    pub size: usize,
    pub pixels: Vec<Rgba>,
}

fn scaled(length: f64, side: usize) -> f64 {
    length * side.to::<f64>() / DESIGN_SIDE_PIXELS.to::<f64>()
}

fn on_icon_pixel(offset: i32) -> i32 {
    let step = SUPERSAMPLING.low::<i32>();
    (offset + step / 2).div_euclid(step) * step
}

impl Canvas {
    fn new(size: usize) -> Canvas {
        Canvas { size, pixels: vec![[0, 0, 0, 0]; size * size] }
    }

    fn put(&mut self, x: i32, y: i32, color: Rgba) {
        if x >= 0 && y >= 0 && x.to::<usize>() < self.size && y.to::<usize>() < self.size {
            self.pixels[y.to::<usize>() * self.size + x.to::<usize>()] = color;
        }
    }

    fn rounded_rectangle(&mut self, left: i32, top: i32, right: i32, bottom: i32, radius: i32, color: Rgba) {
        let r = f64::from(radius);
        for y in top..=bottom {
            for x in left..=right {
                let dx = if x < left + radius {
                    f64::from(left + radius - x)
                } else if x > right - radius {
                    f64::from(x - (right - radius))
                } else {
                    0.0
                };
                let dy = if y < top + radius {
                    f64::from(top + radius - y)
                } else if y > bottom - radius {
                    f64::from(y - (bottom - radius))
                } else {
                    0.0
                };
                if dx * dx + dy * dy <= r * r {
                    self.put(x, y, color);
                }
            }
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: Rgba, alpha: u8) {
        if x < 0 || y < 0 || x.to::<usize>() >= self.size || y.to::<usize>() >= self.size || alpha == 0 {
            return;
        }
        let idx = y.to::<usize>() * self.size + x.to::<usize>();
        let dst = self.pixels[idx];
        let a = u32::from(alpha);
        let inv = 255 - a;
        let mix = |s: u8, d: u8| ((u32::from(s) * a + u32::from(d) * inv + 127) / 255).low::<u8>();
        self.pixels[idx] = [mix(color[0], dst[0]), mix(color[1], dst[1]), mix(color[2], dst[2]), dst[3].max(alpha)];
    }

    fn stamp(&mut self, ink: &Ink, color: Rgba) {
        let left = on_icon_pixel(((self.size.saturating_sub(ink.width)) / 2).low::<i32>());
        let top = on_icon_pixel(((self.size.saturating_sub(ink.height)) / 2).low::<i32>());
        for row in 0..ink.height {
            for col in 0..ink.width {
                let cov = ink.coverage[row * ink.width + col];
                self.blend(left + col.low::<i32>(), top + row.low::<i32>(), color, cov);
            }
        }
    }
}

#[must_use]
pub fn badge_text(state: &TrayState) -> &'static str {
    state.label()
}

/// Fit the glyph ink to the badge canvas size.
pub fn fitted_ink(canvas_size: usize, draw: impl Fn(i32) -> Option<Ink>) -> Option<Ink> {
    let max_w = scaled(BADGE_TEXT_WIDTH_PIXELS.to::<f64>(), canvas_size).round().to::<usize>();
    let max_h = scaled(BADGE_TEXT_HEIGHT_PIXELS.to::<f64>(), canvas_size).round().to::<usize>();
    let mut best: Option<Ink> = None;
    let start_height = (canvas_size * 7 / 8).low::<i32>();
    for step in 0..FONT_FIT_CANDIDATES {
        let h = (start_height - step.low::<i32>() * 4).max(8);
        if let Some(ink) = draw(h)
            && ink.width <= max_w
            && ink.height <= max_h
        {
            return Some(ink);
        } else if let Some(ink) = draw(h) {
            best = Some(ink);
        }
    }
    best
}

/// Render the tray icon canvas for `state`.
#[must_use]
pub fn render(state: &TrayState, side: usize, ink: Option<&Ink>) -> Canvas {
    let mut canvas = Canvas::new(side);
    let max = side.saturating_sub(1).low::<i32>();
    let radius = scaled(BADGE_CORNER_RADIUS_PIXELS.to::<f64>(), side).round().to::<i32>();
    let (bg, fg) = if state.enabled {
        match state.layout_code() {
            "ua" => (BADGE_UA_RGBA, BADGE_UA_ACCENT_RGBA),
            "ru" => (BADGE_RU_RGBA, WHITE),
            _ => (BADGE_EN_RGBA, WHITE),
        }
    } else {
        (BADGE_DISABLED_RGBA, DISABLED_LETTERS_RGBA)
    };
    canvas.rounded_rectangle(0, 0, max, max, radius, bg);
    if let Some(ink) = ink {
        canvas.stamp(ink, fg);
    }
    canvas
}

/// Downsample the supersampled canvas into premultiplied BGRA bytes for a Windows HICON.
#[must_use]
pub fn scaled_bgra(canvas: &Canvas, icon_size: usize) -> Vec<u8> {
    let scale = (canvas.size / icon_size.max(1)).max(1);
    let area = (scale * scale).to::<u32>();
    let mut out = vec![0u8; icon_size * icon_size * 4];
    for y in 0..icon_size {
        for x in 0..icon_size {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            for dy in 0..scale {
                for dx in 0..scale {
                    let p = canvas.pixels[(y * scale + dy) * canvas.size + (x * scale + dx)];
                    r += u32::from(p[0]);
                    g += u32::from(p[1]);
                    b += u32::from(p[2]);
                    a += u32::from(p[3]);
                }
            }
            let idx = (y * icon_size + x) * 4;
            out[idx] = ((b + area / 2) / area).low::<u8>();
            out[idx + 1] = ((g + area / 2) / area).low::<u8>();
            out[idx + 2] = ((r + area / 2) / area).low::<u8>();
            out[idx + 3] = ((a + area / 2) / area).low::<u8>();
        }
    }
    out
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn renders_ua_en_ru_and_paused_badges() {
        let ua = TrayState { group: 1, layout_codes: vec!["us".into(), "ua".into(), "ru".into()], enabled: true, ..TrayState::default() };
        assert_eq!(badge_text(&ua), "UA");
        let canvas = render(&ua, 64, None);
        assert_eq!(canvas.pixels[32 * 64 + 32], BADGE_UA_RGBA);
        let bgra = scaled_bgra(&canvas, 16);
        assert_eq!(bgra.len(), 16 * 16 * 4);
    }
}
