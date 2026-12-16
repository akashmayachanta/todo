//! The desktop's extra windows and the taskbar count.
//!
//! - The quick add popup (`quick`): frameless, always on top and kept loaded, so
//!   Ctrl+Space shows it at once without bringing up the main window.
//! - Pins (`pin-<kind>[-<id>]`): small always-on-top windows showing one list.
//!   They are remembered in config.json. Closing one unpins it; quitting the app
//!   doesn't, because a quit doesn't send the close request.
//! - The taskbar count: a badge on the main window's taskbar button. Windows decides
//!   where it goes. Setting the window's own icon doesn't work: the taskbar ignores it.
//!
//! Each window loads a route under /widget (app/src/routes/widget). Tauri deadlocks
//! creating a window from a sync command on Windows, so commands that do are async.
//!
//! Memory: every window runs without the GPU process ([`BROWSER_ARGS`]), and a hidden
//! main window or popup asks WebView2 to keep its memory low ([`hide`], [`show`]).

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};

use crate::state::{lock, AppConfig, AppState, Pin};

const QUICK: &str = "quick";
/// Tells the popup it was opened, so it starts empty with its line focused.
const EVENT_QUICK_OPEN: &str = "tasks://quick-open";

/// What the window-state plugin remembers for a pin. The main window and the popup aren't tracked.
pub const PIN_STATE: StateFlags = StateFlags::POSITION.union(StateFlags::SIZE);
pub const UNTRACKED_WINDOWS: &[&str] = &["main", QUICK];

/// Every window's WebView2 arguments: wry's defaults (it drops them once any are given)
/// plus `--disable-gpu`, which saves the GPU process (~140 MB) for a list of tasks.
/// Keep it the same as the main window's `additionalBrowserArgs` in tauri.conf.json:
/// WebView2 refuses windows with different arguments in one data folder.
#[cfg(windows)]
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-gpu";

/// A window on a /widget route, with the app's WebView2 arguments.
fn new_window<'a>(app: &'a AppHandle, label: &str, route: &str) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(route.into()));
    #[cfg(windows)]
    let builder = builder.additional_browser_args(BROWSER_ARGS);
    builder
}

/// Hides a window, and lets WebView2 trim its memory until it's shown again.
pub fn hide(window: &WebviewWindow) {
    let _ = window.hide();
    set_memory_low(window, true);
}

/// Shows a window hidden with [`hide`], back at its normal memory.
pub fn show(window: &WebviewWindow) -> tauri::Result<()> {
    set_memory_low(window, false);
    window.show()
}

/// WebView2's memory target: low drops caches and pages memory out, for a hidden
/// window only. Needs WebView2 Runtime 114 or later; older ones ignore it.
pub fn set_memory_low(window: &WebviewWindow, low: bool) {
    #[cfg(windows)]
    let _ = window.with_webview(move |webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows::core::Interface;
        let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        // SAFETY: COM calls on the webview's own thread, which with_webview runs this on.
        unsafe {
            if let Ok(core) = webview.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
                let _ = core.SetMemoryUsageTargetLevel(level);
            }
        }
    });
    #[cfg(not(windows))]
    let _ = (window, low);
}

/// Loads the popup, and reopens the saved pins.
pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let window = new_window(app, QUICK, "widget/quick")
        .title("Add task")
        .inner_size(560.0, 360.0)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .visible(false)
        .build()?;
    set_memory_low(&window, true);
    let popup = window.clone();
    window.on_window_event(move |event| {
        match event {
            WindowEvent::Focused(false) => hide(&popup),
            // It's kept for next time; Alt+F4 only hides it.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                hide(&popup);
            }
            _ => {}
        }
    });
    reopen_pins(app);
    reopen_timer(app);
    Ok(())
}

fn signed_in_and_synced(app: &AppHandle) -> bool {
    let Some(st) = app.try_state::<Arc<AppState>>() else {
        return false;
    };
    let has_server = lock(&st.config).server.is_some();
    has_server && st.token().is_some() && crate::syncer::is_ready(&st)
}

/// Ctrl+Space and the tray's Quick add. Only the popup comes up, unless the main window
/// is in front (its own dialog knows which project you're in) or the app can't add
/// a task yet (the main window shows why).
pub fn quick_add(app: &AppHandle) {
    if !signed_in_and_synced(app) {
        crate::show_main(app);
        return;
    }
    if let Some(main) = app.get_webview_window("main") {
        if main.is_visible().unwrap_or(false) && main.is_focused().unwrap_or(false) {
            let _ = app.emit(crate::EVENT_QUICK_ADD, ());
            return;
        }
    }
    let Some(window) = app.get_webview_window(QUICK) else {
        crate::show_main(app);
        return;
    };
    // Pressed again while it's open: keep what has been typed.
    if window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false) {
        return;
    }
    center_on_cursor_monitor(app, &window);
    let _ = show(&window);
    let _ = window.set_focus();
    let _ = app.emit(EVENT_QUICK_OPEN, ());
}

/// On the screen you're working on, not always the main one.
fn center_on_cursor_monitor(app: &AppHandle, window: &WebviewWindow) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|at| window.monitor_from_point(at.x, at.y).ok().flatten());
    let (Some(monitor), Ok(size)) = (monitor, window.outer_size()) else {
        let _ = window.center();
        return;
    };
    let (origin, screen) = (monitor.position(), monitor.size());
    let _ = window.set_position(PhysicalPosition::new(
        origin.x + (screen.width as i32 - size.width as i32) / 2,
        origin.y + (screen.height as i32 - size.height as i32) / 2,
    ));
}

// ── Pins ─────────────────────────────────────────────────────────────────────

fn open_pin_window(app: &AppHandle, pin: &Pin, focus: bool) -> tauri::Result<()> {
    let label = pin.label();
    if let Some(window) = app.get_webview_window(&label) {
        window.show()?;
        return window.set_focus();
    }
    // The page reads which list it shows from the window's label.
    let window = new_window(app, &label, "widget/pin")
        .title("Tasks")
        .inner_size(320.0, 440.0)
        .min_inner_size(240.0, 180.0)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .maximizable(false)
        .focused(focus)
        .build()?;
    let handle = app.clone();
    let closing = pin.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { .. } = event {
            forget_pin(&handle, &closing);
        }
    });
    Ok(())
}

fn forget_pin(app: &AppHandle, pin: &Pin) {
    let Some(st) = app.try_state::<Arc<AppState>>() else {
        return;
    };
    let mut config: AppConfig = lock(&st.config).clone();
    config.pins.retain(|p| p != pin);
    if let Err(e) = st.save_config(config) {
        eprintln!("Can't save the pins: {e}");
    }
}

/// Opens a pin, or brings it to the front if it's already open.
pub fn pin_open(app: &AppHandle, pin: Pin) -> Result<(), String> {
    if !pin.is_valid() {
        return Err(format!("Can't pin '{}'", pin.label()));
    }
    let st = app.state::<Arc<AppState>>();
    let mut config: AppConfig = lock(&st.config).clone();
    if !config.pins.contains(&pin) {
        config.pins.push(pin.clone());
        st.save_config(config)?;
    }
    open_pin_window(app, &pin, true).map_err(|e| e.to_string())
}

/// Opens the saved pins, if the app is signed in. They don't take the focus.
pub fn reopen_pins(app: &AppHandle) {
    let Some(st) = app.try_state::<Arc<AppState>>() else {
        return;
    };
    let config = lock(&st.config).clone();
    if config.server.is_none() || st.token().is_none() {
        return;
    }
    for pin in config.pins.iter().filter(|p| p.is_valid()) {
        if let Err(e) = open_pin_window(app, pin, false) {
            eprintln!("Can't open the pin {}: {e}", pin.label());
        }
    }
}

// ── The focus timer ──────────────────────────────────────────────────────────

/// A small always-on-top window with the task scheduled now and the next one
/// (routes/widget/timer). Settings → Desktop turns it on; closing it turns it off.
pub const TIMER: &str = "focus-timer";

fn open_timer_window(app: &AppHandle, focus: bool) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(TIMER) {
        return window.show();
    }
    let window = new_window(app, TIMER, "widget/timer")
        .title("Focus timer")
        .inner_size(320.0, 160.0)
        .min_inner_size(240.0, 90.0)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .maximizable(false)
        .focused(focus)
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { .. } = event {
            turn_off_timer(&handle);
        }
    });
    Ok(())
}

fn turn_off_timer(app: &AppHandle) {
    let Some(st) = app.try_state::<Arc<AppState>>() else {
        return;
    };
    let mut config: AppConfig = lock(&st.config).clone();
    config.desktop.focus_timer = false;
    if let Err(e) = st.save_config(config) {
        eprintln!("Can't save the focus timer setting: {e}");
    }
}

/// Opens or removes the timer to match the setting; doesn't save it. Opening it
/// needs a signed-in app, like the pins.
pub fn set_focus_timer(app: &AppHandle, on: bool) -> Result<(), String> {
    if on {
        let st = app.state::<Arc<AppState>>();
        let signed_in = lock(&st.config).server.is_some() && st.token().is_some();
        if signed_in {
            open_timer_window(app, true).map_err(|e| e.to_string())?;
        }
    } else if let Some(window) = app.get_webview_window(TIMER) {
        // `destroy` skips the close request, which would save the setting again.
        let _ = window.destroy();
    }
    Ok(())
}

/// Opens the timer when it's turned on and the app is signed in. It doesn't take the focus.
pub fn reopen_timer(app: &AppHandle) {
    let Some(st) = app.try_state::<Arc<AppState>>() else {
        return;
    };
    let config = lock(&st.config).clone();
    if !config.desktop.focus_timer || config.server.is_none() || st.token().is_none() {
        return;
    }
    if let Err(e) = open_timer_window(app, false) {
        eprintln!("Can't open the focus timer: {e}");
    }
}

/// Signing out: the windows go, but the pins and the timer stay saved for the next sign-in.
/// `destroy` skips the close request, which would unpin them.
pub fn close_windows(app: &AppHandle) {
    if let Err(e) = app.save_window_state(PIN_STATE) {
        eprintln!("Can't save where the pins are: {e}");
    }
    for (label, window) in app.webview_windows() {
        if label.starts_with("pin-") || label == TIMER {
            let _ = window.destroy();
        } else if label == QUICK {
            hide(&window);
        }
    }
}

// ── The taskbar count ────────────────────────────────────────────────────────

/// The badge set last. Hiding the window to the tray removes its taskbar button and
/// the badge with it, so this is what goes back on.
#[cfg(windows)]
static BADGE: std::sync::Mutex<Option<tauri::image::Image<'static>>> = std::sync::Mutex::new(None);

/// How long Windows gets to bring a taskbar button back before the badge is set on it.
#[cfg(windows)]
const BADGE_RESTORE_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

/// Sets the main window's taskbar badge from RGBA pixels the page drew
/// (app/src/app/taskbar.ts). None removes it.
#[cfg(windows)]
pub fn set_taskbar_badge(app: &AppHandle, size: u32, rgba: Option<Vec<u8>>) -> Result<(), String> {
    *lock(&BADGE) = rgba.map(|pixels| tauri::image::Image::new_owned(pixels, size, size));
    show_taskbar_badge(app)
}

#[cfg(windows)]
fn show_taskbar_badge(app: &AppHandle) -> Result<(), String> {
    let window = app.get_webview_window("main").ok_or("The main window is gone")?;
    let badge = lock(&BADGE).clone();
    window.set_overlay_icon(badge).map_err(|e| e.to_string())
}

/// Puts the badge back once the main window has its taskbar button again.
#[cfg(windows)]
pub fn restore_taskbar_badge(app: &AppHandle) {
    if lock(&BADGE).is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(BADGE_RESTORE_DELAY);
        let _ = show_taskbar_badge(&app);
    });
}
