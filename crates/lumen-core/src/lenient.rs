//! Reading what a newer build may have written: fields that are not known are kept and written
//! back, and a value that is not known falls back instead of failing the whole file.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

/// Fields of a stored object this build does not know; write them back with
/// `#[serde(flatten)]`.
pub type Extra = serde_json::Map<String, serde_json::Value>;

/// The stored value, or the default where it is one this build does not know.
///
/// # Errors
///
/// The input is not readable at all.
pub fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).unwrap_or_default())
}
