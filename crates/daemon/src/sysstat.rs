//! What the right side of the status bar can say about the machine: how busy the processors are,
//! how much memory is in use, the load, the host's name and the time. Each is one cheap system
//! call, made only when the bar asks and only when its turn comes; nothing here runs by itself.

/// The share of the processors that was busy between two looks.
#[derive(Default)]
pub struct CpuSampler {
    last: Option<(u64, u64)>,
}

impl CpuSampler {
    /// Whether a look has been made.
    #[cfg(test)]
    pub fn looked(&self) -> bool {
        self.last.is_some()
    }

    /// Look now; the figure is the busy share since the look before, in percent. The first look
    /// has nothing to compare with and gives none.
    pub fn sample(&mut self) -> Option<f64> {
        let (busy, total) = cpu_ticks()?;
        let before = self.last.replace((busy, total))?;
        let total_delta = total.checked_sub(before.1)?;
        if total_delta == 0 {
            return None;
        }
        Some((busy.saturating_sub(before.0)) as f64 * 100.0 / total_delta as f64)
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn mach_host_self() -> libc::mach_port_t;
}

/// The port of this machine, asked for once: each call to the system adds a reference to it.
#[cfg(target_os = "macos")]
fn mach_host() -> libc::mach_port_t {
    static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
    // SAFETY: a plain query that takes no arguments.
    *HOST.get_or_init(|| unsafe { mach_host_self() })
}

/// Busy and total processor ticks since boot.
#[cfg(target_os = "macos")]
fn cpu_ticks() -> Option<(u64, u64)> {
    let mut info = libc::host_cpu_load_info {
        cpu_ticks: [0; libc::CPU_STATE_MAX as usize],
    };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: `info` has room for `count` integers, which is what the call is told.
    let status = unsafe {
        libc::host_statistics(
            mach_host(),
            libc::HOST_CPU_LOAD_INFO,
            (&raw mut info).cast(),
            &mut count,
        )
    };
    if status != 0 {
        return None;
    }
    let ticks = info.cpu_ticks.map(u64::from);
    let idle = ticks[libc::CPU_STATE_IDLE as usize];
    let total: u64 = ticks.iter().sum();
    Some((total - idle, total))
}

#[cfg(target_os = "linux")]
fn cpu_ticks() -> Option<(u64, u64)> {
    let text = std::fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?.strip_prefix("cpu")?;
    let ticks: Vec<u64> = line
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    let idle = ticks.get(3)? + ticks.get(4).copied().unwrap_or(0);
    let total: u64 = ticks.iter().take(8).sum();
    Some((total.saturating_sub(idle), total))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn cpu_ticks() -> Option<(u64, u64)> {
    None
}

/// The share of memory in use, in percent: what programs hold and the system cannot give back
/// at once (not the files it keeps in memory only because there is room).
#[cfg(target_os = "macos")]
pub fn memory_percent() -> Option<f64> {
    let mut total: u64 = 0;
    let mut size = std::mem::size_of::<u64>();
    // SAFETY: the name is a C string and the buffer is the size it is told.
    let status = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut total).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || total == 0 {
        return None;
    }
    // SAFETY: all-zero is a valid value of this plain struct of integers.
    let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: `stats` has room for `count` integers, which is what the call is told.
    let status = unsafe {
        libc::host_statistics64(
            mach_host(),
            libc::HOST_VM_INFO64,
            (&raw mut stats).cast(),
            &mut count,
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: a plain query.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as u64;
    let pages = u64::from(stats.active_count)
        + u64::from(stats.wire_count)
        + u64::from(stats.compressor_page_count);
    Some((pages * page) as f64 * 100.0 / total as f64)
}

#[cfg(target_os = "linux")]
pub fn memory_percent() -> Option<f64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib = |key: &str| -> Option<f64> {
        text.lines()
            .find_map(|l| l.strip_prefix(key))?
            .trim_start_matches(':')
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    let total = kib("MemTotal")?;
    let available = kib("MemAvailable")?;
    (total > 0.0).then(|| (total - available) * 100.0 / total)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn memory_percent() -> Option<f64> {
    None
}

unsafe extern "C" {
    fn getloadavg(loadavg: *mut f64, nelem: libc::c_int) -> libc::c_int;
}

/// The load average of the last minute.
pub fn load_average() -> Option<f64> {
    let mut load = [0f64; 1];
    // SAFETY: one double of room, as told.
    let got = unsafe { getloadavg(load.as_mut_ptr(), 1) };
    (got >= 1).then_some(load[0])
}

/// The name of the machine, up to its first dot.
pub fn host_name() -> String {
    let mut buf = [0 as libc::c_char; 256];
    // SAFETY: the buffer is as long as it is told.
    if unsafe { libc::gethostname(buf.as_mut_ptr(), buf.len() - 1) } != 0 {
        return String::new();
    }
    // SAFETY: the buffer ends in a zero (it is zeroed and one byte is held back).
    let name = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy();
    name.split('.').next().unwrap_or("").to_string()
}

/// The local time written by a `strftime` format.
pub fn format_time(format: &str) -> String {
    let Ok(format) = std::ffi::CString::new(format) else {
        return String::new();
    };
    // SAFETY: a plain query of the clock.
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    // SAFETY: all-zero is a valid `tm`; `localtime_r` fills it.
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to values that live through the call.
    if unsafe { libc::localtime_r(&now, &mut parts) }.is_null() {
        return String::new();
    }
    let mut out = vec![0u8; 256];
    // SAFETY: the buffer is as long as it is told, and the format is a C string.
    let n = unsafe { libc::strftime(out.as_mut_ptr().cast(), out.len(), format.as_ptr(), &parts) };
    out.truncate(n);
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figures_are_in_range() {
        let mut cpu = CpuSampler::default();
        assert_eq!(
            cpu.sample(),
            None,
            "the first look has nothing to compare with"
        );
        // Burn a little time so that ticks pass.
        let until = std::time::Instant::now() + std::time::Duration::from_millis(1200);
        while std::time::Instant::now() < until {
            std::hint::black_box(1 + 1);
        }
        if let Some(p) = cpu.sample() {
            assert!((0.0..=100.0).contains(&p), "{p}");
        }
        let memory = memory_percent().expect("memory");
        assert!((0.1..=100.0).contains(&memory), "{memory}");
        assert!(load_average().expect("load") >= 0.0);
        assert!(!host_name().is_empty());
        assert!(!host_name().contains('.'));
    }

    #[test]
    fn time_follows_the_format() {
        let year = format_time("%Y");
        assert_eq!(year.len(), 4, "{year}");
        assert!(year.parse::<u32>().unwrap() >= 2024);
        assert_eq!(format_time("%H:%M").len(), 5);
        assert_eq!(format_time("x%%y"), "x%y");
        assert_eq!(format_time(""), "");
    }
}
