//! The window shell: a master-detail sidebar (the layouts, then the
//! Shortcuts and General panes, then a quiet status footer) and the raised,
//! rounded content panel (sticky header, optional warning banner, body,
//! floating toast).

use prism::Div;
use prism::prelude::*;

use crate::config::Layout;
use crate::hotkeys_parse;
use crate::state::PlatformCommand;
use crate::updater::CURRENT_VERSION;

use super::controls::{ButtonStyle, banner, btn, status_dot};
use super::icons::{Icon, icon, icon_sized};
use super::tokens::{
    METRICS, RADIUS_LG, RADIUS_SM, S2, S4, S6, S8, S12, S16, S20, TEXT_LG, TEXT_MD, TEXT_SM,
    TEXT_XS, color,
};
use super::{Pane, RootView, ToastTone, general_pane, layouts_pane, shortcuts_pane};

/// Height of a layout row in the sidebar.
pub const SIDEBAR_ROW_H: f32 = 28.0;

/// The left sidebar. `custom_chrome`: the traffic lights sit over it, so
/// its content starts below them.
pub fn sidebar(v: &RootView, custom_chrome: bool, cx: &mut Context<RootView>) -> Div {
    let top = if custom_chrome { METRICS.header_h } else { S12 };
    let mut rows = div().gap(S2).px(S12).pb(S8);
    if v.editor.draft.layouts.is_empty() {
        rows = rows.child(new_layout_row(cx));
    }
    for (i, layout) in v.editor.draft.layouts.iter().enumerate() {
        rows = rows.child(layout_row(v, i, layout, cx));
    }
    let mut nav = div().gap(S2).px(S12).py(S8);
    for pane in [Pane::Shortcuts, Pane::General] {
        nav = nav.child(nav_item(pane, v.pane == pane, cx));
    }
    div()
        .w(METRICS.sidebar_w)
        .flex_shrink_0()
        .pt(top)
        .window_drag()
        .accessibility_role(Role::Navigation)
        .child(layouts_label(cx))
        .child(
            scroll()
                .scrollbar(Scrollbar::Overlay)
                .min_h(SIDEBAR_ROW_H)
                .child(rows),
        )
        .child(div().h(1.).mx(S20).bg(color::border_weak()).flex_shrink_0())
        .child(nav.flex_shrink_0())
        .child(sidebar_footer(v, cx).flex_shrink_0())
}

/// « Layouts » with a `+` that adds one.
fn layouts_label(cx: &mut Context<RootView>) -> Div {
    div()
        .flex_row()
        .items_center()
        .justify_between()
        .h(24.)
        .pl(S20)
        .pr(S12)
        .flex_shrink_0()
        .child(
            text("Layouts")
                .text_size(TEXT_XS)
                .semibold()
                .text_color(color::text_faint())
                .heading(2),
        )
        .child(
            div()
                .w(20.)
                .h(20.)
                .rounded(RADIUS_SM)
                .items_center()
                .justify_center()
                .cursor(Cursor::Pointer)
                .hover(|s| s.bg(color::nav_hover()))
                .active(|s| s.opacity(0.7))
                .child(icon_sized(Icon::Plus, 13., color::text_muted()))
                .tooltip("New layout")
                .accessibility_role(Role::Button)
                .accessibility_label("New layout")
                .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.add_layout())),
        )
}

/// One layout: a dot (green when it has an arrangement for the connected
/// displays), its name and its shortcut.
fn layout_row(v: &RootView, i: usize, layout: &Layout, cx: &mut Context<RootView>) -> Div {
    let active = v.pane == Pane::Layouts && v.editor.layout == i;
    let here = layout
        .matching_variant(&v.state.status.current_setup)
        .is_some();
    let name = if layout.name.is_empty() {
        "Untitled".to_string()
    } else {
        layout.name.clone()
    };
    let legend = if layout.hotkey.is_empty() {
        String::new()
    } else {
        hotkeys_parse::format_display(&layout.hotkey)
    };
    div()
        .id(format!("sidebar-layout-{i}"))
        .key(format!("layout-row-{i}"))
        .flex_row()
        .items_center()
        .gap(S8)
        .h(SIDEBAR_ROW_H)
        .px(S8)
        .rounded(RADIUS_SM + 2.)
        .cursor(Cursor::Pointer)
        .when(active, |d| d.bg(color::nav_active()))
        .when(!active, |d| d.hover(|s| s.bg(color::nav_hover())))
        .child(
            div()
                .w(7.)
                .h(7.)
                .rounded(3.5)
                .flex_shrink_0()
                .bg(if here {
                    color::success()
                } else {
                    color::border_muted()
                })
                .tooltip(if here {
                    "Ready for the connected displays"
                } else {
                    "No arrangement for the connected displays"
                }),
        )
        .child(
            text(name.clone())
                .text_size(TEXT_MD)
                .when(active, |t| t.medium())
                .text_color(if active {
                    color::text_base()
                } else {
                    color::text_muted()
                })
                .flex_1()
                .min_w(0.)
                .truncate(),
        )
        .when(!legend.is_empty(), |d| {
            d.child(
                text(legend.clone())
                    .text_size(TEXT_XS)
                    .tabular_nums()
                    .text_color(color::text_faint())
                    .nowrap()
                    .flex_shrink_0(),
            )
        })
        .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| this.select_layout(i)))
        .accessibility_role(Role::Tab)
        .accessibility_label(if legend.is_empty() {
            name
        } else {
            format!("{name}, {legend}")
        })
        .accessibility_selected(active)
}

fn new_layout_row(cx: &mut Context<RootView>) -> Div {
    div()
        .flex_row()
        .items_center()
        .gap(S8)
        .h(SIDEBAR_ROW_H)
        .px(S8)
        .rounded(RADIUS_SM + 2.)
        .cursor(Cursor::Pointer)
        .hover(|s| s.bg(color::nav_hover()))
        .child(icon_sized(Icon::Plus, 13., color::text_faint()))
        .child(
            text("New Layout")
                .text_size(TEXT_MD)
                .text_color(color::text_faint()),
        )
        .accessibility_role(Role::Button)
        .accessibility_label("New Layout")
        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.add_layout()))
}

fn nav_item(pane: Pane, active: bool, cx: &mut Context<RootView>) -> Div {
    let fg = if active {
        color::text_base()
    } else {
        color::text_muted()
    };
    div()
        .flex_row()
        .items_center()
        .gap(S8)
        .h(METRICS.row_h_compact)
        .px(S8)
        .rounded(RADIUS_SM)
        .cursor(Cursor::Pointer)
        .when(active, |d| d.bg(color::nav_active()))
        .when(!active, |d| d.hover(|s| s.bg(color::nav_hover())))
        .child(icon(pane.icon(), if active { color::accent() } else { fg }))
        .child(
            text(pane.title())
                .text_size(TEXT_MD)
                .when(active, |t| t.medium())
                .text_color(fg),
        )
        .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
            if this.pane != pane {
                this.pane = pane;
                this.field_edit = None;
            }
        }))
        .accessibility_role(Role::Tab)
        .accessibility_label(pane.title())
        .accessibility_selected(active)
}

fn sidebar_footer(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let setup = &v.state.status.current_setup;
    let setup_name = if setup.displays.is_empty() {
        "No display info".to_string()
    } else {
        setup.short_name()
    };
    let update = v.state.status.update_available.clone();
    let homebrew = v.state.status.is_homebrew;
    div()
        .px(S20)
        .pt(S4)
        .pb(S16)
        .gap(S6)
        .when_some(update, |d, release| {
            let url = release.url.clone();
            d.child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(S6)
                    .h(24.)
                    .px(S8)
                    .ml(-S8)
                    .rounded(RADIUS_SM)
                    .bg(color::accent_soft())
                    .cursor(Cursor::Pointer)
                    .hover(|s| s.opacity(0.85))
                    .child(status_dot(color::accent()))
                    .child(
                        text(format!("Update to {}", release.version))
                            .text_size(TEXT_SM)
                            .medium()
                            .text_color(color::accent()),
                    )
                    .accessibility_role(Role::Button)
                    .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, _| {
                        this.send(if homebrew {
                            PlatformCommand::BrewUpgrade
                        } else {
                            PlatformCommand::OpenUrl(url.clone())
                        });
                    })),
            )
        })
        .child(
            div()
                .flex_row()
                .items_center()
                .gap(S6)
                .child(icon_sized(Icon::Display, 14., color::text_faint()))
                .child(
                    text(setup_name)
                        .text_size(TEXT_SM)
                        .text_color(color::text_muted())
                        .truncate(),
                ),
        )
        .child(
            text(format!("Version {CURRENT_VERSION}"))
                .text_size(TEXT_XS)
                .tabular_nums()
                .text_color(color::text_faint()),
        )
}

/// The raised content panel.
pub fn content_panel(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let inset = METRICS.panel_inset;
    let studio = v.pane == Pane::Layouts;
    let header = if studio && v.editor.current_layout().is_some() {
        layouts_pane::studio_header(v, cx)
    } else {
        pane_header(v, cx)
    };
    let body = if studio {
        studio_body(v, cx)
    } else {
        let content = match v.pane {
            Pane::Shortcuts => shortcuts_pane::render(v, cx),
            _ => general_pane::render(v, cx),
        };
        div().flex_1().min_h(0.).child(
            scroll().child(
                div()
                    .w_full()
                    .items_center()
                    .pt(METRICS.section_gap)
                    .pb(METRICS.section_gap * 2.)
                    .child(
                        div()
                            .w_full()
                            .max_w(METRICS.content_max)
                            .px(METRICS.card_edge)
                            .gap(METRICS.section_gap)
                            .child(content),
                    ),
            ),
        )
    };
    div()
        .flex_1()
        .min_w(0.)
        .pt(inset)
        .pr(inset)
        .pb(inset)
        .child(
            div()
                .flex_1()
                .min_h(0.)
                .bg(color::bg_base())
                .rounded(RADIUS_LG)
                .border(1.)
                .border_color(color::border_weak())
                .shadow(Shadow::new(0., 1., 3., color::shadow_soft()))
                .clip()
                .child(header)
                .when_some(v.state.status.parse_warning.clone(), |d, warning| {
                    d.child(warning_banner(warning, cx))
                })
                .child(body)
                .when_some(v.toast.clone(), |d, toast| d.child(toast_view(toast))),
        )
}

/// The layout studio's body: as tall as the panel leaves (so the canvas
/// grows with the window), scrolling only below the studio's minimum.
fn studio_body(v: &RootView, cx: &mut Context<RootView>) -> Div {
    div()
        .id("studio-viewport")
        .flex_1()
        .min_h(0.)
        .on_layout(cx.listener(|this: &mut RootView, e: &LayoutEvent, _| {
            let h = e.frame.height;
            if (h - this.studio_body_h).abs() > 0.5 {
                this.studio_body_h = h;
            }
        }))
        .child(
            scroll().scrollbar(Scrollbar::Overlay).child(
                div()
                    .w_full()
                    .min_h(v.studio_body_h)
                    .child(layouts_pane::render(v, cx)),
            ),
        )
}

fn pane_header(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let dirty = v.is_dirty();
    div()
        .flex_row()
        .items_center()
        .justify_between()
        .h(METRICS.header_h)
        .flex_shrink_0()
        .pl(METRICS.gutter)
        .pr(S16)
        .border_bottom(1., color::border_weak())
        .window_drag()
        .child(
            text(v.pane.title())
                .text_size(TEXT_LG)
                .medium()
                .text_color(color::text_base())
                .heading(1),
        )
        .when(dirty, |d| {
            d.child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(S8)
                    .child(
                        div()
                            .flex_row()
                            .items_center()
                            .gap(S6)
                            .pr(S4)
                            .child(status_dot(color::warning()))
                            .child(
                                text("Unsaved changes")
                                    .text_size(TEXT_SM)
                                    .text_color(color::text_muted()),
                            ),
                    )
                    .child(btn("Revert", ButtonStyle::Quiet).on_click(
                        cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.revert()),
                    ))
                    .child(
                        btn("Save", ButtonStyle::Primary)
                            .tooltip("Save (⌘S)")
                            .on_click(
                                cx.listener(|this: &mut RootView, _: &ClickEvent, _| this.save()),
                            ),
                    ),
            )
        })
}

fn warning_banner(warning: String, cx: &mut Context<RootView>) -> Div {
    let mut lines = warning.lines();
    let first = lines.next().unwrap_or_default().to_string();
    let rest: Vec<&str> = lines.collect();
    let more = (!rest.is_empty()).then(|| {
        if rest.len() == 1 {
            rest[0].to_string()
        } else {
            format!("{} (+{} more)", rest[0], rest.len() - 1)
        }
    });
    div().flex_shrink_0().px(METRICS.card_edge).pt(S12).child(
        banner(
            Icon::Warning,
            color::warning(),
            color::warning_soft(),
            format!("Config file warning: {first}"),
            more,
        )
        .child(
            btn("Open Config", ButtonStyle::Secondary).on_click(cx.listener(
                |this: &mut RootView, _: &ClickEvent, _| this.send(PlatformCommand::OpenConfigFile),
            )),
        ),
    )
}

fn toast_view(toast: super::UiToast) -> Div {
    let (glyph, tone) = match toast.tone {
        ToastTone::Success => (Icon::Check, color::success()),
        ToastTone::Info => (Icon::Sparkles, color::accent()),
        ToastTone::Warning => (Icon::Warning, color::warning()),
        ToastTone::Error => (Icon::Warning, color::danger()),
    };
    div()
        .absolute()
        .left(0.)
        .right(0.)
        .bottom(S20)
        .items_center()
        .hit_test(false)
        .child(
            div()
                .key(format!("toast-{}", toast.id))
                .flex_row()
                .items_center()
                .gap(S8)
                .max_w(520.)
                .min_h(36.)
                .pl(S12)
                .pr(S16)
                .py(S6)
                .rounded(18.)
                .bg(adaptive(rgba(0x1C1C21, 0.92), rgba(0x2E3038, 0.96)))
                .border(1.)
                .border_color(rgba(0xFFFFFF, 0.08))
                .shadow(Shadow::new(0., 8., 24., rgba(0x000000, 0.25)))
                .backdrop_blur(20.)
                .enter(Pose::slide(0., 10.).opacity(0.).scale(0.97))
                .exit(Pose::slide(0., 6.).opacity(0.))
                .transition(Transition::spring(320))
                .accessibility_role(Role::Status)
                .child(icon(glyph, tone))
                .child(
                    div()
                        .gap(S2)
                        .min_w(0.)
                        .child(
                            text(toast.title)
                                .text_size(TEXT_MD)
                                .medium()
                                .text_color(Color::WHITE)
                                .truncate(),
                        )
                        .when_some(toast.message, |d, m| {
                            d.child(
                                text(m)
                                    .text_size(TEXT_SM)
                                    .text_color(rgba(0xFFFFFF, 0.65))
                                    .line_clamp(2),
                            )
                        }),
                ),
        )
}
