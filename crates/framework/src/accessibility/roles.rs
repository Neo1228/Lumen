//! Role mapping and key humanisation.

use accesskit::{Orientation, Role};

/// Orientation of a splitter separator line, derived from role or key hints.
pub(super) fn splitter_orientation(role: Option<&str>, key: &str) -> Option<Orientation> {
    if let Some(role) = role {
        let role = role.trim().to_ascii_lowercase();
        if role.contains("vertical") || role.contains("splitter-row") || role.contains("row-resize")
        {
            return Some(Orientation::Horizontal);
        }
        if role.contains("horizontal")
            || role.contains("splitter-col")
            || role.contains("splitter-column")
            || role.contains("col-resize")
        {
            return Some(Orientation::Vertical);
        }
        if role == "separator" || role == "splitter" {
            // Fall through to key hints before defaulting.
        }
    }
    for segment in key.split(['.', '_', '-']) {
        match segment.to_ascii_lowercase().as_str() {
            "vertical" | "row" | "rows" | "top" | "bottom" => return Some(Orientation::Horizontal),
            "horizontal" | "col" | "cols" | "column" | "left" | "right" => {
                return Some(Orientation::Vertical);
            }
            _ => {}
        }
    }
    let role = role.unwrap_or_default().trim().to_ascii_lowercase();
    if role == "separator" || role.contains("splitter") {
        Some(Orientation::Horizontal)
    } else {
        None
    }
}

/// Map a scene hit role string to an AccessKit role.
pub(crate) fn map_role(role: Option<&str>, press: bool) -> Role {
    let normalized = role.unwrap_or_default().trim().to_ascii_lowercase();
    match normalized.as_str() {
        "button" | "btn" => Role::Button,
        "text-button" | "textbutton" | "search-button" | "searchbutton" => Role::Button,
        "defaultbutton" | "default-button" => Role::DefaultButton,
        "tab" => Role::Tab,
        "tablist" | "tab-list" => Role::TabList,
        "tabpanel" | "tab-panel" => Role::TabPanel,
        "text" | "input" | "textbox" | "text-box" => Role::TextInput,
        "multiline" | "textarea" | "multiline-text-input" => Role::MultilineTextInput,
        "search" | "searchbox" | "search-input" => Role::SearchInput,
        "password" | "password-input" => Role::PasswordInput,
        "email" | "email-input" => Role::EmailInput,
        "number" | "number-input" | "spinbutton" | "spin-button" => Role::NumberInput,
        "url" | "url-input" => Role::UrlInput,
        "phone" | "phone-input" | "tel" => Role::PhoneNumberInput,
        "switch" | "toggle" => Role::Switch,
        "checkbox" | "check-box" | "check" => Role::CheckBox,
        "radio" | "radiobutton" | "radio-button" => Role::RadioButton,
        "link" => Role::Link,
        "heading" | "header" => Role::Heading,
        "label" => Role::Label,
        "paragraph" => Role::Paragraph,
        "image" | "img" => Role::Image,
        "list" => Role::List,
        "listitem" | "list-item" => Role::ListItem,
        "listbox" | "list-box" => Role::ListBox,
        "option" | "listoption" | "list-option" => Role::ListBoxOption,
        "treeitem" | "tree-item" => Role::TreeItem,
        "menu" => Role::Menu,
        "menubar" | "menu-bar" => Role::MenuBar,
        "menuitem" | "menu-item" => Role::MenuItem,
        "menuitemcheckbox" | "menu-item-checkbox" => Role::MenuItemCheckBox,
        "menuitemradio" | "menu-item-radio" => Role::MenuItemRadio,
        "dialog" => Role::Dialog,
        "alertdialog" | "alert-dialog" => Role::AlertDialog,
        "alert" => Role::Alert,
        "tooltip" => Role::Tooltip,
        "status" => Role::Status,
        "pane" => Role::Pane,
        "group" => Role::Group,
        "section" => Role::Section,
        "main" => Role::Main,
        "nav" | "navigation" => Role::Navigation,
        "banner" => Role::Banner,
        "form" => Role::Form,
        "slider" => Role::Slider,
        "combobox" | "combo-box" => Role::ComboBox,
        "scrollview" | "scroll-view" | "scroll" => Role::ScrollView,
        "toolbar" => Role::Toolbar,
        "region" => Role::Region,
        "none" | "presentation" | "generic" | "generic-container" => Role::GenericContainer,
        "progress" | "progressbar" | "progress-indicator" => Role::ProgressIndicator,
        "separator"
        | "splitter"
        | "splitter-horizontal"
        | "splitter-vertical"
        | "splitter-col"
        | "splitter-column"
        | "splitter-row" => Role::Splitter,
        "tab-role" => Role::Tab,
        _ if press => Role::Button,
        _ => Role::Group,
    }
}

/// Humanize a scene key into a fallback label.
pub(crate) fn humanize_key(key: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    for character in key.chars() {
        if matches!(character, '.' | '_' | '-' | '/' | ':' | ' ') {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else {
            current.push(character);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    if words.is_empty() {
        return key.to_owned();
    }
    if words.len() > 1 {
        let first = words[0].to_ascii_lowercase();
        if matches!(
            first.as_str(),
            "btn" | "button" | "tab" | "toggle" | "switch" | "checkbox" | "radio" | "icon"
        ) {
            words.remove(0);
        }
    }
    for (index, word) in words.iter_mut().enumerate() {
        if index == 0 {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                *word = first.to_uppercase().chain(chars).collect();
            }
        }
    }
    words.join(" ")
}
