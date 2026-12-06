//! AV1 encoding via rav1e (pure Rust, royalty-free).
//!
//! Codec decision (measured 6/12/2026 on this VM, 1.5 shared
//! CPUs): AV1 via rav1e 0.8 with `default-features = false` +
//! `threading` — NO nasm/assembly, so `cargo install --git` works
//! anywhere with just cargo. With SIMD (nasm installed) 720x1280
//! speed 10 costs 0.08 s/frame; without SIMD (the shipped build)
//! it costs 0.34 s/frame. The README reports the portable number.
//! NO H.264 / x264 / OpenH264 anywhere (patent pool, GPL, and a
//! download-at-install requirement that breaks offline).

use rav1e::prelude::*;

use crate::render::YuvFrame;

/// One encoded frame: the AV1 packet bytes plus whether it is a
/// key frame (for the sync-sample table in the muxer).
#[derive(Debug)]
pub struct Packet {
    pub data: Vec<u8>,
    pub is_key: bool,
    pub input_frameno: u64,
}

/// Encoder settings (all user-visible through the spec / CLI flags).
#[derive(Debug, Clone, Copy)]
pub struct EncodeConfig {
    /// rav1e speed preset 0 (slowest, best) ..= 10 (fastest).
    pub speed: u8,
    /// Quantizer 0 (lossless-ish) ..= 255. 100 is good for text.
    pub quantizer: u8,
    /// Key frame at most every N frames (2 seconds by default).
    pub keyframe_interval: u64,
}

/// Encode a sequence of frames, consuming them one at a time from
/// an iterator. Frames are fed to rav1e as they arrive and dropped
/// after the copy — the caller must NOT collect them into a `Vec`
/// first: holding every frame cost ~5 MB/frame at 720x1280 and
/// OOM-killed a legal max-size spec (audit run-1 finding 2).
/// `total` is the expected frame count (for progress reporting and
/// the empty-clip check); `on_frame` is called after each frame is
/// fed and receives (frames_fed, frames_total).
pub fn encode_frames<I, F>(
    frames: I,
    total: usize,
    fps: u32,
    cfg: EncodeConfig,
    mut on_frame: F,
) -> Result<Vec<Packet>, String>
where
    I: Iterator<Item = YuvFrame>,
    F: FnMut(usize, usize),
{
    if total == 0 {
        return Err("no frames to encode".to_string());
    }
    let mut frames = frames.peekable();
    let first = frames
        .peek()
        .ok_or_else(|| "no frames to encode".to_string())?;
    let width = first.width as usize;
    let height = first.height as usize;
    let enc = EncoderConfig {
        width,
        height,
        speed_settings: SpeedSettings::from_preset(cfg.speed),
        quantizer: cfg.quantizer as usize,
        bit_depth: 8,
        chroma_sampling: ChromaSampling::Cs420,
        max_key_frame_interval: cfg.keyframe_interval,
        min_key_frame_interval: 1,
        ..Default::default()
    };
    let config = Config::new().with_encoder_config(enc);
    let mut ctx: Context<u8> = config
        .new_context()
        .map_err(|e| format!("cannot create encoder: {:?}", e))?;
    let mut packets: Vec<Packet> = Vec::new();
    for (i, frame) in frames.enumerate() {
        let mut f = ctx.new_frame();
        f.planes[0].copy_from_raw_u8(&frame.y, width, 1);
        f.planes[1].copy_from_raw_u8(&frame.u, width / 2, 1);
        f.planes[2].copy_from_raw_u8(&frame.v, width / 2, 1);
        ctx.send_frame(f)
            .map_err(|e| format!("encoder rejected frame {}: {:?}", i, e))?;
        drain(&mut ctx, &mut packets)?;
        on_frame(i + 1, total);
    }
    ctx.flush();
    drain(&mut ctx, &mut packets)?;
    if packets.is_empty() {
        return Err("encoder produced no packets".to_string());
    }
    // rav1e emits packets in display order (no reordering), so the
    // packet index matches the input frame number.
    let _ = fps;
    Ok(packets)
}

/// Pull all available packets out of the encoder context.
fn drain(ctx: &mut Context<u8>, out: &mut Vec<Packet>) -> Result<(), String> {
    loop {
        match ctx.receive_packet() {
            Ok(pkt) => out.push(Packet {
                data: pkt.data,
                is_key: pkt.frame_type == FrameType::KEY,
                input_frameno: pkt.input_frameno,
            }),
            // A frame was encoded without emitting a packet. This is
            // normal (rav1e docs) — keep pulling.
            Err(EncoderStatus::Encoded) => continue,
            Err(EncoderStatus::NeedMoreData) => break,
            Err(EncoderStatus::EnoughData) => break,
            Err(EncoderStatus::LimitReached) => break,
            Err(e) => return Err(format!("encoder error: {:?}", e)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::load_font;
    use crate::render::render_frame_yuv;
    use crate::spec::Spec;
    use std::path::Path;

    fn tiny_spec() -> Spec {
        Spec {
            title: "t".into(),
            width: 64,
            height: 64,
            fps: 10,
            duration_ms: 300,
            background: "#000000".into(),
            font: "examples/fixtures/Lato-Regular.ttf".into(),
            lines: vec![],
        }
    }

    #[test]
    fn encodes_three_frames() {
        let spec = tiny_spec();
        let font = load_font(Path::new(&spec.font)).unwrap();
        // Streaming: frames arrive from a lazy iterator, never
        // collected into a Vec (audit run-1 finding 2).
        let pkts = encode_frames(
            (0..3).map(|i| render_frame_yuv(&spec, &font, i)),
            3,
            spec.fps,
            EncodeConfig {
                speed: 10,
                quantizer: 100,
                keyframe_interval: 60,
            },
            |_, _| {},
        )
        .unwrap();
        assert_eq!(pkts.len(), 3);
        assert!(pkts[0].is_key, "first packet must be a key frame");
        assert!(pkts.iter().all(|p| !p.data.is_empty()));
    }

    #[test]
    fn empty_frames_rejected() {
        let r = encode_frames(
            std::iter::empty(),
            0,
            30,
            EncodeConfig {
                speed: 10,
                quantizer: 100,
                keyframe_interval: 60,
            },
            |_, _| {},
        );
        assert!(r.is_err());
    }

    #[test]
    fn iterator_shorter_than_total_rejected() {
        // An iterator that yields nothing while total > 0 must not
        // produce a bogus empty encode.
        let r = encode_frames(
            std::iter::empty(),
            3,
            30,
            EncodeConfig {
                speed: 10,
                quantizer: 100,
                keyframe_interval: 60,
            },
            |_, _| {},
        );
        assert!(r.is_err());
    }
}
