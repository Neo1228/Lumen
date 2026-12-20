//! JSON and delimited-text table views: turn a file's text into columns and rows if it is
//! structured enough to read as a grid. Pure data, no UI.

use serde_json::Value;

/// How a file is read as a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableFormat {
    Json,
    Csv,
    Tsv,
    /// `.csv` text that separates cells with `;` (sniffed, never chosen by extension).
    Semicolon,
    /// `.csv` text that separates cells with `|` (sniffed).
    Pipe,
}

impl TableFormat {
    /// The cell separator of a delimited format.
    pub fn delimiter(self) -> Option<char> {
        match self {
            Self::Json => None,
            Self::Csv => Some(','),
            Self::Tsv => Some('\t'),
            Self::Semicolon => Some(';'),
            Self::Pipe => Some('|'),
        }
    }
}

/// Column names and row cells; every row has the same width as `columns`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// More rows existed than the table view keeps.
    pub truncated: bool,
}

/// Largest number of rows the table keeps, bounding memory on large files.
pub const MAX_TABLE_ROWS: usize = 5000;
/// Longest cell text kept; longer values end with an ellipsis.
const MAX_CELL_CHARS: usize = 200;

/// Table format for a path, by extension.
pub fn format_for_path(path: &str) -> Option<TableFormat> {
    let ext = path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())?;
    match ext.as_str() {
        "json" | "jsonc" | "json5" => Some(TableFormat::Json),
        "csv" => Some(TableFormat::Csv),
        "tsv" | "tab" => Some(TableFormat::Tsv),
        _ => None,
    }
}

/// Lines sampled when guessing a delimiter.
const SNIFF_LINES: usize = 20;

/// Table format for a path, refining `.csv` by the separator the content actually uses.
pub fn format_for_content(path: &str, head: &str) -> Option<TableFormat> {
    match format_for_path(path)? {
        TableFormat::Csv => Some(sniff_csv_delimiter(head)),
        other => Some(other),
    }
}

/// Count `candidate` outside double quotes on each of the first lines; the separator is the
/// candidate with the most lines that agree on one non-zero count. Comma wins ties.
fn sniff_csv_delimiter(head: &str) -> TableFormat {
    let candidates = [
        (',', TableFormat::Csv),
        (';', TableFormat::Semicolon),
        ('\t', TableFormat::Tsv),
        ('|', TableFormat::Pipe),
    ];
    let lines: Vec<&str> = head
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(SNIFF_LINES)
        .collect();
    let mut best = (0usize, TableFormat::Csv);
    for (ch, format) in candidates {
        let counts: Vec<usize> = lines
            .iter()
            .map(|line| {
                let mut quoted = false;
                let mut count = 0;
                for c in line.chars() {
                    if c == '"' {
                        quoted = !quoted;
                    } else if c == ch && !quoted {
                        count += 1;
                    }
                }
                count
            })
            .collect();
        let agreeing = counts
            .first()
            .filter(|first| **first > 0)
            .map_or(0, |first| {
                counts.iter().filter(|count| *count == first).count()
            });
        if agreeing > best.0 {
            best = (agreeing, format);
        }
    }
    best.1
}

fn short_cell(text: &str) -> String {
    if text.chars().count() <= MAX_CELL_CHARS {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(MAX_CELL_CHARS - 1).collect();
    out.push('…');
    out
}

fn cell_from_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => short_cell(text),
        Value::Array(_) | Value::Object(_) => short_cell(&value.to_string()),
    }
}

/// Parse `text` as `format`, or say why it is not a table.
pub fn parse_table(format: TableFormat, text: &str) -> Result<Table, String> {
    match format {
        TableFormat::Json => parse_json_table(text),
        other => match other.delimiter() {
            Some(delimiter) => parse_delimited(text, delimiter),
            None => parse_json_table(text),
        },
    }
}

fn parse_json_table(text: &str) -> Result<Table, String> {
    let value: Value = serde_json::from_str(text).map_err(|err| format!("Invalid JSON: {err}"))?;
    match value {
        Value::Array(items) => {
            if items.is_empty() {
                return Ok(Table {
                    columns: Vec::new(),
                    rows: Vec::new(),
                    truncated: false,
                });
            }
            let all_objects = items.iter().all(Value::is_object);
            let mut truncated = false;
            if all_objects {
                let mut columns: Vec<String> = Vec::new();
                let mut rows: Vec<Vec<String>> = Vec::new();
                for item in &items {
                    if rows.len() >= MAX_TABLE_ROWS {
                        truncated = true;
                        break;
                    }
                    let Some(object) = item.as_object() else {
                        continue;
                    };
                    for key in object.keys() {
                        if !columns.iter().any(|column| column == key) {
                            columns.push(key.clone());
                        }
                    }
                    let mut row = vec![String::new(); columns.len()];
                    for (key, value) in object {
                        if let Some(index) = columns.iter().position(|column| column == key) {
                            row[index] = cell_from_value(value);
                        }
                    }
                    rows.push(row);
                }
                // Rows were built before later objects could add columns: pad earlier rows.
                for row in &mut rows {
                    row.resize(columns.len(), String::new());
                }
                Ok(Table {
                    columns,
                    rows,
                    truncated,
                })
            } else {
                let width = items
                    .iter()
                    .map(|item| match item {
                        Value::Array(cells) => cells.len(),
                        _ => 1,
                    })
                    .max()
                    .unwrap_or(1);
                let columns: Vec<String> = (1..=width).map(|i| format!("{i}")).collect();
                let mut rows = Vec::new();
                for item in &items {
                    if rows.len() >= MAX_TABLE_ROWS {
                        truncated = true;
                        break;
                    }
                    let mut row = vec![String::new(); width];
                    match item {
                        Value::Array(cells) => {
                            for (index, cell) in cells.iter().enumerate() {
                                row[index] = cell_from_value(cell);
                            }
                        }
                        other => row[0] = cell_from_value(other),
                    }
                    rows.push(row);
                }
                Ok(Table {
                    columns,
                    rows,
                    truncated,
                })
            }
        }
        Value::Object(object) => {
            // A single object reads as key/value pairs; nested objects and arrays get one row
            // each of their own fields when every value is itself an object.
            if !object.is_empty() && object.values().all(Value::is_object) {
                let mut columns: Vec<String> = vec!["key".to_owned()];
                let mut rows: Vec<Vec<String>> = Vec::new();
                let mut names: Vec<&String> = object.keys().collect();
                names.sort();
                for key in names {
                    if rows.len() >= MAX_TABLE_ROWS {
                        return Ok(Table {
                            columns,
                            rows,
                            truncated: true,
                        });
                    }
                    let Some(inner) = object.get(key).and_then(Value::as_object) else {
                        continue;
                    };
                    let mut inner_keys: Vec<&String> = inner.keys().collect();
                    inner_keys.sort();
                    for field in inner_keys {
                        if !columns.iter().any(|column| column == field) {
                            columns.push(field.clone());
                        }
                    }
                    let mut row = vec![String::new(); columns.len()];
                    row[0] = short_cell(key);
                    for (field, value) in inner {
                        if let Some(index) = columns.iter().position(|column| column == field) {
                            row[index] = cell_from_value(value);
                        }
                    }
                    rows.push(row);
                }
                for row in &mut rows {
                    row.resize(columns.len(), String::new());
                }
                Ok(Table {
                    columns,
                    rows,
                    truncated: false,
                })
            } else {
                let mut rows: Vec<Vec<String>> = Vec::new();
                let mut truncated = false;
                for (key, value) in &object {
                    if rows.len() >= MAX_TABLE_ROWS {
                        truncated = true;
                        break;
                    }
                    rows.push(vec![short_cell(key), cell_from_value(value)]);
                }
                Ok(Table {
                    columns: vec!["key".to_owned(), "value".to_owned()],
                    rows,
                    truncated,
                })
            }
        }
        Value::Null => Ok(Table {
            columns: Vec::new(),
            rows: Vec::new(),
            truncated: false,
        }),
        other => Ok(Table {
            columns: vec!["value".to_owned()],
            rows: vec![vec![cell_from_value(&other)]],
            truncated: false,
        }),
    }
}

/// Split delimited text into records, honouring quoted cells (quotes inside a quoted cell are
/// doubled). Newlines inside quotes stay part of the cell.
fn parse_records(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(ch) = chars.next() {
        any = true;
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(ch);
            }
            continue;
        }
        match ch {
            '"' if cell.is_empty() => quoted = true,
            ch if ch == delimiter => {
                record.push(std::mem::take(&mut cell));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                record.push(std::mem::take(&mut cell));
                records.push(std::mem::take(&mut record));
            }
            '\n' => {
                record.push(std::mem::take(&mut cell));
                records.push(std::mem::take(&mut record));
            }
            other => cell.push(other),
        }
    }
    if any && (!cell.is_empty() || !record.is_empty()) {
        record.push(cell);
        records.push(record);
    }
    records
}

fn parse_delimited(text: &str, delimiter: char) -> Result<Table, String> {
    let mut records = parse_records(text, delimiter);
    records.retain(|record| !(record.len() == 1 && record[0].trim().is_empty()));
    if records.is_empty() {
        return Ok(Table {
            columns: Vec::new(),
            rows: Vec::new(),
            truncated: false,
        });
    }
    let width = records.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut header = records.remove(0);
    header.resize(width, String::new());
    for (index, name) in header.iter_mut().enumerate() {
        if name.trim().is_empty() {
            *name = format!("{}", index + 1);
        }
    }
    let truncated = records.len() > MAX_TABLE_ROWS;
    records.truncate(MAX_TABLE_ROWS);
    let rows: Vec<Vec<String>> = records
        .into_iter()
        .map(|mut record| {
            record.resize(width, String::new());
            record.into_iter().map(|cell| short_cell(&cell)).collect()
        })
        .collect();
    Ok(Table {
        columns: header,
        rows,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_objects_union_columns_and_keep_order() {
        let table = parse_table(
            TableFormat::Json,
            r#"[{"name":"a","count":1},{"name":"b","extra":true}]"#,
        )
        .expect("table");
        assert_eq!(table.columns, vec!["count", "name", "extra"]);
        assert_eq!(
            table.rows,
            vec![
                vec!["1".to_owned(), "a".to_owned(), "".to_owned()],
                vec!["".to_owned(), "b".to_owned(), "true".to_owned()],
            ]
        );
    }

    #[test]
    fn json_arrays_nested_values_and_errors() {
        let table = parse_table(TableFormat::Json, "[[1,2],[3]]").expect("table");
        assert_eq!(table.columns, vec!["1", "2"]);
        assert_eq!(table.rows, vec![vec!["1", "2"], vec!["3", ""]]);
        let kv = parse_table(TableFormat::Json, r#"{"alpha":1,"beta":{"nested":2}}"#).expect("kv");
        assert_eq!(kv.columns, vec!["key", "value"]);
        assert_eq!(kv.rows[0], vec!["alpha", "1"]);
        assert_eq!(kv.rows[1], vec!["beta", r#"{"nested":2}"#]);
        assert!(parse_table(TableFormat::Json, "{bad").is_err());
    }

    #[test]
    fn csv_quotes_commas_and_ragged_rows() {
        let table = parse_table(
            TableFormat::Csv,
            "name,note\n\"Ada, A.\",\"said \"\"hi\"\"\"\nBob\n",
        )
        .expect("csv");
        assert_eq!(table.columns, vec!["name", "note"]);
        assert_eq!(
            table.rows,
            vec![
                vec!["Ada, A.".to_owned(), "said \"hi\"".to_owned()],
                vec!["Bob".to_owned(), String::new()],
            ]
        );
    }

    #[test]
    fn tsv_headers_and_format_detection() {
        let table = parse_table(TableFormat::Tsv, "id\tlabel\n1\tone\n2\ttwo\n").expect("tsv");
        assert_eq!(table.columns, vec!["id", "label"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(
            format_for_path("data/settings.json"),
            Some(TableFormat::Json)
        );
        assert_eq!(format_for_path("reports/sales.csv"), Some(TableFormat::Csv));
        assert_eq!(format_for_path("reports/sales.tsv"), Some(TableFormat::Tsv));
        assert_eq!(format_for_path("src/main.rs"), None);
    }

    #[test]
    fn row_cap_sets_truncated() {
        let mut text = String::from("a,b\n");
        for index in 0..(MAX_TABLE_ROWS + 5) {
            text.push_str(&format!("{index},x\n"));
        }
        let table = parse_table(TableFormat::Csv, &text).expect("csv");
        assert!(table.truncated);
        assert_eq!(table.rows.len(), MAX_TABLE_ROWS);
    }
    #[test]
    fn csv_files_are_read_with_the_separator_they_use() {
        let cases = [
            ("a,b,c\n1,2,3\n", TableFormat::Csv),
            ("a;b;c\n1;2;3\n", TableFormat::Semicolon),
            ("a;b;c\n\"1,5\";2;3\n", TableFormat::Semicolon),
            ("a|b\n1|2\n", TableFormat::Pipe),
            ("a\tb\n1\t2\n", TableFormat::Tsv),
            ("only one column\nsecond\n", TableFormat::Csv),
            ("a,b;c\n1,2;3\n", TableFormat::Csv),
        ];
        for (text, want) in cases {
            assert_eq!(format_for_content("x.csv", text), Some(want), "{text:?}");
        }
        assert_eq!(format_for_content("x.tsv", "a;b\n"), Some(TableFormat::Tsv));
        let table = parse_table(TableFormat::Semicolon, "a;b\n1;2\n").expect("semicolon");
        assert_eq!(table.columns, ["a", "b"]);
    }
}
