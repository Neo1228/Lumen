//! The declarative native UI tree: plain data that Lumen draws with its own controls. A plugin
//! describes a panel or page as nested nodes; it never supplies markup, scripts, styles or images,
//! so nothing needs a web view and nothing can reach outside the tree.

use super::fields::{
    Obj, Res, body, display, field, index, kind, object, only_keys, opt_array, opt_bool, opt_enum,
    opt_f64, opt_str, req_ident, req_str,
};
use serde_json::Value;

pub const MAX_NODES: usize = 1000;
pub const MAX_DEPTH: usize = 12;
pub const MAX_TREE_BYTES: usize = 256 * 1024;
pub const MAX_TEXT_CHARS: usize = 4096;
pub const MAX_LABEL_CHARS: usize = 256;
pub const MAX_LIST_ITEMS: usize = 500;
pub const MAX_TABLE_COLUMNS: usize = 16;
pub const MAX_TABLE_ROWS: usize = 500;
pub const MAX_FORM_FIELDS: usize = 32;
pub const MAX_OPTIONS: usize = 100;
pub const MAX_KEY_VALUES: usize = 100;
pub const MAX_CODE_CHARS: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
    Muted,
}

impl Tone {
    const NAMES: [&'static str; 6] = ["neutral", "accent", "success", "warning", "danger", "muted"];

    fn parse(text: Option<String>) -> Self {
        match text.as_deref() {
            Some("accent") => Self::Accent,
            Some("success") => Self::Success,
            Some("warning") => Self::Warning,
            Some("danger") => Self::Danger,
            Some("muted") => Self::Muted,
            _ => Self::Neutral,
        }
    }

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Column,
    Row,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Secondary,
    Primary,
    Ghost,
    Danger,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: Option<String>,
    pub tone: Tone,
    /// Command run (with the item id as its argument) when the row is pressed.
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub key: String,
    pub title: String,
    pub right: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    Text { multiline: bool },
    Number,
    Checkbox,
    Select(Vec<(String, String)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormField {
    pub key: String,
    pub label: String,
    pub kind: FieldKind,
    pub default: Option<Value>,
    pub required: bool,
    pub placeholder: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiNode {
    Stack {
        direction: Direction,
        gap: u8,
        children: Vec<UiNode>,
    },
    Text {
        text: String,
        tone: Tone,
        bold: bool,
        mono: bool,
    },
    Heading {
        text: String,
        level: u8,
    },
    Badge {
        text: String,
        tone: Tone,
    },
    Button {
        label: String,
        command: String,
        variant: ButtonVariant,
        disabled: bool,
    },
    List {
        items: Vec<ListItem>,
        empty: String,
    },
    Table {
        columns: Vec<Column>,
        rows: Vec<Vec<String>>,
        empty: String,
    },
    KeyValue {
        items: Vec<(String, String)>,
    },
    Form {
        fields: Vec<FormField>,
        submit_label: String,
        command: String,
    },
    Progress {
        value: f64,
        label: String,
    },
    Code {
        text: String,
    },
    Divider,
}

impl UiNode {
    /// Every command id this subtree can invoke.
    pub fn commands(&self, out: &mut Vec<String>) {
        match self {
            Self::Stack { children, .. } => children.iter().for_each(|child| child.commands(out)),
            Self::Button { command, .. } | Self::Form { command, .. } => out.push(command.clone()),
            Self::List { items, .. } => {
                out.extend(items.iter().filter_map(|item| item.command.clone()))
            }
            _ => {}
        }
    }
}

/// Counts nodes and approximate serialised size while parsing.
struct Budget {
    nodes: usize,
    bytes: usize,
}

impl Budget {
    fn spend(&mut self, bytes: usize, at: &str) -> Res<()> {
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > MAX_TREE_BYTES {
            return Err(format!(
                "{at}: the UI tree is larger than {} KiB",
                MAX_TREE_BYTES / 1024
            ));
        }
        Ok(())
    }
}

/// Parse and validate a UI tree.
pub fn parse_tree(value: &Value, at: &str) -> Res<UiNode> {
    let mut budget = Budget { nodes: 0, bytes: 0 };
    node(value, at, 1, &mut budget)
}

fn node(value: &Value, at: &str, depth: usize, budget: &mut Budget) -> Res<UiNode> {
    budget.nodes += 1;
    if budget.nodes > MAX_NODES {
        return Err(format!("{at}: more than {MAX_NODES} nodes in the UI tree"));
    }
    if depth > MAX_DEPTH {
        return Err(format!("{at}: nested deeper than {MAX_DEPTH} levels"));
    }
    let obj = object(value, at)?;
    budget.spend(32 + value.to_string().len().min(64), at)?;
    let ty = req_str(obj, "type", at, 32)?;
    match ty.as_str() {
        "stack" => stack(obj, at, depth, budget),
        "text" => {
            only_keys(obj, &["type", "text", "tone", "bold", "mono"], at)?;
            Ok(UiNode::Text {
                text: text_prop(obj, "text", at, MAX_TEXT_CHARS, budget)?,
                tone: tone(obj, at)?,
                bold: opt_bool(obj, "bold", at)?.unwrap_or(false),
                mono: opt_bool(obj, "mono", at)?.unwrap_or(false),
            })
        }
        "heading" => {
            only_keys(obj, &["type", "text", "level"], at)?;
            let level = opt_f64(obj, "level", at)?.unwrap_or(2.0);
            if !(1.0..=3.0).contains(&level) || level.fract() != 0.0 {
                return Err(format!("{}: must be 1, 2 or 3", field(at, "level")));
            }
            Ok(UiNode::Heading {
                text: text_prop(obj, "text", at, MAX_LABEL_CHARS, budget)?,
                level: level as u8,
            })
        }
        "badge" => {
            only_keys(obj, &["type", "text", "tone"], at)?;
            Ok(UiNode::Badge {
                text: text_prop(obj, "text", at, 64, budget)?,
                tone: tone(obj, at)?,
            })
        }
        "button" => {
            only_keys(
                obj,
                &["type", "label", "command", "variant", "disabled"],
                at,
            )?;
            let variant = match opt_enum(
                obj,
                "variant",
                at,
                &["primary", "secondary", "ghost", "danger"],
            )?
            .as_deref()
            {
                Some("primary") => ButtonVariant::Primary,
                Some("ghost") => ButtonVariant::Ghost,
                Some("danger") => ButtonVariant::Danger,
                _ => ButtonVariant::Secondary,
            };
            Ok(UiNode::Button {
                label: text_prop(obj, "label", at, MAX_LABEL_CHARS, budget)?,
                command: req_ident(obj, "command", at)?,
                variant,
                disabled: opt_bool(obj, "disabled", at)?.unwrap_or(false),
            })
        }
        "list" => list(obj, at, budget),
        "table" => table(obj, at, budget),
        "keyValue" => {
            only_keys(obj, &["type", "items"], at)?;
            let mut items = Vec::new();
            for (i, item) in opt_array(obj, "items", at, MAX_KEY_VALUES)?
                .iter()
                .enumerate()
            {
                let item_at = index(&field(at, "items"), i);
                let item_obj = object(item, &item_at)?;
                only_keys(item_obj, &["label", "value"], &item_at)?;
                let label = req_str(item_obj, "label", &item_at, MAX_LABEL_CHARS)?;
                let value =
                    opt_str(item_obj, "value", &item_at, MAX_TEXT_CHARS)?.unwrap_or_default();
                budget.spend(label.len() + value.len() + 8, &item_at)?;
                items.push((label, value));
            }
            Ok(UiNode::KeyValue { items })
        }
        "form" => form(obj, at, budget),
        "progress" => {
            only_keys(obj, &["type", "value", "label"], at)?;
            let value = opt_f64(obj, "value", at)?
                .ok_or_else(|| format!("{}: required", field(at, "value")))?;
            if !(0.0..=1.0).contains(&value) {
                return Err(format!("{}: must be between 0 and 1", field(at, "value")));
            }
            Ok(UiNode::Progress {
                value,
                label: opt_str(obj, "label", at, MAX_LABEL_CHARS)?.unwrap_or_default(),
            })
        }
        "code" => {
            only_keys(obj, &["type", "text"], at)?;
            let text = match obj.get("text") {
                Some(Value::String(text)) => body(text, MAX_CODE_CHARS, &field(at, "text"))?,
                Some(other) => {
                    return Err(format!(
                        "{}: expected a string, found {}",
                        field(at, "text"),
                        kind(other)
                    ));
                }
                None => return Err(format!("{}: required", field(at, "text"))),
            };
            budget.spend(text.len(), at)?;
            Ok(UiNode::Code { text })
        }
        "divider" => {
            only_keys(obj, &["type"], at)?;
            Ok(UiNode::Divider)
        }
        other => Err(format!(
            "{}: unknown node type \"{other}\" (stack, text, heading, badge, button, list, table, keyValue, form, progress, code, divider)",
            field(at, "type")
        )),
    }
}

fn text_prop(obj: &Obj, key: &str, at: &str, max: usize, budget: &mut Budget) -> Res<String> {
    let path = field(at, key);
    let text = match obj.get(key) {
        Some(Value::String(text)) => display(text, max, &path)?,
        Some(other) => return Err(format!("{path}: expected a string, found {}", kind(other))),
        None => return Err(format!("{path}: required")),
    };
    budget.spend(text.len(), &path)?;
    Ok(text)
}

fn tone(obj: &Obj, at: &str) -> Res<Tone> {
    Ok(Tone::parse(opt_enum(obj, "tone", at, &Tone::NAMES)?))
}

fn stack(obj: &Obj, at: &str, depth: usize, budget: &mut Budget) -> Res<UiNode> {
    only_keys(obj, &["type", "direction", "gap", "children"], at)?;
    let direction = match opt_enum(obj, "direction", at, &["column", "row"])?.as_deref() {
        Some("row") => Direction::Row,
        _ => Direction::Column,
    };
    let gap = match opt_enum(obj, "gap", at, &["none", "sm", "md", "lg"])?.as_deref() {
        Some("none") => 0,
        Some("sm") => 1,
        Some("lg") => 3,
        _ => 2,
    };
    let mut children = Vec::new();
    for (i, child) in opt_array(obj, "children", at, MAX_NODES)?
        .iter()
        .enumerate()
    {
        children.push(node(
            child,
            &index(&field(at, "children"), i),
            depth + 1,
            budget,
        )?);
    }
    Ok(UiNode::Stack {
        direction,
        gap,
        children,
    })
}

fn list(obj: &Obj, at: &str, budget: &mut Budget) -> Res<UiNode> {
    only_keys(obj, &["type", "items", "empty"], at)?;
    let mut items: Vec<ListItem> = Vec::new();
    for (i, item) in opt_array(obj, "items", at, MAX_LIST_ITEMS)?
        .iter()
        .enumerate()
    {
        let item_at = index(&field(at, "items"), i);
        let item_obj = object(item, &item_at)?;
        only_keys(
            item_obj,
            &["id", "title", "subtitle", "badge", "tone", "command"],
            &item_at,
        )?;
        let id = req_str(item_obj, "id", &item_at, 128)?;
        if items.iter().any(|existing| existing.id == id) {
            return Err(format!(
                "{}: the id \"{id}\" appears twice",
                field(&item_at, "id")
            ));
        }
        let parsed = ListItem {
            title: req_str(item_obj, "title", &item_at, MAX_LABEL_CHARS)?,
            subtitle: opt_str(item_obj, "subtitle", &item_at, MAX_LABEL_CHARS)?.unwrap_or_default(),
            badge: opt_str(item_obj, "badge", &item_at, 64)?,
            tone: tone(item_obj, &item_at)?,
            command: item_obj
                .get("command")
                .map(|_| req_ident(item_obj, "command", &item_at))
                .transpose()?,
            id,
        };
        budget.spend(
            parsed.id.len() + parsed.title.len() + parsed.subtitle.len() + 16,
            &item_at,
        )?;
        items.push(parsed);
    }
    Ok(UiNode::List {
        items,
        empty: opt_str(obj, "empty", at, MAX_LABEL_CHARS)?.unwrap_or_default(),
    })
}

fn table(obj: &Obj, at: &str, budget: &mut Budget) -> Res<UiNode> {
    only_keys(obj, &["type", "columns", "rows", "empty"], at)?;
    let mut columns: Vec<Column> = Vec::new();
    for (i, col) in opt_array(obj, "columns", at, MAX_TABLE_COLUMNS)?
        .iter()
        .enumerate()
    {
        let col_at = index(&field(at, "columns"), i);
        let col_obj = object(col, &col_at)?;
        only_keys(col_obj, &["key", "title", "align"], &col_at)?;
        let key = req_str(col_obj, "key", &col_at, 64)?;
        if columns.iter().any(|existing| existing.key == key) {
            return Err(format!(
                "{}: the key \"{key}\" appears twice",
                field(&col_at, "key")
            ));
        }
        columns.push(Column {
            title: req_str(col_obj, "title", &col_at, MAX_LABEL_CHARS)?,
            right: opt_enum(col_obj, "align", &col_at, &["left", "right"])?.as_deref()
                == Some("right"),
            key,
        });
    }
    if columns.is_empty() {
        return Err(format!(
            "{}: at least one column is required",
            field(at, "columns")
        ));
    }
    let mut rows = Vec::new();
    for (i, row) in opt_array(obj, "rows", at, MAX_TABLE_ROWS)?
        .iter()
        .enumerate()
    {
        let row_at = index(&field(at, "rows"), i);
        let row_obj = object(row, &row_at)?;
        if let Some(unknown) = row_obj
            .keys()
            .find(|key| !columns.iter().any(|col| &col.key == *key))
        {
            return Err(format!(
                "{}: \"{unknown}\" is not a column key",
                field(&row_at, unknown)
            ));
        }
        let mut cells = Vec::with_capacity(columns.len());
        for col in &columns {
            let cell = match row_obj.get(&col.key) {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(text)) => {
                    display(text, MAX_LABEL_CHARS, &field(&row_at, &col.key))?
                }
                Some(Value::Number(number)) => number.to_string(),
                Some(Value::Bool(flag)) => flag.to_string(),
                Some(other) => {
                    return Err(format!(
                        "{}: expected text, found {}",
                        field(&row_at, &col.key),
                        kind(other)
                    ));
                }
            };
            budget.spend(cell.len() + 4, &row_at)?;
            cells.push(cell);
        }
        rows.push(cells);
    }
    Ok(UiNode::Table {
        columns,
        rows,
        empty: opt_str(obj, "empty", at, MAX_LABEL_CHARS)?.unwrap_or_default(),
    })
}

fn form(obj: &Obj, at: &str, budget: &mut Budget) -> Res<UiNode> {
    only_keys(obj, &["type", "fields", "submitLabel", "command"], at)?;
    let mut fields: Vec<FormField> = Vec::new();
    for (i, item) in opt_array(obj, "fields", at, MAX_FORM_FIELDS)?
        .iter()
        .enumerate()
    {
        let f_at = index(&field(at, "fields"), i);
        let f_obj = object(item, &f_at)?;
        only_keys(
            f_obj,
            &[
                "key",
                "label",
                "type",
                "default",
                "required",
                "placeholder",
                "options",
                "multiline",
            ],
            &f_at,
        )?;
        let key = req_ident(f_obj, "key", &f_at)?;
        if fields.iter().any(|existing| existing.key == key) {
            return Err(format!(
                "{}: the key \"{key}\" appears twice",
                field(&f_at, "key")
            ));
        }
        let ty = opt_enum(
            f_obj,
            "type",
            &f_at,
            &["text", "number", "checkbox", "select"],
        )?
        .unwrap_or_else(|| "text".into());
        let kind = match ty.as_str() {
            "number" => FieldKind::Number,
            "checkbox" => FieldKind::Checkbox,
            "select" => FieldKind::Select(options(f_obj, &f_at)?),
            _ => FieldKind::Text {
                multiline: opt_bool(f_obj, "multiline", &f_at)?.unwrap_or(false),
            },
        };
        let default = f_obj
            .get("default")
            .cloned()
            .filter(|value| !value.is_null());
        if let Some(default) = &default {
            let fits = match &kind {
                FieldKind::Text { .. } => default.is_string(),
                FieldKind::Number => default.is_number(),
                FieldKind::Checkbox => default.is_boolean(),
                FieldKind::Select(options) => default
                    .as_str()
                    .is_some_and(|d| options.iter().any(|(value, _)| value == d)),
            };
            if !fits {
                return Err(format!(
                    "{}: does not match the field type",
                    field(&f_at, "default")
                ));
            }
        }
        budget.spend(64, &f_at)?;
        fields.push(FormField {
            label: req_str(f_obj, "label", &f_at, MAX_LABEL_CHARS)?,
            required: opt_bool(f_obj, "required", &f_at)?.unwrap_or(false),
            placeholder: opt_str(f_obj, "placeholder", &f_at, MAX_LABEL_CHARS)?.unwrap_or_default(),
            kind,
            default,
            key,
        });
    }
    if fields.is_empty() {
        return Err(format!(
            "{}: at least one field is required",
            field(at, "fields")
        ));
    }
    Ok(UiNode::Form {
        fields,
        submit_label: opt_str(obj, "submitLabel", at, 64)?.unwrap_or_else(|| "Submit".into()),
        command: req_ident(obj, "command", at)?,
    })
}

fn options(obj: &Obj, at: &str) -> Res<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (i, option) in opt_array(obj, "options", at, MAX_OPTIONS)?
        .iter()
        .enumerate()
    {
        let o_at = index(&field(at, "options"), i);
        let o_obj = object(option, &o_at)?;
        only_keys(o_obj, &["value", "label"], &o_at)?;
        let value = req_str(o_obj, "value", &o_at, 128)?;
        if out.iter().any(|(existing, _)| *existing == value) {
            return Err(format!(
                "{}: the value \"{value}\" appears twice",
                field(&o_at, "value")
            ));
        }
        let label =
            opt_str(o_obj, "label", &o_at, MAX_LABEL_CHARS)?.unwrap_or_else(|| value.clone());
        out.push((value, label));
    }
    if out.is_empty() {
        return Err(format!(
            "{}: a select needs at least one option",
            field(at, "options")
        ));
    }
    Ok(out)
}

/// Validate form values a user submitted against the form's fields; returns the cleaned object.
pub fn check_submission(
    fields: &[FormField],
    values: &serde_json::Map<String, Value>,
) -> Res<serde_json::Map<String, Value>> {
    let mut out = serde_json::Map::new();
    for form_field in fields {
        let value = values.get(&form_field.key).or(form_field.default.as_ref());
        let value = match (value, &form_field.kind) {
            (None | Some(Value::Null), _) if form_field.required => {
                return Err(format!("{}: required", form_field.key));
            }
            (None | Some(Value::Null), FieldKind::Checkbox) => Value::Bool(false),
            (None | Some(Value::Null), _) => continue,
            (Some(Value::String(text)), FieldKind::Text { .. }) => {
                if text.is_empty() && form_field.required {
                    return Err(format!("{}: required", form_field.key));
                }
                Value::String(body(text, MAX_TEXT_CHARS, &form_field.key)?)
            }
            (Some(Value::Number(number)), FieldKind::Number) => Value::Number(number.clone()),
            (Some(Value::Bool(flag)), FieldKind::Checkbox) => Value::Bool(*flag),
            (Some(Value::String(text)), FieldKind::Select(options))
                if options.iter().any(|(v, _)| v == text) =>
            {
                Value::String(text.clone())
            }
            (Some(_), _) => return Err(format!("{}: wrong type or value", form_field.key)),
        };
        out.insert(form_field.key.clone(), value);
    }
    if let Some(unknown) = values
        .keys()
        .find(|key| !fields.iter().any(|f| &f.key == *key))
    {
        return Err(format!("{unknown}: not a field of this form"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: Value) -> Res<UiNode> {
        parse_tree(&value, "tree")
    }

    #[test]
    fn full_tree_parses() {
        let tree = parse(json!({
            "type": "stack", "gap": "md", "children": [
                {"type": "heading", "text": "Build", "level": 1},
                {"type": "text", "text": "ok", "tone": "success", "bold": true},
                {"type": "badge", "text": "main", "tone": "accent"},
                {"type": "button", "label": "Run", "command": "run", "variant": "primary"},
                {"type": "list", "items": [{"id": "a", "title": "A", "command": "open"}], "empty": "none"},
                {"type": "table", "columns": [{"key": "n", "title": "N", "align": "right"}], "rows": [{"n": 3}]},
                {"type": "keyValue", "items": [{"label": "k", "value": "v"}]},
                {"type": "form", "command": "save", "fields": [
                    {"key": "name", "label": "Name", "required": true},
                    {"key": "mode", "label": "Mode", "type": "select", "options": [{"value": "a"}, {"value": "b", "label": "B"}], "default": "a"}
                ]},
                {"type": "progress", "value": 0.5},
                {"type": "code", "text": "x\ny"},
                {"type": "divider"}
            ]
        }));
        let Ok(tree) = tree else { panic!("{tree:?}") };
        let mut commands = Vec::new();
        tree.commands(&mut commands);
        assert_eq!(commands, ["run", "open", "save"]);
    }

    #[test]
    fn invalid_trees_name_the_path() {
        let cases = [
            (json!({"type": "html"}), "tree.type"),
            (json!({"type": "text"}), "tree.text: required"),
            (
                json!({"type": "text", "text": "x", "style": "color:red"}),
                "tree.style: unknown field",
            ),
            (
                json!({"type": "text", "text": "a\u{202e}b"}),
                "direction-override",
            ),
            (
                json!({"type": "button", "label": "x", "command": "Bad Id"}),
                "tree.command",
            ),
            (json!({"type": "progress", "value": 3}), "between 0 and 1"),
            (
                json!({"type": "table", "columns": [], "rows": []}),
                "at least one column",
            ),
            (
                json!({"type": "table", "columns": [{"key": "a", "title": "A"}], "rows": [{"b": 1}]}),
                "not a column key",
            ),
            (
                json!({"type": "list", "items": [{"id": "a", "title": "A"}, {"id": "a", "title": "B"}]}),
                "appears twice",
            ),
            (
                json!({"type": "form", "command": "x", "fields": [{"key": "a", "label": "A", "type": "select"}]}),
                "at least one option",
            ),
            (
                json!({"type": "heading", "text": "x", "level": 9}),
                "must be 1, 2 or 3",
            ),
        ];
        for (value, expect) in cases {
            let err = parse(value.clone()).err().unwrap_or_default();
            assert!(err.contains(expect), "{value}: {err}");
        }
    }

    #[test]
    fn limits_are_enforced() {
        let mut deep = json!({"type": "divider"});
        for _ in 0..MAX_DEPTH {
            deep = json!({"type": "stack", "children": [deep]});
        }
        assert!(
            parse(deep)
                .err()
                .unwrap_or_default()
                .contains("nested deeper")
        );
        let wide =
            json!({"type": "stack", "children": vec![json!({"type": "divider"}); MAX_NODES]});
        assert!(parse(wide).err().unwrap_or_default().contains("more than"));
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        assert!(parse(json!({"type": "text", "text": long})).is_err());
    }

    #[test]
    fn submissions_are_checked() {
        let Ok(UiNode::Form { fields, .. }) =
            parse(json!({"type": "form", "command": "s", "fields": [
                {"key": "name", "label": "N", "required": true},
                {"key": "on", "label": "O", "type": "checkbox"},
                {"key": "n", "label": "Count", "type": "number"},
            ]}))
        else {
            panic!("form");
        };
        let ok = json!({"name": "x", "n": 4});
        let cleaned = check_submission(&fields, ok.as_object().unwrap_or(&Default::default()));
        assert_eq!(cleaned.map(|m| m.len()), Ok(3));
        for bad in [
            json!({}),
            json!({"name": 1}),
            json!({"name": "x", "extra": 1}),
            json!({"name": "x", "n": "4"}),
        ] {
            assert!(
                check_submission(&fields, bad.as_object().unwrap_or(&Default::default())).is_err(),
                "{bad}"
            );
        }
    }
}
