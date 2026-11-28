//! The interactive multi-display layout canvas: every display of a variant
//! drawn in its real arrangement on a dark stage, every window rule as a
//! tile you can click, drag (across screens too) and resize on the 5 % grid.
//!
//! The coordinate math is pure and tested; the views below only place what
//! it computes, in stage points.

use prism::Div;
use prism::prelude::*;

use crate::config::{DisplaySetup, Spacing, WindowRule};
use crate::geometry::{self, Rect};

use super::RootView;
use super::editor::{MIN_TILE, SNAP, clamp_rule, geometry_label, snap};
use super::tokens::{RADIUS_MD, RADIUS_SM, S2, S4, S6, S12, TEXT_XS, color, tile_hue};

/// The stage never gets shorter than this; it grows with the window (its
/// real size comes from `on_layout`).
pub const STAGE_MIN_H: f32 = 220.0;
/// Before the first layout pass reports the real size.
pub const DEFAULT_STAGE: (f32, f32) = (600.0, 300.0);
const STAGE_PAD: f32 = 24.0;
const CAPTION_H: f32 = 22.0;
/// Visual gap between neighbouring displays.
const DISPLAY_GAP: f32 = 10.0;
const BEZEL: f32 = 3.0;
const HANDLE: f32 = 9.0;
/// What a display without a usable frame is drawn as.
const FALLBACK_DISPLAY: (f64, f64) = (1512.0, 982.0);

/// A box in stage points (top-left origin).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Frame {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }

    fn inset(&self, by: f32) -> Frame {
        Frame::new(
            self.x + by,
            self.y + by,
            (self.w - 2. * by).max(1.),
            (self.h - 2. * by).max(1.),
        )
    }
}

/// One display on the stage.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayBox {
    /// 1-based screen index (`WindowRule::screen`).
    pub screen: u32,
    pub name: String,
    /// The bezel.
    pub bezel: Frame,
    /// The screen inside the bezel (what tiles are relative to).
    pub area: Frame,
    /// The display's real size in points.
    pub real: (f64, f64),
}

/// Lays the displays of `setup` out on a `stage`-sized box, in their real
/// arrangement, scaled to fit (with room for captions underneath).
pub fn display_boxes(setup: &DisplaySetup, stage: (f32, f32)) -> Vec<DisplayBox> {
    let mut frames: Vec<(String, Rect)> = Vec::new();
    for d in &setup.displays {
        let frame = if d.frame.is_empty() {
            let right = frames.iter().map(|(_, f)| f.max_x()).fold(0.0, f64::max);
            Rect::new(right, 0.0, FALLBACK_DISPLAY.0, FALLBACK_DISPLAY.1)
        } else {
            d.frame
        };
        frames.push((d.name.clone(), frame));
    }
    if frames.is_empty() {
        frames.push((
            "Display".into(),
            Rect::new(0.0, 0.0, FALLBACK_DISPLAY.0, FALLBACK_DISPLAY.1),
        ));
    }
    let min_x = frames
        .iter()
        .map(|(_, f)| f.min_x())
        .fold(f64::MAX, f64::min);
    let min_y = frames
        .iter()
        .map(|(_, f)| f.min_y())
        .fold(f64::MAX, f64::min);
    let max_x = frames
        .iter()
        .map(|(_, f)| f.max_x())
        .fold(f64::MIN, f64::max);
    let max_y = frames
        .iter()
        .map(|(_, f)| f.max_y())
        .fold(f64::MIN, f64::max);
    let (bw, bh) = ((max_x - min_x).max(1.0), (max_y - min_y).max(1.0));

    let avail_w = (stage.0 - 2. * STAGE_PAD).max(40.) as f64;
    let avail_h = (stage.1 - 2. * STAGE_PAD - CAPTION_H).max(40.) as f64;
    let scale = (avail_w / bw).min(avail_h / bh);
    let (cw, ch) = (bw * scale, bh * scale);
    let ox = (stage.0 as f64 - cw) / 2.0;
    let oy = STAGE_PAD as f64 + (avail_h - ch) / 2.0;
    let half_gap = if frames.len() > 1 {
        DISPLAY_GAP / 2.
    } else {
        0.
    };

    frames
        .into_iter()
        .enumerate()
        .map(|(i, (name, f))| {
            let bezel = Frame::new(
                (ox + (f.x - min_x) * scale) as f32 + half_gap,
                (oy + (f.y - min_y) * scale) as f32 + half_gap,
                (f.width * scale) as f32 - 2. * half_gap,
                (f.height * scale) as f32 - 2. * half_gap,
            );
            DisplayBox {
                screen: i as u32 + 1,
                name,
                bezel,
                area: bezel.inset(BEZEL),
                real: (f.width, f.height),
            }
        })
        .collect()
}

/// Captions an "All displays" preview: the connected displays stand in
/// for whatever is plugged in when the layout applies.
pub fn label_all_displays(boxes: &mut [DisplayBox]) {
    if let [only] = boxes {
        only.name = "All displays (preview)".into();
        return;
    }
    for display in boxes {
        display.name = format!("Display {} (all displays)", display.screen);
    }
}

/// The box of screen `screen` (out of range → the first one).
pub fn box_for(boxes: &[DisplayBox], screen: u32) -> Option<&DisplayBox> {
    boxes
        .iter()
        .find(|b| b.screen == screen)
        .or_else(|| boxes.first())
}

/// A rule's raw tile on its display (no gap).
pub fn tile_frame(display: &DisplayBox, rule: &WindowRule) -> Frame {
    let a = display.area;
    Frame::new(
        a.x + a.w * rule.x as f32 / 100.,
        a.y + a.h * rule.y as f32 / 100.,
        a.w * rule.width as f32 / 100.,
        a.h * rule.height as f32 / 100.,
    )
}

/// The gap a [`Spacing`] makes on a `preview`-sized picture of a display
/// whose real usable size is `real` (both in points).
pub fn preview_gap(spacing: Spacing, real: (f64, f64), preview: (f64, f64)) -> f64 {
    if real.0 <= 0.0 || preview.0 <= 0.0 {
        return 0.0;
    }
    let real_gap = geometry::spacing_pixels(spacing, Rect::new(0.0, 0.0, real.0, real.1));
    real_gap * preview.0 / real.0
}

/// A tile as Vitrail would place it, gaps included
/// ([`geometry::tile_frame`] on the preview).
pub fn gapped_tile(
    origin: (f64, f64),
    size: (f64, f64),
    tile: (f64, f64, f64, f64),
    gap: f64,
) -> Frame {
    let visible = Rect::new(0.0, 0.0, size.0, size.1);
    // With a top-left `visible` at the origin and `primary_height` equal to
    // its height, the Accessibility frame is already top-left based.
    let f = geometry::tile_frame(visible, size.1, tile.0, tile.1, tile.2, tile.3, gap);
    Frame::new(
        (origin.0 + f.x) as f32,
        (origin.1 + f.y) as f32,
        f.width.max(1.0) as f32,
        f.height.max(1.0) as f32,
    )
}

/// A rule's tile with the configured spacing.
pub fn spaced_tile_frame(display: &DisplayBox, rule: &WindowRule, spacing: Spacing) -> Frame {
    let a = display.area;
    let size = (a.w as f64, a.h as f64);
    let gap = preview_gap(spacing, display.real, size);
    gapped_tile(
        (a.x as f64, a.y as f64),
        size,
        (rule.x, rule.y, rule.width, rule.height),
        gap,
    )
}

/// `start` dragged by `(dx, dy)` stage points: snapped to the grid, moved
/// to the display under the tile's center.
pub fn moved_rule(start: &WindowRule, boxes: &[DisplayBox], dx: f32, dy: f32) -> WindowRule {
    let Some(from) = box_for(boxes, start.screen) else {
        return start.clone();
    };
    let t = tile_frame(from, start);
    let (nx, ny) = (t.x + dx, t.y + dy);
    let (cx, cy) = (nx + t.w / 2., ny + t.h / 2.);
    let target = boxes
        .iter()
        .find(|b| b.area.contains(cx, cy))
        .unwrap_or(from);
    let mut rule = start.clone();
    rule.screen = target.screen;
    rule.x = snap(((nx - target.area.x) / target.area.w * 100.) as f64, SNAP);
    rule.y = snap(((ny - target.area.y) / target.area.h * 100.) as f64, SNAP);
    clamp_rule(&mut rule);
    rule
}

/// A resize handle around the selected tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

impl Handle {
    pub const ALL: [Handle; 8] = [
        Handle::NW,
        Handle::N,
        Handle::NE,
        Handle::E,
        Handle::SE,
        Handle::S,
        Handle::SW,
        Handle::W,
    ];

    /// Which edges it moves: `(left, top, right, bottom)`.
    fn edges(self) -> (bool, bool, bool, bool) {
        match self {
            Handle::N => (false, true, false, false),
            Handle::S => (false, false, false, true),
            Handle::E => (false, false, true, false),
            Handle::W => (true, false, false, false),
            Handle::NE => (false, true, true, false),
            Handle::NW => (true, true, false, false),
            Handle::SE => (false, false, true, true),
            Handle::SW => (true, false, false, true),
        }
    }

    /// Where it sits on a tile, as fractions of its width and height.
    fn anchor(self) -> (f32, f32) {
        match self {
            Handle::N => (0.5, 0.),
            Handle::S => (0.5, 1.),
            Handle::E => (1., 0.5),
            Handle::W => (0., 0.5),
            Handle::NE => (1., 0.),
            Handle::NW => (0., 0.),
            Handle::SE => (1., 1.),
            Handle::SW => (0., 1.),
        }
    }

    fn cursor(self) -> Cursor {
        match self {
            Handle::N | Handle::S => Cursor::ResizeVertical,
            Handle::E | Handle::W => Cursor::ResizeHorizontal,
            Handle::NE | Handle::SW => Cursor::ResizeNeSw,
            Handle::NW | Handle::SE => Cursor::ResizeNwSe,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Handle::N => "Resize top edge",
            Handle::S => "Resize bottom edge",
            Handle::E => "Resize right edge",
            Handle::W => "Resize left edge",
            Handle::NE => "Resize top right corner",
            Handle::NW => "Resize top left corner",
            Handle::SE => "Resize bottom right corner",
            Handle::SW => "Resize bottom left corner",
        }
    }
}

/// The handle's center on a tile frame.
pub fn handle_center(tile: Frame, handle: Handle) -> (f32, f32) {
    let (fx, fy) = handle.anchor();
    (tile.x + tile.w * fx, tile.y + tile.h * fy)
}

/// `start` resized by dragging `handle` by `(dx, dy)` stage points on
/// `display`: moved edges snap to the grid, every side stays ≥ 5 %.
pub fn resized_rule(
    start: &WindowRule,
    handle: Handle,
    display: &DisplayBox,
    dx: f32,
    dy: f32,
) -> WindowRule {
    let dxp = (dx / display.area.w * 100.) as f64;
    let dyp = (dy / display.area.h * 100.) as f64;
    let (mut l, mut t) = (start.x, start.y);
    let (mut r, mut b) = (start.x + start.width, start.y + start.height);
    let (ml, mt, mr, mb) = handle.edges();
    if ml {
        l = snap(l + dxp, SNAP).clamp(0.0, r - MIN_TILE);
    }
    if mr {
        r = snap(r + dxp, SNAP).clamp(l + MIN_TILE, 100.0);
    }
    if mt {
        t = snap(t + dyp, SNAP).clamp(0.0, b - MIN_TILE);
    }
    if mb {
        b = snap(b + dyp, SNAP).clamp(t + MIN_TILE, 100.0);
    }
    let mut rule = start.clone();
    rule.x = l;
    rule.y = t;
    rule.width = r - l;
    rule.height = b - t;
    clamp_rule(&mut rule);
    rule
}

/// A 10 % dot grid over a `w` × `h` screen.
fn dot_grid(w: f32, h: f32) -> String {
    let mut dots = String::new();
    for i in 1..10 {
        for j in 1..10 {
            dots.push_str(&format!(
                r#"<circle cx="{:.1}" cy="{:.1}" r="0.8"/>"#,
                w * i as f32 / 10.,
                h * j as f32 / 10.
            ));
        }
    }
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.1}" height="{h:.1}" viewBox="0 0 {w:.1} {h:.1}" fill="#FFFFFF" fill-opacity="0.16">{dots}</svg>"##
    )
}

// MARK: - Drag state

/// What a canvas drag does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    Move,
    Resize(Handle),
}

/// A drag in progress: the tile as it was when the drag started.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasDrag {
    pub window: usize,
    pub start: WindowRule,
    pub kind: DragKind,
}

impl RootView {
    /// The display setup the selected variant was captured on (the
    /// connected one for an "All displays" variant).
    pub(crate) fn canvas_setup(&self) -> DisplaySetup {
        self.editor
            .current_variant()
            .map(|v| v.display_setup.clone())
            .filter(|s| !s.is_any() && !s.displays.is_empty())
            .unwrap_or_else(|| self.state.status.current_setup.clone())
    }

    pub(crate) fn canvas_boxes(&self) -> Vec<DisplayBox> {
        let mut boxes = display_boxes(&self.canvas_setup(), self.stage_size);
        if self
            .editor
            .current_variant()
            .is_some_and(|v| v.display_setup.is_any())
        {
            label_all_displays(&mut boxes);
        }
        boxes
    }

    fn on_tile_drag(&mut self, window: usize, kind: DragKind, e: &DragEvent) {
        match e.phase {
            DragPhase::Start => {
                let Some(rule) = self
                    .editor
                    .current_variant()
                    .and_then(|v| v.windows.get(window))
                    .cloned()
                else {
                    return;
                };
                self.editor.select_window(Some(window));
                self.drag = Some(CanvasDrag {
                    window,
                    start: rule,
                    kind,
                });
            }
            DragPhase::Move | DragPhase::End => {
                let Some(drag) = self.drag.clone() else {
                    return;
                };
                let boxes = self.canvas_boxes();
                let (dx, dy) = (e.translation.x, e.translation.y);
                let rule = match drag.kind {
                    DragKind::Move => moved_rule(&drag.start, &boxes, dx, dy),
                    DragKind::Resize(handle) => match box_for(&boxes, drag.start.screen) {
                        Some(display) => resized_rule(&drag.start, handle, display, dx, dy),
                        None => drag.start.clone(),
                    },
                };
                self.editor.set_window(drag.window, rule);
                if e.phase == DragPhase::End {
                    self.drag = None;
                }
            }
            DragPhase::Cancel => {
                if let Some(drag) = self.drag.take() {
                    self.editor.set_window(drag.window, drag.start);
                }
            }
        }
    }
}

// MARK: - Views

/// The stage with every display and tile of the selected variant. It fills
/// the height its parent gives it (at least [`STAGE_MIN_H`]); an empty
/// variant shows `empty` (the quick-start prompt) over the displays.
pub fn canvas(v: &RootView, cx: &mut Context<RootView>, empty: Option<Div>) -> Div {
    let boxes = v.canvas_boxes();
    let spacing = v.editor.draft.spacing;
    let windows: Vec<WindowRule> = v
        .editor
        .current_variant()
        .map(|variant| variant.windows.clone())
        .unwrap_or_default();
    let selected = v.editor.window;

    let mut stage = div()
        .id("layout-stage")
        .w_full()
        .flex_1()
        .min_h(STAGE_MIN_H)
        .rounded(RADIUS_MD + 2.)
        .bg(color::stage())
        .border(1.)
        .border_color(color::stage_border())
        .clip()
        .on_layout(cx.listener(|this: &mut RootView, e: &LayoutEvent, _| {
            let size = (e.frame.width, e.frame.height);
            if (size.0 - this.stage_size.0).abs() > 0.5 || (size.1 - this.stage_size.1).abs() > 0.5
            {
                this.stage_size = size;
            }
        }))
        .on_click(cx.listener(|this: &mut RootView, _: &ClickEvent, _| {
            this.editor.select_window(None);
        }));

    for display in &boxes {
        stage = stage.child(display_view(display));
    }

    for (i, rule) in windows.iter().enumerate() {
        let Some(display) = box_for(&boxes, rule.screen) else {
            continue;
        };
        let frame = spaced_tile_frame(display, rule, spacing);
        stage = stage.child(tile_view(i, rule, frame, selected == Some(i), cx));
    }

    if let Some(i) = selected
        && let Some(rule) = windows.get(i)
        && let Some(display) = box_for(&boxes, rule.screen)
    {
        let frame = spaced_tile_frame(display, rule, spacing);
        for handle in Handle::ALL {
            let (hx, hy) = handle_center(frame, handle);
            stage = stage.child(
                div()
                    .key(format!("handle-{handle:?}"))
                    .absolute()
                    .left(hx - HANDLE / 2.)
                    .top(hy - HANDLE / 2.)
                    .w(HANDLE)
                    .h(HANDLE)
                    .rounded(2.)
                    .bg(Color::WHITE)
                    .border(1.5)
                    .border_color(color::accent())
                    .shadow(Shadow::new(0., 1., 2., rgba(0x000000, 0.35)))
                    .cursor(handle.cursor())
                    .accessibility_label(handle.label())
                    .on_click(cx.listener(|_, _: &ClickEvent, cx| cx.stop_propagation()))
                    .on_drag(cx.listener(move |this: &mut RootView, e: &DragEvent, _| {
                        this.on_tile_drag(i, DragKind::Resize(handle), e);
                    })),
            );
        }
    }

    if windows.is_empty() {
        if let Some(prompt) = empty {
            stage = stage.child(
                div()
                    .key("empty-prompt")
                    .absolute()
                    .inset(0.)
                    .items_center()
                    .justify_center()
                    .px(S12)
                    .child(prompt),
            );
        }
    } else {
        stage = stage.child(
            div()
                .key("stage-hint")
                .absolute()
                .right(S12)
                .bottom(S6)
                .hit_test(false)
                .child(
                    text("Drag to move · Handles resize · 5% snap")
                        .text_size(TEXT_XS - 1.)
                        .text_color(color::stage_text_faint())
                        .nowrap(),
                ),
        );
    }
    stage
}

fn display_view(display: &DisplayBox) -> Div {
    let b = display.bezel;
    let a = display.area;
    div()
        .key(format!("display-{}", display.screen))
        .absolute()
        .left(0.)
        .top(0.)
        .w_full()
        .h_full()
        .hit_test(false)
        .child(
            div()
                .absolute()
                .left(b.x)
                .top(b.y)
                .w(b.w)
                .h(b.h)
                .rounded(RADIUS_MD)
                .bg(color::bezel())
                .border(1.)
                .border_color(rgba(0xFFFFFF, 0.08))
                .shadow(Shadow::new(0., 4., 12., rgba(0x000000, 0.35))),
        )
        .child(
            div()
                .absolute()
                .left(a.x)
                .top(a.y)
                .w(a.w)
                .h(a.h)
                .rounded(RADIUS_SM)
                .bg_linear_gradient(160., [(rgb(0x363A44), 0.0), (rgb(0x2A2D35), 1.0)])
                .clip()
                .child(svg(dot_grid(a.w, a.h)).w(a.w).h(a.h)),
        )
        .child(
            div()
                .absolute()
                .left(b.x)
                .top(b.y + b.h + S6)
                .w(b.w)
                .flex_row()
                .justify_center()
                .gap(S4)
                .child(
                    div()
                        .h(14.)
                        .min_w(14.)
                        .px(S4)
                        .rounded(RADIUS_SM)
                        .bg(rgba(0xFFFFFF, 0.12))
                        .items_center()
                        .justify_center()
                        .child(
                            text(display.screen.to_string())
                                .text_size(TEXT_XS - 1.)
                                .semibold()
                                .text_color(color::stage_text())
                                .tabular_nums(),
                        ),
                )
                .child(
                    text(display.name.clone())
                        .text_size(TEXT_XS)
                        .text_color(color::stage_text_faint())
                        .truncate(),
                ),
        )
}

fn tile_view(
    index: usize,
    rule: &WindowRule,
    frame: Frame,
    selected: bool,
    cx: &mut Context<RootView>,
) -> Div {
    let hue = tile_hue(index);
    let roomy = frame.w > 72. && frame.h > 40.;
    let tall = frame.h > 58.;
    div()
        .key(format!("tile-{index}"))
        .absolute()
        .left(frame.x)
        .top(frame.y)
        .w(frame.w)
        .h(frame.h)
        .rounded(RADIUS_SM)
        .bg(hue.with_alpha(if selected { 0.30 } else { 0.20 }))
        .border(if selected { 1.5 } else { 1. })
        .border_color(if selected {
            color::accent()
        } else {
            hue.with_alpha(0.7)
        })
        .when(selected, |d| {
            d.shadow(Shadow::new(0., 0., 0., color::accent().with_alpha(0.35)).spread(3.))
        })
        .backdrop_blur(6.)
        .p(S6)
        .gap(S2)
        .clip()
        .cursor(Cursor::Grab)
        .accessibility_role(Role::Button)
        .accessibility_label(format!("{} window, {}", rule.app, geometry_label(rule)))
        .accessibility_selected(selected)
        .on_click(cx.listener(move |this: &mut RootView, _: &ClickEvent, cx| {
            this.editor.select_window(Some(index));
            cx.stop_propagation();
        }))
        .on_drag(cx.listener(move |this: &mut RootView, e: &DragEvent, _| {
            this.on_tile_drag(index, DragKind::Move, e);
        }))
        .when(roomy, |d| {
            d.child(
                div()
                    .flex_row()
                    .items_center()
                    .gap(S4)
                    .child(div().w(6.).h(6.).rounded(3.).bg(hue).flex_shrink_0())
                    .child(
                        text(if rule.app.is_empty() {
                            "Untitled".to_string()
                        } else {
                            rule.app.clone()
                        })
                        .text_size(TEXT_XS + 1.)
                        .semibold()
                        .text_color(Color::WHITE)
                        .truncate(),
                    ),
            )
            .when_some(rule.title.clone().filter(|t| !t.is_empty()), |d, title| {
                d.child(
                    div().flex_row().child(
                        div()
                            .px(S4)
                            .h(14.)
                            .rounded(3.)
                            .bg(rgba(0xFFFFFF, 0.16))
                            .justify_center()
                            .child(
                                text(format!("“{title}”"))
                                    .text_size(TEXT_XS - 1.)
                                    .text_color(rgba(0xFFFFFF, 0.85))
                                    .truncate(),
                            ),
                    ),
                )
            })
            .when(tall, |d| {
                d.child(div().flex_1()).child(
                    text(geometry_label(rule))
                        .text_size(TEXT_XS - 1.)
                        .medium()
                        .tabular_nums()
                        .text_color(rgba(0xFFFFFF, 0.62))
                        .truncate(),
                )
            })
        })
}

/// A tiny preview of a placement (for the toolbar), as SVG.
pub fn placement_svg(tile: (f64, f64, f64, f64)) -> String {
    let (w, h) = (22.0, 14.0);
    let (x, y, tw, th) = (
        tile.0 / 100.0 * w,
        tile.1 / 100.0 * h,
        tile.2 / 100.0 * w,
        tile.3 / 100.0 * h,
    );
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="16" viewBox="-1 -1 24 16"><rect x="0" y="0" width="{w}" height="{h}" rx="2.5" fill="none" stroke="currentColor" stroke-opacity="0.45" stroke-width="1"/><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="1.5" fill="currentColor"/></svg>"#,
        x + 1.5,
        y + 1.5,
        (tw - 3.0).max(1.0),
        (th - 3.0).max(1.0)
    )
}

/// A miniature preview of a set of tiles (preset cards), as SVG.
pub fn tiles_svg(tiles: &[(f64, f64, f64, f64)], w: f64, h: f64, gap: f64) -> String {
    let mut rects = String::new();
    for (i, &(x, y, tw, th)) in tiles.iter().enumerate() {
        let f = gapped_tile((0.0, 0.0), (w, h), (x, y, tw, th), gap);
        let hue = tile_hue(i);
        rects.push_str(&format!(
            r##"<rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="2.5" fill="{}" fill-opacity="0.85"/>"##,
            f.x,
            f.y,
            f.w,
            f.h,
            hue.hex()
        ));
    }
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="{w}" height="{h}" rx="4" fill="#2A2D35"/>{rects}</svg>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::{desk_setup, macbook_setup};

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn a_single_display_is_centered_and_fits() {
        let boxes = display_boxes(&macbook_setup(), (600.0, 300.0));
        assert_eq!(boxes.len(), 1);
        let b = &boxes[0];
        assert_eq!(b.screen, 1);
        assert!(b.bezel.y >= STAGE_PAD - 0.01);
        assert!(b.bezel.y + b.bezel.h <= 300.0 - STAGE_PAD - CAPTION_H + 0.01);
        assert!(approx(b.bezel.x + b.bezel.w / 2., 300.0), "centered");
        let ratio = b.bezel.w / b.bezel.h;
        assert!((ratio - 1512.0 / 982.0).abs() < 0.01, "keeps proportions");
    }

    #[test]
    fn displays_keep_their_arrangement() {
        let boxes = display_boxes(&desk_setup(), (700.0, 300.0));
        assert_eq!(boxes.len(), 2);
        let (studio, macbook) = (&boxes[0], &boxes[1]);
        assert!(
            studio.bezel.x < macbook.bezel.x,
            "studio is left of the MacBook"
        );
        assert!(studio.bezel.w > macbook.bezel.w);
        assert!(
            macbook.bezel.x - (studio.bezel.x + studio.bezel.w) >= DISPLAY_GAP - 0.01,
            "neighbours are visually separated"
        );
        assert_eq!(macbook.real, (1512.0, 982.0));
    }

    #[test]
    fn an_empty_setup_still_draws_one_display() {
        let boxes = display_boxes(&DisplaySetup::default(), DEFAULT_STAGE);
        assert!(DEFAULT_STAGE.1 >= STAGE_MIN_H);
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].real, FALLBACK_DISPLAY);
    }

    #[test]
    fn all_displays_previews_are_labelled() {
        let mut one = display_boxes(&macbook_setup(), (600.0, 300.0));
        label_all_displays(&mut one);
        assert_eq!(one[0].name, "All displays (preview)");
        let mut two = display_boxes(&desk_setup(), (700.0, 300.0));
        label_all_displays(&mut two);
        assert_eq!(two[0].name, "Display 1 (all displays)");
        assert_eq!(two[1].name, "Display 2 (all displays)");
    }

    #[test]
    fn tiles_map_percentages_to_the_screen() {
        let boxes = display_boxes(&macbook_setup(), (600.0, 300.0));
        let rule = WindowRule::new("A", 50.0, 0.0, 50.0, 100.0);
        let t = tile_frame(&boxes[0], &rule);
        let a = boxes[0].area;
        assert!(approx(t.x, a.x + a.w / 2.));
        assert!(approx(t.w, a.w / 2.));
        assert!(approx(t.h, a.h));
    }

    #[test]
    fn spacing_shrinks_tiles_like_the_engine() {
        let boxes = display_boxes(&macbook_setup(), (600.0, 300.0));
        let rule = WindowRule::new("A", 0.0, 0.0, 100.0, 100.0);
        let raw = tile_frame(&boxes[0], &rule);
        let none = spaced_tile_frame(&boxes[0], &rule, Spacing::pixels(0.0));
        assert!(approx(none.w, raw.w));
        let spaced = spaced_tile_frame(&boxes[0], &rule, Spacing::percent(2.0));
        let gap = preview_gap(
            Spacing::percent(2.0),
            boxes[0].real,
            (boxes[0].area.w as f64, boxes[0].area.h as f64),
        ) as f32;
        assert!(gap > 0.0);
        assert!(approx(spaced.x - raw.x, gap));
        assert!(approx(raw.w - spaced.w, 2. * gap));
    }

    #[test]
    fn preview_gap_scales_pixels_and_percentages() {
        assert_eq!(
            preview_gap(Spacing::pixels(10.0), (1000.0, 500.0), (100.0, 50.0)),
            1.0
        );
        // 2 % of the smaller side, scaled.
        assert_eq!(
            preview_gap(Spacing::percent(2.0), (1000.0, 500.0), (100.0, 50.0)),
            1.0
        );
        assert_eq!(
            preview_gap(Spacing::pixels(10.0), (0.0, 0.0), (100.0, 50.0)),
            0.0
        );
    }

    #[test]
    fn dragging_snaps_to_the_grid() {
        let boxes = display_boxes(&macbook_setup(), (600.0, 300.0));
        let a = boxes[0].area;
        let start = WindowRule::new("A", 0.0, 0.0, 50.0, 50.0);
        // 23 % to the right → snaps to 25 %.
        let moved = moved_rule(&start, &boxes, a.w * 0.23, a.h * 0.02);
        assert_eq!((moved.x, moved.y), (25.0, 0.0));
        // Far off screen → clamped.
        let clamped = moved_rule(&start, &boxes, a.w * 2.0, -a.h);
        assert_eq!((clamped.x, clamped.y, clamped.screen), (50.0, 0.0, 1));
    }

    #[test]
    fn dragging_across_displays_changes_screen() {
        let boxes = display_boxes(&desk_setup(), (700.0, 300.0));
        let (studio, macbook) = (&boxes[0], &boxes[1]);
        let mut start = WindowRule::new("A", 0.0, 0.0, 50.0, 100.0);
        start.screen = 1;
        let t = tile_frame(studio, &start);
        // Move the tile's center onto the MacBook's center.
        let (mx, my) = macbook.area.center();
        let (cx, cy) = t.center();
        let moved = moved_rule(&start, &boxes, mx - cx, my - cy);
        assert_eq!(moved.screen, 2);
        assert_eq!((moved.width, moved.height), (50.0, 100.0), "size in % kept");
        assert_eq!(moved.y, 0.0);
        assert!(moved.x >= 0.0 && moved.x <= 50.0);
    }

    #[test]
    fn resizing_moves_only_the_dragged_edges() {
        let boxes = display_boxes(&macbook_setup(), (600.0, 300.0));
        let d = &boxes[0];
        let start = WindowRule::new("A", 0.0, 0.0, 50.0, 100.0);
        let wider = resized_rule(&start, Handle::E, d, d.area.w * 0.12, 40.0);
        assert_eq!((wider.x, wider.width, wider.height), (0.0, 60.0, 100.0));
        let corner = resized_rule(&start, Handle::SE, d, -d.area.w * 0.2, -d.area.h * 0.5);
        assert_eq!((corner.width, corner.height), (30.0, 50.0));
        let nw = resized_rule(&start, Handle::NW, d, d.area.w * 0.1, d.area.h * 0.25);
        assert_eq!((nw.x, nw.y, nw.width, nw.height), (10.0, 25.0, 40.0, 75.0));
        // Never below the minimum.
        let tiny = resized_rule(&start, Handle::W, d, d.area.w * 5.0, 0.0);
        assert_eq!((tiny.x, tiny.width), (45.0, MIN_TILE));
    }

    #[test]
    fn handles_sit_on_edges_and_corners() {
        let tile = Frame::new(10.0, 20.0, 100.0, 50.0);
        assert_eq!(handle_center(tile, Handle::NW), (10.0, 20.0));
        assert_eq!(handle_center(tile, Handle::SE), (110.0, 70.0));
        assert_eq!(handle_center(tile, Handle::N), (60.0, 20.0));
        assert_eq!(handle_center(tile, Handle::W), (10.0, 45.0));
    }

    #[test]
    fn previews_are_valid_svg() {
        assert!(prism::svg::parse(&placement_svg((0.0, 0.0, 50.0, 100.0))).is_some());
        assert!(
            prism::svg::parse(&tiles_svg(
                &[(0.0, 0.0, 50.0, 100.0), (50.0, 0.0, 50.0, 100.0)],
                120.0,
                75.0,
                2.0
            ))
            .is_some()
        );
        assert!(prism::svg::parse(&dot_grid(200.0, 120.0)).is_some());
    }
}
