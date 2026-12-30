//! Mouse, keyboard and in-page find commands.

use super::*;

impl Session {
    /// A press or release on the page.
    pub(super) fn mouse_button(
        &mut self,
        (x, y): (f64, f64),
        button: LiveButton,
        down: bool,
        click_count: u32,
        modifiers: u32,
    ) -> Result<(), IntegrationsError> {
        if down {
            self.buttons_held |= button.mask();
            self.press_clicks = click_count.max(1);
        } else {
            self.buttons_held &= !button.mask();
        }
        let (x, y) = self.page_point(x, y);
        self.fire(
            "Input.dispatchMouseEvent",
            json!({
                "type": if down { "mousePressed" } else { "mouseReleased" },
                "x": x,
                "y": y,
                "button": button.cdp(),
                "buttons": self.buttons_held,
                "clickCount": self.press_clicks,
                "modifiers": css_modifiers(modifiers),
            }),
        )?;
        Ok(())
    }

    /// Key down and up, with the editing command the page needs.
    pub(super) fn key_press(&mut self, key: LiveKey) -> Result<(), IntegrationsError> {
        let base = json!({
            "key": key.key,
            "code": key.code,
            "windowsVirtualKeyCode": key.key_code,
            "nativeVirtualKeyCode": key.key_code,
            "modifiers": css_modifiers(key.modifiers),
        });
        let mut down = base.clone();
        down["type"] = json!("keyDown");
        // The page only runs Cmd/Ctrl+A/C/X/V/Z as editing when the event names the command.
        if let Some(command) = editing_command(&key) {
            down["commands"] = json!([command]);
        }
        if let Some(text) = &key.text {
            down["text"] = json!(text);
            down["unmodifiedText"] = json!(text);
        }
        self.fire("Input.dispatchKeyEvent", down)?;
        let mut up = base;
        up["type"] = json!("keyUp");
        self.fire("Input.dispatchKeyEvent", up)?;
        Ok(())
    }

    /// Search the page text.
    pub(super) fn find_in_page(
        &mut self,
        query: String,
        direction: FindDirection,
        case_sensitive: bool,
    ) -> Result<(), IntegrationsError> {
        if query.is_empty() {
            self.shared.update(|snapshot| {
                snapshot.find = Some(FindResult {
                    matches: 0,
                    index: None,
                });
            });
            return Ok(());
        }
        let options = json!({
            "query": query,
            "direction": direction.as_str(),
            "caseSensitive": case_sensitive,
        });
        let expression = format!("({FIND_JS})({options})");
        self.send_pending(
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
            PendingCall::Find,
        )?;
        Ok(())
    }
}
