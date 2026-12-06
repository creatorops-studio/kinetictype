//! Font loading and glyph rasterization (fontdue).
//!
//! Text shaping here is deliberately simple: Latin-script glyphs
//! laid out left to right with per-glyph advances, rasterized by
//! fontdue, and composited into a tiny-skia pixmap. Complex scripts
//! (Arabic, Devanagari) are NOT shaped in v1 — the README says so.
//! Only OFL/free fonts are bundled as fixtures; the tool renders
//! whatever font file the user supplies.

use std::path::Path;

use crate::util;

/// A loaded font file.
pub struct LoadedFont {
    pub font: fontdue::Font,
    /// Display name (file stem — fontdue does not expose the name
    /// table, and the stem is what the user typed).
    pub display_name: String,
}

/// Load a font file with the size cap. Refuses non-TTF/OTF data
/// (fontdue returns an error) and files over the cap.
pub fn load_font(path: &Path) -> Result<LoadedFont, String> {
    let bytes = util::read_file_capped(path, util::MAX_FONT_BYTES)?;
    let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).map_err(|e| {
        format!(
            "cannot parse font {}: {:?}",
            util::esc(&path.display().to_string()),
            e
        )
    })?;
    let display_name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "font".to_string());
    Ok(LoadedFont { font, display_name })
}

/// Total advance width of `text` at `size` px (sum of per-glyph
/// advances). Used to centre a line.
pub fn text_width(font: &fontdue::Font, text: &str, size: f32) -> f32 {
    let mut w = 0.0f32;
    for c in text.chars() {
        let (m, _) = font.rasterize(c, size);
        w += m.advance_width;
    }
    w
}

/// Draw `text` into a tiny-skia pixmap. `baseline_x`/`baseline_y`
/// are the pixel coordinates of the text baseline (baseline_y is
/// the row the glyphs sit on). `color` is (r, g, b); `alpha` is a
/// global 0..=1 multiplier (used by the fade / slide-up
/// animations). Glyphs that fall outside the pixmap are clipped.
pub fn draw_text(
    pixmap: &mut tiny_skia::Pixmap,
    font: &fontdue::Font,
    text: &str,
    baseline_x: f32,
    baseline_y: f32,
    size: f32,
    color: (u8, u8, u8),
    alpha: f32,
) {
    if alpha <= 0.0 {
        return;
    }
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    let data = pixmap.data_mut();
    let mut pen_x = baseline_x;
    for c in text.chars() {
        let (m, coverage) = font.rasterize(c, size);
        if m.width == 0 || m.height == 0 {
            pen_x += m.advance_width;
            continue;
        }
        // Bitmap top-left in canvas coordinates. Metrics.ymin is the
        // offset of the bitmap's BOTTOM edge from the baseline, so
        // the top row is baseline - ymin - height.
        let dest_x = (pen_x + m.xmin as f32).round() as i32;
        let dest_y = (baseline_y - m.ymin as f32 - m.height as f32).round() as i32;
        for row in 0..m.height as i32 {
            let y = dest_y + row;
            if y < 0 || y >= h {
                continue;
            }
            for col in 0..m.width as i32 {
                let x = dest_x + col;
                if x < 0 || x >= w {
                    continue;
                }
                let cov = coverage[(row as usize) * m.width + (col as usize)] as f32 / 255.0;
                let sa = cov * alpha;
                if sa <= 0.0 {
                    continue;
                }
                // Source-over in premultiplied RGBA space (the
                // pixmap stores premultiplied values).
                let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
                let inv = 1.0 - sa;
                data[idx] = (color.0 as f32 * sa + data[idx] as f32 * inv).round() as u8;
                data[idx + 1] = (color.1 as f32 * sa + data[idx + 1] as f32 * inv).round() as u8;
                data[idx + 2] = (color.2 as f32 * sa + data[idx + 2] as f32 * inv).round() as u8;
                data[idx + 3] = (255.0 * sa + data[idx + 3] as f32 * inv).round() as u8;
            }
        }
        pen_x += m.advance_width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lato() -> LoadedFont {
        load_font(Path::new("examples/fixtures/Lato-Regular.ttf")).unwrap()
    }

    #[test]
    fn loads_lato() {
        let f = lato();
        assert_eq!(f.display_name, "Lato-Regular");
        let (m, cov) = f.font.rasterize('H', 96.0);
        assert!(m.width > 0 && m.height > 0);
        assert_eq!(cov.len(), m.width * m.height);
    }

    #[test]
    fn text_width_positive() {
        let f = lato();
        let w = text_width(&f.font, "Hello, World!", 96.0);
        assert!(w > 100.0 && w < 2000.0);
    }

    #[test]
    fn draw_text_writes_pixels() {
        let f = lato();
        let mut px = tiny_skia::Pixmap::new(720, 1280).unwrap();
        px.fill(tiny_skia::Color::from_rgba8(11, 11, 15, 255));
        draw_text(
            &mut px,
            &f.font,
            "H",
            100.0,
            400.0,
            96.0,
            (255, 255, 255),
            1.0,
        );
        // Some pixel in the glyph region must be bright (the H).
        let data = px.data();
        let mut bright = 0usize;
        for row in 300..500 {
            for col in 100..200 {
                let i = (row * 720 + col) * 4;
                if data[i] > 200 {
                    bright += 1;
                }
            }
        }
        assert!(bright > 100, "glyph drew {} bright pixels", bright);
    }

    #[test]
    fn draw_text_alpha_zero_draws_nothing() {
        let f = lato();
        let mut px = tiny_skia::Pixmap::new(100, 100).unwrap();
        px.fill(tiny_skia::Color::from_rgba8(0, 0, 0, 255));
        draw_text(
            &mut px,
            &f.font,
            "H",
            10.0,
            50.0,
            32.0,
            (255, 255, 255),
            0.0,
        );
        assert!(px.data().iter().all(|&b| b == 0 || b == 255));
    }
}
