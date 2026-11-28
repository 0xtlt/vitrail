//! The layout studio: every layout with its shortcut and display setups,
//! the selected layout's editor (name, shortcut, display setup variants),
//! the interactive canvas with one-click placements, and the window
//! inspector.

use prism::Div;
use prism::prelude::*;

use crate::config::{Layout, StarterPreset, WindowRule, format_number};

use super::canvas::{canvas, placement_svg};
use super::controls::{
    ButtonStyle, badge, banner, btn, btn_enabled, btn_icon, card, content_row, empty_state, field,
    icon_button, numeric_field, pill, section, section_header, segmented_control, setting_row,
    status_dot,
};
use super::editor::Placement;
use super::icons::{Icon, icon_sized};
use super::keycaps::{TrayState, keycap_row, keycap_tray};
use super::tokens::{
    CONTROL_H, METRICS, RADIUS_MD, RADIUS_SM, S2, S4, S6, S8, S12, TEXT_MD, TEXT_SM, TEXT_XS, color,
};
use super::{Field, Pane, RootView, hotkey_tokens};

/// Apps offered besides the running ones.
const COMMON_APPS: [&str; 10] = [
    "Safari",
    "Mail",
    "Notes",
    "Calendar",
    "Messages",
    "Music",
    "Finder",
    "Terminal",
    "Google Chrome",
    "Slack",
];

pub fn render(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let pane = div().w_full().gap(METRICS.section_gap);
    if v.editor.draft.layouts.is_empty() {
        return pane.child(card(vec![
            empty_state(
                Icon::Layouts,
                "No layouts yet",
                "A layout puts your apps' windows exactly where you want them, on every display setup, with one shortcut.",
                vec![
                    btn_icon(Icon::Plus, "Add Layout", ButtonStyle::Primary)
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            let setup = this.setup();
                            this.editor.add_layout(&setup);
                        }))
                        .into_element(),
                    btn_icon(Icon::Sparkles, "Run Setup Tour", ButtonStyle::Secondary)
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            this.open_tour()
                        }))
                        .into_element(),
                ],
            )
            .into_element(),
        ]));
    }
    pane.child(layout_list(v, cx))
        .child(layout_editor(v, cx))
        .child(arrangement(v, cx))
        .child(inspector(v, cx))
}

// MARK: - Layout list

fn layout_list(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let rows = v
        .editor
        .draft
        .layouts
        .iter()
        .enumerate()
        .map(|(i, layout)| layout_row(v, i, layout, cx).into_element())
        .collect();
    section(
        "Layouts",
        Some(
            btn_icon(Icon::Plus, "Add Layout", ButtonStyle::Quiet)
                .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                    let setup = this.setup();
                    this.editor.add_layout(&setup);
                }))
                .into_element(),
        ),
        rows,
    )
}

fn layout_row(v: &RootView, i: usize, layout: &Layout, cx: &mut Context<RootView>) -> Div {
    let setup = &v.state.status.current_setup;
    let selected = v.editor.layout == i;
    let here = layout.matching_variant(setup).is_some();
    let can_apply = v
        .editor
        .saved
        .layouts
        .get(i)
        .is_some_and(|l| l.matching_variant(setup).is_some());
    let tokens = hotkey_tokens(&layout.hotkey);
    let mut chips = div().flex_row().items_center().gap(S4).flex_wrap();
    for variant in &layout.variants {
        let current = variant.display_setup.matches(setup);
        chips = chips.child(if current {
            pill(
                variant.name.clone(),
                color::success(),
                color::success_soft(),
            )
        } else {
            badge(variant.name.clone())
        });
    }
    div()
        .flex_row()
        .items_center()
        .gap(S12)
        .min_h(METRICS.row_h)
        .px(METRICS.row_px)
        .py(S6)
        .cursor(Cursor::Pointer)
        .when(selected, |d| d.bg(color::accent_soft()))
        .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
            let setup = this.setup();
            this.editor.select_layout(i, &setup);
            this.field_edit = None;
        }))
        .accessibility_role(Role::Button)
        .accessibility_selected(selected)
        .child(status_dot(if here {
            color::success()
        } else {
            color::border_muted()
        }))
        .child(
            div()
                .flex_1()
                .min_w(0.)
                .gap(S4)
                .child(
                    text(if layout.name.is_empty() {
                        "Untitled layout".to_string()
                    } else {
                        layout.name.clone()
                    })
                    .text_size(TEXT_MD)
                    .medium()
                    .text_color(color::text_base())
                    .truncate(),
                )
                .child(chips),
        )
        .when(!tokens.is_empty(), |d| d.child(keycap_row(&tokens, false)))
        .child(
            btn_enabled(Some(Icon::Play), "Apply", ButtonStyle::Secondary, can_apply)
                .tooltip(if can_apply {
                    "Apply this layout now"
                } else {
                    "No saved setup for the connected displays"
                })
                .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, cx| {
                    this.apply_layout(i);
                    cx.stop_propagation();
                })),
        )
}

// MARK: - Layout editor

fn layout_editor(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let Some(layout) = v.editor.current_layout() else {
        return div();
    };
    let index = v.editor.layout;
    let setup = v.setup();
    let recording = v.recording.as_ref().is_some_and(|r| r.layout == index);
    let tokens = hotkey_tokens(&layout.hotkey);
    let notice = v
        .hotkey_notice
        .as_ref()
        .filter(|(i, _)| *i == index)
        .map(|(_, m)| m.clone());
    let layout_name = layout.name.clone();

    let name_row = setting_row(
        "Name",
        None,
        field(layout.name.clone(), "Layout name")
            .w(240.)
            .on_focus_change(RootView::focus_listener(cx))
            .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                this.editor.rename_layout(&e.value)
            })),
    );

    let shortcut_row = setting_row(
        "Shortcut",
        Some(notice.unwrap_or_else(|| {
            if recording {
                "Press the new combination. Esc cancels.".to_string()
            } else {
                "Applies this layout from any app.".to_string()
            }
        })),
        div()
            .flex_row()
            .items_center()
            .gap(S4)
            .when(!tokens.is_empty() && !recording, |d| {
                d.child(
                    icon_button(Icon::Close, "Remove shortcut").on_click(cx.listener(
                        move |this: &mut RootView, _: &ClickEvent, _| {
                            this.editor.clear_hotkey(index)
                        },
                    )),
                )
            })
            .child(
                keycap_tray(
                    &tokens,
                    if recording {
                        TrayState::Recording
                    } else {
                        TrayState::Idle
                    },
                )
                .on_click(cx.listener(
                    move |this: &mut RootView, _: &ClickEvent, _| {
                        this.start_recording(index, Pane::Layouts)
                    },
                )),
            ),
    );

    let variants_row = setting_row(
        "Display setup",
        Some("Each display setup keeps its own arrangement.".to_string()),
        variant_switcher(v, layout, cx),
    );

    let variant_name_row = v.editor.current_variant().map(|variant| {
        let count = layout.variants.len();
        let variant_index = v.editor.variant;
        setting_row(
            "Setup name",
            Some(format!(
                "{} display{}",
                variant.display_setup.display_count().max(1),
                if variant.display_setup.display_count() == 1 {
                    ""
                } else {
                    "s"
                }
            )),
            div()
                .flex_row()
                .items_center()
                .gap(S4)
                .child(
                    field(variant.name.clone(), "Setup name")
                        .w(200.)
                        .on_focus_change(RootView::focus_listener(cx))
                        .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                            this.editor.rename_variant(&e.value)
                        })),
                )
                .when(count > 1, |d| {
                    d.child(
                        icon_button(Icon::Trash, "Remove this display setup").on_click(
                            cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                                this.editor.delete_variant(variant_index)
                            }),
                        ),
                    )
                }),
        )
    });

    let mut rows = vec![
        name_row.into_element(),
        shortcut_row.into_element(),
        variants_row.into_element(),
    ];
    if let Some(row) = variant_name_row {
        rows.push(row.into_element());
    }
    if !v.editor.has_variant_for(&setup) {
        rows.push(missing_setup_row(v, cx).into_element());
    }

    section(
        "Layout",
        Some(
            btn_icon(Icon::Trash, "Delete Layout", ButtonStyle::Quiet)
                .on_click(cx.listener(move |_: &mut RootView, _: &ClickEvent, cx| {
                    let name = if layout_name.is_empty() {
                        "this layout".to_string()
                    } else {
                        format!("“{layout_name}”")
                    };
                    let confirm = cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                        let setup = this.setup();
                        this.editor.delete_layout(index, &setup);
                    });
                    cx.show_alert(
                        Alert::new(format!("Delete {name}?"))
                            .message(
                                "Its shortcut and every display setup it holds are removed. Save to make it permanent.",
                            )
                            .destructive("Delete Layout", confirm)
                            .cancel("Cancel"),
                    );
                }))
                .into_element(),
        ),
        rows,
    )
}

/// The variants of a layout as a segmented switcher; the one for the
/// connected displays carries a green dot.
fn variant_switcher(v: &RootView, layout: &Layout, cx: &mut Context<RootView>) -> Div {
    let setup = &v.state.status.current_setup;
    let mut well = div()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(S2)
        .p(S2)
        .rounded(RADIUS_MD + S2)
        .bg(color::surface_alt())
        .max_w(360.)
        .accessibility_role(Role::RadioGroup);
    for (i, variant) in layout.variants.iter().enumerate() {
        let active = i == v.editor.variant;
        let current = variant.display_setup.matches(setup);
        well = well.child(
            div()
                .flex_row()
                .items_center()
                .gap(S6)
                .h(22.)
                .px(S8 + S2)
                .rounded(RADIUS_MD)
                .cursor(Cursor::Pointer)
                .when(active, |d| {
                    d.bg(color::thumb())
                        .shadow(Shadow::new(0., 1., 2., color::shadow()))
                })
                .when(!active, |d| d.hover(|s| s.bg(color::nav_hover())))
                .when(current, |d| {
                    d.child(
                        div()
                            .w(6.)
                            .h(6.)
                            .rounded(3.)
                            .bg(color::success())
                            .tooltip("Connected now"),
                    )
                })
                .child(
                    text(if variant.name.is_empty() {
                        format!("Setup {}", i + 1)
                    } else {
                        variant.name.clone()
                    })
                    .text_size(TEXT_SM)
                    .medium()
                    .nowrap()
                    .text_color(if active {
                        color::text_base()
                    } else {
                        color::text_muted()
                    }),
                )
                .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                    this.editor.select_variant(i);
                    this.field_edit = None;
                }))
                .accessibility_role(Role::Radio)
                .accessibility_checked(active),
        );
    }
    well
}

fn missing_setup_row(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let name = v.state.status.current_setup.short_name();
    let has_windows = v
        .editor
        .current_variant()
        .is_some_and(|variant| !variant.windows.is_empty());
    content_row(
        banner(
            Icon::Display,
            color::accent(),
            color::accent_soft(),
            format!("No arrangement for {name} yet"),
            Some("You are connected to a display setup this layout does not know. Start fresh, or copy the arrangement shown below.".to_string()),
        )
        .child(
            div()
                .flex_row()
                .gap(S6)
                .child(
                    btn("Add Current Setup", ButtonStyle::Secondary).on_click(cx.listener(
                        |this: &mut RootView, _: &ClickEvent, _| {
                            let setup = this.setup();
                            this.editor.add_variant_for(&setup);
                        },
                    )),
                )
                .when(has_windows, |d| {
                    d.child(
                        btn("Copy to Current Setup", ButtonStyle::Secondary).on_click(
                            cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                                let setup = this.setup();
                                this.editor.copy_variant_to(&setup);
                            }),
                        ),
                    )
                }),
        ),
    )
}

// MARK: - Arrangement (canvas + toolbar)

fn arrangement(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let hint = text("Drag to move · handles resize · snaps to 5%")
        .text_size(TEXT_XS)
        .text_color(color::text_faint());
    div()
        .w_full()
        .gap(METRICS.label_gap)
        .child(section_header("Arrangement", Some(hint.into_element())))
        .child(canvas(v, cx))
        .child(toolbar(v, cx))
}

fn toolbar(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let has_selection = v.editor.current_window().is_some();
    let current = v
        .editor
        .current_window()
        .map(|w| (w.x, w.y, w.width, w.height));
    let mut presets = div()
        .flex_row()
        .items_center()
        .gap(S2)
        .p(S2)
        .rounded(RADIUS_MD + S2)
        .bg(color::surface_alt())
        .when(!has_selection, |d| d.opacity(0.45).inert(true));
    for placement in Placement::ALL {
        let active = current.is_some_and(|c| same_rect(c, placement.rect()));
        presets = presets.child(
            div()
                .w(30.)
                .h(24.)
                .rounded(RADIUS_MD)
                .items_center()
                .justify_center()
                .cursor(Cursor::Pointer)
                .when(active, |d| {
                    d.bg(color::thumb())
                        .shadow(Shadow::new(0., 1., 2., color::shadow()))
                })
                .when(!active, |d| d.hover(|s| s.bg(color::nav_hover())))
                .child(
                    svg(placement_svg(placement.rect()))
                        .w(22.)
                        .text_color(if active {
                            color::accent()
                        } else {
                            color::text_muted()
                        }),
                )
                .tooltip(placement.label())
                .accessibility_role(Role::Button)
                .accessibility_label(placement.label())
                .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                    this.editor.place_window(placement);
                    this.field_edit = None;
                })),
        );
    }
    let has_variant = v.editor.current_variant().is_some();
    div()
        .flex_row()
        .items_center()
        .gap(S8)
        .flex_wrap()
        .child(presets)
        .child(div().flex_1())
        .child(
            btn_enabled(
                Some(Icon::Plus),
                "Add Window",
                ButtonStyle::Secondary,
                has_variant,
            )
            .on_click_menu(app_menu(v, cx, |this, app| {
                this.editor.add_window(&app);
                this.field_edit = None;
            })),
        )
        .child(
            btn_enabled(
                Some(Icon::Trash),
                "Delete",
                ButtonStyle::Danger,
                has_selection,
            )
            .tooltip("Remove the selected window (⌫)")
            .on_click(
                cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.editor.delete_window()),
            ),
        )
}

fn same_rect(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    (a.0 - b.0).abs() < 0.01
        && (a.1 - b.1).abs() < 0.01
        && (a.2 - b.2).abs() < 0.01
        && (a.3 - b.3).abs() < 0.01
}

/// Running apps first, then common ones; choosing one calls `pick`.
fn app_menu(v: &RootView, cx: &mut Context<RootView>, pick: fn(&mut RootView, String)) -> Menu {
    let running = super::editor::starter_apps(&v.state.running_apps);
    let mut menu = Menu::new();
    if !running.is_empty() {
        menu = menu.item(MenuItem::new("Running Apps").enabled(false));
        for app in &running {
            let name = app.clone();
            menu = menu.action(
                app.clone(),
                cx.listener(move |this: &mut RootView, _: &ClickEvent, _| pick(this, name.clone())),
            );
        }
        menu = menu.separator();
    }
    for app in COMMON_APPS
        .iter()
        .copied()
        .chain(StarterPreset::FALLBACK_APPS)
        .filter(|a| !menu_contains(&running, a))
    {
        let name = app.to_string();
        menu = menu.action(
            app,
            cx.listener(move |this: &mut RootView, _: &ClickEvent, _| pick(this, name.clone())),
        );
    }
    menu
}

fn menu_contains(running: &[String], app: &str) -> bool {
    running.iter().any(|r| r == app)
}

// MARK: - Inspector

fn inspector(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let Some(rule) = v.editor.current_window().cloned() else {
        if v.editor
            .current_variant()
            .is_some_and(|w| !w.windows.is_empty())
        {
            return div().w_full().child(
                text("Select a window on the canvas to edit it.")
                    .text_size(TEXT_SM)
                    .text_color(color::text_faint())
                    .px(METRICS.row_px),
            );
        }
        return div();
    };
    let window_index = v.editor.window.unwrap_or(0);
    let screens = v
        .editor
        .current_variant()
        .map_or(1, |variant| variant.display_setup.display_count().max(1));

    let app_row = setting_row(
        "App",
        Some("As shown in the Dock or the menu bar.".to_string()),
        div()
            .flex_row()
            .items_center()
            .gap(S4)
            .child(
                field(rule.app.clone(), "App name")
                    .w(200.)
                    .on_focus_change(RootView::focus_listener(cx))
                    .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                        let app = e.value.clone();
                        this.editor.update_window(|w| w.app = app);
                    })),
            )
            .child(
                div()
                    .w(CONTROL_H)
                    .h(CONTROL_H)
                    .rounded(RADIUS_MD)
                    .items_center()
                    .justify_center()
                    .cursor(Cursor::Pointer)
                    .hover(|s| s.bg(color::surface_alt()))
                    .tooltip("Choose an app")
                    .accessibility_role(Role::Button)
                    .accessibility_label("Choose an app")
                    .child(icon_sized(Icon::ChevronRight, 14., color::text_muted()).rotate(90.))
                    .on_click_menu(app_menu(v, cx, |this, app| {
                        this.editor.update_window(|w| w.app = app);
                    })),
            ),
    );

    let title_row = setting_row(
        "Window title",
        Some("Optional. Only windows whose title contains this text.".to_string()),
        field(rule.title.clone().unwrap_or_default(), "Any window")
            .w(232.)
            .on_focus_change(RootView::focus_listener(cx))
            .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                let title = e.value.clone();
                this.editor.update_window(|w| {
                    w.title = (!title.trim().is_empty()).then_some(title);
                });
            })),
    );

    let mut rows = vec![app_row.into_element(), title_row.into_element()];

    if screens > 1 {
        let labels: Vec<String> = (1..=screens).map(|n| format!("Screen {n}")).collect();
        let options: Vec<&str> = labels.iter().map(String::as_str).collect();
        rows.push(
            setting_row(
                "Screen",
                None,
                segmented_control(&options, (rule.screen.max(1) - 1) as usize, |i| {
                    cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                        this.editor.update_window(|w| w.screen = i as u32 + 1);
                    })
                }),
            )
            .into_element(),
        );
    }

    let frame_fields = div()
        .flex_row()
        .items_center()
        .gap(S12)
        .child(frame_field(v, cx, Field::X, "X", rule.x))
        .child(frame_field(v, cx, Field::Y, "Y", rule.y))
        .child(frame_field(v, cx, Field::W, "W", rule.width))
        .child(frame_field(v, cx, Field::H, "H", rule.height));
    rows.push(
        setting_row(
            "Frame",
            Some("Percent of the screen's usable area.".to_string()),
            frame_fields,
        )
        .into_element(),
    );

    let hue = super::tokens::tile_hue(window_index);
    let title = div()
        .flex_row()
        .items_center()
        .gap(S6)
        .child(div().w(8.).h(8.).rounded(RADIUS_SM / 2.).bg(hue))
        .child(
            text(format!("Window {}", window_index + 1))
                .text_size(TEXT_SM)
                .semibold()
                .text_color(color::text_muted()),
        );
    div()
        .w_full()
        .gap(METRICS.label_gap)
        .child(
            div()
                .flex_row()
                .items_center()
                .justify_between()
                .px(METRICS.row_px)
                .child(title)
                .child(geometry_hint(&rule)),
        )
        .child(card(rows))
}

fn geometry_hint(rule: &WindowRule) -> Div {
    div().child(
        text(super::editor::geometry_label(rule))
            .text_size(TEXT_XS)
            .tabular_nums()
            .text_color(color::text_faint()),
    )
}

fn frame_field(
    v: &RootView,
    cx: &mut Context<RootView>,
    which: Field,
    label: &str,
    value: f64,
) -> Div {
    let shown = match &v.field_edit {
        Some((f, raw)) if *f == which => raw.clone(),
        _ => format_number(super::editor::round2(value)).replace(".000", ""),
    };
    numeric_field(
        label,
        field(shown, "0")
            .on_focus_change(RootView::focus_listener(cx))
            .on_input(cx.listener(move |this: &mut RootView, e: &InputEvent, _| {
                this.field_edit = Some((which, e.value.clone()));
                let Ok(n) = e.value.trim().trim_end_matches('%').parse::<f64>() else {
                    return;
                };
                let n = n.clamp(0.0, 100.0);
                this.editor.update_window(|w| match which {
                    Field::X => w.x = n,
                    Field::Y => w.y = n,
                    Field::W => w.width = n,
                    Field::H => w.height = n,
                    Field::Spacing => {}
                });
            })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placements_match_rects() {
        assert!(same_rect(
            (0.0, 0.0, 50.0, 100.0),
            Placement::LeftHalf.rect()
        ));
        assert!(!same_rect(
            (0.0, 0.0, 50.0, 50.0),
            Placement::LeftHalf.rect()
        ));
    }

    #[test]
    fn running_apps_are_not_offered_twice() {
        assert!(menu_contains(&["Safari".to_string()], "Safari"));
        assert!(!menu_contains(&[], "Safari"));
    }
}
