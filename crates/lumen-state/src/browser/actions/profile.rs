//! Clearing data and device emulation.

use super::*;

impl State {
    /// Ask before deleting cookies, storage or cache.
    pub fn browser_ask_clear(&mut self, kind: BrowserClearKind) {
        self.preview.browser_ui.menu_open = false;
        self.preview.browser_ui.clear_confirm = Some(kind);
    }

    pub fn browser_cancel_clear(&mut self) {
        self.preview.browser_ui.clear_confirm = None;
    }

    pub fn browser_confirm_clear(&mut self) {
        if let Some(kind) = self.preview.browser_ui.clear_confirm.take() {
            self.browser_clear_data(kind);
        }
    }

    pub fn browser_emulate(&mut self, preset: Option<&str>) {
        if self.browser_send(LiveCommand::Emulate(preset.map(str::to_owned))) {
            self.preview.browser_ui.notice = Some(match preset {
                None | Some("") | Some("off") | Some("none") => {
                    lumen_i18n::tr("state.msg.device_emulation_cleared")
                }
                Some(id) => match lumen_integrations::browser::find_device_preset(id) {
                    Some(found) => lumen_i18n::tr_args(
                        "state.msg.emulating_name",
                        &[(
                            "name",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(found.name))),
                        )],
                    ),
                    None => lumen_i18n::tr_args(
                        "state.msg.unknown_device_preset_id_2",
                        &[("id", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id)))],
                    ),
                },
            });
            return;
        }
        self.browser_run(BrowserOp::Emulate(preset.map(str::to_owned)), false, None);
    }

    pub fn browser_clear_data(&mut self, kind: BrowserClearKind) {
        if self.browser_send(LiveCommand::ClearData(kind.into())) {
            self.preview.browser_ui.notice = Some(lumen_i18n::tr_args(
                "state.msg.cleared_what",
                &[(
                    "what",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                        &(lumen_integrations::browser::clear_data_summary(kind.into())),
                    )),
                )],
            ));
            return;
        }
        self.browser_run(BrowserOp::ClearData(kind), false, None);
    }
}
