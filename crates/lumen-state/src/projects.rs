//! Project registry commands.

use crate::State;
use crate::status::StatusMessage;
use crate::util::{shorten, split_tokens};

impl State {
    /// Two project groups with member repositories for the Repository overview scene.
    pub(crate) fn seed_repository_projects(&mut self) {
        use lumen_workspace::projects::{Project, RepoMember};
        let base = "/Users/ada/projects";
        self.ws.projects.projects = vec![
            Project {
                id: "platform".to_owned(),
                name: "Platform".to_owned(),
                task_root: base.to_owned(),
                members: vec![
                    RepoMember {
                        name: "lumen".to_owned(),
                        path: format!("{base}/lumen"),
                        base_ref: "main".to_owned(),
                    },
                    RepoMember {
                        name: "mobile".to_owned(),
                        path: format!("{base}/mobile"),
                        base_ref: "main".to_owned(),
                    },
                ],
            },
            Project {
                id: "studio".to_owned(),
                name: "Studio".to_owned(),
                task_root: base.to_owned(),
                members: vec![RepoMember {
                    name: "site".to_owned(),
                    path: format!("{base}/site"),
                    base_ref: "main".to_owned(),
                }],
            },
        ];
    }

    pub fn activate_project(&mut self, id: &str) {
        let next = if self.ws.projects.active.as_deref() == Some(id) {
            None
        } else {
            Some(id)
        };
        match lumen_workspace::projects::set_active(&mut self.ws.projects, next)
            .and_then(|()| lumen_workspace::projects::save(&self.ws.projects))
        {
            Ok(()) => {
                self.status =
                    StatusMessage::from(if self.ws.projects.active.as_deref() == Some(id) {
                        crate::i18n::tr_args(
                            "state.msg.active_project_id",
                            &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
                        )
                    } else {
                        crate::i18n::tr("state.msg.project_cleared")
                    });
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.project_error_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
    }

    /// Settings row: forget project `id`; a second press within the armed state confirms.
    pub fn delete_project(&mut self, id: &str) {
        if !self.ws.confirm_project_delete(id) {
            return;
        }
        self.handle_projects_command(&format!("delete {id}"));
    }

    #[must_use]
    pub fn project_delete_armed(&self, id: &str) -> bool {
        self.ws.project_delete_armed(id)
    }

    /// Settings row: put the rename command for project `id` in the composer.
    pub fn begin_project_rename(&mut self, id: &str) {
        self.close_settings();
        self.insert_draft(&format!("/projects rename {id} "));
    }

    pub(super) fn handle_projects_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        if trimmed.is_empty() || trimmed == "list" {
            let summary = lumen_workspace::projects::summary(&self.ws.projects);
            self.push_system(&summary);
            return;
        }
        let (sub, args) = trimmed
            .split_once(char::is_whitespace)
            .map(|(a, b)| (a, b.trim()))
            .unwrap_or((trimmed, ""));
        let result = match sub {
            "add" | "create" => {
                let parts = split_tokens(args);
                let name = parts.first().map(String::as_str).unwrap_or("");
                let root = parts
                    .get(1)
                    .map(String::as_str)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| self.ws.cwd.to_string_lossy().into_owned());
                lumen_workspace::projects::create(&mut self.ws.projects, name, &root)
                    .and_then(|_| lumen_workspace::projects::save(&self.ws.projects))
                    .map(|_| ())
            }
            "member" | "add-member" => {
                let parts = split_tokens(args);
                let selector = parts.first().map(String::as_str).unwrap_or("");
                let name = parts.get(1).map(String::as_str).unwrap_or("");
                let path = parts.get(2).map(String::as_str).unwrap_or("");
                lumen_workspace::projects::add_member(
                    &mut self.ws.projects,
                    selector,
                    name,
                    path,
                    "",
                )
                .and_then(|_| lumen_workspace::projects::save(&self.ws.projects))
                .map(|_| ())
            }
            "rename" | "delete" | "remove-member" => {
                let parts = split_tokens(args);
                let selector = parts.first().map(String::as_str).unwrap_or("");
                let name = parts.get(1).map(String::as_str).unwrap_or("");
                let store = &mut self.ws.projects;
                match sub {
                    "rename" => lumen_workspace::projects::rename(store, selector, name),
                    "delete" => lumen_workspace::projects::delete(store, selector),
                    _ => lumen_workspace::projects::remove_member(store, selector, name),
                }
                .and_then(|()| lumen_workspace::projects::save(&self.ws.projects))
            }
            "open" | "use" | "active" => {
                lumen_workspace::projects::set_active(&mut self.ws.projects, Some(args))
                    .and_then(|()| lumen_workspace::projects::save(&self.ws.projects))
            }
            "none" | "clear" => lumen_workspace::projects::set_active(&mut self.ws.projects, None)
                .and_then(|()| lumen_workspace::projects::save(&self.ws.projects)),
            "status" => {
                let project = lumen_workspace::projects::resolve(&self.ws.projects, args).cloned();
                if project.is_none() && args.is_empty() {
                    self.status = StatusMessage::error(crate::i18n::tr(
                        "state.msg.no_active_project_projects_open_name",
                    ));
                    return;
                }
                match project {
                    Some(project) => {
                        self.spawn_task(
                            "project status",
                            move || {
                                let mut out =
                                    vec![format!("{} · {}", project.name, project.task_root)];
                                for member in &project.members {
                                    let status = lumen_workspace::projects::member_status(member)
                                        .map(|text| shorten(&text, 80))
                                        .unwrap_or_else(|err| format!("error: {err}"));
                                    out.push(format!(
                                        "{} · {} · {}",
                                        member.name, member.path, status
                                    ));
                                }
                                out.join("\n")
                            },
                            |s, text| s.push_system(text),
                        );
                        return;
                    }
                    None => Err(crate::i18n::tr_with(
                        "korean.msg.project_not_found",
                        &[("args", &args)],
                    )),
                }
            }
            other => Err(crate::i18n::tr_with(
                "korean.msg.unknown_project_subcommand_use_list_add",
                &[("other", &other)],
            )),
        };
        match result {
            Ok(()) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.project_command_sub",
                    &[(
                        "sub",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&sub)),
                    )],
                ))
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.project_error_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
    }
}
