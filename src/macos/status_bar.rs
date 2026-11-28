//! The menu bar item and its menu (layouts, configurator, reload, quit…).

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags,
    NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::config::Layout;
use crate::hotkeys_parse::{self, HotkeyKey, HotkeySpec};
use crate::state::{AppBridge, AppState, PermissionState, PlatformCommand};

// MARK: - Menu target

struct TargetIvars {
    bridge: AppBridge,
    /// The command of each item, by `NSMenuItem.tag`.
    commands: RefCell<Vec<PlatformCommand>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VitrailStatusMenuTarget"]
    #[ivars = TargetIvars]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    impl MenuTarget {
        #[unsafe(method(onMenuItem:))]
        fn on_menu_item(&self, sender: &NSMenuItem) {
            let command = usize::try_from(sender.tag())
                .ok()
                .and_then(|i| self.ivars().commands.borrow().get(i).cloned());
            if let Some(command) = command {
                self.ivars().bridge.send(command);
            }
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker, bridge: AppBridge) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TargetIvars {
            bridge,
            commands: RefCell::new(Vec::new()),
        });
        unsafe { msg_send![super(this), init] }
    }
}

// MARK: - Status bar

pub struct StatusBar {
    bridge: AppBridge,
    native: Option<Native>,
}

struct Native {
    mtm: MainThreadMarker,
    item: Retained<NSStatusItem>,
    target: Retained<MenuTarget>,
}

impl StatusBar {
    /// Adds the status item; menu actions become `PlatformCommand`s. Main thread.
    pub fn install(bridge: AppBridge) -> Self {
        let native = MainThreadMarker::new().map(|mtm| {
            let item =
                NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
            if let Some(button) = item.button(mtm) {
                button.setImage(Some(&menu_bar_icon()));
                button.setToolTip(Some(&NSString::from_str("Vitrail")));
            }
            Native {
                mtm,
                item,
                target: MenuTarget::new(mtm, bridge.clone()),
            }
        });
        let mut bar = Self { bridge, native };
        let state = bar.bridge.snapshot();
        bar.rebuild(&state);
        bar
    }

    pub fn bridge(&self) -> &AppBridge {
        &self.bridge
    }

    /// Rebuilds the menu from `state` (layouts, warnings, update item).
    pub fn rebuild(&mut self, state: &AppState) {
        let Some(native) = &self.native else {
            return;
        };
        let mut builder = MenuBuilder::new(native.mtm, &native.target);
        for entry in menu_model(state, super::accessibility::permission_state()) {
            builder.add(&entry);
        }
        native.target.ivars().commands.replace(builder.commands);
        native.item.setMenu(Some(&builder.menu));
    }
}

impl Drop for StatusBar {
    fn drop(&mut self) {
        if let Some(native) = &self.native {
            NSStatusBar::systemStatusBar().removeStatusItem(&native.item);
        }
    }
}

// MARK: - Menu model (pure)

/// One row of the menu, platform-free so it can be tested.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuEntry {
    Separator,
    /// A disabled, subtle line.
    Label(String),
    Item(MenuItemModel),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MenuItemModel {
    pub title: String,
    pub command: Option<PlatformCommand>,
    pub enabled: bool,
    pub checked: bool,
    /// SF Symbol name.
    pub symbol: Option<&'static str>,
    /// Key equivalent shown on the right (`"1"` + `⌥`).
    pub shortcut: Option<(String, ShortcutModifiers)>,
    pub tooltip: Option<String>,
    pub submenu: Vec<MenuEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShortcutModifiers {
    pub command: bool,
    pub option: bool,
    pub control: bool,
    pub shift: bool,
}

impl MenuItemModel {
    fn action(title: impl Into<String>, command: PlatformCommand) -> Self {
        Self {
            title: title.into(),
            command: Some(command),
            enabled: true,
            ..Default::default()
        }
    }
}

fn shortcut_for(spec: &HotkeySpec) -> (String, ShortcutModifiers) {
    let key = match spec.key {
        HotkeyKey::Digit(d) => d.to_string(),
        HotkeyKey::Letter(c) => c.to_string(),
        HotkeyKey::Space => " ".into(),
        HotkeyKey::Tab => "\t".into(),
        HotkeyKey::Return => "\r".into(),
    };
    let m = spec.modifiers;
    (
        key,
        ShortcutModifiers {
            command: m.command,
            option: m.option,
            control: m.control,
            shift: m.shift,
        },
    )
}

fn command_key(key: &str) -> Option<(String, ShortcutModifiers)> {
    Some((
        key.into(),
        ShortcutModifiers {
            command: true,
            ..Default::default()
        },
    ))
}

fn layout_entry(index: usize, layout: &Layout, state: &AppState) -> MenuEntry {
    let setup = &state.status.current_setup;
    let matching = layout.matching_variant_index(setup);
    let applied = state
        .status
        .last_apply
        .as_ref()
        .is_some_and(|r| r.layout_index == index && r.variant_name.is_some());
    let apply = PlatformCommand::ApplyLayout { index };
    let mut item = MenuItemModel {
        title: if layout.name.trim().is_empty() {
            format!("Layout {}", index + 1)
        } else {
            layout.name.clone()
        },
        enabled: matching.is_some(),
        checked: applied,
        shortcut: hotkeys_parse::parse_hotkey(&layout.hotkey).map(|s| shortcut_for(&s)),
        ..Default::default()
    };

    if layout.variants.len() > 1 {
        let mut submenu = Vec::new();
        match matching {
            Some(i) => submenu.push(MenuEntry::Item(MenuItemModel::action(
                format!("Apply “{}”", layout.variants[i].name),
                apply,
            ))),
            None => submenu.push(MenuEntry::Label("No variant for these displays".into())),
        }
        submenu.push(MenuEntry::Separator);
        for (i, variant) in layout.variants.iter().enumerate() {
            submenu.push(MenuEntry::Item(MenuItemModel {
                title: variant.name.clone(),
                // Only the current display setup's variant can be applied.
                enabled: false,
                checked: Some(i) == matching,
                ..Default::default()
            }));
        }
        item.enabled = true;
        item.submenu = submenu;
    } else if matching.is_some() {
        item.command = Some(apply);
    } else {
        item.tooltip = Some("This layout has no variant for the connected displays".into());
    }
    MenuEntry::Item(item)
}

/// The whole menu for `state`; `accessibility` is the live permission.
pub fn menu_model(state: &AppState, accessibility: PermissionState) -> Vec<MenuEntry> {
    let mut menu = Vec::new();
    menu.push(MenuEntry::Label(state.status.current_setup.short_name()));

    let layouts = &state.config.layouts;
    if layouts.is_empty() {
        menu.push(MenuEntry::Label("No layouts yet".into()));
    }
    for (index, layout) in layouts.iter().enumerate() {
        menu.push(layout_entry(index, layout, state));
    }
    menu.push(MenuEntry::Separator);

    let granted = accessibility == PermissionState::Granted
        || (accessibility == PermissionState::Unknown
            && state.status.accessibility == PermissionState::Granted);
    menu.push(MenuEntry::Item(if granted {
        MenuItemModel {
            title: "Accessibility: Granted".into(),
            enabled: true,
            symbol: Some("checkmark.circle"),
            ..Default::default()
        }
    } else {
        MenuItemModel {
            symbol: Some("exclamationmark.triangle"),
            tooltip: Some("Vitrail needs Accessibility access to move windows".into()),
            ..MenuItemModel::action(
                "Accessibility: Required — Grant Access…",
                PlatformCommand::OpenAccessibilitySettings,
            )
        }
    }));

    let mut toggled_hud = state.config.clone();
    toggled_hud.hud.enabled = !toggled_hud.hud.enabled;
    menu.push(MenuEntry::Item(MenuItemModel {
        checked: state.config.hud.enabled,
        ..MenuItemModel::action("Floating HUD", PlatformCommand::SaveConfig(toggled_hud))
    }));
    menu.push(MenuEntry::Item(MenuItemModel {
        checked: state.status.launch_at_login,
        ..MenuItemModel::action(
            "Launch at Login",
            PlatformCommand::SetLaunchAtLogin(!state.status.launch_at_login),
        )
    }));
    menu.push(MenuEntry::Separator);

    menu.push(MenuEntry::Item(MenuItemModel {
        shortcut: command_key(","),
        ..MenuItemModel::action("Open Vitrail…", PlatformCommand::ShowConfigurator)
    }));
    menu.push(MenuEntry::Item(MenuItemModel::action(
        "Edit Config File…",
        PlatformCommand::OpenConfigFile,
    )));
    menu.push(MenuEntry::Item(MenuItemModel::action(
        "Reload Config",
        PlatformCommand::ReloadConfig,
    )));
    menu.push(MenuEntry::Item(MenuItemModel::action(
        "Run Setup Tour…",
        PlatformCommand::RunSetupTour,
    )));
    if let Some(release) = &state.status.update_available {
        let command = if state.status.is_homebrew {
            PlatformCommand::BrewUpgrade
        } else {
            PlatformCommand::OpenUrl(release.url.clone())
        };
        menu.push(MenuEntry::Item(MenuItemModel {
            symbol: Some("arrow.down.circle"),
            ..MenuItemModel::action(format!("Update Available (v{})…", release.version), command)
        }));
    }
    menu.push(MenuEntry::Label(format!(
        "v{}",
        crate::updater::CURRENT_VERSION
    )));
    menu.push(MenuEntry::Separator);
    menu.push(MenuEntry::Item(MenuItemModel {
        shortcut: command_key("q"),
        ..MenuItemModel::action("Quit Vitrail", PlatformCommand::Quit)
    }));
    menu
}

// MARK: - NSMenu

struct MenuBuilder<'a> {
    mtm: MainThreadMarker,
    target: &'a MenuTarget,
    menu: Retained<NSMenu>,
    commands: Vec<PlatformCommand>,
}

impl<'a> MenuBuilder<'a> {
    fn new(mtm: MainThreadMarker, target: &'a MenuTarget) -> Self {
        Self {
            mtm,
            target,
            menu: new_menu(mtm),
            commands: Vec::new(),
        }
    }

    fn add(&mut self, entry: &MenuEntry) {
        let item = self.make(entry);
        self.menu.addItem(&item);
    }

    fn make(&mut self, entry: &MenuEntry) -> Retained<NSMenuItem> {
        match entry {
            MenuEntry::Separator => NSMenuItem::separatorItem(self.mtm),
            MenuEntry::Label(title) => {
                let item = menu_item(self.mtm, title, None, "");
                item.setEnabled(false);
                item
            }
            MenuEntry::Item(model) => self.make_item(model),
        }
    }

    fn make_item(&mut self, model: &MenuItemModel) -> Retained<NSMenuItem> {
        let action: Option<Sel> = model.command.as_ref().map(|_| sel!(onMenuItem:));
        let (key, mods) = model.shortcut.clone().unwrap_or_default();
        let item = menu_item(self.mtm, &model.title, action, &key);
        if model.shortcut.is_some() {
            let mut mask = NSEventModifierFlags::empty();
            if mods.command {
                mask |= NSEventModifierFlags::Command;
            }
            if mods.option {
                mask |= NSEventModifierFlags::Option;
            }
            if mods.control {
                mask |= NSEventModifierFlags::Control;
            }
            if mods.shift {
                mask |= NSEventModifierFlags::Shift;
            }
            item.setKeyEquivalentModifierMask(mask);
        }
        if let Some(command) = &model.command {
            item.setTag(self.commands.len() as isize);
            self.commands.push(command.clone());
            // SAFETY: the target outlives the menu (owned by the StatusBar).
            unsafe { item.setTarget(Some(as_object(self.target))) };
        }
        item.setEnabled(model.enabled);
        item.setState(if model.checked {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        if let Some(symbol) = model.symbol
            && let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(symbol),
                None,
            )
        {
            item.setImage(Some(&image));
        }
        if let Some(tooltip) = &model.tooltip {
            item.setToolTip(Some(&NSString::from_str(tooltip)));
        }
        if !model.submenu.is_empty() {
            let parent = std::mem::replace(&mut self.menu, new_menu(self.mtm));
            for child in &model.submenu {
                self.add(child);
            }
            let submenu = std::mem::replace(&mut self.menu, parent);
            item.setSubmenu(Some(&submenu));
        }
        item
    }
}

fn as_object(target: &MenuTarget) -> &AnyObject {
    target.as_ref()
}

fn new_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    // Items keep the enabled state we give them.
    menu.setAutoenablesItems(false);
    menu
}

fn menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<Sel>,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: a plain item; the action (if any) is implemented by the target.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    }
}

// MARK: - Icon

/// The 17 × 17 pt template mark: four stained-glass panes (a tall left
/// column, two small top panes, a wide bottom pane).
fn menu_bar_icon() -> Retained<NSImage> {
    let size = NSSize::new(17.0, 17.0);
    let handler = block2::RcBlock::new(move |_rect: NSRect| -> Bool {
        let radius = 1.3;
        let line = 1.0;
        let pad = 2.0;
        let w = size.width - pad * 2.0;
        let h = size.height - pad * 2.0;
        let panes = [
            (pad, pad, w * 0.38, h),
            (pad + w * 0.42, pad + h * 0.52, w * 0.27, h * 0.48),
            (pad + w * 0.73, pad + h * 0.52, w * 0.27, h * 0.48),
            (pad + w * 0.42, pad, w * 0.58, h * 0.48),
        ];
        NSColor::blackColor().setStroke();
        for (x, y, pw, ph) in panes {
            let rect = NSRect::new(
                NSPoint::new(x + line / 2.0, y + line / 2.0),
                NSSize::new(pw - line, ph - line),
            );
            let path =
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
            path.setLineWidth(line);
            path.stroke();
        }
        Bool::YES
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(size, false, &handler);
    image.setTemplate(true);
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::{EXAMPLE, desk_setup, macbook_setup};
    use crate::config::{Config, ConfigLoadResult};
    use crate::state::LayoutApplyReport;
    use crate::updater::Release;

    fn state() -> AppState {
        let config = Config::parse(EXAMPLE, &macbook_setup());
        AppState::from_load(
            ConfigLoadResult {
                config,
                existed: true,
                path: "/tmp/c.toml".into(),
                parse_warning: None,
            },
            desk_setup(),
        )
    }

    fn items(menu: &[MenuEntry]) -> Vec<&MenuItemModel> {
        menu.iter()
            .filter_map(|e| match e {
                MenuEntry::Item(i) => Some(i),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn menu_lists_layouts_with_shortcuts_and_core_items() {
        let mut state = state();
        state.status.last_apply = Some(LayoutApplyReport {
            layout_index: 0,
            variant_name: Some("Desk".into()),
            ..Default::default()
        });
        let menu = menu_model(&state, PermissionState::Granted);
        assert_eq!(menu[0], MenuEntry::Label("Studio Display XDR + 1".into()));
        let items = items(&menu);
        let perso = items[0];
        assert!(perso.checked);
        assert_eq!(perso.shortcut.as_ref().unwrap().0, "1");
        assert!(perso.shortcut.as_ref().unwrap().1.option);
        let work = items[1];
        assert!(!work.enabled, "no variant for the desk setup");
        let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        for expected in [
            "Accessibility: Granted",
            "Floating HUD",
            "Launch at Login",
            "Open Vitrail…",
            "Edit Config File…",
            "Reload Config",
            "Run Setup Tour…",
            "Quit Vitrail",
        ] {
            assert!(titles.contains(&expected), "missing {expected}");
        }
        assert!(menu.contains(&MenuEntry::Label("v3.0.0".into())));
        let tour = items.iter().find(|i| i.title == "Run Setup Tour…").unwrap();
        assert_eq!(tour.command, Some(PlatformCommand::RunSetupTour));
        let quit = items.last().unwrap();
        assert_eq!(quit.command, Some(PlatformCommand::Quit));
    }

    #[test]
    fn all_displays_fallback_gets_the_checkmark_when_active() {
        use crate::config::tests::ALL_DISPLAYS;
        let submenu_checks = |setup: crate::config::DisplaySetup| {
            let config = Config::parse(ALL_DISPLAYS, &macbook_setup());
            let state = AppState::from_load(
                ConfigLoadResult {
                    config,
                    existed: true,
                    path: "/tmp/c.toml".into(),
                    parse_warning: None,
                },
                setup,
            );
            let menu = menu_model(&state, PermissionState::Granted);
            let layout = items(&menu)[0].clone();
            assert!(layout.enabled);
            let apply = items(&layout.submenu)[0].title.clone();
            let checked: Vec<(String, bool)> = items(&layout.submenu)[1..]
                .iter()
                .map(|i| (i.title.clone(), i.checked))
                .collect();
            (apply, checked)
        };
        let (apply, checked) = submenu_checks(macbook_setup());
        assert_eq!(apply, "Apply “All displays”");
        assert_eq!(
            checked,
            vec![("Desk".into(), false), ("All displays".into(), true)]
        );
        let (apply, checked) = submenu_checks(desk_setup());
        assert_eq!(apply, "Apply “Desk”");
        assert_eq!(
            checked,
            vec![("Desk".into(), true), ("All displays".into(), false)]
        );
    }

    #[test]
    fn denied_accessibility_and_updates() {
        let mut state = state();
        state.status.update_available = Some(Release {
            version: "3.1.0".into(),
            url: "https://example.com/r".into(),
        });
        state.status.is_homebrew = false;
        let menu = menu_model(&state, PermissionState::Denied);
        let items = items(&menu);
        let access = items
            .iter()
            .find(|i| i.title.starts_with("Accessibility"))
            .unwrap();
        assert_eq!(access.title, "Accessibility: Required — Grant Access…");
        assert_eq!(
            access.command,
            Some(PlatformCommand::OpenAccessibilitySettings)
        );
        let update = items
            .iter()
            .find(|i| i.title.starts_with("Update Available"))
            .unwrap();
        assert_eq!(
            update.command,
            Some(PlatformCommand::OpenUrl("https://example.com/r".into()))
        );
        state.status.is_homebrew = true;
        let menu = menu_model(&state, PermissionState::Denied);
        assert!(
            super::tests::items(&menu)
                .iter()
                .any(|i| i.command == Some(PlatformCommand::BrewUpgrade))
        );
    }

    #[test]
    fn hud_toggle_saves_the_flipped_setting() {
        let state = state();
        let menu = menu_model(&state, PermissionState::Granted);
        let hud = items(&menu)
            .into_iter()
            .find(|i| i.title == "Floating HUD")
            .cloned()
            .unwrap();
        match hud.command {
            Some(PlatformCommand::SaveConfig(config)) => {
                assert_eq!(config.hud.enabled, !state.config.hud.enabled)
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
