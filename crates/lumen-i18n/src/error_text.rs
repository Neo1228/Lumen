//! The UI boundary for errors raised below this crate.
//!
//! Lower crates cannot use the catalog: they format English, which IPC and
//! orchestration replies, logs and model prompts keep. Where that text reaches a person, this
//! module recovers its message code (an `err.*` catalog id) and arguments from the English
//! template and renders them in the UI language. Text that matches no template is returned
//! unchanged, so already translated text passes through.
//!
//! [`crate::tr_args`] applies it to every `err`, `error`, `reason` and `detail` argument, and
//! the app's status-message errors and toast bodies apply it too. A field that shows a
//! lower-crate error without one of those must call [`localize`].

use std::sync::OnceLock;

use crate::{Arg, Language, catalog, current, lookup, render};

/// Nested causes (`cannot read {name}: {err}`) are translated this many levels deep.
const DEPTH: u8 = 4;

struct Template {
    id: &'static str,
    /// Literal text around the placeholders; always one more than `names`.
    literals: Vec<&'static str>,
    names: Vec<&'static str>,
    weight: usize,
}

impl Template {
    fn parse(id: &'static str, source: &'static str) -> Self {
        let mut literals = Vec::new();
        let mut names = Vec::new();
        let mut rest = source;
        while let Some((literal, after)) = rest.split_once('{')
            && let Some((name, tail)) = after.split_once('}')
        {
            literals.push(literal);
            names.push(name);
            rest = tail;
        }
        literals.push(rest);
        let weight = literals.iter().map(|literal| literal.len()).sum();
        Self {
            id,
            literals,
            names,
            weight,
        }
    }

    /// The placeholder values when `raw` was formatted from this template.
    fn arguments<'a>(&self, raw: &'a str) -> Option<Vec<(&'static str, &'a str)>> {
        let (first, others) = self.literals.split_first()?;
        let mut rest = raw.strip_prefix(first)?;
        let mut found = Vec::with_capacity(self.names.len());
        for (index, (name, literal)) in self.names.iter().zip(others).enumerate() {
            let value = if index + 1 == self.names.len() {
                let value = rest.strip_suffix(literal)?;
                rest = "";
                value
            } else {
                let (value, tail) = rest.split_once(literal)?;
                rest = tail;
                value
            };
            found.push((*name, value));
        }
        rest.is_empty().then_some(found)
    }
}

/// Every `err.*` template, most specific first.
fn templates() -> &'static [Template] {
    static TEMPLATES: OnceLock<Vec<Template>> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let mut all: Vec<Template> = catalog()
            .iter()
            .filter(|message| message.id.starts_with("err."))
            .map(|message| Template::parse(message.id, message.source))
            .collect();
        all.sort_by(|a, b| b.weight.cmp(&a.weight).then(a.id.cmp(b.id)));
        all
    })
}

fn translate(language: Language, raw: &str, depth: u8) -> Option<String> {
    if depth >= DEPTH {
        return None;
    }
    let matched = templates()
        .iter()
        .find_map(|template| Some((template.id, template.arguments(raw)?)));
    if let Some((id, found)) = matched {
        let values: Vec<(&str, String)> = found
            .into_iter()
            .map(|(name, value)| {
                let value =
                    translate(language, value, depth + 1).unwrap_or_else(|| value.to_owned());
                (name, value)
            })
            .collect();
        let args: Vec<(&str, Arg<'_>)> = values
            .iter()
            .map(|(name, value)| (*name, Arg::Str(value)))
            .collect();
        return render(language, lookup(id)?.template(language), &args).ok();
    }
    // `<name or path>: <cause>`, where only the cause is a known message.
    let (head, cause) = raw.split_once(": ")?;
    let cause = translate(language, cause, depth + 1)?;
    Some(format!("{head}: {cause}"))
}

/// How a refusal of Lumen's git guard shows in what git prints: this, a reason, `:` and a path
/// (`lumen_common::proc::REFUSAL`).
const GUARD_REFUSAL: &str = "lumen-cannot-check:";

/// The sentence for a refusal of the git guard in `raw`, in English too: git's own words around
/// it say nothing to a person.
fn guard_refusal(language: Language, raw: &str) -> Option<String> {
    let (_, refusal) = raw.split_once(GUARD_REFUSAL)?;
    let (why, path) = refusal.lines().next()?.split_once(':')?;
    let id = match why {
        "unreadable" => "git.guard.unreadable",
        "not-a-file" => "git.guard.not_a_file",
        "too-many" => "git.guard.too_many",
        "slow" => "git.guard.slow",
        _ => return None,
    };
    let args = [("path", Arg::Str(path))];
    render(language, lookup(id)?.template(language), &args).ok()
}

/// `raw` in `language`; unchanged in English or when it matches no template.
#[must_use]
pub fn localize_in(language: Language, raw: &str) -> String {
    if let Some(text) = guard_refusal(language, raw) {
        return text;
    }
    if language.code() == "en" {
        return raw.to_owned();
    }
    translate(language, raw, 0).unwrap_or_else(|| raw.to_owned())
}

/// `raw` in the thread's current UI language.
#[must_use]
pub fn localize(raw: &str) -> String {
    localize_in(current(), raw)
}

#[cfg(test)]
mod tests;
