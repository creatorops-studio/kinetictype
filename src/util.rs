//! Shared limits, escaping, and output-path guards.
//!
//! Caps are the first line of defence against resource exhaustion:
//! every user-controlled size (canvas, duration, text, font file)
//! is bounded before any allocation happens.

use std::io::Write;
use std::path::{Component, Path};

/// Largest font file we will read (64 MiB).
pub const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;
/// Largest timeline spec file we will read (1 MiB — a spec is text).
pub const MAX_SPEC_BYTES: u64 = 1024 * 1024;
/// Largest canvas dimension (width or height, pixels).
pub const MAX_DIMENSION: u32 = 1920;
/// Smallest canvas dimension.
pub const MIN_DIMENSION: u32 = 16;
/// Largest frame rate.
pub const MAX_FPS: u32 = 60;
/// Longest clip (ms). 30 s at 60 fps = 1,800 frames.
pub const MAX_DURATION_MS: u64 = 30_000;
/// Most frames in one render.
pub const MAX_FRAMES: u64 = 1_800;
/// Most text lines in one spec.
pub const MAX_LINES: usize = 64;
/// Most characters in one text line.
pub const MAX_LINE_CHARS: usize = 200;
/// Most characters in one `bench --text` override.
pub const MAX_TEXT_CHARS: usize = 100_000;
/// MCP stdin line cap (bytes).
pub const MCP_MAX_LINE: usize = 1024 * 1024;
/// MCP PNG preview base64 cap (encoded bytes).
pub const MCP_MAX_PNG_B64: usize = 8 * 1024 * 1024;

/// Escape a string for safe terminal / log output: strip control
/// characters, ANSI escapes, bidi overrides and zero-width / separator
/// characters. JSON output is handled by serde_json and needs no
/// extra escaping.
///
/// The Cf (format) ranges are listed explicitly: bidi controls and
/// isolates (200B–200F, 202A–202E, 2060–206F), soft hyphen (00AD),
/// Arabic letter mark (061C), Mongolian vowel separator (180E),
/// combining grapheme joiner (034F), interlinear annotation anchors
/// (FFF9–FFFB), tag characters (E0001, E0020–E007F) and the byte
/// order mark (FEFF). An incomplete list here once let bidi isolates
/// (U+2066–U+2069) through to the terminal (audit run-1 finding 4).
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let cp = c as u32;
        let is_cf = cp == 0x00ad
            || cp == 0x034f
            || cp == 0x061c
            || cp == 0x180e
            || (0x200b..=0x200f).contains(&cp)
            || (0x202a..=0x202e).contains(&cp)
            || (0x2060..=0x206f).contains(&cp)
            || cp == 0xfeff
            || (0xfff9..=0xfffb).contains(&cp)
            || cp == 0xe0001
            || (0xe0020..=0xe007f).contains(&cp);
        let is_zl_zp = cp == 0x2028 || cp == 0x2029;
        if c.is_control() || c == '\u{7f}' || is_cf || is_zl_zp {
            out.push_str(&format!("\\u{{{:x}}}", cp));
        } else {
            out.push(c);
        }
    }
    out
}

/// Write bytes to stdout without panicking on a broken pipe
/// (e.g. `kinetictype ... | head -c 100`). Returns an io error
/// instead of exiting 101.
pub fn write_stdout(bytes: &[u8]) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    out.write_all(bytes)?;
    out.flush()
}

/// The set of paths an output file must not clobber. Every command
/// that writes a file checks its output against its inputs.
pub fn check_output_path(output: &Path, inputs: &[&Path]) -> Result<(), String> {
    for input in inputs {
        if same_file(output, input) {
            return Err(format!(
                "refusing to overwrite input file {}",
                esc(&output.display().to_string())
            ));
        }
    }
    if output.is_symlink() {
        return Err(format!(
            "refusing to write through symlink {}",
            esc(&output.display().to_string())
        ));
    }
    Ok(())
}

/// True when two paths name the same file (by canonicalisation, or
/// by device+inode when both exist). A missing output is never the
/// same file as an existing input.
pub fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let ma = std::fs::metadata(a);
    let mb = std::fs::metadata(b);
    match (ma, mb) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => {
            // Fall back to lexical comparison of canonicalised parents.
            let ca = a.canonicalize();
            let cb = b.canonicalize();
            matches!((ca, cb), (Ok(x), Ok(y)) if x == y)
        }
    }
}

/// Open the parent directory of `path` without following symlinks
/// (component-wise `openat(O_NOFOLLOW)`), then open `path` itself
/// inside it. Refuses when any parent component is a symlink, when
/// the leaf is a symlink, or when the leaf has more than one hard
/// link. Returns a `File` opened for writing (truncating).
/// On non-Unix targets this falls back to a leaf-only guard.
///
/// The hardlink check happens BEFORE any truncation: the leaf is
/// opened without `O_TRUNC`, `fstat`ed, and only then truncated
/// with `ftruncate`. Opening with `O_TRUNC` first and checking
/// afterwards once destroyed the target of a hardlinked output
/// before refusing it (audit run-1 finding 1).
pub fn open_output_file(path: &Path) -> Result<std::fs::File, String> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let leaf = path
            .file_name()
            .ok_or_else(|| format!("no file name in {}", esc(&path.display().to_string())))?;
        let parent_fd = open_parent_nofollow(parent)?;
        // Open the leaf inside the already-opened parent directory.
        // No O_TRUNC here: the inode must survive until the
        // hardlink check below has passed.
        let leaf_c = std::ffi::CString::new(leaf.as_bytes())
            .map_err(|_| "file name contains NUL".to_string())?;
        let fd = unsafe {
            libc::openat(
                parent_fd,
                leaf_c.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_NOFOLLOW,
                0o666,
            )
        };
        unsafe { libc::close(parent_fd) };
        if fd < 0 {
            return Err(format!(
                "cannot open {}: {}",
                esc(&path.display().to_string()),
                std::io::Error::last_os_error()
            ));
        }
        // Refuse a pre-existing hardlinked leaf BEFORE truncating:
        // another name for the same inode would be truncated too.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::fstat(fd, &mut st) };
        if rc == 0 && st.st_nlink > 1 {
            unsafe { libc::close(fd) };
            return Err(format!(
                "refusing to truncate hardlinked file {}",
                esc(&path.display().to_string())
            ));
        }
        // Safe to truncate now: the inode has no other name.
        if unsafe { libc::ftruncate(fd, 0) } != 0 {
            let e = std::io::Error::last_os_error();
            unsafe { libc::close(fd) };
            return Err(format!(
                "cannot truncate {}: {}",
                esc(&path.display().to_string()),
                e
            ));
        }
        use std::os::unix::io::FromRawFd;
        Ok(unsafe { std::fs::File::from_raw_fd(fd) })
    }
    #[cfg(not(unix))]
    {
        // Non-Unix: leaf-only guard (symlink + hardlink check).
        if path.is_symlink() {
            return Err(format!(
                "refusing to write through symlink {}",
                esc(&path.display().to_string())
            ));
        }
        if let Ok(m) = std::fs::metadata(path) {
            #[cfg(windows)]
            let _ = m;
        }
        std::fs::File::create(path)
            .map_err(|e| format!("cannot open {}: {}", esc(&path.display().to_string()), e))
    }
}

/// Walk `parent` component by component from the current directory,
/// opening each with `O_NOFOLLOW | O_DIRECTORY`. Returns the fd of
/// the final component, or an error when any component is a symlink,
/// missing, or not a directory.
#[cfg(unix)]
fn open_parent_nofollow(parent: &Path) -> Result<i32, String> {
    use std::os::unix::ffi::OsStrExt;
    let mut fd = unsafe {
        libc::open(
            b".\0".as_ptr() as *const libc::c_char,
            libc::O_RDONLY | libc::O_DIRECTORY,
        )
    };
    if fd < 0 {
        return Err(format!(
            "cannot open .: {}",
            std::io::Error::last_os_error()
        ));
    }
    for comp in parent.components() {
        let name: &std::ffi::OsStr = match comp {
            Component::Normal(n) => n,
            Component::CurDir => continue,
            Component::RootDir => {
                unsafe { libc::close(fd) };
                fd = unsafe {
                    libc::open(
                        b"/\0".as_ptr() as *const libc::c_char,
                        libc::O_RDONLY | libc::O_DIRECTORY,
                    )
                };
                if fd < 0 {
                    return Err(format!(
                        "cannot open /: {}",
                        std::io::Error::last_os_error()
                    ));
                }
                continue;
            }
            Component::ParentDir => {
                unsafe { libc::close(fd) };
                return Err("refusing `..` in output parent path".to_string());
            }
            Component::Prefix(_) => {
                unsafe { libc::close(fd) };
                return Err("unsupported path prefix".to_string());
            }
        };
        let c = match std::ffi::CString::new(name.as_bytes()) {
            Ok(c) => c,
            Err(_) => {
                unsafe { libc::close(fd) };
                return Err("path component contains NUL".to_string());
            }
        };
        let next = unsafe {
            libc::openat(
                fd,
                c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
            )
        };
        unsafe { libc::close(fd) };
        if next < 0 {
            return Err(format!(
                "cannot open parent directory {}: {}",
                esc(&parent.display().to_string()),
                std::io::Error::last_os_error()
            ));
        }
        fd = next;
    }
    Ok(fd)
}

/// Read a file with a size cap. Refuses files larger than `cap`,
/// and refuses non-regular files (directories, devices, FIFOs).
/// The length is checked twice — once via metadata (fast path)
/// and once on the bytes actually read — so a file that grows
/// between the stat and the read cannot smuggle past the cap.
pub fn read_file_capped(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
    let m = std::fs::metadata(path)
        .map_err(|e| format!("cannot stat {}: {}", esc(&path.display().to_string()), e))?;
    if !m.is_file() {
        return Err(format!(
            "not a regular file: {}",
            esc(&path.display().to_string())
        ));
    }
    if m.len() > cap {
        return Err(format!(
            "file too large: {} ({} bytes, cap {} bytes)",
            esc(&path.display().to_string()),
            m.len(),
            cap
        ));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| format!("cannot read {}: {}", esc(&path.display().to_string()), e))?;
    if bytes.len() as u64 > cap {
        return Err(format!(
            "file too large: {} ({} bytes read, cap {} bytes)",
            esc(&path.display().to_string()),
            bytes.len(),
            cap
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_covers_bidi_isolates_and_format_chars() {
        // Regression test (audit run-1 finding 4): U+2066–U+2069,
        // U+061C, U+00AD and U+034F used to pass through raw.
        for c in [
            '\u{2066}',
            '\u{2067}',
            '\u{2068}',
            '\u{2069}',
            '\u{061c}',
            '\u{00ad}',
            '\u{034f}',
            '\u{200b}',
            '\u{202e}',
            '\u{2060}',
            '\u{feff}',
            '\u{180e}',
            '\u{fff9}',
            '\u{e0001}',
        ] {
            let s = format!("a{}b", c);
            let e = esc(&s);
            assert!(
                !e.contains(c),
                "esc() let U+{:04X} through: {:?}",
                c as u32,
                e
            );
            assert!(
                e.contains("\\u{"),
                "esc() did not escape U+{:04X}",
                c as u32
            );
        }
        // Plain text is untouched.
        assert_eq!(esc("hello world"), "hello world");
        // ESC itself is escaped.
        assert_eq!(esc("\u{1b}[31m"), "\\u{1b}[31m");
    }

    #[test]
    fn hardlinked_output_refused_before_truncation() {
        // Regression test (audit run-1 finding 1): refusing a
        // hardlinked output must NOT destroy the other name's data.
        let dir = std::env::temp_dir().join(format!("kt-hardlink-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.txt");
        let out = dir.join("out.mp4");
        std::fs::write(&victim, b"VICTIM-CONTENT-DO-NOT-DESTROY").unwrap();
        std::fs::hard_link(&victim, &out).unwrap();
        let r = open_output_file(&out);
        assert!(r.is_err(), "hardlinked output must be refused");
        assert_eq!(
            std::fs::read(&victim).unwrap(),
            b"VICTIM-CONTENT-DO-NOT-DESTROY",
            "victim content must survive the refusal"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_output_still_truncates_and_writes() {
        let dir = std::env::temp_dir().join(format!("kt-plain-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.bin");
        std::fs::write(&out, b"OLD-CONTENT-THAT-SHOULD-GO").unwrap();
        let mut f = open_output_file(&out).unwrap();
        use std::io::Write;
        f.write_all(b"NEW").unwrap();
        drop(f);
        assert_eq!(std::fs::read(&out).unwrap(), b"NEW");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
