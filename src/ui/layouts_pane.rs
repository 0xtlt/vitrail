//! The layout studio. The sidebar lists the layouts; picking one shows,
//! with no scrolling:
//!
//! * the studio header (in the panel's title bar): inline name, shortcut
//!   keycaps, Save / Revert, Apply and Delete;
//! * a slim strip of the layout's display setups, with Add Window;
//! * the arrangement canvas, as tall as the window allows (an empty one
//!   offers quick-start arrangements);
//! * a row of window chips and a compact two-line inspector.

use prism::Div;
use prism::prelude::*;

use crate::config::{StarterPreset, WindowRule, format_number};

use super::canvas::{canvas, placement_svg};
use super::controls::{
    ButtonStyle, btn, btn_enabled, btn_icon, empty_state, field, icon_button, segmented_control,
    status_dot,
};
use super::editor::{Placement, size_label};
use super::icons::{Icon, icon_sized};
use super::keycaps::{TrayState, keycap_tray};
use super::tokens::{
    CONTROL_H, CONTROL_H_SM, METRICS, RADIUS_LG, RADIUS_MD, S2, S4, S6, S8, S12, S16, S20, TEXT_MD,
    TEXT_SM, TEXT_XS, color, tile_hue,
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

/// The quick-start arrangements an empty canvas offers.
const QUICK_STARTS: [(StarterPreset, &str); 3] = [
    (StarterPreset::SplitHalf, "50 / 50 Split"),
    (StarterPreset::Focus4060, "40 / 60 Focus"),
    (StarterPreset::ThreeColumns, "3 Columns"),
];

/// Padding of the studio body, and the gap between its rows.
pub const STUDIO_PAD: f32 = S16;
pub const STUDIO_GAP: f32 = S12;

/// The studio body (below the header). It fills the panel: the canvas
/// takes whatever height the strip, chips and inspector leave.
pub fn render(v: &RootView, cx: &mut Context<RootView>) -> Div {
    if v.editor.draft.layouts.is_empty() {
        return div()
            .flex_1()
            .justify_center()
            .p(STUDIO_PAD)
            .child(empty_state(
                Icon::Layouts,
                "No layouts yet",
                "A layout puts your apps' windows exactly where you want them, on every display setup, with one shortcut.",
                vec![
                    btn_icon(Icon::Plus, "Add Layout", ButtonStyle::Primary)
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            this.add_layout()
                        }))
                        .into_element(),
                    btn_icon(Icon::Sparkles, "Run Setup Tour", ButtonStyle::Secondary)
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            this.open_tour()
                        }))
                        .into_element(),
                ],
            ));
    }
    let has_windows = v
        .editor
        .current_variant()
        .is_some_and(|variant| !variant.windows.is_empty());
    let prompt = (!has_windows).then(|| empty_prompt(v, cx));
    div()
        .id("studio-body")
        .track_layout()
        .flex_1()
        .p(STUDIO_PAD)
        .gap(STUDIO_GAP)
        .child(variant_strip(v, cx))
        .child(canvas(v, cx, prompt))
        .when(has_windows, |d| {
            d.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .gap(S8)
                    .child(window_chips(v, cx))
                    .child(inspector(v, cx)),
            )
        })
}

impl RootView {
    pub(crate) fn add_layout(&mut self) {
        let setup = self.setup();
        self.editor.add_layout(&setup);
        self.pane = Pane::Layouts;
        self.field_edit = None;
        self.variant_rename = false;
    }

    pub(crate) fn select_layout(&mut self, index: usize) {
        let setup = self.setup();
        self.editor.select_layout(index, &setup);
        self.pane = Pane::Layouts;
        self.field_edit = None;
        self.variant_rename = false;
    }
}

// MARK: - Studio header

/// The panel's title bar while a layout is selected.
pub fn studio_header(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let Some(layout) = v.editor.current_layout() else {
        return div();
    };
    let index = v.editor.layout;
    let recording = v.recording.as_ref().is_some_and(|r| r.layout == index);
    let tokens = hotkey_tokens(&layout.hotkey);
    let notice = v
        .hotkey_notice
        .as_ref()
        .filter(|(i, _)| *i == index)
        .map(|(_, m)| m.clone());
    let layout_name = layout.name.clone();
    let dirty = v.is_dirty();
    let setup = &v.state.status.current_setup;
    let can_apply = v
        .editor
        .saved
        .layouts
        .get(index)
        .is_some_and(|l| l.matching_variant(setup).is_some());

    let left = div()
        .flex_row()
        .items_center()
        .gap(S8)
        .min_w(0.)
        .child(
            field(layout.name.clone(), "Untitled")
                .w(176.)
                .medium()
                .accessibility_label("Layout name")
                .on_focus_change(RootView::focus_listener(cx))
                .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                    this.editor.rename_layout(&e.value)
                })),
        )
        .child(
            keycap_tray(
                &tokens,
                if recording {
                    TrayState::Recording
                } else {
                    TrayState::Idle
                },
            )
            .tooltip(if recording {
                "Press the new combination. Esc cancels."
            } else {
                "Click to record the shortcut that applies this layout"
            })
            .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                this.start_recording(index, Pane::Layouts)
            })),
        )
        .when(!tokens.is_empty() && !recording, |d| {
            d.child(
                icon_button(Icon::Close, "Remove shortcut").on_click(cx.listener(
                    move |this: &mut RootView, _: &ClickEvent, _| this.editor.clear_hotkey(index),
                )),
            )
        })
        .when_some(notice, |d, message| {
            d.child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(S4)
                    .h(20.)
                    .px(S6)
                    .rounded(RADIUS_MD)
                    .bg(color::warning_soft())
                    .flex_shrink_0()
                    .child(icon_sized(Icon::Warning, 12., color::warning()))
                    .child(
                        text("Not changed")
                            .text_size(TEXT_XS)
                            .medium()
                            .text_color(color::warning())
                            .nowrap(),
                    )
                    .tooltip(message.clone())
                    .accessibility_role(Role::Status)
                    .accessibility_label(message),
            )
        });

    let right = div()
        .id("studio-actions")
        .track_layout()
        .flex_row()
        .items_center()
        .gap(S8)
        .flex_shrink_0()
        .when(dirty, |d| {
            d.child(
                div()
                    .px(S2)
                    .child(status_dot(color::warning()))
                    .tooltip("Unsaved changes")
                    .accessibility_label("Unsaved changes"),
            )
            .child(
                btn("Revert", ButtonStyle::Quiet).on_click(
                    cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.revert()),
                ),
            )
            .child(
                btn("Save", ButtonStyle::Primary)
                    .tooltip("Save (⌘S)")
                    .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.save())),
            )
        })
        .child(
            btn_enabled(Some(Icon::Play), "Apply", ButtonStyle::Secondary, can_apply)
                .tooltip(if !can_apply {
                    "No saved arrangement for the connected displays"
                } else if dirty {
                    "Applies the saved version. Save first to apply your edits."
                } else {
                    "Apply this layout now"
                })
                .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                    this.apply_layout(index)
                })),
        )
        .child(
            icon_button(Icon::Trash, "Delete layout").on_click(cx.listener(
                move |_: &mut RootView, _: &ClickEvent, cx| {
                    let name = if layout_name.is_empty() {
                        "this layout".to_string()
                    } else {
                        format!("“{layout_name}”")
                    };
                    let confirm = cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                        let setup = this.setup();
                        this.editor.delete_layout(index, &setup);
                        this.variant_rename = false;
                    });
                    cx.show_alert(
                        Alert::new(format!("Delete {name}?"))
                            .message(
                                "Its shortcut and every display setup it holds are removed. Save to make it permanent.",
                            )
                            .destructive("Delete Layout", confirm)
                            .cancel("Cancel"),
                    );
                },
            )),
        );

    div()
        .id("studio-header")
        .track_layout()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(S12)
        .h(METRICS.header_h)
        .flex_shrink_0()
        .pl(S16)
        .pr(S12)
        .border_bottom(1., color::border_weak())
        .window_drag()
        .accessibility_role(Role::Group)
        .child(left)
        .child(right)
}

// MARK: - Display setup strip

fn variant_strip(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let setup = v.setup();
    let missing = !v.editor.has_variant_for(&setup);
    let selected_any = v
        .editor
        .current_variant()
        .is_some_and(|variant| variant.display_setup.is_any());
    let has_any = v.editor.has_all_displays_variant();
    let count = v.editor.current_layout().map_or(0, |l| l.variants.len());
    let has_variant = v.editor.current_variant().is_some();
    let has_windows = v
        .editor
        .current_variant()
        .is_some_and(|variant| !variant.windows.is_empty());
    let variant_index = v.editor.variant;

    let leading = if v.variant_rename
        && let Some(variant) = v.editor.current_variant()
    {
        div()
            .flex_row()
            .items_center()
            .gap(S4)
            .child(
                field(variant.name.clone(), "Setup name")
                    .w(180.)
                    .h(CONTROL_H)
                    .autofocus()
                    .accessibility_label("Display setup name")
                    .on_focus_change(cx.listener(|this: &mut RootView, e: &FocusEvent, _| {
                        this.text_focus = e.focused;
                        if !e.focused {
                            this.variant_rename = false;
                        }
                    }))
                    .on_submit(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                        this.variant_rename = false;
                    }))
                    .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                        this.editor.rename_variant(&e.value)
                    })),
            )
            .child(icon_button(Icon::Check, "Done").on_click(
                cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.variant_rename = false),
            ))
    } else {
        div()
            .flex_row()
            .items_center()
            .gap(S4)
            .min_w(0.)
            .flex_shrink(1.)
            .child(variant_switcher(v, cx))
            .when(has_variant, |d| {
                d.child(
                    icon_button(Icon::Pencil, "Rename this display setup").on_click(cx.listener(
                        |this: &mut RootView, _: &ClickEvent, _| this.variant_rename = true,
                    )),
                )
            })
    };

    let short = setup.short_name();
    div()
        .id("variant-strip")
        .track_layout()
        .flex_row()
        .items_center()
        .gap(S8)
        .h(CONTROL_H + S4)
        .flex_shrink_0()
        .child(leading)
        .when(has_variant && (selected_any || !has_any), |d| {
            d.child(all_displays_toggle(selected_any).on_click(cx.listener(
                |this: &mut RootView, _: &ClickEvent, _| {
                    let setup = this.setup();
                    this.editor.toggle_current_variant_all_displays(&setup);
                    this.variant_rename = false;
                },
            )))
        })
        .when(selected_any && missing, |d| {
            d.child(
                btn_icon(Icon::Plus, "Current Setup", ButtonStyle::Quiet)
                    .tooltip(format!(
                        "Override for {short}: a copy of this arrangement just for these displays. All displays stays the fallback everywhere else."
                    ))
                    .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                        let setup = this.setup();
                        this.editor.copy_variant_to(&setup);
                        this.variant_rename = false;
                    })),
            )
        })
        .when(missing && !selected_any, |d| {
            d.child(
                accent_button(Icon::Plus, "Add Current Setup")
                    .tooltip(format!(
                        "No arrangement for {short} yet: start an empty one"
                    ))
                    .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                        let setup = this.setup();
                        this.editor.add_variant_for(&setup);
                        this.variant_rename = false;
                    })),
            )
            .when(has_windows, |d| {
                // Icon-only next to the All displays toggle, so the setup
                // pills keep their room at the minimum window size.
                let copy = if has_any {
                    btn_icon(Icon::Copy, "Copy to Current", ButtonStyle::Quiet)
                } else {
                    icon_button(Icon::Copy, "Copy to Current")
                };
                d.child(
                    copy.id("copy-to-current")
                        .tooltip(format!("Copy this arrangement to {short}"))
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            let setup = this.setup();
                            this.editor.copy_variant_to(&setup);
                            this.variant_rename = false;
                        })),
                )
            })
        })
        .child(div().flex_1())
        .when(count > 1, |d| {
            d.child(
                icon_button(Icon::Trash, "Remove this display setup").on_click(cx.listener(
                    move |this: &mut RootView, _: &ClickEvent, _| {
                        this.editor.delete_variant(variant_index);
                        this.variant_rename = false;
                    },
                )),
            )
        })
        .child(add_window_button(v, cx, has_variant))
}

/// The variants of a layout as a segmented switcher; the one for the
/// connected displays carries a green dot.
fn variant_switcher(v: &RootView, cx: &mut Context<RootView>) -> impl IntoElement {
    let setup = &v.state.status.current_setup;
    let mut well = div()
        .flex_row()
        .items_center()
        .gap(S2)
        .p(S2)
        .rounded(RADIUS_MD + S2)
        .bg(color::surface_alt())
        .accessibility_role(Role::RadioGroup)
        .accessibility_label("Display setups");
    let Some(layout) = v.editor.current_layout() else {
        return scroll_x().child(well);
    };
    // The variant applying now: the exact one, else the "All displays" one.
    let matching = layout.matching_variant_index(setup);
    for (i, variant) in layout.variants.iter().enumerate() {
        let active = i == v.editor.variant;
        let current = matching == Some(i);
        let any = variant.display_setup.is_any();
        let displays = variant.display_setup.display_count().max(1);
        let name = if variant.name.is_empty() {
            variant.display_setup.short_name()
        } else {
            variant.name.clone()
        };
        let tooltip = if any {
            format!(
                "Applies on any display setup without its own arrangement{}",
                if current { " · active now" } else { "" }
            )
        } else {
            format!(
                "{} display{}{}",
                displays,
                if displays == 1 { "" } else { "s" },
                if current { " · connected now" } else { "" }
            )
        };
        well = well.child(
            div()
                .flex_row()
                .items_center()
                .gap(S6)
                .h(CONTROL_H_SM)
                .px(S8 + S2)
                .rounded(RADIUS_MD)
                .cursor(Cursor::Pointer)
                .flex_shrink_0()
                .when(active, |d| {
                    d.bg(color::thumb())
                        .shadow(Shadow::new(0., 1., 2., color::shadow()))
                })
                .when(!active, |d| d.hover(|s| s.bg(color::nav_hover())))
                .when(current, |d| {
                    d.child(div().w(6.).h(6.).rounded(3.).bg(color::success()))
                })
                .when(any, |d| {
                    d.child(icon_sized(
                        Icon::Display,
                        12.,
                        if active {
                            color::accent()
                        } else {
                            color::text_muted()
                        },
                    ))
                })
                .child(
                    text(name.clone())
                        .text_size(TEXT_SM)
                        .medium()
                        .nowrap()
                        .text_color(if active {
                            color::text_base()
                        } else {
                            color::text_muted()
                        }),
                )
                .tooltip(tooltip)
                .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                    this.editor.select_variant(i);
                    this.field_edit = None;
                }))
                .accessibility_role(Role::Radio)
                .accessibility_label(name)
                .accessibility_checked(active),
        );
    }
    scroll_x()
        .scrollbar(Scrollbar::Hidden)
        .min_w(0.)
        .flex_shrink(1.)
        .child(well)
}

/// The "All displays" toggle: accented while the selected arrangement
/// applies on every display setup, quiet otherwise.
fn all_displays_toggle(on: bool) -> Div {
    let (bg, fg) = if on {
        (color::accent_soft(), color::accent())
    } else {
        (color::surface_alt(), color::text_muted())
    };
    div()
        .id("all-displays-toggle")
        .track_layout()
        .flex_row()
        .items_center()
        .gap(S6)
        .h(CONTROL_H)
        .px(S12)
        .rounded(RADIUS_MD)
        .flex_shrink_0()
        .bg(bg)
        .cursor(Cursor::Pointer)
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.7))
        .child(icon_sized(Icon::Display, 14., fg))
        .child(
            text("All displays")
                .text_size(TEXT_MD)
                .medium()
                .text_color(fg)
                .nowrap(),
        )
        .tooltip(if on {
            "Applies on all displays — click to limit to this display setup"
        } else {
            "Apply this arrangement on any display setup, including when unplugged"
        })
        .accessibility_role(Role::Switch)
        .accessibility_label("All displays")
        .accessibility_checked(on)
}

/// A soft accent button, for the one suggested action of a row.
fn accent_button(glyph: Icon, label: &str) -> Div {
    div()
        .flex_row()
        .items_center()
        .gap(S6)
        .h(CONTROL_H)
        .px(S12)
        .rounded(RADIUS_MD)
        .flex_shrink_0()
        .bg(color::accent_soft())
        .cursor(Cursor::Pointer)
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.7))
        .child(icon_sized(glyph, 14., color::accent()))
        .child(
            text(label.to_string())
                .text_size(TEXT_MD)
                .medium()
                .text_color(color::accent())
                .nowrap(),
        )
        .accessibility_role(Role::Button)
        .accessibility_label(label.to_string())
}

fn add_window_button(v: &RootView, cx: &mut Context<RootView>, enabled: bool) -> Div {
    btn_enabled(
        Some(Icon::Plus),
        "Add Window",
        ButtonStyle::Secondary,
        enabled,
    )
    .id("add-window")
    .track_layout()
    .on_click_menu(app_menu(v, cx, add_window))
}

fn add_window(this: &mut RootView, app: String) {
    this.editor.add_window(&app);
    this.field_edit = None;
}

// MARK: - Empty canvas

/// The prompt over an empty arrangement: one click to a real start.
fn empty_prompt(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let has_variant = v.editor.current_variant().is_some();
    let mut actions = div().flex_row().flex_wrap().justify_center().gap(S8).child(
        btn_enabled(
            Some(Icon::Plus),
            "Add Window",
            ButtonStyle::Primary,
            has_variant,
        )
        .on_click_menu(app_menu(v, cx, add_window)),
    );
    for (i, (preset, label)) in QUICK_STARTS.into_iter().enumerate() {
        actions = actions.child(
            div()
                .id(format!("quick-start-{i}"))
                .flex_row()
                .items_center()
                .gap(S6)
                .h(CONTROL_H)
                .pl(S8)
                .pr(S12)
                .rounded(RADIUS_MD)
                .flex_shrink_0()
                .bg(color::surface())
                .border(1.)
                .border_color(color::border_muted())
                .cursor(Cursor::Pointer)
                .hover(|s| s.bg(color::surface_alt()))
                .active(|s| s.opacity(0.78))
                .when(!has_variant, |d| d.opacity(0.4).inert(true))
                .child(
                    svg(placement_preview(preset))
                        .w(22.)
                        .h(14.)
                        .text_color(color::accent()),
                )
                .child(
                    text(label)
                        .text_size(TEXT_MD)
                        .medium()
                        .text_color(color::text_base())
                        .nowrap(),
                )
                .accessibility_role(Role::Button)
                .accessibility_label(label)
                .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, cx| {
                    let apps = super::editor::starter_apps(&this.state.running_apps);
                    this.editor.fill_with_preset(preset, &apps);
                    this.field_edit = None;
                    cx.stop_propagation();
                })),
        );
    }
    div()
        .id("empty-arrangement")
        .items_center()
        .gap(S12)
        .max_w(520.)
        .px(S20)
        .py(S16)
        .rounded(RADIUS_LG + S4)
        .bg(color::bg_base())
        .border(1.)
        .border_color(color::border_weak())
        .shadow(Shadow::new(0., 8., 24., rgba(0x000000, 0.28)))
        .on_click(cx.listener(|_, _: &ClickEvent, cx| cx.stop_propagation()))
        .child(
            div()
                .items_center()
                .gap(S2)
                .child(
                    text("No windows in this arrangement")
                        .text_size(TEXT_MD + 1.)
                        .semibold()
                        .text_color(color::text_base()),
                )
                .child(
                    text("Add an app, or start from a ready-made split filled with your running apps.")
                        .text_size(TEXT_SM)
                        .text_color(color::text_muted())
                        .text_center(),
                ),
        )
        .child(actions)
}

/// Every tile of `preset` in one tiny SVG (the quick-start buttons).
fn placement_preview(preset: StarterPreset) -> String {
    let (w, h) = (22.0, 14.0);
    let mut rects = String::new();
    for &(x, y, tw, th) in preset.tiles() {
        rects.push_str(&format!(
            r#"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="1.2" fill="currentColor"/>"#,
            x / 100.0 * w + 1.0,
            y / 100.0 * h + 1.0,
            (tw / 100.0 * w - 2.0).max(1.0),
            (th / 100.0 * h - 2.0).max(1.0)
        ));
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{rects}</svg>"#
    )
}

// MARK: - Window chips

/// One chip per window of the variant (selects it), then `+`.
fn window_chips(v: &RootView, cx: &mut Context<RootView>) -> impl IntoElement {
    let windows: Vec<WindowRule> = v
        .editor
        .current_variant()
        .map(|variant| variant.windows.clone())
        .unwrap_or_default();
    let selected = v.editor.window;
    let mut row = div()
        .id("window-chips")
        .flex_row()
        .items_center()
        .gap(S6)
        .accessibility_role(Role::List)
        .accessibility_label("Windows");
    for (i, rule) in windows.iter().enumerate() {
        let active = selected == Some(i);
        let app = if rule.app.is_empty() {
            "Untitled".to_string()
        } else {
            rule.app.clone()
        };
        let size = size_label(rule);
        row = row.child(
            div()
                .key(format!("chip-{i}"))
                .flex_row()
                .items_center()
                .gap(S6)
                .h(24.)
                .px(S8)
                .rounded(RADIUS_MD)
                .flex_shrink_0()
                .border(1.)
                .border_color(if active {
                    color::accent()
                } else {
                    color::border_weak()
                })
                .bg(if active {
                    color::accent_soft()
                } else {
                    color::surface()
                })
                .cursor(Cursor::Pointer)
                .when(!active, |d| d.hover(|s| s.bg(color::surface_alt())))
                .child(
                    div()
                        .w(7.)
                        .h(7.)
                        .rounded(3.5)
                        .bg(tile_hue(i))
                        .flex_shrink_0(),
                )
                .child(
                    text(app.clone())
                        .text_size(TEXT_SM)
                        .medium()
                        .text_color(color::text_base())
                        .nowrap(),
                )
                .child(
                    text(size.clone())
                        .text_size(TEXT_XS)
                        .tabular_nums()
                        .text_color(color::text_faint())
                        .nowrap(),
                )
                .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                    this.editor.select_window(Some(i));
                    this.field_edit = None;
                }))
                .accessibility_role(Role::Button)
                .accessibility_label(format!("{app}, {size}"))
                .accessibility_selected(active),
        );
    }
    row = row.child(
        div()
            .w(24.)
            .h(24.)
            .rounded(RADIUS_MD)
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .border(1.)
            .border_color(color::border_weak())
            .cursor(Cursor::Pointer)
            .hover(|s| s.bg(color::surface_alt()))
            .child(icon_sized(Icon::Plus, 12., color::text_muted()))
            .tooltip("Add a window")
            .accessibility_role(Role::Button)
            .accessibility_label("Add a window")
            .on_click_menu(app_menu(v, cx, add_window)),
    );
    scroll_x().scrollbar(Scrollbar::Hidden).w_full().child(row)
}

// MARK: - Inspector

/// The selected window's app, title, screen and frame in two lines (or a
/// one-line hint when nothing is selected).
fn inspector(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let shell = div()
        .id("studio-inspector")
        .track_layout()
        .w_full()
        .px(S12)
        .py(S8 + S2)
        .gap(S8)
        .bg(color::surface())
        .rounded(RADIUS_LG)
        .border(1.)
        .border_color(color::border_weak())
        .shadow(Shadow::new(0., 1., 2., color::shadow_soft()));
    let Some(rule) = v.editor.current_window().cloned() else {
        return shell.child(
            div()
                .flex_row()
                .items_center()
                .gap(S12)
                .child(icon_sized(Icon::Window, 14., color::text_faint()))
                .child(
                    text("Click a tile on the canvas or a chip above to edit its app and geometry")
                        .text_size(TEXT_SM)
                        .text_color(color::text_muted())
                        .flex_1()
                        .min_w(0.)
                        .truncate(),
                )
                .child(add_window_button(v, cx, true)),
        );
    };
    let window_index = v.editor.window.unwrap_or(0);
    let screens = v
        .editor
        .current_variant()
        .map_or(1, |variant| variant.display_setup.display_count().max(1));

    let line1 = div()
        .flex_row()
        .items_center()
        .gap(S8)
        .child(
            div()
                .w(10.)
                .h(10.)
                .rounded(3.)
                .bg(tile_hue(window_index))
                .flex_shrink_0(),
        )
        .child(label("App"))
        .child(
            div()
                .flex_row()
                .items_center()
                .gap(S2)
                .flex_1()
                .min_w(0.)
                .max_w(240.)
                .child(
                    field(rule.app.clone(), "App name")
                        .flex_1()
                        .min_w(72.)
                        .accessibility_label("App")
                        .on_focus_change(RootView::focus_listener(cx))
                        .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                            let app = e.value.clone();
                            this.editor.update_window(|w| w.app = app);
                        })),
                )
                .child(
                    div()
                        .flex_row()
                        .items_center()
                        .gap(S2)
                        .h(CONTROL_H)
                        .px(S6)
                        .rounded(RADIUS_MD)
                        .flex_shrink_0()
                        .cursor(Cursor::Pointer)
                        .hover(|s| s.bg(color::surface_alt()))
                        .child(
                            text("Pick")
                                .text_size(TEXT_SM)
                                .medium()
                                .text_color(color::text_muted()),
                        )
                        .child(icon_sized(Icon::ChevronRight, 11., color::text_muted()).rotate(90.))
                        .tooltip("Choose a running or common app")
                        .accessibility_role(Role::Button)
                        .accessibility_label("Choose an app")
                        .on_click_menu(app_menu(v, cx, |this, app| {
                            this.editor.update_window(|w| w.app = app);
                        })),
                ),
        )
        .child(label("Title"))
        .child(
            field(rule.title.clone().unwrap_or_default(), "Any window")
                .flex_1()
                .min_w(72.)
                .max_w(200.)
                .tooltip("Optional. Only windows whose title contains this text.")
                .accessibility_label("Window title")
                .on_focus_change(RootView::focus_listener(cx))
                .on_input(cx.listener(|this: &mut RootView, e: &InputEvent, _| {
                    let title = e.value.clone();
                    this.editor.update_window(|w| {
                        w.title = (!title.trim().is_empty()).then_some(title);
                    });
                })),
        )
        .when(screens > 1, |d| {
            let labels: Vec<String> = (1..=screens).map(|n| n.to_string()).collect();
            let options: Vec<&str> = labels.iter().map(String::as_str).collect();
            d.child(label("Screen")).child(
                segmented_control(&options, (rule.screen.max(1) - 1) as usize, |i| {
                    cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                        this.editor.update_window(|w| w.screen = i as u32 + 1);
                    })
                })
                .tooltip("Which display of this setup"),
            )
        })
        .child(div().flex_1())
        .child(
            div()
                .id("remove-window")
                .track_layout()
                .w(CONTROL_H)
                .h(CONTROL_H)
                .rounded(RADIUS_MD)
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .cursor(Cursor::Pointer)
                .hover(|s| s.bg(color::danger_soft()))
                .active(|s| s.opacity(0.7))
                .child(icon_sized(Icon::Trash, 15., color::danger()))
                .tooltip("Remove this window (⌫)")
                .accessibility_role(Role::Button)
                .accessibility_label("Remove window")
                .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                    this.editor.delete_window();
                    this.field_edit = None;
                })),
        );

    let line2 = div()
        .flex_row()
        .items_center()
        .gap(S12)
        .child(placements(&rule, cx))
        .child(div().flex_1())
        .child(
            div()
                .id("frame-fields")
                .track_layout()
                .flex_row()
                .items_center()
                .gap(S6)
                .flex_shrink_0()
                .child(frame_field(v, cx, Field::X, "X", rule.x))
                .child(frame_field(v, cx, Field::Y, "Y", rule.y))
                .child(frame_field(v, cx, Field::W, "W", rule.width))
                .child(frame_field(v, cx, Field::H, "H", rule.height))
                .tooltip("Percent of the screen's usable area"),
        );

    shell.child(line1).child(line2)
}

fn label(title: &str) -> impl IntoElement {
    text(title.to_string())
        .text_size(TEXT_XS)
        .semibold()
        .text_color(color::text_faint())
        .nowrap()
        .flex_shrink_0()
}

/// One-click placements as mini icons in a recessed well.
fn placements(rule: &WindowRule, cx: &mut Context<RootView>) -> Div {
    let current = (rule.x, rule.y, rule.width, rule.height);
    let mut well = div()
        .flex_row()
        .items_center()
        .gap(S2)
        .p(S2)
        .rounded(RADIUS_MD + S2)
        .bg(color::surface_alt())
        .flex_shrink_0()
        .accessibility_role(Role::Group)
        .accessibility_label("Placements");
    for (i, placement) in Placement::ALL.into_iter().enumerate() {
        let active = same_rect(current, placement.rect());
        // A hairline between the groups: halves | full | thirds | quarters.
        if matches!(i, 4 | 5 | 8) {
            well = well.child(div().w(1.).h(14.).bg(color::border_muted()));
        }
        well = well.child(
            div()
                .w(22.)
                .h(CONTROL_H_SM)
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
                        .w(18.)
                        .text_color(if active {
                            color::accent()
                        } else {
                            color::text_muted()
                        }),
                )
                .tooltip(placement.label())
                .accessibility_role(Role::Button)
                .accessibility_label(placement.label())
                .accessibility_selected(active)
                .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                    this.editor.place_window(placement);
                    this.field_edit = None;
                })),
        );
    }
    well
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

/// A compact `X 50` percent field.
fn frame_field(
    v: &RootView,
    cx: &mut Context<RootView>,
    which: Field,
    title: &str,
    value: f64,
) -> Div {
    let shown = match &v.field_edit {
        Some((f, raw)) if *f == which => raw.clone(),
        _ => format_number(super::editor::round2(value)).replace(".000", ""),
    };
    div()
        .flex_row()
        .items_center()
        .gap(S4)
        .child(
            text(title.to_string())
                .text_size(TEXT_XS)
                .semibold()
                .text_color(color::text_faint())
                .w(9.),
        )
        .child(
            field(shown, "0")
                .w(42.)
                .px(S6)
                .tabular_nums()
                .text_right()
                .accessibility_label(format!("{title} percent"))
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

    #[test]
    fn quick_start_previews_are_valid_svg() {
        for (preset, label) in QUICK_STARTS {
            assert!(!label.is_empty());
            assert_eq!(preset.tiles().len(), preset.windows(&[]).len());
            assert!(prism::svg::parse(&placement_preview(preset)).is_some());
        }
    }
}
