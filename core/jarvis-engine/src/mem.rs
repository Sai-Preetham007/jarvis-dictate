/// Peak resident memory of this process so far, in bytes: `ru_maxrss` on macOS/Unix,
/// `PeakWorkingSetSize` on Windows. `None` if the OS call fails.
pub fn peak_working_set_bytes() -> Option<u64> {
    imp::peak()
}

/// CPU time (user + kernel, all threads) this process has used so far, in seconds.
pub fn process_cpu_seconds() -> Option<f64> {
    imp::cpu_seconds()
}

#[cfg(unix)]
mod imp {
    pub fn cpu_seconds() -> Option<f64> {
        // SAFETY: getrusage fills the struct we own.
        let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } != 0 {
            return None;
        }
        let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
        Some(tv(ru.ru_utime) + tv(ru.ru_stime))
    }

    pub fn peak() -> Option<u64> {
        // SAFETY: getrusage fills the struct we own.
        let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } != 0 {
            return None;
        }
        let max = ru.ru_maxrss as u64;
        // macOS reports bytes; Linux reports kilobytes.
        Some(if cfg!(target_os = "macos") {
            max
        } else {
            max * 1024
        })
    }
}

#[cfg(windows)]
mod imp {
    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetProcessTimes(
            process: *mut core::ffi::c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut core::ffi::c_void,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }

    pub fn cpu_seconds() -> Option<f64> {
        let (mut c, mut e, mut k, mut u) = (
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
            FileTime::default(),
        );
        // SAFETY: GetCurrentProcess returns a pseudo-handle; the FILETIMEs are ours.
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
        let ticks = |t: FileTime| ((u64::from(t.high) << 32) | u64::from(t.low)) as f64 / 1e7; // 100 ns units
        (ok != 0).then(|| ticks(k) + ticks(u))
    }

    pub fn peak() -> Option<u64> {
        let mut c = ProcessMemoryCounters {
            cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
            page_fault_count: 0,
            peak_working_set_size: 0,
            working_set_size: 0,
            quota_peak_paged_pool_usage: 0,
            quota_paged_pool_usage: 0,
            quota_peak_non_paged_pool_usage: 0,
            quota_non_paged_pool_usage: 0,
            pagefile_usage: 0,
            peak_pagefile_usage: 0,
        };
        // SAFETY: GetCurrentProcess returns a pseudo-handle; the struct is ours and `cb` is its size.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        (ok != 0).then_some(c.peak_working_set_size as u64)
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    pub fn cpu_seconds() -> Option<f64> {
        None
    }

    pub fn peak() -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_a_plausible_peak() {
        let peak = super::peak_working_set_bytes().expect("peak memory is available");
        assert!(peak > 1_000_000, "peak {peak} bytes is implausibly small");
    }
}
