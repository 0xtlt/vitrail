//! Monochrome 16 pt line icons, drawn in `currentColor` so a view's
//! `text_color` paints them (and they follow dark mode).

use prism::Picture;
use prism::prelude::*;

use super::tokens::METRICS;

/// The icons the configurator uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Layouts,
    General,
    Shortcuts,
    Accessibility,
    Display,
    Plus,
    Trash,
    Check,
    Play,
    Refresh,
    Sparkles,
    Close,
    ChevronRight,
    ArrowRight,
    Folder,
    Document,
    Warning,
    Window,
    Keyboard,
    Copy,
    Download,
    Pencil,
}

impl Icon {
    /// The SVG body (inside a 16 × 16 view box).
    fn body(self) -> &'static str {
        match self {
            Icon::Layouts => {
                r#"<rect x="2" y="2.5" width="12" height="11" rx="2"/><path d="M8 2.5v11M8 8h6"/>"#
            }
            Icon::General => {
                r#"<path d="M2.5 5h6M11.5 5h2M2.5 11h2M7.5 11h6"/><circle cx="10" cy="5" r="1.5"/><circle cx="6" cy="11" r="1.5"/>"#
            }
            Icon::Shortcuts => {
                r#"<path d="M6 6V4.5A1.5 1.5 0 1 0 4.5 6H6Zm0 0h4m-4 0v4m4-4V4.5A1.5 1.5 0 1 1 11.5 6H10Zm0 0v4m0 0h1.5A1.5 1.5 0 1 1 10 11.5V10Zm0 0H6m0 0v1.5A1.5 1.5 0 1 1 4.5 10H6Z"/>"#
            }
            Icon::Accessibility => {
                r#"<circle cx="8" cy="8" r="6"/><circle cx="8" cy="5.2" r=".9" fill="currentColor"/><path d="M5 7l3 .6L11 7M8 7.6v2.2L6.5 12.2M8 9.8l1.5 2.4"/>"#
            }
            Icon::Display => {
                r#"<rect x="1.75" y="2.5" width="12.5" height="8.5" rx="1.5"/><path d="M6 13.5h4M8 11v2.5"/>"#
            }
            Icon::Plus => r#"<path d="M8 3.5v9M3.5 8h9"/>"#,
            Icon::Trash => {
                r#"<path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8a1 1 0 0 0 1 .9h3.8a1 1 0 0 0 1-.9l.6-8"/>"#
            }
            Icon::Check => r#"<path d="M3.5 8.5l3 3 6-7"/>"#,
            Icon::Play => {
                r#"<path d="M5 3.8v8.4a.6.6 0 0 0 .9.5l6.6-4.2a.6.6 0 0 0 0-1L5.9 3.3a.6.6 0 0 0-.9.5Z"/>"#
            }
            Icon::Refresh => r#"<path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3"/>"#,
            Icon::Sparkles => {
                r#"<path d="M7 2.5l1.1 3.2 3.2 1.1-3.2 1.1L7 11.1 5.9 7.9 2.7 6.8l3.2-1.1L7 2.5ZM12 10l.5 1.5 1.5.5-1.5.5L12 14l-.5-1.5L10 12l1.5-.5L12 10Z"/>"#
            }
            Icon::Close => r#"<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>"#,
            Icon::ChevronRight => r#"<path d="M6.5 4l4 4-4 4"/>"#,
            Icon::ArrowRight => r#"<path d="M3 8h10M9 4l4 4-4 4"/>"#,
            Icon::Folder => {
                r#"<path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h2.6l1.4 1.5h5A1.5 1.5 0 0 1 14 6v5.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7Z"/>"#
            }
            Icon::Document => {
                r#"<path d="M4 2.5h5l3 3v8H4v-11Z"/><path d="M9 2.5v3h3M6 9h4M6 11h3"/>"#
            }
            Icon::Warning => {
                r#"<path d="M8 2.5l6 10.5H2L8 2.5Z"/><path d="M8 6.5v3"/><circle cx="8" cy="11.3" r=".6" fill="currentColor"/>"#
            }
            Icon::Window => {
                r#"<rect x="2" y="3" width="12" height="10" rx="1.5"/><path d="M2 6h12"/>"#
            }
            Icon::Keyboard => {
                r#"<rect x="1.5" y="4" width="13" height="8" rx="1.5"/><path d="M4 6.5h.01M6.5 6.5h.01M9 6.5h.01M11.5 6.5h.01M5 9.5h6"/>"#
            }
            Icon::Copy => {
                r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5V4a1.5 1.5 0 0 0-1.5-1.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5"/>"#
            }
            Icon::Download => r#"<path d="M8 2.5v8M4.5 7L8 10.5 11.5 7M3 13.5h10"/>"#,
            Icon::Pencil => {
                r#"<path d="M10.5 3l2.5 2.5L6 12.5l-3.2.7.7-3.2L10.5 3ZM9 4.5L11.5 7"/>"#
            }
        }
    }

    /// The full SVG document.
    pub fn markup(self) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
            self.body()
        )
    }
}

/// `icon` at `size` points, painted in `color`.
pub fn icon_sized(icon: Icon, size: f32, color: Color) -> Picture {
    svg(icon.markup())
        .w(size)
        .h(size)
        .flex_shrink_0()
        .text_color(color)
        .tint(color)
}

/// `icon` at the standard 16 pt.
pub fn icon(icon: Icon, color: Color) -> Picture {
    icon_sized(icon, METRICS.icon, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_a_parsable_svg() {
        for icon in [
            Icon::Layouts,
            Icon::General,
            Icon::Shortcuts,
            Icon::Accessibility,
            Icon::Display,
            Icon::Plus,
            Icon::Trash,
            Icon::Check,
            Icon::Play,
            Icon::Refresh,
            Icon::Sparkles,
            Icon::Close,
            Icon::ChevronRight,
            Icon::ArrowRight,
            Icon::Folder,
            Icon::Document,
            Icon::Warning,
            Icon::Window,
            Icon::Keyboard,
            Icon::Copy,
            Icon::Download,
            Icon::Pencil,
        ] {
            assert!(
                prism::svg::parse(&icon.markup()).is_some(),
                "{icon:?} does not parse"
            );
        }
    }
}
