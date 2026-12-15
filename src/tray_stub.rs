//! System-tray implementation for macOS and Linux via `tray-icon`.
//!
//! On Windows the tray is native Win32 glue in `tray.rs`; here we use the
//! cross-platform `tray-icon` crate (NSStatusItem on macOS, StatusNotifierItem
//! on Linux). The public surface mirrors `tray.rs` exactly so the app's tray
//! plumbing is identical on every platform:
//!
//! - [`TrayItem`] has the same Command / Separator / Submenu shape.
//! - [`Tray::install_with`] builds the icon + menu, returning `None` on failure
//!   just like the Windows backend.
//! - [`Tray::set_items`] rebuilds the popup when labels change.
//! - Menu clicks are relayed to the app through the same `TrayCommand` channel;
//!   [`poll_events`] must be called from the UI loop each frame.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{LazyLock, Mutex};

use tray_icon::TrayIcon;
use tray_icon::TrayIconBuilder;
use tray_icon::menu::{IsMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};

use crate::app::TrayCommand;

/// Mirror of the Windows `tray::TrayItem` so `tray_items()` compiles unchanged.
#[derive(Debug, Clone)]
pub enum TrayItem {
    Command {
        id: u32,
        label: String,
        command: TrayCommand,
    },
    Separator,
    Submenu {
        id: u32,
        label: String,
        items: Vec<TrayItem>,
    },
}

/// The live tray icon. Dropping it removes the icon from the system tray.
pub struct Tray {
    icon: TrayIcon,
}

// Globals shared between `install_with` / `set_items` (UI thread) and
// `poll_events` (also UI thread, but reached through tray-icon's global
// event channel). Kept as statics to mirror the Windows module's approach.
static TRAY_TX: Mutex<Option<Sender<TrayCommand>>> = Mutex::new(None);
static MENU_MAP: LazyLock<Mutex<HashMap<String, TrayCommand>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static WAKE: Mutex<Option<std::sync::Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);
static NEXT_ID: Mutex<u64> = Mutex::new(0);

fn fresh_id() -> String {
    let mut n = NEXT_ID.lock().unwrap_or_else(|e| e.into_inner());
    *n = n.wrapping_add(1);
    format!("ps-{}", *n)
}

/// Convert our portable item tree into a native menu, recording the
/// id → command mapping used to relay clicks later.
fn build_menu(items: &[TrayItem]) -> (Menu, HashMap<String, TrayCommand>) {
    let menu = Menu::new();
    let mut map = HashMap::new();
    populate(items, &mut map, &|item| {
        let _ = menu.append(item);
    });
    (menu, map)
}

/// `add` abstracts over `Menu::append` and `Submenu::append`, which share no
/// trait but both accept `&dyn IsMenuItem`.
fn populate(
    items: &[TrayItem],
    map: &mut HashMap<String, TrayCommand>,
    add: &dyn Fn(&dyn IsMenuItem),
) {
    for item in items {
        match item {
            TrayItem::Separator => add(&PredefinedMenuItem::separator()),
            TrayItem::Command { label, command, .. } => {
                let id = fresh_id();
                map.insert(id.clone(), *command);
                add(&MenuItem::with_id(MenuId::new(id), label, true, None));
            }
            TrayItem::Submenu { label, items, .. } => {
                let sub = Submenu::with_id(MenuId::new(fresh_id()), label, true);
                populate(items, map, &|child| {
                    let _ = sub.append(child);
                });
                add(&sub);
            }
        }
    }
}

/// Linux: GTK must be initialised before `tray-icon` builds its menu —
/// `muda` calls `gtk::Menu::new()` and that panics with "GTK has not been
/// initialized" when nothing has done `gtk::init()` yet. eframe/winit on X11
/// and Wayland never does, so the tray would crash the whole app on the very
/// first frame. Idempotent and cheap after the first call.
#[cfg(target_os = "linux")]
fn ensure_gtk() -> bool {
    use std::sync::OnceLock;
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        if gtk::init().is_ok() {
            true
        } else {
            tracing::warn!("gtk::init failed; system tray disabled on this session");
            false
        }
    })
}

/// macOS has no init step; the NSStatusItem needs nothing.
#[cfg(not(target_os = "linux"))]
fn ensure_gtk() -> bool {
    true
}

impl Tray {
    /// Install the icon. `custom` is an optional RGBA icon override; otherwise
    /// a simple embedded 32×32 PinSight mark is generated.
    pub fn install_with(
        tx: Sender<TrayCommand>,
        items: Vec<TrayItem>,
        tip: String,
        custom: Option<(u32, u32, Vec<u8>)>,
    ) -> Option<Self> {
        if !ensure_gtk() {
            // No tray available: the app still runs, closing the window quits.
            return None;
        }
        if let Ok(mut slot) = TRAY_TX.lock() {
            *slot = Some(tx);
        }
        let (menu, map) = build_menu(&items);
        if let Ok(mut slot) = MENU_MAP.lock() {
            *slot = map;
        }
        let (w, h, rgba) = custom.unwrap_or_else(default_icon);
        let icon = tray_icon::Icon::from_rgba(rgba, w, h).ok()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(tip)
            .with_icon(icon)
            // Let the app handle left clicks (show/focus the window itself);
            // the context menu stays on right click, as on Windows.
            .with_menu_on_left_click(false)
            .build()
            .ok()?;
        Some(Self { icon: tray })
    }

    /// Replace the popup menu when translated labels / pins change.
    pub fn set_items(&self, items: Vec<TrayItem>) {
        let (menu, map) = build_menu(&items);
        if let Ok(mut slot) = MENU_MAP.lock() {
            *slot = map;
        }
        self.icon.set_menu(Some(Box::new(menu)));
    }

    /// Update the hover tooltip (e.g. after switching language).
    pub fn set_tip(&self, tip: String) {
        let _ = self.icon.set_tooltip(Some(tip));
    }
}

/// The embedded app icon scaled to 32×32 — a faithful fallback when the
/// caller has no custom icon pixels (macOS / Linux tray).
fn default_icon() -> (u32, u32, Vec<u8>) {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png"))
        .expect("embedded icon.png")
        .resize_exact(32, 32, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    (32, 32, img.into_raw())
}

/// Register a wake callback so an idle (tray-hidden) app repaints when a menu
/// event arrives — otherwise `ControlFlow::Wait` would never deliver it.
pub fn set_wake(wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
    if let Ok(mut slot) = WAKE.lock() {
        *slot = Some(wake);
    }
}

/// Drain queued tray menu events. Call once per UI frame on every platform.
/// Unknown ids are ignored (stale menu after a rebuild).
pub fn poll_events() {
    let mut events = Vec::new();
    while let Ok(event) = MenuEvent::receiver().try_recv() {
        events.push(event.id.0.clone());
    }
    if events.is_empty() {
        return;
    }
    let commands: Vec<TrayCommand> = {
        let Ok(map) = MENU_MAP.lock() else {
            return;
        };
        events
            .iter()
            .filter_map(|id| map.get(id).copied())
            .collect()
    };
    if commands.is_empty() {
        return;
    }
    let sent = {
        let Ok(slot) = TRAY_TX.lock() else {
            return;
        };
        match slot.as_ref() {
            Some(tx) => commands.iter().all(|cmd| tx.send(*cmd).is_ok()),
            None => false,
        }
    };
    if sent {
        if let Ok(slot) = WAKE.lock() {
            if let Some(wake) = slot.as_ref() {
                wake();
            }
        }
    }
}
