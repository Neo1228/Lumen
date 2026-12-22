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
}
