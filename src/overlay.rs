//! The frozen-screen capture overlay: selection, annotation and toolbar.

#![allow(deprecated)] // egui 0.37 deprecates `Id::new`, but it remains the most direct API here.

use eframe::egui;
use image::RgbaImage;

use crate::annotate::{self, ACCENT, Annotation, History, ImgRect, LayerStack, Tool};
use crate::capture::MonitorInfo;
use crate::i18n::Strings;
use crate::theme::{self, Palette};
use crate::ui::{self, Icon};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Copy,
    LongShot,
    Record,
    /// Sample one pixel and hand the colour back; used by the colour dialog's
    /// "pick from screen" button.
    PickColor,
}

impl Intent {
    pub fn default_action(self) -> OverlayAction {
        match self {
            Intent::Copy | Intent::PickColor => OverlayAction::Copy,
            Intent::LongShot | Intent::Record => OverlayAction::Start,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayAction {
    Copy,
    Pin,
    Save,
    Upload,
    Start,
    /// Long-shot in manual mode: no auto-scroll, the user rolls the wheel.
    StartManual,
    Cancel,
}

pub enum OverlayOutcome {
    Image {
        action: OverlayAction,
        image: RgbaImage,
    },
    StartLongShot {
        monitor_id: u32,
        region: ImgRect,
        /// `true` = manual mode: PinSight does not scroll, the user rolls the
        /// wheel and decides how long the capture is.
        manual: bool,
    },
    StartRecording {
        monitor_id: u32,
        region: ImgRect,
    },
    Cancel,
    /// A single sampled colour (the screen picker).
    Color([u8; 3]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handle {
    N,
    S,
    W,
    E,
    Nw,
    Ne,
    Sw,
    Se,
}

#[derive(Debug, Clone, Copy)]
enum DragMode {
    NewSelection {
        anchor: egui::Pos2,
    },
    Move {
        original: ImgRect,
        anchor: egui::Pos2,
        last: egui::Pos2,
    },
    Resize {
        handle: Handle,
        original: ImgRect,
    },
    Draw {
        start: egui::Pos2,
    },
    /// Freeform (lasso) selection: the path lives in
    /// [`CaptureSession::lasso`], the bounding box in `selection`.
    Lasso,
}

/// A text annotation being typed: anchor point plus the live buffer.
#[derive(Debug, Clone)]
struct TextDraft {
    at: egui::Pos2,
    buffer: String,
}

/// Overlay behaviour that comes from the settings page.
#[derive(Debug, Clone)]
pub struct OverlayPrefs {
    pub border_width: f32,
    pub mask_alpha: u8,
    /// RGB of the dimming veil.
    pub mask_color: [u8; 3],
    pub anchors: bool,
    /// RGB of the resize-handle outline.
    pub anchor_color: [u8; 3],
    pub crosshair: bool,
    pub hints: bool,
    /// Ask before Escape throws the capture away.
    pub esc_confirm: bool,
    /// What a double-click inside the overlay does.
    pub double_click: crate::config::ClickAction,
    /// What a middle-click inside the overlay does.
    pub middle_click: crate::config::ClickAction,
    pub keys: crate::config::AppKeys,
    /// Zoomed pixel preview beside the cursor.
    pub magnifier: bool,
    /// Source pixels covered by the magnifier, per axis.
    pub magnifier_size: u32,
    /// How the sampled colour is printed.
    pub color_format: crate::config::ColorFormat,
    /// Provider/target for the OCR panel's translate button.
    pub translate: crate::config::TranslatePrefs,
    /// Resolved proxy URL for translation requests (`None` = direct).
    pub translate_proxy: Option<String>,
    /// Directory the OCR panel's "export text" button writes `.txt` files to.
    pub ocr_export_dir: std::path::PathBuf,
    /// Whether the upload action is configured. The pill still shows (so the
    /// bar does not reshuffle) but is dimmed with a reason on hover.
    pub upload_enabled: bool,
    /// Vision-model settings behind the toolbar's AI pill.
    pub ai: crate::config::AiPrefs,
    /// Resolved proxy URL for AI requests (`None` = direct).
    pub ai_proxy: Option<String>,
}

impl Default for OverlayPrefs {
    fn default() -> Self {
        Self {
            border_width: 1.5,
            mask_alpha: 120,
            mask_color: [0, 0, 0],
            anchors: true,
            anchor_color: [255, 255, 255],
            crosshair: true,
            hints: true,
            esc_confirm: false,
            double_click: crate::config::ClickAction::Copy,
            middle_click: crate::config::ClickAction::Pin,
            keys: crate::config::AppKeys::default(),
            magnifier: true,
            magnifier_size: 15,
            color_format: crate::config::ColorFormat::Hex,
            translate: crate::config::TranslatePrefs::default(),
            upload_enabled: true,
            translate_proxy: None,
            ocr_export_dir: std::path::PathBuf::new(),
            ai: crate::config::AiPrefs::default(),
            ai_proxy: None,
        }
    }
}

pub struct CaptureSession {
    pub monitor: MonitorInfo,
    /// Appearance and shortcuts from the settings page.
    pub prefs: OverlayPrefs,
    pub image: RgbaImage,
    pub monitor_pos: egui::Pos2,
    pub monitor_size: egui::Vec2,
    pub texture: Option<egui::TextureHandle>,
    pub selection: Option<ImgRect>,
    pub tool: Tool,
    pub color: [u8; 4],
    pub width: f32,
    pub annotations: Vec<Annotation>,
    /// Per-annotation visibility/lock state (annotation layer management).
    pub layers: LayerStack,
    /// Whether the layer list panel is open.
    layers_open: bool,
    /// Snapshot history behind [`CaptureSession::undo`] / [`CaptureSession::redo`].
    history: History,
    /// In-flight text annotation: the click anchor plus the buffer being typed.
    editing: Option<TextDraft>,
    /// Whether OS input-method (IME) is currently enabled for this window.
    /// Tracked so the `IMEAllowed` command is only sent on transitions.
    ime_on: bool,
    /// Measured size of the toolbar from the previous frame, so the panel can be
    /// kept inside the screen when it is docked near an edge.
    toolbar_size: Option<egui::Vec2>,
    /// Whether the in-editor "Adjustments" (whole-image filter) panel is open.
    filter_panel_open: bool,
    active: Option<Annotation>,
    drag: Option<DragMode>,
    press_origin: Option<egui::Pos2>,
    pub intent: Intent,
    focused: bool,
    /// Escape was pressed and the "discard this capture?" prompt is showing.
    pending_cancel: bool,
    /// Cached magnifier texture plus the pixel it was built for.
    magnifier: Option<(i32, i32, u32, egui::TextureHandle)>,
    /// Live OCR job: a receiver for the result of the recognition running off
    /// the GUI thread, plus where that result should be painted back.
    ocr_rx: Option<std::sync::mpsc::Receiver<Result<Vec<crate::ocr::OcrWord>, String>>>,
    /// Last OCR result (or error) for the region below.
    ocr_words: Option<Result<Vec<crate::ocr::OcrWord>, String>>,
    /// The user's edit of the recognised text (`None` until a result exists —
    /// the panel seeds it from the recognition so copy/translate/export all
    /// operate on what is actually shown).
    ocr_edit: Option<String>,
    /// Where "export text" last wrote, shown as a quiet confirmation line.
    ocr_exported: Option<std::path::PathBuf>,
    /// Region (image pixels) the pending/finished OCR ran on.
    ocr_rect: Option<ImgRect>,
    /// Whether the OCR results panel is open.
    ocr_open: bool,
    /// Whether this machine has a usable OCR engine (probed once).
    ocr_available: bool,
    /// Translate was clicked before OCR settled: start translating the moment
    /// the recognition lands, so one click still yields a translation.
    pending_translate: bool,
    /// Live QR scan job: worker result channel, decoded payloads, the region it
    /// ran on, and whether the results panel is open.
    qr_rx: Option<std::sync::mpsc::Receiver<Result<Vec<String>, String>>>,
    qr_result: Option<Result<Vec<String>, String>>,
    qr_rect: Option<ImgRect>,
    qr_open: bool,
    /// Live translation job for the OCR panel plus its settled result.
    ocr_tr_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    ocr_translation: Option<Result<String, String>>,
    /// Freeform selection path in image coordinates. `Some` while a lasso
    /// gesture runs and kept afterwards so the outline shows and the final
    /// crop is masked to the polygon.
    lasso: Option<Vec<egui::Pos2>>,
    /// Live AI analysis job plus its settled answer (or error).
    ai_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    ai_answer: Option<Result<String, String>>,
    /// Whether the AI answer panel is open.
    ai_open: bool,
    /// The instruction the in-flight / last answer was produced with, so the
    /// panel can show what was asked and a follow-up replaces it.
    ai_question: Option<String>,
    /// Editable follow-up question in the AI panel.
    ai_follow: String,
    /// Creation instant, for the wing-unfold entrance of the dim mask.
    born_at: std::time::Instant,
    tr: &'static Strings,
    palette: Palette,
}

/// Whether a floating panel's text field currently owns the keyboard.
///
/// The AI follow-up box is the only focusable widget in the overlay, so
/// "something is focused while the AI panel is open" is exactly that field.
/// While it owns the keyboard, Enter must reach the field (submit the question)
/// instead of confirming the whole capture, and Escape must not close the
/// overlay.
fn panel_field_owns_keys(ai_panel_open: bool, something_focused: bool) -> bool {
    ai_panel_open && something_focused
}

impl CaptureSession {
    pub fn new(
        monitor: MonitorInfo,
        image: RgbaImage,
        intent: Intent,
        tr: &'static Strings,
        palette: Palette,
    ) -> Self {
        let logical = monitor.logical_rect();
        Self {
            monitor,
            image,
            monitor_pos: logical.min,
            monitor_size: logical.size(),
            texture: None,
            selection: None,
            tool: Tool::Select,
            color: ACCENT,
            width: 3.0,
            prefs: OverlayPrefs::default(),
            annotations: Vec::new(),
            layers: LayerStack::default(),
            layers_open: false,
            history: History::default(),
            editing: None,
            ime_on: false,
            toolbar_size: None,
            filter_panel_open: false,
            active: None,
            drag: None,
            press_origin: None,
            intent,
            focused: false,
            pending_cancel: false,
            magnifier: None,
            ocr_rx: None,
            ocr_words: None,
            ocr_edit: None,
            ocr_exported: None,
            ocr_rect: None,
            ocr_open: false,
            ocr_available: crate::ocr::available(),
            pending_translate: false,
            qr_rx: None,
            qr_result: None,
            qr_rect: None,
            qr_open: false,
            ocr_tr_rx: None,
            ocr_translation: None,
            lasso: None,
            ai_rx: None,
            ai_answer: None,
            ai_open: false,
            ai_question: None,
            ai_follow: String::new(),
            born_at: std::time::Instant::now(),
            tr,
            palette,
        }
    }

    pub fn viewport_builder(&self) -> egui::ViewportBuilder {
        egui::ViewportBuilder::default()
            .with_title(self.tr.ov_title)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_resizable(false)
            .with_taskbar(false)
            .with_inner_size(self.monitor_size)
            .with_position(self.monitor_pos)
            .with_active(true)
    }

    fn ensure_texture(&mut self, ctx: &egui::Context) {
        if self.texture.is_none() {
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [self.image.width() as usize, self.image.height() as usize],
                self.image.as_raw(),
            );
            self.texture = Some(ctx.load_texture(
                format!("pinsight-capture-{}", self.monitor.id),
                color,
                egui::TextureOptions::LINEAR,
            ));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<OverlayOutcome> {
        let ctx = ui.ctx().clone();
        if ui.input(|i| i.viewport().close_requested()) {
            return Some(OverlayOutcome::Cancel);
        }
        if !self.focused {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.focused = true;
        }

        self.ensure_texture(&ctx);
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0.0, egui::Color32::BLACK);

        // If the texture failed to upload (e.g. a GPU/context hiccup) do not
        // panic — the dimmed backdrop is already drawn, so we simply skip the
        // screenshot and let the rest of the UI keep working.
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        if let Some(tid) = self.texture.as_ref().map(|t| t.id()) {
            ui.painter().image(tid, screen, uv, egui::Color32::WHITE);
        }

        let (image_w, image_h) = (self.image.width() as f32, self.image.height() as f32);
        let scale = if image_w > 0.0 {
            screen.width() / image_w
        } else {
            1.0
        };
        let to_img = move |p: egui::Pos2| -> egui::Pos2 {
            egui::pos2(
                ((p.x - screen.min.x) / scale).clamp(0.0, image_w),
                ((p.y - screen.min.y) / scale).clamp(0.0, image_h),
            )
        };

        if self.intent == Intent::PickColor {
            return self.show_color_pick(ui, screen, scale);
        }

        // Captured before handling: committing on Enter clears `editing`, but
        // that same Enter must not also confirm the whole capture.
        let editing_text = self.editing.is_some();
        // A floating panel's own text field (the AI follow-up box) owns Enter
        // while it has focus: the same Enter must not confirm the whole capture
        // or copy the selection while the user is typing a question. The field
        // is the only focusable widget in the overlay, so "something is focused
        // while the panel is open" is exactly that box.
        let panel_text_focused =
            panel_field_owns_keys(self.ai_open, ctx.memory(|m| m.focused().is_some()));

        // Enable the OS input method (IME) while a text field is open. Without
        // this the overlay window never receives composition events, so a
        // Chinese/Japanese IME swallows letters and symbols — only digits (which
        // bypass composition) ever reach the field. That was the "only numbers
        // can be typed" bug. Turned off again when the field closes so plain
        // single-key tool shortcuts keep working.
        if editing_text != self.ime_on {
            ctx.send_viewport_cmd(egui::ViewportCommand::IMEAllowed(editing_text));
            self.ime_on = editing_text;
        }

        self.handle_keyboard(ui);
        if !editing_text && !panel_text_focused {
            if let Some(action) = self.keyboard_action(ui) {
                return Some(self.finish(action));
            }
        }

        // Collect any finished OCR / QR job before we paint this frame.
        self.poll_ocr();
        self.poll_qr();
        self.poll_translate();
        self.poll_ai();
        // The overlay window is event-driven: nothing repaints it while a
        // worker thread is thinking, so a pending job has to ask egui to wake
        // up or the answered panel would stay on "Thinking…" until the user
        // happens to move the mouse. Same reason the OCR / translation jobs
        // repaint below.
        if self.ai_rx.is_some()
            || self.ocr_rx.is_some()
            || self.ocr_tr_rx.is_some()
            || self.qr_rx.is_some()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }

        // Top-level paste: Ctrl/Cmd+V (or the OS paste event) drops the
        // clipboard text onto the screenshot as a new text annotation, so OCR
        // output or any copied text can be pasted straight onto the image. The
        // inline text editor handles its own paste when focused, so we skip
        // while `editing` is active to avoid fighting egui's TextEdit.
        if self.editing.is_none() {
            let mut paste_text: Option<String> = None;
            ui.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Paste(text) = ev {
                        let t = text.trim().to_string();
                        if !t.is_empty() {
                            paste_text = Some(t);
                            break;
                        }
                    }
                }
            });
            // Fallback for integrations that don't emit `Event::Paste` when no
            // text widget is focused: read the clipboard directly on the
            // Ctrl/Cmd+V chord. `Event::Paste` already set above wins, so this
            // never double-pastes.
            if paste_text.is_none()
                && ui.input(|i| {
                    i.key_pressed(egui::Key::V) && (i.modifiers.ctrl || i.modifiers.command)
                })
            {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    if let Ok(t) = cb.get_text() {
                        let t = t.trim().to_string();
                        if !t.is_empty() {
                            paste_text = Some(t);
                        }
                    }
                }
            }
            if let Some(text) = paste_text {
                let hover = ui
                    .input(|i| i.pointer.hover_pos())
                    .filter(|p| screen.contains(*p))
                    .unwrap_or_else(|| screen.center());
                let at = to_img(hover);
                self.history
                    .record_layers(&self.annotations, &self.layers, None);
                self.annotations.push(Annotation::Text {
                    at,
                    text,
                    color: self.color,
                    size: self.text_size(),
                });
                self.sync_layers();
            }
        }

        // Dim everything, then reveal the selection by clipping the screenshot.
        // The mask eases in over ~180 ms like a pair of wings folding over the
        // screen (owl-wing entrance); after that it stays fully opaque.
        let [mr, mg, mb] = self.prefs.mask_color;
        let wing_t = ((self.born_at.elapsed().as_secs_f32()) / 0.18).min(1.0);
        let wing_ease = 1.0 - (1.0 - wing_t) * (1.0 - wing_t); // ease-out quad
        let mask_alpha = (self.prefs.mask_alpha as f32 * wing_ease) as u8;
        ui.painter().rect_filled(
            screen,
            0.0,
            egui::Color32::from_rgba_unmultiplied(mr, mg, mb, mask_alpha),
        );
        // Crosshair: two full-width lines through the cursor, Snipaste style.
        if self.prefs.crosshair {
            if let Some(cursor) = ui.input(|i| i.pointer.hover_pos()) {
                let stroke = egui::Stroke::new(1.0, self.palette.accent.gamma_multiply(0.55));
                ui.painter().line_segment(
                    [
                        egui::pos2(screen.left(), cursor.y),
                        egui::pos2(screen.right(), cursor.y),
                    ],
                    stroke,
                );
                ui.painter().line_segment(
                    [
                        egui::pos2(cursor.x, screen.top()),
                        egui::pos2(cursor.x, screen.bottom()),
                    ],
                    stroke,
                );
            }
        }
        if let Some(sel) = self.selection {
            let sel_screen = image_to_screen(sel, screen, scale);
            if let Some(tid) = self.texture.as_ref().map(|t| t.id()) {
                ui.painter().with_clip_rect(sel_screen).image(
                    tid,
                    screen,
                    uv,
                    egui::Color32::WHITE,
                );
            }
            // A lasso draws its own path outline; a plain rect keeps the
            // border stroke.
            if let Some(pts) = &self.lasso {
                if pts.len() >= 2 {
                    let mut screen_pts: Vec<egui::Pos2> = pts
                        .iter()
                        .map(|p| egui::pos2(screen.min.x + p.x * scale, screen.min.y + p.y * scale))
                        .collect();
                    // Close the loop so the region reads as one shape.
                    if pts.len() >= 3 {
                        screen_pts.push(screen_pts[0]);
                    }
                    ui.painter().add(egui::Shape::line(
                        screen_pts,
                        egui::Stroke::new(self.prefs.border_width.max(1.5), self.palette.accent),
                    ));
                }
            } else {
                ui.painter().rect_stroke(
                    sel_screen,
                    0.0,
                    egui::Stroke::new(self.prefs.border_width, self.palette.accent),
                    egui::StrokeKind::Outside,
                );
            }
            if self.prefs.anchors {
                self.paint_handles(ui, sel_screen);
            }
            paint_size_label(ui, &self.palette, sel, sel_screen);
        }

        // Annotations.
        for (i, annotation) in self.annotations.iter().enumerate() {
            if self.layers.visible(i) {
                annotate::preview(ui.painter(), annotation, screen, scale, &self.image);
            }
        }
        if let Some(active) = &self.active {
            annotate::preview(ui.painter(), active, screen, scale, &self.image);
        }

        self.show_magnifier(ui, screen, scale);

        // Inline text editor, floating over the overlay at the click anchor.
        if self.editing.is_some() {
            self.show_text_editor(ui, screen, scale);
        }

        // Mouse interaction.
        let response = ui.interact(
            screen,
            egui::Id::new(("pinsight-overlay", self.monitor.id)),
            egui::Sense::click_and_drag(),
        );
        let pointer = response
            .interact_pointer_pos()
            .or_else(|| ui.input(|i| i.pointer.hover_pos()));

        if let Some(pos) = pointer {
            if ui.input(|i| i.pointer.any_pressed()) {
                self.press_origin = Some(to_img(pos));
            }
        }
        if !ui.input(|i| i.pointer.any_down()) {
            // Keep a press origin only for the duration of a gesture.
            if !response.dragged() {
                self.press_origin = None;
            }
        }

        // While a text field is open the canvas must not start a drag: a stray
        // press would otherwise clear the annotations and lose the in-flight
        // text. Clicks are still handled below (they commit the draft).
        if self.editing.is_none() {
            if response.drag_started() {
                if let Some(pos) = pointer {
                    let start = self.press_origin.take().unwrap_or_else(|| to_img(pos));
                    self.begin_drag(start);
                }
            } else if response.dragged() {
                if let Some(pos) = pointer {
                    let img = to_img(pos);
                    self.update_drag(img, ui);
                }
            } else if response.drag_stopped() {
                self.finish_drag(ui);
                self.press_origin = None;
            }
        }

        // Double-click and middle-click actions from the settings. Only fire
        // with a live selection, so a stray click on the desktop does nothing.
        if self.selection.is_some() && !self.pending_cancel {
            if response.double_clicked() {
                if let Some(action) = click_action(self.prefs.double_click) {
                    return Some(self.finish(action));
                }
            }
            if response.clicked_by(egui::PointerButton::Middle) {
                if let Some(action) = click_action(self.prefs.middle_click) {
                    return Some(self.finish(action));
                }
            }
        }

        // The numbered tool answers a plain click: a press without movement
        // never becomes a drag, so the marker is placed here instead.
        if response.clicked() && self.tool == Tool::Numbered {
            if let Some(pos) = pointer {
                let img = to_img(pos);
                let annotation = self.make_annotation(img, img);
                if annotation_is_visible(&annotation) {
                    self.history
                        .record_layers(&self.annotations, &self.layers, None);
                    self.annotations.push(annotation);
                    self.sync_layers();
                }
            }
        }
        // The text tool opens an inline editor at the click point; Enter
        // commits, Escape cancels. A click while a field is already open first
        // commits it (never silently discards what was typed) and only then
        // opens a fresh field.
        if response.clicked() && self.tool == Tool::Text {
            if self.editing.is_some() {
                self.commit_text();
            } else if let Some(pos) = pointer {
                self.editing = Some(TextDraft {
                    at: to_img(pos),
                    buffer: String::new(),
                });
            }
        }

        // Leave the cursor to the text field while one is open — overriding it
        // here every frame would fight the TextEdit's I-beam caret.
        if self.editing.is_none() {
            if let Some(pos) = pointer {
                let img = to_img(pos);
                self.set_cursor(ui, img);
            } else {
                ctx.set_cursor_icon(egui::CursorIcon::Default);
            }
        }

        // Toolbar / confirmation.
        let toolbar_outcome = self.show_toolbar(ui, screen, scale);
        if let Some(action) = toolbar_outcome {
            return Some(self.finish(action));
        }

        // Floating OCR results panel (if open).
        self.show_ocr_panel(ui, screen, scale);
        // Floating AI answer panel (if open).
        self.show_ai_panel(ui, screen, scale);
        // Floating QR results panel (if open).
        self.show_qr_panel(ui, screen, scale);
        // Floating whole-image adjustments panel (if open).
        if self.filter_panel_open {
            self.show_filter_panel(ui, screen);
        }
        // Floating annotation-layer panel (if open).
        if self.layers_open {
            self.show_layers_panel(ui, screen);
        }

        // Hint line at the top center while no selection exists.
        if self.selection.is_none() && self.prefs.hints {
            let text = match self.intent {
                Intent::LongShot => self.tr.ov_hint_long,
                Intent::Record => self.tr.ov_hint_record,
                _ => self.tr.ov_hint_copy,
            };
            let pos = egui::pos2(screen.center().x, screen.top() + 28.0);
            let galley = ui.painter().layout_no_wrap(
                text.to_owned(),
                egui::FontId::proportional(14.0),
                egui::Color32::WHITE,
            );
            let rect = egui::Rect::from_center_size(pos, galley.size() + egui::vec2(28.0, 14.0));
            ui.painter().rect_filled(
                rect,
                rect.height() * 0.5,
                egui::Color32::from_black_alpha(200),
            );
            ui.painter().galley(
                rect.center() - galley.size() * 0.5,
                galley,
                egui::Color32::WHITE,
            );
        }

        // "Discard this capture?" prompt raised by Escape.
        if self.pending_cancel {
            self.show_cancel_confirm(ui, screen);
        }

        None
    }

    /// Floating annotation-layer panel. Lists every mark in stacking order
    /// with visibility / lock / reorder / delete controls. Every change is an
    /// undoable step, so layer edits behave like any other annotation change.
    fn show_layers_panel(&mut self, ui: &mut egui::Ui, screen: egui::Rect) {
        let p = self.palette;
        let t = self.tr;
        let panel_w = 330.0;
        let pos = egui::pos2(
            (screen.center().x - panel_w * 0.5).clamp(
                screen.left() + 8.0,
                (screen.right() - panel_w - 8.0).max(screen.left() + 8.0),
            ),
            (screen.bottom() - 150.0).max(screen.top() + 8.0),
        );
        egui::Area::new(egui::Id::new(("pinsight-layers", self.monitor.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.stroke))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(90),
                    })
                    .show(ui, |ui| {
                        ui.set_width(panel_w);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(t.layers_title).strong().color(p.text));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button(t.f_close).clicked() {
                                        self.layers_open = false;
                                    }
                                },
                            );
                        });
                        ui.separator();
                        self.sync_layers();
                        if self.annotations.is_empty() {
                            ui.label(
                                egui::RichText::new(t.layers_empty)
                                    .size(ui::small_size(ui))
                                    .color(p.text_weak),
                            );
                            return;
                        }
                        // Newest on top: show the stack reversed.
                        let len = self.annotations.len();
                        for display in 0..len {
                            let i = len - 1 - display;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(3.0, 0.0);
                                ui.label(
                                    egui::RichText::new(format!("{}", display + 1))
                                        .monospace()
                                        .color(p.text_weak),
                                );
                                let mut vis = self.layers.state(i).visible;
                                if ui.checkbox(&mut vis, t.layers_visible).clicked() {
                                    self.history.record_layers(
                                        &self.annotations,
                                        &self.layers,
                                        None,
                                    );
                                    self.layers.set_visible(i, vis);
                                }
                                let mut lock = self.layers.locked(i);
                                if ui.checkbox(&mut lock, t.layers_lock).clicked() {
                                    self.history.record_layers(
                                        &self.annotations,
                                        &self.layers,
                                        None,
                                    );
                                    self.layers.set_locked(i, lock);
                                }
                                if ui.small_button("↑").on_hover_text(t.layers_up).clicked() {
                                    self.history.record_layers(
                                        &self.annotations,
                                        &self.layers,
                                        None,
                                    );
                                    // Both the draw order (annotations) and their
                                    // layer state must move together.
                                    if i + 1 < len {
                                        self.annotations.swap(i, i + 1);
                                    }
                                    self.layers.move_display(i, true);
                                }
                                if ui.small_button("↓").on_hover_text(t.layers_down).clicked() {
                                    self.history.record_layers(
                                        &self.annotations,
                                        &self.layers,
                                        None,
                                    );
                                    if i > 0 {
                                        self.annotations.swap(i, i - 1);
                                    }
                                    self.layers.move_display(i, false);
                                }
                                if ui
                                    .small_button("×")
                                    .on_hover_text(t.layers_remove)
                                    .clicked()
                                {
                                    self.history.record_layers(
                                        &self.annotations,
                                        &self.layers,
                                        None,
                                    );
                                    self.annotations.remove(i);
                                    self.layers.remove(i);
                                }
                            });
                        }
                    });
            });
    }

    /// Floating whole-image "Adjustments" panel: rotate, flip, grayscale,
    /// invert, blur and emboss. Each button records an undo step, mutates the
    /// base image in place and invalidates the cached texture so the preview
    /// refreshes next frame.
    fn show_filter_panel(&mut self, ui: &mut egui::Ui, screen: egui::Rect) {
        let p = self.palette;
        let t = self.tr;
        let panel_w = 380.0;
        // Dock just above the bottom-centre toolbar so the two never overlap.
        let pos = egui::pos2(
            (screen.center().x - panel_w * 0.5).clamp(
                screen.left() + 8.0,
                (screen.right() - panel_w - 8.0).max(screen.left() + 8.0),
            ),
            (screen.bottom() - 96.0 - 12.0).max(screen.top() + 8.0),
        );
        egui::Area::new(egui::Id::new(("pinsight-filters", self.monitor.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.stroke))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(90),
                    })
                    .show(ui, |ui| {
                        ui.set_width(panel_w);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(t.f_adjust).strong().color(p.text));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button(t.f_close).clicked() {
                                        self.filter_panel_open = false;
                                    }
                                },
                            );
                        });
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                            for f in crate::filters::Filter::PANEL {
                                let label = filter_label(f, t);
                                if ui.button(label).clicked() {
                                    self.history.record_layers(
                                        &self.annotations,
                                        &self.layers,
                                        Some(&self.image),
                                    );
                                    self.image = crate::filters::apply(&self.image, f);
                                    self.texture = None;
                                }
                            }
                        });
                    });
            });
    }

    /// Centred yes/no prompt shown when Escape is configured to confirm.
    fn show_cancel_confirm(&mut self, ui: &mut egui::Ui, screen: egui::Rect) {
        let mut discard = false;
        let mut keep = false;
        egui::Area::new(egui::Id::new("pinsight-cancel-confirm"))
            .fixed_pos(screen.center() - egui::vec2(170.0, 46.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(320.0);
                    ui.label(self.tr.ov_cancel_confirm);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(self.tr.ov_discard).clicked() {
                            discard = true;
                        }
                        if ui.button(self.tr.ov_keep).clicked() {
                            keep = true;
                        }
                    });
                });
            });
        if discard {
            self.pending_cancel = false;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        } else if keep {
            self.pending_cancel = false;
        }
    }

    /// Font size for text annotations, in source-image pixels. Follows the
    /// toolbar's stroke slider so users already have a size control in hand.
    fn text_size(&self) -> f32 {
        10.0 + self.width * 2.5
    }

    /// Float a custom inline text field at the click anchor.
    ///
    /// This deliberately does *not* use `egui::TextEdit`. On an immediate
    /// viewport the TextEdit's IME request never reliably reaches the overlay
    /// window, so a Chinese IME swallowed every letter and symbol (only digits,
    /// which bypass composition, got through). Handling `Event::Ime` ourselves
    /// puts the committed composition straight into the buffer regardless of
    /// that plumbing, and a paste button is a guaranteed fallback.
    fn show_text_editor(&mut self, ui: &mut egui::Ui, screen: egui::Rect, scale: f32) {
        let hint = self.tr.ov_text_hint;
        let paste_label = self.tr.ov_paste;
        let palette = self.palette;
        let font = egui::FontId::proportional((self.text_size() * scale).clamp(14.0, 40.0));
        let Some(draft) = self.editing.as_mut() else {
            return;
        };
        let width = 360.0_f32;
        let pos = screen.min + draft.at.to_vec2() * scale;
        // Keep the field fully inside the overlay.
        let pos = egui::pos2(
            pos.x
                .min(screen.right() - width - 12.0)
                .max(screen.left() + 8.0),
            pos.y.min(screen.bottom() - 92.0).max(screen.top() + 8.0),
        );

        // Read this frame's text input ourselves. Reading events does not
        // consume them, and no other widget is focused while editing, so there
        // is no double insertion.
        let mut preedit = String::new();
        let mut commit = false;
        let mut cancel = false;
        ui.input(|i| {
            for ev in &i.events {
                match ev {
                    egui::Event::Text(t) => draft.buffer.push_str(t),
                    egui::Event::Ime(egui::ImeEvent::Commit(t)) => draft.buffer.push_str(t),
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        preedit = text.clone();
                    }
                    egui::Event::Paste(t) => draft.buffer.push_str(t),
                    egui::Event::Key {
                        key, pressed: true, ..
                    } => match *key {
                        egui::Key::Backspace => {
                            draft.buffer.pop();
                        }
                        egui::Key::Enter => commit = true,
                        egui::Key::Escape => cancel = true,
                        _ => {}
                    },
                    _ => {}
                }
            }
        });
        // Fallback for integrations that don't emit `Event::Paste` without a
        // focused TextEdit: read the clipboard directly on Ctrl/Cmd+V.
        if ui.input(|i| i.key_pressed(egui::Key::V) && (i.modifiers.ctrl || i.modifiers.command)) {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(text) = cb.get_text() {
                    draft.buffer.push_str(&text);
                }
            }
        }

        egui::Area::new(egui::Id::new("pinsight-text-editor"))
            .fixed_pos(pos)
            .order(egui::Order::Tooltip)
            .show(ui.ctx(), |ui| {
                let frame = egui::Frame::NONE
                    .fill(egui::Color32::from_rgb(24, 26, 30))
                    .stroke(egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgb(96, 104, 116),
                    ))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 4],
                        blur: 16,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(120),
                    });
                frame.show(ui, |ui| {
                    ui.set_width(width);
                    let row_h = font.size * 1.5 + 8.0;
                    let (rect, _resp) =
                        ui.allocate_exact_size(egui::vec2(width, row_h), egui::Sense::click());
                    let painter = ui.painter();
                    painter.rect_filled(rect, 6.0, egui::Color32::from_rgb(16, 18, 22));

                    let empty = draft.buffer.is_empty() && preedit.is_empty();
                    let shown = if empty {
                        hint.to_string()
                    } else {
                        format!("{}{}", draft.buffer, preedit)
                    };
                    let color = if empty {
                        egui::Color32::from_gray(150)
                    } else {
                        egui::Color32::from_rgb(240, 242, 245)
                    };
                    let galley = painter.layout_no_wrap(shown, font.clone(), color);
                    let text_left = rect.left() + 8.0;
                    painter.galley(
                        egui::pos2(text_left, rect.center().y - galley.size().y * 0.5),
                        galley,
                        color,
                    );

                    // Underline the in-progress composition.
                    if !preedit.is_empty() {
                        let committed =
                            painter.layout_no_wrap(draft.buffer.clone(), font.clone(), color);
                        let start = text_left + committed.size().x;
                        let pre = painter.layout_no_wrap(preedit.clone(), font.clone(), color);
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(start, rect.center().y + font.size * 0.5),
                                egui::vec2(pre.size().x.max(2.0), 1.5),
                            ),
                            0.0,
                            egui::Color32::from_rgb(120, 180, 255),
                        );
                    }

                    // Caret x at the end of the buffer (also the IME anchor).
                    let before = painter.layout_no_wrap(draft.buffer.clone(), font.clone(), color);
                    let caret_x = text_left + before.size().x;
                    if (ui.input(|i| i.time) * 2.0) as i64 % 2 == 0 {
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(caret_x, rect.top() + 5.0),
                                egui::vec2(1.5, rect.height() - 10.0),
                            ),
                            0.0,
                            egui::Color32::WHITE,
                        );
                    }
                    // Keep the OS IME attached to this viewport and place the
                    // candidate window at the caret. Without an `ime` request in
                    // the platform output the window's IME is toggled off every
                    // frame, so composition never survives — the real reason a
                    // Chinese IME swallowed letters and symbols.
                    ui.output_mut(|o| {
                        o.ime = Some(egui::output::IMEOutput {
                            purpose: egui::IMEPurpose::Normal,
                            rect,
                            cursor_rect: egui::Rect::from_min_size(
                                egui::pos2(caret_x, rect.top() + 4.0),
                                egui::vec2(2.0, rect.height() - 8.0),
                            ),
                            should_interrupt_composition: false,
                        });
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui::link_button(ui, &palette, Icon::Copy, paste_label).clicked() {
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                if let Ok(text) = cb.get_text() {
                                    draft.buffer.push_str(&text);
                                }
                            }
                        }
                    });
                });
            });

        if cancel {
            self.editing = None;
        } else if commit {
            self.commit_text();
        }
    }

    /// Turn the in-flight text draft into a committed annotation.
    fn commit_text(&mut self) {
        let Some(draft) = self.editing.take() else {
            return;
        };
        if draft.buffer.trim().is_empty() {
            return;
        }
        self.history
            .record_layers(&self.annotations, &self.layers, None);
        self.annotations.push(Annotation::Text {
            at: draft.at,
            text: draft.buffer,
            color: self.color,
            size: self.text_size(),
        });
        self.sync_layers();
    }

    /// Keep per-mark layer state in step with the annotation list. Call after
    /// every mutation; it is cheap (the list is at most a few dozen marks).
    fn sync_layers(&mut self) {
        self.layers.sync(self.annotations.len());
    }

    /// Snapshot the annotations, then undo the last change.
    pub fn undo(&mut self) {
        if let Some((previous, layers, image)) =
            self.history
                .undo_layers(&self.annotations, &self.layers, &self.image)
        {
            self.annotations = previous;
            self.layers.restore(layers);
            self.layers.sync(self.annotations.len());
            if let Some(img) = image {
                self.image = img;
                self.texture = None;
            }
        }
    }

    /// Re-apply the change undone by [`CaptureSession::undo`].
    pub fn redo(&mut self) {
        if let Some((next, layers, image)) =
            self.history
                .redo_layers(&self.annotations, &self.layers, &self.image)
        {
            self.annotations = next;
            self.layers.restore(layers);
            self.layers.sync(self.annotations.len());
            if let Some(img) = image {
                self.image = img;
                self.texture = None;
            }
        }
    }

    /// True when the configured binding was pressed this frame.
    fn bound(ui: &egui::Ui, text: &str) -> bool {
        let Some(binding) = crate::app_keys::parse(text) else {
            return false;
        };
        ui.input(|i| i.key_pressed(binding.key) && binding.matches(binding.key, &i.modifiers))
    }

    fn handle_keyboard(&mut self, ui: &mut egui::Ui) {
        let pressed = |key: egui::Key| ui.input(|i| i.key_pressed(key));

        // While a text annotation is being typed, every key belongs to the
        // editor except Escape (cancel) and Enter (commit).
        if self.editing.is_some() {
            if pressed(egui::Key::Escape) {
                self.editing = None;
                return;
            }
            if pressed(egui::Key::Enter) {
                self.commit_text();
                return;
            }
            return;
        }

        let keys = self.prefs.keys.clone();
        if Self::bound(ui, &keys.cancel) {
            self.drag = None;
            if self.prefs.esc_confirm && !self.pending_cancel {
                // First Escape asks; a second one (or the button) discards.
                self.pending_cancel = true;
            } else {
                // The caller watches `cancelled` via the normal close path.
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if self.pending_cancel {
            // While the prompt is up, the rest of the shortcuts are paused.
            return;
        }
        for (binding, tool) in [
            (&keys.tool_select, Tool::Select),
            (&keys.tool_rect, Tool::Rect),
            (&keys.tool_ellipse, Tool::Ellipse),
            (&keys.tool_arrow, Tool::Arrow),
            (&keys.tool_line, Tool::Line),
            (&keys.tool_pen, Tool::Pen),
            (&keys.tool_highlight, Tool::Highlight),
            (&keys.tool_mosaic, Tool::Mosaic),
            (&keys.tool_numbered, Tool::Numbered),
            (&keys.tool_text, Tool::Text),
            (&keys.tool_measure, Tool::Measure),
            (&keys.tool_lasso, Tool::Lasso),
        ] {
            if Self::bound(ui, binding) {
                self.tool = tool;
            }
        }
        if (pressed(egui::Key::Backspace) || pressed(egui::Key::Delete))
            && !self.annotations.is_empty()
        {
            self.history
                .record_layers(&self.annotations, &self.layers, None);
            self.annotations.pop();
            self.sync_layers();
        }
        // Ctrl+Z undoes; Ctrl+Y redoes. Ctrl+Shift+Z is honoured too, but note
        // that on systems where the input method binds Ctrl+Shift (the classic
        // Chinese/English mode switch) the IME swallows the combination before
        // the window ever sees it — which is why Ctrl+Y is the documented redo.
        if Self::bound(ui, &keys.undo) {
            self.undo();
        }
        if Self::bound(ui, &keys.redo) {
            self.redo();
        }
        // Ctrl+Shift+Z as an extra redo path: it is muscle memory, even though
        // some input methods claim the combination first.
        if ui.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::Z)) {
            self.redo();
        }
    }

    fn keyboard_action(&self, ui: &egui::Ui) -> Option<OverlayAction> {
        let keys = &self.prefs.keys;
        let enter = Self::bound(ui, &keys.confirm);
        let copy = Self::bound(ui, &keys.copy);
        let save = Self::bound(ui, &keys.save);
        let pin = Self::bound(ui, &keys.pin);
        if enter {
            return Some(self.intent.default_action());
        }
        if copy {
            return Some(OverlayAction::Copy);
        }
        if save {
            return Some(OverlayAction::Save);
        }
        if pin && self.intent == Intent::Copy {
            return Some(OverlayAction::Pin);
        }
        None
    }

    fn begin_drag(&mut self, img: egui::Pos2) {
        // Freeform always starts a brand-new lasso, inside or outside any
        // existing selection.
        if self.tool == Tool::Lasso {
            self.drag = Some(DragMode::Lasso);
            self.lasso = Some(vec![img]);
            self.selection = Some(ImgRect::from_points(img, img));
            self.annotations.clear();
            self.layers.clear();
            self.history.clear();
            self.active = None;
            return;
        }
        if let Some(sel) = self.selection {
            if self.tool == Tool::Select {
                if let Some(handle) = hit_handle(sel, img, self.image.width(), 10.0) {
                    self.drag = Some(DragMode::Resize {
                        handle,
                        original: sel,
                    });
                    return;
                }
                if sel.contains(img) {
                    // Moving the selection translates every annotation, so the
                    // whole list is snapshotted once at drag start.
                    self.history
                        .record_layers(&self.annotations, &self.layers, None);
                    self.drag = Some(DragMode::Move {
                        original: sel,
                        anchor: img,
                        last: img,
                    });
                    return;
                }
            } else if sel.contains(img) {
                self.drag = Some(DragMode::Draw { start: img });
                self.active = Some(self.make_annotation(img, img));
                return;
            }
        }
        self.drag = Some(DragMode::NewSelection { anchor: img });
        self.selection = Some(ImgRect::from_points(img, img));
        self.annotations.clear();
        self.layers.clear();
        self.lasso = None;
        // A fresh selection invalidates everything drawn before it.
        self.history.clear();
        self.active = None;
    }

    fn update_drag(&mut self, img: egui::Pos2, ui: &egui::Ui) {
        match self.drag {
            Some(DragMode::NewSelection { anchor }) => {
                self.selection = Some(ImgRect::from_points(anchor, img));
            }
            Some(DragMode::Lasso) => {
                if let Some(pts) = &mut self.lasso {
                    if pts.last().is_none_or(|last| last.distance(img) >= 1.5) {
                        pts.push(img);
                        // Track the bounding box so the toolbar, handles and
                        // size label keep working on a freeform region.
                        let xs = pts.iter().map(|p| p.x);
                        let ys = pts.iter().map(|p| p.y);
                        let (min_x, max_x) =
                            (xs.clone().fold(img.x, f32::min), xs.fold(img.x, f32::max));
                        let (min_y, max_y) =
                            (ys.clone().fold(img.y, f32::min), ys.fold(img.y, f32::max));
                        self.selection = Some(ImgRect::from_min_size(
                            min_x,
                            min_y,
                            (max_x - min_x).max(1.0),
                            (max_y - min_y).max(1.0),
                        ));
                    }
                }
            }
            Some(DragMode::Move {
                original,
                anchor,
                last,
            }) => {
                let delta = img - anchor;
                let mut moved = original;
                moved.x = (original.x + delta.x).clamp(0.0, self.image.width() as f32 - original.w);
                moved.y =
                    (original.y + delta.y).clamp(0.0, self.image.height() as f32 - original.h);
                let step = img - last;
                for (i, annotation) in self.annotations.iter_mut().enumerate() {
                    if !self.layers.locked(i) {
                        annotation.translate(step);
                    }
                }
                if let Some(active) = &mut self.active {
                    active.translate(step);
                }
                // The lasso path rides along with the selection.
                if let Some(pts) = &mut self.lasso {
                    for p in pts.iter_mut() {
                        *p += step;
                    }
                }
                self.selection = Some(moved);
                self.drag = Some(DragMode::Move {
                    original,
                    anchor,
                    last: img,
                });
            }
            Some(DragMode::Resize { handle, original }) => {
                // Scaling a freeform path is not supported: a resize degrades
                // the region back to a plain rectangle.
                self.lasso = None;
                let mut r = original;
                match handle {
                    Handle::N => {
                        let bottom = r.bottom();
                        r.y = img.y.min(bottom - 4.0);
                        r.h = bottom - r.y;
                    }
                    Handle::S => {
                        r.h = (img.y - r.y).max(4.0);
                    }
                    Handle::W => {
                        let right = r.right();
                        r.x = img.x.min(right - 4.0);
                        r.w = right - r.x;
                    }
                    Handle::E => {
                        r.w = (img.x - r.x).max(4.0);
                    }
                    Handle::Nw => {
                        let bottom = r.bottom();
                        let right = r.right();
                        r.x = img.x.min(right - 4.0);
                        r.y = img.y.min(bottom - 4.0);
                        r.w = right - r.x;
                        r.h = bottom - r.y;
                    }
                    Handle::Ne => {
                        let bottom = r.bottom();
                        r.y = img.y.min(bottom - 4.0);
                        r.h = bottom - r.y;
                        r.w = (img.x - r.x).max(4.0);
                    }
                    Handle::Sw => {
                        let right = r.right();
                        r.x = img.x.min(right - 4.0);
                        r.w = right - r.x;
                        r.h = (img.y - r.y).max(4.0);
                    }
                    Handle::Se => {
                        r.w = (img.x - r.x).max(4.0);
                        r.h = (img.y - r.y).max(4.0);
                    }
                }
                self.selection = Some(r.clamped(self.image.width(), self.image.height()));
            }
            Some(DragMode::Draw { start }) => match self.active.as_mut() {
                Some(Annotation::Pen { points, .. }) => {
                    if let Some(last) = points.last() {
                        if last.distance(img) >= 1.0 {
                            points.push(img);
                        }
                    } else {
                        points.push(img);
                    }
                }
                Some(annotation) => {
                    *annotation = Self::make_annotation_for(annotation, start, img);
                }
                None => {}
            },
            None => {}
        }
        ui.ctx().request_repaint();
    }

    fn finish_drag(&mut self, ui: &mut egui::Ui) {
        match self.drag.take() {
            Some(DragMode::NewSelection { .. }) => {
                if let Some(sel) = self.selection {
                    if sel.w < 4.0 || sel.h < 4.0 {
                        self.selection = None;
                    }
                }
            }
            Some(DragMode::Lasso) => {
                // A path with fewer than three points (or a box under the
                // minimum) is a stray click: throw the lasso away.
                let too_small = match (&self.lasso, self.selection) {
                    (Some(pts), Some(sel)) => pts.len() < 3 || sel.w < 4.0 || sel.h < 4.0,
                    _ => true,
                };
                if too_small {
                    self.lasso = None;
                    self.selection = None;
                }
            }
            Some(DragMode::Draw { .. }) => {
                if let Some(annotation) = self.active.take() {
                    if annotation_is_visible(&annotation) {
                        self.history
                            .record_layers(&self.annotations, &self.layers, None);
                        self.annotations.push(annotation);
                        self.sync_layers();
                    }
                }
            }
            _ => {}
        }
        ui.ctx().request_repaint();
    }

    fn make_annotation(&self, start: egui::Pos2, end: egui::Pos2) -> Annotation {
        let rect = ImgRect::from_points(start, end);
        match self.tool {
            Tool::Rect | Tool::Select => Annotation::Rect {
                rect,
                color: self.color,
                width: self.width,
            },
            Tool::Ellipse => Annotation::Ellipse {
                rect,
                color: self.color,
                width: self.width,
            },
            Tool::Arrow => Annotation::Arrow {
                from: start,
                to: end,
                color: self.color,
                width: self.width,
            },
            Tool::Line => Annotation::Line {
                from: start,
                to: end,
                color: self.color,
                width: self.width,
            },
            Tool::Pen => Annotation::Pen {
                points: vec![start, end],
                color: self.color,
                width: self.width,
            },
            Tool::Highlight => Annotation::Highlight { rect },
            Tool::Mosaic => Annotation::Mosaic { rect, cell: 12 },
            Tool::Text => Annotation::Text {
                at: egui::pos2(start.x.midpoint(end.x), start.y.midpoint(end.y)),
                text: String::new(),
                color: self.color,
                size: self.text_size(),
            },
            Tool::Numbered => {
                // A click places the marker at the gesture midpoint; the index
                // is one past the markers already drawn, so a sequence of
                // clicks numbers itself 1, 2, 3 …
                let index = self
                    .annotations
                    .iter()
                    .filter(|a| matches!(a, Annotation::Numbered { .. }))
                    .count() as u32
                    + 1;
                Annotation::Numbered {
                    point: egui::pos2(start.x.midpoint(end.x), start.y.midpoint(end.y)),
                    index,
                    color: self.color,
                }
            }
            Tool::Measure => Annotation::Measure {
                from: start,
                to: end,
                color: self.color,
                width: self.width,
            },
            // Unreachable in practice: the lasso intercepts its drags in
            // `begin_drag` and never builds an annotation. A rect keeps the
            // match exhaustive without a panic path.
            Tool::Lasso => Annotation::Rect {
                rect,
                color: self.color,
                width: self.width,
            },
        }
    }

    fn make_annotation_for(
        previous: &Annotation,
        start: egui::Pos2,
        end: egui::Pos2,
    ) -> Annotation {
        match previous {
            Annotation::Arrow {
                from, color, width, ..
            } => Annotation::Arrow {
                from: *from,
                to: end,
                color: *color,
                width: *width,
            },
            Annotation::Line {
                from, color, width, ..
            } => Annotation::Line {
                from: *from,
                to: end,
                color: *color,
                width: *width,
            },
            Annotation::Pen {
                points,
                color,
                width,
            } => Annotation::Pen {
                points: points.clone(),
                color: *color,
                width: *width,
            },
            Annotation::Rect { color, width, .. } => Annotation::Rect {
                rect: ImgRect::from_points(start, end),
                color: *color,
                width: *width,
            },
            Annotation::Ellipse { color, width, .. } => Annotation::Ellipse {
                rect: ImgRect::from_points(start, end),
                color: *color,
                width: *width,
            },
            Annotation::Highlight { .. } => Annotation::Highlight {
                rect: ImgRect::from_points(start, end),
            },
            Annotation::Mosaic { cell, .. } => Annotation::Mosaic {
                rect: ImgRect::from_points(start, end),
                cell: *cell,
            },
            // Text is placed through the inline editor, never through a drag.
            Annotation::Text { .. } => previous.clone(),
            // A numbered marker follows the gesture midpoint; dragging just
            // repositions it before the click is released.
            Annotation::Numbered { index, color, .. } => Annotation::Numbered {
                point: egui::pos2(start.x.midpoint(end.x), start.y.midpoint(end.y)),
                index: *index,
                color: *color,
            },
            Annotation::Measure { color, width, .. } => Annotation::Measure {
                from: start,
                to: end,
                color: *color,
                width: *width,
            },
        }
    }

    fn set_cursor(&self, ui: &egui::Ui, img: egui::Pos2) {
        let icon = if let Some(sel) = self.selection {
            if self.tool == Tool::Select {
                match hit_handle(sel, img, self.image.width(), 10.0) {
                    Some(Handle::Nw) | Some(Handle::Se) => egui::CursorIcon::ResizeNwSe,
                    Some(Handle::Ne) | Some(Handle::Sw) => egui::CursorIcon::ResizeNeSw,
                    Some(Handle::N) | Some(Handle::S) => egui::CursorIcon::ResizeVertical,
                    Some(Handle::W) | Some(Handle::E) => egui::CursorIcon::ResizeHorizontal,
                    None if sel.contains(img) => egui::CursorIcon::Move,
                    None => egui::CursorIcon::Crosshair,
                }
            } else {
                egui::CursorIcon::Crosshair
            }
        } else {
            egui::CursorIcon::Crosshair
        };
        ui.ctx().set_cursor_icon(icon);
    }

    fn paint_handles(&self, ui: &egui::Ui, rect: egui::Rect) {
        let corner_points = [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ];
        let edge_points = [
            rect.center_top(),
            rect.left_center(),
            rect.right_center(),
            rect.center_bottom(),
        ];
        let [ar, ag, ab] = self.prefs.anchor_color;
        let anchor_stroke = egui::Color32::from_rgb(ar, ag, ab);
        let accent = self.palette.accent;

        // Corners read as owl eyes: a white focus ring around an accent iris
        // with a dark pupil, matching the app logo.
        let ring_r = 6.5;
        for point in corner_points {
            let c = point;
            // white focus ring
            ui.painter().circle_stroke(
                c,
                ring_r,
                egui::Stroke::new(1.6, egui::Color32::from_rgb(0xFA, 0xFA, 0xFA)),
            );
            // accent iris
            ui.painter().circle_filled(c, ring_r - 2.2, accent);
            // dark pupil
            ui.painter().circle_filled(
                c,
                (ring_r - 2.2) * 0.42,
                egui::Color32::from_rgb(16, 18, 24),
            );
        }
        // Edge midpoints stay small square handles.
        for point in edge_points {
            let r = egui::Rect::from_center_size(point, egui::vec2(7.5, 7.5));
            ui.painter().rect_filled(r, 1.5, self.palette.card);
            ui.painter().rect_stroke(
                r,
                1.5,
                egui::Stroke::new(1.0, anchor_stroke),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn show_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        screen: egui::Rect,
        scale: f32,
    ) -> Option<OverlayAction> {
        let sel = self.selection.unwrap_or(ImgRect::from_min_size(
            0.0,
            0.0,
            self.image.width() as f32,
            self.image.height() as f32,
        ));
        let sel_screen = image_to_screen(sel, screen, scale);
        let area_size = self.toolbar_size.unwrap_or(egui::vec2(740.0, 84.0));
        let mut pos = if self.selection.is_some() {
            // Dock under the selection, or above it when there is no room.
            let mut pos = egui::pos2(sel_screen.left(), sel_screen.bottom() + 12.0);
            if pos.y + area_size.y > screen.bottom() - 8.0 {
                pos.y = (sel_screen.top() - area_size.y - 12.0).max(screen.top() + 8.0);
            }
            pos
        } else {
            // No selection yet: dock at the bottom centre so the hint on top
            // stays readable.
            egui::pos2(
                screen.center().x - area_size.x * 0.5,
                screen.bottom() - area_size.y - 16.0,
            )
        };
        pos.x = pos.x.clamp(
            screen.left() + 8.0,
            (screen.right() - area_size.x - 8.0).max(screen.left() + 8.0),
        );

        // Follow the session theme so the floating chrome matches the app
        // (light card in light mode, dark in dark) instead of a fixed colour.
        let p = self.palette;
        let t = self.tr;
        let mut action = None;
        // Snapshot the configured shortcuts before the mutable closure below.
        let bindings: Vec<String> = Tool::ALL
            .iter()
            .map(|&tool| tool_binding(tool, &self.prefs.keys).to_string())
            .collect();
        let active_binding = tool_binding(self.tool, &self.prefs.keys).to_string();

        let area = egui::Area::new(egui::Id::new(("pinsight-toolbar", self.monitor.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    // Follow the session theme: the toolbar card is light in
                    // light mode and dark in dark, matching the rest of the app.
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.stroke))
                    .corner_radius(14)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(90),
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 8.0);
                        // A compact fixed-width two-row bar. One long wrapping
                        // row stretched across the whole screen and mixed 28 px
                        // icon buttons, 18 px swatches, a slider and text pills
                        // at wildly different sizes — visually noisy, with dead
                        // space in the middle. Groups now read left to right:
                        // tools | colours | stroke + history  /  hint | actions.
                        // 790 px is what the row needs at the 9 pt baseline
                        // (30 px tool buttons, 24 px swatches); scale it with
                        // the text so 16 pt never clips the action pills, but
                        // never wider than the screen itself.
                        let bar_w = (790.0 * (ui::body_size(ui) / 13.5).clamp(1.0, 1.45))
                            .min(screen.width() - 24.0)
                            .max(480.0);
                        ui.set_width(bar_w);

                        // ---- row 1: editing tools --------------------------
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(3.0, 0.0);
                            for (i, tool) in Tool::ALL.iter().enumerate() {
                                let tool = *tool;
                                let selected = self.tool == tool;
                                let binding = if bindings[i].is_empty() {
                                    "—"
                                } else {
                                    bindings[i].as_str()
                                };
                                let label = format!("{} ({})", tool_label(tool, t), binding);
                                if ui::icon_button(ui, &p, tool_icon(tool), selected, &label)
                                    .clicked()
                                {
                                    self.tool = tool;
                                }
                            }

                            vertical_separator(ui, &p);

                            for (color, label) in [
                                ([255u8, 255, 255, 255], t.col_white),
                                ([255, 84, 96, 255], t.col_red),
                                ([255, 190, 60, 255], t.col_amber),
                                ([60, 214, 140, 255], t.col_green),
                                ([92, 156, 255, 255], t.col_blue),
                            ] {
                                if color_swatch(ui, &p, color, self.color == color, label) {
                                    self.color = color;
                                }
                            }

                            vertical_separator(ui, &p);

                            // The slider follows the session theme like every
                            // other control on the bar; fixed sizing keeps the
                            // row compact.
                            ui.add_sized(
                                egui::vec2(64.0, 20.0),
                                egui::Slider::new(&mut self.width, 1.0..=14.0).show_value(false),
                            )
                            .on_hover_text(t.ov_width);
                            ui.label(
                                egui::RichText::new((self.width.round() as u8).to_string())
                                    .size(ui::scaled(ui, 11.0))
                                    .color(p.text_weak),
                            );

                            vertical_separator(ui, &p);

                            if ui::icon_button_enabled(
                                ui,
                                &p,
                                Icon::Undo,
                                false,
                                t.ov_undo,
                                self.history.can_undo(),
                            )
                            .clicked()
                            {
                                self.undo();
                            }
                            if ui::icon_button_enabled(
                                ui,
                                &p,
                                Icon::Redo,
                                false,
                                t.ov_redo,
                                self.history.can_redo(),
                            )
                            .clicked()
                            {
                                self.redo();
                            }
                            if ui::icon_button(ui, &p, Icon::Trash, false, t.ov_clear).clicked()
                                && !self.annotations.is_empty()
                            {
                                self.history
                                    .record_layers(&self.annotations, &self.layers, None);
                                self.annotations.clear();
                                self.layers.clear();
                            }

                            vertical_separator(ui, &p);

                            // Toggle the whole-image "Adjustments" panel.
                            if ui::icon_button(
                                ui,
                                &p,
                                Icon::Image,
                                self.filter_panel_open,
                                t.f_adjust,
                            )
                            .clicked()
                            {
                                self.filter_panel_open = !self.filter_panel_open;
                            }
                            // Toggle the annotation-layer panel.
                            if ui::icon_button(
                                ui,
                                &p,
                                Icon::Layers,
                                self.layers_open,
                                t.layers_title,
                            )
                            .clicked()
                            {
                                self.layers_open = !self.layers_open;
                            }
                        });

                        // ---- row 2: active tool + actions ------------------
                        ui.horizontal(|ui| {
                            // The top-centre hint already explains the capture
                            // flow; repeating it here would only crowd the
                            // action pills. Show the active tool instead.
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({})",
                                    tool_label(self.tool, t),
                                    active_binding
                                ))
                                .size(ui::scaled(ui, 11.0))
                                .color(p.text_weak),
                            );
                            // right_to_left: the first button added lands on
                            // the right, so the primary action stays at the
                            // far right as in every desktop dialog.
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);
                                    if self.intent == Intent::LongShot
                                        || self.intent == Intent::Record
                                    {
                                        let label = if self.intent == Intent::LongShot {
                                            t.ov_start_long
                                        } else {
                                            t.ov_start_record
                                        };
                                        let icon = if self.intent == Intent::LongShot {
                                            Icon::Scroll
                                        } else {
                                            Icon::Record
                                        };
                                        if pill_button(ui, &p, label, Some(icon), true).clicked() {
                                            action = Some(OverlayAction::Start);
                                        }
                                        if pill_button(ui, &p, t.ov_cancel, None, false).clicked() {
                                            action = Some(OverlayAction::Cancel);
                                        }
                                        // Manual long-shot: PinSight does not
                                        // scroll, the user rolls the wheel and
                                        // decides how far to go.
                                        if self.intent == Intent::LongShot
                                            && pill_button(
                                                ui,
                                                &p,
                                                t.ov_start_long_manual,
                                                None,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            action = Some(OverlayAction::StartManual);
                                        }
                                    } else {
                                        // Right-to-left row: the first pill added
                                        // lands at the far right. Adding in the
                                        // reverse of PRIMARY_ACTIONS makes the
                                        // on-screen order match the home Action
                                        // Bar exactly (same labels, icons, order).
                                        // Labels come from ui::action_spec so the
                                        // two surfaces cannot drift.
                                        let ocr_ok = self.ocr_available;
                                        let translate_ok =
                                            ocr_ok && self.prefs.translate.is_configured();
                                        let ai_reason = match self.prefs.ai.blocked_reason() {
                                            None => t.ov_ai_hint,
                                            Some("off") => t.dis_ai_off,
                                            Some("key") => t.dis_ai_key,
                                            Some(_) => t.dis_ai_config,
                                        };
                                        // One label/icon source for the actions shared
                                        // with the home result bar (P0: Action Bar unity).
                                        let (copy_icon, copy_label) =
                                            ui::action_spec(ui::Action::Copy, t);
                                        let (pin_icon, pin_label) =
                                            ui::action_spec(ui::Action::Pin, t);
                                        let (save_icon, save_label) =
                                            ui::action_spec(ui::Action::Save, t);
                                        let (ocr_icon, ocr_label) =
                                            ui::action_spec(ui::Action::Ocr, t);
                                        let (tr_icon, tr_label) =
                                            ui::action_spec(ui::Action::Translate, t);
                                        let (ai_icon, ai_label) =
                                            ui::action_spec(ui::Action::Ai, t);
                                        let (_, upload_label) =
                                            ui::action_spec(ui::Action::Upload, t);
                                        // QR is the overlay-only "More" action;
                                        // it sits at the far left of the row.
                                        if pill_button(ui, &p, t.ov_qr, Some(Icon::Qr), false)
                                            .on_hover_text(t.ov_qr_hint)
                                            .clicked()
                                        {
                                            self.start_qr();
                                        }
                                        if pill_button_enabled(
                                            ui,
                                            &p,
                                            upload_label,
                                            None,
                                            false,
                                            self.prefs.upload_enabled,
                                            if self.prefs.upload_enabled {
                                                ""
                                            } else {
                                                t.dis_upload
                                            },
                                        )
                                        .clicked()
                                        {
                                            action = Some(OverlayAction::Upload);
                                        }
                                        if pill_button_enabled(
                                            ui,
                                            &p,
                                            ai_label,
                                            Some(ai_icon),
                                            false,
                                            self.prefs.ai.is_configured(),
                                            ai_reason,
                                        )
                                        .clicked()
                                        {
                                            self.start_ai();
                                        }
                                        if pill_button_enabled(
                                            ui,
                                            &p,
                                            tr_label,
                                            Some(tr_icon),
                                            false,
                                            translate_ok,
                                            if translate_ok {
                                                t.ov_translate_hint
                                            } else if !ocr_ok {
                                                t.dis_ocr
                                            } else {
                                                t.dis_translate
                                            },
                                        )
                                        .clicked()
                                        {
                                            self.start_translate_flow();
                                        }
                                        if pill_button_enabled(
                                            ui,
                                            &p,
                                            ocr_label,
                                            Some(ocr_icon),
                                            false,
                                            ocr_ok,
                                            if ocr_ok { t.ov_ocr_hint } else { t.dis_ocr },
                                        )
                                        .clicked()
                                        {
                                            self.start_ocr();
                                        }
                                        if pill_button(ui, &p, pin_label, Some(pin_icon), false)
                                            .clicked()
                                        {
                                            action = Some(OverlayAction::Pin);
                                        }
                                        if pill_button(ui, &p, save_label, Some(save_icon), false)
                                            .clicked()
                                        {
                                            action = Some(OverlayAction::Save);
                                        }
                                        if pill_button(ui, &p, t.ov_cancel, None, false).clicked() {
                                            action = Some(OverlayAction::Cancel);
                                        }
                                        if pill_button(ui, &p, copy_label, Some(copy_icon), true)
                                            .clicked()
                                        {
                                            action = Some(OverlayAction::Copy);
                                        }
                                    }
                                },
                            );
                        });
                    });
            });
        self.toolbar_size = Some(area.response.rect.size());

        if action == Some(OverlayAction::Cancel) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            return Some(OverlayAction::Cancel);
        }
        action
    }

    fn finish(&mut self, action: OverlayAction) -> OverlayOutcome {
        if action == OverlayAction::Cancel {
            return OverlayOutcome::Cancel;
        }
        let crop = self
            .selection
            .unwrap_or_else(|| {
                ImgRect::from_min_size(
                    0.0,
                    0.0,
                    self.image.width() as f32,
                    self.image.height() as f32,
                )
            })
            .clamped(self.image.width(), self.image.height());
        if crop.w < 2.0 || crop.h < 2.0 {
            return OverlayOutcome::Cancel;
        }

        if action == OverlayAction::Start || action == OverlayAction::StartManual {
            return match self.intent {
                Intent::LongShot => OverlayOutcome::StartLongShot {
                    monitor_id: self.monitor.id,
                    region: crop,
                    manual: action == OverlayAction::StartManual,
                },
                _ => OverlayOutcome::StartRecording {
                    monitor_id: self.monitor.id,
                    region: crop,
                },
            };
        }

        let mut image =
            annotate::rasterize_layers(&self.image, crop, &self.annotations, &self.layers);
        // Freeform selection: everything outside the polygon becomes
        // transparent, annotations included.
        if let Some(pts) = &self.lasso {
            if pts.len() >= 3 {
                apply_lasso_mask(&mut image, pts, crop.x, crop.y);
            }
        }
        OverlayOutcome::Image { action, image }
    }

    /// Crop the current selection (or the whole image) into a fresh, small
    /// copy a detector thread can own, together with the region it came from.
    /// Shared by OCR and QR scanning.
    fn scan_crop(&self) -> Option<(RgbaImage, ImgRect)> {
        let (x, y, w, h) = match self.selection {
            Some(sel) => {
                let c = sel.clamped(self.image.width(), self.image.height());
                (c.x, c.y, c.w, c.h)
            }
            None => (
                0.0,
                0.0,
                self.image.width() as f32,
                self.image.height() as f32,
            ),
        };
        let x = x.round().max(0.0) as u32;
        let y = y.round().max(0.0) as u32;
        let w = w.round().max(1.0) as u32;
        let h = h.round().max(1.0) as u32;
        let w = w.min(self.image.width().saturating_sub(x));
        let h = h.min(self.image.height().saturating_sub(y));
        if w == 0 || h == 0 {
            return None;
        }
        let crop = image::imageops::crop_imm(&self.image, x, y, w, h).to_image();
        Some((
            crop,
            ImgRect::from_min_size(x as f32, y as f32, w as f32, h as f32),
        ))
    }

    /// Public entry point for "open this capture and immediately extract text":
    /// the home Action Bar's OCR button lands here, so the panel is already
    /// scanning when the editor opens instead of making the user click again.
    pub fn request_ocr(&mut self) {
        self.start_ocr();
    }

    /// Same, for "open this capture and translate it": runs OCR first and
    /// chains the translation as soon as the recognition settles.
    pub fn request_translate(&mut self) {
        self.start_translate_flow();
    }

    /// Same, for "open this capture and ask the vision model about it".
    pub fn request_ai(&mut self) {
        self.start_ai();
    }

    /// Kick off text recognition on the current selection (or the whole image
    /// when nothing is selected). The work runs on a worker thread so the GUI
    /// never blocks; [`CaptureSession::poll_ocr`] collects the result.
    fn start_ocr(&mut self) {
        // A job is already in flight — ignore the extra click.
        if self.ocr_rx.is_some() {
            return;
        }
        let Some((crop, rect)) = self.scan_crop() else {
            return;
        };
        self.ocr_rect = Some(rect);
        self.ocr_words = None;
        self.ocr_open = true;
        // A fresh scan must not keep showing the previous text's translation,
        // and an in-flight translation must not write back over the new result.
        self.ocr_translation = None;
        self.ocr_tr_rx = None;
        // Only one results panel is shown at a time: both anchor to the same
        // spot on the selection and would otherwise sit exactly on top of each
        // other. The other panel's data is kept, just hidden.
        self.qr_open = false;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = crate::ocr::recognize(crop).map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
        self.ocr_rx = Some(rx);
    }

    /// Look for QR codes in the selection on a worker thread. Decoding is pure
    /// CPU and can take a moment on a full-screen frame, so it must not run on
    /// the GUI thread; [`CaptureSession::poll_qr`] collects the payloads.
    fn start_qr(&mut self) {
        if self.qr_rx.is_some() {
            return;
        }
        let Some((crop, rect)) = self.scan_crop() else {
            return;
        };
        self.qr_rect = Some(rect);
        self.qr_result = None;
        self.qr_open = true;
        // See start_ocr: the two panels share an anchor, so show one at a time.
        self.ocr_open = false;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = crate::qr::recognize(&crop);
            let _ = tx.send(Ok(res));
        });
        self.qr_rx = Some(rx);
    }

    fn poll_qr(&mut self) {
        let Some(rx) = self.qr_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.qr_result = Some(result);
                self.qr_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.qr_result = Some(Err("QR scan thread crashed".to_string()));
                self.qr_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Move a finished OCR job's result out of the channel into
    /// [`CaptureSession::ocr_words`], or surface a crash as an error.
    fn poll_ocr(&mut self) {
        let Some(rx) = self.ocr_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                let ok = result.is_ok();
                self.ocr_words = Some(result);
                // A fresh recognition resets the edit buffer and the export
                // confirmation so the panel always reflects the newest text.
                self.ocr_edit = None;
                self.ocr_exported = None;
                self.ocr_rx = None;
                if self.pending_translate && ok {
                    self.pending_translate = false;
                    self.start_translate();
                } else {
                    self.pending_translate = false;
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.ocr_words = Some(Err("OCR thread crashed".to_string()));
                self.ocr_rx = None;
                // Drop the queued translate intent together with the OCR job
                // it belonged to; a later successful OCR must not fire it.
                self.pending_translate = false;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// The toolbars' Translate action: run OCR first when there is no text
    /// yet, so "extract and translate" is one click instead of a dead button.
    /// When OCR is already settled this behaves exactly like `start_translate`.
    fn start_translate_flow(&mut self) {
        match self.ocr_words.as_ref() {
            Some(Ok(_)) => self.start_translate(),
            Some(Err(_)) => self.start_ocr(),
            None => {
                if self.ocr_rx.is_none() {
                    self.start_ocr();
                }
                // The panel's Translate button picks the text up as soon as
                // OCR settles; leaving the panel open is the visible feedback.
                self.pending_translate = true;
            }
        }
    }

    /// Translate the OCR result with the configured provider. Requires a
    /// settled OCR text; the network runs on a worker thread and
    /// [`CaptureSession::poll_translate`] collects the answer.
    fn start_translate(&mut self) {
        // One job at a time.
        if self.ocr_tr_rx.is_some() {
            return;
        }
        let Some(Ok(words)) = self.ocr_words.as_ref() else {
            return;
        };
        // Translate whatever the panel is showing — the user's edit when they
        // have touched it, the raw recognition otherwise.
        let text = self
            .ocr_edit
            .clone()
            .unwrap_or_else(|| crate::ocr::words_to_text(words));
        if text.trim().is_empty() {
            return;
        }
        let prefs = self.prefs.translate.clone();
        let proxy = self.prefs.translate_proxy.clone();
        self.ocr_translation = None;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = crate::translate::translate(
                &text,
                &prefs.target,
                crate::translate::Provider::parse(&prefs.provider),
                &prefs.key,
                &prefs.endpoint,
                proxy.as_deref(),
            );
            let _ = tx.send(res);
        });
        self.ocr_tr_rx = Some(rx);
    }

    fn poll_translate(&mut self) {
        let Some(rx) = self.ocr_tr_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.ocr_translation = Some(result);
                self.ocr_tr_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.ocr_translation = Some(Err("translation thread crashed".to_string()));
                self.ocr_tr_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Kick off a vision-model analysis of the selection (or the whole image).
    /// The request runs on a worker thread; [`CaptureSession::poll_ai`]
    /// collects the answer so the overlay never freezes while it thinks.
    fn start_ai(&mut self) {
        self.start_ai_with(None);
    }

    /// Kick off an analysis with an optional instruction of its own (the
    /// panel's follow-up field). `None` = the configured / default prompt.
    fn start_ai_with(&mut self, question: Option<String>) {
        // One job at a time.
        if self.ai_rx.is_some() {
            return;
        }
        if !self.prefs.ai.is_configured() {
            self.ai_answer = Some(Err("config: ai is not configured".into()));
            self.ai_open = true;
            return;
        }
        let Some((crop, _rect)) = self.scan_crop() else {
            return;
        };
        self.ai_answer = None;
        self.ai_open = true;
        let question = question
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty());
        self.ai_question = Some(match &question {
            Some(q) => q.clone(),
            None => self.prefs.ai.effective_prompt().to_string(),
        });
        // Same anchor as the OCR / QR panels: show one at a time.
        self.ocr_open = false;
        self.qr_open = false;
        let prefs = self.prefs.ai.clone();
        let proxy = self.prefs.ai_proxy.clone();
        // Offline OCR text is cheap extra context when the engine is available
        // and the user asked for it. It runs on the worker thread too: a
        // full-screen recognition takes long enough to be visible as a stall.
        let want_ocr = prefs.include_ocr && self.ocr_available;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let ocr_text = if want_ocr {
                crate::ocr::recognize(crop.clone())
                    .map(|words| crate::ocr::words_to_text(&words))
                    .ok()
                    .filter(|t| !t.trim().is_empty())
            } else {
                None
            };
            let prompt = match &question {
                Some(q) => q.clone(),
                None => prefs.effective_prompt().to_string(),
            };
            let req = crate::ai::AiRequest {
                base_url: &prefs.base_url,
                api_key: &prefs.api_key,
                model: &prefs.model,
                prompt: &prompt,
                max_tokens: prefs.max_tokens,
                timeout_secs: prefs.timeout_secs,
                max_side: prefs.max_side,
                ocr_text: ocr_text.as_deref(),
                proxy: proxy.as_deref(),
                provider: prefs.protocol(),
            };
            let res = crate::ai::analyze(&crop, &req);
            let _ = tx.send(res);
        });
        self.ai_rx = Some(rx);
    }

    fn poll_ai(&mut self) {
        let Some(rx) = self.ai_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.ai_answer = Some(result);
                self.ai_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.ai_answer = Some(Err("network: ai thread crashed".into()));
                self.ai_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Floating panel that shows the model's answer (or a spinner / error) with
    /// copy and retry. Mirrors the OCR panel's styling.
    fn show_ai_panel(&mut self, ui: &mut egui::Ui, screen: egui::Rect, scale: f32) {
        if !self.ai_open {
            return;
        }
        let p = self.palette;
        let t = self.tr;
        let width = 360.0_f32;
        // Anchor above the selection, like the OCR panel, and clamp on screen.
        let anchor = match self.selection {
            Some(r) => {
                let rs = image_to_screen(r, screen, scale);
                egui::pos2(rs.left(), (rs.top() - 12.0).max(screen.top() + 8.0))
            }
            None => screen.center(),
        };
        let pos = egui::pos2(
            anchor.x.clamp(
                screen.left() + 8.0,
                (screen.right() - width - 8.0).max(screen.left() + 8.0),
            ),
            anchor.y.clamp(
                screen.top() + 8.0,
                (screen.bottom() - 260.0).max(screen.top() + 8.0),
            ),
        );

        let running = self.ai_rx.is_some();
        let answer = self.ai_answer.clone();
        let question = self.ai_question.clone();
        let model = self.prefs.ai.model.clone();
        let mut retry = false;
        let mut asked: Option<String> = None;
        egui::Area::new(egui::Id::new(("pinsight-ai", self.monitor.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.stroke))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(90),
                    })
                    .show(ui, |ui| {
                        ui.set_min_width(width);
                        ui.set_max_width(width);
                        ui.horizontal(|ui| {
                            ui.heading(t.ov_ai_title);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button(t.ov_ai_close).clicked() {
                                        self.ai_open = false;
                                    }
                                },
                            );
                        });
                        // Which model answered — a Claude / Gemini / GPT answer
                        // is not interchangeable, and the user asked for that.
                        if !model.trim().is_empty() {
                            ui.label(
                                egui::RichText::new(t.ov_ai_model.replace("{model}", model.trim()))
                                    .size(ui::scaled(ui, 11.0))
                                    .color(p.text_weak),
                            );
                        }
                        // The instruction that produced this answer, so a
                        // follow-up visibly replaces the question above it.
                        if let Some(q) = question.as_deref() {
                            let short: String = q.chars().take(120).collect();
                            ui.label(
                                egui::RichText::new(format!("› {short}"))
                                    .size(ui::scaled(ui, 11.5))
                                    .color(p.text_weak),
                            );
                        }
                        ui.separator();
                        match (&answer, running) {
                            (_, true) => {
                                ui.label(t.ov_ai_running);
                            }
                            (Some(Ok(text)), false) => {
                                egui::ScrollArea::vertical()
                                    .id_salt("pinsight-ai-answer")
                                    .max_height(240.0)
                                    .show(ui, |ui| {
                                        ui.label(text.as_str());
                                    });
                                ui.separator();
                                ui.horizontal(|ui| {
                                    if ui.button(t.ov_ai_copy).clicked() {
                                        let _ = crate::clipboard::copy_text(text);
                                    }
                                    if ui.button(t.ov_ai_retry).clicked() {
                                        retry = true;
                                    }
                                });
                            }
                            (Some(Err(e)), false) => {
                                // A provider's error body can be a long JSON
                                // blob; scroll it instead of letting it push
                                // the retry button and the follow-up field off
                                // the panel.
                                egui::ScrollArea::vertical()
                                    .id_salt("pinsight-ai-error")
                                    .max_height(120.0)
                                    .show(ui, |ui| {
                                        ui.colored_label(p.danger, crate::ai::ai_error_text(e, t));
                                    });
                                ui.separator();
                                if ui.button(t.ov_ai_retry).clicked() {
                                    retry = true;
                                }
                            }
                            (None, false) => {
                                ui.label(t.ov_ai_running);
                            }
                        }
                        // Follow-up: the answer above is discarded and the
                        // question takes the place of the configured prompt, so
                        // "what is the error?" can be asked about the same crop
                        // without leaving the panel.
                        ui.separator();
                        ui.label(
                            egui::RichText::new(t.ov_ai_ask)
                                .size(ui::scaled(ui, 11.0))
                                .color(p.text_weak),
                        );
                        let input = ui.add(
                            egui::TextEdit::singleline(&mut self.ai_follow)
                                .desired_width(f32::INFINITY)
                                .hint_text(t.ov_ai_ask_hint)
                                .interactive(!running),
                        );
                        let submitted =
                            input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let ready = !self.ai_follow.trim().is_empty() && !running;
                        if (submitted && ready)
                            || ui
                                .add_enabled(ready, egui::Button::new(t.ov_ai_send))
                                .clicked()
                        {
                            asked = Some(self.ai_follow.trim().to_string());
                        }
                    });
            });
        if let Some(q) = asked {
            self.ai_follow.clear();
            self.ai_answer = None;
            self.start_ai_with(Some(q));
        } else if retry {
            self.ai_answer = None;
            self.start_ai();
        }
    }

    /// Floating panel that shows the recognised text (or an error / spinner)
    /// and offers "Copy text". Drawn as an `Area` so it matches the toolbar's
    /// glass styling rather than a heavy OS window.
    fn show_ocr_panel(&mut self, ui: &mut egui::Ui, screen: egui::Rect, scale: f32) {
        if !self.ocr_open {
            return;
        }
        let p = self.palette;
        let t = self.tr;
        let width = 320.0_f32;
        let anchor = match self.ocr_rect {
            Some(r) => {
                let rs = image_to_screen(r, screen, scale);
                egui::pos2(rs.left(), (rs.top() - 12.0).max(screen.top() + 8.0))
            }
            None => screen.center(),
        };
        let pos = egui::pos2(
            anchor.x.clamp(
                screen.left() + 8.0,
                (screen.right() - width - 8.0).max(screen.left() + 8.0),
            ),
            anchor.y.clamp(
                screen.top() + 8.0,
                (screen.bottom() - 220.0).max(screen.top() + 8.0),
            ),
        );

        // Snapshot the result out of `self` so the buttons below can mutate
        // `self` without fighting the borrow held by the `match`.
        let (running, words_opt, err_opt, count) = match &self.ocr_words {
            None => (true, None, None, 0),
            Some(Err(e)) => (false, None, Some(e.clone()), 0),
            Some(Ok(w)) => (false, Some(crate::ocr::words_to_text(w)), None, w.len()),
        };

        egui::Area::new(egui::Id::new(("pinsight-ocr", self.monitor.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.stroke))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(90),
                    })
                    .show(ui, |ui| {
                        ui.set_min_width(width);
                        ui.set_max_width(width);
                        ui.horizontal(|ui| {
                            ui.heading(t.ov_ocr_title);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button(t.ov_ocr_close).clicked() {
                                        self.ocr_open = false;
                                    }
                                },
                            );
                        });
                        ui.separator();
                        if running {
                            ui.label(t.ov_ocr_running);
                        } else if let Some(e) = err_opt {
                            ui.colored_label(egui::Color32::from_rgb(255, 120, 120), e);
                            ui.separator();
                            if ui.button(t.ov_ocr_close).clicked() {
                                self.ocr_open = false;
                            }
                        } else if let Some(recognised) = words_opt {
                            if recognised.is_empty() {
                                ui.label(t.ov_ocr_empty);
                            } else {
                                ui.label(format!("{} {}", count, t.ov_ocr_words));
                                ui.separator();
                                // Editable buffer, seeded from the recognition:
                                // copy / translate / export all operate on what
                                // is actually on screen, so a mis-recognised
                                // word can be fixed before it leaves the panel.
                                let buf = self.ocr_edit.get_or_insert_with(|| recognised.clone());
                                let before_edit = buf.clone();
                                egui::ScrollArea::vertical()
                                    .max_height(220.0)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::TextEdit::multiline(buf)
                                                .font(egui::TextStyle::Monospace)
                                                .desired_width(f32::INFINITY),
                                        );
                                    });
                                // Editing the recognised text invalidates any
                                // translation produced from the old text. Clear
                                // it so the panel never shows a stale result
                                // under freshly edited source text.
                                if self.ocr_edit.as_deref() != Some(before_edit.as_str()) {
                                    self.ocr_translation = None;
                                    self.ocr_tr_rx = None;
                                }
                                ui.separator();
                                // Snapshot for the actions: owned String, so
                                // the mutable borrow of the buffer is over and
                                // the buttons can call `&mut self` freely.
                                let edited =
                                    self.ocr_edit.clone().unwrap_or_else(|| recognised.clone());
                                ui.horizontal(|ui| {
                                    let translating = self.ocr_tr_rx.is_some();
                                    if ui
                                        .add_enabled(
                                            !translating,
                                            egui::Button::new(t.ov_translate),
                                        )
                                        .clicked()
                                    {
                                        self.start_translate();
                                    }
                                    if ui.button(t.ov_ocr_copy).clicked() {
                                        let _ = crate::clipboard::copy_text(&edited);
                                    }
                                    if ui.button(t.ov_ocr_export).clicked() {
                                        self.ocr_exported = crate::ocr_text::export_text(
                                            &self.prefs.ocr_export_dir,
                                            &edited,
                                        )
                                        .ok();
                                    }
                                });
                                if let Some(path) = &self.ocr_exported {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} {}",
                                            t.ov_ocr_exported,
                                            path.display()
                                        ))
                                        .size(ui::scaled(ui, 11.0))
                                        .color(p.text_weak),
                                    );
                                }
                                // Translated output (once a run settles).
                                if self.ocr_tr_rx.is_some() {
                                    ui.label(t.ov_tr_running);
                                } else if let Some(res) = &self.ocr_translation {
                                    ui.separator();
                                    match res {
                                        Ok(tr) => {
                                            egui::ScrollArea::vertical()
                                                .id_salt("pinsight-ocr-tr")
                                                .max_height(160.0)
                                                .show(ui, |ui| {
                                                    ui.monospace(tr.as_str());
                                                });
                                            if ui.button(t.ov_ocr_copy).clicked() {
                                                let _ = crate::clipboard::copy_text(tr);
                                            }
                                        }
                                        Err(e) => {
                                            ui.colored_label(
                                                egui::Color32::from_rgb(255, 120, 120),
                                                translate_error_text(e, t),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    });
            });
    }

    /// Floating panel that shows decoded QR payloads (or an error / spinner)
    /// and offers "Copy" for each, plus "Open link" when a payload looks like a
    /// URL. Drawn as an `Area` so it matches the toolbar's glass styling.
    fn show_qr_panel(&mut self, ui: &mut egui::Ui, screen: egui::Rect, scale: f32) {
        if !self.qr_open {
            return;
        }
        let p = self.palette;
        let t = self.tr;
        let width = 320.0_f32;
        let anchor = match self.qr_rect {
            Some(r) => {
                let rs = image_to_screen(r, screen, scale);
                egui::pos2(rs.left(), (rs.top() - 12.0).max(screen.top() + 8.0))
            }
            None => screen.center(),
        };
        let pos = egui::pos2(
            anchor.x.clamp(
                screen.left() + 8.0,
                (screen.right() - width - 8.0).max(screen.left() + 8.0),
            ),
            anchor.y.clamp(
                screen.top() + 8.0,
                (screen.bottom() - 240.0).max(screen.top() + 8.0),
            ),
        );

        // Snapshot the result out of `self` so the buttons below can close the
        // panel without fighting the borrow held by the `match`.
        let (running, err_opt, payloads) = match &self.qr_result {
            None => (true, None, Vec::new()),
            Some(Err(e)) => (false, Some(e.clone()), Vec::new()),
            Some(Ok(v)) => (false, None, v.clone()),
        };

        egui::Area::new(egui::Id::new(("pinsight-qr", self.monitor.id)))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.card)
                    .stroke(egui::Stroke::new(1.0, p.stroke))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(90),
                    })
                    .show(ui, |ui| {
                        ui.set_min_width(width);
                        ui.set_max_width(width);
                        ui.horizontal(|ui| {
                            ui.heading(t.ov_qr_title);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button(t.ov_qr_close).clicked() {
                                        self.qr_open = false;
                                    }
                                },
                            );
                        });
                        ui.separator();
                        if running {
                            ui.label(t.ov_qr_running);
                        } else if let Some(e) = err_opt {
                            ui.colored_label(egui::Color32::from_rgb(255, 120, 120), e);
                            ui.separator();
                            if ui.button(t.ov_qr_close).clicked() {
                                self.qr_open = false;
                            }
                        } else if payloads.is_empty() {
                            ui.label(t.ov_qr_empty);
                        } else {
                            ui.label(format!("{} {}", payloads.len(), t.ov_qr_count));
                            ui.separator();
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    for payload in &payloads {
                                        ui.group(|ui| {
                                            ui.set_min_width(width - 50.0);
                                            ui.monospace(payload.as_str());
                                            ui.separator();
                                            ui.horizontal(|ui| {
                                                if ui.button(t.ov_qr_copy).clicked() {
                                                    let _ = crate::clipboard::copy_text(payload);
                                                }
                                                let trimmed = payload.trim_start();
                                                let is_link = trimmed.starts_with("http://")
                                                    || trimmed.starts_with("https://");
                                                if is_link && ui.button(t.ov_qr_open).clicked() {
                                                    crate::util::open_url(trimmed);
                                                }
                                            });
                                        });
                                        ui.add_space(6.0);
                                    }
                                });
                        }
                    });
            });
    }
}

/// Map a configured click action onto the overlay's own action, if any.
fn click_action(action: crate::config::ClickAction) -> Option<OverlayAction> {
    use crate::config::ClickAction;
    match action {
        ClickAction::Copy => Some(OverlayAction::Copy),
        ClickAction::Pin => Some(OverlayAction::Pin),
        ClickAction::Save => Some(OverlayAction::Save),
        ClickAction::Nothing => None,
    }
}

fn filter_label(f: crate::filters::Filter, t: &Strings) -> &'static str {
    use crate::filters::Filter;
    match f {
        Filter::Rotate90Cw => t.f_rotate90,
        Filter::Rotate90Ccw => t.f_rotate270,
        Filter::Rotate180 => t.f_rotate180,
        Filter::FlipHorizontal => t.f_fliph,
        Filter::FlipVertical => t.f_flipv,
        Filter::Grayscale => t.f_gray,
        Filter::Invert => t.f_invert,
        Filter::Blur(_) => t.f_blur,
        Filter::Emboss => t.f_emboss,
        Filter::Rotate(_) => t.f_rotate180, // not shown in the fixed panel
    }
}

fn tool_label(tool: Tool, t: &Strings) -> &'static str {
    match tool {
        Tool::Select => t.tool_select,
        Tool::Rect => t.tool_rect,
        Tool::Ellipse => t.tool_ellipse,
        Tool::Arrow => t.tool_arrow,
        Tool::Line => t.tool_line,
        Tool::Pen => t.tool_pen,
        Tool::Highlight => t.tool_highlight,
        Tool::Mosaic => t.tool_mosaic,
        Tool::Numbered => t.tool_numbered,
        Tool::Text => t.tool_text,
        Tool::Measure => t.tool_measure,
        Tool::Lasso => t.tool_lasso,
    }
}

fn tool_icon(tool: Tool) -> Icon {
    match tool {
        Tool::Select => Icon::Cursor,
        Tool::Rect => Icon::Square,
        Tool::Ellipse => Icon::Circle,
        Tool::Arrow => Icon::ArrowUpRight,
        Tool::Line => Icon::Line,
        Tool::Pen => Icon::Pencil,
        Tool::Highlight => Icon::Marker,
        Tool::Mosaic => Icon::Mosaic,
        Tool::Numbered => Icon::Numbered,
        Tool::Text => Icon::Type,
        Tool::Measure => Icon::Ruler,
        Tool::Lasso => Icon::Lasso,
    }
}

/// Turn a tagged translate error (`TAG: detail`) into a localised message.
/// The detail is kept so a network failure still shows the underlying cause.
fn translate_error_text(error: &str, t: &Strings) -> String {
    let (tag, detail) = error.split_once(':').unwrap_or((error, ""));
    let detail = detail.trim();
    let message = match tag.trim() {
        crate::translate::ERR_EMPTY => t.ov_tr_err_empty,
        crate::translate::ERR_KEY => t.ov_tr_err_key,
        crate::translate::ERR_URL => t.ov_tr_err_url,
        crate::translate::ERR_NETWORK => t.ov_tr_err_network,
        crate::translate::ERR_RESPONSE => t.ov_tr_err_response,
        _ => return error.to_string(),
    };
    if detail.is_empty() {
        message.to_string()
    } else {
        format!("{message} ({detail})")
    }
}

/// The shortcut actually configured for a tool. Settings let users rebind
/// these, so the toolbar must not keep printing the built-in defaults.
fn tool_binding(tool: Tool, keys: &crate::config::AppKeys) -> &str {
    match tool {
        Tool::Select => &keys.tool_select,
        Tool::Rect => &keys.tool_rect,
        Tool::Ellipse => &keys.tool_ellipse,
        Tool::Arrow => &keys.tool_arrow,
        Tool::Line => &keys.tool_line,
        Tool::Pen => &keys.tool_pen,
        Tool::Highlight => &keys.tool_highlight,
        Tool::Mosaic => &keys.tool_mosaic,
        Tool::Numbered => &keys.tool_numbered,
        Tool::Text => &keys.tool_text,
        Tool::Measure => &keys.tool_measure,
        Tool::Lasso => &keys.tool_lasso,
    }
}

fn vertical_separator(ui: &mut egui::Ui, p: &Palette) {
    ui.add_space(4.0);
    let h = (ui::body_size(ui) * 1.5).max(20.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, h), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.5, p.stroke);
    ui.add_space(4.0);
}

fn color_swatch(
    ui: &mut egui::Ui,
    p: &Palette,
    color: [u8; 4],
    selected: bool,
    label: &str,
) -> bool {
    // 24 px target (the chip itself stays 18 px): 18 px is under the 24 px
    // minimum for a reliable click, and on a dense bar the palette is where
    // misclicks hurt most.
    let (hit, response) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    let rect = egui::Rect::from_center_size(hit.center(), egui::vec2(18.0, 18.0));
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::RadioButton, true, selected, label)
    });
    let c = annotate::color32(color);
    ui.painter().rect_filled(rect, 5.0, c);
    if selected {
        // Two rings so the marker stays legible on both white and dark swatches.
        ui.painter().rect_stroke(
            rect.expand(3.5),
            7.0,
            egui::Stroke::new(1.0, egui::Color32::from_black_alpha(120)),
            egui::StrokeKind::Outside,
        );
        ui.painter().rect_stroke(
            rect.expand(2.0),
            6.0,
            egui::Stroke::new(1.5, egui::Color32::WHITE),
            egui::StrokeKind::Outside,
        );
    } else if response.hovered() {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            6.0,
            egui::Stroke::new(1.0, p.text_weak),
            egui::StrokeKind::Outside,
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            hit,
            8.0,
            egui::Stroke::new(1.5, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    response.clicked()
}

fn pill_button(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    icon: Option<Icon>,
    primary: bool,
) -> egui::Response {
    pill_button_enabled(ui, p, label, icon, primary, true, "")
}

/// Pill button with an explicit enabled state: a disabled one dims, drops the
/// pointing cursor and explains itself on hover.
#[allow(clippy::too_many_arguments)]
fn pill_button_enabled(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    icon: Option<Icon>,
    primary: bool,
    enabled: bool,
    reason: &str,
) -> egui::Response {
    let font = egui::FontId::proportional(ui::scaled(ui, 12.5));
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), egui::Color32::WHITE);
    let pad = 15.0;
    let icon_w = if icon.is_some() { 17.0 } else { 0.0 };
    // 30 px is the baseline; at 16 pt the label needs the extra room.
    let height = (galley.size().y + 14.0).max(30.0);
    let size = egui::vec2(galley.size().x + pad * 2.0 + icon_w, height);
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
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
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, label));
    let hovered = response.hovered() && enabled;

    // The floating chrome now follows the session theme, so secondary actions
    // use the theme card (light in light mode, dark in dark) with theme text and
    // border — not a fixed translucent white wash that only worked on dark.
    let (fill, stroke, text) = if primary {
        (
            if hovered {
                p.accent.gamma_multiply(1.15)
            } else {
                p.accent
            },
            egui::Stroke::new(
                1.0,
                if p.dark {
                    egui::Color32::from_white_alpha(40)
                } else {
                    p.stroke
                },
            ),
            p.on_accent,
        )
    } else {
        (
            if hovered { p.card_hover } else { p.card },
            egui::Stroke::new(1.0, p.stroke),
            if enabled {
                p.text
            } else {
                theme::with_alpha(p.text_weak, 150)
            },
        )
    };
    ui.painter().rect_filled(rect, 9.0, fill);
    ui.painter()
        .rect_stroke(rect, 9.0, stroke, egui::StrokeKind::Inside);

    let mut x = rect.left() + pad;
    if let Some(icon) = icon {
        let icon_rect = egui::Rect::from_min_size(
            egui::pos2(x, rect.center().y - 7.0),
            egui::Vec2::splat(14.0),
        );
        ui::paint_icon(ui.painter(), icon_rect, icon, text, 2.0);
        x += icon_w;
    }
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, text);
    ui.painter().galley(
        egui::pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        text,
    );
    response
}

impl CaptureSession {
    /// The "pick a colour from the screen" mode: frozen desktop, crosshair,
    /// magnifier, one click to sample.
    fn show_color_pick(
        &mut self,
        ui: &mut egui::Ui,
        screen: egui::Rect,
        scale: f32,
    ) -> Option<OverlayOutcome> {
        let (image_w, image_h) = (self.image.width() as f32, self.image.height() as f32);
        let to_img = move |p: egui::Pos2| -> egui::Pos2 {
            egui::pos2(
                ((p.x - screen.min.x) / scale).clamp(0.0, image_w),
                ((p.y - screen.min.y) / scale).clamp(0.0, image_h),
            )
        };

        // A light veil tells the user the screen is frozen without hiding the
        // colours they are about to sample.
        ui.painter().rect_filled(
            screen,
            0.0,
            egui::Color32::from_rgba_unmultiplied(0, 0, 0, 48),
        );

        if let Some(cursor) = ui.input(|i| i.pointer.hover_pos()) {
            let stroke = egui::Stroke::new(1.0, self.palette.accent.gamma_multiply(0.8));
            ui.painter().line_segment(
                [
                    egui::pos2(screen.left(), cursor.y),
                    egui::pos2(screen.right(), cursor.y),
                ],
                stroke,
            );
            ui.painter().line_segment(
                [
                    egui::pos2(cursor.x, screen.top()),
                    egui::pos2(cursor.x, screen.bottom()),
                ],
                stroke,
            );
        }

        self.show_magnifier(ui, screen, scale);

        // Hint pill, top centre.
        let text = self.tr.ov_hint_pick;
        let galley = ui.painter().layout_no_wrap(
            text.to_owned(),
            egui::FontId::proportional(12.5),
            self.palette.text,
        );
        let size = galley.size() + egui::vec2(22.0, 10.0);
        let rect =
            egui::Rect::from_center_size(egui::pos2(screen.center().x, screen.top() + 26.0), size);
        ui.painter().rect_filled(rect, 9.0, self.palette.card);
        ui.painter().rect_stroke(
            rect,
            9.0,
            egui::Stroke::new(1.0, self.palette.stroke_strong),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(
            egui::pos2(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            self.palette.text,
        );

        let response = ui.interact(
            screen,
            egui::Id::new(("pinsight-pick-color", self.monitor.id)),
            egui::Sense::click(),
        );
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            return Some(OverlayOutcome::Cancel);
        }
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                let img = to_img(pos);
                let x = (img.x as u32).min(self.image.width().saturating_sub(1));
                let y = (img.y as u32).min(self.image.height().saturating_sub(1));
                let pixel = self.image.get_pixel(x, y);
                return Some(OverlayOutcome::Color([pixel[0], pixel[1], pixel[2]]));
            }
        }
        None
    }

    /// Zoomed pixel preview beside the cursor, Snipaste style: a grid of source
    /// pixels at 1:1 per cell, the sampled colour and its coordinates.
    ///
    /// The texture is rebuilt only when the cursor crosses a pixel boundary —
    /// a fresh `load_texture` per frame would churn the atlas for no visual
    /// gain, since the sampling grid is quantised to whole pixels anyway.
    fn show_magnifier(&mut self, ui: &mut egui::Ui, screen: egui::Rect, scale: f32) {
        if !self.prefs.magnifier {
            return;
        }
        let Some(cursor) = ui.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        if !screen.contains(cursor) || self.image.width() == 0 || self.image.height() == 0 {
            return;
        }
        let (image_w, image_h) = (self.image.width() as i32, self.image.height() as i32);
        let cx = (((cursor.x - screen.min.x) / scale) as i32).clamp(0, image_w - 1);
        let cy = (((cursor.y - screen.min.y) / scale) as i32).clamp(0, image_h - 1);

        // Odd cell count so the cursor sits on a whole cell.
        let cells = (self.prefs.magnifier_size.clamp(5, 31) | 1) as i32;
        let half = cells / 2;
        let cell = 11.0_f32;
        let zoom_size = cells as f32 * cell;

        if self
            .magnifier
            .as_ref()
            .map(|(mx, my, mn, _)| *mx != cx || *my != cy || *mn as i32 != cells)
            .unwrap_or(true)
        {
            let mut pixels = Vec::with_capacity((cells * cells * 4) as usize);
            for j in 0..cells {
                for i in 0..cells {
                    let px = (cx + i - half).clamp(0, image_w - 1) as u32;
                    let py = (cy + j - half).clamp(0, image_h - 1) as u32;
                    let p = self.image.get_pixel(px, py);
                    pixels.extend_from_slice(&[p[0], p[1], p[2], 255]);
                }
            }
            let color =
                egui::ColorImage::from_rgba_unmultiplied([cells as usize, cells as usize], &pixels);
            let texture =
                ui.ctx()
                    .load_texture("pinsight-magnifier", color, egui::TextureOptions::NEAREST);
            self.magnifier = Some((cx, cy, cells as u32, texture));
        }
        let Some((_, _, _, texture)) = self.magnifier.as_ref() else {
            return;
        };
        let texture_id = texture.id();

        let sample = self.image.get_pixel(cx as u32, cy as u32);
        let rgb = [sample[0], sample[1], sample[2]];
        let value = self.prefs.color_format.render(rgb);

        let info_h = 26.0;
        let pad = 6.0;
        let panel_size = egui::vec2(zoom_size + pad * 2.0, zoom_size + info_h + pad * 2.0 + 4.0);
        // Prefer below-right of the cursor, flip when that would leave the
        // screen. The offset keeps the panel clear of the crosshair centre.
        let mut origin = cursor + egui::vec2(24.0, 24.0);
        if origin.x + panel_size.x > screen.right() {
            origin.x = cursor.x - 24.0 - panel_size.x;
        }
        if origin.y + panel_size.y > screen.bottom() {
            origin.y = cursor.y - 24.0 - panel_size.y;
        }
        origin.x = origin
            .x
            .clamp(screen.left() + 2.0, screen.right() - panel_size.x - 2.0);
        origin.y = origin
            .y
            .clamp(screen.top() + 2.0, screen.bottom() - panel_size.y - 2.0);
        let panel = egui::Rect::from_min_size(origin, panel_size);

        let painter = ui.painter();
        painter.rect_filled(
            panel.translate(egui::vec2(0.0, 3.0)),
            8.0,
            egui::Color32::from_black_alpha(70),
        );
        painter.rect_filled(panel, 8.0, egui::Color32::from_rgb(0x16, 0x1A, 0x21));
        painter.rect_stroke(
            panel,
            8.0,
            egui::Stroke::new(1.0, egui::Color32::from_white_alpha(38)),
            egui::StrokeKind::Inside,
        );

        let zoom = egui::Rect::from_min_size(
            panel.min + egui::vec2(pad, pad),
            egui::vec2(zoom_size, zoom_size),
        );
        painter.image(
            texture_id,
            zoom,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );

        // Grid: a black hairline followed by a white one, so the cells stay
        // visible on both dark and light pixels (a single colour vanishes on
        // whatever it matches).
        for i in 1..cells {
            let x = zoom.left() + i as f32 * cell;
            painter.line_segment(
                [egui::pos2(x, zoom.top()), egui::pos2(x, zoom.bottom())],
                egui::Stroke::new(1.0, egui::Color32::from_black_alpha(48)),
            );
            painter.line_segment(
                [
                    egui::pos2(x + 1.0, zoom.top()),
                    egui::pos2(x + 1.0, zoom.bottom()),
                ],
                egui::Stroke::new(1.0, egui::Color32::from_white_alpha(48)),
            );
            let y = zoom.top() + i as f32 * cell;
            painter.line_segment(
                [egui::pos2(zoom.left(), y), egui::pos2(zoom.right(), y)],
                egui::Stroke::new(1.0, egui::Color32::from_black_alpha(48)),
            );
            painter.line_segment(
                [
                    egui::pos2(zoom.left(), y + 1.0),
                    egui::pos2(zoom.right(), y + 1.0),
                ],
                egui::Stroke::new(1.0, egui::Color32::from_white_alpha(48)),
            );
        }
        let center_cell = egui::Rect::from_min_size(
            zoom.min + egui::vec2(half as f32 * cell, half as f32 * cell),
            egui::vec2(cell, cell),
        );
        painter.rect_stroke(
            center_cell.expand(1.0),
            1.0,
            egui::Stroke::new(2.0, self.palette.accent),
            egui::StrokeKind::Outside,
        );

        // Colour chip + value, then the coordinates.
        let chip = egui::Rect::from_min_size(
            egui::pos2(panel.left() + pad, zoom.bottom() + pad),
            egui::vec2(18.0, 18.0),
        );
        painter.rect_filled(chip, 4.0, egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
        painter.rect_stroke(
            chip,
            4.0,
            egui::Stroke::new(1.0, egui::Color32::from_white_alpha(60)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            egui::pos2(chip.right() + 8.0, chip.center().y),
            egui::Align2::LEFT_CENTER,
            value,
            egui::FontId::monospace(11.5),
            egui::Color32::from_rgb(0xE6, 0xEA, 0xF2),
        );
        painter.text(
            egui::pos2(panel.right() - pad, chip.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("{cx}, {cy}"),
            egui::FontId::monospace(10.5),
            egui::Color32::from_white_alpha(120),
        );
    }
}

fn image_to_screen(rect: ImgRect, screen: egui::Rect, scale: f32) -> egui::Rect {
    egui::Rect::from_min_size(
        screen.min + egui::vec2(rect.x * scale, rect.y * scale),
        egui::vec2(rect.w * scale, rect.h * scale),
    )
}

/// Reference even-odd point-in-polygon test (ray casting to the right). The
/// production mask uses the scanline path below; this one exists to verify the
/// scanline result pixel-by-pixel in tests.
#[cfg(test)]
fn point_in_polygon(pts: &[egui::Pos2], x: f32, y: f32) -> bool {
    let mut inside = false;
    let n = pts.len();
    if n == 0 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (pts[i].x, pts[i].y);
        let (xj, yj) = (pts[j].x, pts[j].y);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Clear every pixel of `img` that falls outside the lasso polygon. `ox`/`oy`
/// is the crop's origin in image coordinates: the polygon lives in the full
/// screenshot's space, `img` in the crop's.
///
/// A per-pixel ray cast is O(width * height * vertices) — on a 4K frame with a
/// few thousand lasso points that is billions of operations on the GUI thread.
/// Instead intersect the polygon with each scanline once (O(height * vertices
/// log vertices)), sort the crossings and keep only the even-odd spans.
fn apply_lasso_mask(img: &mut RgbaImage, pts: &[egui::Pos2], ox: f32, oy: f32) {
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 || pts.len() < 3 {
        return;
    }
    let clear_row = |img: &mut RgbaImage, py: u32, from: u32, to: u32| {
        for px in from..to.min(w) {
            img.put_pixel(px, py, image::Rgba([0, 0, 0, 0]));
        }
    };
    // Rows the polygon never reaches are cleared in one pass without sorting.
    let min_y = pts.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let max_y = pts.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);

    let mut crossings: Vec<f32> = Vec::with_capacity(pts.len());
    for py in 0..h {
        let y = py as f32 + 0.5 + oy;
        if y < min_y || y >= max_y {
            clear_row(img, py, 0, w);
            continue;
        }
        crossings.clear();
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            let (xi, yi) = (pts[i].x, pts[i].y);
            let (xj, yj) = (pts[j].x, pts[j].y);
            if (yi > y) != (yj > y) {
                crossings.push(xi + (y - yi) * (xj - xi) / (yj - yi));
            }
            j = i;
        }
        if crossings.len() < 2 {
            clear_row(img, py, 0, w);
            continue;
        }
        crossings.sort_unstable_by(f32::total_cmp);
        // A pixel centre sits at `px + 0.5 + ox`; convert full-image span
        // bounds into crop pixel indices and clear everything between spans.
        let mut cursor = 0u32;
        for span in crossings.chunks_exact(2) {
            let start = (span[0] - ox - 0.5).ceil().max(0.0) as u32;
            let end = (span[1] - ox - 0.5).ceil().max(0.0) as u32;
            clear_row(img, py, cursor, start.min(w));
            cursor = cursor.max(end.min(w));
        }
        clear_row(img, py, cursor, w);
    }
}

fn paint_size_label(ui: &egui::Ui, p: &Palette, sel: ImgRect, sel_screen: egui::Rect) {
    let text = format!("{} × {}", sel.w.round() as u32, sel.h.round() as u32);
    let galley = ui
        .painter()
        .layout_no_wrap(text, egui::FontId::monospace(12.0), p.text);
    let pos = egui::pos2(sel_screen.left(), (sel_screen.top() - 22.0).max(4.0));
    let bg = egui::Rect::from_min_size(pos, galley.size() + egui::vec2(12.0, 6.0));
    ui.painter().rect_filled(bg, 4.0, p.card);
    ui.painter()
        .galley(pos + egui::vec2(6.0, 3.0), galley, egui::Color32::WHITE);
}

fn hit_handle(sel: ImgRect, p: egui::Pos2, image_width: u32, tolerance: f32) -> Option<Handle> {
    let tol = (tolerance / image_width.max(1) as f32 * image_width as f32).max(6.0);
    let near_left = (p.x - sel.x).abs() <= tol;
    let near_right = (p.x - sel.right()).abs() <= tol;
    let near_top = (p.y - sel.y).abs() <= tol;
    let near_bottom = (p.y - sel.bottom()).abs() <= tol;
    let inside_x = p.x >= sel.x - tol && p.x <= sel.right() + tol;
    let inside_y = p.y >= sel.y - tol && p.y <= sel.bottom() + tol;
    match (near_left, near_right, near_top, near_bottom) {
        (true, _, true, _) => Some(Handle::Nw),
        (_, true, true, _) => Some(Handle::Ne),
        (true, _, _, true) => Some(Handle::Sw),
        (_, true, _, true) => Some(Handle::Se),
        (true, _, _, _) if inside_y => Some(Handle::W),
        (_, true, _, _) if inside_y => Some(Handle::E),
        (_, _, true, _) if inside_x => Some(Handle::N),
        (_, _, _, true) if inside_x => Some(Handle::S),
        _ => None,
    }
}

fn annotation_is_visible(annotation: &Annotation) -> bool {
    match annotation {
        Annotation::Rect { rect, .. }
        | Annotation::Ellipse { rect, .. }
        | Annotation::Highlight { rect }
        | Annotation::Mosaic { rect, .. } => rect.w > 2.0 && rect.h > 2.0,
        Annotation::Arrow { from, to, .. } => from.distance(*to) > 3.0,
        Annotation::Line { from, to, .. } => from.distance(*to) > 3.0,
        Annotation::Pen { points, .. } => points.len() > 1,
        // A click is a complete marker; there is no minimum drag.
        Annotation::Numbered { .. } => true,
        // A measurement needs a non-zero span, like a line.
        Annotation::Measure { from, to, .. } => from.distance(*to) > 3.0,
        // Drags with the text tool only open the editor, so an empty buffer
        // must never survive.
        Annotation::Text { text, .. } => !text.trim().is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crashed OCR job must drop the queued translate intent with it: a
    /// later, unrelated OCR success must not fire a translate request the user
    /// asked for against an earlier scan.
    #[test]
    fn crashed_ocr_job_clears_pending_translate() {
        let monitor = crate::capture::MonitorInfo {
            id: u32::MAX,
            name: "test".into(),
            rect: crate::util::PhysRect {
                x: 0,
                y: 0,
                w: 8,
                h: 8,
            },
            scale: 1.0,
            primary: false,
        };
        let img = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
        let palette = Palette::for_theme(egui::Theme::Dark, crate::theme::Accent::Emerald, [0; 3]);
        let tr = crate::i18n::Strings::get(crate::i18n::Lang::En);
        let mut session = CaptureSession::new(monitor, img, Intent::Copy, tr, palette);

        // Simulate "Translate clicked before OCR settled" + a dead worker.
        session.pending_translate = true;
        let (tx, rx) = std::sync::mpsc::channel::<Result<Vec<crate::ocr::OcrWord>, String>>();
        drop(tx);
        session.ocr_rx = Some(rx);
        session.poll_ocr();

        assert!(
            !session.pending_translate,
            "translate intent survived the OCR crash"
        );
        assert!(session.ocr_words.is_some());
    }

    /// A capture session wired with the given AI settings, ready for the AI
    /// path (no GPU / window needed).
    fn session_with_ai(ai: crate::config::AiPrefs) -> CaptureSession {
        let monitor = crate::capture::MonitorInfo {
            id: u32::MAX,
            name: "test".into(),
            rect: crate::util::PhysRect {
                x: 0,
                y: 0,
                w: 16,
                h: 16,
            },
            scale: 1.0,
            primary: false,
        };
        let img = RgbaImage::from_pixel(16, 16, image::Rgba([200, 200, 200, 255]));
        let palette = Palette::for_theme(egui::Theme::Dark, crate::theme::Accent::Emerald, [0; 3]);
        let tr = crate::i18n::Strings::get(crate::i18n::Lang::En);
        let mut session = CaptureSession::new(monitor, img, Intent::Copy, tr, palette);
        session.prefs.ai = ai;
        session
    }

    #[test]
    fn an_ai_follow_up_field_owns_enter_while_it_has_focus() {
        // Enter normally confirms the whole capture (copy / save / pin). While
        // the AI follow-up box has focus, that same Enter has to submit the
        // question instead — otherwise typing "what colour is it?" and pressing
        // Enter copies the screenshot and closes the overlay.
        assert!(panel_field_owns_keys(true, true));
        // Closed panel: Enter behaves as before, focused-or-not.
        assert!(!panel_field_owns_keys(false, true));
        // Open panel but nothing focused: Enter still confirms.
        assert!(!panel_field_owns_keys(true, false));
    }

    #[test]
    fn ai_action_without_configuration_explains_itself_instead_of_calling_out() {
        // Default AiPrefs is disabled: clicking AI must open the panel with a
        // reason and must not spawn a request (which would need the network).
        let mut session = session_with_ai(crate::config::AiPrefs::default());
        session.start_ai();
        assert!(session.ai_open, "the panel must open to show the reason");
        assert!(session.ai_rx.is_none(), "no request may be started");
        match &session.ai_answer {
            Some(Err(err)) => assert!(err.starts_with(crate::ai::ERR_CONFIG), "{err}"),
            other => panic!("expected a config error, got {other:?}"),
        }
    }

    #[test]
    fn ai_job_result_lands_in_the_panel_and_a_crash_is_surfaced() {
        // Feed a settled answer through the same channel the worker uses.
        let mut session = session_with_ai(crate::config::AiPrefs::default());
        let (tx, rx) = std::sync::mpsc::channel();
        session.ai_rx = Some(rx);
        session.ai_open = true;
        assert!(session.ai_answer.is_none());
        tx.send(Ok("a grey square".into())).unwrap();
        session.poll_ai();
        assert!(session.ai_rx.is_none(), "the job must be consumed");
        match &session.ai_answer {
            Some(Ok(text)) => assert_eq!(text, "a grey square"),
            other => panic!("expected an answer, got {other:?}"),
        }
        // A crashed worker surfaces as an error rather than a spinner forever.
        let (tx, rx) = std::sync::mpsc::channel();
        session.ai_rx = Some(rx);
        drop(tx);
        session.poll_ai();
        assert!(session.ai_answer.as_ref().unwrap().is_err());
        assert!(session.ai_rx.is_none());
    }

    #[test]
    fn ai_panel_is_exclusive_with_ocr_and_a_pending_job_ignores_second_clicks() {
        // Opening AI must close the OCR panel (both anchor to the selection and
        // would otherwise sit on top of each other).
        let ai = crate::config::AiPrefs {
            enabled: true,
            base_url: "http://127.0.0.1:1/v1".into(),
            api_key: String::new(),
            model: "test".into(),
            include_ocr: false,
            ..crate::config::AiPrefs::default()
        };
        assert!(ai.is_configured(), "loopback needs no key");
        let mut session = session_with_ai(ai);
        session.ocr_open = true;
        session.start_ai();
        assert!(!session.ocr_open, "AI must close the OCR panel");
        assert!(session.ai_open);
        assert!(session.ai_rx.is_some(), "a real job must be in flight");
        // A second click while thinking must not start a parallel request.
        session.start_ai();
        assert!(session.ai_rx.is_some());
    }

    #[test]
    fn point_in_polygon_even_odd() {
        // Unit square.
        let square = [
            egui::pos2(0.0, 0.0),
            egui::pos2(10.0, 0.0),
            egui::pos2(10.0, 10.0),
            egui::pos2(0.0, 10.0),
        ];
        assert!(point_in_polygon(&square, 5.0, 5.0));
        assert!(point_in_polygon(&square, 0.1, 9.9));
        assert!(!point_in_polygon(&square, 15.0, 5.0));
        assert!(!point_in_polygon(&square, -1.0, 5.0));
        // L-shape: full band y<4 plus the right column x>6. The notch
        // (bottom-left) is outside even though the bbox covers it.
        let notched = [
            egui::pos2(0.0, 0.0),
            egui::pos2(10.0, 0.0),
            egui::pos2(10.0, 10.0),
            egui::pos2(6.0, 10.0),
            egui::pos2(6.0, 4.0),
            egui::pos2(0.0, 4.0),
        ];
        assert!(point_in_polygon(&notched, 2.0, 2.0));
        assert!(point_in_polygon(&notched, 8.0, 8.0));
        assert!(!point_in_polygon(&notched, 2.0, 8.0));
    }

    #[test]
    fn lasso_mask_clears_outside_keeps_inside() {
        let mut img = RgbaImage::from_pixel(10, 10, image::Rgba([9, 9, 9, 255]));
        // A polygon covering the left half (x < 5).
        let half = [
            egui::pos2(0.0, 0.0),
            egui::pos2(5.0, 0.0),
            egui::pos2(5.0, 10.0),
            egui::pos2(0.0, 10.0),
        ];
        apply_lasso_mask(&mut img, &half, 0.0, 0.0);
        // Inside stays opaque.
        assert_eq!(img.get_pixel(2, 5).0, [9, 9, 9, 255]);
        // Outside is transparent.
        assert_eq!(img.get_pixel(7, 5).0, [0, 0, 0, 0]);
        // Offset crop: polygon coordinates are in the full image's space.
        let mut cropped = RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 255]));
        apply_lasso_mask(&mut cropped, &half, 4.0, 3.0);
        // Crop pixel (0,0) is image (4,3): inside the half-plane.
        assert_eq!(cropped.get_pixel(0, 0).0, [9, 9, 9, 255]);
        // Crop pixel (1,1) is image (5,4): on the boundary -> outside.
        assert_eq!(cropped.get_pixel(1, 1).0, [0, 0, 0, 0]);
    }

    #[test]
    fn lasso_scanline_matches_point_in_polygon() {
        // A concave star-ish path with many vertices: exercises multiple
        // crossings per row, crop offsets and the row-skip fast path.
        let w = 120u32;
        let h = 90u32;
        let mut pts = Vec::new();
        for i in 0..60 {
            let a = (i as f32) * std::f32::consts::TAU / 60.0;
            let radius = if i % 2 == 0 { 40.0 } else { 18.0 };
            pts.push(egui::pos2(60.0 + radius * a.cos(), 45.0 + radius * a.sin()));
        }
        let (ox, oy) = (7.0, 5.0);
        let mut img = RgbaImage::from_pixel(w, h, image::Rgba([7, 7, 7, 255]));
        apply_lasso_mask(&mut img, &pts, ox, oy);
        for py in 0..h {
            for px in 0..w {
                let expected = point_in_polygon(&pts, px as f32 + 0.5 + ox, py as f32 + 0.5 + oy);
                let actual = img.get_pixel(px, py).0[3] == 255;
                assert_eq!(actual, expected, "mismatch at ({px},{py}) ox={ox} oy={oy}");
            }
        }
    }

    #[test]
    fn lasso_empty_path_is_a_noop() {
        let mut img = RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]));
        apply_lasso_mask(&mut img, &[], 0.0, 0.0);
        assert_eq!(img.get_pixel(1, 1).0, [1, 2, 3, 255]);
        assert!(!point_in_polygon(&[], 1.0, 1.0));
    }
}
