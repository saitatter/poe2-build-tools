// SPDX-License-Identifier: AGPL-3.0-only
//! Anti-aliased 2D vector & TrueType text renderer (`tiny-skia` + `swash`) for transparent overlays
//! (`MapMarks`, `PriceTags`, and Expedition `marks_layer`), matching Qt `QPainter` and Pillow `ImageDraw`.
use image::{Rgba, RgbaImage, imageops};
use std::collections::HashMap;
use std::sync::LazyLock;
use swash::{FontRef, scale::ScaleContext, zeno::Format};
use tiny_skia::{Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode, Stroke, StrokeDash, Transform};

static ARIAL_BOLD: LazyLock<Option<Vec<u8>>> = LazyLock::new(|| {
    for p in [r"C:\Windows\Fonts\arialbd.ttf", r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\arial.ttf"] {
        if let Ok(bytes) = std::fs::read(p) {
            return Some(bytes);
        }
    }
    None
});

static SEGOE_BOLD: LazyLock<Option<Vec<u8>>> = LazyLock::new(|| {
    for p in [r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\arialbd.ttf", r"C:\Windows\Fonts\segoeui.ttf"] {
        if let Ok(bytes) = std::fs::read(p) {
            return Some(bytes);
        }
    }
    None
});

pub struct Canvas2D {
    pub pixmap: Pixmap,
}

impl Canvas2D {
    pub fn new(width: u32, height: u32) -> Self {
        let pixmap = Pixmap::new(width.max(1), height.max(1)).expect("valid pixmap size");
        Canvas2D { pixmap }
    }

    pub fn from_rgba(img: &RgbaImage) -> Self {
        let mut pixmap = Pixmap::new(img.width().max(1), img.height().max(1)).expect("valid pixmap size");
        let dst = pixmap.data_mut();
        for (src, chunk) in img.pixels().zip(dst.as_chunks_mut::<4>().0) {
            let [r, g, b, a] = src.0;
            let af = f32::from(a) / 255.0;
            chunk[0] = (f32::from(r) * af).round() as u8;
            chunk[1] = (f32::from(g) * af).round() as u8;
            chunk[2] = (f32::from(b) * af).round() as u8;
            chunk[3] = a;
        }
        Canvas2D { pixmap }
    }

    pub fn into_rgba(self) -> RgbaImage {
        let w = self.pixmap.width();
        let h = self.pixmap.height();
        let mut out = RgbaImage::new(w, h);
        for (dst, chunk) in out.pixels_mut().zip(self.pixmap.data().as_chunks::<4>().0) {
            let a = chunk[3];
            if a == 0 {
                *dst = Rgba([0, 0, 0, 0]);
            } else if a == 255 {
                *dst = Rgba([chunk[0], chunk[1], chunk[2], 255]);
            } else {
                let inv = 255.0 / f32::from(a);
                *dst = Rgba([
                    (f32::from(chunk[0]) * inv).round().min(255.0) as u8,
                    (f32::from(chunk[1]) * inv).round().min(255.0) as u8,
                    (f32::from(chunk[2]) * inv).round().min(255.0) as u8,
                    a,
                ]);
            }
        }
        out
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, h) {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(color[0], color[1], color[2], color[3]));
            paint.anti_alias = true;
            self.pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, width: f32, color: [u8; 4]) {
        if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, h) {
            let path = PathBuilder::from_rect(rect);
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(color[0], color[1], color[2], color[3]));
            paint.anti_alias = true;
            let stroke = Stroke { width, ..Stroke::default() };
            self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: Option<[u8; 4]>, stroke_col: Option<([u8; 4], f32)>) {
        let Some(path) = build_rounded_rect(x, y, w, h, radius) else { return };
        if let Some(c) = fill {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
            paint.anti_alias = true;
            self.pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
        if let Some((c, sw)) = stroke_col {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
            paint.anti_alias = true;
            let stroke = Stroke { width: sw, ..Stroke::default() };
            self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    pub fn stroke_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, width: f32, color: [u8; 4]) {
        if rx <= 0.5 || ry <= 0.5 {
            return;
        }
        let Some(rect) = tiny_skia::Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0) else { return };
        let Some(path) = PathBuilder::from_oval(rect) else { return };
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(color[0], color[1], color[2], color[3]));
        paint.anti_alias = true;
        let stroke = Stroke { width, ..Stroke::default() };
        self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, color: [u8; 4], dash: Option<&[f32]>) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(color[0], color[1], color[2], color[3]));
        paint.anti_alias = true;
        let stroke =
            Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, dash: dash.and_then(|d| StrokeDash::new(d.to_vec(), 0.0)), ..Stroke::default() };
        self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn stroke_polyline(&mut self, pts: &[(f32, f32)], width: f32, color: [u8; 4], dash: Option<&[f32]>) {
        if pts.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            pb.line_to(x, y);
        }
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(color[0], color[1], color[2], color[3]));
        paint.anti_alias = true;
        let stroke =
            Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, dash: dash.and_then(|d| StrokeDash::new(d.to_vec(), 0.0)), ..Stroke::default() };
        self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    /// Alpha-composite an RGBA image (resized to `w x h`) onto this canvas at `(ox, oy)`.
    pub fn draw_image(&mut self, src: &RgbaImage, ox: i32, oy: i32, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        let owned;
        let pic = if src.width() == w && src.height() == h {
            src
        } else {
            owned = imageops::resize(src, w, h, imageops::FilterType::Lanczos3);
            &owned
        };
        let cw = self.pixmap.width() as i32;
        let ch = self.pixmap.height() as i32;
        let data = self.pixmap.data_mut();
        for py in 0..pic.height() {
            let dy = oy + py as i32;
            if dy < 0 || dy >= ch {
                continue;
            }
            for px in 0..pic.width() {
                let dx = ox + px as i32;
                if dx < 0 || dx >= cw {
                    continue;
                }
                let p = pic.get_pixel(px, py).0;
                if p[3] == 0 {
                    continue;
                }
                blend_premul(data, (dy as usize * cw as usize + dx as usize) * 4, p);
            }
        }
    }

    /// Draw anti-aliased TrueType text using explicit font bytes, starting at `(x, baseline_y)`.
    /// Returns the total horizontal advance width.
    pub fn draw_text_font(&mut self, text: &str, x: f32, baseline_y: f32, size: f32, color: [u8; 4], font_bytes: &[u8]) -> f32 {
        let Some(font) = FontRef::from_index(font_bytes, 0) else { return 0.0 };
        let charmap = font.charmap();
        let gm = font.glyph_metrics(&[]).scale(size);
        let glyphs: Vec<(u16, f32)> = text
            .chars()
            .filter(|&c| c != '\u{200c}')
            .map(|c| {
                let id = charmap.map(c);
                (id, gm.advance_width(id))
            })
            .collect();
        let mut ctx = ScaleContext::new();
        let mut scaler = ctx.builder(font).size(size).hint(true).build();
        let mut pen_x = x;
        for &(gid, adv) in &glyphs {
            if let Some(img) = swash::scale::Render::new(&[swash::scale::Source::Outline]).format(Format::Alpha).render(&mut scaler, gid) {
                let gx = pen_x.round() as i32 + img.placement.left;
                let gy = baseline_y.round() as i32 - img.placement.top;
                blit_alpha(&mut self.pixmap, &img.data, img.placement.width, img.placement.height, gx, gy, color);
            }
            pen_x += adv;
        }
        pen_x - x
    }

    /// Fill a rectangle with a linear gradient from `(x0, y0)` to `(x1, y1)`.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_rect_gradient(&mut self, x: f32, y: f32, w: f32, h: f32, x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, [u8; 4])]) {
        let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, h) else { return };
        let gstops: Vec<GradientStop> = stops.iter().map(|&(pos, c)| GradientStop::new(pos, Color::from_rgba8(c[0], c[1], c[2], c[3]))).collect();
        let Some(shader) = LinearGradient::new(Point::from_xy(x0, y0), Point::from_xy(x1, y1), gstops, SpreadMode::Pad, Transform::identity()) else {
            return;
        };
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        self.pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }

    /// Fill and/or stroke a closed polygon.
    pub fn fill_polygon(&mut self, pts: &[(f32, f32)], fill: Option<[u8; 4]>, stroke_col: Option<([u8; 4], f32)>) {
        if pts.len() < 3 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            pb.line_to(x, y);
        }
        pb.close();
        let Some(path) = pb.finish() else { return };
        if let Some(c) = fill {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
            paint.anti_alias = true;
            self.pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
        if let Some((c, sw)) = stroke_col {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(c[0], c[1], c[2], c[3]));
            paint.anti_alias = true;
            let stroke = Stroke { width: sw, line_join: LineJoin::Miter, ..Stroke::default() };
            self.pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }

    /// Scale `src` to height `h` preserving aspect ratio and tile it horizontally across `(ox, oy, w, h)`.
    pub fn draw_image_tiled_x(&mut self, src: &RgbaImage, ox: i32, oy: i32, w: u32, h: u32) {
        if w == 0 || h == 0 || src.width() == 0 || src.height() == 0 {
            return;
        }
        let tile_w = ((src.width() as f32 * h as f32 / src.height() as f32).round() as u32).max(1);
        let tile = if src.width() == tile_w && src.height() == h { src.clone() } else { imageops::resize(src, tile_w, h, imageops::FilterType::Lanczos3) };
        let cw = self.pixmap.width() as i32;
        let ch = self.pixmap.height() as i32;
        let data = self.pixmap.data_mut();
        for py in 0..h {
            let dy = oy + py as i32;
            if dy < 0 || dy >= ch {
                continue;
            }
            for px in 0..w {
                let dx = ox + px as i32;
                if dx < 0 || dx >= cw {
                    continue;
                }
                let p = tile.get_pixel(px % tile_w, py).0;
                if p[3] == 0 {
                    continue;
                }
                blend_premul(data, (dy as usize * cw as usize + dx as usize) * 4, p);
            }
        }
    }

    /// Draw a cropped sub-rectangle `(sx, sy, sw, sh)` of `src` scaled to `(dx, dy, dw, dh)`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_image_sub(&mut self, src: &RgbaImage, sx: u32, sy: u32, sw: u32, sh: u32, dx: i32, dy: i32, dw: u32, dh: u32) {
        if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
            return;
        }
        let sw = sw.min(src.width().saturating_sub(sx));
        let sh = sh.min(src.height().saturating_sub(sy));
        if sw == 0 || sh == 0 {
            return;
        }
        let cropped = imageops::crop_imm(src, sx, sy, sw, sh).to_image();
        self.draw_image(&cropped, dx, dy, dw, dh);
    }

    /// Draw anti-aliased TrueType text with optional outline stroke (using Windows Arial Bold / Segoe UI Bold).
    /// `center = true` centers horizontally & vertically around `(x, y)`; `center = false` puts baseline at `y` starting at `x`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(&mut self, text: &str, x: f32, y: f32, size: f32, color: [u8; 4], stroke: Option<([u8; 4], f32)>, center: bool, use_segoe: bool) {
        let bytes = if use_segoe { SEGOE_BOLD.as_deref() } else { ARIAL_BOLD.as_deref() };
        let Some(font_bytes) = bytes else { return };
        let Some(font) = FontRef::from_index(font_bytes, 0) else { return };
        let metrics = font.metrics(&[]).scale(size);
        let charmap = font.charmap();
        let glyph_metrics = font.glyph_metrics(&[]).scale(size);

        let glyphs: Vec<(u16, f32)> = text
            .chars()
            .map(|c| {
                let id = charmap.map(c);
                (id, glyph_metrics.advance_width(id))
            })
            .collect();
        let total_w: f32 = glyphs.iter().map(|(_, a)| *a).sum();
        let mut pen_x = if center { x - total_w / 2.0 } else { x };
        let baseline_y = if center { y + (metrics.ascent - metrics.descent) / 2.0 - metrics.descent * 0.15 } else { y };

        let mut ctx = ScaleContext::new();
        let mut scaler = ctx.builder(font).size(size).hint(true).build();

        // Render outline first, then fill on top
        if let Some((scol, sw)) = stroke {
            let mut sx = pen_x;
            for &(gid, adv) in &glyphs {
                if let Some(img) = swash::scale::Render::new(&[swash::scale::Source::Outline]).format(Format::Alpha).render(&mut scaler, gid) {
                    let gx = sx.round() as i32 + img.placement.left;
                    let gy = baseline_y.round() as i32 - img.placement.top;
                    blit_alpha_dilated(&mut self.pixmap, &img.data, img.placement.width, img.placement.height, gx, gy, scol, sw.round().max(1.0) as i32);
                }
                sx += adv;
            }
        }
        for &(gid, adv) in &glyphs {
            if let Some(img) = swash::scale::Render::new(&[swash::scale::Source::Outline]).format(Format::Alpha).render(&mut scaler, gid) {
                let gx = pen_x.round() as i32 + img.placement.left;
                let gy = baseline_y.round() as i32 - img.placement.top;
                blit_alpha(&mut self.pixmap, &img.data, img.placement.width, img.placement.height, gx, gy, color);
            }
            pen_x += adv;
        }
    }
}

pub fn measure_text_font(text: &str, size: f32, font_bytes: &[u8]) -> (f32, f32, f32) {
    let Some(font) = FontRef::from_index(font_bytes, 0) else {
        return (text.len() as f32 * size * 0.52, size * 0.78, size * 0.22);
    };
    let metrics = font.metrics(&[]).scale(size);
    let charmap = font.charmap();
    let gm = font.glyph_metrics(&[]).scale(size);
    let w: f32 = text.chars().filter(|&c| c != '\u{200c}').map(|c| gm.advance_width(charmap.map(c))).sum();
    (w, metrics.ascent, metrics.descent)
}

pub fn measure_text(text: &str, size: f32, use_segoe: bool) -> (f32, f32) {
    let bytes = if use_segoe { SEGOE_BOLD.as_deref() } else { ARIAL_BOLD.as_deref() };
    let Some(font_bytes) = bytes else { return (text.len() as f32 * size * 0.55, size * 1.2) };
    let Some(font) = FontRef::from_index(font_bytes, 0) else { return (text.len() as f32 * size * 0.55, size * 1.2) };
    let metrics = font.metrics(&[]).scale(size);
    let charmap = font.charmap();
    let gm = font.glyph_metrics(&[]).scale(size);
    let w: f32 = text.chars().map(|c| gm.advance_width(charmap.map(c))).sum();
    let h = (metrics.ascent + metrics.descent).max(size);
    (w, h)
}

/// Measure & draw a single line of text with inline orb PNG icons (`ex`, `chaos`, `div`) replacing currency words.
pub fn measure_rich_price(text: &str, size: f32, orbs: &HashMap<String, RgbaImage>) -> (f32, f32) {
    let icon_sz = size;
    let (_, h) = measure_text("Ag", size, true);
    let mut w = 0.0_f32;
    for (i, tok) in text.split_whitespace().enumerate() {
        if i > 0 {
            w += measure_text(" ", size, true).0;
        }
        let clean = tok.trim_end_matches([',', '.', '?', ')']);
        let suffix = &tok[clean.len()..];
        let orb_key = match clean {
            "ex" | "exalted" => Some("ex"),
            "chaos" => Some("chaos"),
            "div" | "divine" => Some("div"),
            _ => None,
        };
        if let Some(k) = orb_key
            && orbs.contains_key(k)
        {
            w += icon_sz + 1.0;
            if !suffix.is_empty() {
                w += measure_text(suffix, size, true).0;
            }
        } else {
            w += measure_text(tok, size, true).0;
        }
    }
    (w, h.max(icon_sz))
}

pub fn draw_rich_price(canvas: &mut Canvas2D, text: &str, mut x: f32, mid_y: f32, size: f32, color: [u8; 4], orbs: &HashMap<String, RgbaImage>) {
    let icon_sz = size.round().max(10.0) as u32;
    let bytes = SEGOE_BOLD.as_deref();
    let ascent = bytes.and_then(|b| FontRef::from_index(b, 0)).map_or(size * 0.78, |f| f.metrics(&[]).scale(size).ascent);
    let descent = bytes.and_then(|b| FontRef::from_index(b, 0)).map_or(size * 0.22, |f| f.metrics(&[]).scale(size).descent);
    let baseline = mid_y + (ascent - descent) * 0.5;
    let space_w = measure_text(" ", size, true).0;

    for (i, tok) in text.split_whitespace().enumerate() {
        if i > 0 {
            x += space_w;
        }
        let clean = tok.trim_end_matches([',', '.', '?', ')']);
        let suffix = &tok[clean.len()..];
        let orb_key = match clean {
            "ex" | "exalted" => Some("ex"),
            "chaos" => Some("chaos"),
            "div" | "divine" => Some("div"),
            _ => None,
        };
        if let Some(k) = orb_key
            && let Some(ic) = orbs.get(k)
        {
            let iy = (mid_y - icon_sz as f32 / 2.0).round() as i32;
            canvas.draw_image(ic, x.round() as i32, iy, icon_sz, icon_sz);
            x += icon_sz as f32 + 1.0;
            if !suffix.is_empty() {
                canvas.draw_text(suffix, x, baseline, size, color, None, false, true);
                x += measure_text(suffix, size, true).0;
            }
        } else {
            canvas.draw_text(tok, x, baseline, size, color, None, false, true);
            x += measure_text(tok, size, true).0;
        }
    }
}

pub fn parse_hex_rgba(hex: &str, alpha: u8) -> [u8; 4] {
    let h = hex.trim_start_matches('#');
    if h.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (u8::from_str_radix(&h[0..2], 16), u8::from_str_radix(&h[2..4], 16), u8::from_str_radix(&h[4..6], 16))
    {
        return [r, g, b, alpha];
    }
    [255, 255, 255, alpha]
}

fn build_rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn blend_premul(dst: &mut [u8], idx: usize, src: [u8; 4]) {
    let sa = f32::from(src[3]) / 255.0;
    if sa <= 0.0 {
        return;
    }
    let inv = 1.0 - sa;
    dst[idx] = (f32::from(src[0]) * sa + f32::from(dst[idx]) * inv).round().min(255.0) as u8;
    dst[idx + 1] = (f32::from(src[1]) * sa + f32::from(dst[idx + 1]) * inv).round().min(255.0) as u8;
    dst[idx + 2] = (f32::from(src[2]) * sa + f32::from(dst[idx + 2]) * inv).round().min(255.0) as u8;
    dst[idx + 3] = (255.0 * sa + f32::from(dst[idx + 3]) * inv).round().min(255.0) as u8;
}

fn blit_alpha(pixmap: &mut Pixmap, alpha_buf: &[u8], gw: u32, gh: u32, ox: i32, oy: i32, color: [u8; 4]) {
    let cw = pixmap.width() as i32;
    let ch = pixmap.height() as i32;
    let data = pixmap.data_mut();
    let ca = f32::from(color[3]) / 255.0;
    for py in 0..gh {
        let dy = oy + py as i32;
        if dy < 0 || dy >= ch {
            continue;
        }
        for px in 0..gw {
            let dx = ox + px as i32;
            if dx < 0 || dx >= cw {
                continue;
            }
            let a = alpha_buf[(py * gw + px) as usize];
            if a == 0 {
                continue;
            }
            let eff_a = (f32::from(a) * ca).round() as u8;
            blend_premul(data, (dy as usize * cw as usize + dx as usize) * 4, [color[0], color[1], color[2], eff_a]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_alpha_dilated(pixmap: &mut Pixmap, alpha_buf: &[u8], gw: u32, gh: u32, ox: i32, oy: i32, color: [u8; 4], r: i32) {
    let r = r.clamp(1, 5);
    let pad = r as usize;
    let dw = gw as usize + pad * 2;
    let dh = gh as usize + pad * 2;
    let mut dilated = vec![0u8; dw * dh];
    let r2 = r * r;
    for py in 0..gh as i32 {
        for px in 0..gw as i32 {
            let a = alpha_buf[(py as u32 * gw + px as u32) as usize];
            if a == 0 {
                continue;
            }
            for oy_d in -r..=r {
                for ox_d in -r..=r {
                    if ox_d * ox_d + oy_d * oy_d <= r2 + 1 {
                        let tx = (px + r + ox_d) as usize;
                        let ty = (py + r + oy_d) as usize;
                        let slot = &mut dilated[ty * dw + tx];
                        if a > *slot {
                            *slot = a;
                        }
                    }
                }
            }
        }
    }
    blit_alpha(pixmap, &dilated, dw as u32, dh as u32, ox - r, oy - r, color);
}
