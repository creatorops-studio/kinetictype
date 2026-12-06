//! MCP server over stdio (newline-delimited JSON-RPC 2.0).
//!
//! Tools: `render_preview` (one PNG frame, base64), `render_video`
//! (MP4 written to a caller-chosen path), `validate_spec`,
//! `list_templates`. Stdin lines are capped at 1 MiB; the PNG
//! preview base64 is capped at 8 MiB encoded. The server never
//! writes files except where the caller explicitly gives a path
//! (render_video), and that path goes through the same output
//! guards as the CLI.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;

use serde_json::{json, Value};

use crate::encode::{encode_frames, EncodeConfig};
use crate::font::load_font;
use crate::render::render_at;
use crate::spec::Spec;
use crate::templates;
use crate::util;

/// Encode a tiny-skia pixmap (opaque after the background fill) as
/// PNG bytes. Returns an error string on failure.
fn pixmap_to_png(pixmap: &tiny_skia::Pixmap) -> Result<Vec<u8>, String> {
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

/// Default encode settings shared with the CLI.
fn default_encode() -> EncodeConfig {
    EncodeConfig {
        speed: 10,
        quantizer: 100,
        keyframe_interval: 60,
    }
}

/// Run the MCP server on stdin/stdout. Returns when stdin hits EOF.
pub fn run_mcp() -> i32 {
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut line = String::new();
    loop {
        line.clear();
        match read_capped_line(&mut reader, &mut line) {
            Ok(0) => return 0, // EOF
            Ok(_) => {}
            Err(e) => {
                let _ = writeln!(
                    out,
                    "{}",
                    error_response(
                        Value::Null,
                        -32700,
                        &format!("line too long or unreadable: {}", e)
                    )
                );
                let _ = out.flush();
                continue;
            }
        }
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => {
                let _ = writeln!(
                    out,
                    "{}",
                    error_response(Value::Null, -32700, "Parse error")
                );
                let _ = out.flush();
                continue;
            }
        };
        // Notifications (no id) get no reply.
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        if id.is_null() {
            continue;
        }
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or(Value::Null);
        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "kinetictype", "version": env!("CARGO_PKG_VERSION") }
                }
            }),
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tool_definitions() }
            }),
            "tools/call" => {
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                call_tool(id.clone(), name, &args)
            }
            _ => error_response(id.clone(), -32601, "Method not found"),
        };
        let _ = writeln!(out, "{}", response);
        let _ = out.flush();
    }
}

/// The four tool definitions (shared by tools/list).
fn tool_definitions() -> Value {
    json!([
        {
            "name": "render_preview",
            "description": "Render one frame of a kinetic-type timeline spec as a PNG (base64). Arguments: spec (JSON string or object), at_ms (number, default 0).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "spec": { "description": "Timeline spec JSON (string or object)" },
                    "at_ms": { "type": "number", "description": "Frame time in milliseconds" }
                },
                "required": ["spec"]
            }
        },
        {
            "name": "render_video",
            "description": "Render a kinetic-type timeline spec to an MP4 (AV1) file. Arguments: spec (JSON string or object), output_path (string). Returns the path, byte size, frame count and encode time.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "spec": { "description": "Timeline spec JSON (string or object)" },
                    "output_path": { "type": "string" }
                },
                "required": ["spec", "output_path"]
            }
        },
        {
            "name": "validate_spec",
            "description": "Validate a kinetic-type timeline spec. Arguments: spec (JSON string or object). Returns valid (bool) and errors (list).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "spec": { "description": "Timeline spec JSON (string or object)" }
                },
                "required": ["spec"]
            }
        },
        {
            "name": "list_templates",
            "description": "List the built-in timeline templates (name, description, spec).",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

/// Read one line, refusing lines longer than the MCP cap.
/// When a line overruns the cap, the REST of that line is drained
/// and discarded before returning the error, so the remainder is
/// never parsed as a new request (an embedded request after the
/// 1 MiB boundary used to desync the stream — audit run-1
/// needs_validation, fixed here).
fn read_capped_line<R: BufRead>(reader: &mut R, line: &mut String) -> std::io::Result<usize> {
    // Read byte by byte up to the cap so a hostile 100 MB line
    // cannot allocate unboundedly.
    let mut buf: Vec<u8> = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = reader.read(&mut byte)?;
        if n == 0 {
            if buf.is_empty() {
                return Ok(0);
            }
            break;
        }
        buf.push(byte[0]);
        if buf.len() > util::MCP_MAX_LINE {
            // Drain the rest of this line so the next read starts
            // at a fresh request boundary.
            loop {
                let m = reader.read(&mut byte)?;
                if m == 0 || byte[0] == b'\n' {
                    break;
                }
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "line exceeds 1 MiB cap",
            ));
        }
        if byte[0] == b'\n' {
            break;
        }
    }
    *line = String::from_utf8_lossy(&buf).into_owned();
    Ok(buf.len())
}

fn error_response(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn tool_ok(id: Value, text: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": text }],
            "isError": false
        }
    })
}

fn tool_fail(id: Value, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "content": [{ "type": "text", "text": message }],
            "isError": true
        }
    })
}

/// Extract the spec JSON (string or object) from tool arguments.
fn spec_from_args(args: &Value) -> Result<String, String> {
    match args.get("spec") {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(v) if v.is_object() => Ok(serde_json::to_string(v).map_err(|e| e.to_string())?),
        _ => Err("missing required argument: spec".to_string()),
    }
}

fn call_tool(id: Value, name: &str, args: &Value) -> Value {
    let outcome: Result<String, String> = (|| match name {
        "validate_spec" => {
            let spec_json = spec_from_args(args)?;
            match Spec::parse(&spec_json) {
                Ok(spec) => Ok(serde_json::to_string(&json!({
                    "valid": true,
                    "frames": spec.frame_count(),
                    "lines": spec.lines.len()
                }))
                .unwrap()),
                Err(errors) => Ok(serde_json::to_string(&json!({
                    "valid": false,
                    "errors": errors
                }))
                .unwrap()),
            }
        }
        "list_templates" => {
            let list: Vec<Value> = templates::templates()
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "spec": t.spec
                    })
                })
                .collect();
            Ok(serde_json::to_string(&json!({ "templates": list })).unwrap())
        }
        "render_preview" => {
            let spec_json = spec_from_args(args)?;
            // `at_ms` must be a non-negative integer when present
            // (a string / negative / float used to be silently
            // coerced to 0) and inside the clip (audit run-1
            // finding 7); mirrors the CLI `--at` check.
            let at_ms = match args.get("at_ms") {
                None => 0,
                Some(v) => v.as_u64().ok_or_else(|| {
                    "at_ms must be a non-negative integer (milliseconds)".to_string()
                })?,
            };
            let spec = Spec::parse(&spec_json).map_err(|e| e.join("; "))?;
            if at_ms >= spec.duration_ms {
                return Err(format!(
                    "at_ms {} ms is past the clip end ({} ms)",
                    at_ms, spec.duration_ms
                ));
            }
            let font = load_font(Path::new(&spec.font))?;
            let frame = render_at(&spec, &font, at_ms);
            let png = pixmap_to_png(&frame.pixmap)?;
            let b64 = base64_encode(&png);
            if b64.len() > util::MCP_MAX_PNG_B64 {
                return Err(format!(
                    "PNG preview too large ({} bytes base64, cap {})",
                    b64.len(),
                    util::MCP_MAX_PNG_B64
                ));
            }
            Ok(serde_json::to_string(&json!({
                "png_base64": b64,
                "width": spec.width,
                "height": spec.height,
                "at_ms": at_ms
            }))
            .unwrap())
        }
        "render_video" => {
            let spec_json = spec_from_args(args)?;
            let output = args
                .get("output_path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing required argument: output_path".to_string())?;
            let spec = Spec::parse(&spec_json).map_err(|e| e.join("; "))?;
            let out_path = Path::new(output);
            let font_path = Path::new(&spec.font);
            util::check_output_path(out_path, &[font_path])?;
            let font = load_font(font_path)?;
            let total = spec.frame_count();
            let t0 = std::time::Instant::now();
            // Stream frames one at a time (audit run-1 finding 2).
            let packets = encode_frames(
                (0..total).map(|i| crate::render::render_frame_yuv(&spec, &font, i)),
                total as usize,
                spec.fps,
                default_encode(),
                |_, _| {},
            )?;
            let encode_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let mp4 = crate::mux::mux_mp4(&packets, spec.width, spec.height, spec.fps)?;
            let mut file = util::open_output_file(out_path)?;
            use std::io::Write;
            file.write_all(&mp4)
                .map_err(|e| format!("cannot write {}: {}", util::esc(output), e))?;
            Ok(serde_json::to_string(&json!({
                "output_path": output,
                "bytes": mp4.len(),
                "frames": packets.len(),
                "encode_ms": encode_ms
            }))
            .unwrap())
        }
        _ => Err(format!("unknown tool: {}", name)),
    })();
    match outcome {
        Ok(text) => tool_ok(id, text),
        Err(e) => tool_fail(id, e),
    }
}

/// Minimal base64 encoder (standard alphabet, padded). Kept local
/// so the MCP path adds no dependency.
pub fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | (b[2] as u32);
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_shape() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
    }

    #[test]
    fn spec_from_string_and_object() {
        let s = spec_from_args(&json!({"spec": "{\"width\": 64}"})).unwrap();
        assert_eq!(s, "{\"width\": 64}");
        let o = spec_from_args(&json!({"spec": {"width": 64}})).unwrap();
        assert_eq!(o, "{\"width\":64}");
        assert!(spec_from_args(&json!({})).is_err());
    }

    #[test]
    fn unknown_tool_errors() {
        let r = call_tool(json!(1), "nope", &json!({}));
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(r["id"], 1);
    }

    #[test]
    fn validate_spec_tool() {
        let spec = r#"{"width": 720, "height": 1280, "fps": 10, "duration_ms": 300, "lines": [{"text": "Hi", "start_ms": 0, "end_ms": 300}]}"#;
        let r = call_tool(json!(2), "validate_spec", &json!({"spec": spec}));
        assert_eq!(r["result"]["isError"], false);
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        let v: Value = serde_json::from_str(text).unwrap();
        assert_eq!(v["valid"], true);
        assert_eq!(v["frames"], 3);
    }

    fn preview_spec() -> &'static str {
        r#"{"width": 64, "height": 64, "fps": 10, "duration_ms": 300, "lines": [{"text": "Hi", "start_ms": 0, "end_ms": 300, "size": 16, "y": 32}]}"#
    }

    #[test]
    fn render_preview_valid_at_ms() {
        let r = call_tool(
            json!(3),
            "render_preview",
            &json!({"spec": preview_spec(), "at_ms": 100}),
        );
        assert_eq!(r["result"]["isError"], false);
        let text = r["result"]["content"][0]["text"].as_str().unwrap();
        let v: Value = serde_json::from_str(text).unwrap();
        assert_eq!(v["at_ms"], 100);
        assert!(v["png_base64"].as_str().unwrap().len() > 100);
    }

    #[test]
    fn render_preview_at_ms_past_end_rejected() {
        // Regression test (audit run-1 finding 7): at_ms past the
        // clip end used to return a background frame instead of
        // an error.
        let r = call_tool(
            json!(4),
            "render_preview",
            &json!({"spec": preview_spec(), "at_ms": 999999}),
        );
        assert_eq!(r["result"]["isError"], true);
    }

    #[test]
    fn render_preview_at_ms_wrong_type_rejected() {
        // Regression test (audit run-1 finding 7): a string /
        // negative / float at_ms used to be silently coerced to 0.
        for bad in [json!("500"), json!(-5), json!(1.5)] {
            let r = call_tool(
                json!(5),
                "render_preview",
                &json!({"spec": preview_spec(), "at_ms": bad}),
            );
            assert_eq!(r["result"]["isError"], true, "at_ms={} accepted", bad);
        }
    }

    #[test]
    fn oversize_line_is_drained_not_desynced() {
        // Regression test (audit run-1 needs_validation): after a
        // >1 MiB line is refused, the next read must return the
        // following complete line, not the refused line's tail.
        use std::io::Cursor;
        let mut input = vec![b'x'; util::MCP_MAX_LINE + 100];
        input.push(b'\n');
        input.extend_from_slice(b"{\"jsonrpc\":\"2.0\"}\n");
        let mut reader = BufReader::new(Cursor::new(input));
        let mut line = String::new();
        assert!(read_capped_line(&mut reader, &mut line).is_err());
        let n = read_capped_line(&mut reader, &mut line).unwrap();
        assert!(n > 0);
        assert_eq!(line.trim(), "{\"jsonrpc\":\"2.0\"}");
    }
}
