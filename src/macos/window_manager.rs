//! Moving and resizing other apps' windows through the Accessibility API.

use crate::config::{DisplaySetup, Layout, Spacing};
use crate::state::LayoutApplyReport;

/// Applies the variant of `layout` (index `layout_index`) matching `setup`:
/// launches missing apps, moves/resizes their windows, and hides other apps
/// when `hide_others`. Main thread.
pub fn apply_layout(
    layout_index: usize,
    layout: &Layout,
    setup: &DisplaySetup,
    spacing: Spacing,
    hide_others: bool,
) -> LayoutApplyReport {
    // STUB
    let _ = (spacing, hide_others);
    LayoutApplyReport {
        layout_index,
        layout_name: layout.name.clone(),
        variant_name: layout.matching_variant(setup).map(|v| v.name.clone()),
        ..Default::default()
    }
}
