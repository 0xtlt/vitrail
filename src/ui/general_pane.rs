//! Preferences: Accessibility status, window behaviour (with the live
//! spacing preview), the HUD, and the app / config file.

use prism::Div;
use prism::prelude::*;

use crate::config::{Config, HudPosition, HudStyle, Spacing};
use crate::state::{PermissionState, PlatformCommand};
use crate::updater::CURRENT_VERSION;

use super::controls::{
    ButtonStyle, btn, btn_icon, content_row, field, pill, section, segmented_control, setting_row,
    status_dot,
};
use super::editor::round2;
use super::icons::Icon;
use super::spacing_preview::{reference_display, spacing_preview};
use super::tokens::{METRICS, S4, S6, S8, S12, TEXT_MD, TEXT_SM, color};
use super::{Field, RootView};

/// What the HUD segmented control shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudMode {
    Off,
    Icons,
    Layouts,
}

impl HudMode {
    pub const ALL: [HudMode; 3] = [HudMode::Off, HudMode::Icons, HudMode::Layouts];

    pub fn of(config: &Config) -> Self {
        match (config.hud.enabled, config.hud.style) {
            (false, _) => HudMode::Off,
            (true, HudStyle::Icons) => HudMode::Icons,
            (true, HudStyle::Layouts) => HudMode::Layouts,
        }
    }

    pub fn apply(self, config: &mut Config) {
        match self {
            HudMode::Off => config.hud.enabled = false,
            HudMode::Icons => {
                config.hud.enabled = true;
                config.hud.style = HudStyle::Icons;
            }
            HudMode::Layouts => {
                config.hud.enabled = true;
                config.hud.style = HudStyle::Layouts;
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            HudMode::Off => "Off",
            HudMode::Icons => "Icons",
            HudMode::Layouts => "Layouts",
        }
    }

    fn description(self) -> &'static str {
        match self {
            HudMode::Off => "No overlay when a layout is applied.",
            HudMode::Icons => "A compact strip of the layout's app icons.",
            HudMode::Layouts => "Layout names with a miniature of their tiles.",
        }
    }
}

/// The slider range and step of a spacing unit.
pub fn spacing_range(is_percent: bool) -> (f64, f64, f64) {
    if is_percent {
        (0.0, 5.0, 0.25)
    } else {
        (0.0, 40.0, 1.0)
    }
}

/// `spacing` in the other unit, keeping the gap about the same on a
/// display whose smaller side is `side` points.
pub fn convert_spacing(spacing: Spacing, to_percent: bool, side: f64) -> Spacing {
    if spacing.is_percent == to_percent || side <= 0.0 {
        return Spacing {
            is_percent: to_percent,
            ..spacing
        };
    }
    if to_percent {
        let pct = (spacing.value / side * 100.0 / 0.25).round() * 0.25;
        Spacing::percent(pct.clamp(0.0, 5.0))
    } else {
        Spacing::pixels((spacing.value / 100.0 * side).round().clamp(0.0, 40.0))
    }
}

fn spacing_value_label(spacing: Spacing) -> String {
    let v = round2(spacing.value);
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

pub fn render(v: &RootView, cx: &mut Context<RootView>) -> Div {
    div()
        .w_full()
        .gap(METRICS.section_gap)
        .when(
            v.state.status.accessibility != PermissionState::Granted,
            |d| d.child(accessibility_card(v, cx)),
        )
        .child(window_behavior(v, cx))
        .child(hud_section(v, cx))
        .child(app_section(v, cx))
}

fn accessibility_card(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let denied = v.state.status.accessibility == PermissionState::Denied;
    section(
        "Accessibility",
        None,
        vec![
            content_row(
                div()
                    .gap(S12)
                    .child(
                        div()
                            .flex_row()
                            .items_center()
                            .gap(S8)
                            .child(status_dot(color::warning()))
                            .child(
                                text(if denied {
                                    "Vitrail can't move windows yet"
                                } else {
                                    "Waiting for window access"
                                })
                                .text_size(TEXT_MD)
                                .medium()
                                .text_color(color::text_base()),
                            ),
                    )
                    .child(
                        text(format!(
                            "macOS asks you to allow Vitrail under Privacy & Security → {} before it can place other apps' windows. {} Nothing else changes on your Mac, and window titles never leave memory.",
                            super::privacy_list_name(),
                            if super::permission_drag_supported() {
                                "Open System Settings also opens a floating guide: drag Vitrail from it straight into the list."
                            } else {
                                "Open System Settings also opens a floating guide that walks you through adding Vitrail with +."
                            }
                        ))
                            .text_size(TEXT_SM)
                            .text_color(color::text_muted())
                            .leading(1.35),
                    )
                    .child(
                        div()
                            .flex_row()
                            .gap(S8)
                            .child(
                                btn("Open System Settings", ButtonStyle::Primary).on_click(
                                    cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                                        this.send(PlatformCommand::OpenAccessibilitySettings)
                                    }),
                                ),
                            )
                            .child(
                                btn("Request Access", ButtonStyle::Secondary).on_click(
                                    cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                                        this.send(PlatformCommand::RequestAccessibility)
                                    }),
                                ),
                            ),
                    ),
            )
            .into_element(),
        ],
    )
}

fn window_behavior(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let config = &v.editor.draft;
    let spacing = config.spacing;
    let real = reference_display(&v.state.status.current_setup);
    let (min, max, step) = spacing_range(spacing.is_percent);
    let shown = match &v.field_edit {
        Some((Field::Spacing, raw)) => raw.clone(),
        _ => spacing_value_label(spacing),
    };

    let preview = content_row(
        div()
            .items_center()
            .gap(S8)
            .py(S8)
            .child(spacing_preview(spacing, real))
            .child(
                text(format!(
                    "{} between windows and at screen edges",
                    spacing.to_toml_string()
                ))
                .text_size(TEXT_SM)
                .tabular_nums()
                .text_color(color::text_faint()),
            ),
    );

    let spacing_control = div()
        .flex_row()
        .items_center()
        .gap(S8)
        .child(
            slider(spacing.value.clamp(min, max))
                .range(min, max)
                .step(step)
                .w(128.)
                .accessibility_label("Spacing")
                .on_change(cx.listener(|this: &mut RootView, e: &ChangeEvent, _| {
                    let value = e.value;
                    this.field_edit = None;
                    this.editor
                        .update_settings(|c| c.spacing.value = round2(value));
                })),
        )
        .child(
            field(shown, "0")
                .w(52.)
                .tabular_nums()
                .text_right()
                .on_focus_change(RootView::focus_listener(cx))
                .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                    this.field_edit = Some((Field::Spacing, e.value.clone()));
                    if let Ok(n) = e.value.trim().parse::<f64>() {
                        let n = n.clamp(0.0, 200.0);
                        this.editor.update_settings(|c| c.spacing.value = n);
                    }
                })),
        )
        .child(segmented_control(
            &["%", "px"],
            if spacing.is_percent { 0 } else { 1 },
            |i| {
                cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                    let (w, h) = reference_display(&this.state.status.current_setup);
                    this.field_edit = None;
                    this.editor.update_settings(|c| {
                        c.spacing = convert_spacing(c.spacing, i == 0, w.min(h - 25.0));
                    });
                })
            },
        ));

    let hide_others = config.hide_others;
    section(
        "Window Behavior",
        None,
        vec![
            preview.into_element(),
            setting_row(
                "Spacing",
                Some("Gap around every window Vitrail places.".to_string()),
                spacing_control,
            )
            .into_element(),
            setting_row(
                "Hide other apps",
                Some(
                    "Apps that are not part of a layout are hidden when it is applied.".to_string(),
                ),
                toggle(hide_others)
                    .accessibility_label("Hide other apps")
                    .on_change(cx.listener(|this: &mut RootView, e: &ChangeEvent, _| {
                        let on = e.checked();
                        this.editor.update_settings(|c| c.hide_others = on);
                    })),
            )
            .into_element(),
        ],
    )
}

fn hud_section(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let config = &v.editor.draft;
    let mode = HudMode::of(config);
    let labels: Vec<&str> = HudMode::ALL.iter().map(|m| m.label()).collect();
    let selected = HudMode::ALL.iter().position(|&m| m == mode).unwrap_or(0);
    let has_layouts = !v.state.config.layouts.is_empty();
    let position = config.hud.position;
    let sounds = config.hud.sounds;

    let mut rows = vec![
        setting_row(
            "Floating HUD",
            Some(mode.description().to_string()),
            div()
                .flex_row()
                .items_center()
                .gap(S8)
                .child(
                    btn("Preview", ButtonStyle::Quiet)
                        .tooltip("Show the HUD now")
                        .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                            this.send(PlatformCommand::ShowHud {
                                highlight: has_layouts.then_some(0),
                            })
                        })),
                )
                .child(segmented_control(&labels, selected, |i| {
                    cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                        this.editor.update_settings(|c| HudMode::ALL[i].apply(c));
                    })
                })),
        )
        .into_element(),
    ];
    if mode != HudMode::Off {
        rows.push(
            setting_row(
                "HUD position",
                None,
                segmented_control(
                    &["Bottom", "Top"],
                    if position == HudPosition::Top { 1 } else { 0 },
                    |i| {
                        cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                            this.editor.update_settings(|c| {
                                c.hud.position = if i == 1 {
                                    HudPosition::Top
                                } else {
                                    HudPosition::Bottom
                                }
                            });
                        })
                    },
                ),
            )
            .into_element(),
        );
    }
    rows.push(
        setting_row(
            "Feedback sounds",
            Some("A subtle sound when a layout is applied.".to_string()),
            toggle(sounds)
                .accessibility_label("Feedback sounds")
                .on_change(cx.listener(|this: &mut RootView, e: &ChangeEvent, _| {
                    let on = e.checked();
                    this.editor.update_settings(|c| c.hud.sounds = on);
                })),
        )
        .into_element(),
    );
    section("Feedback & HUD", None, rows)
}

fn app_section(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let status = &v.state.status;
    let path = status.config_path.display().to_string();
    let home = std::env::var("HOME").unwrap_or_default();
    let shown_path = if !home.is_empty() && path.starts_with(&home) {
        format!("~{}", &path[home.len()..])
    } else if path.is_empty() {
        Config::DEFAULT_PATH.to_string()
    } else {
        path
    };
    let update = status.update_available.clone();
    let homebrew = status.is_homebrew;
    let granted = status.accessibility == PermissionState::Granted;

    let mut rows = vec![
        setting_row(
            "Launch at login",
            None,
            toggle(status.launch_at_login)
                .accessibility_label("Launch at login")
                .on_change(cx.listener(|this: &mut RootView, e: &ChangeEvent, _| {
                    let on = e.checked();
                    this.state.status.launch_at_login = on;
                    this.send(PlatformCommand::SetLaunchAtLogin(on));
                })),
        )
        .into_element(),
        setting_row(
            "Config file",
            Some(shown_path),
            div()
                .flex_row()
                .gap(S4)
                .child(
                    btn("Open", ButtonStyle::Secondary)
                        .tooltip("Open in your editor")
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            this.send(PlatformCommand::OpenConfigFile)
                        })),
                )
                .child(
                    btn("Reveal", ButtonStyle::Quiet)
                        .tooltip("Reveal in Finder")
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            this.send(PlatformCommand::RevealConfigFile)
                        })),
                )
                .child(
                    btn("Reload", ButtonStyle::Quiet)
                        .tooltip("Read the file again")
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            this.send(PlatformCommand::ReloadConfig)
                        })),
                ),
        )
        .into_element(),
        setting_row(
            "Setup tour",
            Some("Walk through access, a first layout and its shortcut again.".to_string()),
            btn_icon(Icon::Sparkles, "Run Setup Tour", ButtonStyle::Secondary)
                .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.open_tour())),
        )
        .into_element(),
    ];
    if granted {
        rows.push(
            setting_row(
                "Accessibility",
                None,
                pill("Granted", color::success(), color::success_soft()),
            )
            .into_element(),
        );
    }
    let update_control = match update {
        Some(release) => {
            let url = release.url.clone();
            btn_icon(
                Icon::Download,
                format!("Update to {}", release.version),
                ButtonStyle::Secondary,
            )
            .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                this.send(if homebrew {
                    PlatformCommand::BrewUpgrade
                } else {
                    PlatformCommand::OpenUrl(url.clone())
                })
            }))
        }
        None => btn_icon(
            Icon::Refresh,
            if v.checking_update {
                "Checking…"
            } else {
                "Check for Updates"
            },
            ButtonStyle::Secondary,
        )
        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
            this.checking_update = true;
            this.send(PlatformCommand::CheckForUpdates)
        })),
    };
    rows.push(
        setting_row(
            "Updates",
            Some(format!(
                "Version {CURRENT_VERSION}{}",
                if homebrew { " · Homebrew" } else { "" }
            )),
            div()
                .flex_row()
                .items_center()
                .gap(S6)
                .child(update_control),
        )
        .into_element(),
    );
    section("App & Configuration", None, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_modes_round_trip() {
        let mut config = Config::default();
        assert_eq!(HudMode::of(&config), HudMode::Layouts);
        for mode in HudMode::ALL {
            mode.apply(&mut config);
            assert_eq!(HudMode::of(&config), mode);
        }
        HudMode::Off.apply(&mut config);
        assert!(!config.hud.enabled);
    }

    #[test]
    fn spacing_converts_between_units() {
        // 1 % of a 982 pt side ≈ 10 px.
        let px = convert_spacing(Spacing::percent(1.0), false, 982.0);
        assert_eq!(px, Spacing::pixels(10.0));
        let back = convert_spacing(px, true, 982.0);
        assert_eq!(back, Spacing::percent(1.0));
        assert_eq!(
            convert_spacing(Spacing::pixels(4.0), false, 982.0),
            Spacing::pixels(4.0)
        );
        assert_eq!(spacing_range(true), (0.0, 5.0, 0.25));
        assert_eq!(spacing_value_label(Spacing::percent(1.5)), "1.5");
        assert_eq!(spacing_value_label(Spacing::pixels(10.0)), "10");
    }
}
