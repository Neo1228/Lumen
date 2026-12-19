//! Atlassian Document Format (Jira Cloud REST v3) to Markdown-flavoured text, and back.
//!
//! The reader renders every node it knows (paragraphs, headings, lists, task lists, code blocks,
//! quotes, panels, rules, tables, mentions, emoji, links, cards, media) and keeps the text of any node
//! it does not, so nothing readable is dropped. The writer parses the Markdown subset an editor
//! produces: headings, paragraphs, bullet/ordered/task lists, fenced code, quotes, rules and the inline
//! marks `**bold**`, `*italic*`, `` `code` ``, `~~strike~~` and `[text](url)`.

use serde_json::{Value, json};

/// Deepest node nesting rendered or parsed.
const MAX_DEPTH: usize = 24;

/// Render an ADF document (or any ADF node) as Markdown text.
#[must_use]
pub fn adf_to_text(doc: &Value) -> String {
    let mut out = String::new();
    block(doc, &mut out, "", 0);
    out.trim().to_owned()
}

fn str_of<'a>(node: &'a Value, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn inline(node: &Value) -> String {
    let mut out = String::new();
    for child in children(node) {
        out.push_str(&inline_node(child));
    }
    out
}

fn inline_node(node: &Value) -> String {
    match str_of(node, "type") {
        "text" => {
            let mut text = str_of(node, "text").to_owned();
            let marks = node
                .get("marks")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            for mark in marks {
                text = match str_of(mark, "type") {
                    "strong" => format!("**{text}**"),
                    "em" => format!("*{text}*"),
                    "code" => format!("`{text}`"),
                    "strike" => format!("~~{text}~~"),
                    "link" => {
                        let href = mark
                            .get("attrs")
                            .map(|a| str_of(a, "href"))
                            .unwrap_or_default();
                        format!("[{text}]({href})")
                    }
                    _ => text,
                };
            }
            text
        }
        "hardBreak" => "\n".to_owned(),
        "mention" => {
            let text = node
                .get("attrs")
                .map(|a| str_of(a, "text"))
                .unwrap_or_default();
            if text.starts_with('@') {
                text.to_owned()
            } else {
                format!("@{text}")
            }
        }
        "emoji" => {
            let attrs = node.get("attrs");
            let text = attrs.map(|a| str_of(a, "text")).unwrap_or_default();
            if text.is_empty() {
                attrs
                    .map(|a| str_of(a, "shortName"))
                    .unwrap_or_default()
                    .to_owned()
            } else {
                text.to_owned()
            }
        }
        "inlineCard" | "blockCard" | "embedCard" => node
            .get("attrs")
            .map(|a| str_of(a, "url"))
            .unwrap_or_default()
            .to_owned(),
        "status" => format!(
            "[{}]",
            node.get("attrs")
                .map(|a| str_of(a, "text"))
                .unwrap_or_default()
        ),
        "date" => node
            .get("attrs")
            .and_then(|a| a.get("timestamp"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        "media" | "mediaInline" => {
            let alt = node
                .get("attrs")
                .map(|a| str_of(a, "alt"))
                .unwrap_or_default();
            if alt.is_empty() {
                "[attachment]".to_owned()
            } else {
                format!("[attachment: {alt}]")
            }
        }
        _ => inline(node),
    }
}

fn block(node: &Value, out: &mut String, indent: &str, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    let kind = str_of(node, "type");
    match kind {
        "doc" | "mediaSingle" | "mediaGroup" | "expand" | "nestedExpand" | "layoutSection"
        | "layoutColumn" => {
            for child in children(node) {
                block(child, out, indent, depth + 1);
            }
        }
        "paragraph" => {
            line(out, indent, &inline(node));
            out.push('\n');
        }
        "heading" => {
            let level = node
                .get("attrs")
                .and_then(|a| a.get("level"))
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 6);
            line(
                out,
                indent,
                &format!("{} {}", "#".repeat(level as usize), inline(node)),
            );
            out.push('\n');
        }
        "bulletList" | "orderedList" | "taskList" => {
            list(node, out, indent, depth);
            out.push('\n');
        }
        "codeBlock" => {
            let language = node
                .get("attrs")
                .map(|a| str_of(a, "language"))
                .unwrap_or_default();
            let body: String = children(node).iter().map(inline_node).collect();
            line(out, indent, &format!("```{language}"));
            for code_line in body.lines() {
                line(out, indent, code_line);
            }
            line(out, indent, "```");
            out.push('\n');
        }
        "blockquote" => {
            let mut inner = String::new();
            for child in children(node) {
                block(child, &mut inner, "", depth + 1);
            }
            for quoted in inner.trim().lines() {
                line(out, indent, &format!("> {quoted}").trim_end().to_owned());
            }
            out.push('\n');
        }
        "panel" => {
            let panel = node
                .get("attrs")
                .map(|a| str_of(a, "panelType"))
                .unwrap_or("info");
            let mut inner = String::new();
            for child in children(node) {
                block(child, &mut inner, "", depth + 1);
            }
            line(out, indent, &format!("> **{}**", panel.to_uppercase()));
            for quoted in inner.trim().lines() {
                line(out, indent, &format!("> {quoted}").trim_end().to_owned());
            }
            out.push('\n');
        }
        "media" | "mediaInline" => {
            line(out, indent, &inline_node(node));
            out.push('\n');
        }
        "rule" => {
            line(out, indent, "---");
            out.push('\n');
        }
        "table" => {
            table(node, out, indent);
            out.push('\n');
        }
        _ => {
            // Unknown block: keep whatever text it holds.
            let text = inline(node);
            if !text.trim().is_empty() {
                line(out, indent, &text);
                out.push('\n');
            }
            for child in children(node) {
                if matches!(
                    str_of(child, "type"),
                    "paragraph" | "bulletList" | "orderedList"
                ) {
                    block(child, out, indent, depth + 1);
                }
            }
        }
    }
}

fn line(out: &mut String, indent: &str, text: &str) {
    for part in text.split('\n') {
        out.push_str(indent);
        out.push_str(part);
        out.push('\n');
    }
}

fn list(node: &Value, out: &mut String, indent: &str, depth: usize) {
    let kind = str_of(node, "type");
    let start = node
        .get("attrs")
        .and_then(|a| a.get("order"))
        .and_then(Value::as_u64)
        .unwrap_or(1);
    for (index, item) in children(node).iter().enumerate() {
        let marker = match kind {
            "orderedList" => format!("{}. ", start + index as u64),
            "taskList" => {
                let done = item
                    .get("attrs")
                    .map(|a| str_of(a, "state") == "DONE")
                    .unwrap_or(false);
                if done { "- [x] " } else { "- [ ] " }.to_owned()
            }
            _ => "- ".to_owned(),
        };
        let pad = " ".repeat(marker.len());
        let mut first = true;
        if str_of(item, "type") == "taskItem" {
            // Task items hold inline nodes directly.
            let text: String = children(item)
                .iter()
                .filter(|c| !matches!(str_of(c, "type"), "bulletList" | "orderedList" | "taskList"))
                .map(inline_node)
                .collect();
            out.push_str(indent);
            out.push_str(&marker);
            out.push_str(text.trim());
            out.push('\n');
            first = false;
        }
        for child in children(item) {
            let kind = str_of(child, "type");
            if matches!(kind, "bulletList" | "orderedList" | "taskList") {
                list(child, out, &format!("{indent}{pad}"), depth + 1);
                continue;
            }
            let mut inner = String::new();
            block(child, &mut inner, "", depth + 1);
            for text in inner.trim_end().lines() {
                if first {
                    out.push_str(indent);
                    out.push_str(&marker);
                    first = false;
                } else {
                    out.push_str(indent);
                    out.push_str(&pad);
                }
                out.push_str(text);
                out.push('\n');
            }
        }
        if first {
            out.push_str(indent);
            out.push_str(marker.trim_end());
            out.push('\n');
        }
    }
}

fn table(node: &Value, out: &mut String, indent: &str) {
    let rows: Vec<Vec<String>> = children(node)
        .iter()
        .map(|row| {
            children(row)
                .iter()
                .map(|cell| {
                    let mut text = String::new();
                    for child in children(cell) {
                        block(child, &mut text, "", 1);
                    }
                    text.trim().replace('\n', " ").replace('|', "\\|")
                })
                .collect()
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return;
    }
    for (index, row) in rows.iter().enumerate() {
        let mut cells = row.clone();
        cells.resize(width, String::new());
        line(out, indent, &format!("| {} |", cells.join(" | ")));
        if index == 0 {
            line(
                out,
                indent,
                &format!("|{}|", vec![" --- "; width].join("|")),
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Markdown -> ADF

/// Build an ADF document from Markdown text.
#[must_use]
pub fn text_to_adf(markdown: &str) -> Value {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut content = parse_blocks(&lines, 0);
    if content.is_empty() {
        content.push(json!({"type": "paragraph"}));
    }
    json!({"type": "doc", "version": 1, "content": content})
}

fn parse_blocks(lines: &[&str], depth: usize) -> Vec<Value> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim_end();
        if trimmed.trim().is_empty() {
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed.trim_start().strip_prefix("```") {
            let language = rest.trim();
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            i += 1;
            let mut node = json!({"type": "codeBlock"});
            if !language.is_empty() {
                node["attrs"] = json!({"language": language});
            }
            let text = code.join("\n");
            if !text.is_empty() {
                node["content"] = json!([{"type": "text", "text": text}]);
            }
            out.push(node);
            continue;
        }
        let stripped = trimmed.trim_start();
        if is_rule(stripped) {
            out.push(json!({"type": "rule"}));
            i += 1;
            continue;
        }
        if let Some((level, text)) = heading(stripped) {
            out.push(json!({"type": "heading", "attrs": {"level": level}, "content": inline_nodes(text)}));
            i += 1;
            continue;
        }
        if stripped.starts_with('>') && depth < MAX_DEPTH {
            let mut quoted = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let text = lines[i].trim_start().trim_start_matches('>');
                quoted.push(text.strip_prefix(' ').unwrap_or(text));
                i += 1;
            }
            out.push(json!({"type": "blockquote", "content": parse_blocks(&quoted, depth + 1)}));
            continue;
        }
        if list_marker(raw).is_some() && depth < MAX_DEPTH {
            let (node, used) = parse_list(&lines[i..], depth);
            out.push(node);
            i += used.max(1);
            continue;
        }
        // Paragraph: consecutive plain lines, joined with hard breaks.
        let mut parts: Vec<Value> = Vec::new();
        while i < lines.len() {
            let current = lines[i].trim_end();
            let head = current.trim_start();
            if !parts.is_empty()
                && (current.trim().is_empty()
                    || head.starts_with("```")
                    || heading(head).is_some()
                    || head.starts_with('>')
                    || list_marker(lines[i]).is_some()
                    || is_rule(head))
            {
                break;
            }
            if !parts.is_empty() {
                parts.push(json!({"type": "hardBreak"}));
            }
            parts.extend(inline_nodes(head));
            i += 1;
        }
        if !parts.is_empty() {
            out.push(json!({"type": "paragraph", "content": parts}));
        }
    }
    out
}

fn is_rule(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && (compact.chars().all(|c| c == '-')
            || compact.chars().all(|c| c == '*')
            || compact.chars().all(|c| c == '_'))
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
        Some((hashes, line[hashes..].trim()))
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Marker {
    Bullet,
    Ordered,
}

/// `(kind, indent width, content offset, task state)` of a list line.
fn list_marker(line: &str) -> Option<(Marker, usize, usize, Option<bool>)> {
    let indent = line.len() - line.trim_start().len();
    let body = &line[indent..];
    let (kind, rest_offset) = if let Some(rest) = body
        .strip_prefix("- ")
        .or_else(|| body.strip_prefix("* "))
        .or_else(|| body.strip_prefix("+ "))
    {
        (Marker::Bullet, body.len() - rest.len())
    } else {
        let digits = body.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 || digits > 9 || !body[digits..].starts_with(". ") {
            return None;
        }
        (Marker::Ordered, digits + 2)
    };
    let content = &body[rest_offset..];
    let task = if content.starts_with("[ ] ") {
        Some(false)
    } else if content.starts_with("[x] ") || content.starts_with("[X] ") {
        Some(true)
    } else {
        None
    };
    let extra = if task.is_some() { 4 } else { 0 };
    Some((kind, indent, indent + rest_offset + extra, task))
}

fn parse_list(lines: &[&str], depth: usize) -> (Value, usize) {
    let Some((kind, base_indent, _, first_task)) = list_marker(lines[0]) else {
        return (json!({"type": "paragraph"}), 1);
    };
    let task_list = first_task.is_some();
    let mut items: Vec<Value> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let Some((line_kind, indent, content_at, task)) = list_marker(lines[i]) else {
            break;
        };
        if indent != base_indent || line_kind != kind || task.is_some() != task_list {
            break;
        }
        let text = &lines[i][content_at.min(lines[i].len())..];
        i += 1;
        let mut nested: Vec<&str> = Vec::new();
        while i < lines.len() {
            let next = lines[i];
            if next.trim().is_empty() {
                break;
            }
            let next_indent = next.len() - next.trim_start().len();
            if next_indent > base_indent {
                nested.push(next);
                i += 1;
            } else {
                break;
            }
        }
        let mut content = Vec::new();
        if task_list {
            content.extend(inline_nodes(text.trim()));
        } else {
            content.push(json!({"type": "paragraph", "content": inline_nodes(text.trim())}));
        }
        if !nested.is_empty() && depth < MAX_DEPTH {
            // Re-indent relative so nested list markers keep their own structure.
            let min_indent = nested
                .iter()
                .map(|l| l.len() - l.trim_start().len())
                .min()
                .unwrap_or(0);
            let relative: Vec<&str> = nested
                .iter()
                .map(|l| &l[min_indent.min(l.len())..])
                .collect();
            content.extend(parse_blocks(&relative, depth + 1));
        }
        if task_list {
            items.push(json!({
                "type": "taskItem",
                "attrs": {"localId": format!("t{}", items.len()), "state": if task == Some(true) {"DONE"} else {"TODO"}},
                "content": content,
            }));
        } else {
            items.push(json!({"type": "listItem", "content": content}));
        }
    }
    let node = if task_list {
        json!({"type": "taskList", "attrs": {"localId": "tl"}, "content": items})
    } else if kind == Marker::Ordered {
        json!({"type": "orderedList", "content": items})
    } else {
        json!({"type": "bulletList", "content": items})
    };
    (node, i)
}

fn text_node(text: &str, marks: &[Value]) -> Value {
    let mut node = json!({"type": "text", "text": text});
    if !marks.is_empty() {
        node["marks"] = Value::Array(marks.to_vec());
    }
    node
}

fn inline_nodes(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    parse_inline(text, &[], &mut out, 0);
    out
}

fn find_close(text: &str, delim: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = text[from..].find(delim) {
        let at = from + at;
        if at > 0 {
            return Some(at);
        }
        from = at + delim.len();
    }
    None
}

fn parse_inline(text: &str, marks: &[Value], out: &mut Vec<Value>, depth: usize) {
    let mut buffer = String::new();
    let flush = |buffer: &mut String, out: &mut Vec<Value>| {
        if !buffer.is_empty() {
            out.push(text_node(buffer, marks));
            buffer.clear();
        }
    };
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        if depth < 4 {
            if let Some(inner) = rest.strip_prefix("**")
                && let Some(end) = find_close(inner, "**")
            {
                flush(&mut buffer, out);
                let mut next = marks.to_vec();
                next.push(json!({"type": "strong"}));
                parse_inline(&inner[..end], &next, out, depth + 1);
                rest = &inner[end + 2..];
                continue;
            }
            if let Some(inner) = rest.strip_prefix("~~")
                && let Some(end) = find_close(inner, "~~")
            {
                flush(&mut buffer, out);
                let mut next = marks.to_vec();
                next.push(json!({"type": "strike"}));
                parse_inline(&inner[..end], &next, out, depth + 1);
                rest = &inner[end + 2..];
                continue;
            }
            if let Some(inner) = rest.strip_prefix('`')
                && let Some(end) = inner.find('`')
                && end > 0
            {
                flush(&mut buffer, out);
                let mut next = marks.to_vec();
                next.push(json!({"type": "code"}));
                out.push(text_node(&inner[..end], &next));
                rest = &inner[end + 1..];
                continue;
            }
            if (ch == '*' || ch == '_')
                && let Some(inner) = rest.strip_prefix(ch)
                && !inner.starts_with(ch)
                && !inner.starts_with(' ')
                && let Some(end) = find_close(inner, &ch.to_string())
                && !inner[..end].ends_with(' ')
            {
                flush(&mut buffer, out);
                let mut next = marks.to_vec();
                next.push(json!({"type": "em"}));
                parse_inline(&inner[..end], &next, out, depth + 1);
                rest = &inner[end + 1..];
                continue;
            }
            if ch == '['
                && let Some(close) = rest.find("](")
                && let Some(end) = rest[close + 2..].find(')')
            {
                let label = &rest[1..close];
                let href = &rest[close + 2..close + 2 + end];
                if !label.contains('[')
                    && (href.starts_with("http://") || href.starts_with("https://"))
                {
                    flush(&mut buffer, out);
                    let mut next = marks.to_vec();
                    next.push(json!({"type": "link", "attrs": {"href": href}}));
                    parse_inline(label, &next, out, depth + 1);
                    rest = &rest[close + 3 + end..];
                    continue;
                }
            }
        }
        buffer.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    flush(&mut buffer, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample document from Atlassian's ADF reference (heading, formatted paragraph, lists).
    fn reference_doc() -> Value {
        json!({"version":1,"type":"doc","content":[
          {"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"Release plan"}]},
          {"type":"paragraph","content":[
            {"type":"text","text":"Ship "},
            {"type":"text","text":"carefully","marks":[{"type":"strong"}]},
            {"type":"text","text":" — see "},
            {"type":"text","text":"the guide","marks":[{"type":"link","attrs":{"href":"https://example.invalid/guide"}}]},
            {"type":"text","text":" and "},
            {"type":"mention","attrs":{"id":"1","text":"@ada"}}]},
          {"type":"bulletList","content":[
            {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"one"}]},
              {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"nested"}]}]}]}]},
            {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"two"}]}]}]},
          {"type":"orderedList","attrs":{"order":3},"content":[
            {"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"third"}]}]}]},
          {"type":"codeBlock","attrs":{"language":"rust"},"content":[{"type":"text","text":"fn main() {}\nlet x = 1;"}]},
          {"type":"blockquote","content":[{"type":"paragraph","content":[{"type":"text","text":"quoted"}]}]},
          {"type":"rule"},
          {"type":"taskList","attrs":{"localId":"a"},"content":[
            {"type":"taskItem","attrs":{"localId":"b","state":"DONE"},"content":[{"type":"text","text":"done"}]},
            {"type":"taskItem","attrs":{"localId":"c","state":"TODO"},"content":[{"type":"text","text":"todo"}]}]},
          {"type":"table","content":[
            {"type":"tableRow","content":[{"type":"tableHeader","content":[{"type":"paragraph","content":[{"type":"text","text":"A"}]}]},{"type":"tableHeader","content":[{"type":"paragraph","content":[{"type":"text","text":"B"}]}]}]},
            {"type":"tableRow","content":[{"type":"tableCell","content":[{"type":"paragraph","content":[{"type":"text","text":"1"}]}]},{"type":"tableCell","content":[{"type":"paragraph","content":[{"type":"text","text":"2"}]}]}]}]},
          {"type":"panel","attrs":{"panelType":"warning"},"content":[{"type":"paragraph","content":[{"type":"text","text":"careful"}]}]},
          {"type":"mediaSingle","content":[{"type":"media","attrs":{"type":"file","id":"x","collection":"c","alt":"diagram.png"}}]}
        ]})
    }

    #[test]
    fn reads_every_node_kind_into_markdown() {
        let text = adf_to_text(&reference_doc());
        let expected = "\
## Release plan

Ship **carefully** — see [the guide](https://example.invalid/guide) and @ada

- one
  - nested
- two

3. third

```rust
fn main() {}
let x = 1;
```

> quoted

---

- [x] done
- [ ] todo

| A | B |
| --- | --- |
| 1 | 2 |

> **WARNING**
> careful

[attachment: diagram.png]";
        assert_eq!(text, expected);
    }

    #[test]
    fn unknown_nodes_keep_their_text() {
        let doc = json!({"type":"doc","content":[{"type":"futureWidget","content":[{"type":"text","text":"still readable"}]}]});
        assert_eq!(adf_to_text(&doc), "still readable");
        assert_eq!(adf_to_text(&Value::Null), "");
    }

    #[test]
    fn writes_paragraphs_headings_marks_and_links() {
        let doc = text_to_adf(
            "# Title\n\nSome **bold**, *italic*, `code` and [a link](https://x.test/a).\nSecond line",
        );
        let content = doc["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "heading");
        assert_eq!(content[0]["attrs"]["level"], 1);
        let para = content[1]["content"].as_array().unwrap();
        let marks = |index: usize| {
            para[index]["marks"][0]["type"]
                .as_str()
                .unwrap_or("")
                .to_owned()
        };
        assert_eq!(para[1]["text"], "bold");
        assert_eq!(marks(1), "strong");
        assert_eq!(marks(3), "em");
        assert_eq!(marks(5), "code");
        assert_eq!(para[7]["marks"][0]["attrs"]["href"], "https://x.test/a");
        assert!(para.iter().any(|n| n["type"] == "hardBreak"));
    }

    #[test]
    fn writes_lists_code_quotes_and_rules() {
        let md = "- a\n  - b\n- c\n\n1. one\n2. two\n\n- [x] done\n- [ ] todo\n\n```py\nprint(1)\n```\n\n> quote\n\n---";
        let doc = text_to_adf(md);
        let content = doc["content"].as_array().unwrap();
        let kinds: Vec<&str> = content
            .iter()
            .map(|n| n["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "bulletList",
                "orderedList",
                "taskList",
                "codeBlock",
                "blockquote",
                "rule"
            ]
        );
        assert_eq!(content[0]["content"].as_array().unwrap().len(), 2);
        assert_eq!(content[0]["content"][0]["content"][1]["type"], "bulletList");
        assert_eq!(content[2]["content"][0]["attrs"]["state"], "DONE");
        assert_eq!(content[3]["attrs"]["language"], "py");
    }

    #[test]
    fn markdown_round_trips_through_adf() {
        let md = "## Plan\n\nShip **it** with `care`.\n\n- one\n  - nested\n- two\n\n1. first\n2. second\n\n```rust\nfn x() {}\n```\n\n> note\n\n---\n\n- [x] done\n- [ ] todo";
        assert_eq!(adf_to_text(&text_to_adf(md)), md);
    }

    #[test]
    fn empty_input_is_a_valid_empty_document() {
        let doc = text_to_adf("");
        assert_eq!(doc["type"], "doc");
        assert_eq!(doc["version"], 1);
        assert_eq!(doc["content"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn deep_nesting_is_bounded() {
        let mut node = json!({"type":"paragraph","content":[{"type":"text","text":"leaf"}]});
        for _ in 0..200 {
            node = json!({"type":"blockquote","content":[node]});
        }
        let _ = adf_to_text(&json!({"type":"doc","content":[node]}));
        let deep = format!("{}x", "> ".repeat(200));
        let _ = text_to_adf(&deep);
    }
}
