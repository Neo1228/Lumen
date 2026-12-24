//! Jupyter notebook (`.ipynb`, nbformat 4) to Markdown, so the file viewer can render a
//! notebook as a document: Markdown cells as written, code cells fenced in the kernel
//! language, and each cell's text outputs fenced below it.

use serde_json::Value;

/// Markdown for the notebook in `json`, or `None` when it is not an nbformat 4 notebook.
#[must_use]
pub fn notebook_to_markdown(json: &str) -> Option<String> {
    let root: Value = serde_json::from_str(json).ok()?;
    if root.get("nbformat").and_then(Value::as_u64)? < 4 {
        return None;
    }
    let language = root
        .pointer("/metadata/language_info/name")
        .or_else(|| root.pointer("/metadata/kernelspec/language"))
        .and_then(Value::as_str)
        .unwrap_or("python");
    let mut out = String::new();
    for cell in root.get("cells")?.as_array()? {
        let source = join_text(cell.get("source"));
        match cell.get("cell_type").and_then(Value::as_str).unwrap_or("") {
            "markdown" => {
                out.push_str(source.trim_end());
                out.push_str("\n\n");
            }
            "code" => {
                if let Some(count) = cell.get("execution_count").and_then(Value::as_u64) {
                    out.push_str(&format!("*In [{count}]:*\n\n"));
                }
                push_fence(&mut out, language, &source);
                for output in cell
                    .get("outputs")
                    .and_then(Value::as_array)
                    .map_or(&[][..], Vec::as_slice)
                {
                    push_output(&mut out, output);
                }
            }
            _ => push_fence(&mut out, "text", &source),
        }
    }
    Some(out)
}

/// A notebook string field: one string, or an array of lines to concatenate.
fn join_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

fn push_output(out: &mut String, output: &Value) {
    match output.get("output_type").and_then(Value::as_str) {
        Some("stream") => push_fence(out, "text", &join_text(output.get("text"))),
        Some("error") => {
            let head = format!(
                "{}: {}",
                output
                    .get("ename")
                    .and_then(Value::as_str)
                    .unwrap_or("Error"),
                output.get("evalue").and_then(Value::as_str).unwrap_or("")
            );
            let trace = output
                .get("traceback")
                .and_then(Value::as_array)
                .map(|lines| {
                    lines
                        .iter()
                        .filter_map(Value::as_str)
                        .map(strip_ansi)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            push_fence(out, "text", &format!("{head}\n{trace}"));
        }
        _ => {
            let Some(data) = output.get("data").and_then(Value::as_object) else {
                return;
            };
            if let Some(text) = data.get("text/plain") {
                push_fence(out, "text", &join_text(Some(text)));
            }
            for kind in data.keys().filter(|kind| *kind != "text/plain") {
                out.push_str(&format!("*[{kind} output not shown]*\n\n"));
            }
        }
    }
}

/// A fenced block long enough that backticks inside `body` cannot close it early.
fn push_fence(out: &mut String, language: &str, body: &str) {
    let mut longest = 0;
    let mut run = 0;
    for ch in body.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    out.push_str(&fence);
    out.push_str(language);
    out.push('\n');
    out.push_str(body.trim_end_matches('\n'));
    out.push('\n');
    out.push_str(&fence);
    out.push_str("\n\n");
}

/// Drop `ESC [ ... letter` colour sequences from a traceback line.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

// ---- cells: the editable form ----

/// What a cell holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    Markdown,
    Code,
    Raw,
}

/// One output of a code cell, as far as a viewer can show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Text(String),
    Error(String),
    /// A picture: its MIME type and base64 data.
    Image {
        mime: String,
        data: String,
    },
    /// A kind of rich output that is not drawn (its MIME type).
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub kind: CellKind,
    pub source: String,
    /// The execution count of a code cell that ran.
    pub count: Option<u64>,
    pub outputs: Vec<Output>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notebook {
    /// Language of the code cells.
    pub language: String,
    /// Kernel the notebook asks for (`python3` when it names none).
    pub kernel: String,
    pub cells: Vec<Cell>,
}

/// The cells of an nbformat 4 notebook.
#[must_use]
pub fn parse(json: &str) -> Option<Notebook> {
    let root = document(json)?;
    let language = root
        .pointer("/metadata/language_info/name")
        .or_else(|| root.pointer("/metadata/kernelspec/language"))
        .and_then(Value::as_str)
        .unwrap_or("python")
        .to_string();
    let kernel = root
        .pointer("/metadata/kernelspec/name")
        .and_then(Value::as_str)
        .unwrap_or("python3")
        .to_string();
    let cells = root
        .get("cells")?
        .as_array()?
        .iter()
        .map(|cell| Cell {
            kind: kind_of(cell),
            source: join_text(cell.get("source")),
            count: cell.get("execution_count").and_then(Value::as_u64),
            outputs: cell
                .get("outputs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .flat_map(outputs_of)
                .collect(),
        })
        .collect();
    Some(Notebook {
        language,
        kernel,
        cells,
    })
}

fn document(json: &str) -> Option<Value> {
    let root: Value = serde_json::from_str(json).ok()?;
    (root.get("nbformat").and_then(Value::as_u64)? >= 4 && root.get("cells")?.is_array())
        .then_some(root)
}

fn kind_of(cell: &Value) -> CellKind {
    match cell.get("cell_type").and_then(Value::as_str) {
        Some("markdown") => CellKind::Markdown,
        Some("code") => CellKind::Code,
        _ => CellKind::Raw,
    }
}

fn outputs_of(output: &Value) -> Vec<Output> {
    match output.get("output_type").and_then(Value::as_str) {
        Some("stream") => vec![Output::Text(join_text(output.get("text")))],
        Some("error") => {
            let mut text = String::new();
            push_error(&mut text, output);
            vec![Output::Error(text)]
        }
        _ => {
            let Some(data) = output.get("data").and_then(Value::as_object) else {
                return Vec::new();
            };
            for mime in ["image/png", "image/jpeg"] {
                if let Some(image) = data.get(mime) {
                    return vec![Output::Image {
                        mime: mime.to_string(),
                        data: join_text(Some(image))
                            .chars()
                            .filter(|c| !c.is_ascii_whitespace())
                            .collect(),
                    }];
                }
            }
            if let Some(text) = data.get("text/plain") {
                return vec![Output::Text(join_text(Some(text)))];
            }
            data.keys()
                .map(|mime| Output::Other(mime.clone()))
                .collect()
        }
    }
}

fn push_error(out: &mut String, output: &Value) {
    let text = |key: &str| output.get(key).and_then(Value::as_str);
    out.push_str(&format!(
        "{}: {}",
        text("ename").unwrap_or("Error"),
        text("evalue").unwrap_or("")
    ));
    for line in output
        .get("traceback")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        out.push('\n');
        out.push_str(&strip_ansi(line));
    }
}

// ---- percent format: what the editor shows ----

const MARK: &str = "# %%";

fn marker(line: &str) -> Option<CellKind> {
    let rest = line.strip_prefix(MARK)?;
    match rest.trim() {
        "" => Some(CellKind::Code),
        "[markdown]" => Some(CellKind::Markdown),
        "[raw]" => Some(CellKind::Raw),
        _ => None,
    }
}

/// The notebook as one script-like text ("percent" cells): `# %%` starts a code cell,
/// `# %% [markdown]` a Markdown cell whose lines are commented out. `None` when `json` is not
/// an nbformat 4 notebook.
#[must_use]
pub fn to_percent(json: &str) -> Option<String> {
    let notebook = parse(json)?;
    let mut out = String::new();
    for (index, cell) in notebook.cells.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        match cell.kind {
            CellKind::Code => out.push_str("# %%\n"),
            CellKind::Markdown => out.push_str("# %% [markdown]\n"),
            CellKind::Raw => out.push_str("# %% [raw]\n"),
        }
        if cell.kind == CellKind::Code {
            out.push_str(&cell.source);
            out.push('\n');
        } else {
            for line in cell.source.split('\n') {
                out.push_str(if line.is_empty() { "#" } else { "# " });
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    Some(out)
}

/// The cells written in percent text. Text before the first marker is a code cell.
fn percent_cells(text: &str) -> Vec<(CellKind, String)> {
    let mut cells: Vec<(CellKind, Vec<&str>)> = Vec::new();
    let body = text.strip_suffix('\n').unwrap_or(text);
    for line in body.split('\n') {
        if let Some(kind) = marker(line) {
            cells.push((kind, Vec::new()));
        } else if let Some((_, lines)) = cells.last_mut() {
            lines.push(line);
        } else if !line.trim().is_empty() {
            cells.push((CellKind::Code, vec![line]));
        }
    }
    let count = cells.len();
    cells
        .into_iter()
        .enumerate()
        .map(|(index, (kind, mut lines))| {
            // The blank line before the next marker separates cells; it is not content.
            if index + 1 < count && lines.last().is_some_and(|line| line.is_empty()) {
                lines.pop();
            }
            let source = if kind == CellKind::Code {
                lines.join("\n")
            } else {
                lines
                    .iter()
                    .map(|line| {
                        line.strip_prefix("# ")
                            .or_else(|| line.strip_prefix('#'))
                            .unwrap_or(line)
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            (kind, source)
        })
        .collect()
}

/// The cell of percent text that holds byte `offset`.
#[must_use]
pub fn cell_at(text: &str, offset: usize) -> usize {
    let mut start = 0;
    let mut cells = 0usize;
    for line in text.split_inclusive('\n') {
        if start > offset {
            break;
        }
        let bare = line.strip_suffix('\n').unwrap_or(line);
        if marker(bare).is_some() || (cells == 0 && !bare.trim().is_empty()) {
            cells += 1;
        }
        start += line.len();
    }
    cells.saturating_sub(1)
}

/// Byte offset of the first source line of cell `index` in percent text.
#[must_use]
pub fn cell_offset(text: &str, index: usize) -> usize {
    let mut start = 0;
    let mut seen = 0usize;
    for line in text.split_inclusive('\n') {
        start += line.len();
        if marker(line.strip_suffix('\n').unwrap_or(line)).is_some() {
            if seen == index {
                return start;
            }
            seen += 1;
        }
    }
    text.len()
}

/// Source as nbformat stores it: one string per line, each but the last ending in `\n`.
fn source_lines(source: &str) -> Value {
    Value::Array(
        source
            .split_inclusive('\n')
            .map(|line| Value::String(line.to_string()))
            .collect(),
    )
}

/// The notebook for percent `text`, keeping everything of `base` that the text does not say:
/// metadata, cell ids and outputs. A cell keeps its outputs when its source is unchanged, or
/// when it is the same kind of cell at the same place with an edited source. Text that spells
/// `base` exactly gives `base` back byte for byte.
#[must_use]
pub fn from_percent(text: &str, base: &str) -> Option<String> {
    if to_percent(base).as_deref() == Some(text) {
        return Some(base.to_string());
    }
    let mut root = document(base)?;
    let minor = root
        .get("nbformat_minor")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let old: Vec<Value> = root.get("cells")?.as_array()?.clone();
    let cells = percent_cells(text);
    let mut taken = vec![false; old.len()];
    let mut matched: Vec<Option<usize>> = cells
        .iter()
        .map(|(kind, source)| {
            let found = old.iter().enumerate().find(|(at, cell)| {
                !taken[*at] && kind_of(cell) == *kind && join_text(cell.get("source")) == *source
            })?;
            taken[found.0] = true;
            Some(found.0)
        })
        .collect();
    for (index, (kind, _)) in cells.iter().enumerate() {
        if matched[index].is_none()
            && old.get(index).is_some_and(|cell| kind_of(cell) == *kind)
            && !taken[index]
        {
            taken[index] = true;
            matched[index] = Some(index);
        }
    }
    let new: Vec<Value> = cells
        .iter()
        .zip(matched)
        .enumerate()
        .map(|(index, ((kind, source), from))| {
            let unchanged = from.and_then(|at| old.get(at));
            if let Some(cell) = unchanged {
                let mut cell = cell.clone();
                if join_text(cell.get("source")) != *source {
                    cell["source"] = source_lines(source);
                }
                return cell;
            }
            new_cell(*kind, source, index, minor, &old)
        })
        .collect();
    root["cells"] = Value::Array(new);
    write(&root)
}

fn new_cell(kind: CellKind, source: &str, index: usize, minor: u64, old: &[Value]) -> Value {
    let name = match kind {
        CellKind::Markdown => "markdown",
        CellKind::Code => "code",
        CellKind::Raw => "raw",
    };
    let mut cell = serde_json::json!({
        "cell_type": name,
        "metadata": {},
        "source": source_lines(source),
    });
    if kind == CellKind::Code {
        cell["execution_count"] = Value::Null;
        cell["outputs"] = Value::Array(Vec::new());
    }
    // nbformat 4.5 requires a unique id per cell.
    if minor >= 5 {
        let mut number = index;
        let id = loop {
            let id = format!("lumen-{number}");
            if !old.iter().any(|cell| cell["id"] == id.as_str()) {
                break id;
            }
            number += old.len() + 1;
        };
        cell["id"] = Value::String(id);
    }
    cell
}

/// Put what a kernel produced on code cell `index`, if its source still is `source`.
#[must_use]
pub fn set_outputs(
    json: &str,
    index: usize,
    source: &str,
    outputs: Value,
    count: Option<u64>,
) -> Option<String> {
    let mut root = document(json)?;
    let cell = root.get_mut("cells")?.as_array_mut()?.get_mut(index)?;
    if kind_of(cell) != CellKind::Code || join_text(cell.get("source")) != source {
        return None;
    }
    cell["outputs"] = outputs;
    cell["execution_count"] = count.map_or(Value::Null, Value::from);
    write(&root)
}

/// Serialize the way Jupyter does: one-space indent, sorted keys, a final newline.
fn write(root: &Value) -> Option<String> {
    use serde::Serialize;
    let mut out = Vec::new();
    let format = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, format);
    root.serialize(&mut serializer).ok()?;
    out.push(b'\n');
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::notebook_to_markdown;

    #[test]
    fn cells_and_outputs_become_markdown() {
        let nb = r##"{"nbformat":4,"metadata":{"language_info":{"name":"python"}},"cells":[
            {"cell_type":"markdown","source":["# Title\n","text"]},
            {"cell_type":"code","execution_count":2,"source":"print('hi')","outputs":[
                {"output_type":"stream","name":"stdout","text":["hi\n"]},
                {"output_type":"display_data","data":{"image/png":"AAAA","text/plain":"<Figure>"}}]}]}"##;
        let md = notebook_to_markdown(nb).expect("notebook");
        assert!(md.starts_with("# Title\ntext\n\n*In [2]:*"), "{md}");
        assert!(md.contains("```python\nprint('hi')\n```"), "{md}");
        assert!(md.contains("```text\nhi\n```"), "{md}");
        assert!(
            md.contains("<Figure>") && md.contains("image/png output not shown"),
            "{md}"
        );
        assert!(notebook_to_markdown("{\"nbformat\":3}").is_none());
        assert!(notebook_to_markdown("not json").is_none());
    }

    #[test]
    fn percent_text_round_trips_and_keeps_outputs() {
        use super::{Output, from_percent, parse, to_percent};
        let base = r##"{"nbformat":4,"nbformat_minor":5,"metadata":{"kernelspec":{"name":"python3"}},
          "cells":[{"cell_type":"markdown","id":"a","metadata":{},"source":["# Title\n","\n","text"]},
          {"cell_type":"code","id":"b","metadata":{"tags":["x"]},"execution_count":1,"source":"print(1)\n\n",
           "outputs":[{"output_type":"stream","name":"stdout","text":"1\n"},
                      {"output_type":"display_data","metadata":{},"data":{"image/png":"iVBO\nRw=="}}]},
          {"cell_type":"code","id":"c","metadata":{},"execution_count":null,"source":"x = 2","outputs":[]}]}"##;
        let text = to_percent(base).expect("notebook");
        assert_eq!(
            text,
            "# %% [markdown]\n# # Title\n#\n# text\n\n# %%\nprint(1)\n\n\n\n# %%\nx = 2\n"
        );
        assert_eq!(from_percent(&text, base).as_deref(), Some(base));
        let edited = text.replace("x = 2", "x = 3\ny = 4") + "\n# %% [markdown]\n# new\n";
        let saved = from_percent(&edited, base).expect("saved");
        let notebook = parse(&saved).expect("still a notebook");
        assert_eq!(notebook.cells.len(), 4);
        assert_eq!(notebook.cells[1].source, "print(1)\n\n");
        assert_eq!(
            notebook.cells[1].outputs,
            [
                Output::Text("1\n".into()),
                Output::Image {
                    mime: "image/png".into(),
                    data: "iVBORw==".into()
                }
            ]
        );
        assert_eq!(notebook.cells[2].source, "x = 3\ny = 4");
        assert_eq!(notebook.cells[3].source, "new");
        let value: serde_json::Value = serde_json::from_str(&saved).expect("json");
        assert_eq!(value["cells"][1]["metadata"]["tags"][0], "x");
        assert_eq!(value["cells"][2]["id"], "c");
        assert_eq!(value["cells"][3]["id"], "lumen-3");
        assert!(saved.ends_with("}\n") && saved.contains("\n \"cells\""));
    }

    #[test]
    fn cells_are_found_by_offset_and_outputs_land_on_the_cell_that_ran() {
        use super::{cell_at, cell_offset, parse, set_outputs};
        let text = "# %%\na\n\n# %% [markdown]\n# b\n\n# %%\nc\n";
        assert_eq!(cell_at(text, 0), 0);
        assert_eq!(cell_at(text, text.find("# b").unwrap_or(0)), 1);
        assert_eq!(cell_at(text, text.len()), 2);
        assert_eq!(&text[cell_offset(text, 2)..], "c\n");
        let json = r##"{"nbformat":4,"cells":[{"cell_type":"code","source":"c","outputs":[]}]}"##;
        let ran = serde_json::json!([{"output_type":"stream","name":"stdout","text":"ok"}]);
        assert!(set_outputs(json, 0, "changed", ran.clone(), Some(1)).is_none());
        let done = set_outputs(json, 0, "c", ran, Some(7)).expect("patched");
        assert_eq!(parse(&done).expect("notebook").cells[0].count, Some(7));
    }
}
