//! Port of `VoiceMatch.swift`: math for "only my voice" (speaker embeddings).
//!
//! All arithmetic is `f32` in the same order as the Swift original, so results are
//! bit-identical (IEEE 754, no fused multiply-add on either side).

/// Swift default for `trimSilence(_:sampleRate:pad:)`, in seconds.
pub const DEFAULT_PAD: f64 = 0.08;

pub fn normalized(v: &[f32]) -> Vec<f32> {
    let n = v.iter().fold(0f32, |acc, x| acc + x * x).sqrt();
    if n > 0.0 {
        v.iter().map(|x| x / n).collect()
    } else {
        v.to_vec()
    }
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0f32, 0f32, 0f32);
    for i in 0..a.len() {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    let d = (na * nb).sqrt();
    if d > 0.0 {
        dot / d
    } else {
        0.0
    }
}

/// Average direction of several enrollment voiceprints.
pub fn centroid(vs: &[Vec<f32>]) -> Vec<f32> {
    let Some(dim) = vs.first().map(Vec::len) else {
        return Vec::new();
    };
    let mut sum = vec![0f32; dim];
    for v in vs.iter().map(|v| normalized(v)).filter(|v| v.len() == dim) {
        for i in 0..dim {
            sum[i] += v[i];
        }
    }
    normalized(&sum)
}

/// Cuts leading and trailing silence, so the voiceprint is made from speech only.
/// Returns an empty vector if there's no clear speech.
pub fn trim_silence(s: &[f32], sample_rate: f64, pad: f64) -> Vec<f32> {
    // Swift `Int(x)` truncates toward zero.
    let frame = ((sample_rate * 0.02) as i64).max(1) as usize;
    if s.len() < frame {
        return Vec::new();
    }
    let rms: Vec<f32> = (0..s.len() - frame + 1)
        .step_by(frame)
        .map(|start| {
            let mut sum = 0f32;
            for x in &s[start..start + frame] {
                sum += x * x;
            }
            (sum / frame as f32).sqrt()
        })
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).expect("finite samples"));
    let floor = sorted[sorted.len() / 10]; // quietest 10% ≈ background noise
    let peak = sorted[sorted.len() - 1];
    if !(peak > 0.005 && peak > floor * 4.0) {
        return Vec::new(); // nothing louder than the room
    }
    let threshold = (floor * 3.0).max(peak * 0.12);
    let (Some(first), Some(last)) = (
        rms.iter().position(|&r| r > threshold),
        rms.iter().rposition(|&r| r > threshold),
    ) else {
        return Vec::new();
    };
    let p = (pad * sample_rate) as i64;
    let a = ((first * frame) as i64 - p).max(0) as usize;
    let b = (((last + 1) * frame) as i64 + p).min(s.len() as i64) as usize;
    s[a..b].to_vec()
}
