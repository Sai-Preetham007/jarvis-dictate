use std::fmt;

/// Everything that can go wrong in the engine, with a message fit to show a person.
#[derive(Debug)]
pub enum Error {
    /// A native library could not be found or loaded.
    Load(String),
    /// The loaded library is not sherpa-onnx 2.0.3.
    Version {
        expected: &'static str,
        found: String,
    },
    /// A model or config problem (missing file, native create call returned null).
    Model(String),
    /// Unusable input audio.
    Audio(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Load(m) | Error::Model(m) | Error::Audio(m) => f.write_str(m),
            Error::Version { expected, found } => {
                write!(f, "expected sherpa-onnx {expected}, loaded {found}")
            }
        }
    }
}

impl std::error::Error for Error {}
