//! Copy diagnostics (tray menu): what a tester pastes into a message. App version, settings,
//! OS, CPU, microphone names and privacy switches, and the last 200 log lines. **No audio and
//! no transcripts**: the log never contains either (see `logs`).

use serde_json::Value;

pub struct Diagnostics {
    pub version: String,
    pub settings_json: String,
    pub launch_at_login: Option<bool>,
    /// `jarvis_engine::system_info()`: OS, CPU model, cores, RAM, instruction sets.
    pub system: Value,
    pub engine: String,
    pub microphones: Vec<String>,
    pub default_microphone: Option<String>,
    pub mic_access: String,
    pub log_lines: Vec<String>,
}

pub const LOG_LINES: usize = 200;

impl Diagnostics {
    pub fn render(&self) -> String {
        let s = &self.system;
        let field = |k: &str| match s.get(k) {
            Some(Value::String(v)) => v.clone(),
            Some(v) if !v.is_null() => v.to_string(),
            _ => "?".into(),
        };
        let ram_gb = s
            .get("ram_bytes")
            .and_then(Value::as_u64)
            .map(|b| format!("{:.1} GB", b as f64 / 1e9))
            .unwrap_or_else(|| "?".into());
        let features = s
            .get("cpu_features")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter(|(_, v)| v.as_bool() == Some(true))
                    .map(|(k, _)| k.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let mics = if self.microphones.is_empty() {
            "none found".to_string()
        } else {
            self.microphones.join("; ")
        };
        let mut out = String::new();
        out.push_str("JARVIS DICTATE DIAGNOSTICS (no audio, no transcripts)\n");
        out.push_str(&format!(
            "App        : Jarvis Dictate for Windows {}\n",
            self.version
        ));
        out.push_str(&format!("OS         : {}\n", field("os")));
        out.push_str(&format!(
            "CPU        : {} ({} logical cores)\n",
            field("cpu_model"),
            field("logical_cores")
        ));
        out.push_str(&format!("CPU flags  : {features}\n"));
        out.push_str(&format!("RAM        : {ram_gb}\n"));
        out.push_str(&format!("Engine     : {}\n", self.engine));
        out.push_str(&format!(
            "Microphone : {} (all: {mics})\n",
            self.default_microphone.as_deref().unwrap_or("none")
        ));
        out.push_str(&format!("Mic access : {}\n", self.mic_access));
        out.push_str(&format!(
            "At login   : {}\n",
            match self.launch_at_login {
                Some(true) => "on",
                Some(false) => "off",
                None => "unknown",
            }
        ));
        out.push_str("\nSettings:\n");
        out.push_str(self.settings_json.trim_end());
        out.push_str(&format!("\n\nLast {} log lines:\n", self.log_lines.len()));
        for l in &self.log_lines {
            out.push_str(l);
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_every_part() {
        let d = Diagnostics {
            version: "0.1.0".into(),
            settings_json: "{\n  \"hotkey\": \"right-ctrl\"\n}".into(),
            launch_at_login: Some(true),
            system: json!({"os": "Windows 11", "cpu_model": "Ryzen 5 5500U", "logical_cores": 12,
                           "ram_bytes": 7_866_093_568u64, "cpu_features": {"avx2": true, "avx512f": false}}),
            engine: "parakeet, 2 threads, ready".into(),
            microphones: vec!["Microphone Array (Realtek)".into(), "Headset".into()],
            default_microphone: Some("Microphone Array (Realtek)".into()),
            mic_access: "Allowed".into(),
            log_lines: vec!["2026-12-05 14:00:00Z started".into()],
        };
        let r = d.render();
        for want in [
            "0.1.0",
            "Windows 11",
            "Ryzen 5 5500U (12 logical cores)",
            "avx2",
            "7.9 GB",
            "Headset",
            "At login   : on",
            "\"hotkey\": \"right-ctrl\"",
            "Last 1 log lines",
            "started",
        ] {
            assert!(r.contains(want), "missing {want}:\n{r}");
        }
        assert!(!r.contains("avx512f"), "only the flags that are present");
    }

    #[test]
    fn copes_with_missing_system_fields() {
        let d = Diagnostics {
            version: "0.1.0".into(),
            settings_json: "{}".into(),
            launch_at_login: None,
            system: json!({}),
            engine: "not loaded".into(),
            microphones: vec![],
            default_microphone: None,
            mic_access: "Allowed".into(),
            log_lines: vec![],
        };
        let r = d.render();
        assert!(r.contains("OS         : ?") && r.contains("none found") && r.contains("unknown"));
    }
}
