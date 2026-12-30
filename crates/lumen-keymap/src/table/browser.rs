//! Browser panel rows.

use super::Category::Browser;
use super::{ActionDef, Scope, bindable};

pub(super) static PANES: &[ActionDef] = &[
    // Browser (SetPanesC43)
    bindable(
        "browser.showHistory",
        "Show Browser History",
        Browser,
        &["Mod+Y"],
        &["Mod+H"],
    )
    .scope(Scope::Browser),
    bindable(
        "browser.hardReload",
        "Hard Reload Browser Page",
        Browser,
        &["Mod+Shift+R"],
        &["Mod+Shift+R"],
    )
    .scope(Scope::Browser),
];

pub(super) static NAVIGATION: &[ActionDef] = &[
    // Browser. The reference defaults Mod+[ / Mod+] / Alt+Left / Alt+Right / Mod+R / Mod+F
    // are taken here by tab, history, rename and find actions, so these start unbound.
    bindable("browser.back", "Go Back in Browser", Browser, &[], &[]).scope(Scope::Browser),
    bindable(
        "browser.forward",
        "Go Forward in Browser",
        Browser,
        &[],
        &[],
    )
    .scope(Scope::Browser),
    bindable(
        "browser.reload",
        "Reload Browser Page",
        Browser,
        &[],
        &["Mod+R"],
    )
    .scope(Scope::Browser),
    bindable("browser.find", "Find in Browser", Browser, &[], &[]).scope(Scope::Browser),
];

pub(super) static ANNOTATE: &[ActionDef] = &[
    bindable(
        "browser.focusAddressBar",
        "Focus browser address bar",
        Browser,
        &["Mod+L"],
        &["Mod+L"],
    )
    .scope(Scope::Browser),
    bindable(
        "browser.grabElement",
        "Grab page element",
        Browser,
        &[],
        &[],
    )
    .scope(Scope::Browser),
    bindable(
        "browser.annotateElement",
        "Annotate page element",
        Browser,
        &["Mod+Shift+C"],
        &[],
    )
    .scope(Scope::Browser),
];
