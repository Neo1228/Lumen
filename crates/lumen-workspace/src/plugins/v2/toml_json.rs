//! TOML manifests: parse with `toml_edit` and convert to the same JSON value the JSON loader
//! produces, so one strict validator covers both formats.

use serde_json::{Map, Number, Value};
use toml_edit::{DocumentMut, Item};

pub(super) fn parse(text: &str) -> Result<Value, String> {
    let doc = text
        .parse::<DocumentMut>()
        .map_err(|err| format!("manifest is not valid TOML: {}", err.message()))?;
    Ok(table(doc.as_table()))
}

fn table(table: &toml_edit::Table) -> Value {
    let mut map = Map::new();
    for (key, item) in table {
        if let Some(value) = item_value(item) {
            map.insert(key.to_owned(), value);
        }
    }
    Value::Object(map)
}

fn item_value(item: &Item) -> Option<Value> {
    match item {
        Item::None => None,
        Item::Value(value) => Some(value_json(value)),
        Item::Table(inner) => Some(table(inner)),
        Item::ArrayOfTables(array) => Some(Value::Array(array.iter().map(table).collect())),
    }
}

fn value_json(value: &toml_edit::Value) -> Value {
    use toml_edit::Value as T;
    match value {
        T::String(text) => Value::String(text.value().clone()),
        T::Integer(number) => Value::Number((*number.value()).into()),
        T::Float(number) => Number::from_f64(*number.value()).map_or(Value::Null, Value::Number),
        T::Boolean(flag) => Value::Bool(*flag.value()),
        T::Datetime(date) => Value::String(date.value().to_string()),
        T::Array(array) => Value::Array(array.iter().map(value_json).collect()),
        T::InlineTable(inline) => {
            let mut map = Map::new();
            for (key, inner) in inline {
                map.insert(key.to_owned(), value_json(inner));
            }
            Value::Object(map)
        }
    }
}
