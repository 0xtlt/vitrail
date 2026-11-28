//! Low-profile scissor keycaps resting in a recessed tray: a rounded top
//! face with a lighter top edge, a darker 2 pt skirt and a soft drop
//! shadow. A pressed cap sinks into its skirt.

use prism::Div;
use prism::prelude::*;

use super::tokens::{RADIUS_LG, RADIUS_MD, S2, S4, S6, S8, TEXT_SM, TEXT_XS, color};

/// Skirt height of a resting cap.
const SKIRT: f32 = 2.0;
const CAP_H: f32 = 20.0;

/// One keycap.
pub fn keycap(label: impl Into<String>, pressed: bool) -> Div {
    let label = label.into();
    let wide = label.chars().count() > 1;
    div()
        .rounded(RADIUS_MD)
        .bg(color::key_skirt())
        .flex_shrink_0()
        // The face rests on the skirt; pressing sinks it by the skirt height.
        .pb(if pressed { 0.5 } else { SKIRT })
        .mt(if pressed { SKIRT - 0.5 } else { 0. })
        .shadow(if pressed {
            Shadow::new(0., 0., 1., color::shadow())
        } else {
            Shadow::new(0., 1., 2., color::shadow())
        })
        .animate(90)
        .child(
            div()
                .min_w(CAP_H + 2.)
                .h(CAP_H)
                .px(if wide { S6 } else { S4 })
                .rounded(RADIUS_MD - 1.)
                .bg(if pressed {
                    color::key_face_pressed()
                } else {
                    color::key_face()
                })
                .border_top(1., color::key_edge())
                .items_center()
                .justify_center()
                .child(
                    text(label)
                        .text_size(TEXT_SM)
                        .medium()
                        .text_color(color::key_text())
                        .nowrap(),
                ),
        )
}

/// Caps side by side (`⌥` `1`).
pub fn keycap_row(tokens: &[String], pressed: bool) -> Div {
    div()
        .flex_row()
        .items_center()
        .gap(S4)
        .children(tokens.iter().map(|t| keycap(t.clone(), pressed)))
}

/// What a tray shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    /// The hotkey, at rest.
    Idle,
    /// Listening for a combination: caps sink, a live badge shows.
    Recording,
}

/// The recessed tray holding a hotkey's caps. Empty `tokens` shows
/// « Record Shortcut ». Clickable when given `.on_click`.
pub fn keycap_tray(tokens: &[String], state: TrayState) -> Div {
    let recording = state == TrayState::Recording;
    let mut tray = div()
        .flex_row()
        .items_center()
        .gap(S8)
        .min_h(30.)
        .px(S4)
        .py(S2)
        .rounded(RADIUS_LG)
        .bg(color::surface_alt())
        .border(1.)
        .border_color(if recording {
            color::accent()
        } else {
            color::border_weak()
        })
        .shadow(Shadow::new(0., 1., 2., color::shadow_soft()).inset())
        .cursor(Cursor::Pointer)
        .hover(|s| s.border_color(color::border_muted()))
        .flex_shrink_0()
        .accessibility_role(Role::Button);

    if recording {
        tray = tray.child(
            div()
                .flex_row()
                .items_center()
                .gap(S4)
                .pl(S4)
                .child(
                    div()
                        .w(6.)
                        .h(6.)
                        .rounded(3.)
                        .bg(color::danger())
                        .repeat(Pose::new().opacity(0.25), Transition::ease(700)),
                )
                .child(
                    text("Press keys…")
                        .text_size(TEXT_XS)
                        .medium()
                        .text_color(color::text_muted())
                        .nowrap(),
                ),
        );
    }
    if tokens.is_empty() {
        if !recording {
            tray = tray.child(
                text("Record Shortcut")
                    .text_size(TEXT_SM)
                    .medium()
                    .text_color(color::text_faint())
                    .px(S4)
                    .nowrap(),
            );
        }
    } else {
        tray = tray.child(keycap_row(tokens, recording));
    }
    tray.accessibility_label(if recording {
        "Recording shortcut".to_string()
    } else if tokens.is_empty() {
        "Record shortcut".to_string()
    } else {
        format!("Shortcut {}", tokens.concat())
    })
}
