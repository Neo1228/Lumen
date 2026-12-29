//! Plugin surfaces, dock panels and forms.

use super::*;

impl State {
    pub(super) fn perform_plugin_effect(&mut self, effect: Effect) {
        if self.perform_plugin_app_effect(&effect) {
            return;
        }
        let text = |key: &str| {
            effect
                .params
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match effect.method.as_str() {
            "notifications.show" => {
                let title = text("title");
                let body = text("body");
                self.push_toast(crate::notify::ToastKind::Job, &title, &body, "", None);
            }
            "commands.run" => self.handle_command(&text("command")),
            "terminal.sendText" => {
                if self.terms.term.session.is_some() {
                    self.terminal_leave_remote();
                    self.terminal_text(&text("text"));
                    if effect
                        .params
                        .get("enter")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        self.terminal_send(b"\r");
                    }
                }
            }
            "editor.open" => self.open_file(&text("path")),
            "shell.openExternal" => self.browser_navigate_to(&text("url")),
            "agent.launch" => {
                let agent = text("agent");
                let prompt = text("prompt");
                self.open_agent(
                    if agent.is_empty() { "claude" } else { &agent },
                    None,
                    (!prompt.is_empty()).then_some(prompt.as_str()),
                );
            }
            "plugin.request" => {
                let (plugin, command) = (text("plugin"), text("command"));
                self.run_plugin_command(
                    &plugin,
                    &command,
                    effect.params.get("args").cloned().unwrap_or(Value::Null),
                );
            }
            other => {
                let audit = Audit::new(&self.host.data_dir.join("plugins"));
                audit.record(
                    &effect.plugin,
                    other,
                    None,
                    lumen_workspace::plugins::v2::audit::Outcome::Error,
                    "this Lumen build does not perform that action yet",
                );
            }
        }
    }

    // ---- status bar, surfaces ----

    pub fn plugin_status_items(&self) -> Vec<PluginStatusItem> {
        registry::entries(&self.ext.plugins, |c| c.status_bar_items.as_slice())
            .into_iter()
            .map(|entry| {
                let live = self
                    .ext
                    .plugin_host
                    .runtime
                    .live(entry.plugin.id())
                    .status(&entry.item.id);
                let live = live.unwrap_or_default();
                PluginStatusItem {
                    plugin: entry.plugin.id().to_owned(),
                    id: entry.item.id.clone(),
                    text: live.text.unwrap_or_else(|| entry.item.text.clone()),
                    icon: live.icon.or_else(|| entry.item.icon.clone()),
                    tone: live.tone.unwrap_or_else(|| entry.item.tone.clone()),
                    tooltip: live.tooltip.unwrap_or_else(|| {
                        if entry.item.tooltip.is_empty() {
                            entry.plugin.manifest.name.clone()
                        } else {
                            entry.item.tooltip.clone()
                        }
                    }),
                    right: entry.item.right,
                    command: entry.item.command.clone(),
                }
            })
            .collect()
    }

    /// Panels and pages of active plugins, for the plugin list and the palette.
    pub fn plugin_surfaces(&self) -> Vec<(Surface, String)> {
        let mut out = Vec::new();
        for entry in registry::entries(&self.ext.plugins, |c| c.panels.as_slice()) {
            out.push((
                Surface {
                    plugin: entry.plugin.id().to_owned(),
                    page: false,
                    id: entry.item.id.clone(),
                },
                entry.item.title.clone(),
            ));
        }
        for entry in registry::entries(&self.ext.plugins, |c| c.pages.as_slice()) {
            out.push((
                Surface {
                    plugin: entry.plugin.id().to_owned(),
                    page: true,
                    id: entry.item.id.clone(),
                },
                entry.item.title.clone(),
            ));
        }
        out
    }

    /// Show a panel in the inspector's Plugins tab, or a page over the main card.
    pub fn open_plugin_surface(&mut self, plugin: &str, page: bool, id: &str) {
        if !self.plugin_active(plugin) {
            return;
        }
        let declared = v2_of(&self.ext.plugins, plugin).is_some_and(|v2| {
            let c = &v2.manifest.contributes;
            if page {
                c.pages.iter().any(|p| p.id == id)
            } else {
                c.panels.iter().any(|p| p.id == id)
            }
        });
        if !declared {
            return;
        }
        let surface = Surface {
            plugin: plugin.to_owned(),
            page,
            id: id.to_owned(),
        };
        if page {
            self.ext.plugin_host.surface = Some(surface);
            self.route_to_page(crate::PageKind::Plugin);
        } else {
            self.select_plugin_dock(surface);
            self.set_inspector_tab(crate::InspectorTab::Plugins);
        }
    }

    /// Choose the panel the Plugins tab shows.
    pub fn select_plugin_dock(&mut self, surface: Surface) {
        if self.ext.plugin_host.dock.as_ref() != Some(&surface) {
            self.ext.plugin_host.dock_scroll = 0.0;
        }
        self.ext.plugin_host.dock = Some(surface);
    }

    /// Panels of active plugins, the ones the Plugins tab lists.
    pub fn plugin_dock_panels(&self) -> Vec<DockPanel> {
        let current = self.plugin_dock_surface();
        registry::entries(&self.ext.plugins, |c| c.panels.as_slice())
            .into_iter()
            .map(|entry| {
                let surface = Surface {
                    plugin: entry.plugin.id().to_owned(),
                    page: false,
                    id: entry.item.id.clone(),
                };
                DockPanel {
                    selected: current.as_ref() == Some(&surface),
                    surface,
                    title: entry.item.title.clone(),
                    plugin_name: entry.plugin.manifest.name.clone(),
                }
            })
            .collect()
    }

    pub(super) fn plugin_dock_surface(&self) -> Option<Surface> {
        let panels: Vec<Surface> = registry::entries(&self.ext.plugins, |c| c.panels.as_slice())
            .into_iter()
            .map(|entry| Surface {
                plugin: entry.plugin.id().to_owned(),
                page: false,
                id: entry.item.id.clone(),
            })
            .collect();
        self.ext
            .plugin_host
            .dock
            .clone()
            .filter(|dock| panels.contains(dock))
            .or_else(|| panels.into_iter().next())
    }

    /// The panel the Plugins tab shows, with its tree.
    pub fn plugin_dock_view(&self) -> Option<SurfaceView> {
        self.plugin_surface_view_for(&self.plugin_dock_surface()?)
    }

    pub fn plugin_dock_scroll(&self) -> f32 {
        self.ext.plugin_host.dock_scroll
    }

    /// The view reports content and viewport heights each frame.
    pub fn report_plugin_dock_extent(&self, content: f32, view: f32) {
        self.ext.plugin_host.dock_extent.set((content, view));
    }

    /// Wheel over the inspector while the Plugins tab shows. True when handled.
    pub(crate) fn plugin_dock_wheel(&mut self, delta: f32) -> bool {
        if !self.layout.inspector_open || self.inspector_tab() != crate::InspectorTab::Plugins {
            return false;
        }
        let (content, view) = self.ext.plugin_host.dock_extent.get();
        let max = (content - view).max(0.0);
        self.ext.plugin_host.dock_scroll =
            (self.ext.plugin_host.dock_scroll - delta).clamp(0.0, max);
        true
    }

    /// The open page with its tree: static, or what the plugin last rendered.
    pub fn plugin_surface_view(&self) -> Option<SurfaceView> {
        self.plugin_surface_view_for(&self.ext.plugin_host.surface.clone()?)
    }

    pub(super) fn plugin_surface_view_for(&self, surface: &Surface) -> Option<SurfaceView> {
        let surface = surface.clone();
        let v2 = v2_of(&self.ext.plugins, &surface.plugin)?;
        let c = &v2.manifest.contributes;
        let declared = if surface.page {
            c.pages.iter().find(|p| p.id == surface.id)
        } else {
            c.panels.iter().find(|p| p.id == surface.id)
        }?;
        let tree = self
            .ext
            .plugin_host
            .runtime
            .live(&surface.plugin)
            .tree(surface.page, &surface.id)
            .or_else(|| declared.tree.clone());
        Some(SurfaceView {
            title: declared.title.clone(),
            plugin_name: v2.manifest.name.clone(),
            tree,
            surface,
        })
    }

    /// A button, list row or form submission in a plugin's UI.
    pub fn plugin_ui_press(&mut self, command: &str, arg: Value) {
        let Some(surface) = self.ext.plugin_host.surface.clone() else {
            return;
        };
        self.plugin_ui_press_on(&surface, command, arg);
    }

    /// The same, for the panel or page that drew the control.
    pub fn plugin_ui_press_on(&mut self, surface: &Surface, command: &str, arg: Value) {
        let args = json!({"surface": {"kind": if surface.page { "page" } else { "panel" }, "id": surface.id}, "value": arg});
        self.run_plugin_command(&surface.plugin.clone(), command, args);
    }

    /// Value a form field currently holds on the open surface (user's edit or the default).
    pub fn plugin_form_value(
        &self,
        surface: &Surface,
        field: &str,
        default: Option<&Value>,
    ) -> Option<Value> {
        let key = format!("{}/{}/{field}", surface.plugin, surface.id);
        self.ext
            .plugin_host
            .form_values
            .get(&key)
            .cloned()
            .or_else(|| default.cloned())
    }

    pub fn plugin_form_set(&mut self, surface: &Surface, field: &str, value: Value) {
        self.ext
            .plugin_host
            .form_values
            .insert(format!("{}/{}/{field}", surface.plugin, surface.id), value);
    }

    /// Submit a form: check the values against its fields, then run its command.
    pub fn plugin_form_submit(
        &mut self,
        fields: &[lumen_workspace::plugins::v2::ui_tree::FormField],
        command: &str,
    ) {
        let Some(surface) = self.ext.plugin_host.surface.clone() else {
            return;
        };
        self.plugin_form_submit_on(&surface, fields, command);
    }

    /// Submit a form drawn by `surface`.
    pub fn plugin_form_submit_on(
        &mut self,
        surface: &Surface,
        fields: &[lumen_workspace::plugins::v2::ui_tree::FormField],
        command: &str,
    ) {
        let surface = surface.clone();
        // A value still being typed counts as entered.
        if matches!(
            self.ext.plugin_host.editing,
            Some(Editing::FormField { .. })
        ) {
            self.plugin_form_commit();
        }
        let mut values = serde_json::Map::new();
        for field in fields {
            if let Some(value) =
                self.plugin_form_value(&surface, &field.key, field.default.as_ref())
            {
                values.insert(field.key.clone(), value);
            }
        }
        match lumen_workspace::plugins::v2::ui_tree::check_submission(fields, &values) {
            Ok(clean) => self.plugin_ui_press(command, Value::Object(clean)),
            Err(err) => {
                self.status = StatusMessage::error(tr_args(
                    "plugins.msg.form_error",
                    &[("err", Arg::Str(&err))],
                ))
            }
        }
    }

    /// Start typing into a text or number field of the open plugin page.
    pub fn begin_plugin_form_edit(&mut self, surface: &Surface, key: &str, current: &str) {
        self.ext.plugin_host.editing = Some(Editing::FormField {
            surface: surface.clone(),
            key: key.to_owned(),
        });
        let flat: String = current.chars().filter(|ch| !ch.is_control()).collect();
        self.ext.plugin_host.edit_field.set_text(&flat);
        self.ext.plugin_host.edit_field.clear_history();
        self.ext.plugin_host.edit_field.move_doc_end(false);
    }

    /// The field of the open page being typed into, with its text field.
    pub fn plugin_form_editing(&self) -> Option<(&str, &TextField)> {
        match &self.ext.plugin_host.editing {
            Some(Editing::FormField { key, .. }) => {
                Some((key.as_str(), &self.ext.plugin_host.edit_field))
            }
            _ => None,
        }
    }

    /// Keys while a plugin page field is being edited. True when the key was consumed.
    pub(crate) fn plugin_page_key(&mut self, key: &lumen_input::KeyInput) -> bool {
        use lumen_input::KeyInput;
        if !matches!(
            self.ext.plugin_host.editing,
            Some(Editing::FormField { .. })
        ) {
            return false;
        }
        match key {
            KeyInput::Escape => self.ext.plugin_host.editing = None,
            KeyInput::Enter | KeyInput::Tab => self.plugin_form_commit(),
            KeyInput::Copy => {
                if let Some(text) = self.ext.plugin_host.edit_field.copy().map(str::to_owned) {
                    self.copy_text(&text, "text");
                }
            }
            KeyInput::Cut => {
                if let Some(text) = self.ext.plugin_host.edit_field.cut() {
                    self.copy_text(&text, "text");
                }
            }
            other => {
                if !crate::composer_field::field::edit_field_key(
                    &mut self.ext.plugin_host.edit_field,
                    other,
                ) {
                    return false;
                }
            }
        }
        true
    }

    /// A press elsewhere ends a plugin field edit, keeping what was typed.
    pub(crate) fn plugin_pointer_down(&mut self, key: Option<&str>) {
        if matches!(
            self.ext.plugin_host.editing,
            Some(Editing::FormField { .. })
        ) && !key
            .is_some_and(|key| key.starts_with("plugin.ui.field.") || key == "plugin.field.edit")
        {
            self.plugin_form_commit();
        }
    }

    pub(super) fn plugin_form_commit(&mut self) {
        let Some(Editing::FormField { surface, key }) = self.ext.plugin_host.editing.take() else {
            return;
        };
        let text = self.ext.plugin_host.edit_field.text().to_owned();
        self.ext.plugin_host.edit_field.set_text("");
        let is_number = self
            .plugin_surface_view_for(&surface)
            .and_then(|view| view.tree)
            .is_some_and(|tree| form_field_is_number(&tree, &key));
        let value = if is_number {
            serde_json::from_str::<Value>(text.trim())
                .ok()
                .filter(Value::is_number)
                .unwrap_or(Value::String(text))
        } else {
            Value::String(text)
        };
        self.plugin_form_set(&surface, &key, value);
    }
}
