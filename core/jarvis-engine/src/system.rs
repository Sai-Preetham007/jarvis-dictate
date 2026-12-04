//! What the report says about the machine: OS, CPU model, core count, RAM and the CPU
//! instruction sets that decide how fast (or whether) ONNX Runtime runs.

use serde_json::{json, Value};
use std::process::Command;

pub fn system_info() -> Value {
    let (cpu_model, features) = cpu();
    json!({
        "os": os_version(),
        "arch": std::env::consts::ARCH,
        "cpu_model": cpu_model,
        "logical_cores": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
        "ram_bytes": ram_bytes(),
        "cpu_features": features,
        "windows_api_features": windows_api_features(),
    })
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

// ---------------------------------------------------------------- CPU

#[cfg(target_arch = "x86_64")]
fn cpu() -> (String, Value) {
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    // SAFETY: cpuid is available on every x86_64 CPU.
    #[allow(unused_unsafe)]
    unsafe {
        let max = __cpuid(0).eax;
        let l1 = __cpuid(1);
        let l7 = if max >= 7 {
            __cpuid_count(7, 0)
        } else {
            __cpuid(0)
        };
        let l7_1 = if max >= 7 && l7.eax >= 1 {
            __cpuid_count(7, 1)
        } else {
            __cpuid(0)
        };
        let bit = |v: u32, n: u32| v & (1 << n) != 0;
        let features = json!({
            "sse4.2": bit(l1.ecx, 20),
            "fma": bit(l1.ecx, 12),
            "avx": bit(l1.ecx, 28),
            "avx2": bit(l7.ebx, 5),
            "avx512f": bit(l7.ebx, 16),
            "avx512bw": bit(l7.ebx, 30),
            "avx512vl": bit(l7.ebx, 31),
            "avx512_vnni": bit(l7.ecx, 11),
            "avx_vnni": bit(l7_1.eax, 4),
        });
        let mut brand = Vec::new();
        if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
            for leaf in 0x8000_0002u32..=0x8000_0004 {
                let r = __cpuid(leaf);
                for reg in [r.eax, r.ebx, r.ecx, r.edx] {
                    brand.extend_from_slice(&reg.to_le_bytes());
                }
            }
        }
        let brand = String::from_utf8_lossy(&brand)
            .trim_matches(char::from(0))
            .trim()
            .to_string();
        (
            if brand.is_empty() {
                "unknown x86-64 CPU".into()
            } else {
                brand
            },
            features,
        )
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn cpu() -> (String, Value) {
    let model = run("sysctl", &["-n", "machdep.cpu.brand_string"])
        .unwrap_or_else(|| std::env::consts::ARCH.into());
    (
        model,
        json!({ "note": "not x86-64; AVX flags do not apply" }),
    )
}

// ---------------------------------------------------------------- OS and RAM

#[cfg(windows)]
fn os_version() -> String {
    run("cmd", &["/C", "ver"]).unwrap_or_else(|| "Windows (version unknown)".into())
}

#[cfg(target_os = "macos")]
fn os_version() -> String {
    format!(
        "macOS {}",
        run("sw_vers", &["-productVersion"]).unwrap_or_default()
    )
}

#[cfg(not(any(windows, target_os = "macos")))]
fn os_version() -> String {
    std::env::consts::OS.into()
}

#[cfg(windows)]
fn ram_bytes() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }
    let mut m = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    // SAFETY: the struct is ours and `length` is its size.
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.total_phys)
}

#[cfg(not(windows))]
fn ram_bytes() -> Option<u64> {
    run("sysctl", &["-n", "hw.memsize"])?.parse().ok()
}

// ---------------------------------------------------------------- Windows' own answer

/// `IsProcessorFeaturePresent`: whether Windows itself reports the feature as usable
/// (it also checks that the OS saves the wider registers). `null` off Windows.
#[cfg(windows)]
fn windows_api_features() -> Value {
    #[link(name = "kernel32")]
    extern "system" {
        fn IsProcessorFeaturePresent(feature: u32) -> i32;
    }
    let present = |f: u32| unsafe { IsProcessorFeaturePresent(f) } != 0;
    json!({
        "sse4.2": present(38), // PF_SSE4_2_INSTRUCTIONS_AVAILABLE
        "avx": present(39),    // PF_AVX_INSTRUCTIONS_AVAILABLE
        "avx2": present(40),   // PF_AVX2_INSTRUCTIONS_AVAILABLE
        "avx512f": present(41), // PF_AVX512F_INSTRUCTIONS_AVAILABLE
    })
}

#[cfg(not(windows))]
fn windows_api_features() -> Value {
    Value::Null
}
