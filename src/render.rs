//! Frame rendering: one tiny-skia pixmap per frame, then
//! BT.601 limited-range RGB -> YUV 4:2:0 for the encoder.
//!
//! Rendering is deliberately plain: a solid background, an optional
//! accent bar, and the visible text lines with their animations.
//! No shapes, no images, no filters in v1.

use crate::font::{draw_text, text_width, LoadedFont};
use crate::spec::{hex_rgb, Spec, XPos};

/// A rendered frame: Y, U, V planes (4:2:0, 8-bit) plus the RGB
/// pixmap used for PNG previews.
///
/// The YUV planes are read by unit tests (and by the preview
/// path's conversion check); the live preview path only needs
/// the pixmap, so without this the release build warns dead code.
#[allow(dead_code)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Luma plane, width*height bytes.
    pub y: Vec<u8>,
    /// Chroma planes, (width/2)*(height/2) bytes each.
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    /// RGBA pixmap (premultiplied) — kept for PNG previews.
    pub pixmap: tiny_skia::Pixmap,
}

/// A rendered frame without the RGBA pixmap: the encode path only
/// needs YUV, so the pixmap (4 bytes/pixel) is dropped as soon as
/// the conversion is done instead of being held for the whole clip.
/// Holding every frame's pixmap + YUV in a `Vec` used to cost
/// ~5 MB/frame at 720x1280 and OOM-killed a legal max-size spec
/// (audit run-1 finding 2); the encoder now consumes frames
/// one at a time from an iterator of `YuvFrame`.
pub struct YuvFrame {
    pub width: u32,
    pub height: u32,
    /// Luma plane, width*height bytes.
    pub y: Vec<u8>,
    /// Chroma planes, (width/2)*(height/2) bytes each.
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

/// Render frame `index` (0-based) of `spec` at time
/// `t_ms = index * 1000 / fps`. Used by the preview path's tests
/// and by `render_at`'s callers that need the pixmap; the encode
/// path uses `render_frame_yuv` instead.
#[allow(dead_code)]
pub fn render_frame(spec: &Spec, font: &LoadedFont, index: u64) -> Frame {
    let t_ms = index * 1000 / spec.fps as u64;
    render_at(spec, font, t_ms)
}

/// Render frame `index` as YUV only (no pixmap kept). Used by the
/// streaming encode path.
pub fn render_frame_yuv(spec: &Spec, font: &LoadedFont, index: u64) -> YuvFrame {
    let t_ms = index * 1000 / spec.fps as u64;
    let pixmap = render_pixmap(spec, font, t_ms);
    let (y, u, v) = rgba_to_yuv420(pixmap.data(), spec.width as usize, spec.height as usize);
    YuvFrame {
        width: spec.width,
        height: spec.height,
        y,
        u,
        v,
    }
}

/// Render the frame at an arbitrary time (used by `preview`).
pub fn render_at(spec: &Spec, font: &LoadedFont, t_ms: u64) -> Frame {
    let pixmap = render_pixmap(spec, font, t_ms);
    let (y, u, v) = rgba_to_yuv420(pixmap.data(), spec.width as usize, spec.height as usize);
    Frame {
        width: spec.width,
        height: spec.height,
        y,
        u,
        v,
        pixmap,
    }
}

/// Draw the background + visible text lines into a pixmap.
fn render_pixmap(spec: &Spec, font: &LoadedFont, t_ms: u64) -> tiny_skia::Pixmap {
    let mut pixmap =
        tiny_skia::Pixmap::new(spec.width, spec.height).expect("canvas size already validated");
    let (br, bg, bb) = hex_rgb(&spec.background);
    pixmap.fill(tiny_skia::Color::from_rgba8(br, bg, bb, 255));

    for line in &spec.lines {
        let (alpha, dy, shown) = crate::spec::animate(line, t_ms);
        if alpha <= 0.0 || shown == 0 {
            continue;
        }
        let visible: String = line.text.chars().take(shown).collect();
        let size = line.size as f32;
        let w = text_width(&font.font, &visible, size);
        let baseline_x = match line.x {
            XPos::Center => (spec.width as f32 - w) / 2.0,
            XPos::Px(x) => x as f32,
        };
        let baseline_y = line.y as f32 + dy;
        let (r, g, b) = hex_rgb(&line.color);
        draw_text(
            &mut pixmap,
            &font.font,
            &visible,
            baseline_x,
            baseline_y,
            size,
            (r, g, b),
            alpha,
        );
    }
    pixmap
}

/// Convert premultiplied RGBA pixels to BT.601 limited-range
/// YUV 4:2:0. The pixmap is opaque (alpha 255 everywhere after the
/// background fill), so un-premultiplying is a no-op; we read the
/// RGB channels directly. Chroma is the average of each 2x2 block.
pub fn rgba_to_yuv420(rgba: &[u8], width: usize, height: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut y = vec![0u8; width * height];
    let cw = width / 2;
    let ch = height / 2;
    let mut u = vec![0u8; cw * ch];
    let mut v = vec![0u8; cw * ch];
    // Integer BT.601 limited range (the same constants ffmpeg uses
    // for bt601 / tv range).
    for row in 0..height {
        for col in 0..width {
            let i = (row * width + col) * 4;
            let r = rgba[i] as i32;
            let g = rgba[i + 1] as i32;
            let b = rgba[i + 2] as i32;
            let yy = (66 * r + 129 * g + 25 * b + 128) / 256 + 16;
            y[row * width + col] = yy.clamp(0, 255) as u8;
        }
    }
    for row in 0..ch {
        for col in 0..cw {
            // Average the 2x2 block's U and V.
            let mut usum = 0i32;
            let mut vsum = 0i32;
            for dr in 0..2 {
                for dc in 0..2 {
                    let i = ((row * 2 + dr) * width + (col * 2 + dc)) * 4;
                    let r = rgba[i] as i32;
                    let g = rgba[i + 1] as i32;
                    let b = rgba[i + 2] as i32;
                    usum += (-38 * r - 74 * g + 112 * b + 128) / 256 + 128;
                    vsum += (112 * r - 94 * g - 18 * b + 128) / 256 + 128;
                }
            }
            u[row * cw + col] = (usum / 4).clamp(0, 255) as u8;
            v[row * cw + col] = (vsum / 4).clamp(0, 255) as u8;
        }
    }
    (y, u, v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn test_spec() -> Spec {
        Spec {
            title: "t".into(),
            width: 360,
            height: 640,
            fps: 30,
            duration_ms: 1000,
            background: "#0B0B0F".into(),
            font: "examples/fixtures/Lato-Regular.ttf".into(),
            lines: vec![crate::spec::Line {
                text: "Hi".into(),
                start_ms: 0,
                end_ms: 1000,
                size: 96,
                color: "#FFFFFF".into(),
                x: XPos::Center,
                y: 320,
                animation: crate::spec::Animation::Fade,
                bold: false,
            }],
        }
    }

    #[test]
    fn frame_planes_sized() {
        let spec = test_spec();
        let font = crate::font::load_font(Path::new(&spec.font)).unwrap();
        let f = render_frame(&spec, &font, 0);
        assert_eq!(f.y.len(), 360 * 640);
        assert_eq!(f.u.len(), 180 * 320);
        assert_eq!(f.v.len(), 180 * 320);
    }

    #[test]
    fn yuv_frame_matches_full_frame() {
        // The streaming path must produce byte-identical YUV to the
        // preview path (audit run-1 finding 2 refactor).
        let spec = test_spec();
        let font = crate::font::load_font(Path::new(&spec.font)).unwrap();
        let full = render_frame(&spec, &font, 15);
        let yuv = render_frame_yuv(&spec, &font, 15);
        assert_eq!(yuv.width, full.width);
        assert_eq!(yuv.height, full.height);
        assert_eq!(yuv.y, full.y);
        assert_eq!(yuv.u, full.u);
        assert_eq!(yuv.v, full.v);
    }

    #[test]
    fn black_frame_is_16_128_128() {
        // Pure black background -> Y=16, U=V=128 (limited range).
        let spec = Spec {
            background: "#000000".into(),
            lines: vec![],
            ..test_spec()
        };
        let font = crate::font::load_font(Path::new(&spec.font)).unwrap();
        let f = render_frame(&spec, &font, 0);
        assert!(f.y.iter().all(|&b| b == 16));
        assert!(f.u.iter().all(|&b| b == 128));
        assert!(f.v.iter().all(|&b| b == 128));
    }

    #[test]
    fn text_visible_mid_clip() {
        let spec = test_spec();
        let font = crate::font::load_font(Path::new(&spec.font)).unwrap();
        // At t=500 ms the fade is done (300 ms), so the line is white.
        let f = render_at(&spec, &font, 500);
        let bright = f.y.iter().filter(|&&b| b > 200).count();
        assert!(bright > 500, "expected bright text pixels, got {}", bright);
        // At t=0 the fade has just started (alpha 0) — no bright text.
        let f0 = render_at(&spec, &font, 0);
        let bright0 = f0.y.iter().filter(|&&b| b > 200).count();
        assert_eq!(bright0, 0);
    }
}
