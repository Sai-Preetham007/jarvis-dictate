use crate::error::{Error, Result};
use crate::ffi;
use std::ffi::CStr;
use std::path::Path;
use std::sync::Arc;

/// The only sherpa-onnx version the engine accepts (see `bench/models.md`).
pub const SHERPA_VERSION: &str = "2.0.3";

#[cfg(windows)]
pub(crate) const C_API: &str = "sherpa-onnx-c-api.dll";
#[cfg(windows)]
const ONNXRUNTIME: &str = "onnxruntime.dll";
#[cfg(target_os = "macos")]
pub(crate) const C_API: &str = "libsherpa-onnx-c-api.dylib";
#[cfg(target_os = "macos")]
const ONNXRUNTIME: &str = "libonnxruntime.dylib";
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) const C_API: &str = "libsherpa-onnx-c-api.so";
#[cfg(not(any(windows, target_os = "macos")))]
const ONNXRUNTIME: &str = "libonnxruntime.so";

/// A loaded sherpa-onnx C library. Shared (`Arc`) by every [`crate::Vad`] and
/// [`crate::OfflineRecognizer`], so it outlives all of them.
pub struct Engine {
    // Field order matters: the C API library must be unloaded before ONNX Runtime.
    pub(crate) api: ffi::SherpaOnnx,
    _onnxruntime: libloading::Library,
    version: String,
    git_sha1: String,
}

impl Engine {
    /// Loads `onnxruntime` and the sherpa-onnx C API from `lib_dir`.
    ///
    /// ONNX Runtime is loaded first, by absolute path, so the copy next to the C API
    /// is the one used (Windows ships an older `onnxruntime.dll` in System32).
    pub fn load(lib_dir: &Path) -> Result<Arc<Engine>> {
        let ort_path = lib_dir.join(ONNXRUNTIME);
        let api_path = lib_dir.join(C_API);
        for p in [&ort_path, &api_path] {
            if !p.is_file() {
                return Err(Error::Load(format!(
                    "{} not found. Run `python3 -I scripts/fetch-sherpa.py` (or set JARVIS_SHERPA_LIB_DIR).",
                    p.display()
                )));
            }
        }
        // SAFETY: loading the pinned sherpa-onnx / ONNX Runtime libraries runs their
        // initialisers, which is what we want; the files are hash-checked by the fetch script.
        let onnxruntime = unsafe { libloading::Library::new(&ort_path) }
            .map_err(|e| Error::Load(format!("cannot load {}: {e}", ort_path.display())))?;
        let api = unsafe { ffi::SherpaOnnx::new(&api_path) }
            .map_err(|e| Error::Load(format!("cannot load {}: {e}", api_path.display())))?;
        // SAFETY: both return static NUL-terminated strings.
        let version = unsafe { cstr(api.SherpaOnnxGetVersionStr()) };
        let git_sha1 = unsafe { cstr(api.SherpaOnnxGetGitSha1()) };
        if version != SHERPA_VERSION {
            return Err(Error::Version {
                expected: SHERPA_VERSION,
                found: version,
            });
        }
        Ok(Arc::new(Engine {
            api,
            _onnxruntime: onnxruntime,
            version,
            git_sha1,
        }))
    }

    /// The sherpa-onnx version string (always `2.0.3`).
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The sherpa-onnx git commit the library was built from.
    pub fn git_sha1(&self) -> &str {
        &self.git_sha1
    }
}

/// # Safety
/// `p` must be null or point to a NUL-terminated string.
pub(crate) unsafe fn cstr(p: *const std::os::raw::c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}
