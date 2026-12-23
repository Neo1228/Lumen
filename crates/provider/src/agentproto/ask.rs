//! Question mapping between the agent protocols and Lumen's [`AgentQuestion`] cards.

use serde_json::{Map, Value, json};

use crate::types::{AgentQuestion, QuestionAnswer, QuestionOption};

/// Most questions one card shows; extra ones are dropped (agents send 1 to 4).
const MAX_QUESTIONS: usize = 12;
/// Most options per question.
const MAX_OPTIONS: usize = 24;

fn text(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The transcript row left behind once questions were answered ("Asked: 2 questions").
pub(crate) fn receipt(
    questions: &[AgentQuestion],
    answers: &[QuestionAnswer],
) -> crate::types::ToolActivity {
    let mut lines = Vec::new();
    for (index, question) in questions.iter().enumerate() {
        let given = answers
            .iter()
            .find(|a| a.id == question.id)
            .map(|a| a.answers.join(", "))
            .unwrap_or_default();
        let shown = if question.secret && !given.is_empty() {
            "••••".to_string()
        } else if given.is_empty() {
            "(no answer)".to_string()
        } else {
            given
        };
        lines.push(format!("{}. {} → {}", index + 1, question.question, shown));
    }
    let count = questions.len();
    crate::types::ToolActivity {
        id: String::new(),
        parent: String::new(),
        name: "ask_user".to_string(),
        detail: format!("{count} question{}", if count == 1 { "" } else { "s" }),
        status: lumen_common::ToolStatus::Done,
        result: lines.join("\n"),
    }
}

/// Receipt of a plan review: approved, or sent back with the user's feedback.
pub(crate) fn plan_receipt(approved: bool, feedback: Option<&str>) -> crate::types::ToolActivity {
    crate::types::ToolActivity {
        id: String::new(),
        parent: String::new(),
        name: "plan".to_string(),
        detail: if approved {
            "Plan approved"
        } else {
            "Plan sent back"
        }
        .to_string(),
        status: lumen_common::ToolStatus::Done,
        result: feedback.unwrap_or_default().to_string(),
    }
}

/// Claude `AskUserQuestion` tool input: `{questions:[{question, header, options:[{label,
/// description, preview?}], multiSelect}]}`. Claude always offers an "Other" free-text answer.
pub(crate) fn questions_from_claude(input: &Value) -> Vec<AgentQuestion> {
    let Some(items) = input.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .take(MAX_QUESTIONS)
        .enumerate()
        .map(|(index, item)| AgentQuestion {
            id: format!("q{index}"),
            header: text(item.get("header")),
            question: text(item.get("question")),
            options: item
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .take(MAX_OPTIONS)
                        .map(|option| QuestionOption {
                            label: text(option.get("label")),
                            description: text(option.get("description")),
                            preview: option
                                .get("preview")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            multi_select: item
                .get("multiSelect")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            allow_other: true,
            secret: false,
        })
        .collect()
}

/// The `updatedInput` that answers a Claude `AskUserQuestion`: the original `questions` plus
/// `answers` keyed by question text (multi-select joined with ", ").
pub(crate) fn claude_updated_input(
    input: &Value,
    questions: &[AgentQuestion],
    answers: &[QuestionAnswer],
) -> Value {
    let mut map = Map::new();
    for question in questions {
        let Some(answer) = answers.iter().find(|a| a.id == question.id) else {
            continue;
        };
        if answer.answers.is_empty() {
            continue;
        }
        map.insert(question.question.clone(), json!(answer.answers.join(", ")));
    }
    json!({
        "questions": input.get("questions").cloned().unwrap_or_else(|| json!([])),
        "answers": Value::Object(map),
    })
}

/// Codex `item/tool/requestUserInput` params.
pub(crate) fn questions_from_codex(params: &Value) -> Vec<AgentQuestion> {
    let Some(items) = params.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .take(MAX_QUESTIONS)
        .enumerate()
        .map(|(index, item)| AgentQuestion {
            id: item
                .get("id")
                .and_then(Value::as_str)
                .map_or_else(|| format!("q{index}"), str::to_string),
            header: text(item.get("header")),
            question: text(item.get("question")),
            options: item
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .take(MAX_OPTIONS)
                        .map(|option| QuestionOption {
                            label: text(option.get("label")),
                            description: text(option.get("description")),
                            preview: None,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            multi_select: false,
            allow_other: item
                .get("isOther")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || item.get("options").is_none_or(Value::is_null),
            secret: item
                .get("isSecret")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
        .collect()
}

/// Response of `item/tool/requestUserInput`: `{answers: {id: {answers: [..]}}}`.
pub(crate) fn codex_response(answers: &[QuestionAnswer]) -> Value {
    let mut map = Map::new();
    for answer in answers {
        map.insert(answer.id.clone(), json!({"answers": answer.answers}));
    }
    json!({"answers": Value::Object(map)})
}

/// ACP `elicitation/create` form: a flat object schema becomes one question per property.
pub(crate) fn questions_from_elicitation(message: &str, schema: &Value) -> Vec<AgentQuestion> {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, prop) in properties.iter().take(MAX_QUESTIONS) {
        let title = prop
            .get("title")
            .and_then(Value::as_str)
            .map_or_else(|| key.clone(), str::to_string);
        let description = text(prop.get("description"));
        let question = if out.is_empty() && !message.is_empty() {
            if description.is_empty() {
                format!("{message}\n{title}")
            } else {
                format!("{message}\n{title}: {description}")
            }
        } else if description.is_empty() {
            title.clone()
        } else {
            format!("{title}: {description}")
        };
        let kind = prop.get("type").and_then(Value::as_str).unwrap_or("string");
        let multi = kind == "array";
        let enum_source = if multi { prop.get("items") } else { Some(prop) };
        let mut options: Vec<QuestionOption> = Vec::new();
        if let Some(source) = enum_source {
            if let Some(one_of) = source
                .get("oneOf")
                .or_else(|| source.get("anyOf"))
                .and_then(Value::as_array)
            {
                for entry in one_of.iter().take(MAX_OPTIONS) {
                    let value = entry.get("const").map(value_text).unwrap_or_default();
                    let label = entry
                        .get("title")
                        .and_then(Value::as_str)
                        .map_or_else(|| value.clone(), str::to_string);
                    options.push(QuestionOption {
                        label,
                        description: value,
                        preview: None,
                    });
                }
            } else if let Some(values) = source.get("enum").and_then(Value::as_array) {
                let names = source.get("enumNames").and_then(Value::as_array);
                for (position, value) in values.iter().take(MAX_OPTIONS).enumerate() {
                    let raw = value_text(value);
                    let label = names
                        .and_then(|names| names.get(position))
                        .and_then(Value::as_str)
                        .map_or_else(|| raw.clone(), str::to_string);
                    options.push(QuestionOption {
                        label,
                        description: if label_differs(&raw, names, position) {
                            raw
                        } else {
                            String::new()
                        },
                        preview: None,
                    });
                }
            }
        }
        if kind == "boolean" {
            options = vec![
                QuestionOption {
                    label: "Yes".to_string(),
                    description: "true".to_string(),
                    preview: None,
                },
                QuestionOption {
                    label: "No".to_string(),
                    description: "false".to_string(),
                    preview: None,
                },
            ];
        }
        let free_text = options.is_empty();
        out.push(AgentQuestion {
            id: key.clone(),
            header: title.chars().take(12).collect(),
            question,
            options,
            multi_select: multi,
            allow_other: free_text,
            secret: prop.get("format").and_then(Value::as_str) == Some("password"),
        });
    }
    out
}

fn label_differs(raw: &str, names: Option<&Vec<Value>>, position: usize) -> bool {
    names
        .and_then(|names| names.get(position))
        .and_then(Value::as_str)
        .is_some_and(|name| name != raw)
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Convert an answer back to the property's JSON type, using the option's raw value when the
/// answer is an option label.
fn typed_value(prop: &Value, question: &AgentQuestion, answer: &str) -> Value {
    let raw = question
        .options
        .iter()
        .find(|option| option.label == answer)
        .map(|option| {
            if option.description.is_empty() {
                option.label.clone()
            } else {
                option.description.clone()
            }
        })
        .unwrap_or_else(|| answer.to_string());
    match prop.get("type").and_then(Value::as_str) {
        Some("boolean") => json!(matches!(
            raw.to_ascii_lowercase().as_str(),
            "true" | "yes" | "y"
        )),
        Some("integer") => raw
            .trim()
            .parse::<i64>()
            .map_or_else(|_| json!(raw), |n| json!(n)),
        Some("number") => raw
            .trim()
            .parse::<f64>()
            .map_or_else(|_| json!(raw), |n| json!(n)),
        _ => json!(raw),
    }
}

/// `content` of an accepted elicitation response.
pub(crate) fn elicitation_content(
    schema: &Value,
    questions: &[AgentQuestion],
    answers: &[QuestionAnswer],
) -> Value {
    let mut content = Map::new();
    let properties = schema.get("properties").and_then(Value::as_object);
    for question in questions {
        let Some(answer) = answers.iter().find(|a| a.id == question.id) else {
            continue;
        };
        if answer.answers.is_empty() {
            continue;
        }
        let prop = properties
            .and_then(|props| props.get(&question.id))
            .cloned()
            .unwrap_or(Value::Null);
        let value = if prop.get("type").and_then(Value::as_str) == Some("array") {
            Value::Array(
                answer
                    .answers
                    .iter()
                    .map(|item| typed_value(&Value::Null, question, item))
                    .collect(),
            )
        } else {
            typed_value(&prop, question, &answer.answers[0])
        };
        content.insert(question.id.clone(), value);
    }
    Value::Object(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude_input() -> Value {
        json!({"questions": [
            {"question": "How should I format the output?", "header": "Format",
             "options": [{"label": "Summary", "description": "Brief overview of key points"},
                         {"label": "Detailed", "description": "Full explanation with detail"}],
             "multiSelect": false},
            {"question": "Which sections should I include?", "header": "Sections",
             "options": [{"label": "Introduction", "description": "Opening context"},
                         {"label": "Conclusion", "description": "Final summary"}],
             "multiSelect": true}
        ]})
    }

    #[test]
    fn claude_questions_round_trip_to_updated_input() {
        let input = claude_input();
        let questions = questions_from_claude(&input);
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].options[1].label, "Detailed");
        assert!(questions[1].multi_select);
        let updated = claude_updated_input(
            &input,
            &questions,
            &[
                QuestionAnswer {
                    id: "q0".into(),
                    question: questions[0].question.clone(),
                    answers: vec!["Summary".into()],
                },
                QuestionAnswer {
                    id: "q1".into(),
                    question: questions[1].question.clone(),
                    answers: vec!["Introduction".into(), "Conclusion".into()],
                },
            ],
        );
        assert_eq!(
            updated["answers"]["How should I format the output?"],
            "Summary"
        );
        assert_eq!(
            updated["answers"]["Which sections should I include?"],
            "Introduction, Conclusion"
        );
        assert_eq!(updated["questions"], input["questions"]);
    }

    #[test]
    fn codex_questions_and_response() {
        let params = json!({"threadId": "t", "turnId": "u", "itemId": "i", "questions": [
            {"id": "db", "header": "Database", "question": "Which database?", "isOther": true,
             "isSecret": false, "options": [{"label": "Postgres", "description": "relational"}]},
            {"id": "token", "header": "Token", "question": "API token?", "isOther": false,
             "isSecret": true, "options": null}
        ]});
        let questions = questions_from_codex(&params);
        assert_eq!(questions[0].id, "db");
        assert!(questions[0].allow_other);
        assert!(questions[1].secret && questions[1].allow_other);
        let response = codex_response(&[QuestionAnswer {
            id: "db".into(),
            question: "Which database?".into(),
            answers: vec!["Postgres".into()],
        }]);
        assert_eq!(
            response,
            json!({"answers": {"db": {"answers": ["Postgres"]}}})
        );
    }

    #[test]
    fn elicitation_form_maps_types() {
        let schema = json!({"type": "object", "properties": {
            "color": {"type": "string", "title": "Color", "oneOf": [
                {"const": "r", "title": "Red"}, {"const": "g", "title": "Green"}]},
            "agree": {"type": "boolean", "title": "Agree"},
            "count": {"type": "integer", "title": "Count"},
            "tags": {"type": "array", "title": "Tags", "items": {"enum": ["a", "b"]}}
        }});
        let questions = questions_from_elicitation("Fill in the form", &schema);
        assert_eq!(questions.len(), 4);
        let by_id = |id: &str| questions.iter().find(|q| q.id == id).unwrap().clone();
        assert_eq!(by_id("color").options[0].label, "Red");
        assert_eq!(by_id("agree").options.len(), 2);
        assert!(by_id("count").allow_other);
        assert!(by_id("tags").multi_select);
        let answers = vec![
            QuestionAnswer {
                id: "color".into(),
                question: String::new(),
                answers: vec!["Green".into()],
            },
            QuestionAnswer {
                id: "agree".into(),
                question: String::new(),
                answers: vec!["Yes".into()],
            },
            QuestionAnswer {
                id: "count".into(),
                question: String::new(),
                answers: vec!["7".into()],
            },
            QuestionAnswer {
                id: "tags".into(),
                question: String::new(),
                answers: vec!["a".into(), "b".into()],
            },
        ];
        let content = elicitation_content(&schema, &questions, &answers);
        assert_eq!(content["color"], "g");
        assert_eq!(content["agree"], true);
        assert_eq!(content["count"], 7);
        assert_eq!(content["tags"], json!(["a", "b"]));
    }
}
