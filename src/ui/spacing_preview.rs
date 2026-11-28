//! A miniature Mac display (16:10 glass bezel, wallpaper, translucent menu
//! bar, three tiny windows with traffic lights) whose gaps are computed with
//! the engine's own tile math, so it shows the spacing setting exactly.

use prism::Div;
use prism::prelude::*;

use crate::config::{DisplaySetup, Spacing};

use super::canvas::{Frame, gapped_tile, preview_gap};
use super::tokens::{RADIUS_SM, S2, color};

/// The preview screen (inside the bezel), 16:10.
pub const SCREEN: (f32, f32) = (256.0, 160.0);
const BEZEL: f32 = 6.0;
const MENU_BAR: f32 = 7.0;
/// The real macOS menu bar, in points.
const REAL_MENU_BAR: f64 = 25.0;

/// The tiles the preview arranges: a main window and two stacked ones.
pub const PREVIEW_TILES: [(f64, f64, f64, f64); 3] = [
    (0.0, 0.0, 55.0, 100.0),
    (55.0, 0.0, 45.0, 50.0),
    (55.0, 50.0, 45.0, 50.0),
];

/// The real size of the display the preview stands for: the current
/// setup's primary display, else a 14" MacBook.
pub fn reference_display(setup: &DisplaySetup) -> (f64, f64) {
    setup
        .displays
        .iter()
        .find(|d| d.is_primary)
        .or(setup.displays.first())
        .map(|d| (d.frame.width, d.frame.height))
        .filter(|&(w, h)| w > 0.0 && h > 0.0)
        .unwrap_or((1512.0, 982.0))
}

/// The three window frames on a `desktop`-sized area for `spacing` on a
/// `real`-sized display (menu bar excluded on both).
pub fn preview_frames(spacing: Spacing, real: (f64, f64), desktop: (f64, f64)) -> Vec<Frame> {
    let usable = (real.0, (real.1 - REAL_MENU_BAR).max(1.0));
    let gap = preview_gap(spacing, usable, desktop);
    PREVIEW_TILES
        .iter()
        .map(|&tile| gapped_tile((0.0, 0.0), desktop, tile, gap))
        .collect()
}

/// The miniature display.
pub fn spacing_preview(spacing: Spacing, real: (f64, f64)) -> Div {
    let desktop = (SCREEN.0 as f64, (SCREEN.1 - MENU_BAR) as f64);
    let frames = preview_frames(spacing, real, desktop);
    let mut screen = div()
        .w(SCREEN.0)
        .h(SCREEN.1)
        .rounded(3.)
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
                .h(MENU_BAR)
                .bg(rgba(0xFFFFFF, 0.42))
                .flex_row()
                .items_center()
                .gap(4.)
                .px(6.)
                .child(div().w(4.).h(4.).rounded(2.).bg(rgba(0x000000, 0.55)))
                .child(div().w(10.).h(2.).rounded(1.).bg(rgba(0x000000, 0.35)))
                .child(div().w(8.).h(2.).rounded(1.).bg(rgba(0x000000, 0.25)))
                .child(div().flex_1())
                .child(div().w(12.).h(2.).rounded(1.).bg(rgba(0x000000, 0.35))),
        );
    for (i, f) in frames.iter().enumerate() {
        screen = screen.child(mini_window(i, f, MENU_BAR));
    }

    div()
        .items_center()
        .child(
            div()
                .p(BEZEL)
                .rounded(10.)
                .bg(rgb(0x0B0C0E))
                .border(1.)
                .border_color(rgba(0xFFFFFF, 0.10))
                .shadow(Shadow::new(0., 6., 16., rgba(0x000000, 0.22)))
                .child(screen),
        )
        // The stand.
        .child(
            div()
                .w(34.)
                .h(10.)
                .bg_linear_gradient(180., [(rgb(0xB9BBC2), 0.0), (rgb(0x9C9EA6), 1.0)]),
        )
        .child(div().w(84.).h(4.).rounded(2.).bg(rgb(0xA9ABB3)))
        .accessibility_label(format!("Preview of {} spacing", spacing.to_toml_string()))
}

fn mini_window(index: usize, f: &Frame, top: f32) -> Div {
    let (body, bar, line) = (
        adaptive(rgba(0xFFFFFF, 0.94), rgba(0x26282E, 0.96)),
        adaptive(rgb(0xEDEDF1), rgb(0x34363D)),
        adaptive(rgba(0x000000, 0.10), rgba(0xFFFFFF, 0.12)),
    );
    let light = |c: Color| div().w(3.5).h(3.5).rounded(1.75).bg(c);
    div()
        .absolute()
        .left(f.x)
        .top(f.y + top)
        .w(f.w)
        .h(f.h)
        .rounded(RADIUS_SM - 1.)
        .bg(body)
        .border(0.5)
        .border_color(rgba(0x000000, 0.18))
        .shadow(Shadow::new(0., 1.5, 4., rgba(0x000000, 0.22)))
        .clip()
        .animate(180)
        .child(
            div()
                .h(8.)
                .bg(bar)
                .flex_row()
                .items_center()
                .gap(2.)
                .px(3.)
                .child(light(color::light_red()))
                .child(light(color::light_yellow()))
                .child(light(color::light_green())),
        )
        .child(
            div()
                .p(5.)
                .gap(S2 + 1.)
                .child(div().h(2.5).w(relative(0.55)).rounded(1.).bg(line))
                .child(div().h(2.5).w(relative(0.8)).rounded(1.).bg(line))
                .when(index == 0, |d| {
                    d.child(div().h(2.5).w(relative(0.65)).rounded(1.).bg(line))
                        .child(div().h(2.5).w(relative(0.4)).rounded(1.).bg(line))
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::{desk_setup, macbook_setup};

    #[test]
    fn reference_display_is_the_primary_one() {
        assert_eq!(reference_display(&macbook_setup()), (1512.0, 982.0));
        assert_eq!(reference_display(&desk_setup()), (3008.0, 1692.0));
        assert_eq!(reference_display(&DisplaySetup::default()), (1512.0, 982.0));
    }

    #[test]
    fn more_spacing_means_wider_gaps() {
        let desktop = (256.0, 153.0);
        let real = (1512.0, 982.0);
        let tight = preview_frames(Spacing::pixels(0.0), real, desktop);
        let loose = preview_frames(Spacing::percent(3.0), real, desktop);
        // No spacing: neighbours touch and tiles reach the edges.
        assert!((tight[1].x - (tight[0].x + tight[0].w)).abs() < 0.01);
        assert!(tight[0].x.abs() < 0.01);
        let gap = loose[1].x - (loose[0].x + loose[0].w);
        assert!(gap > 3.0, "3 % of the smaller side, scaled: {gap}");
        // Edges get a full gap, like the engine.
        assert!((loose[0].x - gap).abs() < 0.01);
        // Vertical neighbours are one gap apart too.
        let vgap = loose[2].y - (loose[1].y + loose[1].h);
        assert!((vgap - gap).abs() < 0.01);
    }
}
