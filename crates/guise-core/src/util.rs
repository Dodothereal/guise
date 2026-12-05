//! Small shared helpers: time, hashing, atomic writes and a tiny file logger.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// 64-bit FNV-1a, stable across platforms and releases (used to derive seeds and ids).
pub fn hash64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// SplitMix64 step; good enough to stretch a seed into independent streams.
pub fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Write a file so that readers never see a half-written version.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", fastrand::u32(..)));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    restrict_permissions(&tmp);
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Files that may hold credentials are readable by the owner only.
pub fn restrict_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Create a directory that only the current user can enter.
pub fn create_private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Remove a directory tree, retrying briefly because Windows keeps handles open for a moment
/// after a process exits.
pub fn remove_dir_all_retry(path: &Path) -> io::Result<()> {
    let mut last = None;
    for attempt in 0..8 {
        match fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(60 * (attempt + 1)));
            }
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("remove failed")))
}

/// Total size of a directory tree in bytes. Symlinks are not followed.
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                total += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    total
}

/// Copy a directory tree, skipping entries for which `skip` returns true (paths relative to `src`).
pub fn copy_dir_filtered(src: &Path, dst: &Path, skip: &dyn Fn(&Path) -> bool) -> io::Result<u64> {
    let mut copied = 0u64;
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let from = src.join(&rel);
        let to = dst.join(&rel);
        fs::create_dir_all(&to)?;
        for entry in fs::read_dir(&from)? {
            let entry = entry?;
            let child_rel = rel.join(entry.file_name());
            if skip(&child_rel) {
                continue;
            }
            let ft = entry.file_type()?;
            if ft.is_dir() {
                stack.push(child_rel);
            } else if ft.is_file() {
                copied += fs::copy(entry.path(), dst.join(&child_rel))?;
            }
        }
    }
    Ok(copied)
}

/// Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `2026-12-03T21:47:05Z`
pub fn iso_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, (rem / 60) % 60, rem % 60)
}

/// Offset of local time from UTC in seconds, read once from the operating system.
pub fn local_utc_offset() -> i64 {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| {
        #[cfg(unix)]
        {
            let t = now() as libc::time_t;
            let mut tm: libc::tm = unsafe { std::mem::zeroed() };
            let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
            if ok { tm.tm_gmtoff } else { 0 }
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
            let mut tzi: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
            let r = unsafe { GetTimeZoneInformation(&mut tzi) };
            let bias = match r {
                2 => tzi.Bias + tzi.DaylightBias,
                1 => tzi.Bias + tzi.StandardBias,
                _ => tzi.Bias,
            };
            -(bias as i64) * 60
        }
        #[cfg(not(any(unix, windows)))]
        {
            0
        }
    })
}

/// This computer's physical memory in MiB, measured the way Chromium measures it (0 if unknown).
pub fn physical_memory_mb() -> u64 {
    static MB: OnceLock<u64> = OnceLock::new();
    *MB.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            let mut size: u64 = 0;
            let mut len = std::mem::size_of::<u64>();
            let ok = unsafe { libc::sysctlbyname(c"hw.memsize".as_ptr(), (&mut size as *mut u64).cast(), &mut len, std::ptr::null_mut(), 0) } == 0;
            if ok { size / (1024 * 1024) } else { 0 }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let pages = unsafe { libc::sysconf(libc::_SC_PHYS_PAGES) };
            let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
            if pages > 0 && page > 0 { (pages as u64).saturating_mul(page as u64) / (1024 * 1024) } else { 0 }
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
            let mut st: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
            st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 { st.ullTotalPhys / (1024 * 1024) } else { 0 }
        }
        #[cfg(not(any(unix, windows)))]
        {
            0
        }
    })
}

/// This computer's main screen as browsers report it (logical pixels), with its pixel ratio, when
/// the system can tell without a window (macOS and Windows).
pub fn main_screen() -> Option<(u32, u32, f32)> {
    #[cfg(target_os = "macos")]
    {
        #[repr(C)]
        struct Rect {
            x: f64,
            y: f64,
            w: f64,
            h: f64,
        }
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGMainDisplayID() -> u32;
            fn CGDisplayBounds(display: u32) -> Rect;
            fn CGDisplayCopyDisplayMode(display: u32) -> *mut std::ffi::c_void;
            fn CGDisplayModeGetPixelWidth(mode: *mut std::ffi::c_void) -> usize;
            fn CGDisplayModeGetWidth(mode: *mut std::ffi::c_void) -> usize;
            fn CGDisplayModeRelease(mode: *mut std::ffi::c_void);
        }
        let id = unsafe { CGMainDisplayID() };
        let r = unsafe { CGDisplayBounds(id) };
        let (w, h) = (r.w.round(), r.h.round());
        let _ = (r.x, r.y);
        if !(w >= 1.0 && h >= 1.0) {
            return None;
        }
        let mut scale = 0.0f32;
        let mode = unsafe { CGDisplayCopyDisplayMode(id) };
        if !mode.is_null() {
            let (px, pt) = unsafe { (CGDisplayModeGetPixelWidth(mode), CGDisplayModeGetWidth(mode)) };
            if px > 0 && pt > 0 {
                scale = px as f32 / pt as f32;
            }
            unsafe { CGDisplayModeRelease(mode) };
        }
        Some((w as u32, h as u32, scale))
    }
    #[cfg(windows)]
    {
        // Not DPI-aware, so the system reports the size in the units the browser uses.
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        if w > 0 && h > 0 { Some((w as u32, h as u32, 0.0)) } else { None }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        None
    }
}

/// Human-friendly byte size: `1.4 GB`.
pub fn format_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else if v >= 100.0 {
        format!("{v:.0} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

// ---------------------------------------------------------------------------------------------
// Logging
// ---------------------------------------------------------------------------------------------

static LOG: OnceLock<Mutex<Option<File>>> = OnceLock::new();

/// Send log lines to `path`, rotating it to `.1` once it passes 1 MB.
pub fn init_log(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::metadata(path).map(|m| m.len() > 1_048_576).unwrap_or(false) {
        let _ = fs::rename(path, path.with_extension("log.1"));
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    // Logs can mention proxies and errors: readable by this user only.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path).ok();
    #[cfg(unix)]
    if file.is_some() {
        // Files created by older versions were readable by everyone.
        let _ = fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600));
    }
    let cell = LOG.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = cell.lock() {
        *g = file;
    }
}

#[doc(hidden)]
pub fn log_line(level: &str, msg: std::fmt::Arguments<'_>) {
    let line = format!("{} {level:<5} {msg}\n", iso_utc(now()));
    if let Some(cell) = LOG.get()
        && let Ok(mut g) = cell.lock()
        && let Some(f) = g.as_mut()
    {
        let _ = f.write_all(line.as_bytes());
        return;
    }
    if cfg!(debug_assertions) {
        eprint!("{line}");
    }
}

#[macro_export]
macro_rules! log_info { ($($t:tt)*) => { $crate::util::log_line("INFO", format_args!($($t)*)) } }
#[macro_export]
macro_rules! log_warn { ($($t:tt)*) => { $crate::util::log_line("WARN", format_args!($($t)*)) } }
#[macro_export]
macro_rules! log_error { ($($t:tt)*) => { $crate::util::log_line("ERROR", format_args!($($t)*)) } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(1_764_798_425), "2025-12-03T21:47:05Z");
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }
    #[test]
    fn hashing_is_stable() {
        assert_eq!(hash64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_ne!(mix64(1), mix64(2));
    }
    #[test]
    fn bytes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(300 * 1024 * 1024), "300 MB");
    }
    #[test]
    fn atomic_write_roundtrip() {
        let dir = std::env::temp_dir().join(format!("guise-test-{}", fastrand::u64(..)));
        let p = dir.join("a").join("b.json");
        write_atomic(&p, b"{\"x\":1}").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"{\"x\":1}");
        write_atomic(&p, b"2").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"2");
        remove_dir_all_retry(&dir).unwrap();
    }
}
