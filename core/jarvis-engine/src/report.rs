//! `jarvis-transcribe --report`: the Round 1 check for a real Windows laptop.
//!
//! The parent process runs one child per (engine, thread count) so each configuration gets its
//! own honest peak-memory figure (a process's peak never goes down). A child that fails (for
//! example out of memory with Moonshine) is recorded and the report still gets written.

use crate::engine::Engine;
use crate::error::{Error, Result};
use crate::offline::{OfflineConfig, OfflineRecognizer};
use crate::paths::ModelFiles;
use crate::pipeline::transcribe;
use crate::vad::{Vad, VadConfig};
use crate::wav::read_wav_16k_mono;
use crate::{mem, system, SAMPLE_RATE};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Segment lengths (seconds) whose decode time is measured for the live-preview decision.
pub const PREVIEW_SECONDS: [f64; 4] = [2.0, 5.0, 10.0, 20.0];
/// How often live preview would re-decode the growing segment.
pub const PREVIEW_TICK_MS: u64 = 600;

pub struct ReportOptions {
    pub clips_dir: PathBuf,
    pub lib_dir: PathBuf,
    pub models_dir: PathBuf,
    pub runs: usize,
    pub engines: Vec<String>,
    pub thread_counts: Vec<i32>,
    /// Wall-clock length of the simulated live-preview run, per configuration.
    pub sim_seconds: f64,
}

/// The `*.wav` files in a folder, sorted by name.
pub fn collect_clips(dir: &Path) -> Result<Vec<PathBuf>> {
    let rd = std::fs::read_dir(dir)
        .map_err(|e| Error::Audio(format!("cannot read clips folder {}: {e}", dir.display())))?;
    let mut clips: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")))
        .collect();
    clips.sort();
    if clips.is_empty() {
        return Err(Error::Audio(format!("no .wav clips in {}", dir.display())));
    }
    Ok(clips)
}

pub fn median(v: &[f64]) -> f64 {
    percentile(v, 50.0)
}

/// Nearest-rank percentile; 0.0 for an empty slice.
pub fn percentile(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let rank = ((p / 100.0) * s.len() as f64).ceil().max(1.0) as usize;
    s[rank.min(s.len()) - 1]
}

fn model_for(which: &str, models: &Path) -> Result<crate::Model> {
    match which {
        "parakeet" => Ok(ModelFiles::parakeet(models)),
        "moonshine" => Ok(ModelFiles::moonshine(models)),
        other => Err(Error::Model(format!("unknown engine '{other}'"))),
    }
}

/// Benchmarks one configuration in this process. Returns the figures as JSON.
pub fn bench_worker(
    lib_dir: &Path,
    models: &Path,
    which: &str,
    threads: i32,
    runs: usize,
    sim_seconds: f64,
    clips: &[PathBuf],
) -> Result<Value> {
    let engine = Engine::load(lib_dir)?;
    let audio: Vec<(String, Vec<f32>)> = clips
        .iter()
        .map(|p| {
            Ok((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                read_wav_16k_mono(&engine, p)?,
            ))
        })
        .collect::<Result<_>>()?;

    let t0 = Instant::now();
    let rec = OfflineRecognizer::new(
        &engine,
        &OfflineConfig {
            model: model_for(which, models)?,
            num_threads: threads,
        },
    )?;
    let mut vad = Vad::new(
        &engine,
        &ModelFiles::vad(models),
        &VadConfig {
            num_threads: threads,
            ..VadConfig::default()
        },
    )?;
    let load_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let peak_after_load = mem::peak_working_set_bytes();

    // Every clip, `runs` times. Run 0 is the cold run; its texts go in the report.
    let mut seg_ms = Vec::new();
    let mut run_rows = Vec::new();
    let mut first_run: Vec<(f64, usize, String)> = Vec::new(); // seconds, segments, text
    let mut clip_ms: Vec<Vec<f64>> = vec![Vec::new(); audio.len()];
    for run in 0..runs.max(1) {
        let (mut decode_total, mut audio_total) = (0.0, 0.0);
        for (i, (_, samples)) in audio.iter().enumerate() {
            let t = transcribe(&mut vad, &rec, samples)?;
            let secs = samples.len() as f64 / f64::from(SAMPLE_RATE);
            let ms: f64 = t.segments.iter().map(|s| s.decode_ms).sum();
            decode_total += ms;
            audio_total += secs;
            seg_ms.extend(t.segments.iter().map(|s| s.decode_ms));
            clip_ms[i].push(ms);
            if run == 0 {
                first_run.push((secs, t.segments.len(), t.text));
            }
        }
        run_rows.push(json!({
            "run": run + 1, "decode_ms": decode_total, "audio_seconds": audio_total,
            "real_time_factor": decode_total / 1000.0 / audio_total.max(f64::EPSILON),
        }));
        println!("  {which} x{threads}: run {} done ({decode_total:.0} ms to decode {audio_total:.1} s of audio)", run + 1);
    }

    let clip_rows: Vec<Value> = audio
        .iter()
        .zip(first_run)
        .zip(&clip_ms)
        .map(|(((name, _), (secs, segs, text)), ms)| json!({ "clip": name, "seconds": secs, "segments": segs, "text": text, "decode_ms_per_run": ms }))
        .collect();

    // Live preview: how long does decoding a segment of N seconds take?
    let speech = speech_stream(&audio, *PREVIEW_SECONDS.last().unwrap());
    let mut lengths = Vec::new();
    for secs in PREVIEW_SECONDS {
        let n = ((secs * f64::from(SAMPLE_RATE)) as usize).min(speech.len());
        let times: Vec<f64> = (0..runs.max(1).max(3))
            .map(|_| {
                let t = Instant::now();
                let _ = rec.decode(&speech[..n]);
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        lengths.push(json!({ "segment_seconds": secs, "decode_ms_median": median(&times), "decode_ms_max": percentile(&times, 100.0) }));
    }

    // ...and what would re-decoding the growing segment every 600 ms cost in CPU?
    let sim = simulate_preview(&rec, &speech, sim_seconds);
    println!("  {which} x{threads}: live-preview simulation done");

    Ok(json!({
        "engine": which, "threads": threads,
        "model_load_ms": load_ms,
        "peak_working_set_after_load_bytes": peak_after_load,
        "peak_working_set_bytes": mem::peak_working_set_bytes(),
        "segment_decode_ms": {
            "count": seg_ms.len(), "median": median(&seg_ms), "p95": percentile(&seg_ms, 95.0), "max": percentile(&seg_ms, 100.0),
        },
        "runs": run_rows,
        "clips": clip_rows,
        "live_preview": { "lengths": lengths, "simulation": sim },
    }))
}

/// At least `seconds` of speech: the clips back to back, repeated if they are too short.
fn speech_stream(audio: &[(String, Vec<f32>)], seconds: f64) -> Vec<f32> {
    let want = (seconds * f64::from(SAMPLE_RATE)) as usize;
    let mut out = Vec::with_capacity(want);
    while out.len() < want && audio.iter().any(|(_, s)| !s.is_empty()) {
        for (_, s) in audio {
            out.extend_from_slice(s);
            if out.len() >= want {
                break;
            }
        }
    }
    out
}

/// Speak for `sim_seconds` of wall time; every 600 ms re-decode everything said so far in
/// the current segment (capped at 20 s). Reports CPU use as a share of one core.
fn simulate_preview(rec: &OfflineRecognizer, speech: &[f32], sim_seconds: f64) -> Value {
    let tick = Duration::from_millis(PREVIEW_TICK_MS);
    let ticks = ((sim_seconds * 1000.0) / PREVIEW_TICK_MS as f64).floor() as u64;
    let (cpu0, start) = (mem::process_cpu_seconds(), Instant::now());
    let (mut late, mut worst) = (0u64, 0.0f64);
    for k in 1..=ticks {
        let due = tick * k as u32;
        if let Some(wait) = due.checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
        let said = ((tick.as_secs_f64() * k as f64).min(20.0) * f64::from(SAMPLE_RATE)) as usize;
        let t = Instant::now();
        let _ = rec.decode(&speech[..said.min(speech.len())]);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        worst = worst.max(ms);
        if ms > PREVIEW_TICK_MS as f64 {
            late += 1;
        }
    }
    let wall = start.elapsed().as_secs_f64();
    let cpu = match (cpu0, mem::process_cpu_seconds()) {
        (Some(a), Some(b)) => Some((b - a) / wall * 100.0),
        _ => None,
    };
    json!({
        "tick_ms": PREVIEW_TICK_MS, "wall_seconds": wall, "ticks": ticks,
        "ticks_slower_than_tick": late, "slowest_decode_ms": worst,
        "cpu_percent_of_one_core": cpu,
    })
}

/// Runs every configuration in a child process and returns the finished report text.
pub fn run_report(opts: &ReportOptions, exe: &Path) -> Result<String> {
    let clips = collect_clips(&opts.clips_dir)?;
    println!("Found {} clips. Starting.", clips.len());
    let mut configs = Vec::new();
    for engine in &opts.engines {
        for &threads in &opts.thread_counts {
            println!("Testing {engine} with {threads} thread(s)...");
            let out = Command::new(exe)
                .arg("--bench-worker")
                .args([
                    engine.as_str(),
                    &threads.to_string(),
                    &opts.runs.to_string(),
                    &opts.sim_seconds.to_string(),
                ])
                .arg(&opts.clips_dir)
                .arg("--lib-dir")
                .arg(&opts.lib_dir)
                .arg("--models-dir")
                .arg(&opts.models_dir)
                .output()
                .map_err(|e| Error::Model(format!("cannot start the test process: {e}")))?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            print!(
                "{}",
                stdout
                    .lines()
                    .filter(|l| l.starts_with("  "))
                    .map(|l| format!("{l}\n"))
                    .collect::<String>()
            );
            let parsed = stdout
                .lines()
                .rev()
                .find(|l| l.starts_with('{'))
                .and_then(|l| serde_json::from_str::<Value>(l).ok());
            match (out.status.success(), parsed) {
                (true, Some(v)) => configs.push(v),
                _ => {
                    let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    let why = if why.is_empty() {
                        format!("exited with {}", out.status)
                    } else {
                        why
                    };
                    println!("  {engine} x{threads}: FAILED: {why}");
                    configs.push(json!({ "engine": engine, "threads": threads, "error": why }));
                }
            }
        }
    }
    let names: Vec<String> = clips
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let report = json!({
        "report_version": 1,
        "generated_unix": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        "sherpa_onnx_version": crate::SHERPA_VERSION,
        "runs_per_config": opts.runs,
        "clips": names,
        "system": system::system_info(),
        "configs": configs,
    });
    Ok(render(&report))
}

fn mb(bytes: &Value) -> String {
    bytes
        .as_u64()
        .map_or("n/a".into(), |b| format!("{:.0} MB", b as f64 / 1e6))
}

fn f0(v: &Value) -> String {
    v.as_f64().map_or("n/a".into(), |x| format!("{x:.0}"))
}

/// Human-readable report with the full JSON at the bottom.
pub fn render(report: &Value) -> String {
    use std::fmt::Write;
    let sys = &report["system"];
    let mut t = String::new();
    let _ = writeln!(
        t,
        "JARVIS SPEECH CHECK (Round 1)\n=============================\n"
    );
    let _ = writeln!(t, "Windows / OS : {}", sys["os"].as_str().unwrap_or("?"));
    let _ = writeln!(
        t,
        "CPU          : {}",
        sys["cpu_model"].as_str().unwrap_or("?")
    );
    let _ = writeln!(t, "Cores        : {} logical", sys["logical_cores"]);
    let _ = writeln!(t, "RAM          : {}", mb(&sys["ram_bytes"]));
    let flags = |v: &Value| match v.as_object() {
        Some(o) => o
            .iter()
            .map(|(k, v)| {
                format!(
                    "{k}={}",
                    if v.as_bool() == Some(true) {
                        "yes"
                    } else {
                        "NO"
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("  "),
        None => "n/a".into(),
    };
    let _ = writeln!(t, "CPU features : {}", flags(&sys["cpu_features"]));
    if !sys["windows_api_features"].is_null() {
        let _ = writeln!(t, "Windows says : {}", flags(&sys["windows_api_features"]));
    }
    let _ = writeln!(
        t,
        "Engine       : sherpa-onnx {}, {} clips, {} run(s) each\n",
        report["sherpa_onnx_version"].as_str().unwrap_or("?"),
        report["clips"].as_array().map_or(0, Vec::len),
        report["runs_per_config"]
    );

    let _ = writeln!(
        t,
        "SPEED AND MEMORY (one process per row; times in milliseconds)"
    );
    let _ = writeln!(
        t,
        "{:<10} {:>3}  {:>8} {:>8} {:>8}  {:>7}  {:>9} {:>9}  real-time factor per run (lower is faster)",
        "engine",
        "thr",
        "seg med",
        "seg p95",
        "seg max",
        "load",
        "RAM load",
        "RAM peak"
    );
    for c in report["configs"].as_array().into_iter().flatten() {
        if let Some(err) = c["error"].as_str() {
            let _ = writeln!(
                t,
                "{:<10} {:>3}  FAILED: {}",
                c["engine"].as_str().unwrap_or("?"),
                c["threads"],
                err.lines().next().unwrap_or("")
            );
            continue;
        }
        let s = &c["segment_decode_ms"];
        let rtf: Vec<String> = c["runs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| format!("{:.3}", r["real_time_factor"].as_f64().unwrap_or(0.0)))
            .collect();
        let _ = writeln!(
            t,
            "{:<10} {:>3}  {:>8} {:>8} {:>8}  {:>7}  {:>9} {:>9}  {}",
            c["engine"].as_str().unwrap_or("?"),
            c["threads"],
            f0(&s["median"]),
            f0(&s["p95"]),
            f0(&s["max"]),
            f0(&c["model_load_ms"]),
            mb(&c["peak_working_set_after_load_bytes"]),
            mb(&c["peak_working_set_bytes"]),
            rtf.join(" / ")
        );
    }

    let _ = writeln!(t, "\nLIVE PREVIEW COST (decode time for a segment of N seconds, median ms; then re-decoding every {PREVIEW_TICK_MS} ms)");
    let _ = writeln!(
        t,
        "{:<10} {:>3}  {:>7} {:>7} {:>7} {:>7}  {:>12} {:>12} {:>10}",
        "engine", "thr", "2 s", "5 s", "10 s", "20 s", "CPU % (1 core)", "late ticks", "slowest"
    );
    for c in report["configs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["error"].is_null())
    {
        let l: Vec<String> = c["live_preview"]["lengths"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| f0(&x["decode_ms_median"]))
            .collect();
        let sim = &c["live_preview"]["simulation"];
        let cpu = sim["cpu_percent_of_one_core"]
            .as_f64()
            .map_or("n/a".into(), |x| format!("{x:.0}%"));
        let _ = writeln!(
            t,
            "{:<10} {:>3}  {:>7} {:>7} {:>7} {:>7}  {:>14} {:>12} {:>10}",
            c["engine"].as_str().unwrap_or("?"),
            c["threads"],
            l.first().map_or("", |s| s.as_str()),
            l.get(1).map_or("", |s| s.as_str()),
            l.get(2).map_or("", |s| s.as_str()),
            l.get(3).map_or("", |s| s.as_str()),
            cpu,
            format!("{}/{}", sim["ticks_slower_than_tick"], sim["ticks"]),
            format!("{} ms", f0(&sim["slowest_decode_ms"]))
        );
    }

    let _ = writeln!(
        t,
        "\nTRANSCRIPTS (first run, first thread count of each engine)"
    );
    let mut seen = Vec::new();
    for c in report["configs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["error"].is_null())
    {
        let e = c["engine"].as_str().unwrap_or("?").to_string();
        if seen.contains(&e) {
            continue;
        }
        seen.push(e.clone());
        let _ = writeln!(t, "\n[{e}]");
        for clip in c["clips"].as_array().into_iter().flatten() {
            let _ = writeln!(
                t,
                "{:<28} {}",
                clip["clip"].as_str().unwrap_or("?"),
                clip["text"].as_str().unwrap_or("")
            );
        }
    }

    let _ = writeln!(t, "\n--- JSON (everything above, in full) ---");
    let _ = writeln!(
        t,
        "{}",
        serde_json::to_string_pretty(report).unwrap_or_default()
    );
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_use_nearest_rank() {
        let v = [10.0, 20.0, 30.0, 40.0, 50.0];
        assert_eq!(median(&v), 30.0);
        assert_eq!(percentile(&v, 95.0), 50.0);
        assert_eq!(percentile(&v, 100.0), 50.0);
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[7.0, 1.0]), 1.0);
    }

    #[test]
    fn speech_stream_repeats_short_clips() {
        let audio = vec![("a".to_string(), vec![0.1f32; 16_000])];
        assert!(speech_stream(&audio, 20.0).len() >= 20 * 16_000);
        assert!(speech_stream(&[], 20.0).is_empty());
    }

    #[test]
    fn collects_only_wavs_sorted() {
        let dir = std::env::temp_dir().join(format!("jarvis-clips-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["b.wav", "a.WAV", "notes.txt"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let names: Vec<_> = collect_clips(&dir)
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(names, ["a.WAV", "b.wav"]);
        assert!(collect_clips(Path::new("/definitely/not/here")).is_err());
    }

    #[test]
    fn render_handles_a_failed_config() {
        let r = json!({
            "system": { "os": "Windows test", "cpu_model": "Test CPU", "logical_cores": 4, "ram_bytes": 8_000_000_000u64,
                        "cpu_features": { "avx2": true, "avx512f": false }, "windows_api_features": null },
            "sherpa_onnx_version": "2.0.3", "runs_per_config": 3, "clips": ["a.wav"],
            "configs": [ { "engine": "moonshine", "threads": 1, "error": "out of memory\nmore" } ],
        });
        let text = render(&r);
        assert!(
            text.contains("Windows test")
                && text.contains("avx512f=NO")
                && text.contains("FAILED: out of memory")
        );
        assert!(text.contains("--- JSON"));
    }
}
