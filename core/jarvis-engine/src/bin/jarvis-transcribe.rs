//! `jarvis-transcribe <clip.wav>`: Silero VAD → offline ASR on a 16 kHz mono WAV, printing
//! one JSON object: segments with timing and text, decode time per segment, peak memory,
//! thread count and the engine version.
//!
//! `jarvis-transcribe --report <clips-folder> [--out report.txt]` runs the Round 1 speech
//! check: every clip, both engines, 1 and 2 threads, 3 runs each, plus the live-preview cost,
//! and writes a human-readable report with the JSON at the bottom.
//!
//! Options: `--engine parakeet|moonshine` (default parakeet), `--threads N` (default 1),
//! `--lib-dir DIR`, `--models-dir DIR`; report mode also takes `--runs N`,
//! `--engines a,b`, `--thread-counts 1,2`, `--sim-seconds S`. Defaults follow
//! `JARVIS_VENDOR_DIR`, `JARVIS_SHERPA_LIB_DIR` and `JARVIS_MODELS_DIR`, and a kit folder
//! (libraries next to the program, `models/` beside it) works with no options at all.

use jarvis_engine::report::{bench_worker, collect_clips, run_report, ReportOptions};
use jarvis_engine::{
    default_lib_dir, default_models_dir, peak_working_set_bytes, read_wav_16k_mono, transcribe,
    Engine, ModelFiles, OfflineConfig, OfflineRecognizer, Vad, VadConfig,
};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

enum Mode {
    Transcribe,
    Report,
    /// Internal: `--bench-worker <engine> <threads> <runs> <sim-seconds> <clips-dir>`.
    Worker {
        engine: String,
        threads: i32,
        runs: usize,
        sim_seconds: f64,
    },
}

struct Args {
    mode: Mode,
    path: PathBuf, // the clip, or the clips folder
    engine: String,
    threads: i32,
    lib_dir: PathBuf,
    models_dir: PathBuf,
    out: PathBuf,
    runs: usize,
    engines: Vec<String>,
    thread_counts: Vec<i32>,
    sim_seconds: f64,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        mode: Mode::Transcribe,
        path: PathBuf::new(),
        engine: "parakeet".into(),
        threads: 1,
        lib_dir: default_lib_dir(),
        models_dir: default_models_dir(),
        out: "report.txt".into(),
        runs: 3,
        engines: vec!["parakeet".into(), "moonshine".into()],
        thread_counts: vec![1, 2],
        sim_seconds: 10.0,
    };
    let mut have_path = false;
    let mut it = std::env::args().skip(1);
    let num = |s: String, what: &str| {
        s.parse::<i64>()
            .ok()
            .filter(|n| *n >= 1)
            .ok_or(format!("{what} needs a positive integer"))
    };
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--report" => a.mode = Mode::Report,
            "--bench-worker" => {
                let (engine, threads, runs, sim) =
                    (value(&arg)?, value(&arg)?, value(&arg)?, value(&arg)?);
                a.mode = Mode::Worker {
                    engine,
                    threads: num(threads, "threads")? as i32,
                    runs: num(runs, "runs")? as usize,
                    sim_seconds: sim.parse().map_err(|_| "bad sim seconds".to_string())?,
                };
            }
            "--engine" => a.engine = value("--engine")?,
            "--threads" => a.threads = num(value("--threads")?, "--threads")? as i32,
            "--lib-dir" => a.lib_dir = value("--lib-dir")?.into(),
            "--models-dir" => a.models_dir = value("--models-dir")?.into(),
            "--out" => a.out = value("--out")?.into(),
            "--runs" => a.runs = num(value("--runs")?, "--runs")? as usize,
            "--engines" => a.engines = value("--engines")?.split(',').map(str::to_string).collect(),
            "--thread-counts" => {
                a.thread_counts = value("--thread-counts")?
                    .split(',')
                    .map(|s| num(s.to_string(), "--thread-counts").map(|n| n as i32))
                    .collect::<Result<_, _>>()?
            }
            "--sim-seconds" => {
                a.sim_seconds = value("--sim-seconds")?
                    .parse()
                    .map_err(|_| "--sim-seconds needs a number".to_string())?
            }
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            s if !have_path => {
                a.path = PathBuf::from(s);
                have_path = true;
            }
            s => return Err(format!("unexpected argument {s}")),
        }
    }
    for e in a.engines.iter().chain(std::iter::once(&a.engine)) {
        if e != "parakeet" && e != "moonshine" {
            return Err(format!("unknown engine '{e}' (parakeet or moonshine)"));
        }
    }
    if !have_path {
        return Err("missing <clip.wav> (or <clips-folder> with --report)".into());
    }
    Ok(a)
}

fn transcribe_one(a: &Args) -> Result<serde_json::Value, jarvis_engine::Error> {
    let wall = Instant::now();
    let engine = Engine::load(&a.lib_dir)?;
    let samples = read_wav_16k_mono(&engine, &a.path)?;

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
        "audio": { "path": a.path.display().to_string(), "sample_rate": 16000, "seconds": samples.len() as f64 / 16000.0 },
        "segments": t.segments.iter().map(|s| json!({
            "start": s.start_seconds, "end": s.end_seconds, "text": s.text, "decode_ms": s.decode_ms,
        })).collect::<Vec<_>>(),
        "text": t.text,
        "timing_ms": { "model_load": load_ms, "vad_and_decode": run_ms, "decode_total": decode_ms, "wall": wall.elapsed().as_secs_f64() * 1000.0 },
        "peak_working_set_bytes": peak_working_set_bytes(),
    }))
}

fn report(a: &Args) -> Result<(), jarvis_engine::Error> {
    println!("Jarvis speech check. This takes a few minutes and does not use the microphone.");
    let opts = ReportOptions {
        clips_dir: a.path.clone(),
        lib_dir: a.lib_dir.clone(),
        models_dir: a.models_dir.clone(),
        runs: a.runs,
        engines: a.engines.clone(),
        thread_counts: a.thread_counts.clone(),
        sim_seconds: a.sim_seconds,
    };
    let exe = std::env::current_exe()
        .map_err(|e| jarvis_engine::Error::Load(format!("cannot find myself: {e}")))?;
    let text = run_report(&opts, &exe)?;
    std::fs::write(&a.out, &text).map_err(|e| {
        jarvis_engine::Error::Audio(format!("cannot write {}: {e}", a.out.display()))
    })?;
    println!("Wrote {}", a.out.display());
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(m) => {
            if !m.is_empty() {
                eprintln!("error: {m}");
            }
            eprintln!("usage: jarvis-transcribe <clip.wav> [--engine parakeet|moonshine] [--threads N] [--lib-dir DIR] [--models-dir DIR]");
            eprintln!("       jarvis-transcribe --report <clips-folder> [--out report.txt] [--runs N] [--engines a,b] [--thread-counts 1,2]");
            return ExitCode::from(2);
        }
    };
    let result = match &args.mode {
        Mode::Transcribe => transcribe_one(&args).map(|v| println!("{v}")),
        Mode::Report => report(&args),
        Mode::Worker {
            engine,
            threads,
            runs,
            sim_seconds,
        } => collect_clips(&args.path)
            .and_then(|clips| {
                bench_worker(
                    &args.lib_dir,
                    &args.models_dir,
                    engine,
                    *threads,
                    *runs,
                    *sim_seconds,
                    &clips,
                )
            })
            .map(|v| println!("{v}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
