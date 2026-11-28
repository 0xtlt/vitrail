//! The design system's building blocks: sections, rows, buttons, segmented
//! controls, status dots, pills and fields. Rows never react to the pointer;
//! only the controls in them do.

use prism::prelude::*;
use prism::{Div, Element, TextInput};

use super::icons::{Icon, icon, icon_sized};
use super::tokens::{
    CONTROL_H, CONTROL_H_SM, METRICS, RADIUS_LG, RADIUS_MD, RADIUS_SM, S2, S4, S6, S8, S12,
    TEXT_MD, TEXT_SM, TEXT_XS, color,
};

/// Button looks. One `Primary` per screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Quiet,
    Danger,
}

/// A button. Add `.on_click(…)`; pass `enabled: false` for a dimmed,
/// inert one.
pub fn btn(label: impl Into<String>, style: ButtonStyle) -> Div {
    btn_with(None, label.into(), style, true)
}

/// A button with a leading icon.
pub fn btn_icon(glyph: Icon, label: impl Into<String>, style: ButtonStyle) -> Div {
    btn_with(Some(glyph), label.into(), style, true)
}

/// A button that may be disabled.
pub fn btn_enabled(
    glyph: Option<Icon>,
    label: impl Into<String>,
    style: ButtonStyle,
    enabled: bool,
) -> Div {
    btn_with(glyph, label.into(), style, enabled)
}

fn btn_with(glyph: Option<Icon>, label: String, style: ButtonStyle, enabled: bool) -> Div {
    let (bg, fg, border) = match style {
        ButtonStyle::Primary => (Some(color::accent()), color::on_accent(), None),
        ButtonStyle::Secondary => (
            Some(color::surface()),
            color::text_base(),
            Some(color::border_muted()),
        ),
        ButtonStyle::Quiet => (None, color::text_muted(), None),
        ButtonStyle::Danger => (Some(color::danger_soft()), color::danger(), None),
    };
    let hover_bg = match style {
        ButtonStyle::Primary => None,
        ButtonStyle::Secondary | ButtonStyle::Quiet => Some(color::surface_alt()),
        ButtonStyle::Danger => Some(color::danger_soft()),
    };
    let hover_fg = match style {
        ButtonStyle::Quiet => Some(color::text_base()),
        _ => None,
    };
    div()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(S6)
        .h(CONTROL_H)
        .px(S12)
        .rounded(RADIUS_MD)
        .flex_shrink_0()
        .when_some(bg, |d, bg| d.bg(bg))
        .when_some(border, |d, c| d.border(1.).border_color(c))
        .when(style == ButtonStyle::Secondary, |d| {
            d.shadow(Shadow::new(0., 1., 1., color::shadow_soft()))
        })
        .when(enabled, |d| {
            d.cursor(Cursor::Pointer)
                .hover(move |s| {
                    let s = match hover_bg {
                        Some(c) => s.bg(c),
                        None => s.opacity(0.9),
                    };
                    match hover_fg {
                        Some(c) => s.text_color(c),
                        None => s,
                    }
                })
                .active(|s| s.opacity(0.78))
        })
        .when(!enabled, |d| d.opacity(0.4).inert(true))
        .when_some(glyph, |d, g| d.child(icon_sized(g, 14., fg)))
        .child(
            text(label.clone())
                .text_size(TEXT_MD)
                .medium()
                .text_color(fg)
                .nowrap(),
        )
        .accessibility_role(Role::Button)
        .accessibility_label(label)
}

/// A square, quiet icon-only button.
pub fn icon_button(glyph: Icon, label: impl Into<String>) -> Div {
    let label = label.into();
    div()
        .w(CONTROL_H)
        .h(CONTROL_H)
        .rounded(RADIUS_MD)
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor(Cursor::Pointer)
        .hover(|s| s.bg(color::surface_alt()))
        .active(|s| s.opacity(0.7))
        .child(icon(glyph, color::text_muted()))
        .accessibility_role(Role::Button)
        .accessibility_label(label.clone())
        .tooltip(label)
}

/// An 8 pt status dot.
pub fn status_dot(c: Color) -> Div {
    div()
        .w(METRICS.dot)
        .h(METRICS.dot)
        .rounded(METRICS.dot / 2.)
        .bg(c)
        .flex_shrink_0()
}

/// A small tinted pill (`● Current`).
pub fn pill(label: impl Into<String>, tone: Color, soft: Color) -> Div {
    div()
        .flex_row()
        .items_center()
        .gap(S4)
        .h(18.)
        .px(S6)
        .rounded(RADIUS_SM)
        .bg(soft)
        .flex_shrink_0()
        .child(div().w(6.).h(6.).rounded(3.).bg(tone).flex_shrink_0())
        .child(
            text(label)
                .text_size(TEXT_XS)
                .medium()
                .text_color(tone)
                .nowrap(),
        )
}

/// A neutral badge (`2 variants`).
pub fn badge(label: impl Into<String>) -> Div {
    div()
        .h(18.)
        .px(S6)
        .rounded(RADIUS_SM)
        .bg(color::surface_alt())
        .justify_center()
        .flex_shrink_0()
        .child(
            text(label)
                .text_size(TEXT_XS)
                .medium()
                .text_color(color::text_muted())
                .nowrap()
                .tabular_nums(),
        )
}

/// A 1 pt separator inset to the row text.
pub fn hairline() -> Div {
    div()
        .h(1.)
        .ml(METRICS.row_px)
        .bg(color::border_weak())
        .flex_shrink_0()
}

/// A raised card holding rows, with hairlines between them.
pub fn card(rows: Vec<Element>) -> Div {
    let count = rows.len();
    let mut card = div()
        .w_full()
        .bg(color::surface())
        .rounded(RADIUS_LG)
        .border(1.)
        .border_color(color::border_weak())
        .shadow(Shadow::new(0., 1., 2., color::shadow_soft()))
        .clip();
    for (i, row) in rows.into_iter().enumerate() {
        card = card.child(row);
        if i + 1 < count {
            card = card.child(hairline());
        }
    }
    card
}

/// A section: a label on the text rail, an optional right-aligned
/// accessory, then a card of rows.
pub fn section(title: impl Into<String>, accessory: Option<Element>, rows: Vec<Element>) -> Div {
    div()
        .w_full()
        .gap(METRICS.label_gap)
        .child(section_header(title, accessory))
        .child(card(rows))
}

/// A section label row (also used above free-form content).
pub fn section_header(title: impl Into<String>, accessory: Option<Element>) -> Div {
    div()
        .flex_row()
        .items_center()
        .justify_between()
        .min_h(20.)
        .px(METRICS.row_px)
        .child(
            text(title)
                .text_size(TEXT_SM)
                .semibold()
                .text_color(color::text_muted()),
        )
        .when_some(accessory, |d, a| d.child(a))
}

/// A settings row: title (and description) on the rail, control on the right.
pub fn setting_row(
    title: impl Into<String>,
    description: Option<String>,
    control: impl IntoElement,
) -> Div {
    let described = description.is_some();
    div()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(S12)
        .min_h(if described {
            METRICS.row_h_described
        } else {
            METRICS.row_h
        })
        .px(METRICS.row_px)
        .py(S8)
        .child(row_text(title, description))
        .child(
            div()
                .flex_row()
                .items_center()
                .gap(S8)
                .flex_shrink_0()
                .child(control),
        )
}

/// The title + description column of a row.
pub fn row_text(title: impl Into<String>, description: Option<String>) -> Div {
    div()
        .flex_1()
        .gap(S2)
        .min_w(0.)
        .child(
            text(title)
                .text_size(TEXT_MD)
                .medium()
                .text_color(color::text_base()),
        )
        .when_some(description, |d, desc| {
            d.child(
                text(desc)
                    .text_size(TEXT_SM)
                    .text_color(color::text_muted())
                    .leading(1.3),
            )
        })
}

/// A free-form row (custom content padded like a setting row).
pub fn content_row(content: impl IntoElement) -> Div {
    div().w_full().px(METRICS.row_px).py(S12).child(content)
}

/// A pill segmented control in a recessed well. `on_select(i)` builds the
/// handler of option `i`.
pub fn segmented_control(
    options: &[&str],
    selected: usize,
    on_select: impl Fn(usize) -> Handler<ClickEvent>,
) -> Div {
    let mut well = div()
        .flex_row()
        .items_center()
        .gap(S2)
        .p(S2)
        .rounded(RADIUS_MD + S2)
        .bg(color::surface_alt())
        .flex_shrink_0()
        .accessibility_role(Role::RadioGroup);
    for (i, label) in options.iter().enumerate() {
        let active = i == selected;
        well = well.child(
            div()
                .h(CONTROL_H_SM)
                .px(S12)
                .rounded(RADIUS_MD)
                .items_center()
                .justify_center()
                .cursor(Cursor::Pointer)
                .animate(140)
                .when(active, |d| {
                    d.bg(color::thumb())
                        .shadow(Shadow::new(0., 1., 2., color::shadow()))
                })
                .when(!active, |d| d.hover(|s| s.bg(color::nav_hover())))
                .child(
                    text(label.to_string())
                        .text_size(TEXT_SM)
                        .medium()
                        .nowrap()
                        .text_color(if active {
                            color::text_base()
                        } else {
                            color::text_muted()
                        }),
                )
                .on_click(on_select(i))
                .accessibility_role(Role::Radio)
                .accessibility_label(label.to_string())
                .accessibility_checked(active),
        );
    }
    well
}

/// A text field in the design's well style.
pub fn field(value: impl Into<String>, placeholder: impl Into<String>) -> TextInput {
    text_input()
        .value(value)
        .placeholder(placeholder)
        .h(CONTROL_H)
        .px(S8)
        .rounded(RADIUS_MD)
        .bg(color::surface_alt())
        .border(1.)
        .border_color(color::border_weak())
        .text_size(TEXT_MD)
        .text_color(color::text_base())
        .focus(|s| s.border_color(color::accent()))
}

/// A compact numeric field with a leading label (`X 50`).
pub fn numeric_field(label: &str, input: TextInput) -> Div {
    div()
        .flex_row()
        .items_center()
        .gap(S4)
        .child(
            text(label.to_string())
                .text_size(TEXT_XS)
                .semibold()
                .text_color(color::text_faint())
                .w(10.),
        )
        .child(input.w(56.).tabular_nums().text_right())
}

/// An inline banner (warnings, notes).
pub fn banner(glyph: Icon, tone: Color, soft: Color, title: String, body: Option<String>) -> Div {
    div()
        .flex_row()
        .items_start()
        .gap(S8)
        .px(METRICS.row_px)
        .py(S8 + S2)
        .rounded(RADIUS_LG)
        .bg(soft)
        .child(div().pt(1.).child(icon(glyph, tone)))
        .child(
            div()
                .flex_1()
                .gap(S2)
                .child(
                    text(title)
                        .text_size(TEXT_MD)
                        .medium()
                        .text_color(color::text_base()),
                )
                .when_some(body, |d, b| {
                    d.child(
                        text(b)
                            .text_size(TEXT_SM)
                            .text_color(color::text_muted())
                            .line_clamp(3),
                    )
                }),
        )
}

/// Empty-state block: icon, title, message, actions.
pub fn empty_state(glyph: Icon, title: &str, message: &str, actions: Vec<Element>) -> Div {
    div()
        .w_full()
        .items_center()
        .gap(S8)
        .py(METRICS.section_gap * 2.)
        .px(METRICS.gutter)
        .child(
            div()
                .w(40.)
                .h(40.)
                .rounded(RADIUS_LG + S2)
                .bg(color::surface_alt())
                .items_center()
                .justify_center()
                .child(icon_sized(glyph, 20., color::text_muted())),
        )
        .child(
            text(title.to_string())
                .text_size(TEXT_MD + 1.)
                .semibold()
                .text_color(color::text_base()),
        )
        .child(
            text(message.to_string())
                .text_size(TEXT_SM)
                .text_color(color::text_muted())
                .text_center()
                .max_w(360.),
        )
        .child(div().flex_row().gap(S8).pt(S8).children(actions))
}
