//! Lenient serde helpers for third-party payloads (`gh`, Linear, Jira).
//!
//! The upstream schemas are loosely typed (`null`, missing and wrong-typed
//! fields all occur), so every field falls back to its default instead of
//! failing the whole item. Use with `#[serde(default, deserialize_with = ..)]`.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// Any field: `null` or a wrong type yields `T::default()`.
pub(super) fn lenient<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    Ok(Value::deserialize(de)
        .ok()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

/// Nested object field: anything but a JSON object (including arrays, which
/// serde would otherwise read as a positional struct) yields `T::default()`.
pub(super) fn object<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    Ok(Value::deserialize(de)
        .ok()
        .filter(Value::is_object)
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default())
}

/// String field, trimmed; anything else is empty.
pub(super) fn text<'de, D: Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    let raw: String = lenient(de)?;
    Ok(match raw.trim() {
        trimmed if trimmed.len() == raw.len() => raw,
        trimmed => trimmed.to_owned(),
    })
}

/// Unsigned number given as a JSON number or a string like `"#12"`.
pub(super) fn number<'de, D: Deserializer<'de>>(de: D) -> Result<Option<u64>, D::Error> {
    let value: Value = lenient(de)?;
    Ok(match value {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_i64().and_then(|n| u64::try_from(n).ok())),
        Value::String(s) => s.trim().trim_start_matches('#').parse().ok(),
        _ => None,
    })
}

/// Trimmed, non-empty names of array entries that are strings or objects
/// holding a string under `key`.
pub(super) fn names(entries: &[Value], key: &str) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| entry.as_str().or_else(|| entry.get(key)?.as_str()))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Trimmed, non-empty plain-string entries of an array.
pub(super) fn strings(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The entries of a JSON array document; invalid JSON or non-arrays are empty.
pub(super) fn array(json: &str) -> Vec<Value> {
    match serde_json::from_str(json) {
        Ok(Value::Array(entries)) => entries,
        _ => Vec::new(),
    }
}

/// Entries that are JSON objects, deserialized as `T`; anything else is skipped.
pub(super) fn objects<T: DeserializeOwned>(entries: Vec<Value>) -> Vec<T> {
    entries
        .into_iter()
        .filter(Value::is_object)
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect()
}

/// [`objects`] for the array at JSON pointer `pointer` inside `root`.
pub(super) fn objects_at<T: DeserializeOwned>(root: &mut Value, pointer: &str) -> Vec<T> {
    match root.pointer_mut(pointer).map(Value::take) {
        Some(Value::Array(entries)) => objects(entries),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Deserialize, Default, Debug, PartialEq)]
    #[serde(default)]
    struct Probe {
        #[serde(deserialize_with = "text")]
        name: String,
        #[serde(deserialize_with = "number")]
        count: Option<u64>,
        #[serde(deserialize_with = "lenient")]
        tags: Vec<String>,
    }

    fn probe(value: Value) -> Probe {
        serde_json::from_value(value).unwrap_or_default()
    }

    #[test]
    fn fields_fall_back_to_defaults_instead_of_failing_the_item() {
        let ok = probe(json!({"name": "  hi ", "count": 7, "tags": ["a"]}));
        assert_eq!(
            ok,
            Probe {
                name: "hi".into(),
                count: Some(7),
                tags: vec!["a".into()]
            }
        );
        let wrong = probe(json!({"name": 5, "count": [1], "tags": "x"}));
        assert_eq!(wrong, Probe::default());
        let nulls = probe(json!({"name": null, "count": null, "tags": null}));
        assert_eq!(nulls, Probe::default());
        assert_eq!(probe(json!({})), Probe::default());
    }

    #[derive(Deserialize, Default, Debug, PartialEq)]
    #[serde(default)]
    struct Holder {
        #[serde(deserialize_with = "object")]
        inner: Probe,
        #[serde(deserialize_with = "object")]
        maybe: Option<Probe>,
    }

    #[test]
    fn object_fields_ignore_arrays_scalars_and_null() {
        for bad in [json!(["x", 5]), json!("x"), json!(3), Value::Null] {
            let holder: Holder =
                serde_json::from_value(json!({"inner": bad.clone(), "maybe": bad}))
                    .unwrap_or_default();
            assert_eq!(holder, Holder::default());
        }
        let holder: Holder =
            serde_json::from_value(json!({"inner": {"name": "a"}, "maybe": {"name": "b"}}))
                .unwrap_or_default();
        assert_eq!(holder.inner.name, "a");
        assert_eq!(holder.maybe.map(|probe| probe.name), Some("b".to_owned()));
    }

    #[test]
    fn number_accepts_numbers_hash_strings_and_rejects_negatives_and_floats() {
        for (raw, expected) in [
            (json!(42), Some(42)),
            (json!("#12"), Some(12)),
            (json!(" 9 "), Some(9)),
            (json!(-1), None),
            (json!(1.5), None),
            (json!("x"), None),
            (json!(true), None),
        ] {
            assert_eq!(
                probe(json!({"count": raw.clone()})).count,
                expected,
                "{raw}"
            );
        }
    }

    #[test]
    fn names_reads_strings_and_keyed_objects() {
        let entries = [
            json!({"name": "bug"}),
            json!("urgent"),
            json!({"name": ""}),
            json!(" "),
            Value::Null,
            json!({"other": "x"}),
        ];
        assert_eq!(names(&entries, "name"), vec!["bug", "urgent"]);
    }

    #[test]
    fn strings_keep_only_non_blank_plain_strings() {
        let entries = [
            json!("a"),
            json!(" b "),
            json!(""),
            json!({"name": "c"}),
            Value::Null,
        ];
        assert_eq!(strings(&entries), vec!["a", "b"]);
    }

    #[test]
    fn array_and_objects_skip_non_objects_and_bad_documents() {
        assert!(array("not json").is_empty());
        assert!(array("{}").is_empty());
        let entries = array(r#"[{"name":"a"}, null, "x", {"name":"b"}]"#);
        let probes: Vec<Probe> = objects(entries);
        assert_eq!(probes.len(), 2);
        let mut doc = json!({"data": {"nodes": [{"name": "n"}, 3]}});
        let nodes: Vec<Probe> = objects_at(&mut doc, "/data/nodes");
        assert_eq!(nodes.len(), 1);
        assert!(objects_at::<Probe>(&mut doc, "/missing").is_empty());
    }
}
