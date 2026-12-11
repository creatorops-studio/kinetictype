# kinetictype — Remotion for AI Agents

> kinetictype — Remotion for AI Agents: Render a kinetic-type Short from one JSON spec — animated text to a vertical AV1 MP4, with 4.8x fewer tokens than hand-written Remotion code. One offline Rust binary, no Node, no Chrome, no upload, no account. Free.

![demo](demo/demo.gif)

Remotion (React, source-available), Revideo (MIT), Creatomate, Shotstack, JSON2Video and CapCut already do kinetic typography, and Shotstack / Creatomate / JSON2Video already have MCP servers. The gap kinetictype fills is **one single offline Rust binary** — no Node, no headless Chrome (~500 MB+ for Remotion), no upload, no account — that renders a kinetic-type Short from one JSON spec. Validate the spec first by rendering one frame as a PNG preview (cheap), then render the full clip.

## The honest limits (read this first)

- **AV1 encode via rav1e is slow.** A 3 s 720p clip takes ~41 s to encode on this VM (0.45 s/frame at speed 10, no SIMD). A 1 s 480p clip takes ~5.6 s. This is the price of a pure-Rust, royalty-free codec with no assembly in the shipped binary. Do not use kinetictype when you need a video in seconds — use Remotion or CapCut for that.
- **No H.264.** AV1 only (rav1e). H.264 has a patent pool, x264 is GPL, OpenH264 needs a download at install — all three break the offline single-binary promise.
- **No audio in v1.** Video only.
- **Latin text only in v1.** Glyphs are rasterised with `fontdue`; complex scripts (Arabic, Devanagari) are not shaped. If you need shaping, that is a v2 job.
- **No template ecosystem.** Two built-in templates (`title-card`, `quote`) and the examples. Remotion has thousands of templates; kinetictype has two.
- **rav1e speed 0 is ~9x slower than speed 10 and has no time cap** (measured: 12.0 s vs 1.3 s for 3 frames at 720x1280). The CLI warns when `--speed` is 2 or lower; use `--speed 10` for drafts and reserve slow presets for a final render.
- **Peak RSS is ~309 MiB at 720p** (rav1e's lookahead dominates; frames stream into the encoder one at a time and are never all held in memory). This is a desktop-class workload, not an edge function.

## Install

```sh
cargo install --git https://github.com/creatorops-studio/kinetictype
```

Or download the `kinetictype` binary from the [v0.1.0 release](https://github.com/creatorops-studio/kinetictype/releases/tag/v0.1.0) (Linux x86_64). Single static binary, no runtime dependencies.

## Quickstart (1 minute)

```sh
# 1. Validate the spec (fast, free) — 90 frames, 2 lines
kinetictype validate examples/title-card.json
# valid: 90 frames, 2 line(s)

# 2. Preview one frame as PNG before the expensive render
kinetictype preview examples/title-card.json --at 1500 --output frame.png

# 3. Render the clip (takes ~41 s at 720p — see benchmarks)
kinetictype render examples/title-card.json --output out.mp4
# wrote out.mp4 (39062 bytes, 90 frames, encode 39662 ms)

# 4. List the built-in templates, or write one out to edit it
kinetictype templates
kinetictype template quote --output my-quote.json
```

## The spec (one JSON file)

```json
{
  "title": "Title card",
  "width": 720, "height": 1280, "fps": 30, "duration_ms": 3000,
  "background": "#0B0B0F",
  "font": "examples/fixtures/Lato-Regular.ttf",
  "lines": [
    {"text": "KINETIC", "start_ms": 0, "end_ms": 2200, "size": 120,
     "color": "#FFFFFF", "x": "center", "y": 560, "animation": "fade", "bold": true},
    {"text": "type in motion", "start_ms": 600, "end_ms": 3000, "size": 56,
     "color": "#FFD166", "x": "center", "y": 700, "animation": "slide-up"}
  ]
}
```

| Field | Meaning | Limits |
|---|---|---|
| `width`, `height` | Canvas in pixels | 16..=1920, **must be even** (AV1 4:2:0) |
| `fps` | Frames per second | 1..=60 (default 30) |
| `duration_ms` | Clip length | 100..=30_000 (max 1,800 frames) |
| `background` | Canvas colour | `#RRGGBB` (default `#0B0B0F`) |
| `font` | TTF/OTF file | ≤ 64 MiB (default the bundled OFL Lato) |
| `lines` | Text lines | 1..=64, each 1..=200 chars |

Per line: `text`, `start_ms`, `end_ms` (start < end ≤ duration), `size` 8..=400 px (default 96), `color` `#RRGGBB` (default `#FFFFFF`), `x` `"center"` or a pixel offset (default center), `y` baseline in px (default 400), `animation` `"none" | "fade" | "slide-up" | "typewriter"` (default `"none"`), `bold` (default false). Animations: fade 300 ms fade-in; slide-up rises 40 px over 300 ms while fading in; typewriter reveals one character per 40 ms. Text with control characters (`\n`, `\t`, …) is rejected.

## MCP (for AI agents)

```sh
kinetictype mcp   # stdio JSON-RPC 2.0
```

Tools: `render_preview` (one PNG frame, base64, capped at 8 MiB), `render_video` (MP4 written to a path you choose — returns path, bytes, frame count, encode time), `validate_spec`, `list_templates`. Stdin lines are capped at 1 MiB. The server never writes a file except where you explicitly give a path, and that path goes through the same output guards as the CLI (no symlinks, no hardlinks, never the input file).

## Benchmarks

Measured on this VM (1.5 shared CPUs, release binary `kinetictype` 2,458,960 B, sha256 `c99ff4749786a29e73dc2e7ca820db6fec4926597dba137abbd032afe055ac3e`), mean of 3 runs, default clip `examples/title-card.json` (720x1280, 30 fps, 3 s, 90 frames):

| Metric | Value |
|---|---|
| Render (90 frames) | 329.8 ms (331.3 / 330.8 / 327.3) |
| Encode (AV1, rav1e speed 10, no SIMD) | 40,230 ms (40,480.1 / 40,762.5 / 39,448.4) — **0.45 s/frame** |
| Total render + encode | 40,560 ms (~41 s for a 3 s clip) |
| Cold start (`--version`) | ~3–9 ms (9 / 3 / 3 ms) |
| Peak RSS | 316,520 KiB (~309 MiB, rav1e lookahead dominates; frames stream, none are all held — was ~744 MB before the streaming fix, audit run-1) |
| Binary | 2,458,960 B |
| Tests | 39/39 (`cargo test`, debug + release) |
| Token saving | **4.8x** (spec 105 + command 11 = 116 tokens vs hand-written Remotion 553 tokens; tokens ≈ chars/4, see `benches/remotion-code.tsx` and `scripts/gen_bench_dump.py`) |

Shorter / smaller is much faster: the 1 s 480x854 demo clip (`examples/demo-clip.json`, 30 frames) encodes in ~5.6 s (0.19 s/frame).

**Why so slow?** The shipped binary uses rav1e with `default-features = false` + `threading` — no assembly, so `cargo install` works anywhere with just cargo and no nasm. Measured on synthetic gradients on this VM:

| Build | 720x1280 speed 10 | 480x854 speed 10 |
|---|---|---|
| With SIMD (nasm installed, probe only) | 0.08 s/frame | 0.03 s/frame |
| Without SIMD (the shipped binary) | 0.34 s/frame | 0.16 s/frame |

Real text frames encode slower than synthetic gradients (0.45 vs 0.34 s/frame at 720p). If you build with nasm and rav1e's default `asm` feature, expect roughly 4–5x faster encodes — the README reports the portable number, not the fast one.

## How it works

- Text: `fontdue` rasterises glyphs from the OFL font; layout is manual per-glyph advance widths (no complex shaping in v1).
- Canvas: `tiny-skia` composites background + glyph coverage into a pixmap, converted to YUV420 (integer BT.601 limited range).
- Encode: `rav1e` 0.8 (pure Rust AV1, `default-features = false` + `threading`, no asm). Quantizer 100, keyframe at most every 60 frames.
- Mux: a minimal hand-written AV1-in-MP4 muxer (`src/mux.rs`) — `minimp4` only writes avc1/hvc1, so AV1 needs its own. It parses the sequence header OBU (bit-level, up to color_config) to build the av1C record. The sequence header OBU is kept **both** in av1C and in-band in key-frame samples: verified 6/12/2026 that ffmpeg/libdav1d 1.4.1 rejects every packet when the header lives only in av1C, and decodes the same stream fully (90/90 frames) when it is also in-band — the same choice ffmpeg's own AV1 muxer makes.
- Output validated with `ffprobe` + `ffmpeg` decode (90/90 frames) and a decoded frame checked by eye.

## Security

Fully offline: no HTTP client in the dependency tree, no network calls. See [SECURITY.md](SECURITY.md). Specs are capped at 1 MiB, fonts at 64 MiB, clips at 1,800 frames / 30 s. Output paths refuse symlinks and hardlinks and never overwrite an input file. Anti-reverse-engineering layers (strip symbols, `lto = "fat"`, `codegen-units = 1`, no secrets in the binary) are applied; no measure makes a binary invulnerable — the goal is to raise the cost of reversing above the value of cloning. See [docs/ANTI-REA.md](docs/ANTI-REA.md).

## License

MIT. The bundled font is Lato (SIL Open Font License 1.1, see `examples/fixtures/LICENSES.md`). A commercial license for a future Pro build is drafted in [docs/COMMERCIAL-LICENSE.md](docs/COMMERCIAL-LICENSE.md) (draft, not legal advice).

## Product page

https://creatorops-studio.com/products/kinetictype
