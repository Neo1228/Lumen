//! Editable CSV/TSV tables: full (untruncated) cells, cell edits, row/column changes and
//! serialization that keeps the original delimiter, quoting rules and line endings.

use super::table::{MAX_TABLE_ROWS, TableFormat};

/// A parsed delimited table with complete cell text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditableTable {
    pub format: TableFormat,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// True when the source used CRLF line endings.
    pub crlf: bool,
    /// True when the source ended with a line break.
    pub trailing_newline: bool,
    /// True when more rows existed than the editable table keeps.
    pub truncated: bool,
}

fn delimiter(format: TableFormat) -> Option<char> {
    match format {
        TableFormat::Csv => Some(','),
        TableFormat::Tsv => Some('\t'),
        TableFormat::Json => None,
    }
}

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
            ch if ch == delimiter => record.push(std::mem::take(&mut cell)),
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

/// Parse a CSV or TSV document into complete editable cells.
pub fn parse_editable(format: TableFormat, text: &str) -> Result<EditableTable, String> {
    let delimiter = delimiter(format)
        .ok_or_else(|| "Only CSV and TSV files can be edited as tables".to_owned())?;
    let crlf = text.contains("\r\n");
    let trailing_newline = text.ends_with('\n');
    let mut records = parse_records(text, delimiter);
    records.retain(|record| !(record.len() == 1 && record[0].trim().is_empty()));
    if records.is_empty() {
        return Ok(EditableTable {
            format,
            columns: vec!["1".to_owned()],
            rows: Vec::new(),
            crlf,
            trailing_newline,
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
    let rows = records
        .into_iter()
        .map(|mut record| {
            record.resize(width, String::new());
            record
        })
        .collect();
    Ok(EditableTable {
        format,
        columns: header,
        rows,
        crlf,
        trailing_newline,
        truncated,
    })
}

impl EditableTable {
    /// Set the text of cell `(row, column)`; errors when the index is out of range.
    pub fn set_cell(
        &mut self,
        row: usize,
        column: usize,
        value: impl Into<String>,
    ) -> Result<(), String> {
        let cell = self
            .rows
            .get_mut(row)
            .and_then(|cells| cells.get_mut(column))
            .ok_or_else(|| format!("cell {row},{column} is out of range"))?;
        *cell = value.into();
        Ok(())
    }

    /// Read a cell, `None` when out of range.
    #[must_use]
    pub fn cell(&self, row: usize, column: usize) -> Option<&str> {
        self.rows.get(row)?.get(column).map(String::as_str)
    }

    /// Insert an empty row before `index` (all rows an empty row when `index >= len`).
    pub fn insert_row(&mut self, index: usize) -> Result<(), String> {
        if self.rows.len() >= MAX_TABLE_ROWS {
            return Err("table is full".into());
        }
        let at = index.min(self.rows.len());
        let width = self.columns.len().max(1);
        self.rows.insert(at, vec![String::new(); width]);
        Ok(())
    }

    /// Remove row `index`.
    pub fn remove_row(&mut self, index: usize) -> Result<(), String> {
        if index >= self.rows.len() {
            return Err(format!("row {index} is out of range"));
        }
        self.rows.remove(index);
        Ok(())
    }

    /// Insert an empty column before `index`, widening the header and every row.
    pub fn insert_column(&mut self, index: usize, name: &str) -> Result<(), String> {
        let at = index.min(self.columns.len());
        self.columns.insert(at, name.to_owned());
        for row in &mut self.rows {
            let at_row = at.min(row.len());
            row.insert(at_row, String::new());
        }
        Ok(())
    }

    /// Remove column `index`, refusing to remove the last remaining column.
    pub fn remove_column(&mut self, index: usize) -> Result<(), String> {
        if index >= self.columns.len() {
            return Err(format!("column {index} is out of range"));
        }
        if self.columns.len() <= 1 {
            return Err("a table needs at least one column".into());
        }
        self.columns.remove(index);
        for row in &mut self.rows {
            if index < row.len() {
                row.remove(index);
            }
        }
        Ok(())
    }

    /// Move a column to a new index (view reorder without touching cell row order).
    pub fn move_column(&mut self, from: usize, to: usize) -> Result<(), String> {
        if from >= self.columns.len() || to >= self.columns.len() {
            return Err("column index is out of range".into());
        }
        let name = self.columns.remove(from);
        self.columns.insert(to, name);
        for row in &mut self.rows {
            if from < row.len() && to < row.len() {
                let cell = row.remove(from);
                row.insert(to, cell);
            }
        }
        Ok(())
    }

    /// Serialize with the original delimiter and line endings.
    #[must_use]
    pub fn render(&self) -> String {
        let Some(delimiter) = delimiter(self.format) else {
            return String::new();
        };
        let eol = if self.crlf { "\r\n" } else { "\n" };
        let quote = |cell: &str| -> String {
            let needs_quote = cell.contains(delimiter)
                || cell.contains('"')
                || cell.contains('\n')
                || cell.contains('\r');
            if needs_quote {
                format!("\"{}\"", cell.replace('"', "\"\""))
            } else {
                cell.to_owned()
            }
        };
        let mut out = String::new();
        out.push_str(
            &self
                .columns
                .iter()
                .map(|column| quote(column))
                .collect::<Vec<_>>()
                .join(&delimiter.to_string()),
        );
        out.push_str(eol);
        for row in &self.rows {
            out.push_str(
                &row.iter()
                    .map(|cell| quote(cell))
                    .collect::<Vec<_>>()
                    .join(&delimiter.to_string()),
            );
            out.push_str(eol);
        }
        if !self.trailing_newline && out.ends_with(eol) {
            out.truncate(out.len() - eol.len());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_quotes_commas_and_crlf() {
        let source = "name,note\r\n\"a,b\",\"say \"\"hi\"\"\"\r\nplain,\"line1\nline2\"\r\n";
        let table = parse_editable(TableFormat::Csv, source).expect("parse");
        assert_eq!(table.columns, ["name", "note"]);
        assert_eq!(table.rows[0], ["a,b", "say \"hi\""]);
        assert_eq!(table.rows[1][1], "line1\nline2");
        assert!(table.crlf);
        assert!(table.trailing_newline);
        assert_eq!(table.render(), source);
    }

    #[test]
    fn edits_cells_and_rows_and_columns() {
        let mut table = parse_editable(TableFormat::Tsv, "a\tb\n1\t2\n").expect("parse");
        table.set_cell(0, 1, "x\ty").expect("set");
        assert_eq!(table.render(), "a\tb\n1\t\"x\ty\"\n");
        table.insert_row(1).expect("insert");
        assert_eq!(table.rows.len(), 2);
        table.set_cell(1, 0, "3").expect("set");
        table.insert_column(2, "c").expect("col");
        table.set_cell(0, 2, "z").expect("set");
        table.move_column(2, 0).expect("move");
        assert_eq!(table.columns, ["c", "a", "b"]);
        assert_eq!(table.render(), "c\ta\tb\nz\t1\t\"x\ty\"\n\t3\t\n");
        table.remove_column(0).expect("remove");
        assert_eq!(table.columns, ["a", "b"]);
        table.remove_row(1).expect("remove row");
        assert_eq!(table.rows.len(), 1);
        assert!(table.remove_column(1).is_ok());
        assert!(table.remove_column(0).is_err());
    }

    #[test]
    fn rejects_json_as_editable_and_bounds_cells() {
        assert!(parse_editable(TableFormat::Json, "[]").is_err());
        let mut table = parse_editable(TableFormat::Csv, "h\n1").expect("parse");
        assert!(!table.trailing_newline);
        assert_eq!(table.render(), "h\n1");
        let long = "x".repeat(500);
        table.set_cell(0, 0, long.clone()).expect("set");
        assert_eq!(table.cell(0, 0), Some(long.as_str()));
        assert!(table.set_cell(9, 0, "no").is_err());
        assert!(table.remove_row(9).is_err());
    }
}
