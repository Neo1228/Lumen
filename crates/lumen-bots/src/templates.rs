//! Bot templates: ready-made bots with a soul, bundled skills, schedules (created turned off)
//! and event suggestions. The catalog is data; [`apply`] turns one into a [`Bot`].

use crate::home::starter_soul;
use crate::model::{Bot, BotSchedule, ConnectorKind};

pub use crate::template_data::TEMPLATES;
pub use crate::template_skills::SKILLS;

/// The category chips of the templates dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Coding,
    Releases,
    Support,
    Planning,
    Ops,
    Personal,
}

impl Category {
    /// Every category in dialog order.
    pub const ALL: [Self; 6] = [
        Self::Coding,
        Self::Releases,
        Self::Support,
        Self::Planning,
        Self::Ops,
        Self::Personal,
    ];

    /// English label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Coding => "Coding",
            Self::Releases => "Releases & CI",
            Self::Support => "Support & triage",
            Self::Planning => "Planning & docs",
            Self::Ops => "Ops",
            Self::Personal => "Personal",
        }
    }

    /// Korean label.
    #[must_use]
    pub const fn label_ko(self) -> &'static str {
        match self {
            Self::Coding => "코딩",
            Self::Releases => "릴리스 & CI",
            Self::Support => "지원 & 분류",
            Self::Planning => "기획 & 문서",
            Self::Ops => "운영",
            Self::Personal => "개인",
        }
    }

    /// Stable id for keys.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Coding => "coding",
            Self::Releases => "releases",
            Self::Support => "support",
            Self::Planning => "planning",
            Self::Ops => "ops",
            Self::Personal => "personal",
        }
    }
}

/// A skill bundled with templates: written into the bot's `skills/<name>/SKILL.md`.
#[derive(Clone, Copy, Debug)]
pub struct SkillAsset {
    pub name: &'static str,
    pub summary: &'static str,
    pub body: &'static str,
}

impl SkillAsset {
    /// The Korean text `(summary, body)`, or the English text when there is none.
    #[must_use]
    pub fn korean(&self) -> Option<(&'static str, &'static str)> {
        super::template_skills_ko::SKILLS_KO
            .iter()
            .find(|(name, _, _)| *name == self.name)
            .map(|(_, summary, body)| (*summary, *body))
    }

    /// Description in the chosen language.
    #[must_use]
    pub fn summary_in(&self, korean: bool) -> &'static str {
        if korean {
            self.korean().map_or(self.summary, |(summary, _)| summary)
        } else {
            self.summary
        }
    }

    /// Body in the chosen language.
    #[must_use]
    pub fn body_in(&self, korean: bool) -> &'static str {
        if korean {
            self.korean().map_or(self.body, |(_, body)| body)
        } else {
            self.body
        }
    }
}

/// A schedule a template ships (created turned off).
#[derive(Clone, Copy, Debug)]
pub struct TemplateSchedule {
    pub label: &'static str,
    pub cron: &'static str,
    pub prompt: &'static str,
}

/// An event rule the bot offers to set up in its first chat.
#[derive(Clone, Copy, Debug)]
pub struct TemplateEvent {
    pub when: &'static str,
    pub then: &'static str,
}

/// An outside service the template works best with.
#[derive(Clone, Copy, Debug)]
pub struct TemplateService {
    pub name: &'static str,
    /// The chat connector that covers it, if any.
    pub connector: Option<ConnectorKind>,
}

/// One template.
#[derive(Clone, Copy, Debug)]
pub struct Template {
    pub id: &'static str,
    pub category: Category,
    pub name: &'static str,
    pub name_ko: &'static str,
    pub summary: &'static str,
    pub summary_ko: &'static str,
    /// What the bot does in its first chat.
    pub first: &'static str,
    pub first_ko: &'static str,
    /// Two lines of preview chat shown in the detail pane.
    pub preview: [&'static str; 2],
    /// The same two preview lines in Korean.
    pub preview_ko: [&'static str; 2],
    pub skills: &'static [&'static str],
    pub schedules: &'static [TemplateSchedule],
    pub events: &'static [TemplateEvent],
    pub services: &'static [TemplateService],
    /// Persona body written under the bot's name in `SOUL.md`.
    pub soul: &'static str,
}

impl Template {
    /// Whether the template needs a chat connector set up before it is useful.
    #[must_use]
    pub fn needs_setup(&self) -> bool {
        self.services
            .iter()
            .any(|service| service.connector.is_some())
    }

    /// The bundled skill assets this template ships.
    #[must_use]
    pub fn skill_assets(&self) -> Vec<&'static SkillAsset> {
        self.skills
            .iter()
            .filter_map(|name| SKILLS.iter().find(|skill| skill.name == *name))
            .collect()
    }

    /// Whether `query` (lowercase) matches the name, summary or category.
    #[must_use]
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || [
                self.name,
                self.summary,
                self.category.label(),
                self.name_ko,
                self.summary_ko,
            ]
            .iter()
            .any(|text| text.to_lowercase().contains(&query))
    }
}

/// The template with `id`.
#[must_use]
pub fn find(id: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|template| template.id == id)
}

/// Templates matching `query` in `category` (`None` = all), in catalog order.
#[must_use]
pub fn filter(query: &str, category: Option<Category>) -> Vec<&'static Template> {
    TEMPLATES
        .iter()
        .filter(|t| category.is_none_or(|c| t.category == c) && t.matches(query))
        .collect()
}

/// The `SOUL.md` text a bot made from `template` starts with.
#[must_use]
pub fn soul_text(name: &str, template: &Template) -> String {
    format!("# {name}\n\n{}\n", template.soul.trim())
}

/// Fill `bot` from `template`: schedules (off), instructions and the template id. The caller
/// writes [`soul_text`] and [`Template::skill_assets`] into the home folder.
pub fn apply(bot: &mut Bot, template: &Template, now: u64) {
    bot.template = template.id.to_owned();
    bot.instructions = template.first.to_owned();
    bot.schedules = template
        .schedules
        .iter()
        .map(|item| BotSchedule {
            id: crate::ids::new_id("sch"),
            label: item.label.to_owned(),
            schedule: item.cron.to_owned(),
            prompt: item.prompt.to_owned(),
            enabled: false,
            last_run: now,
        })
        .collect();
}

/// The starter soul of a blank bot.
#[must_use]
pub fn blank_soul(name: &str) -> String {
    starter_soul(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_ids_are_unique_and_skills_resolve() {
        let mut ids: Vec<&str> = TEMPLATES.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TEMPLATES.len());
        assert!(TEMPLATES.len() >= 20);
        for template in TEMPLATES {
            assert_eq!(
                template.skill_assets().len(),
                template.skills.len(),
                "{}",
                template.id
            );
            assert!(!template.name_ko.is_empty() && !template.summary_ko.is_empty());
            assert!(!template.soul.trim().is_empty(), "{}", template.id);
        }
        for skill in SKILLS {
            assert!(skill.body.lines().count() >= 5, "{}", skill.name);
            let (summary, body) = skill.korean().expect("Korean skill text");
            assert!(
                !summary.is_empty() && body.lines().count() >= 5,
                "{}",
                skill.name
            );
        }
        for template in TEMPLATES {
            assert!(
                !template.preview_ko[0].is_empty() && !template.preview_ko[1].is_empty(),
                "{}",
                template.id
            );
        }
    }

    #[test]
    fn every_category_has_a_template_and_scheduled_ones_start_off() {
        for category in Category::ALL {
            assert!(!filter("", Some(category)).is_empty(), "{category:?}");
        }
        let template = find("dependency-updates").expect("template");
        let mut bot = Bot::default();
        apply(&mut bot, template, 100);
        assert_eq!(bot.template, "dependency-updates");
        assert!(!bot.schedules.is_empty());
        assert!(
            bot.schedules
                .iter()
                .all(|s| !s.enabled && s.last_run == 100)
        );
        for schedule in template.schedules {
            assert!(
                lumen_workspace::automations::next_run_after(schedule.cron, 0).is_some(),
                "{} cron {:?} does not parse",
                template.id,
                schedule.cron
            );
        }
    }

    #[test]
    fn search_matches_name_summary_and_korean() {
        assert!(
            filter("pull request", None)
                .iter()
                .any(|t| t.id == "pr-review")
        );
        assert!(
            filter("릴리스", None)
                .iter()
                .any(|t| t.category == Category::Releases)
        );
        assert!(filter("zzzz-no-such", None).is_empty());
        assert_eq!(filter("", Some(Category::Ops)).len(), 2);
    }
}
