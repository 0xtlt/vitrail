//! The Prism UI: configurator window (layouts, canvas, hotkeys, settings,
//! first-launch onboarding). Wave 1 ships a placeholder root view.

use prism::prelude::*;

use crate::state::AppBridge;

/// Configurator window size (points).
pub const WINDOW_SIZE: (f32, f32) = (980.0, 680.0);

/// The root view of the configurator window.
pub struct RootView {
    pub bridge: AppBridge,
}

impl RootView {
    pub fn new(bridge: AppBridge) -> Self {
        Self { bridge }
    }
}

impl Render for RootView {
    fn render(&mut self, _cx: &mut Context<Self>) -> impl IntoElement {
        // STUB: the real configurator.
        let layouts = self.bridge.with_state(|s| s.config.layouts.len());
        screen("Vitrail").child(
            div()
                .p(24.)
                .gap(8.)
                .child(text("Vitrail").text_size(24.))
                .child(text(format!("{layouts} layouts"))),
        )
    }
}

/// Builds the root entity (`Application::run`'s init closure).
pub fn root(cx: &mut App, bridge: AppBridge) -> Entity<RootView> {
    cx.new_entity(move |_| RootView::new(bridge))
}
