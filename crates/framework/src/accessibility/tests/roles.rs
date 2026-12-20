use crate::accessibility::roles::map_role;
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
