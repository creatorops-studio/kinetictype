//! Minimal AV1-in-MP4 muxer (ISOBMFF).
//!
//! minimp4 only writes avc1/hvc1 sample entries, so AV1 needs a
//! muxer of its own. This one writes exactly what a short
//! single-track clip needs: ftyp, moov (mvhd, trak with av01 +
//! av1C), and one mdat chunk holding every sample. All samples
//! share one duration (1/fps); key frames go in stss.
//!
//! The av1C config record is built by parsing the sequence header
//! OBU out of the first key-frame packet (bit-level parse up to
//! color_config). Per-sample OBU streams drop only the temporal
//! delimiter (implicit in MP4 sample timing). The sequence header
//! OBU is kept BOTH in av1C and in-band in key-frame samples:
//! verified 6/12/2026 that ffmpeg/libdav1d 1.4.1 rejects every
//! packet when the header lives only in av1C, and decodes the
//! same stream fully (90/90 frames) when it is also in-band.

use crate::encode::Packet;

/// OBU types we care about (AV1 spec section 5.3).
const OBU_SEQUENCE_HEADER: u8 = 1;
const OBU_TEMPORAL_DELIMITER: u8 = 2;

/// One OBU: type + the raw bytes (header + size + payload).
#[derive(Debug, Clone)]
struct Obu {
    obu_type: u8,
    /// Full OBU bytes as they appeared in the packet.
    bytes: Vec<u8>,
}

/// Split a packet's data into OBUs. Returns an error on a
/// truncated header, a bad LEB128 size, or a size past the end.
fn parse_obus(data: &[u8]) -> Result<Vec<Obu>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let start = pos;
        let header = data[pos];
        pos += 1;
        if header & 0x80 != 0 {
            return Err("OBU forbidden bit set".to_string());
        }
        let obu_type = (header >> 3) & 0x0f;
        let has_extension = (header >> 2) & 1 == 1;
        let has_size = (header >> 1) & 1 == 1;
        if header & 0x01 != 0 {
            return Err("OBU reserved bit set".to_string());
        }
        if has_extension {
            if pos >= data.len() {
                return Err("truncated OBU extension header".to_string());
            }
            pos += 1;
        }
        let payload_len = if has_size {
            let (size, used) = read_leb128(&data[pos..])?;
            pos += used;
            size
        } else {
            data.len() - pos
        };
        if pos + payload_len > data.len() {
            return Err(format!(
                "OBU type {} size {} overruns packet ({} bytes left)",
                obu_type,
                payload_len,
                data.len() - pos
            ));
        }
        pos += payload_len;
        out.push(Obu {
            obu_type,
            bytes: data[start..pos].to_vec(),
        });
    }
    Ok(out)
}

/// Read an unsigned LEB128 value. Returns (value, bytes used).
fn read_leb128(data: &[u8]) -> Result<(usize, usize), String> {
    let mut value: usize = 0;
    let mut shift = 0;
    for (i, &b) in data.iter().enumerate() {
        if i >= 8 {
            return Err("LEB128 too long".to_string());
        }
        value |= ((b & 0x7f) as usize) << shift;
        if b & 0x80 == 0 {
            return Ok((value, i + 1));
        }
        shift += 7;
    }
    Err("truncated LEB128".to_string())
}

/// MSB-first bit reader over a byte slice.
struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader { data, bit_pos: 0 }
    }

    fn bit(&mut self) -> Result<u32, String> {
        let byte = self
            .data
            .get(self.bit_pos / 8)
            .ok_or_else(|| "sequence header overrun".to_string())?;
        let b = (byte >> (7 - (self.bit_pos % 8))) & 1;
        self.bit_pos += 1;
        Ok(b as u32)
    }

    fn bits(&mut self, n: usize) -> Result<u32, String> {
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Ok(v)
    }

    /// Unsigned variable-length code (leading zeros, then a 1,
    /// then that many bits).
    fn uvlc(&mut self) -> Result<u32, String> {
        let mut zeros = 0usize;
        loop {
            if self.bit()? == 1 {
                break;
            }
            zeros += 1;
            if zeros > 31 {
                return Err("uvlc too long".to_string());
            }
        }
        if zeros == 0 {
            return Ok(0);
        }
        let v = self.bits(zeros)?;
        Ok((1u32 << zeros) - 1 + v)
    }
}

/// The fields the av1C box needs, parsed from a sequence header OBU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SeqHeaderInfo {
    seq_profile: u8,
    seq_level_idx_0: u8,
    seq_tier_0: bool,
    high_bitdepth: bool,
    twelve_bit: bool,
    monochrome: bool,
    subsampling_x: bool,
    subsampling_y: bool,
    chroma_sample_position: u8,
}

/// Parse the payload of a sequence header OBU (the bytes after the
/// OBU header + size). Follows AV1 spec section 5.5 up to and
/// including color_config; film grain is not needed for av1C.
/// Field order cross-checked against rav1e 0.8's writer
/// (src/header.rs: write_sequence_header_obu /
/// write_sequence_header).
fn parse_seq_header(payload: &[u8]) -> Result<SeqHeaderInfo, String> {
    let mut r = BitReader::new(payload);
    let seq_profile = r.bits(3)? as u8;
    let _still_picture = r.bit()?;
    let reduced = r.bit()? == 1;
    let mut seq_level_idx_0 = 0u8;
    let mut seq_tier_0 = false;
    if reduced {
        seq_level_idx_0 = r.bits(5)? as u8;
    } else {
        let timing_present = r.bit()? == 1;
        let mut decoder_model_present = false;
        let mut buffer_delay_len = 0usize;
        if timing_present {
            let _num_units = r.bits(32)?;
            let _time_scale = r.bits(32)?;
            let equal = r.bit()? == 1;
            if equal {
                let _ = r.uvlc()?;
            }
            decoder_model_present = r.bit()? == 1;
            if decoder_model_present {
                buffer_delay_len = r.bits(5)? as usize + 1;
                let _num_units_dec = r.bits(32)?;
                let _buf_removal_len = r.bits(5)?;
                let _frame_pres_len = r.bits(5)?;
            }
        }
        let initial_delay_present = r.bit()? == 1;
        let op_cnt = r.bits(5)? as usize + 1;
        for i in 0..op_cnt {
            let _op_idc = r.bits(12)?;
            let level = r.bits(5)? as u8;
            let tier = if level > 7 { r.bit()? == 1 } else { false };
            if i == 0 {
                seq_level_idx_0 = level;
                seq_tier_0 = tier;
            }
            if decoder_model_present {
                let present = r.bit()? == 1;
                if present {
                    let _ = r.bits(buffer_delay_len)?;
                    let _ = r.bits(buffer_delay_len)?;
                    let _ = r.bit()?;
                }
            }
            if initial_delay_present {
                let present = r.bit()? == 1;
                if present {
                    let _ = r.bits(4)?;
                }
            }
        }
    }
    let width_bits = r.bits(4)? as usize + 1;
    let height_bits = r.bits(4)? as usize + 1;
    let _max_w = r.bits(width_bits)?;
    let _max_h = r.bits(height_bits)?;
    // frame_id_numbers_present_flag IS a bit here (rav1e writes it
    // after max_frame_height_minus_1, before use_128x128_superblock).
    let frame_id_present = if reduced { false } else { r.bit()? == 1 };
    if frame_id_present {
        let _delta_len = r.bits(4)?;
        let _additional_len = r.bits(3)?;
    }
    let _use_128 = r.bit()?;
    let _filter_intra = r.bit()?;
    let _intra_edge = r.bit()?;
    if !reduced {
        let _interintra = r.bit()?;
        let _masked = r.bit()?;
        let _warped = r.bit()?;
        let _dual = r.bit()?;
        let enable_order_hint = r.bit()? == 1;
        if enable_order_hint {
            let _jnt = r.bit()?;
            let _ref_mvs = r.bit()?;
        }
        let choose_screen = r.bit()? == 1;
        if choose_screen {
            // seq_force_screen_content_tools (1 bit); if set,
            // seq_choose_integer_mv (1 bit).
            let force = r.bit()? == 1;
            if force {
                let _choose_int_mv = r.bit()?;
            }
        }
        if enable_order_hint {
            let _order_hint_bits = r.bits(3)?;
        }
    }
    let _superres = r.bit()?;
    let _cdef = r.bit()?;
    let _restoration = r.bit()?;
    // color_config()
    let high_bitdepth = r.bit()? == 1;
    let mut twelve_bit = false;
    let bit_depth: u32 = if seq_profile == 2 && high_bitdepth {
        twelve_bit = r.bit()? == 1;
        if twelve_bit {
            12
        } else {
            10
        }
    } else if seq_profile <= 2 {
        if high_bitdepth {
            10
        } else {
            8
        }
    } else {
        8
    };
    let monochrome = if seq_profile == 1 {
        false
    } else {
        r.bit()? == 1
    };
    let color_desc_present = r.bit()? == 1;
    let (mut cp, mut tc, mut mc) = (2u32, 2u32, 2u32);
    if color_desc_present {
        cp = r.bits(8)?;
        tc = r.bits(8)?;
        mc = r.bits(8)?;
    }
    let (sub_x, sub_y, csp) = if monochrome {
        let _color_range = r.bit()?;
        (true, true, 0u8)
    } else if cp == 1 && tc == 13 && mc == 0 {
        // BT.709 + sRGB + identity: full-range, no subsampling.
        (false, false, 0u8)
    } else {
        let _color_range = r.bit()?;
        if seq_profile == 0 {
            // 4:2:0: subsampling in both directions, and the
            // chroma sample position follows (2 bits).
            (true, true, r.bits(2)? as u8)
        } else if seq_profile == 1 {
            (false, false, 0u8)
        } else if bit_depth == 12 {
            let sx = r.bit()? == 1;
            let sy = if sx { r.bit()? == 1 } else { false };
            (sx, sy, if sx && sy { r.bits(2)? as u8 } else { 0 })
        } else {
            (true, false, 0u8)
        }
    };
    // separate_uv_delta_q is only present outside the two special
    // cases above (monochrome and BT.709/sRGB/identity).
    if !monochrome && !(cp == 1 && tc == 13 && mc == 0) {
        let _separate_uv = r.bit()?;
    }
    Ok(SeqHeaderInfo {
        seq_profile,
        seq_level_idx_0,
        seq_tier_0,
        high_bitdepth,
        twelve_bit,
        monochrome,
        subsampling_x: sub_x,
        subsampling_y: sub_y,
        chroma_sample_position: csp,
    })
}

/// Build the AV1CodecConfigurationRecord (av1C) payload: 4 header
/// bytes + the raw sequence header OBU(s).
fn av1c_payload(info: &SeqHeaderInfo, config_obus: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + config_obus.len());
    out.push(0x80 | 0x01); // marker(1) + version(7) = 1
    out.push(((info.seq_profile & 0x7) << 5) | (info.seq_level_idx_0 & 0x1f));
    let mut b2 = 0u8;
    if info.seq_tier_0 {
        b2 |= 0x80;
    }
    if info.high_bitdepth {
        b2 |= 0x40;
    }
    if info.twelve_bit {
        b2 |= 0x20;
    }
    if info.monochrome {
        b2 |= 0x10;
    }
    if info.subsampling_x {
        b2 |= 0x08;
    }
    if info.subsampling_y {
        b2 |= 0x04;
    }
    b2 |= (info.chroma_sample_position & 0x3) << 1;
    // initial_presentation_delay_present = 0, reserved nibble = 0.
    out.push(b2);
    out.push(0x00);
    out.extend_from_slice(config_obus);
    out
}

/// Write a box: 32-bit big-endian size + type + payload.
fn bx(typ: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
    out.extend_from_slice(typ);
    out.extend_from_slice(payload);
    out
}

/// Write a FullBox: version (1 byte) + flags (3 bytes) + payload.
fn fullbox(typ: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(4 + payload.len());
    p.push(version);
    p.extend_from_slice(&flags.to_be_bytes()[1..]);
    p.extend_from_slice(payload);
    bx(typ, &p)
}

fn u16b(v: u16) -> [u8; 2] {
    v.to_be_bytes()
}
fn u32b(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

/// Mux encoded packets into a complete MP4 file (in memory).
/// `fps` is the clip frame rate; all samples share duration 1/fps.
pub fn mux_mp4(packets: &[Packet], width: u32, height: u32, fps: u32) -> Result<Vec<u8>, String> {
    if packets.is_empty() {
        return Err("no packets to mux".to_string());
    }
    if fps == 0 {
        return Err("fps must be > 0".to_string());
    }
    // Guard the u32 box-size casts below (audit run-1
    // needs_validation): a > 4 GiB file would silently truncate
    // box sizes. Unreachable in practice — the encoded bytes
    // would have to exceed 4 GiB in memory first — but refuse
    // loudly instead of writing a corrupt file.
    let total_encoded: u64 = packets.iter().map(|p| p.data.len() as u64).sum();
    if total_encoded > u32::MAX as u64 {
        return Err("encoded stream exceeds the 4 GiB MP4 limit".to_string());
    }
    // Packets must arrive in frame order (rav1e drains in order);
    // a gap or reorder would desync the sample table.
    for w in packets.windows(2) {
        if w[1].input_frameno <= w[0].input_frameno {
            return Err(format!(
                "packets out of order: frame {} after frame {}",
                w[1].input_frameno, w[0].input_frameno
            ));
        }
    }
    // Extract the sequence header OBU from the first key frame and
    // strip TD + sequence-header OBUs from every sample.
    let mut config_obus: Vec<u8> = Vec::new();
    let mut seq_info: Option<SeqHeaderInfo> = None;
    let mut samples: Vec<Vec<u8>> = Vec::with_capacity(packets.len());
    let mut keyframes: Vec<u32> = Vec::new();
    for (i, pkt) in packets.iter().enumerate() {
        let obus = parse_obus(&pkt.data)?;
        let mut sample: Vec<u8> = Vec::new();
        for obu in obus {
            match obu.obu_type {
                OBU_TEMPORAL_DELIMITER => { /* implicit in MP4 */ }
                OBU_SEQUENCE_HEADER => {
                    if seq_info.is_none() {
                        // The payload is the OBU bytes after the
                        // header + LEB128 size.
                        let payload = obu_payload(&obu.bytes)?;
                        let info = parse_seq_header(payload)?;
                        seq_info = Some(info);
                        config_obus.extend_from_slice(&obu.bytes);
                    }
                    // Keep the sequence header OBU in-band in the
                    // sample AS WELL as in av1C. Verified
                    // 6/12/2026: with the header only in av1C,
                    // ffmpeg/libdav1d 1.4.1 rejects every packet
                    // ("Error parsing OBU data", 0 frames decoded);
                    // with it in-band in key-frame samples, the
                    // same stream decodes fully (90/90 frames).
                    // This matches ffmpeg's own AV1 muxer, which
                    // also carries the header in-band.
                    sample.extend_from_slice(&obu.bytes);
                }
                _ => sample.extend_from_slice(&obu.bytes),
            }
        }
        if sample.is_empty() {
            return Err(format!(
                "packet {} has no frame data after OBU filtering",
                i
            ));
        }
        if pkt.is_key {
            keyframes.push((i + 1) as u32);
        }
        samples.push(sample);
    }
    let info = seq_info.ok_or_else(|| "no sequence header OBU in any packet".to_string())?;
    if keyframes.is_empty() {
        return Err("no key frame in stream".to_string());
    }

    let n = samples.len() as u32;
    let sample_sizes: Vec<u32> = samples.iter().map(|s| s.len() as u32).collect();
    let total_sample_bytes: usize = samples.iter().map(|s| s.len()).sum();

    // --- ftyp ---
    let mut ftyp_payload = Vec::new();
    ftyp_payload.extend_from_slice(b"av01");
    ftyp_payload.extend_from_slice(&0u32.to_be_bytes());
    ftyp_payload.extend_from_slice(b"av01iso6mp41");
    let ftyp = bx(b"ftyp", &ftyp_payload);

    // --- moov (built twice: once to measure its length for stco) ---
    let build_moov = |stco_value: u32| -> Vec<u8> {
        let timescale = fps;
        // mvhd
        let mut mvhd_p = Vec::new();
        mvhd_p.extend_from_slice(&0u32.to_be_bytes()); // creation
        mvhd_p.extend_from_slice(&0u32.to_be_bytes()); // modification
        mvhd_p.extend_from_slice(&timescale.to_be_bytes());
        mvhd_p.extend_from_slice(&n.to_be_bytes()); // duration
        mvhd_p.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
        mvhd_p.extend_from_slice(&0x0100u16.to_be_bytes()); // volume
        mvhd_p.extend_from_slice(&0u16.to_be_bytes());
        mvhd_p.extend_from_slice(&[0u8; 8]); // reserved
                                             // unity matrix
        for v in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
            mvhd_p.extend_from_slice(&v.to_be_bytes());
        }
        mvhd_p.extend_from_slice(&[0u8; 24]); // pre_defined
        mvhd_p.extend_from_slice(&2u32.to_be_bytes()); // next_track_ID
        let mvhd = fullbox(b"mvhd", 0, 0, &mvhd_p);

        // tkhd
        let mut tkhd_p = Vec::new();
        tkhd_p.extend_from_slice(&0u32.to_be_bytes());
        tkhd_p.extend_from_slice(&0u32.to_be_bytes());
        tkhd_p.extend_from_slice(&1u32.to_be_bytes()); // track_ID
        tkhd_p.extend_from_slice(&0u32.to_be_bytes()); // reserved
        tkhd_p.extend_from_slice(&n.to_be_bytes()); // duration
        tkhd_p.extend_from_slice(&[0u8; 8]); // reserved
        tkhd_p.extend_from_slice(&0u16.to_be_bytes()); // layer
        tkhd_p.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
        tkhd_p.extend_from_slice(&0u16.to_be_bytes()); // volume
        tkhd_p.extend_from_slice(&0u16.to_be_bytes()); // reserved
        for v in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
            tkhd_p.extend_from_slice(&v.to_be_bytes());
        }
        tkhd_p.extend_from_slice(&(width << 16).to_be_bytes());
        tkhd_p.extend_from_slice(&(height << 16).to_be_bytes());
        let tkhd = fullbox(b"tkhd", 0, 0x0000_07, &tkhd_p);

        // mdhd
        let mut mdhd_p = Vec::new();
        mdhd_p.extend_from_slice(&0u32.to_be_bytes());
        mdhd_p.extend_from_slice(&0u32.to_be_bytes());
        mdhd_p.extend_from_slice(&timescale.to_be_bytes());
        mdhd_p.extend_from_slice(&n.to_be_bytes());
        mdhd_p.extend_from_slice(&0x55c4u16.to_be_bytes()); // "und"
        mdhd_p.extend_from_slice(&0u16.to_be_bytes());
        let mdhd = fullbox(b"mdhd", 0, 0, &mdhd_p);

        // hdlr
        let mut hdlr_p = Vec::new();
        hdlr_p.extend_from_slice(&0u32.to_be_bytes());
        hdlr_p.extend_from_slice(b"vide");
        hdlr_p.extend_from_slice(&[0u8; 12]);
        hdlr_p.extend_from_slice(b"VideoHandler\0");
        let hdlr = fullbox(b"hdlr", 0, 0, &hdlr_p);

        // vmhd + dinf
        let vmhd = fullbox(b"vmhd", 0, 1, &[0, 0, 0, 0, 0, 0, 0, 0]);
        let url = fullbox(b"url ", 0, 1, &[]);
        let mut dref_p = Vec::new();
        dref_p.extend_from_slice(&1u32.to_be_bytes());
        dref_p.extend_from_slice(&url);
        let dref = fullbox(b"dref", 0, 0, &dref_p);
        let dinf = bx(b"dinf", &dref);

        // stsd: av01 sample entry + av1C
        let mut av01 = Vec::new();
        av01.extend_from_slice(&[0u8; 6]); // reserved
        av01.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
        av01.extend_from_slice(&[0u8; 16]); // pre_defined + reserved
        av01.extend_from_slice(&width.to_be_bytes()[2..]); // u16 width
        av01.extend_from_slice(&height.to_be_bytes()[2..]); // u16 height
        av01.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // horizresolution 72 dpi
        av01.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // vertresolution
        av01.extend_from_slice(&0u32.to_be_bytes()); // reserved
        av01.extend_from_slice(&1u16.to_be_bytes()); // frame_count
        av01.extend_from_slice(&[0u8; 32]); // compressorname
        av01.extend_from_slice(&0x0018u16.to_be_bytes()); // depth
        av01.extend_from_slice(&(-1i16).to_be_bytes()); // pre_defined
        let av1c = bx(b"av1C", &av1c_payload(&info, &config_obus));
        av01.extend_from_slice(&av1c);
        let stsd_entry = bx(b"av01", &av01);
        let mut stsd_p = Vec::new();
        stsd_p.extend_from_slice(&1u32.to_be_bytes());
        stsd_p.extend_from_slice(&stsd_entry);
        let stsd = fullbox(b"stsd", 0, 0, &stsd_p);

        // stts: one entry (n samples, delta 1)
        let mut stts_p = Vec::new();
        stts_p.extend_from_slice(&1u32.to_be_bytes());
        stts_p.extend_from_slice(&n.to_be_bytes());
        stts_p.extend_from_slice(&1u32.to_be_bytes());
        let stts = fullbox(b"stts", 0, 0, &stts_p);

        // stsc: one chunk, all samples, description 1
        let mut stsc_p = Vec::new();
        stsc_p.extend_from_slice(&1u32.to_be_bytes());
        stsc_p.extend_from_slice(&1u32.to_be_bytes());
        stsc_p.extend_from_slice(&n.to_be_bytes());
        stsc_p.extend_from_slice(&1u32.to_be_bytes());
        let stsc = fullbox(b"stsc", 0, 0, &stsc_p);

        // stsz
        let mut stsz_p = Vec::new();
        stsz_p.extend_from_slice(&0u32.to_be_bytes()); // sample_size (0 = varied)
        stsz_p.extend_from_slice(&n.to_be_bytes());
        for s in &sample_sizes {
            stsz_p.extend_from_slice(&s.to_be_bytes());
        }
        let stsz = fullbox(b"stsz", 0, 0, &stsz_p);

        // stco: one chunk
        let mut stco_p = Vec::new();
        stco_p.extend_from_slice(&1u32.to_be_bytes());
        stco_p.extend_from_slice(&stco_value.to_be_bytes());
        let stco = fullbox(b"stco", 0, 0, &stco_p);

        // stss
        let mut stss_p = Vec::new();
        stss_p.extend_from_slice(&(keyframes.len() as u32).to_be_bytes());
        for k in &keyframes {
            stss_p.extend_from_slice(&k.to_be_bytes());
        }
        let stss = fullbox(b"stss", 0, 0, &stss_p);

        let mut stbl_p = Vec::new();
        stbl_p.extend_from_slice(&stsd);
        stbl_p.extend_from_slice(&stts);
        stbl_p.extend_from_slice(&stsc);
        stbl_p.extend_from_slice(&stsz);
        stbl_p.extend_from_slice(&stco);
        stbl_p.extend_from_slice(&stss);
        let stbl = bx(b"stbl", &stbl_p);

        let mut minf_p = Vec::new();
        minf_p.extend_from_slice(&vmhd);
        minf_p.extend_from_slice(&dinf);
        minf_p.extend_from_slice(&stbl);
        let minf = bx(b"minf", &minf_p);

        let mut mdia_p = Vec::new();
        mdia_p.extend_from_slice(&mdhd);
        mdia_p.extend_from_slice(&hdlr);
        mdia_p.extend_from_slice(&minf);
        let mdia = bx(b"mdia", &mdia_p);

        let mut trak_p = Vec::new();
        trak_p.extend_from_slice(&tkhd);
        trak_p.extend_from_slice(&mdia);
        let trak = bx(b"trak", &trak_p);

        let mut moov_p = Vec::new();
        moov_p.extend_from_slice(&mvhd);
        moov_p.extend_from_slice(&trak);
        bx(b"moov", &moov_p)
    };

    let moov_probe = build_moov(0);
    // mdat header is 8 bytes; chunk data starts after ftyp + moov.
    let stco_value = u32::try_from(ftyp.len() + moov_probe.len() + 8)
        .map_err(|_| "MP4 header offset exceeds 4 GiB".to_string())?;
    let moov = build_moov(stco_value);

    // --- mdat ---
    let mut mdat_payload = Vec::with_capacity(total_sample_bytes);
    for s in &samples {
        mdat_payload.extend_from_slice(s);
    }
    let mdat = bx(b"mdat", &mdat_payload);

    let mut out = Vec::with_capacity(ftyp.len() + moov.len() + mdat.len());
    out.extend_from_slice(&ftyp);
    out.extend_from_slice(&moov);
    out.extend_from_slice(&mdat);
    Ok(out)
}

/// Return the payload bytes of one OBU (after its header + size).
fn obu_payload(obu_bytes: &[u8]) -> Result<&[u8], String> {
    let mut pos = 0usize;
    let header = obu_bytes[0];
    pos += 1;
    if (header >> 2) & 1 == 1 {
        pos += 1; // extension header
    }
    if (header >> 1) & 1 == 1 {
        let (_, used) = read_leb128(&obu_bytes[pos..])?;
        pos += used;
    }
    Ok(&obu_bytes[pos..])
}

// Keep the helpers referenced (they are part of the muxer API).
#[allow(dead_code)]
fn _helpers() {
    let _ = u16b(0);
    let _ = u32b(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode::{encode_frames, EncodeConfig};
    use crate::font::load_font;
    use crate::render::render_frame_yuv;
    use crate::spec::Spec;
    use std::path::Path;

    fn tiny_clip() -> (Vec<Packet>, u32, u32, u32) {
        let spec = Spec {
            title: "t".into(),
            width: 64,
            height: 64,
            fps: 10,
            duration_ms: 300,
            background: "#000000".into(),
            font: "examples/fixtures/Lato-Regular.ttf".into(),
            lines: vec![],
        };
        let font = load_font(Path::new(&spec.font)).unwrap();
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
        (pkts, 64, 64, 10)
    }

    #[test]
    fn mux_produces_boxes() {
        let (pkts, w, h, fps) = tiny_clip();
        let mp4 = mux_mp4(&pkts, w, h, fps).unwrap();
        // Top-level boxes must be ftyp, moov, mdat in order.
        assert_eq!(&mp4[4..8], b"ftyp");
        // A box's size includes its own 8-byte header, so moov
        // starts exactly at the ftyp size.
        let moov_off = u32::from_be_bytes(mp4[0..4].try_into().unwrap()) as usize;
        assert_eq!(&mp4[moov_off + 4..moov_off + 8], b"moov");
        let mdat_off =
            moov_off + u32::from_be_bytes(mp4[moov_off..moov_off + 4].try_into().unwrap()) as usize;
        assert_eq!(&mp4[mdat_off + 4..mdat_off + 8], b"mdat");
        assert!(mp4.len() > 100);
        // The av1C box must be present inside moov.
        let av1c = mp4
            .windows(4)
            .position(|w| w == b"av1C")
            .expect("av1C box missing");
        assert!(av1c < mdat_off);
    }

    #[test]
    fn first_sample_carries_seq_header() {
        // Regression test (6/12/2026): ffmpeg/libdav1d 1.4.1
        // rejects every packet when the sequence header lives
        // only in av1C, and decodes fully when it is also
        // in-band in key-frame samples. The first sample must
        // therefore contain a sequence header OBU.
        let (pkts, w, h, fps) = tiny_clip();
        let mp4 = mux_mp4(&pkts, w, h, fps).unwrap();
        let moov_off = u32::from_be_bytes(mp4[0..4].try_into().unwrap()) as usize;
        let mdat_off =
            moov_off + u32::from_be_bytes(mp4[moov_off..moov_off + 4].try_into().unwrap()) as usize;
        let mdat_size =
            u32::from_be_bytes(mp4[mdat_off..mdat_off + 4].try_into().unwrap()) as usize;
        let _ = mdat_size;
        // The mdat payload is a concatenation of well-formed
        // samples, so parsing it as one OBU stream yields the
        // first sample's first OBU at index 0.
        let first = &mp4[mdat_off + 8..];
        let obus = parse_obus(first).expect("mdat must parse as OBUs");
        // The first OBU of the first sample must be the sequence
        // header (rav1e emits TD, seq header, frame — TD is
        // stripped, so the seq header comes first).
        assert!(
            !obus.is_empty() && obus[0].obu_type == OBU_SEQUENCE_HEADER,
            "first sample must start with a sequence header OBU, got {:?}",
            obus.first().map(|o| o.obu_type)
        );
    }

    #[test]
    fn seq_header_parses_to_profile0() {
        let (pkts, _, _, _) = tiny_clip();
        // Find the sequence header OBU in the first packet.
        let obus = parse_obus(&pkts[0].data).unwrap();
        let seq = obus
            .iter()
            .find(|o| o.obu_type == OBU_SEQUENCE_HEADER)
            .expect("no sequence header OBU");
        let payload = obu_payload(&seq.bytes).unwrap();
        let info = parse_seq_header(payload).unwrap();
        assert_eq!(info.seq_profile, 0);
        assert!(!info.high_bitdepth);
        assert!(info.subsampling_x && info.subsampling_y);
    }

    #[test]
    fn empty_packets_rejected() {
        assert!(mux_mp4(&[], 64, 64, 10).is_err());
    }
}
