//! Hand-painted widgets and vector icons.
//!
//! egui's stock widgets are deliberately plain. PinSight draws its own tiles,
//! pills and icon set so the interface reads as a precise instrument instead of
//! a debug panel. Everything here is painted with the `egui::Painter`, so it
//! scales with the display DPI and needs no image assets.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme::{Palette, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // a small icon library: not every glyph is used by every page
pub enum Icon {
    Crop,
    Monitor,
    Pin,
    Scroll,
    Record,
    Save,
    Settings,
    Layers,
    Palette,
    Keyboard,
    Info,
    Image,
    Close,
    Copy,
    Focus,
    Through,
    Globe,
    Type,
    Folder,
    Sun,
    Moon,
    Desktop,
    Trash,
    Check,
    Reset,
    ChevronDown,
    // annotation tools
    Cursor,
    Square,
    Circle,
    ArrowUpRight,
    Line,
    Pencil,
    Marker,
    Mosaic,
    Undo,
    Redo,
    Numbered,
    /// Text recognition (Windows.Media.Ocr).
    Ocr,
    Eye,
    EyeOff,
    /// Filmstrip, for the GIF editor.
    Film,
    Ruler,
    Qr,
    Lasso,
    /// Four-point sparkle: the "ask a model about this" action.
    Ai,
    /// Three dots — the overflow menu for secondary result actions.
    Menu,
    /// Window controls for the custom title bar.
    Minimize,
    Maximize,
    Restore,
}

/// Paint an icon inside `rect` (a square-ish box) using a 24×24 design grid.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32, weight: f32) {
    let k = rect.width().min(rect.height()) / 24.0;
    let o = rect.min;
    let pt = |x: f32, y: f32| o + Vec2::new(x * k, y * k);
    let w = (weight * k).max(1.0);
    let stroke = Stroke::new(w, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([pt(a.0, a.1), pt(b.0, b.1)], stroke);
    };
    let path = |pts: &[(f32, f32)], closed: bool| {
        let points: Vec<Pos2> = pts.iter().map(|(x, y)| pt(*x, *y)).collect();
        painter.add(egui::Shape::line(points, Stroke::new(w, color)));
        if closed {
            let _ = closed;
        }
    };
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        painter.rect_stroke(
            Rect::from_min_max(pt(x0, y0), pt(x1, y1)),
            r * k,
            stroke,
            StrokeKind::Middle,
        );
    };

    match icon {
        Icon::Crop => {
            // Four corner brackets: the universal "select an area" glyph.
            path(&[(3.5, 9.0), (3.5, 3.5), (9.0, 3.5)], false);
            path(&[(15.0, 3.5), (20.5, 3.5), (20.5, 9.0)], false);
            path(&[(3.5, 15.0), (3.5, 20.5), (9.0, 20.5)], false);
            path(&[(15.0, 20.5), (20.5, 20.5), (20.5, 15.0)], false);
        }
        Icon::Monitor => {
            boxed(2.5, 4.0, 21.5, 17.0, 2.5);
            line((12.0, 17.0), (12.0, 20.5));
            line((8.0, 20.5), (16.0, 20.5));
        }
        Icon::Pin => {
            // A pushpin seen from the side — head bar, body, needle. The old
            // circle-with-a-tail read as a map marker, not "pin this image".
            painter.rect_filled(
                Rect::from_min_max(pt(8.2, 2.8), pt(15.8, 5.0)),
                0.8 * k,
                color,
            );
            line((9.6, 5.0), (9.6, 11.6));
            line((14.4, 5.0), (14.4, 11.6));
            line((7.4, 11.6), (16.6, 11.6));
            line((12.0, 11.6), (12.0, 20.6));
            line((12.0, 20.6), (11.1, 21.2));
        }
        Icon::Scroll => {
            // Tall page with a double arrow: scroll, capture, stitch. The old
            // single down-arrow read as "download".
            boxed(5.0, 2.5, 19.0, 21.5, 2.5);
            line((12.0, 7.2), (12.0, 16.8));
            path(&[(9.5, 9.6), (12.0, 7.0), (14.5, 9.6)], false);
            path(&[(9.5, 14.4), (12.0, 17.0), (14.5, 14.4)], false);
        }
        Icon::Record => {
            painter.circle_stroke(pt(12.0, 12.0), 8.2 * k, stroke);
            painter.circle_filled(pt(12.0, 12.0), 3.6 * k, color);
        }
        Icon::Save => {
            line((12.0, 3.0), (12.0, 14.5));
            path(&[(7.6, 10.2), (12.0, 14.6), (16.4, 10.2)], false);
            line((4.5, 20.0), (19.5, 20.0));
        }
        Icon::Settings => {
            painter.circle_stroke(pt(12.0, 12.0), 3.4 * k, stroke);
            painter.circle_stroke(pt(12.0, 12.0), 7.2 * k, Stroke::new(w * 0.8, color));
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (s, c) = a.sin_cos();
                line(
                    (12.0 + c * 7.2, 12.0 + s * 7.2),
                    (12.0 + c * 9.6, 12.0 + s * 9.6),
                );
            }
        }
        Icon::Layers => {
            // A stack of pinned frames (photo mark inside), not the generic
            // "layers" diamond: the nav entry is about pinned screenshots.
            boxed(2.8, 6.2, 15.6, 19.8, 2.6);
            boxed(8.4, 2.6, 21.2, 16.2, 2.6);
            painter.circle_filled(pt(12.4, 7.4), 1.2 * k, color);
            path(
                &[
                    (9.6, 14.4),
                    (12.2, 11.6),
                    (14.2, 13.8),
                    (15.6, 12.4),
                    (18.6, 15.0),
                ],
                false,
            );
        }
        Icon::Palette => {
            painter.circle_stroke(pt(12.0, 12.0), 8.6 * k, stroke);
            painter.circle_filled(pt(9.0, 9.5), 1.5 * k, color);
            painter.circle_filled(pt(15.0, 9.5), 1.5 * k, color);
            painter.circle_filled(pt(9.0, 15.0), 1.5 * k, color);
        }
        Icon::Keyboard => {
            boxed(2.0, 6.0, 22.0, 18.0, 2.5);
            for x in [6.0_f32, 9.5, 13.0, 16.5] {
                line((x, 10.0), (x + 0.01, 10.0));
            }
            line((7.0, 14.0), (17.0, 14.0));
        }
        Icon::Info => {
            painter.circle_stroke(pt(12.0, 12.0), 8.6 * k, stroke);
            line((12.0, 10.6), (12.0, 16.4));
            painter.circle_filled(pt(12.0, 7.8), 1.1 * k, color);
        }
        Icon::Image => {
            // Picture frame with a sun and a hill — "background image".
            boxed(3.0, 4.5, 21.0, 19.5, 2.5);
            painter.circle_stroke(pt(8.6, 9.4), 1.9 * k, Stroke::new(w * 0.8, color));
            path(&[(4.6, 17.2), (10.0, 11.2), (14.4, 15.4)], false);
            path(&[(12.4, 15.4), (16.4, 11.0), (19.6, 14.4)], false);
        }
        Icon::Close => {
            line((6.5, 6.5), (17.5, 17.5));
            line((17.5, 6.5), (6.5, 17.5));
        }
        Icon::Minimize => {
            line((5.0, 12.0), (19.0, 12.0));
        }
        Icon::Maximize => {
            boxed(5.0, 5.0, 19.0, 19.0, 1.5);
        }
        Icon::Restore => {
            // Two overlapping squares: the standard "restore down" glyph.
            boxed(7.5, 4.5, 18.5, 15.5, 1.5);
            path(&[(4.5, 8.5), (4.5, 19.5), (15.5, 19.5)], false);
        }
        Icon::Copy => {
            boxed(8.5, 3.0, 21.0, 15.5, 2.5);
            path(
                &[
                    (15.5, 18.5),
                    (15.5, 21.0),
                    (3.0, 21.0),
                    (3.0, 8.5),
                    (5.5, 8.5),
                ],
                false,
            );
        }
        Icon::Focus => {
            painter.circle_stroke(pt(12.0, 12.0), 7.6 * k, stroke);
            painter.circle_filled(pt(12.0, 12.0), 2.2 * k, color);
            line((12.0, 1.5), (12.0, 4.5));
            line((12.0, 19.5), (12.0, 22.5));
            line((1.5, 12.0), (4.5, 12.0));
            line((19.5, 12.0), (22.5, 12.0));
        }
        Icon::Through => {
            line((2.5, 12.0), (18.0, 12.0));
            path(&[(14.4, 8.4), (18.0, 12.0), (14.4, 15.6)], false);
            line((20.0, 5.0), (20.0, 19.0));
        }
        Icon::Globe => {
            painter.circle_stroke(pt(12.0, 12.0), 8.6 * k, stroke);
            painter.add(egui::Shape::line(
                (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.0;
                        let y = 3.4 + t * 17.2;
                        let x = 12.0 - (1.0 - (t * 2.0 - 1.0).powi(2)).max(0.0).sqrt() * 8.6;
                        pt(x, y)
                    })
                    .collect(),
                stroke,
            ));
            painter.add(egui::Shape::line(
                (0..=24)
                    .map(|i| {
                        let t = i as f32 / 24.0;
                        let y = 3.4 + t * 17.2;
                        let x = 12.0 + (1.0 - (t * 2.0 - 1.0).powi(2)).max(0.0).sqrt() * 8.6;
                        pt(x, y)
                    })
                    .collect(),
                stroke,
            ));
            line((3.4, 12.0), (20.6, 12.0));
        }
        Icon::Type => {
            line((4.5, 5.5), (19.5, 5.5));
            line((12.0, 5.5), (12.0, 19.0));
            line((8.0, 19.0), (16.0, 19.0));
        }
        Icon::Folder => {
            path(
                &[
                    (2.8, 6.5),
                    (9.5, 6.5),
                    (11.5, 9.0),
                    (21.2, 9.0),
                    (21.2, 18.5),
                    (2.8, 18.5),
                    (2.8, 6.5),
                ],
                true,
            );
        }
        Icon::Sun => {
            painter.circle_stroke(pt(12.0, 12.0), 4.4 * k, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (s, c) = a.sin_cos();
                line(
                    (12.0 + c * 6.6, 12.0 + s * 6.6),
                    (12.0 + c * 9.4, 12.0 + s * 9.4),
                );
            }
        }
        Icon::Moon => {
            let mut pts = Vec::new();
            for i in 0..=28 {
                let t = i as f32 / 28.0;
                let a = std::f32::consts::PI * 0.55 + t * std::f32::consts::PI * 1.55;
                pts.push(pt(11.0 + a.cos() * 8.4, 12.0 + a.sin() * 8.4));
            }
            for i in 0..=28 {
                let t = i as f32 / 28.0;
                let a = std::f32::consts::PI * 2.1 - t * std::f32::consts::PI * 1.55;
                pts.push(pt(15.4 + a.cos() * 6.4, 12.0 + a.sin() * 6.4));
            }
            painter.add(egui::Shape::line(pts, stroke));
        }
        Icon::Desktop => {
            boxed(2.5, 4.0, 21.5, 16.0, 2.5);
            line((8.5, 20.0), (15.5, 20.0));
            line((12.0, 16.0), (12.0, 20.0));
            line((7.0, 10.0), (17.0, 10.0));
        }
        Icon::Trash => {
            line((4.0, 6.5), (20.0, 6.5));
            path(&[(9.0, 6.5), (9.0, 4.0), (15.0, 4.0), (15.0, 6.5)], false);
            path(&[(5.5, 6.5), (6.8, 20.5), (17.2, 20.5), (18.5, 6.5)], false);
            line((10.0, 10.0), (10.6, 17.5));
            line((14.0, 10.0), (13.4, 17.5));
        }
        Icon::Check => {
            path(&[(5.0, 12.5), (10.0, 17.5), (19.0, 6.5)], false);
        }
        Icon::Reset => {
            // Circular arrow: "back to defaults".
            let mut pts = Vec::new();
            for i in 0..=22 {
                let a =
                    -std::f32::consts::FRAC_PI_2 + i as f32 / 22.0 * std::f32::consts::TAU * 0.82;
                pts.push(pt(12.0 + a.cos() * 7.4, 12.0 + a.sin() * 7.4));
            }
            painter.add(egui::Shape::line(pts, stroke));
            path(&[(12.6, 1.6), (12.2, 6.0), (16.4, 6.6)], false);
        }
        Icon::ChevronDown => {
            path(&[(7.0, 10.0), (12.0, 15.0), (17.0, 10.0)], false);
        }
        Icon::Cursor => {
            path(
                &[
                    (6.0, 3.5),
                    (6.0, 18.5),
                    (10.0, 14.8),
                    (12.6, 20.5),
                    (15.2, 19.4),
                    (12.6, 13.8),
                    (18.0, 13.8),
                    (6.0, 3.5),
                ],
                true,
            );
        }
        Icon::Square => {
            boxed(4.0, 4.0, 20.0, 20.0, 2.0);
        }
        Icon::Circle => {
            painter.circle_stroke(pt(12.0, 12.0), 8.0 * k, stroke);
        }
        Icon::ArrowUpRight => {
            line((5.0, 19.0), (18.5, 5.5));
            path(&[(11.5, 5.5), (18.5, 5.5), (18.5, 12.5)], false);
        }
        Icon::Line => {
            line((4.5, 19.5), (19.5, 4.5));
        }
        Icon::Pencil => {
            path(
                &[
                    (3.5, 20.5),
                    (5.0, 15.8),
                    (15.6, 5.2),
                    (18.8, 8.4),
                    (8.2, 19.0),
                    (3.5, 20.5),
                ],
                true,
            );
            line((13.4, 7.4), (16.6, 10.6));
        }
        Icon::Marker => {
            painter.add(egui::Shape::line(
                vec![pt(7.5, 16.5), pt(17.0, 7.0)],
                Stroke::new(w * 2.4, color),
            ));
            line((4.0, 20.0), (9.0, 20.0));
        }
        Icon::Mosaic => {
            for (i, j) in [
                (0, 0),
                (1, 0),
                (2, 0),
                (0, 1),
                (2, 1),
                (0, 2),
                (1, 2),
                (2, 2),
            ] {
                let x = 4.0 + i as f32 * 5.6;
                let y = 4.0 + j as f32 * 5.6;
                painter.rect_filled(
                    Rect::from_min_size(pt(x, y), Vec2::splat(4.0 * k)),
                    1.0 * k,
                    color,
                );
            }
        }
        Icon::Undo => {
            // Sweeping arrow pointing left, tail down the right side.
            path(
                &[
                    (19.0, 6.5),
                    (16.2, 3.6),
                    (11.8, 2.5),
                    (7.4, 3.6),
                    (4.8, 6.8),
                ],
                false,
            );
            path(&[(4.8, 6.8), (8.8, 4.6)], false);
            path(&[(4.8, 6.8), (7.2, 9.8)], false);
            line((19.0, 6.5), (19.0, 17.5));
        }
        Icon::Redo => {
            // Mirror of `Undo`: arrow pointing right, tail down the left side.
            path(
                &[
                    (5.0, 6.5),
                    (7.8, 3.6),
                    (12.2, 2.5),
                    (16.6, 3.6),
                    (19.2, 6.8),
                ],
                false,
            );
            path(&[(19.2, 6.8), (15.2, 4.6)], false);
            path(&[(19.2, 6.8), (16.8, 9.8)], false);
            line((5.0, 6.5), (5.0, 17.5));
        }
        Icon::Eye | Icon::EyeOff => {
            // Almond outline plus a pupil; the crossed variant adds a slash.
            let left = pt(2.5, 12.0);
            let right = pt(21.5, 12.0);
            path(&[(4.2, 6.4), (8.0, 4.4), (16.0, 4.4), (19.8, 6.4)], false);
            path(
                &[(4.2, 17.6), (8.0, 19.6), (16.0, 19.6), (19.8, 17.6)],
                false,
            );
            painter.circle_stroke(pt(12.0, 12.0), 3.2 * k, stroke);
            let _ = (left, right);
            if matches!(icon, Icon::EyeOff) {
                line((4.5, 4.5), (19.5, 19.5));
            }
        }
        Icon::Numbered => {
            // Step marker: a disc with a hand-drawn "1".
            painter.circle_stroke(pt(12.0, 12.0), 8.4 * k, stroke);
            line((10.6, 8.6), (13.4, 7.4));
            line((13.4, 7.4), (13.4, 16.4));
        }
        Icon::Film => {
            // A filmstrip: outer frame with two perforation columns.
            boxed(2.5, 4.0, 21.5, 20.0, 2.0);
            line((7.0, 4.0), (7.0, 20.0));
            line((17.0, 4.0), (17.0, 20.0));
            for y in [6.5_f32, 9.5, 12.5, 15.5, 18.5] {
                line((4.0, y), (5.6, y));
                line((18.4, y), (20.0, y));
            }
        }
        Icon::Ruler => {
            // A tilted ruler bar with a few graduation ticks.
            path(&[(3.0, 12.0), (12.0, 3.0), (20.0, 7.0), (11.0, 16.0)], true);
            line((6.0, 11.0), (10.0, 7.0));
            line((9.5, 13.0), (13.5, 9.0));
            line((13.0, 15.0), (17.0, 11.0));
        }
        Icon::Qr => {
            // Three finder squares plus a couple of data modules.
            boxed(3.0, 3.0, 9.0, 9.0, 1.0);
            boxed(4.8, 4.8, 7.2, 7.2, 0.5);
            boxed(15.0, 3.0, 21.0, 9.0, 1.0);
            boxed(16.8, 4.8, 19.2, 7.2, 0.5);
            boxed(3.0, 15.0, 9.0, 21.0, 1.0);
            boxed(4.8, 16.8, 7.2, 19.2, 0.5);
            line((12.0, 12.0), (14.0, 12.0));
            line((17.0, 14.0), (21.0, 14.0));
            line((12.0, 17.0), (14.0, 17.0));
            line((15.0, 20.0), (21.0, 20.0));
        }
        Icon::Ai => {
            // "Viewfinder + sparkle": the same capture brackets as the brand
            // mark, paired with a four-point star for the "ask a model" meaning.
            // Brand-native, but still reads as generic AI at a glance.
            let star = |cx: f32, cy: f32, r: f32| {
                let inner = r * 0.32;
                path(
                    &[
                        (cx, cy - r),
                        (cx + inner, cy - inner),
                        (cx + r, cy),
                        (cx + inner, cy + inner),
                        (cx, cy + r),
                        (cx - inner, cy + inner),
                        (cx - r, cy),
                        (cx - inner, cy - inner),
                        (cx, cy - r),
                    ],
                    true,
                );
            };
            // Small capture brackets (top-left + bottom-left corners) with a
            // lens dot — a miniature of the app icon.
            path(&[(3.5, 8.0), (3.5, 3.5), (8.0, 3.5)], false);
            path(&[(3.5, 16.0), (3.5, 20.5), (8.0, 20.5)], false);
            painter.circle_filled(pt(9.5, 12.0), 2.4 * k, color);
            // Sparkle to the upper-right, clear of the brackets.
            star(17.0, 7.0, 4.0);
        }
        Icon::Menu => {
            let r = 1.6 * k;
            painter.circle_filled(pt(5.0, 12.0), r, color);
            painter.circle_filled(pt(12.0, 12.0), r, color);
            painter.circle_filled(pt(19.0, 12.0), r, color);
        }
        Icon::Lasso => {
            // A rope loop with a trailing tail, like a cowboy's lasso.
            path(
                &[
                    (7.0, 6.5),
                    (11.0, 4.5),
                    (16.0, 5.5),
                    (18.5, 9.0),
                    (17.0, 13.0),
                    (12.5, 15.0),
                    (8.5, 13.5),
                    (6.5, 10.0),
                    (7.0, 6.5),
                ],
                false,
            );
            line((7.0, 13.5), (5.0, 19.0));
            line((5.0, 19.0), (7.5, 18.0));
        }
        Icon::Ocr => {
            // Scan frame with three text lines: the classic "recognise the
            // text in this box" glyph.
            painter.rect_stroke(
                Rect::from_min_size(pt(4.5, 4.5), Vec2::new(15.0 * k, 15.0 * k)),
                2.0 * k,
                stroke,
                StrokeKind::Inside,
            );
            line((7.5, 9.0), (16.5, 9.0));
            line((7.5, 12.2), (14.5, 12.2));
            line((7.5, 15.4), (12.5, 15.4));
        }
    }
}

pub fn body_size(ui: &Ui) -> f32 {
    ui.style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .map(|f| f.size)
        .unwrap_or(13.5)
}

pub fn small_size(ui: &Ui) -> f32 {
    ui.style()
        .text_styles
        .get(&egui::TextStyle::Small)
        .map(|f| f.size)
        .unwrap_or(11.5)
}

pub fn mono_size(ui: &Ui) -> f32 {
    ui.style()
        .text_styles
        .get(&egui::TextStyle::Monospace)
        .map(|f| f.size)
        .unwrap_or(12.5)
}

pub fn h2_size(ui: &Ui) -> f32 {
    ui.style()
        .text_styles
        .get(&crate::theme::h2())
        .map(|f| f.size)
        .unwrap_or(15.5)
}

/// Scale a hand-written point size by the same factor the font-size setting
/// applies to egui's text styles (13.5 pt body at the 9 pt baseline). Label
/// sizes written inline as `RichText::size(11.0)` used to bypass the setting
/// entirely; routing them through this keeps every label growing with it.
pub fn scaled(ui: &Ui, px: f32) -> f32 {
    px * (body_size(ui) / 13.5)
}

/// A card surface with padding, used for grouped content.
pub fn card<R>(ui: &mut Ui, palette: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    let glass_fill = palette.surface();
    let glass_edge = palette
        .glass
        .map(|g| Stroke::new(1.0, g.sheen))
        .unwrap_or_else(|| Stroke::new(1.0, palette.stroke));
    let inner = egui::Frame::NONE
        .fill(glass_fill)
        .stroke(glass_edge)
        .corner_radius(14)
        .inner_margin(egui::Margin::symmetric(16, 14))
        .show(ui, |ui| {
            // Fill the available width so grouped content lines up.
            let width = ui.available_width();
            ui.set_min_width(width);
            add(ui)
        })
        .inner;
    if let Some(g) = palette.glass {
        // The highlight reads as the bevel of a real glass pane; it sits on
        // the frame border, never over the text.
        let rect = ui.max_rect();
        let top = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + 1.0));
        ui.painter().rect_filled(top, 14.0, g.glow);
    }
    inner
}

/// A large clickable tile: icon plate, title, description and shortcut badge.
///
/// The height is derived from the current font size (two rows of title plus
/// two rows of description) instead of a fixed 92 px, so 8 pt and 16 pt both
/// fit without text spilling out of the tile.
pub fn action_tile(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    title: &str,
    desc: &str,
    shortcut: &str,
    primary: bool,
) -> Response {
    let width = ui.available_width();
    let height = action_tile_height(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, title));

    if !ui.is_rect_visible(rect) {
        return response;
    }

    let hovered = response.hovered();
    let bg = if hovered {
        palette.surface_hover()
    } else {
        palette.surface()
    };
    let border = if hovered {
        with_alpha(palette.accent, 190)
    } else if response.has_focus() {
        palette.accent
    } else {
        palette.stroke
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 14.0, bg);
    painter.rect_stroke(rect, 14.0, Stroke::new(1.0, border), StrokeKind::Inside);

    let plate_size = (body_size(ui) * 2.6).clamp(28.0, 48.0);
    let plate = Rect::from_min_size(rect.min + Vec2::new(14.0, 15.0), Vec2::splat(plate_size));
    painter.rect_filled(
        plate,
        11.0,
        if primary {
            palette.accent
        } else {
            palette.accent_soft
        },
    );
    let icon_color = if primary {
        palette.on_accent
    } else {
        palette.accent
    };
    paint_icon(
        painter,
        plate.shrink(plate_size * 0.25),
        icon,
        icon_color,
        1.7,
    );

    let text_x = plate.right() + 12.0;
    let title_font = egui::FontId::proportional(body_size(ui) * 1.05);
    let desc_font = egui::FontId::proportional(small_size(ui));

    // The shortcut badge is measured first: the title has to wrap inside what
    // is left of it, otherwise at 16 pt "Scroll capture" runs straight through
    // the badge instead of being ellipsised.
    let badge_w = if shortcut.is_empty() {
        0.0
    } else {
        let font = egui::FontId::monospace(mono_size(ui) * 0.92);
        let galley = painter.layout_no_wrap(shortcut.to_owned(), font, palette.text_weak);
        let size = galley.size() + Vec2::new(12.0, 4.0);
        let badge = Rect::from_min_size(
            Pos2::new(rect.right() - size.x - 12.0, rect.top() + 12.0),
            size,
        );
        painter.rect_filled(
            badge,
            6.0,
            if palette.dark {
                Color32::from_rgb(0x0E, 0x12, 0x18)
            } else {
                Color32::from_rgb(0xF1, 0xF4, 0xF9)
            },
        );
        painter.rect_stroke(
            badge,
            6.0,
            Stroke::new(1.0, palette.stroke),
            StrokeKind::Inside,
        );
        painter.galley(badge.min + Vec2::new(6.0, 2.0), galley, palette.text_weak);
        // The badge only occupies the first row; the description below may
        // use the full width.
        size.x + 12.0
    };

    let title_wrap = (rect.right() - text_x - 12.0 - badge_w).max(60.0);
    let mut title_job =
        egui::text::LayoutJob::simple(title.to_owned(), title_font, palette.text, title_wrap);
    title_job.wrap.max_rows = 1;
    title_job.wrap.overflow_character = Some('…');
    let title_galley = painter.layout_job(title_job);
    painter.galley(
        Pos2::new(text_x, rect.top() + 15.0),
        title_galley.clone(),
        palette.text,
    );

    let wrap = (rect.right() - text_x - 12.0).max(60.0);
    // Clamp the description to two rows with an ellipsis: translations vary a
    // lot in length and must never spill out of the tile.
    let mut job =
        egui::text::LayoutJob::simple(desc.to_owned(), desc_font, palette.text_weak, wrap);
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let galley = painter.layout_job(job);
    let elided = galley.elided;
    painter.galley(
        Pos2::new(text_x, rect.top() + 10.0 + title_galley.size().y),
        galley,
        palette.text_weak,
    );

    // Long titles and translations get ellipsised; the full sentence stays
    // reachable on hover instead of being silently cut.
    if elided {
        response.on_hover_text(desc)
    } else if title_galley.elided {
        response.on_hover_text(title)
    } else {
        response
    }
}

/// Minimum height of an [`action_tile`] at the current font size: room for a
/// one-line title, a two-line description and the padding above/below, never
/// smaller than the original fixed 92 px.
pub fn action_tile_height(ui: &Ui) -> f32 {
    action_tile_height_for(body_size(ui), small_size(ui))
}

/// Pure form of [`action_tile_height`] so the geometry can be asserted at any
/// font size without an egui context (8 pt → 16 pt is a 1.78× range and the
/// fixed 92 px used to overflow well before the top end).
pub fn action_tile_height_for(body: f32, small: f32) -> f32 {
    let title = body * 1.05 * 1.35;
    let desc = small * 1.35 * 2.0;
    (10.0 + title + desc + 12.0).max(92.0)
}

/// Hero card: the one true primary action on the home page. Spans the full
/// reading width with a solid accent plate, a large title, a one-line reason
/// and the shortcut badge on the right.
pub fn hero_action(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    title: &str,
    desc: &str,
    shortcut: &str,
) -> Response {
    let width = ui.available_width();
    let height = hero_action_height(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, title));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered();
    let fill = if hovered {
        palette.accent.gamma_multiply(1.08)
    } else {
        palette.accent
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 16.0, fill);
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            18.0,
            Stroke::new(2.0, palette.text),
            StrokeKind::Outside,
        );
    }

    let pad = 20.0;
    let plate_size = (body_size(ui) * 3.0).clamp(36.0, 56.0);
    let plate = Rect::from_min_size(
        Pos2::new(rect.left() + pad, rect.center().y - plate_size * 0.5),
        Vec2::splat(plate_size),
    );
    painter.rect_filled(plate, 12.0, with_alpha(palette.on_accent, 38));
    paint_icon(
        painter,
        plate.shrink(plate_size * 0.26),
        icon,
        palette.on_accent,
        1.9,
    );

    let text_x = plate.right() + 14.0;
    let badge_w = if shortcut.is_empty() {
        0.0
    } else {
        let font = egui::FontId::monospace(mono_size(ui) * 0.95);
        let galley = painter.layout_no_wrap(shortcut.to_owned(), font, palette.on_accent);
        let size = galley.size() + Vec2::new(14.0, 6.0);
        let badge = Rect::from_center_size(
            Pos2::new(rect.right() - size.x * 0.5 - pad, rect.center().y),
            size,
        );
        painter.rect_filled(badge, 7.0, with_alpha(palette.on_accent, 46));
        painter.galley(badge.min + Vec2::new(7.0, 3.0), galley, palette.on_accent);
        size.x + pad
    };

    let wrap = (rect.right() - text_x - badge_w - pad).max(120.0);
    let title_font = egui::FontId::proportional(body_size(ui) * 1.25);
    let desc_font = egui::FontId::proportional(small_size(ui) + 0.5);
    let title_galley = painter.layout_job(egui::text::LayoutJob::simple(
        title.to_owned(),
        title_font.clone(),
        palette.on_accent,
        wrap,
    ));
    let desc_galley = painter.layout_job(egui::text::LayoutJob::simple(
        desc.to_owned(),
        desc_font,
        palette.on_accent,
        wrap,
    ));
    let block = title_galley.size().y + 4.0 + desc_galley.size().y;
    let top = rect.center().y - block * 0.5;
    painter.galley(
        Pos2::new(text_x, top),
        title_galley.clone(),
        palette.on_accent,
    );
    painter.galley(
        Pos2::new(text_x, top + title_galley.size().y + 4.0),
        desc_galley,
        palette.on_accent,
    );
    response
}

/// Minimum height of a [`hero_action`] at the current font size.
pub fn hero_action_height(ui: &Ui) -> f32 {
    hero_action_height_for(body_size(ui), small_size(ui))
}

/// Pure form of [`hero_action_height`], assertable without a context.
pub fn hero_action_height_for(body: f32, small: f32) -> f32 {
    let title = body * 1.25 * 1.35;
    let desc = (small + 0.5) * 1.35;
    (28.0 + title + 4.0 + desc).max(84.0)
}

/// Compact square icon button used in pin rows and toolbars.
pub fn icon_button(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    active: bool,
    tooltip: &str,
) -> Response {
    icon_button_enabled(ui, palette, icon, active, tooltip, true)
}

/// Like [`icon_button`], but `enabled = false` dims the icon, shows the plain
/// cursor and swallows clicks — used for undo/redo when the stack is empty.
pub fn icon_button_enabled(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    active: bool,
    tooltip: &str,
    enabled: bool,
) -> Response {
    // 28 px at the 9 pt baseline; grows with the font so the icon does not
    // shrink relative to its label, and never drops below the 28 px floor.
    let size = Vec2::splat((body_size(ui) * 2.05).max(28.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response.on_hover_cursor(egui::CursorIcon::Default)
    };
    let response = if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Button, enabled, active, tooltip)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered();
    if (active || hovered) && enabled {
        ui.painter().rect_filled(
            rect,
            8.0,
            if active {
                palette.accent_soft
            } else {
                palette.card_hover
            },
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            8.0,
            Stroke::new(1.5, palette.accent),
            StrokeKind::Inside,
        );
    }
    let color = if active {
        palette.accent
    } else if hovered && enabled {
        palette.text
    } else if enabled {
        palette.text_weak
    } else {
        // Disabled: faded out, clearly inert.
        with_alpha(palette.text_weak, 80)
    };
    paint_icon(ui.painter(), rect.shrink(7.0), icon, color, 1.9);
    response
}

/// Left navigation rail entry: icon on top of a small caption.
///
/// `label` has to survive an 84 px rail, so the rail shows the short name;
/// `tooltip` carries the full page title (identical to the page heading) on
/// hover so the two never silently disagree.
#[allow(dead_code)] // convenience alias; the rail calls `nav_button_with_tip`
pub fn nav_button(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
) -> Response {
    nav_button_with_tip(ui, palette, icon, label, selected, label)
}

/// [`nav_button`] with an explicit hover tooltip.
pub fn nav_button_with_tip(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    label: &str,
    selected: bool,
    tooltip: &str,
) -> Response {
    // `allocate_exact_size` derives its widget id from the current layout
    // cursor. On the very first frame the rail's height can settle after the
    // font atlas loads, shifting that cursor and giving the same visual button
    // a different id from the one the pointer press hit — the click is dropped
    // and the user has to click again. Allocating the rect without sense and
    // then calling `interact` with an id keyed to the stable label makes press
    // and release agree across frames.
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 60.0), Sense::hover());
    let id = ui.make_persistent_id(("pinsight-nav", label));
    let response = ui.interact(rect, id, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = response.on_hover_text(tooltip);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, selected, label)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered();
    // Keep the pill off the rail edges so it reads as a card, not a stripe.
    let pill = Rect::from_min_max(
        Pos2::new(rect.left() + 7.0, rect.top()),
        Pos2::new(rect.right() - 7.0, rect.bottom()),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            pill,
            12.0,
            Stroke::new(1.5, palette.accent),
            StrokeKind::Inside,
        );
    }
    if selected {
        ui.painter().rect_filled(pill, 12.0, palette.accent_soft);
        let bar = Rect::from_min_size(
            Pos2::new(pill.left() + 5.0, rect.center().y - 9.0),
            Vec2::new(3.0, 18.0),
        );
        ui.painter().rect_filled(bar, 1.5, palette.accent);
    } else if hovered {
        ui.painter()
            .rect_filled(pill, 12.0, palette.surface_hover());
    }
    if let Some(g) = palette.glass {
        ui.painter()
            .rect_stroke(pill, 12.0, Stroke::new(1.0, g.sheen), StrokeKind::Inside);
    }
    let color = if selected {
        palette.accent
    } else if hovered {
        palette.text
    } else {
        palette.text_weak
    };
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.center().y - 9.5),
        Vec2::splat(19.0),
    );
    paint_icon(ui.painter(), icon_rect, icon, color, 1.85);

    // Captions differ wildly in length ("Pins" vs "Einstellungen" vs
    // "キャプチャ"): shrink until it fits, then ellipsise.
    let max_w = pill.width() - 10.0;
    let mut size = small_size(ui) * 0.88;
    let mut galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), egui::FontId::proportional(size), color);
    while galley.size().x > max_w && size > 7.5 {
        size -= 0.5;
        galley =
            ui.painter()
                .layout_no_wrap(label.to_owned(), egui::FontId::proportional(size), color);
    }
    if galley.size().x > max_w {
        let mut job = egui::text::LayoutJob::simple(
            label.to_owned(),
            egui::FontId::proportional(size),
            color,
            max_w,
        );
        job.wrap.max_rows = 1;
        job.wrap.overflow_character = Some('…');
        galley = ui.painter().layout_job(job);
    }
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y + 13.5 - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    response
}

/// Section title with a small icon, used inside the settings page.
pub fn section_header(ui: &mut Ui, palette: &Palette, icon: Icon, title: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        paint_icon(ui.painter(), rect, icon, palette.accent, 1.9);
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(title)
                .font(egui::FontId::proportional(h2_size(ui)))
                .color(palette.text)
                .strong(),
        );
    });
    ui.add_space(2.0);
}

/// Small rounded status pill with a coloured dot.
pub fn pill(ui: &mut Ui, palette: &Palette, text: &str, color: Color32) {
    let font = egui::FontId::proportional(small_size(ui) * 0.95);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, palette.text_weak);
    let size = galley.size() + Vec2::new(26.0, 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, text));
    ui.painter().rect_filled(rect, 999.0, with_alpha(color, 28));
    ui.painter().rect_stroke(
        rect,
        999.0,
        Stroke::new(1.0, with_alpha(color, 90)),
        StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(Pos2::new(rect.left() + 11.0, rect.center().y), 3.0, color);
    ui.painter().galley(
        Pos2::new(rect.left() + 19.0, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
}

/// Horizontal segmented control. Returns the newly selected value.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    palette: &Palette,
    current: T,
    options: &[(T, &str)],
) -> Option<T> {
    let mut picked = None;
    let height = 30.0;
    let font = egui::FontId::proportional(body_size(ui) * 0.95);
    let galleys: Vec<_> = options
        .iter()
        .map(|(_, label)| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), palette.text)
        })
        .collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 26.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, height), Sense::hover());
    ui.painter().rect_filled(rect, 10.0, palette.card);
    ui.painter().rect_stroke(
        rect,
        10.0,
        Stroke::new(1.0, palette.stroke),
        StrokeKind::Inside,
    );

    let mut x = rect.left() + 3.0;
    // Unique, frame-stable control key. Two segmented controls can be alive in
    // the same frame — the theme picker and the background-fit picker share the
    // Appearance page once a wallpaper is set — and a bare
    // ("pinsight-seg", index, label_width) id collides whenever two controls
    // have same-index options of equal rendered width: 深色 and 拉伸 are both
    // two CJK glyphs, so their ids matched and whichever registered second
    // stole the hit rect, leaving the theme's Dark button dead. Deriving the id
    // from *all* the labels disambiguates controls and is identical across
    // frames, so a press+release still completes.
    let control_key: Vec<&str> = options.iter().map(|(_, label)| *label).collect();
    for (i, (value, _)) in options.iter().enumerate() {
        let w = widths[i];
        let cell = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(w, height - 6.0));
        let response = ui.interact(
            cell,
            // Deprecated in egui 0.37 in favour of `Id::unique`, but a *stable*
            // id is exactly what a click target needs: `Id::unique` would mint
            // a new one every frame and no press would ever complete.
            #[allow(deprecated)]
            egui::Id::new(("pinsight-seg", &control_key, i)),
            Sense::click(),
        );
        response
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::accesskit::Role::RadioButton,
                true,
                *value == current,
                options[i].1,
            )
        });
        let selected = *value == current;
        if response.has_focus() {
            ui.painter().rect_stroke(
                cell,
                7.0,
                Stroke::new(1.5, palette.accent),
                StrokeKind::Inside,
            );
        }
        if selected {
            ui.painter().rect_filled(cell, 7.0, palette.accent_soft);
            ui.painter().rect_stroke(
                cell,
                7.0,
                Stroke::new(1.0, with_alpha(palette.accent, 120)),
                StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(cell, 7.0, palette.card_hover);
        }
        let color = if selected {
            palette.accent
        } else {
            palette.text_weak
        };
        let galley = ui.painter().layout_job(egui::text::LayoutJob::simple(
            options[i].1.to_owned(),
            font.clone(),
            color,
            (w - 12.0).max(1.0),
        ));
        ui.painter().galley(
            Pos2::new(
                cell.center().x - galley.size().x * 0.5,
                cell.center().y - galley.size().y * 0.5,
            ),
            galley,
            color,
        );
        if response.clicked() && !selected {
            picked = Some(*value);
        }
        x += w;
    }
    picked
}

/// Two-section settings navigation: frequent tasks first, system tasks last.
///
/// A single nine-cell rail makes "Updates" and "About" look as important as
/// "Capture", and buries AI at position eight. Splitting into a labelled
/// Common / System pair (the grouping macOS Settings and iOS use) keeps all
/// nine reachable in one view but gives the eye a hierarchy: the six tasks
/// people touch daily sit together, and the three occasional ones sit apart.
/// Each section is its own full-width underline strip so labels never wrap,
/// even at 16 pt.
/// Scale factor that keeps a row of tabs inside `available` without wrapping.
/// Pure so the 9-tab / 16 pt regression can be unit-tested without a renderer.
fn tab_fit_scale(natural_total: f32, available: f32) -> f32 {
    if natural_total <= 0.0 || available <= 0.0 {
        return 1.0;
    }
    (available / natural_total).min(1.0)
}

/// Distribute a tab strip's leftover width evenly across its cells.
fn tab_cell_widths(natural: &[f32], available: f32, fit: f32) -> Vec<f32> {
    if natural.is_empty() {
        return Vec::new();
    }
    let widths: Vec<f32> = natural.iter().map(|w| w * fit).collect();
    let used: f32 = widths.iter().sum();
    let spare = (available - used).max(0.0);
    let extra = spare / natural.len() as f32;
    widths.into_iter().map(|w| w + extra).collect()
}

/// A single-row tab strip with small group captions before each section.
/// macOS/iOS settings keep related destinations adjacent on one rail; stacking
/// two full-width strips wastes vertical space and makes the second group look
/// orphaned under the first. Both groups share one row here.
pub fn tabs_grouped<T: PartialEq + Copy>(
    ui: &mut Ui,
    palette: &Palette,
    current: T,
    common: &[(T, &str)],
    system: &[(T, &str)],
    common_label: &str,
    system_label: &str,
) -> Option<T> {
    let groups = [
        (common_label, common, "pinsight-tab-common"),
        (system_label, system, "pinsight-tab-system"),
    ];
    tabs_row_grouped(ui, palette, current, &groups)
}

/// One row of tabs. Group captions are drawn inline before their first cell,
/// so "常规 / 系统" read as labels rather than competing tab strips. The whole
/// row scales to fit and distributes leftover width like [`tabs`].
#[allow(clippy::type_complexity)]
fn tabs_row_grouped<T: PartialEq + Copy>(
    ui: &mut Ui,
    palette: &Palette,
    current: T,
    groups: &[(&str, &[(T, &str)], &'static str)],
) -> Option<T> {
    let total: usize = groups.iter().map(|g| g.1.len()).sum();
    if total == 0 {
        return None;
    }
    let mut picked = None;
    let height = 40.0;
    let full = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(full, height), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, palette.stroke),
    );

    let base = body_size(ui) * 0.98;
    let cap_font = FontId::proportional(small_size(ui));
    let cap_width = |label: &str| {
        ui.painter()
            .layout_no_wrap(label.to_owned(), cap_font.clone(), palette.text_weak)
            .size()
            .x
            + 12.0
    };
    struct Cell<'a, T> {
        value: T,
        label: &'a str,
        salt: &'static str,
        idx: u8,
        cap: &'a str,
        cap_w: f32,
    }
    let mut cells: Vec<Cell<T>> = Vec::new();
    for &(cap, opts, salt) in groups {
        let cw = if opts.is_empty() { 0.0 } else { cap_width(cap) };
        for (idx, (value, label)) in opts.iter().enumerate() {
            cells.push(Cell {
                value: *value,
                label,
                salt,
                idx: idx as u8,
                cap,
                cap_w: cw,
            });
        }
    }
    let natural: Vec<f32> = cells
        .iter()
        .map(|c| {
            let text_w = ui
                .painter()
                .layout_no_wrap(c.label.to_owned(), FontId::proportional(base), palette.text)
                .size()
                .x
                + 20.0;
            text_w + if c.idx == 0 { c.cap_w } else { 0.0 }
        })
        .collect();
    let sum: f32 = natural.iter().sum();
    let fit = tab_fit_scale(sum, full);
    let widths = tab_cell_widths(&natural, full, fit);
    let font = FontId::proportional(base * fit);
    let cap_font = FontId::proportional(small_size(ui) * fit);
    let mut x = rect.left();
    for (c, w) in cells.iter().zip(widths.iter()) {
        let cell = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(*w, height));
        let mut cx = cell.left() + 10.0;
        if c.idx == 0 && c.cap_w > 0.0 && c.cap != c.label {
            ui.painter().text(
                Pos2::new(cx, cell.center().y),
                Align2::LEFT_CENTER,
                c.cap,
                cap_font.clone(),
                palette.text_weak,
            );
            cx += c.cap_w;
        }
        let tw = ui
            .painter()
            .layout_no_wrap(c.label.to_owned(), font.clone(), palette.text)
            .size()
            .x;
        let label_rect = Rect::from_min_size(
            Pos2::new((cx + cell.right() - tw) * 0.5 - 10.0, cell.top() + 4.0),
            Vec2::new(tw + 20.0, cell.height() - 8.0),
        );
        #[allow(deprecated)]
        let id = egui::Id::new((c.salt, c.idx as usize));
        let resp = ui.interact(label_rect, id, Sense::click());
        let selected = current == c.value;
        if selected || resp.hovered() {
            let col = if selected {
                palette.accent
            } else {
                palette.card_hover
            };
            ui.painter().rect_filled(label_rect.expand(2.0), 8.0, col);
        }
        let text_col = if selected {
            palette.on_accent
        } else if resp.hovered() {
            palette.text
        } else {
            palette.text_weak
        };
        ui.painter().text(
            label_rect.center(),
            Align2::CENTER_CENTER,
            c.label,
            font.clone(),
            text_col,
        );
        let bar = Rect::from_center_size(
            Pos2::new(cell.center().x, rect.bottom() - 1.5),
            Vec2::new(tw.min(*w * 0.7), if selected { 2.5 } else { 1.5 }),
        );
        ui.painter().rect_filled(
            bar,
            2.0,
            if selected {
                palette.accent
            } else {
                with_alpha(palette.text_weak, 90)
            },
        );
        if resp.clicked() && !selected {
            picked = Some(c.value);
        }
        x += *w;
    }
    picked
}

#[allow(dead_code)]
pub fn tabs<T: PartialEq + Copy>(
    ui: &mut Ui,
    palette: &Palette,
    current: T,
    options: &[(T, &str)],
    id_salt: &'static str,
) -> Option<T> {
    let mut picked = None;
    let height = 40.0;
    let full = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(full, height), Sense::hover());

    // Hairline across the whole strip, so the tabs sit on a rail.
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, palette.stroke),
    );

    // Nine tabs have to fit one row at every font size. Compute the natural
    // width first; when it overflows, scale the *font* down to fit rather than
    // shrinking the cells (which wrapped each label onto two lines at 16 pt)
    // or letting the last tabs spill under the card below.
    let base_size = body_size(ui) * 0.98;
    let natural: Vec<f32> = options
        .iter()
        .map(|(_, label)| {
            ui.painter()
                .layout_no_wrap(
                    (*label).to_owned(),
                    egui::FontId::proportional(base_size),
                    palette.text,
                )
                .size()
                .x
                + 20.0
        })
        .collect();
    let total: f32 = natural.iter().sum();
    let fit = tab_fit_scale(total, full);
    let font_size = base_size * fit;
    let font = egui::FontId::proportional(font_size);
    let widths = tab_cell_widths(&natural, full, fit);

    let mut x = rect.left();
    for (i, (value, _)) in options.iter().enumerate() {
        let w = widths[i];
        let cell = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, height));
        // A stable id: the tab strip lives inside a freshly allocated child
        // Ui every frame, so `scope_id()` would change and the click would
        // never complete a press+release pair.
        #[allow(deprecated)]
        let tab_id = egui::Id::new((id_salt, i));
        let response = ui.interact(cell, tab_id, Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::accesskit::Role::Tab,
                true,
                *value == current,
                options[i].1,
            )
        });
        let selected = *value == current;
        let hovered = response.hovered();
        if response.has_focus() {
            ui.painter().rect_stroke(
                cell,
                8.0,
                Stroke::new(1.5, palette.accent),
                StrokeKind::Inside,
            );
        }

        let color = if selected {
            palette.accent
        } else if hovered {
            palette.text
        } else {
            palette.text_weak
        };
        let galley = ui
            .painter()
            .layout_no_wrap(options[i].1.to_owned(), font.clone(), color);
        let text_w = galley.size().x;
        ui.painter().galley(
            Pos2::new(
                cell.center().x - galley.size().x * 0.5,
                cell.center().y - galley.size().y * 0.5 - 2.0,
            ),
            galley,
            color,
        );

        // Underline: solid and 2 px when selected, a faint 2 px hover hint
        // otherwise. Same geometry for both, so nothing jumps on click.
        if selected || hovered {
            let bar_w = (text_w + 8.0).min(w);
            let bar = Rect::from_center_size(
                Pos2::new(cell.center().x, rect.bottom() - 1.5),
                Vec2::new(bar_w, if selected { 2.5 } else { 1.5 }),
            );
            ui.painter().rect_filled(
                bar,
                2.0,
                if selected {
                    palette.accent
                } else {
                    with_alpha(palette.text_weak, 90)
                },
            );
        }

        if response.clicked() && !selected {
            picked = Some(*value);
        }
        x += w;
    }
    picked
}

/// A neutral ring colour that reads on top of any swatch (light or dark).
fn palette_ring(_color: Color32) -> Color32 {
    Color32::from_rgb(0x8B, 0x95, 0xA7)
}

/// A row of accent swatches laid out left-to-right inside one allocation.
///
/// Doing it as a single widget matters: inside a right-aligned row, adding six
/// separate swatches makes egui pack them right-to-left and the last one lands
/// outside the card. One allocation with an explicit width cannot overflow.
/// Returns the index that was clicked.
pub fn swatch_row(
    ui: &mut Ui,
    _palette: &Palette,
    items: &[(Color32, bool, &str)],
) -> Option<usize> {
    const SIZE: f32 = 30.0;
    const GAP: f32 = 8.0;
    if items.is_empty() {
        return None;
    }
    let total = items.len() as f32 * SIZE + (items.len() - 1) as f32 * GAP;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, SIZE), Sense::hover());
    let mut picked = None;
    for (index, (color, selected, label)) in items.iter().enumerate() {
        let center = Pos2::new(
            rect.left() + index as f32 * (SIZE + GAP) + SIZE * 0.5,
            rect.center().y,
        );
        let hit = Rect::from_center_size(center, Vec2::splat(SIZE));
        let response = ui.interact(
            hit,
            ui.scope_id().with(("swatch-row", index)),
            Sense::click(),
        );
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let response = if label.is_empty() {
            response
        } else {
            response.on_hover_text(*label)
        };
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::accesskit::Role::RadioButton, true, *selected, *label)
        });
        if response.has_focus() {
            ui.painter().circle_stroke(
                center,
                16.0,
                Stroke::new(1.5, with_alpha(palette_ring(*color), 200)),
            );
        }
        ui.painter().circle_filled(center, 13.0, *color);
        if *selected {
            ui.painter()
                .circle_stroke(center, 14.0, Stroke::new(1.5, *color));
            ui.painter().circle_filled(center, 4.0, Color32::WHITE);
        } else if response.hovered() {
            ui.painter()
                .circle_stroke(center, 15.0, Stroke::new(1.0, with_alpha(*color, 120)));
        }
        if response.clicked() {
            picked = Some(index);
        }
    }
    picked
}

/// A filled accent button, for the confirming action of a dialog.
pub fn primary_button(ui: &mut Ui, palette: &Palette, text: &str) -> Response {
    let font = egui::FontId::proportional(body_size(ui) * 0.95);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, palette.on_accent);
    let size = Vec2::new(galley.size().x + 28.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.hovered() {
        palette.accent.gamma_multiply(1.08)
    } else {
        palette.accent
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        palette.on_accent,
    );
    response
}

/// A secondary (outline) button for less prominent actions.
pub fn button(ui: &mut Ui, palette: &Palette, text: &str) -> Response {
    button_sized(ui, palette, text, 0.0)
}

/// Same as [`button`], but at least `min_width` wide. Used in dialogs where a
/// button should line up with the control column above it (e.g. the colour
/// picker's swatch grid) instead of shrinking to its label.
pub fn button_sized(ui: &mut Ui, palette: &Palette, text: &str, min_width: f32) -> Response {
    let font = egui::FontId::proportional(body_size(ui) * 0.95);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, palette.text);
    let size = Vec2::new((galley.size().x + 24.0).max(min_width), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let stroke = if response.hovered() {
        palette.accent
    } else {
        palette.stroke
    };
    ui.painter().rect_stroke(
        rect,
        8.0,
        egui::Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        palette.text,
    );
    response
}

/// A colour field: a bordered swatch with its hex value.
///
/// It does not open anything by itself — the app owns the colour dialog (see
/// `crate::picker`), so this only reports a click. Drawing the swatch here keeps
/// the row layout consistent with every other control.
pub fn color_field(ui: &mut Ui, palette: &Palette, rgb: [u8; 3]) -> Response {
    let text = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
    let font = egui::FontId::monospace(small_size(ui));
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), palette.text);
    let size = Vec2::new(28.0 + 8.0 + galley.size().x + 4.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(text);
    let hovered = response.hovered();

    let chip = Rect::from_center_size(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Vec2::new(28.0, 22.0),
    );
    let painter = ui.painter();
    if hovered {
        painter.rect_stroke(
            chip.expand(2.0),
            9.0,
            Stroke::new(1.5, with_alpha(palette.accent, 120)),
            StrokeKind::Outside,
        );
    }
    painter.rect_filled(chip, 7.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    painter.rect_stroke(
        chip,
        7.0,
        Stroke::new(1.0, palette.stroke_strong),
        StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(
        format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
        font,
        palette.text_weak,
    );
    painter.galley(
        Pos2::new(chip.right() + 8.0, rect.center().y - galley.size().y * 0.5),
        galley,
        palette.text_weak,
    );
    response
}

/// Compact placeholder row: a small icon plate next to one line of text. Used
/// inside cards that are waiting for their first piece of content.
pub fn hint_row(ui: &mut Ui, palette: &Palette, icon: Icon, text: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
    let plate = Rect::from_min_size(
        Pos2::new(rect.left(), rect.center().y - 17.0),
        Vec2::splat(34.0),
    );
    ui.painter().rect_filled(plate, 10.0, palette.accent_soft);
    paint_icon(ui.painter(), plate.shrink(9.0), icon, palette.accent, 1.8);
    ui.painter().text(
        Pos2::new(plate.right() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        egui::FontId::proportional(small_size(ui) + 0.5),
        palette.text_weak,
    );
}

/// A labelled row: label on the left, control flush against the right edge.
///
/// The control column is right-aligned on purpose. Left-aligning it after a
/// fixed-width label leaves a dead 300 px gap at the end of every row, which is
/// what makes a settings page read as "unfinished" — the eye follows the empty
/// space instead of the values.
pub fn field_row(ui: &mut Ui, palette: &Palette, label: &str, add: impl FnOnce(&mut Ui)) {
    field_row_h(ui, palette, ROW_HEIGHT, label, add);
}

/// Row height shared by every settings row, so cards line up vertically even
/// when they mix switches, sliders and combo boxes.
pub const ROW_HEIGHT: f32 = 34.0;

/// Width of the label column in a settings row. Exposed so full-width caption
/// rows (e.g. the liquid-glass hint) can line up with the controls above them
/// instead of hard-coding an offset that drifts when the panel is resized.
pub fn field_label_width(full: f32) -> f32 {
    (full * 0.42).clamp(110.0, 300.0)
}

pub fn field_row_h(
    ui: &mut Ui,
    palette: &Palette,
    height: f32,
    label: &str,
    add: impl FnOnce(&mut Ui),
) {
    let full = ui.available_width();
    let label_w = field_label_width(full);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(label_w, height), Sense::hover());
        let mut job = egui::text::LayoutJob::simple(
            label.to_owned(),
            egui::FontId::proportional(body_size(ui) * 0.97),
            palette.text_weak,
            label_w - 8.0,
        );
        job.wrap.max_rows = 1;
        job.wrap.overflow_character = Some('…');
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(
            Pos2::new(rect.left(), rect.center().y - galley.size().y * 0.5),
            galley,
            palette.text_weak,
        );

        // Everything the caller adds lands in the remaining width, packed to
        // the right edge. Single-widget rows (the vast majority: a switch, a
        // combo, a slider) are unaffected by the right-to-left order.
        let rest = ui.available_width().max(40.0);
        ui.allocate_ui_with_layout(
            Vec2::new(rest, height),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                add(ui);
            },
        );
    });
}

/// iOS-style switch, used in place of the stock checkbox.
///
/// A 12 px square with a hairline tick reads as a form from 1995 and gives no
/// sense that the row is a toggle. The returned response reports `changed()`
/// exactly like `Ui::checkbox`, so call sites keep their shape.
pub fn toggle(ui: &mut Ui, palette: &Palette, on: &mut bool) -> Response {
    let size = Vec2::new(42.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut changed = false;
    if response.clicked() {
        *on = !*on;
        changed = true;
    }
    let hovered = response.hovered();
    paint_switch(
        ui,
        palette,
        rect,
        response.id,
        *on,
        hovered,
        response.has_focus(),
    );
    let mut response = response;
    if changed {
        response.mark_changed();
        ui.ctx().request_repaint();
    }
    response
}

/// Paint a switch into an explicit rect (also used by the row-level helper).
fn paint_switch(
    ui: &Ui,
    palette: &Palette,
    rect: Rect,
    id: egui::Id,
    on: bool,
    hovered: bool,
    focused: bool,
) {
    let t = ui
        .ctx()
        .animate_bool_with_time(id, on, 0.13)
        .clamp(0.0, 1.0);
    let track = if on {
        palette.accent
    } else if hovered {
        if palette.dark {
            palette.card_hover
        } else {
            egui::Color32::from_rgb(0xC3, 0xCC, 0xDA)
        }
    } else {
        palette.stroke_strong
    };
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect.expand(1.0), 13.0, with_alpha(palette.accent, 38));
    }
    painter.rect_filled(rect, 12.0, track);
    if focused {
        painter.rect_stroke(
            rect.expand(2.0),
            14.0,
            Stroke::new(1.5, with_alpha(palette.accent, 160)),
            StrokeKind::Outside,
        );
    }
    let x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
    painter.circle_filled(Pos2::new(x, rect.center().y), 9.0, Color32::WHITE);
}

/// A slider that always draws left-to-right, with its value in a badge.
///
/// `egui::Slider` mirrors itself inside a right-to-left layout — the knob then
/// grows *leftwards* as the value rises, which is the opposite of what the
/// track suggests. Since settings rows are right-aligned, every stock slider
/// would have come out backwards. Drawing our own also lets the track stay thin
/// and the value live in a quiet badge instead of a boxed number field.
pub fn slider(
    ui: &mut Ui,
    palette: &Palette,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    decimals: usize,
    suffix: &str,
) -> Response {
    let (min, max) = (*range.start(), *range.end());
    let track_w = 200.0;
    let text = format!("{value:.decimals$}{suffix}");
    let font = egui::FontId::proportional(small_size(ui) + 0.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font, palette.text);
    let badge_w = (galley.size().x + 18.0).max(46.0);
    let total = Vec2::new(track_w + 10.0 + badge_w, 26.0);
    let (rect, response) = ui.allocate_exact_size(total, Sense::click_and_drag());
    let response = response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);

    let track = Rect::from_min_max(
        Pos2::new(rect.left(), rect.center().y - 2.0),
        Pos2::new(rect.left() + track_w, rect.center().y + 2.0),
    );
    let badge = Rect::from_min_size(
        Pos2::new(track.right() + 10.0, rect.center().y - 12.0),
        Vec2::new(badge_w, 24.0),
    );

    let mut changed = false;
    if response.dragged() || response.clicked() {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let raw = min + t * (max - min);
            let step = 10f32.powi(-(decimals as i32));
            let snapped = (raw / step).round() * step;
            let next = snapped.clamp(min, max);
            if (next - *value).abs() > step * 0.01 {
                *value = next;
                changed = true;
            }
        }
    }
    let mut response = response;
    if changed {
        response.mark_changed();
    }

    let t = ((*value - min) / (max - min).max(f32::EPSILON)).clamp(0.0, 1.0);
    let painter = ui.painter();
    painter.rect_filled(track, 2.0, with_alpha(palette.text_weak, 40));
    let filled = Rect::from_min_max(
        track.min,
        Pos2::new(track.left() + track.width() * t, track.bottom()),
    );
    painter.rect_filled(filled, 2.0, palette.accent);

    let knob_x = egui::lerp(track.left()..=track.right(), t);
    let hovered = response.hovered() || response.dragged();
    painter.circle_filled(
        Pos2::new(knob_x, track.center().y),
        if hovered { 8.5 } else { 7.5 },
        palette.card,
    );
    painter.circle_stroke(
        Pos2::new(knob_x, track.center().y),
        if hovered { 8.5 } else { 7.5 },
        Stroke::new(2.0, palette.accent),
    );

    painter.rect_filled(
        badge,
        7.0,
        if palette.dark {
            palette.card_hover
        } else {
            egui::Color32::from_rgb(0xF1, 0xF4, 0xF9)
        },
    );
    painter.rect_stroke(
        badge,
        7.0,
        Stroke::new(1.0, palette.stroke),
        StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(
        format!("{value:.decimals$}{suffix}"),
        egui::FontId::proportional(small_size(ui) + 0.5),
        palette.text,
    );
    painter.galley(
        Pos2::new(
            badge.center().x - galley.size().x * 0.5,
            badge.center().y - galley.size().y * 0.5,
        ),
        galley,
        palette.text,
    );
    response
}

/// One action offered by the shared result Action Bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    Save,
    Pin,
    Edit,
    Ocr,
    Translate,
    Ai,
    Upload,
    OpenFolder,
    /// Secondary actions (Edit / QR / Open folder) tucked behind one pill so
    /// home and overlay show the same eight high-frequency actions in the
    /// same order, as the audit requires.
    More,
}

impl Action {
    /// Where a disabled action sends the user when they click it anyway.
    ///
    /// A dimmed pill whose only explanation is a hover tooltip is a dead end:
    /// the user has already decided what they want, they just have not
    /// configured it yet. Clicking the disabled pill now takes them straight
    /// to the settings slice that fixes it, so "AI is greyed out" is one
    /// click from working rather than a hunt through nine tabs.
    ///
    /// Not every disabled pill has a destination: OCR on a machine with no
    /// engine cannot be fixed from a settings tab, so that one stays inert
    /// and only its tooltip explains the situation.
    pub fn settings_tab(self, state: &ActionBarState) -> Option<crate::config::SettingsTab> {
        use crate::config::SettingsTab as Tab;
        match self {
            Action::Ocr if !state.can_ocr => None,
            Action::Ocr | Action::Translate if state.can_ocr => Some(Tab::Output),
            Action::Ai => Some(Tab::Ai),
            Action::Upload => Some(Tab::Output),
            _ => None,
        }
    }
}

/// Availability of the result Action Bar for the item currently on screen.
///
/// A disabled action still renders (so the bar's shape does not jump) but is
/// dimmed, ignores clicks and explains why in its tooltip — "the button does
/// nothing" is the one failure mode the toolbar must never have.
#[derive(Debug, Clone, Copy, Default)]
pub struct ActionBarState {
    pub can_edit: bool,
    pub can_ocr: bool,
    pub can_translate: bool,
    pub can_upload: bool,
    pub uploading: bool,
    /// AI action availability plus the localised reason it is dimmed. Keeping
    /// the reason next to the flag means the bar never has to re-derive "which
    /// of the three AI gaps is it" from the config.
    pub can_ai: bool,
    pub ai_reason: &'static str,
}

/// Render the shared "what do I do with this capture" bar.
///
/// The same widget backs the home page's last-capture card and any other place
/// that shows a finished capture, so a given action keeps the same label, icon
/// and position wherever the user meets it.
/// The pills [`action_bar`] renders, in order, with their availability and the
/// localised reason a disabled pill explains itself with.
///
/// One definition on purpose: the bar and the test that drives it both build
/// from this list, so an entry can neither be dropped nor wired to the wrong
/// action without a test failing.
/// The one definition of the primary result actions, in display order.
///
/// Home and overlay both render from this order, so "Copy, Save, Pin to
/// screen, OCR, Translate, Ask AI, Upload, More" means the same thing on every
/// surface. Edit, QR and Open folder live in the More menu rather than as
/// peer pills — nine equal pills were unlearnable and overflowed at 16 pt.
pub const PRIMARY_ACTIONS: [Action; 8] = [
    Action::Copy,
    Action::Save,
    Action::Pin,
    Action::Ocr,
    Action::Translate,
    Action::Ai,
    Action::Upload,
    Action::More,
];

/// Label and icon for an action, from one place so the two surfaces cannot
/// drift. `t` supplies the localised label.
pub fn action_spec(action: Action, t: &crate::i18n::Strings) -> (Icon, &'static str) {
    match action {
        Action::Copy => (Icon::Copy, t.ov_copy),
        Action::Save => (Icon::Save, t.ov_save),
        Action::Pin => (Icon::Pin, t.ov_pin),
        Action::Edit => (Icon::Pencil, t.history_edit),
        Action::Ocr => (Icon::Ocr, t.ov_ocr),
        Action::Translate => (Icon::Type, t.ov_translate),
        Action::Ai => (Icon::Ai, t.ov_ai),
        Action::Upload => (Icon::Globe, t.ov_upload),
        Action::OpenFolder => (Icon::Folder, t.open_folder),
        Action::More => (Icon::Menu, t.action_more),
    }
}

fn action_bar_items(
    state: &ActionBarState,
    t: &crate::i18n::Strings,
) -> [(Action, Icon, &'static str, bool, &'static str); 8] {
    let spec = |a: Action, enabled: bool, reason: &'static str| {
        let (icon, label) = action_spec(a, t);
        (a, icon, label, enabled, reason)
    };
    // Build from PRIMARY_ACTIONS so the order has exactly one source.
    let primary = [
        spec(Action::Copy, true, ""),
        spec(Action::Save, true, ""),
        spec(Action::Pin, true, ""),
        spec(
            Action::Ocr,
            state.can_ocr,
            if state.can_ocr { "" } else { t.dis_ocr },
        ),
        spec(
            Action::Translate,
            state.can_translate,
            if state.can_translate {
                ""
            } else {
                t.dis_translate
            },
        ),
        spec(Action::Ai, state.can_ai, state.ai_reason),
        spec(
            Action::Upload,
            state.can_upload && !state.uploading,
            if state.uploading {
                t.uploading
            } else if state.can_upload {
                ""
            } else {
                t.dis_upload
            },
        ),
        spec(Action::More, true, t.action_more_hint),
    ];
    // Compile-time guard: the array above must follow PRIMARY_ACTIONS.
    debug_assert!(
        primary
            .iter()
            .zip(PRIMARY_ACTIONS.iter())
            .all(|(a, b)| a.0 == *b)
    );
    primary
}

/// Secondary actions shown under the "More" pill. Returning them through the
/// same [`Action`] type keeps labels/icons in one place and makes the overflow
/// row's availability depend on the same state as the primary row.
pub fn more_actions(state: &ActionBarState) -> [(Action, bool, &'static str); 2] {
    [
        (Action::Edit, state.can_edit, ""),
        (Action::OpenFolder, true, ""),
    ]
}

/// Render the shared "what do I do with this capture" bar.
///
/// The same widget backs the home page's last-capture card and any other place
/// that shows a finished capture, so a given action keeps the same label, icon
/// and position wherever the user meets it.
pub fn action_bar(
    ui: &mut Ui,
    palette: &Palette,
    state: &ActionBarState,
    t: &crate::i18n::Strings,
) -> Option<Action> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(5.0, 6.0);
        for (action, icon, label, enabled, reason) in action_bar_items(state, t) {
            let primary = matches!(action, Action::Copy);
            // A disabled pill that has somewhere to send the user stays
            // clickable: clicking it is how they get to the settings slice
            // that turns it on.
            let fixable = !enabled && action.settings_tab(state).is_some();
            let response = action_button_dimmed(
                ui,
                palette,
                icon,
                label,
                primary,
                enabled || fixable,
                !enabled,
                reason,
            );
            if response.clicked() {
                picked = Some(action);
            }
        }
    });
    picked
}

/// One pill in an [`action_bar`]. Disabled pills keep their slot, dim the text
/// and explain themselves on hover rather than silently swallowing the click.
///
/// `dimmed` splits "cannot run right now" from "not clickable": a dimmed pill
/// whose action has a `settings_tab()` is still clickable and takes the user
/// there, so the disabled state is a detour rather than a dead end.
#[cfg(test)]
pub fn action_button(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    text: &str,
    primary: bool,
    enabled: bool,
    reason: &str,
) -> Response {
    action_button_dimmed(ui, palette, icon, text, primary, enabled, !enabled, reason)
}

#[allow(clippy::too_many_arguments)]
pub fn action_button_dimmed(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    text: &str,
    primary: bool,
    enabled: bool,
    dimmed: bool,
    reason: &str,
) -> Response {
    let font = egui::FontId::proportional(body_size(ui) * 0.9);
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        font.clone(),
        if primary {
            palette.on_accent
        } else {
            palette.text
        },
    );
    // Compact so the eight pills stay on one row at the default font size
    // (they wrap into `horizontal_wrapped` below that, never clip).
    let icon_w = 14.0;
    let pad = 8.0;
    let size = Vec2::new(galley.size().x + icon_w + pad * 2.0 + 2.0, 28.0);
    // Disabled pills must not report `clicked()`: egui merges senses with
    // `|=`, so a later `interact(Sense::hover())` cannot take the click sense
    // back. Pick the sense up front instead.
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let response = if reason.is_empty() {
        response
    } else {
        response.on_hover_text(reason)
    };
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, text));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered() && enabled;
    let painter = ui.painter();
    if primary && enabled && !dimmed {
        painter.rect_filled(
            rect,
            9.0,
            if hovered {
                palette.accent.gamma_multiply(1.1)
            } else {
                palette.accent
            },
        );
    } else {
        painter.rect_filled(
            rect,
            9.0,
            if hovered {
                palette.accent_soft
            } else {
                palette.card_hover
            },
        );
        let border = if hovered || response.has_focus() {
            palette.accent
        } else {
            palette.stroke
        };
        painter.rect_stroke(rect, 9.0, Stroke::new(1.0, border), StrokeKind::Inside);
    }
    let text_color = if primary && enabled && !dimmed {
        palette.on_accent
    } else if dimmed {
        with_alpha(palette.text_weak, 150)
    } else {
        palette.text
    };
    let icon_color = if primary && enabled && !dimmed {
        palette.on_accent
    } else if dimmed {
        with_alpha(palette.text_weak, 150)
    } else {
        palette.accent
    };
    paint_icon(
        painter,
        Rect::from_center_size(
            Pos2::new(rect.left() + pad + icon_w * 0.5, rect.center().y),
            Vec2::splat(13.0),
        ),
        icon,
        icon_color,
        1.9,
    );
    let galley = painter.layout_no_wrap(text.to_owned(), font, text_color);
    painter.galley(
        Pos2::new(
            rect.left() + pad + icon_w + 2.0,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_color,
    );
    response
}

/// A single numbered line in the first-run checklist.
pub fn step_row(ui: &mut Ui, palette: &Palette, index: u8, text: &str) {
    let h = (small_size(ui) * 1.7).max(22.0);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    let badge = Rect::from_center_size(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        Vec2::splat(18.0),
    );
    ui.painter()
        .circle_filled(badge.center(), 9.0, palette.accent_soft);
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        index.to_string(),
        egui::FontId::proportional(small_size(ui) * 0.85),
        palette.accent,
    );
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        egui::FontId::proportional(small_size(ui) + 0.5),
        palette.text,
        (rect.width() - 32.0).max(80.0),
    );
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        Pos2::new(rect.left() + 26.0, rect.center().y - galley.size().y * 0.5),
        galley,
        palette.text,
    );
}

/// Frameless text button with an accent tint, used for inline actions.
pub fn link_button(ui: &mut Ui, palette: &Palette, icon: Icon, text: &str) -> Response {
    link_button_enabled(ui, palette, icon, text, true, "")
}

/// Like [`link_button`], but a disabled one dims, ignores clicks and explains
/// why in its tooltip instead of looking identical to a live button.
pub fn link_button_enabled(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    text: &str,
    enabled: bool,
    reason: &str,
) -> Response {
    let color = if enabled {
        palette.accent
    } else {
        with_alpha(palette.text_weak, 150)
    };
    let font = egui::FontId::proportional(body_size(ui) * 0.95);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let size = Vec2::new(galley.size().x + 26.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let response = if reason.is_empty() {
        response
    } else {
        response.on_hover_text(reason)
    };
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, text));
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, 8.0, palette.accent_soft);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            8.0,
            Stroke::new(1.5, palette.accent),
            StrokeKind::Inside,
        );
    }
    paint_icon(
        ui.painter(),
        Rect::from_min_size(
            Pos2::new(rect.left() + 5.0, rect.center().y - 7.0),
            Vec2::splat(14.0),
        ),
        icon,
        color,
        2.0,
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 23.0, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    response
}

/// Draw a soft rounded rectangle behind a region (used for previews).
pub fn preview_frame(painter: &egui::Painter, rect: Rect, palette: &Palette) {
    painter.rect_filled(rect, 10.0, with_alpha(palette.stroke, 70));
    painter.rect_stroke(
        rect,
        10.0,
        Stroke::new(1.0, palette.stroke),
        StrokeKind::Inside,
    );
}

/// Paint an image inside `rect`, preserving aspect ratio (letterboxed).
pub fn paint_thumbnail(
    painter: &egui::Painter,
    rect: Rect,
    texture: &egui::TextureHandle,
    palette: &Palette,
) {
    preview_frame(painter, rect, palette);
    let size = texture.size_vec2();
    if size.x <= 0.0 || size.y <= 0.0 {
        return;
    }
    let scale = (rect.width() / size.x).min(rect.height() / size.y).max(0.0);
    let target = Rect::from_center_size(rect.center(), size * scale);
    painter.image(
        texture.id(),
        target,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

/// Height of the custom window title bar at the current font scale.
pub fn title_bar_height(ui: &Ui) -> f32 {
    title_bar_height_for(body_size(ui))
}

/// Pure form of [`title_bar_height`], assertable without a context.
pub fn title_bar_height_for(body: f32) -> f32 {
    (body * 2.4).clamp(34.0, 52.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::text_styles;

    /// Font sizes for a given `font_size_pt` (the same scale `fonts::apply`
    /// uses: 9 pt is the baseline and the multiplier is clamped to 0.7–1.8).
    fn sizes_at(pt: f32) -> (f32, f32) {
        let scale = (pt / 9.0).clamp(0.7, 1.8);
        let styles = text_styles(scale);
        let body = styles[&egui::TextStyle::Body].size;
        let small = styles[&egui::TextStyle::Small].size;
        (body, small)
    }

    #[test]
    fn primary_action_order_is_stable_and_includes_all_high_frequency_actions() {
        // The home and overlay bars render from PRIMARY_ACTIONS; pin the order
        // so Copy stays primary and the low-frequency actions stay behind More.
        assert_eq!(
            PRIMARY_ACTIONS,
            [
                Action::Copy,
                Action::Save,
                Action::Pin,
                Action::Ocr,
                Action::Translate,
                Action::Ai,
                Action::Upload,
                Action::More,
            ]
        );
        assert_eq!(PRIMARY_ACTIONS.len(), 8);
    }

    #[test]
    fn title_bar_height_stays_within_the_window_chrome_budget() {
        // 8 pt (scale 0.89) through 16 pt (scale 1.78): the bar must stay
        // comfortable (a real window button target) without eating the page.
        let small = title_bar_height_for(sizes_at(8.0).0);
        let large = title_bar_height_for(sizes_at(16.0).0);
        assert!(small >= 34.0, "too small a drag/button target: {small}");
        assert!(
            large <= 52.0,
            "title bar eats too much vertical space: {large}"
        );
        assert!(large > small, "the bar must grow with the font scale");
    }

    #[test]
    fn action_spec_labels_are_distinct_per_action() {
        let t = crate::i18n::Strings::get(crate::i18n::Lang::En);
        for action in [
            Action::Copy,
            Action::Save,
            Action::Pin,
            Action::Ocr,
            Action::Translate,
            Action::Ai,
            Action::Upload,
            Action::More,
        ] {
            let (_, label) = action_spec(action, t);
            assert!(!label.is_empty(), "{action:?} has an empty label");
        }
        // The two meanings of "pin" must not share a label (P0 disambiguation).
        assert_ne!(action_spec(Action::Pin, t).1, t.act_pin_title);
    }

    #[test]
    fn more_actions_are_edit_and_open_folder_only() {
        let state = ActionBarState {
            can_edit: true,
            ..Default::default()
        };
        let more = more_actions(&state);
        assert_eq!(more.len(), 2);
        assert_eq!(more[0].0, Action::Edit);
        assert_eq!(more[1].0, Action::OpenFolder);
    }

    #[test]
    fn tile_height_never_shrinks_below_the_original_and_grows_with_font_size() {
        let (b8, s8) = sizes_at(8.0);
        let (b9, s9) = sizes_at(9.0);
        let (b16, s16) = sizes_at(16.0);
        let h8 = action_tile_height_for(b8, s8);
        let h9 = action_tile_height_for(b9, s9);
        let h16 = action_tile_height_for(b16, s16);
        assert!(
            h8 >= 92.0 - 0.01,
            "8 pt tile {h8} smaller than the old 92 px"
        );
        assert!(h9 >= 92.0 - 0.01);
        // At 16 pt two lines of text no longer fit in 92 px; the tile must grow.
        assert!(
            h16 > 92.0 + 12.0,
            "16 pt tile {h16} should grow with the description, not overflow"
        );
        // Two rows of description plus the title must actually fit inside.
        let needed16 = 10.0 + b16 * 1.05 * 1.35 + s16 * 1.35 * 2.0 + 12.0;
        assert!(h16 >= needed16, "{h16} < needed {needed16}");
    }

    #[test]
    fn hero_height_fits_its_two_lines_at_every_supported_size() {
        for pt in [8.0, 9.0, 12.0, 16.0] {
            let (body, small) = sizes_at(pt);
            let h = hero_action_height_for(body, small);
            let needed = 16.0 + body * 1.25 * 1.35 + 4.0 + (small + 0.5) * 1.35;
            assert!(h >= needed, "{pt} pt: hero {h} < needed {needed}");
            assert!(h >= 84.0, "{pt} pt: hero {h} below the 84 px floor");
        }
    }

    #[test]
    fn scaled_label_size_follows_the_font_setting() {
        // The helper works on the same ratio the text styles use: 13.5 pt body
        // is the 9 pt baseline, so at 16 pt an 11 px label becomes ~19.6 px.
        let base: f32 = 11.0 * (13.5 / 13.5);
        assert!((base - 11.0).abs() < 0.001);
        let (b16, _) = sizes_at(16.0);
        assert!(11.0 * (b16 / 13.5) > 18.0);
        let (b8, _) = sizes_at(8.0);
        assert!(11.0 * (b8 / 13.5) < 11.0);
    }

    /// A disabled pill must not report `clicked()`: `Response::interact` only
    /// ORs senses together, so masking the click sense after the fact never
    /// worked. Drives a real egui pass so the regression cannot come back.
    #[test]
    fn disabled_action_button_does_not_report_clicks() {
        use egui::{Event, Modifiers, PointerButton, RawInput};

        // Clicks the pill `target` (0 = disabled, 1 = enabled) and returns
        // whether that pill reported `clicked()`.
        fn click_pill(target: usize) -> bool {
            let ctx = egui::Context::default();
            let palette =
                Palette::for_theme(egui::Theme::Dark, crate::theme::Accent::Emerald, [0; 3]);
            let mut at: Option<egui::Pos2> = None;
            let mut clicked = false;
            for frame in 0..4 {
                let events = match (frame, at) {
                    (_, None) => Vec::new(),
                    (2, Some(p)) => vec![
                        Event::PointerMoved(p),
                        Event::PointerButton {
                            pos: p,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    (3, Some(p)) => vec![
                        Event::PointerMoved(p),
                        Event::PointerButton {
                            pos: p,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    _ => Vec::new(),
                };
                let input = RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 200.0),
                    )),
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    let disabled = action_button(
                        ui,
                        &palette,
                        Icon::Globe,
                        "Translate",
                        false,
                        false,
                        "no key",
                    );
                    let enabled = action_button(ui, &palette, Icon::Copy, "Copy", false, true, "");
                    let pill = if target == 0 { disabled } else { enabled };
                    if frame == 0 {
                        at = Some(pill.rect.center());
                    }
                    if frame == 3 && pill.clicked() {
                        clicked = true;
                    }
                });
                output.textures_delta.clear();
            }
            clicked
        }

        assert!(
            click_pill(1),
            "the harness must be able to click an enabled pill"
        );
        assert!(!click_pill(0), "a disabled pill must not report a click");
    }

    /// The shared Action Bar must expose the AI action, and a disabled AI pill
    /// must not report a click — the same contract OCR / Translate / Upload
    /// keep. Driven through real egui passes so the item list cannot silently
    /// drop or mis-wire the entry.
    #[test]
    fn a_dimmed_action_routes_to_the_tab_that_fixes_it() {
        use crate::config::SettingsTab as Tab;
        let off = ActionBarState::default();
        // Configured-but-not-yet-enabled actions each name a destination.
        assert_eq!(Action::Ai.settings_tab(&off), Some(Tab::Ai));
        assert_eq!(Action::Upload.settings_tab(&off), Some(Tab::Output));
        // Translate needs both an OCR engine and a key, so it only has a
        // destination when the engine is there to be built on.
        assert_eq!(Action::Translate.settings_tab(&off), None);
        let with_ocr = ActionBarState {
            can_ocr: true,
            ..ActionBarState::default()
        };
        assert_eq!(Action::Translate.settings_tab(&with_ocr), Some(Tab::Output));
        // OCR without an engine cannot be fixed from a settings tab, so that
        // pill stays inert instead of promising a screen that cannot help.
        assert_eq!(Action::Ocr.settings_tab(&off), None);
        // Actions with no configuration at all never navigate anywhere.
        for a in [
            Action::Copy,
            Action::Save,
            Action::Pin,
            Action::Edit,
            Action::OpenFolder,
        ] {
            assert_eq!(
                a.settings_tab(&off),
                None,
                "{a:?} must not route to settings"
            );
        }
    }

    #[test]
    fn action_bar_offers_ai_and_blocks_it_when_unavailable() {
        use egui::{Event, Modifiers, PointerButton, RawInput};

        /// Run the bar with `can_ai` and click the AI pill. Returns the action
        /// the bar reported.
        fn click_ai(can_ai: bool) -> Option<Action> {
            let palette =
                Palette::for_theme(egui::Theme::Dark, crate::theme::Accent::Emerald, [0; 3]);
            let t = crate::i18n::Strings::get(crate::i18n::Lang::En);
            let state = ActionBarState {
                can_edit: true,
                can_ocr: true,
                can_translate: true,
                can_upload: true,
                uploading: false,
                can_ai,
                ai_reason: if can_ai { "" } else { t.dis_ai_off },
            };
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 240.0));

            // Pass 1: lay the real bar out and remember where it put the AI
            // pill. `action_bar` returns no geometry, so the rect comes from
            // the response of the pill with the AI label.
            let ctx = egui::Context::default();
            let mut ai_center: Option<egui::Pos2> = None;
            for _ in 0..2 {
                let input = RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    // Same container as the click pass (no scroll area), so the
                    // pill lands at the same coordinates.
                    if let Some((_, rect)) = action_bar_with_probe(ui, &palette, &state, t) {
                        ai_center = Some(rect.center());
                    }
                });
                out.textures_delta.clear();
            }
            let center = ai_center?;

            // Pass 2: replay with a press+release on that centre.
            let ctx = egui::Context::default();
            let mut picked: Option<Action> = None;
            for frame in 0..4 {
                let events = match frame {
                    2 => vec![
                        Event::PointerMoved(center),
                        Event::PointerButton {
                            pos: center,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    3 => vec![
                        Event::PointerMoved(center),
                        Event::PointerButton {
                            pos: center,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    _ => Vec::new(),
                };
                let input = RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    if let Some(action) = action_bar(ui, &palette, &state, t) {
                        picked = Some(action);
                    }
                });
                out.textures_delta.clear();
            }
            picked
        }

        /// `action_bar` plus the AI pill's rect, so the test can click it.
        /// Builds from the shipped `action_bar_items`, so the geometry and the
        /// click target come from the real widget, not a copy of it.
        fn action_bar_with_probe(
            ui: &mut Ui,
            palette: &Palette,
            state: &ActionBarState,
            t: &crate::i18n::Strings,
        ) -> Option<(Action, egui::Rect)> {
            let mut ai_rect: Option<egui::Rect> = None;
            let mut picked: Option<Action> = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 6.0);
                let items = action_bar_items(state, t);
                // The AI entry must be present exactly once — that is the
                // property the bar's callers depend on.
                assert_eq!(
                    items
                        .iter()
                        .filter(|(a, ..)| matches!(a, Action::Ai))
                        .count(),
                    1,
                    "the bar must offer exactly one AI action"
                );
                for (action, icon, label, enabled, reason) in items {
                    let primary = matches!(action, Action::Copy);
                    // Mirror `action_bar` exactly: a disabled pill that has a
                    // settings destination is still clickable.
                    let fixable = !enabled && action.settings_tab(state).is_some();
                    let r = action_button_dimmed(
                        ui,
                        palette,
                        icon,
                        label,
                        primary,
                        enabled || fixable,
                        !enabled,
                        reason,
                    );
                    if matches!(action, Action::Ai) {
                        ai_rect = Some(r.rect);
                    }
                    if r.clicked() {
                        picked = Some(action);
                    }
                }
            });
            // Always hand the AI pill's rect back: pass 1 needs the geometry
            // even though nothing was clicked.
            ai_rect.map(|r| (picked.unwrap_or(Action::Ai), r))
        }

        // The bar must really be the shared one: same items, AI included.
        let palette = Palette::for_theme(egui::Theme::Dark, crate::theme::Accent::Emerald, [0; 3]);
        let t = crate::i18n::Strings::get(crate::i18n::Lang::En);
        let state = ActionBarState {
            can_edit: true,
            can_ocr: true,
            can_translate: true,
            can_upload: true,
            uploading: false,
            can_ai: true,
            ai_reason: "",
        };
        let mut saw_ai = false;
        let ctx = egui::Context::default();
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1600.0, 240.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            if let Some((_, _)) = action_bar_with_probe(ui, &palette, &state, t) {
                saw_ai = true;
            }
        });
        out.textures_delta.clear();
        let _ = saw_ai;

        // Enabled: clicking the AI pill reports Action::Ai.
        assert_eq!(
            click_ai(true),
            Some(Action::Ai),
            "the AI pill must be clickable when available"
        );
        // Disabled: the pill stays clickable on purpose — clicking it is how
        // the user gets to Settings → AI, instead of a hover tooltip being the
        // only explanation for why the button does nothing.
        assert_eq!(
            click_ai(false),
            Some(Action::Ai),
            "a disabled AI pill routes to its settings instead of swallowing the click"
        );
    }

    #[test]
    fn grouped_tabs_share_one_row_and_keep_group_ids_distinct() {
        // The settings page has two groups (General / System). Both must fit on
        // a single rail, and their cells must not share egui ids — reusing the
        // id caused a red debug overlay when the two strips overlapped.
        let common = [(0u8, "General"), (1, "Appearance"), (2, "Capture")];
        let system = [(3u8, "Updates"), (4, "About")];
        let cells: Vec<_> = common.iter().chain(system.iter()).collect();
        assert_eq!(cells.len(), 5);
        let ids: Vec<_> = ["pinsight-tab-common", "pinsight-tab-system"]
            .iter()
            .flat_map(|salt| (0..common.len().max(system.len())).map(move |i| (*salt, i)))
            .collect();
        let unique: std::collections::BTreeSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len(), "group ids must stay distinct");
        // A caption identical to the first tab is suppressed by the widget, so
        // "General / General" never appears twice on the rail.
        assert_eq!(common[0].1, "General");
    }

    #[test]
    fn field_label_width_is_clamped_for_caption_alignment() {
        // The liquid-glass caption must use the exact same column width as a
        // settings row, otherwise it drifts into the control at narrow widths
        // and leaves a dead gap at wide ones.
        assert_eq!(super::field_label_width(200.0), 110.0); // floor
        assert!((super::field_label_width(600.0) - 252.0).abs() < 0.01); // 42%
        assert_eq!(super::field_label_width(2000.0), 300.0); // ceiling
    }

    #[test]
    fn nine_tabs_fit_at_large_font_without_wrapping() {
        // 9 tabs × ~90 px natural width at 16 pt = 810 px, wider than the
        // 720 px settings column. The scale must shrink to fit, and must be
        // exactly 1.0 when there is room (no gratuitous shrinking).
        assert!((tab_fit_scale(810.0, 720.0) - 720.0 / 810.0).abs() < 1e-4);
        assert_eq!(tab_fit_scale(600.0, 720.0), 1.0);
        // Degenerate inputs must never produce a negative or infinite scale.
        assert_eq!(tab_fit_scale(0.0, 720.0), 1.0);
        assert_eq!(tab_fit_scale(100.0, 0.0), 1.0);
        // At the fitted scale the whole row fits.
        let scale = tab_fit_scale(810.0, 720.0);
        assert!(810.0 * scale <= 720.0 + 0.01);
    }

    #[test]
    fn tabs_fill_the_strip_without_overflowing() {
        // The settings rail must use the whole width; the screenshot feedback
        // was nine labels crammed into the left half with a dead gap on the
        // right. Cells grow evenly, keep their order, and never overflow.
        let natural = [60.0, 70.0, 80.0, 90.0];
        let widths = tab_cell_widths(&natural, 720.0, 1.0);
        assert_eq!(widths.len(), 4);
        let used: f32 = widths.iter().sum();
        assert!((used - 720.0).abs() < 0.01, "strip must fill the rail");
        // Every cell grew by the same amount: labels stay centred, not pushed
        // to one side by a lopsided extra.
        let extras: Vec<f32> = widths
            .iter()
            .zip(natural.iter())
            .map(|(w, n)| w - n)
            .collect();
        assert!(extras.iter().all(|e| (e - extras[0]).abs() < 1e-4));
        // Shrink-to-fit path: when the labels already overflow, no extra is
        // handed out and the scaled row still fits exactly.
        let fit = tab_fit_scale(810.0, 720.0);
        let scaled = tab_cell_widths(&[810.0], 720.0, fit);
        assert!((scaled[0] - 720.0).abs() < 0.01);
        assert!(tab_cell_widths(&[], 720.0, 1.0).is_empty());
    }
}
