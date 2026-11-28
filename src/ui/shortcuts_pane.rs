//! Every layout's global shortcut in a tactile keycap tray (click to record
//! a new one, saved at once), and the in-app shortcuts.

use prism::prelude::*;
use prism::{Div, Element};

use super::controls::{badge, content_row, pill, row_text, section, setting_row};
use super::keycaps::{TrayState, keycap_row, keycap_tray};
use super::tokens::{METRICS, S8, S12, TEXT_SM, color};
use super::{Pane, RootView, hotkey_tokens};

/// The in-app shortcuts: keys and what they do.
pub const APP_SHORTCUTS: [(&[&str], &str); 4] = [
    (&["⌘", "S"], "Save changes"),
    (&["⌘", ","], "Open Vitrail"),
    (&["Esc"], "Cancel recording"),
    (&["⌫"], "Remove the selected window"),
];

pub fn render(v: &RootView, cx: &mut Context<RootView>) -> Div {
    let setup = v.setup();
    let layouts = &v.editor.draft.layouts;
    let rows: Vec<Element> = if layouts.is_empty() {
        vec![
            content_row(
                text("No layouts yet. Add one in Layouts, then give it a shortcut here.")
                    .text_size(TEXT_SM)
                    .text_color(color::text_muted()),
            )
            .into_element(),
        ]
    } else {
        layouts
            .iter()
            .enumerate()
            .map(|(i, layout)| {
                let recording = v.recording.as_ref().is_some_and(|r| r.layout == i);
                let tokens = hotkey_tokens(&layout.hotkey);
                let available = layout.matching_variant(&setup).is_some();
                let notice = v
                    .hotkey_notice
                    .as_ref()
                    .filter(|(n, _)| *n == i)
                    .map(|(_, m)| m.clone());
                let description = notice.unwrap_or_else(|| {
                    if recording {
                        "Press the new combination. Esc cancels.".to_string()
                    } else {
                        variants_summary(layout)
                    }
                });
                div()
                    .flex_row()
                    .items_center()
                    .gap(S12)
                    .min_h(METRICS.row_h_described)
                    .px(METRICS.row_px)
                    .py(S8)
                    .child(row_text(
                        if layout.name.is_empty() {
                            "Untitled layout".to_string()
                        } else {
                            layout.name.clone()
                        },
                        Some(description),
                    ))
                    .child(if available {
                        pill("Available here", color::success(), color::success_soft())
                    } else {
                        badge("Not on these displays")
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
                                this.start_recording(i, Pane::Shortcuts)
                            },
                        )),
                    )
                    .into_element()
            })
            .collect()
    };

    let reference: Vec<Element> = APP_SHORTCUTS
        .iter()
        .map(|(keys, what)| {
            let tokens: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
            setting_row(*what, None, keycap_row(&tokens, false)).into_element()
        })
        .collect();

    div()
        .w_full()
        .gap(METRICS.section_gap)
        .child(section("Layout Shortcuts", None, rows))
        .child(section("In Vitrail", None, reference))
}

/// "2 display setups", "All displays", "2 display setups · All displays".
pub(crate) fn variants_summary(layout: &crate::config::Layout) -> String {
    let any = layout.any_variant_index().is_some();
    let specific = layout
        .variants
        .iter()
        .filter(|v| !v.display_setup.is_any())
        .count();
    let count = format!(
        "{specific} display setup{}",
        if specific == 1 { "" } else { "s" }
    );
    match (specific, any) {
        (0, true) => crate::config::DisplaySetup::ANY_NAME.to_string(),
        (_, true) => format!("{count} · {}", crate::config::DisplaySetup::ANY_NAME),
        _ => count,
    }
}
