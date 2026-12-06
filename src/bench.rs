//! Benchmark: render + encode time, cold start, peak RSS, binary
//! size, and the token saving vs hand-written Remotion code.
//!
//! Token estimate: `tokens ≈ characters / 4` (the same standard
//! approximation the sibling tools use). The "old way" is a
//! hand-written Remotion component that produces the same clip
//! (kept in `benches/remotion-code.tsx`); the "new way" is the JSON
//! spec plus the one CLI command.

use serde::Serialize;
use std::time::Instant;

use crate::encode::{encode_frames, EncodeConfig};
use crate::font::LoadedFont;
use crate::render::render_frame_yuv;
use crate::spec::Spec;

#[derive(Debug, Clone, Serialize)]
pub struct TokenEstimate {
    pub method: String,
    pub spec_chars: usize,
    pub spec_tokens: usize,
    pub remotion_chars: usize,
    pub remotion_tokens: usize,
    pub command_tokens: usize,
    pub savings_ratio: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Benchmark {
    pub clip: String,
    pub frames: u64,
    pub render_ms: Vec<f64>,
    pub encode_ms: Vec<f64>,
    pub total_ms: Vec<f64>,
    pub binary_bytes: u64,
    pub peak_rss_kib: u64,
    pub token_estimate: TokenEstimate,
}

/// Peak RSS of this process in KiB (Linux: VmHWM from
/// /proc/self/status). 0 when unavailable.
pub fn peak_rss_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let num: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
            return num.parse().unwrap_or(0);
        }
    }
    0
}

fn estimate_tokens(chars: usize) -> usize {
    chars / 4
}

/// Run the benchmark: 3 render+encode passes of `spec`, plus the
/// token comparison against the Remotion code in `remotion_path`.
/// `binary_bytes` is the size of the running binary (0 when the
/// path cannot be read). Returns an error instead of panicking
/// when the spec encodes to nothing (audit run-1 finding 6 used
/// to panic here on a valid 0-frame spec via `.expect()`).
pub fn run_bench(
    spec: &Spec,
    font: &LoadedFont,
    encode_cfg: EncodeConfig,
    spec_json: &str,
    remotion_code: &str,
    binary_bytes: u64,
) -> Result<Benchmark, String> {
    let total = spec.frame_count() as usize;
    let mut render_ms = Vec::new();
    let mut encode_ms = Vec::new();
    let mut total_ms = Vec::new();
    for _ in 0..3 {
        // Stream frames into the encoder one at a time (never
        // collect them — audit run-1 finding 2). Rendering happens
        // lazily inside the iterator, so the time spent rendering
        // is accumulated in `render_ns` and subtracted from the
        // encode pass: render_ms is pure render, encode_ms is
        // pure encode, total_ms is the wall time of the pass.
        let render_ns = std::rc::Rc::new(std::cell::Cell::new(0u128));
        let render_ns2 = render_ns.clone();
        let frames = (0..spec.frame_count()).map(move |i| {
            let t = Instant::now();
            let f = render_frame_yuv(spec, font, i);
            render_ns2.set(render_ns2.get() + t.elapsed().as_nanos());
            f
        });
        let t1 = Instant::now();
        encode_frames(frames, total, spec.fps, encode_cfg, |_, _| {})?;
        let pass_ms = t1.elapsed().as_secs_f64() * 1000.0;
        let render = render_ns.get() as f64 / 1_000_000.0;
        let encode = (pass_ms - render).max(0.0);
        render_ms.push(render);
        encode_ms.push(encode);
        total_ms.push(pass_ms);
    }
    let spec_tokens = estimate_tokens(spec_json.chars().count());
    let remotion_tokens = estimate_tokens(remotion_code.chars().count());
    let command = format!("kinetictype render spec.json --output out.mp4");
    let command_tokens = estimate_tokens(command.chars().count());
    let new_way = spec_tokens + command_tokens;
    let ratio = if new_way == 0 {
        0.0
    } else {
        remotion_tokens as f64 / new_way as f64
    };
    Ok(Benchmark {
        clip: format!(
            "{}x{} {} fps {} ms",
            spec.width, spec.height, spec.fps, spec.duration_ms
        ),
        frames: spec.frame_count(),
        render_ms,
        encode_ms,
        total_ms,
        binary_bytes,
        peak_rss_kib: peak_rss_kib(),
        token_estimate: TokenEstimate {
            method: "tokens ≈ characters / 4 (standard approximation)".to_string(),
            spec_chars: spec_json.chars().count(),
            spec_tokens,
            remotion_chars: remotion_code.chars().count(),
            remotion_tokens,
            command_tokens,
            savings_ratio: ratio,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_estimate_quarters() {
        assert_eq!(estimate_tokens(100), 25);
        assert_eq!(estimate_tokens(7), 1);
    }

    #[test]
    fn peak_rss_reads() {
        // On Linux this must be > 0 (the test binary itself).
        #[cfg(target_os = "linux")]
        assert!(peak_rss_kib() > 0);
    }

    #[test]
    fn zero_frame_bench_returns_error_not_panic() {
        // Regression test (audit run-1 finding 6): a 0-frame spec
        // must produce an Err, not a panic via `.expect()`.
        let spec = Spec {
            title: "t".into(),
            width: 64,
            height: 64,
            fps: 1,
            duration_ms: 100,
            background: "#000000".into(),
            font: "examples/fixtures/Lato-Regular.ttf".into(),
            lines: vec![],
        };
        assert_eq!(spec.frame_count(), 0);
        let font = crate::font::load_font(std::path::Path::new(&spec.font)).unwrap();
        let cfg = EncodeConfig {
            speed: 10,
            quantizer: 100,
            keyframe_interval: 60,
        };
        assert!(run_bench(&spec, &font, cfg, "{}", "", 0).is_err());
    }
}
