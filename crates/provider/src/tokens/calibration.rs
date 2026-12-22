//! Heuristic calibration: measured provider input tokens divided by the heuristic estimate,
//! smoothed per model family and persisted under the data directory.
//!
//! This never turns an estimate into an exact count. It only corrects the character-class
//! heuristic for families that have no local tokenizer or reachable count endpoint.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model_table::ModelFamily;

const CALIBRATION_FILE: &str = "token_calibration.json";
/// Estimates smaller than this are too noisy to calibrate against.
const MIN_HEURISTIC_TOKENS: usize = 200;
/// Smoothing weight of one new observation.
const ALPHA: f64 = 0.25;
const MIN_FACTOR: f64 = 0.5;
const MAX_FACTOR: f64 = 2.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalibrationEntry {
    /// Multiplier applied to the heuristic overestimate/underestimate ratio.
    pub factor: f64,
    /// Number of measured observations folded into `factor`.
    pub observations: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TokenCalibration {
    #[serde(default)]
    entries: BTreeMap<String, CalibrationEntry>,
}

impl TokenCalibration {
    /// Path of the persisted calibration file under `data_dir`.
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(CALIBRATION_FILE)
    }

    /// Load calibration from `data_dir`; a missing or unreadable file yields the identity map.
    pub fn load(data_dir: &Path) -> Self {
        let Ok(text) = fs::read_to_string(Self::path(data_dir)) else {
            return Self::default();
        };
        let mut calibration: Self = serde_json::from_str(&text).unwrap_or_default();
        calibration.sanitize();
        calibration
    }

    /// Save the calibration file, creating the data directory when needed.
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(data_dir).map_err(|err| format!("could not create data dir: {err}"))?;
        let dest = Self::path(data_dir);
        let text = serde_json::to_string_pretty(self)
            .map_err(|err| format!("could not encode calibration: {err}"))?;
        let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
        super::write_synced(&tmp, text.as_bytes())
            .map_err(|err| format!("could not write calibration: {err}"))?;
        fs::rename(&tmp, &dest).map_err(|err| format!("could not install calibration: {err}"))
    }

    fn sanitize(&mut self) {
        for entry in self.entries.values_mut() {
            if !entry.factor.is_finite() {
                entry.factor = 1.0;
            }
            entry.factor = entry.factor.clamp(MIN_FACTOR, MAX_FACTOR);
        }
        self.entries
            .retain(|_, entry| entry.observations > 0 && (entry.factor - 1.0).abs() > f64::EPSILON);
    }

    /// Multiplier for `family`; `1.0` when no measurements exist.
    pub fn factor_for(&self, family: ModelFamily) -> f64 {
        self.entries
            .get(family.name())
            .map_or(1.0, |entry| entry.factor.clamp(MIN_FACTOR, MAX_FACTOR))
    }

    /// Apply the family factor to a heuristic count; non-zero estimates stay at least one.
    pub fn apply(&self, family: ModelFamily, estimate: usize) -> usize {
        if estimate == 0 {
            return 0;
        }
        let scaled = (estimate as f64 * self.factor_for(family)).round();
        if !scaled.is_finite() || scaled < 1.0 {
            1
        } else {
            scaled as usize
        }
    }

    /// Fold one measured input-token count into the family factor. Small estimates and
    /// zero measurements are ignored.
    pub fn record(&mut self, family: ModelFamily, heuristic: usize, measured: usize) {
        if heuristic < MIN_HEURISTIC_TOKENS || measured == 0 {
            return;
        }
        let observed = (measured as f64 / heuristic as f64).clamp(MIN_FACTOR, MAX_FACTOR);
        let key = family.name().to_string();
        match self.entries.get_mut(&key) {
            Some(entry) => {
                entry.factor =
                    (entry.factor * (1.0 - ALPHA) + observed * ALPHA).clamp(MIN_FACTOR, MAX_FACTOR);
                entry.observations = entry.observations.saturating_add(1);
            }
            None => {
                self.entries.insert(
                    key,
                    CalibrationEntry {
                        factor: observed,
                        observations: 1,
                    },
                );
            }
        }
    }

    /// Number of stored entries.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-calibration-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn default_is_identity_and_small_inputs_are_ignored() {
        let mut cal = TokenCalibration::default();
        assert_eq!(cal.factor_for(ModelFamily::DeepSeek), 1.0);
        assert_eq!(cal.apply(ModelFamily::DeepSeek, 0), 0);
        assert_eq!(cal.apply(ModelFamily::DeepSeek, 400), 400);
        cal.record(ModelFamily::DeepSeek, 100, 200);
        assert_eq!(cal.len(), 0);
        cal.record(ModelFamily::DeepSeek, 1000, 0);
        assert_eq!(cal.len(), 0);
    }

    #[test]
    fn observations_smooth_and_clamp_the_family_factor() {
        let mut cal = TokenCalibration::default();
        cal.record(ModelFamily::Claude, 1000, 1300);
        assert!((cal.factor_for(ModelFamily::Claude) - 1.3).abs() < 1e-9);
        cal.record(ModelFamily::Claude, 1000, 1100);
        assert!((cal.factor_for(ModelFamily::Claude) - (1.3 * 0.75 + 1.1 * 0.25)).abs() < 1e-9);
        // Extreme observations clamp to the allowed band.
        let mut extreme = TokenCalibration::default();
        extreme.record(ModelFamily::Llama, 1000, 9000);
        assert_eq!(extreme.factor_for(ModelFamily::Llama), MAX_FACTOR);
        extreme.record(ModelFamily::Llama, 1000, 1);
        assert!((extreme.factor_for(ModelFamily::Llama) - (2.0 * 0.75 + 0.5 * 0.25)).abs() < 1e-9);
        assert!(extreme.factor_for(ModelFamily::Llama) >= MIN_FACTOR);
    }

    #[test]
    fn apply_rounds_and_never_drops_non_empty_text_to_zero() {
        let mut cal = TokenCalibration::default();
        cal.record(ModelFamily::DeepSeek, 1000, 2600);
        // Clamped to 2.0.
        assert_eq!(cal.apply(ModelFamily::DeepSeek, 10), 20);
        assert_eq!(cal.apply(ModelFamily::OpenAi, 10), 10);
        let mut small = TokenCalibration::default();
        small.record(ModelFamily::DeepSeek, 1000, 500);
        assert_eq!(small.factor_for(ModelFamily::DeepSeek), MIN_FACTOR);
        assert_eq!(small.apply(ModelFamily::DeepSeek, 1), 1);
    }

    #[test]
    fn persists_and_tolerates_a_corrupt_file() {
        let dir = temp_dir("persist");
        let mut cal = TokenCalibration::default();
        cal.record(ModelFamily::Llama, 2000, 1500);
        cal.save(&dir).unwrap();
        let loaded = TokenCalibration::load(&dir);
        assert!((loaded.factor_for(ModelFamily::Llama) - 0.75).abs() < 1e-9);
        assert_eq!(loaded.factor_for(ModelFamily::DeepSeek), 1.0);

        fs::write(TokenCalibration::path(&dir), "{not json").unwrap();
        let fallback = TokenCalibration::load(&dir);
        assert_eq!(fallback, TokenCalibration::default());

        fs::write(
            TokenCalibration::path(&dir),
            r#"{"entries":{"Llama":{"factor":99.0,"observations":2}}}"#,
        )
        .unwrap();
        let sanitized = TokenCalibration::load(&dir);
        assert_eq!(sanitized.factor_for(ModelFamily::Llama), MAX_FACTOR);
        let _ = fs::remove_dir_all(&dir);
    }
}
