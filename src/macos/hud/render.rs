//! Core Animation rendering of the HUD capsules (main thread only).
//!
//! The panel's content view hosts a plain layer tree (layer-hosting view),
//! so AppKit never touches these layers and implicit animations stay under
//! our control: every render runs in a transaction with actions disabled and
//! motion is added explicitly.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSImage,
};
use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGMutablePath, CGPath};
use objc2_foundation::{NSArray, NSAttributedString, NSDictionary, NSNumber, NSString};
use objc2_quartz_core::{
    CABasicAnimation, CAGradientLayer, CALayer, CAMediaTiming, CAMediaTimingFunction, CAShapeLayer,
    CASpringAnimation, CATextLayer, CATransaction, CATransition, kCAAlignmentLeft,
    kCACornerCurveContinuous, kCAFillModeForwards, kCAFillRuleEvenOdd, kCAGravityResizeAspect,
    kCATransitionFade, kCATruncationEnd,
};

use super::layout::{
    self, CAPSULE_HEIGHT, CellLayout, GLYPH_RADIUS, ICON_RADIUS, ICON_SIZE, KEYCAP_RADIUS, Measure,
    StripLayout, TILE_RADIUS, TextRole, TextSlot, ToastLayout,
};
use super::motion::{self, MotionSpec};
use super::style::{self, CellTone, Rgba, Shadow};
use crate::geometry::Rect;
use crate::hud_model::{HudLayoutEntry, HudToastKind};

// MARK: Primitives

pub fn cg_rect(r: Rect) -> CGRect {
    CGRect::new(CGPoint::new(r.x, r.y), CGSize::new(r.width, r.height))
}

fn cg_color(c: Rgba) -> CFRetained<CGColor> {
    CGColor::new_srgb(c.r, c.g, c.b, c.a)
}

fn ns_color(c: Rgba) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(c.r, c.g, c.b, c.a)
}

fn rounded_path(rect: CGRect, radius: f64) -> CFRetained<CGPath> {
    let r = radius
        .min(rect.size.width / 2.0)
        .min(rect.size.height / 2.0)
        .max(0.0);
    // SAFETY: null transform; the radius fits the rect (checked above).
    unsafe { CGPath::with_rounded_rect(rect, r, r, std::ptr::null()) }
}

fn number(v: f64) -> Retained<NSNumber> {
    NSNumber::new_f64(v)
}

/// A layer with a continuous-corner rounded background.
fn rounded_layer(frame: Rect, radius: f64, fill: Option<Rgba>) -> Retained<CALayer> {
    let layer = CALayer::new();
    layer.setFrame(cg_rect(frame));
    layer.setCornerRadius(radius.min(frame.width / 2.0).min(frame.height / 2.0));
    // SAFETY: framework constant.
    layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
    if let Some(fill) = fill {
        layer.setBackgroundColor(Some(&cg_color(fill)));
    }
    layer
}

/// A one-physical-pixel rim on `layer`.
fn hairline(layer: &CALayer, color: Rgba, scale: f64) {
    layer.setBorderWidth(1.0 / scale.max(1.0));
    layer.setBorderColor(Some(&cg_color(color)));
}

fn timing(points: [f32; 4]) -> Retained<CAMediaTimingFunction> {
    CAMediaTimingFunction::functionWithControlPoints(points[0], points[1], points[2], points[3])
}

// MARK: Text

/// The fonts of every [`TextRole`], also used to measure text.
pub struct Fonts {
    name: Retained<NSFont>,
    keys: Retained<NSFont>,
    keycap: Retained<NSFont>,
    overflow: Retained<NSFont>,
    initial: Retained<NSFont>,
    toast_title: Retained<NSFont>,
    toast_message: Retained<NSFont>,
}

impl Fonts {
    pub fn new() -> Self {
        // SAFETY: framework constants.
        let (regular, medium, semibold) = unsafe {
            (
                NSFontWeightRegular,
                NSFontWeightMedium,
                NSFontWeightSemibold,
            )
        };
        Self {
            name: NSFont::systemFontOfSize_weight(11.0, medium),
            keys: NSFont::monospacedDigitSystemFontOfSize_weight(11.0, medium),
            keycap: NSFont::monospacedDigitSystemFontOfSize_weight(10.5, semibold),
            overflow: NSFont::monospacedDigitSystemFontOfSize_weight(10.0, medium),
            initial: NSFont::systemFontOfSize_weight(9.5, semibold),
            toast_title: NSFont::systemFontOfSize_weight(12.5, semibold),
            toast_message: NSFont::systemFontOfSize_weight(11.5, regular),
        }
    }

    fn get(&self, role: TextRole) -> &NSFont {
        match role {
            TextRole::Name => &self.name,
            TextRole::Keys => &self.keys,
            TextRole::Keycap => &self.keycap,
            TextRole::Overflow => &self.overflow,
            TextRole::Initial => &self.initial,
            TextRole::ToastTitle => &self.toast_title,
            TextRole::ToastMessage => &self.toast_message,
        }
    }

    fn attributed(&self, role: TextRole, text: &str, color: Rgba) -> Retained<NSAttributedString> {
        let font = self.get(role);
        let color = ns_color(color);
        // SAFETY: framework constants.
        let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
        let values: [&AnyObject; 2] = [font, &color];
        let attributes = NSDictionary::from_slices(&keys, &values);
        // SAFETY: the attributes map string keys to a font and a color, as
        // AppKit expects for these keys.
        unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &NSString::from_str(text),
                Some(&attributes),
            )
        }
    }
}

impl Measure for Fonts {
    fn text_width(&self, role: TextRole, text: &str) -> f64 {
        self.attributed(role, text, Rgba::white(1.0)).size().width
    }

    fn line_height(&self, role: TextRole) -> f64 {
        self.attributed(role, "Ag", Rgba::white(1.0)).size().height
    }
}

fn text_layer(
    fonts: &Fonts,
    slot: &TextSlot,
    color: Rgba,
    container_height: f64,
    scale: f64,
) -> Retained<CATextLayer> {
    let layer = CATextLayer::new();
    layer.setFrame(cg_rect(layout::flip(slot.frame, container_height)));
    let text = fonts.attributed(slot.role, &slot.text, color);
    let text: &AnyObject = &text;
    // SAFETY: CATextLayer accepts an NSAttributedString.
    unsafe { layer.setString(Some(text)) };
    layer.setWrapped(false);
    // SAFETY: framework constants.
    unsafe {
        layer.setTruncationMode(kCATruncationEnd);
        layer.setAlignmentMode(kCAAlignmentLeft);
    }
    layer.setContentsScale(scale);
    layer
}

// MARK: Capsule

/// One glass capsule: soft shadows, obsidian surface, sheen, content, rim.
/// `group` is what moves and fades.
pub struct Capsule {
    pub group: Retained<CALayer>,
    ambient: Retained<CALayer>,
    contact: Retained<CALayer>,
    surface: Retained<CALayer>,
    sheen: Retained<CAGradientLayer>,
    /// Selection capsule (strip only), between the surface and the content.
    pub highlight: Option<Retained<CALayer>>,
    pub content: Retained<CALayer>,
    rim: Retained<CALayer>,
}

fn shadow_layer(shadow: Shadow) -> Retained<CALayer> {
    let layer = CALayer::new();
    layer.setShadowColor(Some(&cg_color(Rgba::black(1.0))));
    layer.setShadowOpacity(shadow.opacity);
    layer.setShadowRadius(shadow.radius);
    layer.setShadowOffset(CGSize::new(0.0, shadow.offset_y));
    layer
}

impl Capsule {
    pub fn new(parent: &CALayer, with_highlight: bool) -> Self {
        let group = CALayer::new();
        group.setAllowsGroupOpacity(true);
        group.setOpacity(0.0);
        group.setHidden(true);

        let ambient = shadow_layer(style::AMBIENT_SHADOW);
        let contact = shadow_layer(style::CONTACT_SHADOW);
        let surface = CALayer::new();
        surface.setBackgroundColor(Some(&cg_color(style::SURFACE)));
        // SAFETY: framework constant.
        surface.setCornerCurve(unsafe { kCACornerCurveContinuous });
        let sheen = CAGradientLayer::new();
        sheen.setMasksToBounds(true);
        // SAFETY: framework constant.
        sheen.setCornerCurve(unsafe { kCACornerCurveContinuous });
        let colors = [
            cg_color(style::SHEEN),
            cg_color(style::SHEEN.with_alpha(0.0)),
        ];
        let colors: [&AnyObject; 2] = [(*colors[0]).as_ref(), (*colors[1]).as_ref()];
        // SAFETY: an array of CGColors, as CAGradientLayer expects.
        unsafe { sheen.setColors(Some(&NSArray::from_slice(&colors))) };
        sheen.setLocations(Some(&NSArray::from_retained_slice(&[
            number(0.0),
            number(0.55),
        ])));
        // Layer space is y-up: from the top edge downwards.
        sheen.setStartPoint(CGPoint::new(0.5, 1.0));
        sheen.setEndPoint(CGPoint::new(0.5, 0.0));

        let highlight = with_highlight.then(|| {
            let layer = CALayer::new();
            layer.setBackgroundColor(Some(&cg_color(style::HIGHLIGHT_FILL)));
            // SAFETY: framework constant.
            layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
            layer.setHidden(true);
            layer
        });
        let content = CALayer::new();
        let rim = CALayer::new();
        // SAFETY: framework constant.
        rim.setCornerCurve(unsafe { kCACornerCurveContinuous });

        group.addSublayer(&ambient);
        group.addSublayer(&contact);
        group.addSublayer(&surface);
        group.addSublayer(&sheen);
        if let Some(h) = &highlight {
            group.addSublayer(h);
        }
        group.addSublayer(&content);
        group.addSublayer(&rim);
        parent.addSublayer(&group);
        Self {
            group,
            ambient,
            contact,
            surface,
            sheen,
            highlight,
            content,
            rim,
        }
    }

    /// Resizes every part to a `frame`-sized capsule (panel-local, y-up) and
    /// empties the content.
    pub fn reshape(&self, frame: Rect, scale: f64) {
        let bounds = Rect::new(0.0, 0.0, frame.width, frame.height);
        let radius = frame.height / 2.0;
        self.group.setFrame(cg_rect(frame));
        let path = rounded_path(cg_rect(bounds), radius);
        for (layer, spread) in [(&self.ambient, 60.0), (&self.contact, 12.0)] {
            layer.setFrame(cg_rect(bounds));
            layer.setShadowPath(Some(&path));
            // Cut the capsule out of its own shadow so the translucent glass
            // shows the desktop, not a dark blot.
            let mask = CAShapeLayer::new();
            let outer = Rect::new(
                -spread,
                -spread,
                bounds.width + 2.0 * spread,
                bounds.height + 2.0 * spread,
            );
            let cutout = CGMutablePath::new();
            // SAFETY: valid path, null transforms, radius fits the rect.
            unsafe {
                CGMutablePath::add_rect(Some(&cutout), std::ptr::null(), cg_rect(outer));
                CGMutablePath::add_rounded_rect(
                    Some(&cutout),
                    std::ptr::null(),
                    cg_rect(bounds),
                    radius,
                    radius,
                );
            }
            mask.setPath(Some(&cutout));
            // SAFETY: framework constant.
            mask.setFillRule(unsafe { kCAFillRuleEvenOdd });
            mask.setContentsScale(scale);
            // SAFETY: the mask is a fresh layer owned by this one.
            unsafe { layer.setMask(Some(&mask)) };
        }
        for layer in [&self.surface, &**self.sheen, &self.rim, &self.content] {
            layer.setFrame(cg_rect(bounds));
            layer.setCornerRadius(radius);
            layer.setContentsScale(scale);
        }
        hairline(&self.rim, style::RIM, scale);
        // SAFETY: removing all sublayers.
        unsafe { self.content.setSublayers(None) };
    }

    /// Moves the capsule to `frame` with a short ease (it was already shown).
    pub fn glide_to(&self, frame: Rect) {
        let current = self.group.frame();
        let target = cg_rect(frame);
        if current.origin.x == target.origin.x && current.origin.y == target.origin.y {
            return;
        }
        let from = self
            .presentation_position()
            .unwrap_or_else(|| self.group.position());
        self.group.setFrame(target);
        let to = self.group.position();
        for (key, a, b) in [("position.x", from.x, to.x), ("position.y", from.y, to.y)] {
            let anim = basic(key, a, b, 0.18, motion::EASE_OUT_CUBIC);
            self.group
                .addAnimation_forKey(&anim, Some(&NSString::from_str(&format!("glide.{key}"))));
        }
    }

    fn presentation_position(&self) -> Option<CGPoint> {
        // SAFETY: reading the presentation copy of our own layer.
        unsafe { self.group.presentationLayer() }.map(|p| p.position())
    }

    /// Cross-fades new content in (content swapped while shown).
    pub fn crossfade_content(&self) {
        let fade = CATransition::animation();
        // SAFETY: framework constant.
        fade.setType(unsafe { kCATransitionFade });
        fade.setDuration(0.12);
        self.content
            .addAnimation_forKey(&fade, Some(&NSString::from_str("swap")));
    }

    /// Plays the entrance or exit described by `spec`.
    pub fn animate_presence(&self, spec: MotionSpec, entering: bool) {
        let layer = &self.group;
        // SAFETY: reading the presentation copy of our own layer.
        let from_opacity = unsafe { layer.presentationLayer() }
            .map(|p| p.opacity())
            .unwrap_or_else(|| layer.opacity()) as f64;
        layer.removeAllAnimations();
        layer.setHidden(false);
        let (to_opacity, curve) = if entering {
            (1.0, motion::EASE_OUT_CUBIC)
        } else {
            (0.0, motion::EASE_IN_CUBIC)
        };
        let seconds = spec.duration_ms as f64 / 1000.0;
        layer.setOpacity(to_opacity as f32);
        let fade = basic("opacity", from_opacity, to_opacity, seconds, curve);
        layer.addAnimation_forKey(&fade, Some(&NSString::from_str("presence.opacity")));
        if spec.is_fade_only() {
            return;
        }
        let (scale, travel) = if entering {
            ((spec.scale, 1.0), (spec.travel, 0.0))
        } else {
            ((1.0, spec.scale), (0.0, spec.travel))
        };
        for (key, (a, b)) in [
            ("transform.scale", scale),
            ("transform.translation.y", travel),
        ] {
            let anim = basic(key, a, b, seconds, curve);
            if !entering {
                // Hold the end pose until the layer is hidden.
                // SAFETY: framework constant.
                anim.setFillMode(unsafe { kCAFillModeForwards });
                anim.setRemovedOnCompletion(false);
            }
            layer.addAnimation_forKey(&anim, Some(&NSString::from_str(&format!("presence.{key}"))));
        }
    }

    /// Final state after an exit.
    pub fn conceal(&self) {
        self.group.removeAllAnimations();
        self.group.setOpacity(0.0);
        self.group.setHidden(true);
    }
}

fn basic(
    key: &str,
    from: f64,
    to: f64,
    seconds: f64,
    curve: [f32; 4],
) -> Retained<CABasicAnimation> {
    let anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(key)));
    // SAFETY: NSNumber values for scalar key paths.
    unsafe {
        anim.setFromValue(Some(&number(from)));
        anim.setToValue(Some(&number(to)));
    }
    anim.setDuration(seconds);
    anim.setTimingFunction(Some(&timing(curve)));
    anim
}

fn spring(key: &str, from: f64, to: f64) -> Retained<CASpringAnimation> {
    let anim = CASpringAnimation::animationWithKeyPath(Some(&NSString::from_str(key)));
    anim.setMass(motion::HIGHLIGHT_MASS);
    anim.setStiffness(motion::HIGHLIGHT_STIFFNESS);
    anim.setDamping(motion::HIGHLIGHT_DAMPING);
    // SAFETY: NSNumber values for scalar key paths.
    unsafe {
        anim.setFromValue(Some(&number(from)));
        anim.setToValue(Some(&number(to)));
    }
    anim.setDuration(anim.settlingDuration());
    anim
}

/// Runs `f` in a transaction with implicit animations off.
pub fn without_actions(f: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    f();
    CATransaction::commit();
}

// MARK: Strip content

/// What the strip renderer needs besides the geometry.
pub struct StripPaint<'a> {
    pub fonts: &'a Fonts,
    pub entries: &'a [HudLayoutEntry],
    pub highlighted: Option<usize>,
    pub scale: f64,
    /// App icon for a layout's app name (`None` → monochrome badge).
    pub icon: &'a mut dyn FnMut(&str) -> Option<Retained<NSImage>>,
}

/// Fills `capsule.content` with the strip's cells and moves the highlight
/// (with a spring when `animate_highlight`).
pub fn paint_strip(
    capsule: &Capsule,
    strip: &StripLayout,
    paint: &mut StripPaint<'_>,
    animate_highlight: bool,
) {
    for cell in &strip.cells {
        let entry = cell
            .entry
            .and_then(|i| paint.entries.iter().find(|e| e.index == i));
        let active = cell.entry.is_some() && cell.entry == paint.highlighted;
        let tone = style::cell_tone(active, entry.is_none_or(|e| e.available));
        paint_cell(&capsule.content, cell, entry, tone, paint);
    }

    let Some(highlight) = &capsule.highlight else {
        return;
    };
    let target = paint.highlighted.and_then(|i| strip.cell_for(i));
    match target {
        None => highlight.setHidden(true),
        Some(cell) => {
            let frame = cg_rect(layout::flip(cell.frame, CAPSULE_HEIGHT));
            let was_hidden = highlight.isHidden();
            // SAFETY: reading the presentation copy of our own layer.
            let current = unsafe { highlight.presentationLayer() };
            let from_x = current
                .as_ref()
                .map_or(highlight.position().x, |p| p.position().x);
            let from_w = current
                .as_ref()
                .map_or(highlight.bounds().size.width, |p| p.bounds().size.width);
            highlight.setFrame(frame);
            highlight.setCornerRadius(frame.size.height / 2.0);
            hairline(highlight, style::HIGHLIGHT_RIM, paint.scale);
            highlight.setHidden(false);
            let to_x = highlight.position().x;
            let to_w = frame.size.width;
            if animate_highlight && !was_hidden && (from_x != to_x || from_w != to_w) {
                highlight.addAnimation_forKey(
                    &spring("position.x", from_x, to_x),
                    Some(&NSString::from_str("move.x")),
                );
                highlight.addAnimation_forKey(
                    &spring("bounds.size.width", from_w, to_w),
                    Some(&NSString::from_str("move.w")),
                );
            }
        }
    }
}

fn paint_cell(
    parent: &CALayer,
    cell: &CellLayout,
    entry: Option<&HudLayoutEntry>,
    tone: CellTone,
    paint: &mut StripPaint<'_>,
) {
    let h = CAPSULE_HEIGHT;
    let scale = paint.scale;
    let fonts = paint.fonts;

    for (screen, glyph) in &cell.glyphs {
        let frame = layout::flip(*glyph, h);
        let recess = rounded_layer(frame, GLYPH_RADIUS, Some(style::GLYPH_RECESS));
        if tone.dashed {
            let dash = CAShapeLayer::new();
            dash.setFrame(cg_rect(Rect::new(0.0, 0.0, frame.width, frame.height)));
            let inset = CGRect::new(
                CGPoint::new(0.5, 0.5),
                CGSize::new(frame.width - 1.0, frame.height - 1.0),
            );
            dash.setPath(Some(&rounded_path(inset, GLYPH_RADIUS - 0.5)));
            dash.setFillColor(None);
            dash.setStrokeColor(Some(&cg_color(style::GLYPH_DASH)));
            dash.setLineWidth(1.0);
            let pattern = style::GLYPH_DASH_PATTERN.map(number);
            dash.setLineDashPattern(Some(&NSArray::from_retained_slice(&pattern)));
            dash.setContentsScale(scale);
            recess.addSublayer(&dash);
        } else {
            hairline(&recess, style::GLYPH_RIM, scale);
        }
        parent.addSublayer(&recess);
        if let Some(entry) = entry {
            for tile in layout::mini_tiles(&entry.tiles, *screen, *glyph) {
                let tile = rounded_layer(layout::flip(tile, h), TILE_RADIUS, Some(tone.tile));
                parent.addSublayer(&tile);
            }
        }
    }

    if let Some(name) = &cell.name {
        parent.addSublayer(&text_layer(fonts, name, tone.label, h, scale));
    }
    if let Some(keys) = &cell.keys {
        parent.addSublayer(&text_layer(fonts, keys, tone.legend, h, scale));
    }
    if let Some((badge, label)) = &cell.keycap {
        let cap = rounded_layer(
            layout::flip(*badge, h),
            KEYCAP_RADIUS,
            Some(style::KEYCAP_FILL),
        );
        hairline(&cap, style::KEYCAP_RIM, scale);
        parent.addSublayer(&cap);
        parent.addSublayer(&text_layer(fonts, label, tone.label, h, scale));
    }

    if !cell.icons.is_empty() {
        let stack = CALayer::new();
        stack.setFrame(cg_rect(Rect::new(0.0, 0.0, 0.0, 0.0)));
        stack.setOpacity(tone.icon_opacity);
        stack.setAllowsGroupOpacity(true);
        let count = cell.icons.len();
        for (i, (app, rect)) in cell.icons.iter().enumerate() {
            let layer = icon_layer(fonts, app, layout::flip(*rect, h), scale, paint.icon);
            // The leading icon sits on top of the ones it overlaps.
            layer.setZPosition((count - i) as CGFloat);
            stack.addSublayer(&layer);
        }
        parent.addSublayer(&stack);
    }
    if let Some(overflow) = &cell.overflow {
        parent.addSublayer(&text_layer(fonts, overflow, tone.legend, h, scale));
    }
}

fn icon_layer(
    fonts: &Fonts,
    app: &str,
    frame: Rect,
    scale: f64,
    icon: &mut dyn FnMut(&str) -> Option<Retained<NSImage>>,
) -> Retained<CALayer> {
    let layer = match icon(app) {
        Some(image) => {
            let layer = CALayer::new();
            layer.setFrame(cg_rect(frame));
            let contents = image.layerContentsForContentsScale(scale);
            // SAFETY: NSImage layer contents are valid CALayer contents.
            unsafe { layer.setContents(Some(&contents)) };
            layer.setContentsScale(image.recommendedLayerContentsScale(scale));
            // SAFETY: framework constant.
            layer.setContentsGravity(unsafe { kCAGravityResizeAspect });
            layer
        }
        None => fallback_badge(fonts, app, frame, scale),
    };
    layer.setShadowColor(Some(&cg_color(Rgba::black(1.0))));
    layer.setShadowOpacity(0.35);
    layer.setShadowRadius(1.5);
    layer.setShadowOffset(CGSize::new(0.0, -0.5));
    layer
}

/// Monochrome rounded badge with the app's initial.
fn fallback_badge(fonts: &Fonts, app: &str, frame: Rect, scale: f64) -> Retained<CALayer> {
    let badge = CAGradientLayer::new();
    badge.setFrame(cg_rect(frame));
    badge.setCornerRadius(ICON_RADIUS);
    // SAFETY: framework constant.
    badge.setCornerCurve(unsafe { kCACornerCurveContinuous });
    let colors = [cg_color(style::BADGE_TOP), cg_color(style::BADGE_BOTTOM)];
    let colors: [&AnyObject; 2] = [(*colors[0]).as_ref(), (*colors[1]).as_ref()];
    // SAFETY: an array of CGColors, as CAGradientLayer expects.
    unsafe { badge.setColors(Some(&NSArray::from_slice(&colors))) };
    badge.setStartPoint(CGPoint::new(0.5, 1.0));
    badge.setEndPoint(CGPoint::new(0.5, 0.0));
    hairline(&badge, style::BADGE_RIM, scale);

    let letter = style::initial(app);
    let w = fonts.text_width(TextRole::Initial, &letter).ceil();
    let lh = fonts.line_height(TextRole::Initial).ceil();
    let slot = TextSlot {
        role: TextRole::Initial,
        text: letter,
        frame: Rect::new(
            layout::snap((ICON_SIZE - w) / 2.0),
            layout::snap((ICON_SIZE - lh) / 2.0),
            w,
            lh,
        ),
        truncated: false,
    };
    badge.addSublayer(&text_layer(
        fonts,
        &slot,
        style::BADGE_TEXT,
        ICON_SIZE,
        scale,
    ));
    Retained::into_super(badge)
}

// MARK: Toast content

pub fn paint_toast(
    capsule: &Capsule,
    toast: &ToastLayout,
    kind: HudToastKind,
    fonts: &Fonts,
    scale: f64,
) {
    let h = toast.height;
    let color = style::dot_color(kind);
    let dot = rounded_layer(
        layout::flip(toast.dot, h),
        toast.dot.height / 2.0,
        Some(color),
    );
    // A soft glow in the dot's own color.
    dot.setShadowColor(Some(&cg_color(color)));
    dot.setShadowOpacity(0.55);
    dot.setShadowRadius(4.0);
    dot.setShadowOffset(CGSize::new(0.0, 0.0));
    capsule.content.addSublayer(&dot);
    capsule.content.addSublayer(&text_layer(
        fonts,
        &toast.title,
        style::TOAST_TITLE,
        h,
        scale,
    ));
    if let Some(message) = &toast.message {
        capsule
            .content
            .addSublayer(&text_layer(fonts, message, style::TOAST_MESSAGE, h, scale));
    }
}
