//! The window shell: a deep-background sidebar (navigation + a quiet
//! status footer) and the raised, rounded content panel (sticky pane
//! header, optional warning banner, scrolling body, floating toast).

use prism::Div;
use prism::prelude::*;

use crate::state::PlatformCommand;
use crate::updater::CURRENT_VERSION;

use super::controls::{ButtonStyle, banner, btn, status_dot};
use super::icons::{Icon, icon, icon_sized};
use super::tokens::{
    METRICS, RADIUS_LG, RADIUS_SM, S2, S4, S6, S8, S12, S16, S20, TEXT_LG, TEXT_MD, TEXT_SM,
    TEXT_XS, color,
};
use super::{Pane, RootView, ToastTone, general_pane, layouts_pane, shortcuts_pane};

/// The left sidebar. `custom_chrome`: the traffic lights sit over it, so
/// its content starts below them.
pub fn sidebar(v: &RootView, custom_chrome: bool, cx: &mut Context<RootView>) -> Div {
    let top = if custom_chrome { METRICS.header_h } else { S12 };
    let mut nav = div().gap(S4).px(S12);
    for pane in Pane::ALL {
        nav = nav.child(nav_item(pane, v.pane == pane, cx));
    }
    div()
        .w(METRICS.sidebar_w)
        .flex_shrink_0()
        .pt(top)
        .window_drag()
        .accessibility_role(Role::Navigation)
        .child(nav)
        .child(div().flex_1())
        .child(sidebar_footer(v, cx))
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
    let body = match v.pane {
        Pane::Layouts => layouts_pane::render(v, cx),
        Pane::Shortcuts => shortcuts_pane::render(v, cx),
        Pane::General => general_pane::render(v, cx),
    };
    let wide = v.pane == Pane::Layouts;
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
                .child(pane_header(v, cx))
                .when_some(v.state.status.parse_warning.clone(), |d, warning| {
                    d.child(warning_banner(warning, cx))
                })
                .child(
                    scroll().child(
                        div()
                            .w_full()
                            .items_center()
                            .pt(METRICS.section_gap)
                            .pb(METRICS.section_gap * 2.)
                            .child(
                                div()
                                    .w_full()
                                    .max_w(if wide {
                                        METRICS.content_max + 160.
                                    } else {
                                        METRICS.content_max
                                    })
                                    .px(METRICS.card_edge)
                                    .gap(METRICS.section_gap)
                                    .child(body),
                            ),
                    ),
                )
                .when_some(v.toast.clone(), |d, toast| d.child(toast_view(toast))),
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
