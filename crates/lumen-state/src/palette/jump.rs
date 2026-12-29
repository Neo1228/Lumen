//! Jumping to workspaces and sessions.

use super::*;

impl State {
    pub(crate) fn open_jump_picker(&mut self) {
        self.remember_picker_invoker();
        if self.page().is_some() || self.center_tab() != CenterTab::Chat {
            self.select_center_chat();
        }
        self.palette.picker = PickerKind::Jump;
        self.composer.fields.picker.set_preedit("");
        self.palette.picker_query.clear();
        self.palette.picker_index = 0;
        self.palette.jump_filter = crate::palette_sources::JumpFilter::All;
        self.palette.jump_filter_open = false;
        self.chats.searching = false;
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.layout.focused_seam = None;
        self.palette.quick_refresh_attempted = false;
        self.refresh_picker_results();
    }
}
