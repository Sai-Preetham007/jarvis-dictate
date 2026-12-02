//! W1 UniFFI spike: proves every value shape the real core will pass to Swift,
//! error mapping, and one shared object used from many threads.
//! Milestone 1 (W1a) is `core_version`. Nothing here performs any system action.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

uniffi::setup_scaffolding!();

// ---------------------------------------------------------------- Milestone 1

/// Milestone 1: one function, called from a standalone Swift package.
#[uniffi::export]
pub fn core_version() -> String {
    format!("uniffi_demo {}", env!("CARGO_PKG_VERSION"))
}

// ---------------------------------------------------------------- value shapes

/// Enum without data.
#[derive(uniffi::Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandSource {
    WakeWord,
    Hotkey,
}

/// Record.
#[derive(uniffi::Record, Debug, Clone, PartialEq)]
pub struct CommandRequest {
    pub transcript: String,
    pub source: CommandSource,
    pub voice_verified: bool,
}

/// Enum carrying data.
#[derive(uniffi::Enum, Debug, Clone, PartialEq, Eq)]
pub enum JarvisAction {
    OpenApp { name: String },
    SetVolume { level: u8 },
    Unknown,
}

/// Error that arrives in Swift as a thrown error.
#[derive(uniffi::Error, Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    EmptyTranscript,
    VolumeOutOfRange { level: u32 },
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::EmptyTranscript => write!(f, "empty transcript"),
            CoreError::VolumeOutOfRange { level } => write!(f, "volume {level} is outside 0-100"),
        }
    }
}

impl std::error::Error for CoreError {}

/// Result<_, CoreError> -> Swift `throws`.
#[uniffi::export]
pub fn parse_volume(level: u32) -> Result<u8, CoreError> {
    if level <= 100 {
        Ok(level as u8)
    } else {
        Err(CoreError::VolumeOutOfRange { level })
    }
}

/// Vec<String>.
#[uniffi::export]
pub fn split_words(text: String) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

/// Option<u8>.
#[uniffi::export]
pub fn trailing_number(text: String) -> Option<u8> {
    text.split_whitespace().last()?.parse().ok()
}

/// Record in, String out.
#[uniffi::export]
pub fn describe(request: CommandRequest) -> String {
    format!(
        "{:?} via {:?}, voice verified: {}",
        request.transcript, request.source, request.voice_verified
    )
}

// ---------------------------------------------------------------- shared object

/// Immutable state. Writers replace the whole snapshot; readers never see a mix.
#[derive(Debug)]
struct Snapshot {
    apps: Vec<String>,
    generation: u64,
}

/// Counts live `Router` objects, to prove Swift releases each one exactly once.
static LIVE_ROUTERS: AtomicU64 = AtomicU64::new(0);

#[uniffi::export]
pub fn live_router_count() -> u64 {
    LIVE_ROUTERS.load(Ordering::SeqCst)
}

/// The result of one resolve, with the snapshot it was computed from.
#[derive(uniffi::Record, Debug, Clone, PartialEq)]
pub struct Resolution {
    pub action: JarvisAction,
    pub generation: u64,
    pub app_count: u32,
}

/// Ownership and locking:
/// - UniFFI holds every object as `Arc<Router>`, so `Router` is `Send + Sync` and
///   every method takes `&self`.
/// - State lives in an immutable `Snapshot` behind `RwLock<Arc<Snapshot>>`.
/// - Readers clone the `Arc` under a short read lock, then work without any lock.
/// - Writers build a new snapshot and swap it in under the write lock.
/// - No lock is ever held while calling back into Swift (there are no callbacks).
#[derive(uniffi::Object, Debug)]
pub struct Router {
    state: RwLock<Arc<Snapshot>>,
}

impl Router {
    fn snapshot(&self) -> Arc<Snapshot> {
        // A poisoned lock only means another thread panicked mid-swap; the Arc
        // inside is still a complete snapshot, so keep serving it.
        Arc::clone(&self.state.read().unwrap_or_else(|e| e.into_inner()))
    }

    fn resolve_in(snapshot: &Snapshot, transcript: &str) -> Result<JarvisAction, CoreError> {
        let text = transcript.trim();
        if text.is_empty() {
            return Err(CoreError::EmptyTranscript);
        }
        let lower = text.to_lowercase();
        if let Some(rest) = lower.strip_prefix("open ") {
            let wanted = rest.trim();
            return Ok(snapshot
                .apps
                .iter()
                .find(|a| a.to_lowercase() == wanted)
                .map(|a| JarvisAction::OpenApp { name: a.clone() })
                .unwrap_or(JarvisAction::Unknown));
        }
        if let Some(rest) = lower.strip_prefix("volume ") {
            let level: u32 = rest.trim().parse().map_err(|_| CoreError::VolumeOutOfRange { level: u32::MAX })?;
            return Ok(JarvisAction::SetVolume { level: parse_volume(level)? });
        }
        Ok(JarvisAction::Unknown)
    }
}

impl Drop for Router {
    fn drop(&mut self) {
        LIVE_ROUTERS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[uniffi::export]
impl Router {
    #[uniffi::constructor]
    pub fn new(apps: Vec<String>) -> Arc<Self> {
        LIVE_ROUTERS.fetch_add(1, Ordering::SeqCst);
        Arc::new(Self { state: RwLock::new(Arc::new(Snapshot { apps, generation: 0 })) })
    }

    /// Replace the app list (a new snapshot, swapped in atomically).
    pub fn set_apps(&self, apps: Vec<String>) {
        let mut guard = self.state.write().unwrap_or_else(|e| e.into_inner());
        let generation = guard.generation + 1;
        *guard = Arc::new(Snapshot { apps, generation });
    }

    pub fn resolve(&self, request: CommandRequest) -> Result<JarvisAction, CoreError> {
        Self::resolve_in(&self.snapshot(), &request.transcript)
    }

    /// Like `resolve`, but also reports which snapshot was used, so a test can
    /// prove the answer came from one consistent state.
    pub fn resolve_traced(&self, request: CommandRequest) -> Result<Resolution, CoreError> {
        let snapshot = self.snapshot();
        Ok(Resolution {
            action: Self::resolve_in(&snapshot, &request.transcript)?,
            generation: snapshot.generation,
            app_count: snapshot.apps.len() as u32,
        })
    }

    /// The whole current app list, read from one snapshot.
    pub fn apps(&self) -> Vec<String> {
        self.snapshot().apps.clone()
    }
}

// ---------------------------------------------------------------- Rust-side tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn req(t: &str) -> CommandRequest {
        CommandRequest { transcript: t.into(), source: CommandSource::Hotkey, voice_verified: false }
    }

    fn list_a() -> Vec<String> {
        vec!["Chrome".into(), "Spotify".into(), "Notion".into()]
    }

    fn list_b() -> Vec<String> {
        vec!["Safari".into(), "Slack".into(), "Zoom".into(), "Terminal".into()]
    }

    #[test]
    fn shapes() {
        assert_eq!(parse_volume(50), Ok(50));
        assert_eq!(parse_volume(500), Err(CoreError::VolumeOutOfRange { level: 500 }));
        assert_eq!(split_words("open  VS Code".into()), vec!["open", "VS", "Code"]);
        assert_eq!(trailing_number("volume 30".into()), Some(30));
        assert_eq!(trailing_number("volume up".into()), None);
    }

    /// One shared Router: 8 readers + 1 writer alternating list A (even
    /// generations) and list B (odd). Every answer must come from one whole
    /// snapshot: never a mix of the two lists.
    #[test]
    fn shared_router_readers_and_writer() {
        let router = Router::new(list_a());
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let writer = {
            let (router, stop) = (Arc::clone(&router), Arc::clone(&stop));
            thread::spawn(move || {
                let mut use_b = true;
                while !stop.load(Ordering::Relaxed) {
                    router.set_apps(if use_b { list_b() } else { list_a() });
                    use_b = !use_b;
                }
            })
        };

        let readers: Vec<_> = (0..8)
            .map(|i| {
                let router = Arc::clone(&router);
                thread::spawn(move || {
                    let names = ["Chrome", "Safari", "Spotify", "Slack", "Zoom", "Notion", "Terminal"];
                    for n in 0..10_000 {
                        let name = names[(i + n) % names.len()];
                        let r = router.resolve_traced(req(&format!("open {name}"))).unwrap();
                        let (expected_len, list) = if r.generation % 2 == 0 { (3, list_a()) } else { (4, list_b()) };
                        assert_eq!(r.app_count, expected_len, "torn state");
                        let expected = if list.iter().any(|a| a == name) {
                            JarvisAction::OpenApp { name: name.to_string() }
                        } else {
                            JarvisAction::Unknown
                        };
                        assert_eq!(r.action, expected, "answer not from one snapshot");
                        let apps = router.apps();
                        assert!(apps == list_a() || apps == list_b(), "mixed list: {apps:?}");
                    }
                })
            })
            .collect();

        for r in readers {
            r.join().unwrap();
        }
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        drop(router);
        assert_eq!(live_router_count(), 0);
    }
}
