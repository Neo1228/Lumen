use crate::runtime::Runtime;
use std::fmt::Write as _;

impl<S: 'static> Runtime<S> {
    /// Deterministic text accessibility tree for the current hit targets.
    pub fn accessibility_tree(&self) -> String {
        let mut out = String::from("a11y\n");
        for hit in &self.scene.hits {
            out.push_str("  ");
            let key = hit.key.as_deref().unwrap_or("-");
            let role = hit.role.as_deref().unwrap_or("-");
            let _ = write!(out, "key={key} role={role} ");
            match &hit.label {
                Some(label) => {
                    let _ = write!(out, "label={label:?} ");
                }
                None => out.push_str("label=- "),
            }
            match hit.checked {
                Some(checked) => {
                    let _ = write!(out, "checked={checked} ");
                }
                None => out.push_str("checked=- "),
            }
            let _ = writeln!(
                out,
                "rect=[{:.0},{:.0} {:.0}x{:.0}] press={} focusable={} focused={}",
                hit.rect.x,
                hit.rect.y,
                hit.rect.w,
                hit.rect.h,
                hit.press,
                hit.focusable,
                self.focus_key.as_deref() == hit.key.as_deref()
                    && hit.key.is_some()
                    && hit.takes_input(self.active_layer)
            );
        }
        out
    }
}
