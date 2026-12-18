//! Visual design system: colour palette, widget styling and typography scale.
//!
//! egui ships a serviceable default theme, but a screenshot tool is a *tool*:
//! it should look like a precise instrument. Everything visual therefore comes
//! from one palette, so light/dark and the five accent colours stay consistent
//! across the main window, the overlay toolbar and the settings page.

use eframe::egui;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Follow the operating system.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn preference(self) -> egui::ThemePreference {
        match self {
            Self::System => egui::ThemePreference::System,
            Self::Light => egui::ThemePreference::Light,
            Self::Dark => egui::ThemePreference::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Blue,
    Violet,
    Emerald,
    Amber,
    Rose,
    /// Owl-eye cyan: the right iris of the logo.
    Cyan,
    /// Whatever the user picked in the colour dialog.
    Custom,
}

impl Accent {
    /// The accent for the active theme, resolving [`Accent::Custom`].
    pub fn resolve(self, custom: [u8; 3]) -> egui::Color32 {
        match self {
            Self::Custom => egui::Color32::from_rgb(custom[0], custom[1], custom[2]),
            other => other.color(),
        }
    }

    /// Same, for the light theme: a custom colour is darkened until accent
    /// text on it clears WCAG AA (4.5:1) against a white card, so a bright
    /// pick cannot silently wash out the UI.
    pub fn resolve_light(self, custom: [u8; 3]) -> egui::Color32 {
        match self {
            Self::Custom => {
                let mut rgb = custom;
                for _ in 0..24 {
                    let c = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                    if contrast_ratio(c, egui::Color32::WHITE) >= AA_TEXT {
                        break;
                    }
                    let mix = |v: u8| ((v as f32 * 0.88) as u8).max(8);
                    rgb = [mix(rgb[0]), mix(rgb[1]), mix(rgb[2])];
                }
                egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
            }
            other => other.light_color(),
        }
    }

    /// Black or white, whichever contrasts more with the accent fill. Computed
    /// with the WCAG ratio (not a luma threshold) so bright dark-theme accents
    /// and darkened light-theme fills both get a readable label.
    fn on_accent(self, custom: [u8; 3], dark: bool) -> egui::Color32 {
        let c = if dark {
            self.resolve(custom)
        } else {
            self.resolve_light(custom)
        };
        let ink = egui::Color32::from_rgb(0x08, 0x0C, 0x12);
        if contrast_ratio(egui::Color32::WHITE, c) >= contrast_ratio(ink, c) {
            egui::Color32::WHITE
        } else {
            ink
        }
    }

    /// The raw brand colour, independent of the active theme.
    pub fn color(self) -> egui::Color32 {
        match self {
            Self::Blue => egui::Color32::from_rgb(0x5B, 0x9D, 0xFF),
            Self::Violet => egui::Color32::from_rgb(0xA7, 0x8B, 0xFA),
            Self::Emerald => egui::Color32::from_rgb(0x34, 0xD3, 0x99),
            Self::Amber => egui::Color32::from_rgb(0xFB, 0xBF, 0x24),
            Self::Rose => egui::Color32::from_rgb(0xFB, 0x71, 0x85),
            Self::Cyan => egui::Color32::from_rgb(0x22, 0xD3, 0xEE),
            Self::Custom => egui::Color32::from_rgb(0x5B, 0x9D, 0xFF),
        }
    }

    /// Light-theme fills: darker than the brand colours so accent text clears
    /// WCAG AA (4.5:1) on white cards and on the `accent_soft` tint.
    fn light_color(self) -> egui::Color32 {
        match self {
            Self::Blue => egui::Color32::from_rgb(0x25, 0x63, 0xEB),
            Self::Violet => egui::Color32::from_rgb(0x7C, 0x3A, 0xED),
            Self::Emerald => egui::Color32::from_rgb(0x04, 0x78, 0x57),
            Self::Amber => egui::Color32::from_rgb(0xB4, 0x53, 0x09),
            Self::Rose => egui::Color32::from_rgb(0xCE, 0x17, 0x40),
            Self::Cyan => egui::Color32::from_rgb(0x0E, 0x74, 0x90),
            Self::Custom => egui::Color32::from_rgb(0x25, 0x63, 0xEB),
        }
    }
}

/// Minimum WCAG 2.x contrast ratio for normal-size text.
pub const AA_TEXT: f32 = 4.5;

/// WCAG relative luminance of an opaque colour.
pub fn relative_luminance(c: egui::Color32) -> f32 {
    fn chan(v: u8) -> f32 {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * chan(c.r()) + 0.7152 * chan(c.g()) + 0.0722 * chan(c.b())
}

/// WCAG contrast ratio between two opaque colours (1.0 – 21.0).
pub fn contrast_ratio(a: egui::Color32, b: egui::Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[allow(dead_code)] // used by the contrast tests; kept public for the same reason
/// Composite a translucent colour over an opaque surface, the way the painter
/// blends it, so contrast can be measured on the colour the eye actually sees.
/// `Color32` stores premultiplied channels, so the foreground is added as-is.
pub fn flatten(fg: egui::Color32, bg: egui::Color32) -> egui::Color32 {
    let inv = 1.0 - fg.a() as f32 / 255.0;
    let mix = |f: u8, b: u8| (f as f32 + b as f32 * inv).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgb(
        mix(fg.r(), bg.r()),
        mix(fg.g(), bg.g()),
        mix(fg.b(), bg.b()),
    )
}

/// Opaque, pre-blended colours for the liquid-glass look. egui paints our
/// hand-drawn cards straight from `Palette`, so tinting only the stock widgets
/// is invisible; these fields are what makes the toggle actually change the UI.
#[derive(Debug, Clone, Copy)]
pub struct GlassColors {
    /// Card surface: a translucent white/dark sheet flattened over the page.
    pub surface: egui::Color32,
    pub surface_hover: egui::Color32,
    /// Navigation rail and page background.
    pub rail: egui::Color32,
    pub page: egui::Color32,
    /// Hairline highlight on raised surfaces (the "glass edge").
    pub sheen: egui::Color32,
    /// Accent-tinted glow drawn along the top edge of a glass card.
    pub glow: egui::Color32,
    /// Secondary label on glass: a frosted surface lifts the background, so
    /// the weak text is darkened (lightened on dark) to keep WCAG AA.
    pub weak_text: egui::Color32,
}

/// Blend a translucent foreground over an opaque background (premultiplied
/// `Color32` channels, as egui's painter does).
pub fn glass_over(fg: egui::Color32, bg: egui::Color32) -> egui::Color32 {
    flatten(fg, bg)
}

/// Build the glass palette for one theme. The tints are deterministic and
/// allocated once per theme — the repaint loop stays allocation-free.
fn glass_colors(p: Palette) -> GlassColors {
    // Light glass is a noticeably cooler, translucent sheet — not almost
    // white over an already white card, which reads as "toggle does nothing".
    // Dark glass lifts the card a full step so the frosted edge is obvious.
    let (surface_a, rail_a, sheen_a, glow_a) = if p.dark {
        (46, 20, 34, 40)
    } else {
        (228, 190, 255, 36)
    };
    let tint = if p.dark {
        egui::Color32::from_rgb(0xE8, 0xF2, 0xFF)
    } else {
        // A blue-grey sheet over white produces a clearly cooler surface,
        // like frosted glass over a neutral wallpaper.
        egui::Color32::from_rgb(0xD8, 0xE6, 0xF8)
    };
    let surface = glass_over(with_alpha(tint, surface_a), p.card);
    let surface_hover = glass_over(with_alpha(tint, surface_a + 12), p.card_hover);
    let rail_tint = if p.dark {
        egui::Color32::from_rgb(0xE8, 0xF2, 0xFF)
    } else {
        egui::Color32::from_rgb(0xE4, 0xEC, 0xF8)
    };
    GlassColors {
        surface,
        surface_hover,
        rail: glass_over(with_alpha(rail_tint, rail_a), p.rail),
        page: glass_over(with_alpha(rail_tint, rail_a / 2), p.bg),
        sheen: with_alpha(egui::Color32::WHITE, sheen_a),
        glow: with_alpha(p.accent, glow_a),
        weak_text: if p.dark {
            egui::Color32::from_rgb(0xB4, 0xC2, 0xD6)
        } else {
            egui::Color32::from_rgb(0x4B, 0x56, 0x69)
        },
    }
}

/// Resolved colours for one theme + accent combination.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Window background.
    pub bg: egui::Color32,
    /// Navigation rail / sidebar.
    pub rail: egui::Color32,
    /// Raised surface (cards, tiles).
    pub card: egui::Color32,
    pub card_hover: egui::Color32,
    /// Liquid-glass surface tint (fully opaque) used by custom-painted cards.
    /// `None` when the glass look is off.
    pub glass: Option<GlassColors>,
    pub stroke: egui::Color32,
    pub stroke_strong: egui::Color32,
    pub text: egui::Color32,
    pub text_weak: egui::Color32,
    pub accent: egui::Color32,
    /// Accent with low alpha, for icon plates and selected rows.
    pub accent_soft: egui::Color32,
    /// Text drawn on top of a solid accent fill.
    pub on_accent: egui::Color32,
    pub success: egui::Color32,
    pub warn: egui::Color32,
    pub danger: egui::Color32,
}

impl Palette {
    pub fn for_theme(theme: egui::Theme, accent: Accent, custom: [u8; 3]) -> Self {
        match theme {
            egui::Theme::Dark => Self {
                dark: true,
                bg: egui::Color32::from_rgb(0x0F, 0x12, 0x17),
                rail: egui::Color32::from_rgb(0x13, 0x17, 0x1E),
                card: egui::Color32::from_rgb(0x18, 0x1D, 0x26),
                card_hover: egui::Color32::from_rgb(0x1F, 0x26, 0x31),
                glass: None,
                stroke: egui::Color32::from_rgb(0x24, 0x2B, 0x37),
                stroke_strong: egui::Color32::from_rgb(0x33, 0x3D, 0x4C),
                text: egui::Color32::from_rgb(0xE8, 0xEC, 0xF3),
                text_weak: egui::Color32::from_rgb(0x8B, 0x95, 0xA7),
                accent: accent.resolve(custom),
                accent_soft: with_alpha(accent.resolve(custom), 34),
                on_accent: accent.on_accent(custom, true),
                success: egui::Color32::from_rgb(0x3D, 0xD6, 0x8C),
                warn: egui::Color32::from_rgb(0xF5, 0xB5, 0x4B),
                danger: egui::Color32::from_rgb(0xF8, 0x71, 0x71),
            },
            egui::Theme::Light => Self {
                dark: false,
                bg: egui::Color32::from_rgb(0xF5, 0xF7, 0xFA),
                rail: egui::Color32::from_rgb(0xFF, 0xFF, 0xFF),
                card: egui::Color32::from_rgb(0xFF, 0xFF, 0xFF),
                card_hover: egui::Color32::from_rgb(0xEF, 0xF3, 0xF9),
                glass: None,
                stroke: egui::Color32::from_rgb(0xE2, 0xE7, 0xEF),
                stroke_strong: egui::Color32::from_rgb(0xC7, 0xCF, 0xDD),
                text: egui::Color32::from_rgb(0x14, 0x18, 0x21),
                text_weak: egui::Color32::from_rgb(0x64, 0x6E, 0x7E),
                accent: accent.resolve_light(custom),
                // 20/255 keeps accent text on the tint above 4.5:1 against white.
                accent_soft: with_alpha(accent.resolve_light(custom), 20),
                on_accent: accent.on_accent(custom, false),
                success: egui::Color32::from_rgb(0x04, 0x78, 0x57),
                warn: egui::Color32::from_rgb(0x8A, 0x4B, 0x04),
                danger: egui::Color32::from_rgb(0xB4, 0x23, 0x18),
            },
        }
    }

    /// Palette for whichever theme egui currently resolves (this honours
    /// `ThemeMode::System` automatically).
    pub fn current(ctx: &egui::Context, accent: Accent, custom: [u8; 3]) -> Self {
        Self::for_theme(ctx.theme(), accent, custom)
    }

    /// Same palette with the liquid-glass surface colours attached. Called
    /// once per frame in the `ui()` path; all stock-widget styling is already
    /// installed by [`apply`] from the same input.
    pub fn with_glass(mut self) -> Self {
        let g = glass_colors(self);
        self.text_weak = g.weak_text;
        self.glass = Some(g);
        self
    }

    /// Surface tint for hand-painted cards. Falls back to the plain card
    /// colour when the toggle is off.
    pub fn surface(self) -> egui::Color32 {
        self.glass.map(|g| g.surface).unwrap_or(self.card)
    }

    pub fn surface_hover(self) -> egui::Color32 {
        self.glass
            .map(|g| g.surface_hover)
            .unwrap_or(self.card_hover)
    }

    pub fn page_fill(self) -> egui::Color32 {
        self.glass.map(|g| g.page).unwrap_or(self.bg)
    }

    pub fn rail_fill(self) -> egui::Color32 {
        self.glass.map(|g| g.rail).unwrap_or(self.rail)
    }
}

pub fn with_alpha(color: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Install the theme for the whole context. Safe to call every frame.
pub fn apply(
    ctx: &egui::Context,
    mode: ThemeMode,
    accent: Accent,
    custom: [u8; 3],
    liquid_glass: bool,
) {
    ctx.set_theme(mode.preference());
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let palette = Palette::for_theme(theme, accent, custom);
        ctx.style_mut_of(theme, |style| {
            style.visuals = visuals_for(palette);
            if liquid_glass {
                apply_liquid_glass(&mut style.visuals, palette, theme);
            }
            style.spacing.item_spacing = egui::vec2(10.0, 10.0);
            style.spacing.button_padding = egui::vec2(12.0, 7.0);
            style.spacing.interact_size = egui::vec2(30.0, 28.0);
            style.spacing.slider_width = 170.0;
            style.spacing.combo_width = 168.0;
            style.spacing.indent = 18.0;
            // Floating bars, but *not* the high-contrast "foreground" palette:
            // that one paints the handle in a near-black grey which reads as a
            // hard black stripe down a light window. Neutral greys with a low
            // idle opacity look like part of the surface instead.
            style.spacing.scroll.floating = true;
            style.spacing.scroll.foreground_color = false;
            style.spacing.scroll.bar_width = 8.0;
            style.spacing.scroll.floating_width = 5.0;
            style.spacing.scroll.floating_allocated_width = 8.0;
            style.spacing.scroll.bar_inner_margin = 4.0;
            style.spacing.scroll.bar_outer_margin = 2.0;
            style.spacing.scroll.handle_min_length = 28.0;
            style.spacing.scroll.dormant_background_opacity = 0.0;
            style.spacing.scroll.active_background_opacity = 0.0;
            style.spacing.scroll.interact_background_opacity = 0.30;
            style.spacing.scroll.dormant_handle_opacity = 0.0;
            style.spacing.scroll.active_handle_opacity = 0.45;
            style.spacing.scroll.interact_handle_opacity = 0.85;
            style.animation_time = 0.12;
            style.text_styles = text_styles(1.0);
            style.interaction.selectable_labels = false;
        });
    }
}

pub fn text_styles(scale: f32) -> std::collections::BTreeMap<egui::TextStyle, egui::FontId> {
    use egui::TextStyle;
    let s = scale.clamp(0.7, 1.8);
    let prop = egui::FontFamily::Proportional;
    let mono = egui::FontFamily::Monospace;
    [
        (
            TextStyle::Heading,
            egui::FontId::new(21.0 * s, prop.clone()),
        ),
        (
            TextStyle::Name("h2".into()),
            egui::FontId::new(15.5 * s, prop.clone()),
        ),
        (TextStyle::Body, egui::FontId::new(13.5 * s, prop.clone())),
        (TextStyle::Button, egui::FontId::new(13.5 * s, prop.clone())),
        (TextStyle::Small, egui::FontId::new(11.5 * s, prop.clone())),
        (TextStyle::Monospace, egui::FontId::new(12.5 * s, mono)),
    ]
    .into()
}

/// A "section heading" font, used by the page headers.
pub fn h2() -> egui::TextStyle {
    egui::TextStyle::Name("h2".into())
}

/// Apply the "liquid glass" finishing pass on top of the base visuals.
///
/// egui draws flat rectangles, so a true real-time blur of the desktop behind
/// the window is out of scope without a compositor/WebView. What we *can* do
/// with zero per-frame cost is reproduce the language of macOS/iOS glass:
/// translucent fills (the window keeps its rounded corners and soft shadow),
/// a hairline highlight stroke on raised surfaces, and gentler hover/active
/// transitions. Contrast-critical text colours are left untouched — every
/// glass tint sits behind the text, never on top of it.
fn apply_liquid_glass(v: &mut egui::Visuals, p: Palette, theme: egui::Theme) {
    let glass = with_alpha(p.card, if p.dark { 225 } else { 238 });
    let glass_hover = with_alpha(p.card_hover, if p.dark { 235 } else { 245 });
    // A thin light stroke on dark, a thin white sheen on light, reads as the
    // bevel of a glass pane without animating or allocating per frame.
    let sheen = if p.dark {
        with_alpha(egui::Color32::WHITE, 22)
    } else {
        with_alpha(egui::Color32::WHITE, 210)
    };
    v.window_fill = glass;
    v.panel_fill = with_alpha(p.bg, if p.dark { 235 } else { 244 });
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 32,
        spread: 0,
        color: egui::Color32::from_black_alpha(if p.dark { 150 } else { 54 }),
    };
    v.widgets.noninteractive.bg_fill = glass;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, sheen);
    v.widgets.inactive.bg_fill = glass;
    v.widgets.inactive.weak_bg_fill = with_alpha(p.card, if p.dark { 210 } else { 226 });
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, sheen);
    v.widgets.hovered.bg_fill = glass_hover;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, with_alpha(p.accent, 120));
    v.widgets.active.bg_fill = with_alpha(p.accent, if p.dark { 110 } else { 70 });
    v.widgets.open.bg_fill = glass_hover;
    v.faint_bg_color = with_alpha(p.card, if p.dark { 200 } else { 210 });
    let _ = theme; // both themes handled via `p.dark` above
}

fn visuals_for(p: Palette) -> egui::Visuals {
    let mut v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    let radius = 9.into();

    v.dark_mode = p.dark;
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = egui::Stroke::new(1.0, p.stroke);
    v.window_corner_radius = 14.into();
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: egui::Color32::from_black_alpha(if p.dark { 120 } else { 40 }),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: egui::Color32::from_black_alpha(if p.dark { 140 } else { 48 }),
    };
    v.menu_corner_radius = 10.into();
    v.extreme_bg_color = if p.dark {
        egui::Color32::from_rgb(0x0B, 0x0E, 0x13)
    } else {
        egui::Color32::from_rgb(0xF0, 0xF3, 0xF8)
    };
    v.faint_bg_color = if p.dark {
        egui::Color32::from_rgb(0x15, 0x1A, 0x22)
    } else {
        egui::Color32::from_rgb(0xF7, 0xF9, 0xFC)
    };
    v.code_bg_color = p.accent_soft;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.danger;
    v.weak_text_color = Some(p.text_weak);
    v.selection.bg_fill = with_alpha(p.accent, if p.dark { 70 } else { 50 });
    v.selection.stroke = egui::Stroke::new(1.0, p.accent);
    v.resize_corner_size = 0.0;

    let noninteractive = egui::style::WidgetVisuals {
        bg_fill: p.card,
        weak_bg_fill: p.card,
        bg_stroke: egui::Stroke::new(1.0, p.stroke),
        corner_radius: radius,
        fg_stroke: egui::Stroke::new(1.0, p.text),
        expansion: 0.0,
    };

    v.widgets = egui::style::Widgets {
        noninteractive,
        inactive: egui::style::WidgetVisuals {
            bg_fill: if p.dark {
                egui::Color32::from_rgb(0x22, 0x2A, 0x36)
            } else {
                egui::Color32::from_rgb(0xEC, 0xF0, 0xF6)
            },
            weak_bg_fill: if p.dark {
                egui::Color32::from_rgb(0x1C, 0x22, 0x2C)
            } else {
                egui::Color32::from_rgb(0xF2, 0xF5, 0xFA)
            },
            bg_stroke: egui::Stroke::new(1.0, p.stroke),
            corner_radius: radius,
            fg_stroke: egui::Stroke::new(1.0, p.text),
            expansion: 0.0,
        },
        hovered: egui::style::WidgetVisuals {
            bg_fill: if p.dark {
                egui::Color32::from_rgb(0x28, 0x31, 0x40)
            } else {
                egui::Color32::from_rgb(0xE4, 0xEA, 0xF3)
            },
            weak_bg_fill: if p.dark {
                egui::Color32::from_rgb(0x23, 0x2B, 0x37)
            } else {
                egui::Color32::from_rgb(0xEB, 0xEF, 0xF6)
            },
            bg_stroke: egui::Stroke::new(1.0, p.stroke_strong),
            corner_radius: radius,
            fg_stroke: egui::Stroke::new(1.0, p.text),
            expansion: 0.0,
        },
        active: egui::style::WidgetVisuals {
            bg_fill: with_alpha(p.accent, if p.dark { 90 } else { 60 }),
            weak_bg_fill: p.accent_soft,
            bg_stroke: egui::Stroke::new(1.0, p.accent),
            corner_radius: radius,
            fg_stroke: egui::Stroke::new(1.0, p.text),
            expansion: 0.0,
        },
        open: egui::style::WidgetVisuals {
            bg_fill: p.card_hover,
            weak_bg_fill: p.card_hover,
            bg_stroke: egui::Stroke::new(1.0, p.stroke_strong),
            corner_radius: radius,
            fg_stroke: egui::Stroke::new(1.0, p.text),
            expansion: 0.0,
        },
    };

    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(c: egui::Color32) -> f32 {
        0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32
    }

    #[test]
    fn light_theme_accent_text_has_contrast() {
        // Regression: light fills are the darkened resolve_light() colours.
        // on_accent must be computed from those, not the bright dark-theme ones.
        for accent in [
            Accent::Blue,
            Accent::Violet,
            Accent::Emerald,
            Accent::Amber,
            Accent::Rose,
            Accent::Cyan,
        ] {
            let p = Palette::for_theme(egui::Theme::Light, accent, [0x5B, 0x9D, 0xFF]);
            let delta = (luma(p.accent) - luma(p.on_accent)).abs();
            assert!(
                delta > 80.0,
                "light accent {:?}: text/fill brightness delta {:.0} too small",
                accent,
                delta
            );
        }
    }

    #[test]
    fn dark_theme_accent_text_has_contrast() {
        for accent in [
            Accent::Blue,
            Accent::Violet,
            Accent::Emerald,
            Accent::Amber,
            Accent::Rose,
            Accent::Cyan,
        ] {
            let p = Palette::for_theme(egui::Theme::Dark, accent, [0x5B, 0x9D, 0xFF]);
            let delta = (luma(p.accent) - luma(p.on_accent)).abs();
            assert!(
                delta > 80.0,
                "dark accent {:?}: text/fill brightness delta {:.0} too small",
                accent,
                delta
            );
        }
    }

    #[test]
    fn glass_palette_changes_surfaces_and_keeps_text_readable() {
        // The toggle used to only style egui's stock widgets, which the app
        // barely uses — so it looked like a no-op. The surface colours our
        // hand-painted cards actually read from must change, and stay legible.
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let plain = Palette::for_theme(theme, Accent::Blue, [0, 0, 0]);
            let glass = plain.with_glass();
            let g = glass.glass.expect("with_glass attaches glass colours");
            let d = luma(g.surface) - luma(plain.card);
            assert!(
                d.abs() > 6.0,
                "{theme:?}: glass surface must visibly differ from plain card"
            );
            assert!(
                contrast_ratio(plain.text, g.surface) >= AA_TEXT,
                "{theme:?}: text must stay AA on glass surface"
            );
            assert!(
                contrast_ratio(glass.text_weak, g.surface) >= AA_TEXT,
                "{theme:?}: weak text must stay AA on glass surface"
            );
            assert_ne!(g.surface, g.surface_hover, "hover state must be visible");
        }
    }

    #[test]
    fn plain_palette_does_not_tint_its_surfaces() {
        let p = Palette::for_theme(egui::Theme::Light, Accent::Blue, [0, 0, 0]);
        assert!(p.glass.is_none());
        assert_eq!(p.surface(), p.card);
        assert_eq!(p.surface_hover(), p.card_hover);
        assert_eq!(p.page_fill(), p.bg);
        assert_eq!(p.rail_fill(), p.rail);
    }

    const ACCENTS: [Accent; 6] = [
        Accent::Blue,
        Accent::Violet,
        Accent::Emerald,
        Accent::Amber,
        Accent::Rose,
        Accent::Cyan,
    ];

    #[test]
    fn contrast_ratio_matches_wcag_reference() {
        let white = egui::Color32::WHITE;
        let black = egui::Color32::BLACK;
        assert!((contrast_ratio(white, black) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(white, white) - 1.0).abs() < 0.01);
    }

    #[test]
    fn light_theme_text_clears_aa_on_every_surface() {
        for accent in ACCENTS {
            let p = Palette::for_theme(egui::Theme::Light, accent, [0x5B, 0x9D, 0xFF]);
            let soft_on_card = flatten(p.accent_soft, p.card);
            let soft_on_rail = flatten(p.accent_soft, p.rail);
            for (name, surface) in [
                ("card", p.card),
                ("bg", p.bg),
                ("accent_soft/card", soft_on_card),
                ("accent_soft/rail", soft_on_rail),
            ] {
                let r = contrast_ratio(p.accent, surface);
                assert!(
                    r >= AA_TEXT,
                    "light {:?} accent on {name}: {r:.2} < {AA_TEXT}",
                    accent
                );
            }
            let on = contrast_ratio(p.on_accent, p.accent);
            assert!(
                on >= AA_TEXT,
                "light {:?} label on accent fill: {on:.2}",
                accent
            );
        }
        let p = Palette::for_theme(egui::Theme::Light, Accent::Blue, [0x5B, 0x9D, 0xFF]);
        for (name, color) in [
            ("success", p.success),
            ("warn", p.warn),
            ("danger", p.danger),
            ("text_weak", p.text_weak),
        ] {
            for (surface_name, surface) in [("card", p.card), ("bg", p.bg)] {
                let r = contrast_ratio(color, surface);
                assert!(
                    r >= AA_TEXT,
                    "light {name} on {surface_name}: {r:.2} < {AA_TEXT}"
                );
            }
        }
    }

    #[test]
    fn dark_theme_text_clears_aa() {
        for accent in ACCENTS {
            let p = Palette::for_theme(egui::Theme::Dark, accent, [0x5B, 0x9D, 0xFF]);
            let soft_on_card = flatten(p.accent_soft, p.card);
            for (name, surface) in [
                ("card", p.card),
                ("bg", p.bg),
                ("accent_soft", soft_on_card),
            ] {
                let r = contrast_ratio(p.accent, surface);
                assert!(
                    r >= AA_TEXT,
                    "dark {:?} accent on {name}: {r:.2} < {AA_TEXT}",
                    accent
                );
            }
            let on = contrast_ratio(p.on_accent, p.accent);
            assert!(
                on >= AA_TEXT,
                "dark {:?} label on accent fill: {on:.2}",
                accent
            );
        }
        let p = Palette::for_theme(egui::Theme::Dark, Accent::Blue, [0x5B, 0x9D, 0xFF]);
        for (name, color) in [
            ("success", p.success),
            ("warn", p.warn),
            ("danger", p.danger),
            ("text_weak", p.text_weak),
        ] {
            let r = contrast_ratio(color, p.card);
            assert!(r >= AA_TEXT, "dark {name} on card: {r:.2} < {AA_TEXT}");
        }
    }

    #[test]
    fn custom_accent_is_darkened_until_it_clears_aa() {
        // A neon pick would otherwise be unreadable on a white card.
        for custom in [[0x7C, 0xFF, 0x00], [0xFF, 0xFF, 0x00], [0xFF, 0xFF, 0xFF]] {
            let p = Palette::for_theme(egui::Theme::Light, Accent::Custom, custom);
            let r = contrast_ratio(p.accent, p.card);
            assert!(r >= AA_TEXT, "custom {custom:?} on card: {r:.2}");
            assert!(contrast_ratio(p.on_accent, p.accent) >= AA_TEXT);
        }
    }
}
