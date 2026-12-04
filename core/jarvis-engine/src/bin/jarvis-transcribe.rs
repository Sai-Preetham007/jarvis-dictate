//! `jarvis-transcribe <clip.wav>`: Silero VAD → offline ASR on a 16 kHz mono WAV, printing
//! one JSON object: segments with timing and text, decode time per segment, peak memory,
//! thread count and the engine version.
//!
//! Options: `--engine parakeet|moonshine` (default parakeet), `--threads N` (default 1),
//! `--lib-dir DIR`, `--models-dir DIR`. Defaults follow `JARVIS_VENDOR_DIR`,
//! `JARVIS_SHERPA_LIB_DIR` and `JARVIS_MODELS_DIR`.

use jarvis_engine::{
    default_lib_dir, default_models_dir, peak_working_set_bytes, read_wav_16k_mono, transcribe,
    Engine, ModelFiles, OfflineConfig, OfflineRecognizer, Vad, VadConfig,
};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

struct Args {
    wav: PathBuf,
    engine: String,
    threads: i32,
    lib_dir: PathBuf,
    models_dir: PathBuf,
}

fn parse_args() -> Result<Args, String> {
    let mut wav = None;
    let (mut engine, mut threads) = ("parakeet".to_string(), 1);
    let (mut lib_dir, mut models_dir) = (default_lib_dir(), default_models_dir());
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "--engine" => engine = value("--engine")?,
            "--threads" => {
                threads = value("--threads")?
                    .parse()
                    .map_err(|_| "--threads needs a positive integer".to_string())?;
                if threads < 1 {
                    return Err("--threads needs a positive integer".into());
                }
            }
            "--lib-dir" => lib_dir = value("--lib-dir")?.into(),
            "--models-dir" => models_dir = value("--models-dir")?.into(),
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            s if wav.is_none() => wav = Some(PathBuf::from(s)),
            s => return Err(format!("unexpected argument {s}")),
        }
    }
    if engine != "parakeet" && engine != "moonshine" {
        return Err(format!("unknown engine '{engine}' (parakeet or moonshine)"));
    }
    Ok(Args {
        wav: wav.ok_or("missing <clip.wav>")?,
        engine,
        threads,
        lib_dir,
        models_dir,
    })
}

fn run(a: &Args) -> Result<serde_json::Value, jarvis_engine::Error> {
    let wall = Instant::now();
    let engine = Engine::load(&a.lib_dir)?;
    let samples = read_wav_16k_mono(&engine, &a.wav)?;

    let load = Instant::now();
    let model = if a.engine == "moonshine" {
        ModelFiles::moonshine(&a.models_dir)
    } else {
        ModelFiles::parakeet(&a.models_dir)
    };
    let recognizer = OfflineRecognizer::new(
        &engine,
        &OfflineConfig {
            model,
            num_threads: a.threads,
        },
    )?;
    let mut vad = Vad::new(
        &engine,
        &ModelFiles::vad(&a.models_dir),
        &VadConfig {
            num_threads: a.threads,
            ..VadConfig::default()
        },
    )?;
    let load_ms = load.elapsed().as_secs_f64() * 1000.0;

    let run = Instant::now();
    let t = transcribe(&mut vad, &recognizer, &samples)?;
    let run_ms = run.elapsed().as_secs_f64() * 1000.0;
    let decode_ms: f64 = t.segments.iter().map(|s| s.decode_ms).sum();

    Ok(json!({
        "engine": {
            "sherpa_onnx_version": engine.version(),
            "git_sha1": engine.git_sha1(),
            "model": if a.engine == "moonshine" { "moonshine-v2-base-en-quantized" } else { "parakeet-tdt-ctc-110m-int8" },
            "provider": "cpu",
            "threads": a.threads,
        },
        "audio": { "path": a.wav.display().to_string(), "sample_rate": 16000, "seconds": samples.len() as f64 / 16000.0 },
        "segments": t.segments.iter().map(|s| json!({
            "start": s.start_seconds, "end": s.end_seconds, "text": s.text, "decode_ms": s.decode_ms,
        })).collect::<Vec<_>>(),
        "text": t.text,
        "timing_ms": { "model_load": load_ms, "vad_and_decode": run_ms, "decode_total": decode_ms, "wall": wall.elapsed().as_secs_f64() * 1000.0 },
        "peak_working_set_bytes": peak_working_set_bytes(),
    }))
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(m) => {
            if !m.is_empty() {
                eprintln!("error: {m}");
            }
            eprintln!("usage: jarvis-transcribe <clip.wav> [--engine parakeet|moonshine] [--threads N] [--lib-dir DIR] [--models-dir DIR]");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
