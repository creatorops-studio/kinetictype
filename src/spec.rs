//! Timeline spec: parsing, validation, and the frame schedule.
//!
//! A spec is one JSON document: canvas size, frame rate, duration,
//! background, a font, and up to 64 text lines with timing and one
//! of four animations. Everything user-controlled is bounded here,
//! before any rendering or encoding happens.

use serde::{Deserialize, Serialize};

use crate::util;

/// One text line in the timeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Line {
    /// Text to show (1..=200 chars).
    pub text: String,
    /// First visible millisecond (inclusive).
    #[serde(default)]
    pub start_ms: u64,
    /// Last visible millisecond (exclusive).
    pub end_ms: u64,
    /// Font size in pixels (8..=400).
    #[serde(default = "default_size")]
    pub size: u32,
    /// Text colour as #RRGGBB.
    #[serde(default = "default_color")]
    pub color: String,
    /// Horizontal anchor: "center" or a pixel offset from the left.
    #[serde(default = "default_x")]
    pub x: XPos,
    /// Baseline Y in pixels from the top of the canvas.
    #[serde(default = "default_y")]
    pub y: u32,
    /// Animation: "none" | "fade" | "slide-up" | "typewriter".
    #[serde(default)]
    pub animation: Animation,
    /// Use the bold face of the font file when true (the same file
    /// must contain a bold face; otherwise the regular face renders).
    #[serde(default)]
    pub bold: bool,
}

fn default_size() -> u32 {
    96
}
fn default_color() -> String {
    "#FFFFFF".to_string()
}
fn default_x() -> XPos {
    XPos::Center
}
fn default_y() -> u32 {
    400
}

/// Horizontal position of a line: the string `"center"` or a pixel
/// offset from the left edge. Custom (de)serialisation because an
/// untagged enum would read a unit variant from `null`, not from
/// the string `"center"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XPos {
    /// Centre the line horizontally.
    Center,
    /// Pixel offset from the left edge.
    Px(u32),
}

impl Serialize for XPos {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            XPos::Center => s.serialize_str("center"),
            XPos::Px(x) => s.serialize_u32(*x),
        }
    }
}

impl<'de> Deserialize<'de> for XPos {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct XPosVisitor;
        impl serde::de::Visitor<'_> for XPosVisitor {
            type Value = XPos;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("the string \"center\" or a pixel offset (0..=1920)")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<XPos, E> {
                if v == "center" {
                    Ok(XPos::Center)
                } else {
                    Err(serde::de::Error::custom(format!(
                        "unknown x position {:?} (expected \"center\" or a number)",
                        v
                    )))
                }
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<XPos, E> {
                u32::try_from(v)
                    .map(XPos::Px)
                    .map_err(|_| serde::de::Error::custom("x offset out of range"))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<XPos, E> {
                if v < 0 {
                    return Err(serde::de::Error::custom("x offset must not be negative"));
                }
                self.visit_u64(v as u64)
            }
        }
        d.deserialize_any(XPosVisitor)
    }
}

impl Default for XPos {
    fn default() -> Self {
        XPos::Center
    }
}

/// Animation applied to a line while it is visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Animation {
    #[default]
    None,
    Fade,
    SlideUp,
    Typewriter,
}

/// A complete timeline spec.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Spec {
    /// Optional human-readable title (not rendered).
    #[serde(default)]
    pub title: String,
    /// Canvas width in pixels (16..=1920, even).
    pub width: u32,
    /// Canvas height in pixels (16..=1920, even).
    pub height: u32,
    /// Frames per second (1..=60).
    #[serde(default = "default_fps")]
    pub fps: u32,
    /// Clip length in milliseconds (100..=30_000).
    pub duration_ms: u64,
    /// Background colour as #RRGGBB.
    #[serde(default = "default_bg")]
    pub background: String,
    /// Path to the font file (TTF/OTF). Relative to the current
    /// directory, or absolute.
    #[serde(default = "default_font")]
    pub font: String,
    /// Text lines (1..=64).
    pub lines: Vec<Line>,
}

fn default_fps() -> u32 {
    30
}
fn default_bg() -> String {
    "#0B0B0F".to_string()
}
fn default_font() -> String {
    "examples/fixtures/Lato-Regular.ttf".to_string()
}

impl Spec {
    /// Number of frames in the clip. Saturating: a hostile
    /// `duration_ms` near u64::MAX must not panic in debug builds
    /// (audit run-1 finding 5); validation rejects the result
    /// as out of range anyway.
    pub fn frame_count(&self) -> u64 {
        self.duration_ms.saturating_mul(self.fps as u64) / 1000
    }

    /// Parse and validate a spec from JSON text. Returns the spec or
    /// a list of human-readable errors.
    pub fn parse(json: &str) -> Result<Spec, Vec<String>> {
        let mut errors: Vec<String> = Vec::new();
        let spec: Spec = match serde_json::from_str(json) {
            Ok(s) => s,
            Err(e) => return Err(vec![format!("invalid JSON: {}", e)]),
        };
        spec.validate(&mut errors);
        if errors.is_empty() {
            Ok(spec)
        } else {
            Err(errors)
        }
    }

    fn validate(&self, errors: &mut Vec<String>) {
        if self.width < util::MIN_DIMENSION || self.width > util::MAX_DIMENSION {
            errors.push(format!(
                "width {} out of range {}..={}",
                self.width,
                util::MIN_DIMENSION,
                util::MAX_DIMENSION
            ));
        }
        if self.height < util::MIN_DIMENSION || self.height > util::MAX_DIMENSION {
            errors.push(format!(
                "height {} out of range {}..={}",
                self.height,
                util::MIN_DIMENSION,
                util::MAX_DIMENSION
            ));
        }
        if self.width % 2 != 0 {
            errors.push(format!("width {} must be even (AV1 4:2:0)", self.width));
        }
        if self.height % 2 != 0 {
            errors.push(format!("height {} must be even (AV1 4:2:0)", self.height));
        }
        if self.fps == 0 || self.fps > util::MAX_FPS {
            errors.push(format!(
                "fps {} out of range 1..={}",
                self.fps,
                util::MAX_FPS
            ));
        }
        if self.duration_ms < 100 || self.duration_ms > util::MAX_DURATION_MS {
            errors.push(format!(
                "duration_ms {} out of range 100..={}",
                self.duration_ms,
                util::MAX_DURATION_MS
            ));
        }
        if self.frame_count() > util::MAX_FRAMES {
            errors.push(format!(
                "frame count {} exceeds cap {}",
                self.frame_count(),
                util::MAX_FRAMES
            ));
        }
        if self.frame_count() == 0 {
            // e.g. duration 100 ms at 1 fps: `validate` calls the
            // spec valid, but there is nothing to render or encode
            // and `bench` used to panic on it (audit run-1 finding 6).
            errors.push(format!(
                "frame count is 0 (duration_ms {} at fps {} produces no frames)",
                self.duration_ms, self.fps
            ));
        }
        if !is_hex_color(&self.background) {
            errors.push(format!(
                "background {:?} is not a #RRGGBB colour",
                self.background
            ));
        }
        if self.font.is_empty() {
            errors.push("font path is empty".to_string());
        }
        if self.lines.is_empty() {
            errors.push("spec has no lines".to_string());
        }
        if self.lines.len() > util::MAX_LINES {
            errors.push(format!(
                "line count {} exceeds cap {}",
                self.lines.len(),
                util::MAX_LINES
            ));
        }
        let total_chars: usize = self.lines.iter().map(|l| l.text.chars().count()).sum();
        if total_chars > util::MAX_TEXT_CHARS {
            errors.push(format!(
                "total text {} chars exceeds the {} char cap",
                total_chars,
                util::MAX_TEXT_CHARS
            ));
        }
        for (i, line) in self.lines.iter().enumerate() {
            let n = line.text.chars().count();
            if n == 0 {
                errors.push(format!("line {}: empty text", i));
            }
            if n > util::MAX_LINE_CHARS {
                errors.push(format!(
                    "line {}: {} chars exceeds cap {}",
                    i,
                    n,
                    util::MAX_LINE_CHARS
                ));
            }
            if line.start_ms >= line.end_ms {
                errors.push(format!(
                    "line {}: start_ms {} must be < end_ms {}",
                    i, line.start_ms, line.end_ms
                ));
            }
            if line.end_ms > self.duration_ms {
                errors.push(format!(
                    "line {}: end_ms {} exceeds duration_ms {}",
                    i, line.end_ms, self.duration_ms
                ));
            }
            if line.size < 8 || line.size > 400 {
                errors.push(format!(
                    "line {}: size {} out of range 8..=400",
                    i, line.size
                ));
            }
            if !is_hex_color(&line.color) {
                errors.push(format!(
                    "line {}: colour {:?} is not #RRGGBB",
                    i, line.color
                ));
            }
            if let XPos::Px(x) = line.x {
                if x >= self.width {
                    errors.push(format!(
                        "line {}: x {} is outside the canvas width {}",
                        i, x, self.width
                    ));
                }
            }
            if line.y >= self.height {
                errors.push(format!(
                    "line {}: y {} is outside the canvas height {}",
                    i, line.y, self.height
                ));
            }
        }
    }
}

/// True when `s` is exactly `#` followed by six hex digits.
pub fn is_hex_color(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(|c| c.is_ascii_hexdigit())
}

/// Parse a #RRGGBB colour into (r, g, b). Assumes `is_hex_color`.
pub fn hex_rgb(s: &str) -> (u8, u8, u8) {
    let h = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0);
    (h(1), h(3), h(5))
}

/// Per-line animation state at a given moment, as fractions the
/// renderer applies: (alpha 0..=1, vertical offset in pixels,
/// visible character count for typewriter).
pub fn animate(line: &Line, t_ms: u64) -> (f32, f32, usize) {
    if t_ms < line.start_ms || t_ms >= line.end_ms {
        return (0.0, 0.0, 0);
    }
    let local = t_ms - line.start_ms;
    let total_chars = line.text.chars().count();
    match line.animation {
        Animation::None => (1.0, 0.0, total_chars),
        Animation::Fade => {
            // 300 ms fade-in, then fully opaque.
            let a = (local as f32 / 300.0).min(1.0);
            (a, 0.0, total_chars)
        }
        Animation::SlideUp => {
            // Rise 40 px over 300 ms while fading in.
            let k = (local as f32 / 300.0).min(1.0);
            (k, 40.0 * (1.0 - k), total_chars)
        }
        Animation::Typewriter => {
            // Reveal one character per 40 ms; the line stays visible
            // (with a caret-free full reveal) until its end.
            let shown = (local / 40 + 1) as usize;
            (1.0, 0.0, shown.min(total_chars))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec_json() -> &'static str {
        r##"{
          "width": 720, "height": 1280, "fps": 30, "duration_ms": 3000,
          "background": "#0B0B0F",
          "font": "examples/fixtures/Lato-Regular.ttf",
          "lines": [
            {"text": "Hello", "start_ms": 0, "end_ms": 1500, "size": 96, "color": "#FFFFFF", "x": "center", "y": 400, "animation": "fade"},
            {"text": "World", "start_ms": 500, "end_ms": 3000, "size": 64, "color": "#FFD166", "x": "center", "y": 600, "animation": "slide-up"}
          ]
        }"##
    }

    #[test]
    fn valid_spec_parses() {
        let s = Spec::parse(spec_json()).unwrap();
        assert_eq!(s.frame_count(), 90);
        assert_eq!(s.lines.len(), 2);
    }

    #[test]
    fn odd_width_rejected() {
        let j = spec_json().replace("\"width\": 720", "\"width\": 721");
        assert!(Spec::parse(&j).is_err());
    }

    #[test]
    fn bad_colour_rejected() {
        let j = spec_json().replace("#0B0B0F", "red");
        assert!(Spec::parse(&j).is_err());
    }

    #[test]
    fn empty_text_rejected() {
        let j = spec_json().replace("\"text\": \"Hello\"", "\"text\": \"\"");
        assert!(Spec::parse(&j).is_err());
    }

    #[test]
    fn zero_frame_spec_rejected() {
        // Regression test (audit run-1 finding 6): 100 ms at 1 fps
        // yields 0 frames and must be invalid, not "valid".
        let j = spec_json()
            .replace("\"fps\": 30", "\"fps\": 1")
            .replace("\"duration_ms\": 3000", "\"duration_ms\": 100");
        assert!(Spec::parse(&j).is_err());
    }

    #[test]
    fn huge_duration_does_not_overflow_frame_count() {
        // Regression test (audit run-1 finding 5): duration near
        // u64::MAX with fps >= 2 overflowed the multiply in debug
        // builds. saturating_mul must not panic, and validation
        // must still reject the spec.
        let spec = Spec {
            title: "t".into(),
            width: 64,
            height: 64,
            fps: 30,
            duration_ms: u64::MAX,
            background: "#000000".into(),
            font: "examples/fixtures/Lato-Regular.ttf".into(),
            lines: vec![],
        };
        let n = spec.frame_count();
        assert!(n > util::MAX_FRAMES);
        let mut errors = Vec::new();
        spec.validate(&mut errors);
        assert!(!errors.is_empty());
    }

    #[test]
    fn animate_fade() {
        let line = Line {
            text: "Hi".into(),
            start_ms: 100,
            end_ms: 1000,
            size: 96,
            color: "#FFFFFF".into(),
            x: XPos::Center,
            y: 400,
            animation: Animation::Fade,
            bold: false,
        };
        assert_eq!(animate(&line, 50), (0.0, 0.0, 0));
        let (a, _, _) = animate(&line, 100);
        assert_eq!(a, 0.0);
        let (a, _, _) = animate(&line, 400);
        assert_eq!(a, 1.0);
        assert_eq!(animate(&line, 1000), (0.0, 0.0, 0));
    }

    #[test]
    fn animate_typewriter() {
        let line = Line {
            text: "Hello".into(),
            start_ms: 0,
            end_ms: 1000,
            size: 96,
            color: "#FFFFFF".into(),
            x: XPos::Center,
            y: 400,
            animation: Animation::Typewriter,
            bold: false,
        };
        assert_eq!(animate(&line, 0).2, 1);
        assert_eq!(animate(&line, 200).2, 5);
    }
}
