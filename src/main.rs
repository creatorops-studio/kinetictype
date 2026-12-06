//! kinetictype — Kinetic Typography & Shorts Engine (AV1 MP4).
//!
//! One offline Rust binary: a JSON timeline spec in, a short
//! vertical MP4 (AV1, no audio) out. Validate a spec before the
//! expensive render by previewing one frame as PNG (the Forma
//! pattern). Exit codes: 0 ok, 1 invalid spec / refused, 2 bad
//! input or I/O error.

mod bench;
mod encode;
mod font;
mod mcp;
mod mux;
mod render;
mod spec;
mod templates;
mod util;

use std::io::Write;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};

use bench::run_bench;
use encode::{encode_frames, EncodeConfig};
use font::load_font;
use render::render_at;
use spec::Spec;

#[derive(Parser)]
#[command(
    name = "kinetictype",
    version,
    about = "Kinetic typography & Shorts video engine — JSON timeline spec in, AV1 MP4 out, offline."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Render a timeline spec to an MP4 (AV1) file.
    Render {
        /// Path to the JSON timeline spec.
        spec: PathBuf,
        /// Output MP4 path.
        #[arg(short, long)]
        output: PathBuf,
        /// rav1e speed preset 0 (slowest, best) ..= 10 (fastest).
        #[arg(long, default_value_t = 10)]
        speed: u8,
        /// Quantizer 0..=255 (lower = better). 100 is good for text.
        #[arg(long, default_value_t = 100)]
        quantizer: u8,
        /// Print machine-readable JSON instead of human text.
        #[arg(long)]
        json: bool,
    },
    /// Render one frame of a spec as a PNG preview.
    Preview {
        /// Path to the JSON timeline spec.
        spec: PathBuf,
        /// Frame time in milliseconds.
        #[arg(long, default_value_t = 0)]
        at: u64,
        /// Output PNG path.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Validate a timeline spec (exit 0 valid, 1 invalid, 2 unreadable).
    Validate {
        /// Path to the JSON timeline spec.
        spec: PathBuf,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Benchmark: render + encode a spec 3 times, report timings.
    Bench {
        /// Path to the JSON timeline spec.
        spec: PathBuf,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// List the built-in templates.
    Templates,
    /// Write a built-in template spec to a file.
    Template {
        /// Template name (see `kinetictype templates`).
        name: String,
        /// Output JSON path.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Run the MCP server on stdio.
    Mcp,
}

fn main() {
    let cli = Cli::parse();
    let code = match cli.command {
        Commands::Render {
            spec,
            output,
            speed,
            quantizer,
            json,
        } => cmd_render(&spec, &output, speed, quantizer, json),
        Commands::Preview { spec, at, output } => cmd_preview(&spec, at, &output),
        Commands::Validate { spec, json } => cmd_validate(&spec, json),
        Commands::Bench { spec, json } => cmd_bench(&spec, json),
        Commands::Templates => cmd_templates(),
        Commands::Template { name, output } => cmd_template(&name, &output),
        Commands::Mcp => mcp::run_mcp(),
    };
    std::process::exit(code);
}

fn read_spec(path: &Path) -> Result<(Spec, String), String> {
    let bytes = util::read_file_capped(path, util::MAX_SPEC_BYTES)?;
    let text = String::from_utf8(bytes).map_err(|e| {
        format!(
            "spec {} is not UTF-8: {}",
            util::esc(&path.display().to_string()),
            e
        )
    })?;
    let spec = Spec::parse(&text).map_err(|errs| {
        format!(
            "invalid spec {}:\n{}",
            util::esc(&path.display().to_string()),
            errs.iter()
                .map(|e| format!("  - {}", util::esc(e)))
                .collect::<Vec<_>>()
                .join("\n")
        )
    })?;
    Ok((spec, text))
}

fn encode_config(speed: u8, quantizer: u8) -> Result<EncodeConfig, String> {
    if speed > 10 {
        return Err(format!("speed {} out of range 0..=10", speed));
    }
    Ok(EncodeConfig {
        speed,
        quantizer,
        keyframe_interval: 60,
    })
}

fn cmd_render(spec_path: &Path, output: &Path, speed: u8, quantizer: u8, json: bool) -> i32 {
    let (spec, _) = match read_spec(spec_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let cfg = match encode_config(speed, quantizer) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let font_path = Path::new(&spec.font);
    if let Err(e) = util::check_output_path(output, &[spec_path, font_path]) {
        eprintln!("error: {}", e);
        return 2;
    }
    let font = match load_font(font_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let total = spec.frame_count();
    if speed <= 2 {
        // rav1e preset 0 is ~9x slower than preset 10 (measured
        // 6/12/2026: 12.0 s vs 1.3 s for 3 frames at 720x1280);
        // a long clip at speed 0 can run for hours with no time
        // cap (audit run-1 finding 8). Warn, don't refuse: the
        // preset is legitimate for a final render.
        eprintln!(
            "warning: speed {} is very slow (~9x slower than speed 10); a 3 s 720p clip can take several minutes — use --speed 10 for drafts",
            speed
        );
    }
    eprintln!(
        "rendering {} frames ({}x{} @ {} fps, {} ms) with font {}...",
        total,
        spec.width,
        spec.height,
        spec.fps,
        spec.duration_ms,
        util::esc(&font.display_name)
    );
    let t0 = std::time::Instant::now();
    // Stream frames one at a time into the encoder (never collect
    // them: ~5 MB/frame at 720x1280 OOM-killed max-size specs —
    // audit run-1 finding 2).
    let packets = match encode_frames(
        (0..total).map(|i| render::render_frame_yuv(&spec, &font, i)),
        total as usize,
        spec.fps,
        cfg,
        |done, total| {
            eprintln!("encoding frame {}/{}", done, total);
        },
    ) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let encode_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mp4 = match mux::mux_mp4(&packets, spec.width, spec.height, spec.fps) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let mut file = match util::open_output_file(output) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    if let Err(e) = file.write_all(&mp4) {
        eprintln!(
            "error: cannot write {}: {}",
            util::esc(&output.display().to_string()),
            e
        );
        return 2;
    }
    if json {
        let _ = util::write_stdout(
            serde_json::to_string(&serde_json::json!({
                "output": output.display().to_string(),
                "bytes": mp4.len(),
                "frames": packets.len(),
                "encode_ms": encode_ms,
                "width": spec.width,
                "height": spec.height,
                "fps": spec.fps,
                "duration_ms": spec.duration_ms
            }))
            .unwrap()
            .as_bytes(),
        );
    } else {
        println!(
            "wrote {} ({} bytes, {} frames, encode {:.0} ms)",
            util::esc(&output.display().to_string()),
            mp4.len(),
            packets.len(),
            encode_ms
        );
    }
    0
}

fn cmd_preview(spec_path: &Path, at_ms: u64, output: &Path) -> i32 {
    let (spec, _) = match read_spec(spec_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    if at_ms >= spec.duration_ms {
        eprintln!(
            "error: --at {} ms is past the clip end ({} ms)",
            at_ms, spec.duration_ms
        );
        return 2;
    }
    let font_path = Path::new(&spec.font);
    if let Err(e) = util::check_output_path(output, &[spec_path, font_path]) {
        eprintln!("error: {}", e);
        return 2;
    }
    let font = match load_font(font_path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let frame = render_at(&spec, &font, at_ms);
    let png = match mcp_png(&frame.pixmap) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let mut file = match util::open_output_file(output) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    if let Err(e) = file.write_all(&png) {
        eprintln!(
            "error: cannot write {}: {}",
            util::esc(&output.display().to_string()),
            e
        );
        return 2;
    }
    println!(
        "wrote {} ({} bytes, {}x{} frame at {} ms)",
        util::esc(&output.display().to_string()),
        png.len(),
        spec.width,
        spec.height,
        at_ms
    );
    0
}

fn mcp_png(pixmap: &tiny_skia::Pixmap) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, pixmap.width(), pixmap.height());
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("PNG header failed: {}", e))?;
        writer
            .write_image_data(pixmap.data())
            .map_err(|e| format!("PNG write failed: {}", e))?;
    }
    Ok(out)
}

fn cmd_validate(spec_path: &Path, json: bool) -> i32 {
    let bytes = match util::read_file_capped(spec_path, util::MAX_SPEC_BYTES) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: spec is not UTF-8: {}", e);
            return 2;
        }
    };
    match Spec::parse(&text) {
        Ok(spec) => {
            if json {
                let _ = util::write_stdout(
                    serde_json::to_string(&serde_json::json!({
                        "valid": true,
                        "frames": spec.frame_count(),
                        "lines": spec.lines.len()
                    }))
                    .unwrap()
                    .as_bytes(),
                );
            } else {
                println!(
                    "valid: {} frames, {} line(s)",
                    spec.frame_count(),
                    spec.lines.len()
                );
            }
            0
        }
        Err(errors) => {
            if json {
                let _ = util::write_stdout(
                    serde_json::to_string(&serde_json::json!({
                        "valid": false,
                        "errors": errors
                    }))
                    .unwrap()
                    .as_bytes(),
                );
            } else {
                eprintln!("invalid spec:");
                for e in &errors {
                    eprintln!("  - {}", util::esc(e));
                }
            }
            1
        }
    }
}

fn cmd_bench(spec_path: &Path, json: bool) -> i32 {
    let (spec, text) = match read_spec(spec_path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let font = match load_font(Path::new(&spec.font)) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    let remotion = include_str!("../benches/remotion-code.tsx");
    let exe = std::env::current_exe().ok();
    let binary_bytes = exe
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .unwrap_or(0);
    let cfg = EncodeConfig {
        speed: 10,
        quantizer: 100,
        keyframe_interval: 60,
    };
    let b = match run_bench(&spec, &font, cfg, &text, remotion, binary_bytes) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    if json {
        let _ = util::write_stdout(serde_json::to_string(&b).unwrap().as_bytes());
    } else {
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        println!("clip: {} ({} frames)", b.clip, b.frames);
        println!("render: {:.1} ms (mean of 3)", mean(&b.render_ms));
        println!("encode: {:.1} ms (mean of 3)", mean(&b.encode_ms));
        println!("total: {:.1} ms (mean of 3)", mean(&b.total_ms));
        println!(
            "binary: {} B; peak RSS: {} KiB",
            b.binary_bytes, b.peak_rss_kib
        );
        println!(
            "tokens ({}): spec + command {} tokens vs Remotion {} tokens -> {:.1}x fewer tokens",
            b.token_estimate.method,
            b.token_estimate.spec_tokens + b.token_estimate.command_tokens,
            b.token_estimate.remotion_tokens,
            b.token_estimate.savings_ratio
        );
    }
    0
}

fn cmd_templates() -> i32 {
    for t in templates::templates() {
        println!("{} — {}", t.name, t.description);
    }
    0
}

fn cmd_template(name: &str, output: &Path) -> i32 {
    let t = match templates::find_template(name) {
        Some(t) => t,
        None => {
            eprintln!("error: unknown template {:?}", util::esc(name));
            eprintln!("run `kinetictype templates` to list them");
            return 2;
        }
    };
    if let Err(e) = util::check_output_path(output, &[]) {
        eprintln!("error: {}", e);
        return 2;
    }
    let json = serde_json::to_string_pretty(&t.spec).unwrap();
    let mut file = match util::open_output_file(output) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: {}", e);
            return 2;
        }
    };
    if let Err(e) = file.write_all(json.as_bytes()) {
        eprintln!(
            "error: cannot write {}: {}",
            util::esc(&output.display().to_string()),
            e
        );
        return 2;
    }
    println!(
        "wrote template {:?} to {}",
        t.name,
        util::esc(&output.display().to_string())
    );
    0
}
