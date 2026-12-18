use crate::accessibility::roles::{humanize_key, map_role};
use accesskit::Role;

#[test]
fn maps_role_aliases_and_fallbacks() {
    assert_eq!(map_role(Some("button"), false), Role::Button);
    assert_eq!(map_role(Some("TAB"), false), Role::Tab);
    assert_eq!(map_role(Some("text"), false), Role::TextInput);
    assert_eq!(map_role(Some("input"), false), Role::TextInput);
    assert_eq!(map_role(Some("textbox"), false), Role::TextInput);
    assert_eq!(map_role(Some("search"), false), Role::SearchInput);
    assert_eq!(map_role(Some("switch"), false), Role::Switch);
    assert_eq!(map_role(Some("checkbox"), false), Role::CheckBox);
    assert_eq!(map_role(Some("link"), false), Role::Link);
    assert_eq!(map_role(Some("heading"), false), Role::Heading);
    assert_eq!(map_role(None, true), Role::Button);
    assert_eq!(map_role(Some("unknown"), true), Role::Button);
    assert_eq!(map_role(Some("unknown"), false), Role::Group);
}

#[test]
fn humanize_key_splits_separators_and_capitalizes() {
    assert_eq!(humanize_key("sidebar.new-chat"), "Sidebar new chat");
    assert_eq!(humanize_key("toggle_lights"), "Lights");
    assert_eq!(humanize_key("tab.settings"), "Settings");
    assert_eq!(humanize_key("btn.close"), "Close");
    assert_eq!(humanize_key("context.menu"), "Context menu");
    assert_eq!(humanize_key("button"), "Button");
    assert_eq!(humanize_key("plain"), "Plain");
    assert_eq!(humanize_key("."), ".");
}

#[test]
fn maps_option_and_common_aria_roles() {
    assert_eq!(map_role(Some("option"), false), Role::ListBoxOption);
    assert_eq!(map_role(Some("listbox"), false), Role::ListBox);
    assert_eq!(map_role(Some("tooltip"), false), Role::Tooltip);
    assert_eq!(map_role(Some("status"), false), Role::Status);
    assert_eq!(map_role(Some("navigation"), false), Role::Navigation);
    assert_eq!(
        map_role(Some("menuitemcheckbox"), false),
        Role::MenuItemCheckBox
    );
    assert_eq!(map_role(Some("url-input"), false), Role::UrlInput);
    assert_eq!(map_role(Some("region"), false), Role::Region);
    assert_eq!(map_role(Some("none"), false), Role::GenericContainer);
    assert_eq!(
        map_role(Some("presentation"), false),
        Role::GenericContainer
    );
}
