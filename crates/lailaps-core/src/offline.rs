use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

pub const REQUIRED_OFFLINE_ENV_VARS: &[(&str, &str)] = &[
    ("HF_HUB_OFFLINE", "1"),
    ("TRANSFORMERS_OFFLINE", "1"),
    ("HF_DATASETS_OFFLINE", "1"),
    ("ORT_DISABLE_TELEMETRY", "1"),
    ("DO_NOT_TRACK", "1"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfflineRuntimeReport {
    pub hf_hub_offline: bool,
    pub ort_telemetry_disabled: bool,
    pub enforced_vars: Vec<(String, String)>,
}

/// Must be called on the main thread at process startup (before worker threads spawn) for all
/// runtime commands (`daemon`, `status`, `search`, `index`, `verify`, `sandbox-selftest`).
/// Never called during `setup` download, though even `setup` only hits pinned HTTPS artifact URLs.
pub fn enforce_offline_runtime() -> OfflineRuntimeReport {
    let mut enforced = Vec::with_capacity(REQUIRED_OFFLINE_ENV_VARS.len());
    for &(key, val) in REQUIRED_OFFLINE_ENV_VARS {
        std::env::set_var(key, val);
        enforced.push((key.to_string(), val.to_string()));
    }
    OfflineRuntimeReport {
        hf_hub_offline: std::env::var("HF_HUB_OFFLINE").as_deref() == Ok("1"),
        ort_telemetry_disabled: std::env::var("ORT_DISABLE_TELEMETRY").as_deref() == Ok("1"),
        enforced_vars: enforced,
    }
}

/// Asserts that offline runtime environment guards are active.
pub fn verify_offline_env() -> Result<()> {
    for &(key, expected) in REQUIRED_OFFLINE_ENV_VARS {
        let actual = std::env::var(key).unwrap_or_default();
        if actual != expected {
            bail!(
                "Offline runtime invariant violated: expected {key}={expected}, found {actual:?}"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_and_verifies_offline_env() {
        let report = enforce_offline_runtime();
        assert!(report.hf_hub_offline);
        assert!(report.ort_telemetry_disabled);
        verify_offline_env().unwrap();
    }
}
