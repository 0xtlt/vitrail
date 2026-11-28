//! The four-step setup tour, over the whole window: welcome, window
//! access, a first layout (written with `WriteStarterConfig`, which also
//! fixes the missing-config first launch), and the shortcut to try it.

use prism::Div;
use prism::prelude::*;

use crate::config::StarterPreset;
use crate::state::{PermissionState, PlatformCommand};

use super::canvas::{gapped_tile, preview_gap, tiles_svg};
use super::controls::{
    ButtonStyle, btn, btn_icon, card, icon_button, segmented_control, setting_row, status_dot,
};
use super::editor::{TourStep, starter_apps};
use super::icons::{Icon, icon, icon_sized};
use super::keycaps::{TrayState, keycap_tray};
use super::tokens::{
    METRICS, RADIUS_LG, RADIUS_MD, S4, S6, S8, S12, S16, S24, TEXT_DISPLAY, TEXT_LG, TEXT_MD,
    TEXT_SM, TEXT_XS, color, tile_hue,
};
use super::{RootView, hotkey_tokens, permission_drag_supported, privacy_list_name};

const COLUMN_W: f32 = 520.0;
/// Presets the welcome showcase cycles through.
const SHOWCASE: [StarterPreset; 3] = [
    StarterPreset::SplitHalf,
    StarterPreset::Focus4060,
    StarterPreset::ThreeColumns,
];

pub fn overlay(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let Some(tour) = v.tour.as_ref() else {
        return div();
    };
    let step = tour.step;
    let content = match step {
        TourStep::Welcome => welcome(v, cx),
        TourStep::Access => access(v, cx),
        TourStep::FirstLayout => first_layout(v, cx),
        TourStep::Done => done(v, cx),
    };
    div()
        .absolute()
        .inset(0.)
        .z_index(10)
        .bg(color::bg_deep())
        .accessibility_role(Role::Dialog)
        .accessibility_label("Vitrail setup")
        .enter(Pose::fade())
        .transition(Transition::ease_out(200))
        .child(
            div()
                .flex_row()
                .items_center()
                .justify_end()
                .h(METRICS.header_h)
                .px(S16)
                .flex_shrink_0()
                .window_drag()
                .child(icon_button(Icon::Close, "Close setup").on_click(
                    cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.close_tour()),
                )),
        )
        .child(
            scroll().child(
                div().w_full().items_center().py(S16).child(
                    div()
                        .key(format!("tour-step-{}", step.index()))
                        .w_full()
                        .max_w(COLUMN_W)
                        .px(S16)
                        .gap(S24)
                        .enter(Pose::slide(16., 0.).opacity(0.))
                        .transition(Transition::ease_out(260))
                        .child(content),
                ),
            ),
        )
        .child(footer(v, step, cx))
}

fn footer(v: &RootView, step: TourStep, cx: &mut Context<RootView>) -> Div {
    let granted = v.state.status.accessibility == PermissionState::Granted;
    let (label, style) = match step {
        TourStep::Access if !granted => ("Continue", ButtonStyle::Secondary),
        TourStep::Done => ("Start using Vitrail", ButtonStyle::Primary),
        _ => ("Continue", ButtonStyle::Primary),
    };
    let mut dots = div().flex_row().gap(S6).items_center();
    for s in TourStep::ALL {
        let current = s == step;
        dots = dots.child(
            div()
                .h(6.)
                .w(if current { 18. } else { 6. })
                .rounded(3.)
                .bg(if current {
                    color::accent()
                } else {
                    color::border_muted()
                })
                .animate(220),
        );
    }
    div().w_full().items_center().flex_shrink_0().child(
        div()
            .w_full()
            .max_w(COLUMN_W)
            .h(72.)
            .px(S16)
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .w(140.)
                    .flex_row()
                    .child(if step.previous().is_some() {
                        btn("Back", ButtonStyle::Quiet)
                            .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                                if let Some(t) = this.tour.as_mut() {
                                    t.back()
                                }
                            }))
                            .into_element()
                    } else {
                        div().into_element()
                    }),
            )
            .child(dots.accessibility_label(format!(
                "Step {} of {}",
                step.index() + 1,
                TourStep::ALL.len()
            )))
            .child(
                div().w(140.).flex_row().justify_end().child(
                    btn_icon(Icon::ArrowRight, label, style)
                        .flex_row_reverse()
                        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            this.tour_continue()
                        })),
                ),
            ),
    )
}

fn heading(eyebrow: &str, title: &str, body: &str) -> Div {
    div()
        .gap(S8)
        .child(
            text(eyebrow.to_string())
                .text_size(TEXT_SM)
                .semibold()
                .uppercase()
                .tracking(0.6)
                .text_color(color::accent()),
        )
        .child(
            text(title.to_string())
                .text_size(TEXT_DISPLAY)
                .semibold()
                .leading(1.15)
                .text_color(color::text_base())
                .text_balance(),
        )
        .child(
            text(body.to_string())
                .text_size(TEXT_LG)
                .leading(1.45)
                .text_color(color::text_muted())
                .text_pretty(),
        )
}

// MARK: Step 1

fn welcome(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let showcase = v.tour.as_ref().map_or(0, |t| t.showcase) % SHOWCASE.len();
    let preset = SHOWCASE[showcase];
    let labels = ["Split", "Focus", "Columns"];
    div()
        .gap(S24)
        .child(heading(
            "Welcome to Vitrail",
            "Every window, right where you expect it.",
            "Save how your apps sit on each display setup, then bring the whole arrangement back with one shortcut.",
        ))
        .child(
            div()
                .items_center()
                .gap(S12)
                .child(desktop_showcase(preset.tiles()))
                .child(segmented_control(&labels, showcase, |i| {
                    cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                        if let Some(t) = this.tour.as_mut() {
                            t.showcase = i;
                        }
                    })
                })),
        )
}

/// A miniature desktop whose windows glide between presets.
fn desktop_showcase(tiles: &[(f64, f64, f64, f64)]) -> Div {
    let (w, h) = (360.0_f32, 225.0_f32);
    let bar = 9.0_f32;
    let desktop = (w as f64, (h - bar) as f64);
    let gap = preview_gap(
        crate::config::Spacing::percent(1.0),
        (1512.0, 957.0),
        desktop,
    );
    let names = ["Notes", "Safari", "Terminal"];
    let mut screen = div()
        .w(w)
        .h(h)
        .rounded(6.)
        .clip()
        .bg_linear_gradient(
            135.,
            [
                (rgb(0x4F7BF7), 0.0),
                (rgb(0x8B6CF2), 0.55),
                (rgb(0xF2A3B8), 1.0),
            ],
        )
        .child(
            div()
                .absolute()
                .left(0.)
                .top(0.)
                .w_full()
                .h(bar)
                .bg(rgba(0xFFFFFF, 0.4)),
        );
    for (i, name) in names.iter().enumerate() {
        // Unused slots fold away into the last tile, so windows glide.
        let tile = tiles
            .get(i)
            .copied()
            .unwrap_or_else(|| tiles.last().copied().unwrap_or((0.0, 0.0, 100.0, 100.0)));
        let f = gapped_tile((0.0, bar as f64), desktop, tile, gap);
        let visible = i < tiles.len();
        screen = screen.child(
            div()
                .key(format!("showcase-{i}"))
                .absolute()
                .left(f.x)
                .top(f.y)
                .w(f.w)
                .h(f.h)
                .rounded(4.)
                .bg(adaptive(rgba(0xFFFFFF, 0.95), rgba(0x26282E, 0.96)))
                .shadow(Shadow::new(0., 2., 8., rgba(0x000000, 0.25)))
                .opacity(if visible { 1. } else { 0. })
                .clip()
                .transition(Transition::spring(420))
                .child(
                    div()
                        .h(12.)
                        .flex_row()
                        .items_center()
                        .gap(3.)
                        .px(5.)
                        .bg(adaptive(rgb(0xEDEDF1), rgb(0x34363D)))
                        .child(div().w(5.).h(5.).rounded(2.5).bg(color::light_red()))
                        .child(div().w(5.).h(5.).rounded(2.5).bg(color::light_yellow()))
                        .child(div().w(5.).h(5.).rounded(2.5).bg(color::light_green())),
                )
                .child(
                    div()
                        .p(8.)
                        .gap(5.)
                        .child(
                            div()
                                .flex_row()
                                .items_center()
                                .gap(5.)
                                .child(div().w(7.).h(7.).rounded(2.).bg(tile_hue(i)))
                                .child(
                                    text(*name)
                                        .text_size(10.)
                                        .semibold()
                                        .text_color(color::text_base())
                                        .truncate(),
                                ),
                        )
                        .child(
                            div()
                                .h(3.)
                                .w(relative(0.7))
                                .rounded(1.5)
                                .bg(color::border_muted()),
                        )
                        .child(
                            div()
                                .h(3.)
                                .w(relative(0.5))
                                .rounded(1.5)
                                .bg(color::border_muted()),
                        ),
                ),
        );
    }
    div()
        .p(7.)
        .rounded(12.)
        .bg(rgb(0x0B0C0E))
        .shadow(Shadow::new(0., 12., 32., rgba(0x000000, 0.22)))
        .child(screen)
}

// MARK: Step 2

fn access(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let granted = v.state.status.accessibility == PermissionState::Granted;
    let point = |glyph: Icon, line: &str| {
        div()
            .flex_row()
            .items_start()
            .gap(S8)
            .child(div().pt(1.).child(icon(glyph, color::success())))
            .child(
                text(line.to_string())
                    .text_size(TEXT_MD)
                    .leading(1.4)
                    .text_color(color::text_muted())
                    .flex_1(),
            )
    };
    let status = if granted {
        div()
            .flex_row()
            .items_center()
            .gap(S8)
            .child(
                div()
                    .w(22.)
                    .h(22.)
                    .rounded(11.)
                    .bg(color::success())
                    .items_center()
                    .justify_center()
                    .child(icon_sized(Icon::Check, 14., Color::WHITE)),
            )
            .child(
                text("Access granted")
                    .text_size(TEXT_MD)
                    .medium()
                    .text_color(color::text_base()),
            )
            .key("access-granted")
            .enter(Pose::pop())
            .transition(Transition::spring(360))
    } else {
        div()
            .gap(S12)
            .child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(S8)
                    .child(
                        status_dot(color::warning())
                            .repeat(Pose::new().opacity(0.35), Transition::ease(900)),
                    )
                    .child(
                        text("Waiting for access…")
                            .text_size(TEXT_MD)
                            .medium()
                            .text_color(color::text_base()),
                    ),
            )
            .child(permission_steps())
            .child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(S8)
                    .child(
                        btn("Open System Settings", ButtonStyle::Primary).on_click(cx.listener(
                            |this: &mut RootView, _: &ClickEvent, _| {
                                this.send(PlatformCommand::OpenAccessibilitySettings)
                            },
                        )),
                    )
                    .child(
                        btn("Request Access", ButtonStyle::Secondary).on_click(cx.listener(
                            |this: &mut RootView, _: &ClickEvent, _| {
                                this.send(PlatformCommand::RequestAccessibility)
                            },
                        )),
                    )
                    .child(btn("Skip for now", ButtonStyle::Quiet).on_click(
                        cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.tour_continue()),
                    )),
            )
    };
    div()
        .gap(S24)
        .child(heading(
            "Step 2 · Window access",
            "Let Vitrail move your windows.",
            &format!(
                "macOS keeps window control behind a privacy switch. Turn Vitrail on in System Settings → Privacy & Security → {}; this page updates by itself.",
                privacy_list_name()
            ),
        ))
        .child(
            div()
                .gap(S12)
                .child(point(
                    Icon::Check,
                    "Moves and resizes only the windows of the apps in your layouts.",
                ))
                .child(point(
                    Icon::Check,
                    "No system changes: SIP stays on, nothing is injected into other apps.",
                ))
                .child(point(
                    Icon::Check,
                    "Window titles are read to match rules and never leave memory.",
                )),
        )
        .child(
            div()
                .p(S16)
                .rounded(RADIUS_LG)
                .bg(color::surface())
                .border(1.)
                .border_color(color::border_weak())
                .child(status),
        )
}

/// The two steps to grant access, with a preview of the floating guide's
/// draggable tile.
fn permission_steps() -> Div {
    let drag = permission_drag_supported();
    let list = privacy_list_name();
    let badge = |n: &str| {
        div()
            .w(20.)
            .h(20.)
            .rounded(10.)
            .flex_shrink_0()
            .bg(color::accent_soft())
            .items_center()
            .justify_center()
            .child(
                text(n.to_string())
                    .text_size(TEXT_XS)
                    .semibold()
                    .text_color(color::accent()),
            )
    };
    let row = |n: &str, body: Div| {
        div()
            .flex_row()
            .items_center()
            .gap(S8)
            .child(badge(n))
            .child(body.flex_1().min_w(0.))
    };
    let line = |s: String| {
        text(s)
            .text_size(TEXT_SM)
            .leading(1.35)
            .text_color(color::text_muted())
    };
    let second = if drag {
        div()
            .flex_row()
            .items_center()
            .gap(S8)
            .child(tile_preview())
            .child(div().flex_1().min_w(0.).child(line(format!(
                "Drag the Vitrail tile from the floating guide straight into “{list}” and toggle it on."
            ))))
    } else {
        div().child(line(format!(
            "Click + under “{list}”, choose Vitrail and toggle it on. The floating guide shows the way."
        )))
    };
    div()
        .gap(S8)
        .p(S12)
        .rounded(RADIUS_MD)
        .bg(color::surface_alt())
        .accessibility_label(if drag {
            "1. Click Open System Settings. 2. Drag the Vitrail tile from the floating guide into the list and toggle it on."
        } else {
            "1. Click Open System Settings. 2. Click plus under the list, choose Vitrail and toggle it on."
        })
        .child(row(
            "1",
            div().child(line("Click Open System Settings.".to_string())),
        ))
        .child(row("2", second))
}

/// A miniature of the guide's draggable tile.
fn tile_preview() -> Div {
    let mut grip = div().flex_row().gap(2.);
    for _ in 0..2 {
        let mut col = div().gap(2.);
        for _ in 0..3 {
            col = col.child(div().w(2.).h(2.).rounded(1.).bg(color::text_faint()));
        }
        grip = grip.child(col);
    }
    div()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .gap(S6)
        .pl(S4)
        .pr(S6)
        .h(28.)
        .rounded(RADIUS_MD)
        .bg(color::surface())
        .border(1.)
        .border_color(color::border_muted())
        .shadow(Shadow::new(0., 1., 3., rgba(0x000000, 0.08)))
        .inert(true)
        .child(
            div()
                .w(20.)
                .h(20.)
                .rounded(5.)
                .bg_linear_gradient(135., [(rgb(0x4F7BF7), 0.0), (rgb(0x8B6CF2), 1.0)]),
        )
        .child(
            div()
                .gap(0.)
                .child(
                    text("Vitrail")
                        .text_size(TEXT_XS)
                        .semibold()
                        .text_color(color::text_base()),
                )
                .child(
                    text("Drag me")
                        .text_size(9.)
                        .text_color(color::text_faint()),
                ),
        )
        .child(grip)
}

// MARK: Step 3

fn first_layout(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let tour = v.tour.as_ref();
    let chosen = tour.and_then(|t| t.preset);
    let setup_name = if v.state.status.current_setup.displays.is_empty() {
        "your display".to_string()
    } else {
        v.state.status.current_setup.short_name()
    };
    let apps = starter_apps(&v.state.running_apps);
    let fill: Vec<String> = apps
        .iter()
        .cloned()
        .chain(StarterPreset::FALLBACK_APPS.iter().map(|s| s.to_string()))
        .take(3)
        .collect();
    let existing = v.state.config.layouts.len();

    let mut column = div().gap(S16).child(heading(
        "Step 3 · First layout",
        "Pick a starting point.",
        &format!(
            "Built for {setup_name}{}. You can change everything later in Layouts.",
            if apps.is_empty() {
                String::new()
            } else {
                format!(", filled with {}", fill.join(", "))
            }
        ),
    ));

    if existing > 0 {
        column = column.child(preset_card(
            None,
            chosen.is_none(),
            "Keep my layouts",
            &format!(
                "You already have {existing} layout{}; nothing is overwritten.",
                if existing == 1 { "" } else { "s" }
            ),
            cx,
        ));
    }
    let presets = StarterPreset::ALL;
    for pair in presets.chunks(2) {
        let mut row = div().flex_row().gap(S12);
        for &preset in pair {
            row = row.child(
                preset_card(
                    Some(preset),
                    chosen == Some(preset),
                    preset.title(),
                    preset.summary(),
                    cx,
                )
                .flex_1(),
            );
        }
        column = column.child(row);
    }
    if existing > 0 && chosen.is_some() {
        column = column.child(
            text("Writing a starter replaces your current config file.")
                .text_size(TEXT_SM)
                .text_color(color::warning()),
        );
    }
    column
}

fn preset_card(
    preset: Option<StarterPreset>,
    selected: bool,
    title: &str,
    summary: &str,
    cx: &mut Context<RootView>,
) -> Div {
    let tiles: &[(f64, f64, f64, f64)] = preset.map_or(&[], |p| p.tiles());
    let preview = match preset {
        Some(StarterPreset::MinimalEmpty) | None => div()
            .w(96.)
            .h(60.)
            .rounded(RADIUS_MD)
            .bg(color::surface_alt())
            .border(1.)
            .border_color(color::border_muted())
            .border_dashed()
            .items_center()
            .justify_center()
            .child(icon(
                if preset.is_none() {
                    Icon::Check
                } else {
                    Icon::Plus
                },
                color::text_faint(),
            ))
            .into_element(),
        Some(_) => svg(tiles_svg(tiles, 96.0, 60.0, 2.0)).w(96.).into_element(),
    };
    div()
        .flex_row()
        .items_center()
        .gap(S12)
        .p(S12)
        .rounded(RADIUS_LG + S4)
        .bg(if selected {
            color::accent_soft()
        } else {
            color::surface()
        })
        .border(if selected { 2. } else { 1. })
        .border_color(if selected {
            color::accent()
        } else {
            color::border_weak()
        })
        .cursor(Cursor::Pointer)
        .when(!selected, |d| {
            d.hover(|s| s.border_color(color::border_muted()))
        })
        .animate(140)
        .accessibility_role(Role::Radio)
        .accessibility_checked(selected)
        .accessibility_label(title.to_string())
        .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
            if let Some(t) = this.tour.as_mut() {
                t.preset = preset;
            }
        }))
        .child(preview)
        .child(
            div()
                .flex_1()
                .min_w(0.)
                .gap(S4)
                .child(
                    text(title.to_string())
                        .text_size(TEXT_MD)
                        .semibold()
                        .text_color(color::text_base()),
                )
                .child(
                    text(summary.to_string())
                        .text_size(TEXT_SM)
                        .leading(1.3)
                        .text_color(color::text_muted()),
                ),
        )
}

// MARK: Step 4

fn done(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let tour = v.tour.as_ref();
    let first = v.state.config.layouts.first();
    let expected = tour
        .and_then(|t| t.preset)
        .filter(|p| *p != StarterPreset::MinimalEmpty);
    let hotkey = first
        .map(|l| l.hotkey.clone())
        .or_else(|| expected.map(|_| "alt+1".to_string()))
        .unwrap_or_default();
    let name = first.map(|l| l.name.clone()).unwrap_or_default();
    let tokens = hotkey_tokens(&hotkey);
    let has_layout = first.is_some() || expected.is_some();

    let mut column = div()
        .gap(S24)
        .child(
            div()
                .w(44.)
                .h(44.)
                .rounded(22.)
                .bg(color::success_soft())
                .items_center()
                .justify_center()
                .child(icon_sized(Icon::Check, 22., color::success()))
                .enter(Pose::pop())
                .transition(Transition::spring(420)),
        )
        .child(heading(
            "Step 4 · Ready",
            "You're all set.",
            if has_layout {
                "Press the shortcut from any app and your windows slide into place. Vitrail lives in the menu bar."
            } else {
                "Build your first layout in Layouts whenever you like. Vitrail lives in the menu bar."
            },
        ));

    if has_layout && !tokens.is_empty() {
        column = column.child(
            div()
                .flex_row()
                .items_center()
                .gap(S16)
                .p(S16)
                .rounded(RADIUS_LG)
                .bg(color::surface())
                .border(1.)
                .border_color(color::border_weak())
                .child(keycap_tray(&tokens, TrayState::Idle).inert(true))
                .child(
                    div()
                        .flex_1()
                        .gap(S4)
                        .child(
                            text(if name.is_empty() {
                                "Your first layout".to_string()
                            } else {
                                format!("Applies “{name}”")
                            })
                            .text_size(TEXT_MD)
                            .medium()
                            .text_color(color::text_base()),
                        )
                        .child(
                            text("Works from any app, any time.")
                                .text_size(TEXT_SM)
                                .text_color(color::text_muted()),
                        ),
                )
                .child(
                    btn_icon(Icon::Play, "Try it now", ButtonStyle::Secondary).on_click(
                        cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
                            this.apply_layout(0);
                            this.send(PlatformCommand::ShowHud { highlight: Some(0) });
                        }),
                    ),
                ),
        );
    }

    let login = v.state.status.launch_at_login;
    column.child(card(vec![
        setting_row(
            "Launch at login",
            Some("Keep your shortcuts ready after every restart.".to_string()),
            toggle(login)
                .accessibility_label("Launch at login")
                .on_change(cx.listener(|this: &mut RootView, e: &ChangeEvent, _| {
                    let on = e.checked();
                    this.state.status.launch_at_login = on;
                    this.send(PlatformCommand::SetLaunchAtLogin(on));
                })),
        )
        .into_element(),
    ]))
}
