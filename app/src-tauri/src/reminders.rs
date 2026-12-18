//! Task reminders as system notifications.
//!
//! - Windows: a loop sleeps until the next `remind_at` (30 s at most, and woken
//!   by every edit and sync) and shows a toast for each
//!   reminder that came due (one missed while the app was closed shows if it is
//!   under a day old). Each fires once: fired `id:remind_at` keys are kept in
//!   the DB. The toast has Snooze and Complete buttons. They run through a
//!   tasks-app: link instead of a callback, so they still work from the
//!   notification centre and after the app was closed: Windows starts the exe with
//!   the link, and the single-instance plugin hands it to the running copy.
//! - Android: exact alarms set by the app's own Kotlin code (android.rs and
//!   app/android/java), so they fire while the app is closed and the phone is
//!   offline. After every sync or edit the upcoming reminders are handed over
//!   whole; a background job syncs every 15 minutes while the app is closed, and
//!   the alarms are set again after a reboot. Tapping one opens its task; its
//!   Snooze and Complete buttons work without opening the app.

use std::sync::Arc;

use tauri::AppHandle;

use crate::state::AppState;

#[cfg(desktop)]
const FIRED_KEY: &str = "reminders_fired";

/// "1" when Settings → General shows times as 12-hour ("5:00 PM"); the toast follows it.
pub(crate) const CLOCK_12H_KEY: &str = "clock_12h";

/// "1" when Settings → General turns on the progress notification of a timed
/// task (Windows' progress toast, Android's progress notification). Off by default.
pub(crate) const TASK_PROGRESS_KEY: &str = "task_progress";

/// Whether this device shows a timed task's progress while it runs.
pub(crate) fn progress_on(conn: &rusqlite::Connection) -> bool {
    tasks_core::db::get_state(conn, TASK_PROGRESS_KEY).ok().flatten().as_deref() == Some("1")
}

/// How far Snooze moves a reminder.
const SNOOZE_MINUTES: i64 = 10;

/// A task's duration as the app shows it: "45m", "1h", "1h 30m". None without one.
pub(crate) fn duration_text(minutes: Option<i64>) -> Option<String> {
    let minutes = minutes.filter(|m| *m > 0)?;
    let (h, m) = (minutes / 60, minutes % 60);
    Some(match (h, m) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    })
}

/// When a timed task (one with a due time and a duration) runs: (start, end) in
/// ms, its due time read as local time. Windows and Android show its progress.
#[cfg(any(windows, mobile))]
pub(crate) fn timed_span(t: &tasks_core::Task) -> Option<(i64, i64)> {
    use chrono::{Local, NaiveDate, NaiveTime, TimeZone};
    let date = NaiveDate::parse_from_str(t.due_date.as_deref()?, "%Y-%m-%d").ok()?;
    let time = NaiveTime::parse_from_str(t.due_time.as_deref()?, "%H:%M").ok()?;
    let minutes = t.duration_minutes.filter(|m| *m > 0)?;
    let start = Local.from_local_datetime(&date.and_time(time)).earliest()?.timestamp_millis();
    Some((start, start + minutes * 60_000))
}

/// The link a toast's buttons open: `open/<id>`, `snooze/<id>/<remind_at>`,
/// `complete/<id>/<remind_at>`, or `done/<id>` (a progress toast's Complete).
/// A bare `open` just shows the app.
const TOAST_LINK: &str = "tasks-app:";

/// Is this a button that does its work without showing the window?
pub fn is_background_action(args: &[String]) -> bool {
    args.iter().filter_map(|a| a.strip_prefix(TOAST_LINK)).any(|a| !a.starts_with("open"))
}

/// Exes in target\ are test builds. They don't take over the shortcut or the link.
#[cfg(windows)]
fn is_test_build(exe: &std::path::Path) -> bool {
    let folder = exe.parent().and_then(|d| d.parent()).and_then(|d| d.file_name());
    folder.is_some_and(|name| name == "target")
}

/// Points the tasks-app: link at this exe. Written on every start so it follows
/// the exe if it moves.
#[cfg(windows)]
pub fn register_toast_protocol() -> std::io::Result<()> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    let exe = std::env::current_exe()?;
    if is_test_build(&exe) {
        return Ok(());
    }
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(r"Software\Classes\tasks-app")?;
    key.set_value("", &"URL:Tasks")?;
    key.set_value("URL Protocol", &"")?;
    let (command, _) = key.create_subkey(r"shell\open\command")?;
    command.set_value("", &format!("\"{}\" \"%1\"", exe.display()))
}

/// Registers the app ID that toasts are sent under. Windows silently drops toasts
/// for an unknown ID. The installer's Start Menu shortcut registers it, but an exe
/// that was copied somewhere and run directly has no shortcut. The icon has to be
/// a file on disk, so it is written to the app's data folder.
#[cfg(windows)]
pub fn register_toast_app(app: &AppHandle, data_dir: &std::path::Path) -> std::io::Result<()> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    let icon = data_dir.join("notification-icon.png");
    std::fs::write(&icon, include_bytes!("../icons/128x128.png"))?;

    let path = format!(r"Software\Classes\AppUserModelId\{}", app.config().identifier);
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)?;
    key.set_value("DisplayName", &app.package_info().name)?;
    key.set_value("IconUri", &icon.to_string_lossy().into_owned())
}

/// Points a per-user Start Menu shortcut at this exe, carrying the toast app ID.
/// Toasts take their name and icon from it: the registry entry above alone still
/// showed the raw ID and no icon. Written on every start so it follows the exe if
/// it moves. Skipped for test builds.
#[cfg(windows)]
pub fn write_start_menu_shortcut(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::Manager;
    use windows::core::{Interface, HSTRING};
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, SHStrDupW, ShellLink};

    let exe = std::env::current_exe()?;
    if is_test_build(&exe) {
        return Ok(());
    }
    let programs = app.path().data_dir()?.join(r"Microsoft\Windows\Start Menu\Programs");
    let shortcut = programs.join(format!("{}.lnk", app.package_info().name));

    let id = HSTRING::from(app.config().identifier.as_str());
    let mut value = PROPVARIANT::default();

    // SAFETY: COM is used on this thread only, after CoInitializeEx. Dropping a
    // PROPVARIANT calls PropVariantClear, which frees the string with CoTaskMemFree,
    // so the string must come from COM's allocator: SHStrDupW. A pointer to Rust
    // memory here corrupts the heap and crashes the app.
    unsafe {
        // Already initialized on the app's main thread, which is fine.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;

        // The ID must be a VT_LPWSTR.
        (*value.Anonymous.Anonymous).Anonymous.pwszVal = SHStrDupW(&id)?;
        (*value.Anonymous.Anonymous).vt = VT_LPWSTR;
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&PKEY_AppUserModel_ID, &value)?;
        store.Commit()?;

        link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut.as_os_str()), true)?;
    }
    Ok(())
}

/// Called after each sync and edit: wakes the loop, since the next reminder may
/// now be sooner.
#[cfg(desktop)]
pub fn refresh(_app: &AppHandle, st: &Arc<AppState>) {
    st.reminders_wake.notify_one();
}

/// The longest the loop sleeps, even with no reminder coming. It catches a missed
/// wake, a clock change, or the PC waking from sleep (a timer doesn't count
/// time spent asleep).
#[cfg(desktop)]
const MAX_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(desktop)]
pub async fn run(app: AppHandle, st: Arc<AppState>) {
    loop {
        fire_due(&app, &st);
        let wait = until_next(&st).unwrap_or(MAX_WAIT).min(MAX_WAIT);
        tokio::select! {
            _ = st.reminders_wake.notified() => {}
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

/// How long until the next open reminder is due, so it fires on the second.
#[cfg(desktop)]
fn until_next(st: &AppState) -> Option<std::time::Duration> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let (next, start) = {
        let conn = crate::state::lock(&st.db);
        let from = tasks_core::time::iso(chrono::Utc::now());
        let next = tasks_core::ops::upcoming_reminders(&conn, &from).ok().and_then(|v| v.into_iter().next());
        // A timed task's start shows its progress toast (Windows).
        #[cfg(windows)]
        let start = if !progress_on(&conn) { None } else { tasks_core::ops::upcoming_timed(&conn, &chrono::Local::now().date_naive().to_string())
            .unwrap_or_default()
            .iter()
            .filter_map(timed_span)
            .map(|(s, _)| s)
            .filter(|s| *s > now_ms)
            .min() };
        #[cfg(not(windows))]
        let start: Option<i64> = None;
        (next, start)
    };
    let reminder = next.and_then(|t| tasks_core::time::instant_ms(t.remind_at.as_deref()?));
    let at = match (reminder, start) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b)?,
    };
    // A little past the due time, so fire_due's window includes it.
    Some(std::time::Duration::from_millis((at - now_ms).max(0) as u64 + 200))
}

#[cfg(desktop)]
fn fire_due(app: &AppHandle, st: &Arc<AppState>) {
    use chrono::{Duration, Utc};
    use tauri_plugin_notification::NotificationExt;

    let now = Utc::now();
    let from = tasks_core::time::iso(now - Duration::hours(24));
    let to = tasks_core::time::iso(now + Duration::seconds(1));
    let (due, mut fired, hour12) = {
        let conn = crate::state::lock(&st.db);
        let due = tasks_core::ops::reminders_between(&conn, &from, &to).unwrap_or_default();
        let fired: Vec<String> = tasks_core::db::get_state(&conn, FIRED_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let hour12 = tasks_core::db::get_state(&conn, CLOCK_12H_KEY).ok().flatten().as_deref() == Some("1");
        (due, fired, hour12)
    };
    #[cfg(windows)]
    let progress = progress_on(&crate::state::lock(&st.db));
    #[cfg(not(windows))]
    let _ = hour12;
    let mut any = false;
    for task in due {
        let key = format!("{}:{}", task.id, task.remind_at.as_deref().unwrap_or_default());
        if fired.contains(&key) {
            continue;
        }
        #[cfg(windows)]
        let shown = show_toast(app, &task, hour12).inspect_err(|e| eprintln!("Can't show the reminder toast: {e}")).is_ok();
        #[cfg(not(windows))]
        let shown = false;
        if !shown {
            let mut body = tasks_core::plain_title(&task.title);
            if let Some(d) = duration_text(task.duration_minutes) {
                body = format!("{body} · {d}");
            }
            let _ = app.notification().builder().title("Task reminder").body(&body).show();
        }
        fired.push(key);
        any = true;
    }
    #[cfg(windows)]
    {
        any |= progress::tick(app, st, &mut fired, hour12, progress);
    }
    if any {
        let keep = fired.len().saturating_sub(200);
        let text = serde_json::to_string(&fired[keep..]).unwrap_or_default();
        let _ = tasks_core::db::set_state(&crate::state::lock(&st.db), FIRED_KEY, &text);
    }
}

/// `remind_at` in local time, for the toast: "Today 15:00", or "Today 3:00 PM" with `hour12`.
/// Only reminders under a day old show, so the day is today or yesterday.
#[cfg(windows)]
fn toast_time(remind_at: &str, hour12: bool) -> Option<String> {
    use chrono::{Local, TimeZone};

    let at = Local.timestamp_millis_opt(tasks_core::time::instant_ms(remind_at)?).single()?;
    let day = if at.date_naive() == Local::now().date_naive() { "Today" } else { "Yesterday" };
    Some(format!("{day} {}", at.format(if hour12 { "%-I:%M %p" } else { "%H:%M" })))
}

#[cfg(windows)]
fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// The toast's XML: the title, then "Today 15:00 · 45m" (the duration when the task has one). A short toast: it leaves the screen after a few seconds (how
/// many is Windows' "Dismiss notifications after" setting) and waits in the
/// notification centre, buttons and all. `scenario="reminder"` would keep it on
/// screen until it was clicked.
#[cfg(windows)]
fn toast_xml(id: &str, title: &str, remind_at: &str, duration: Option<i64>, hour12: bool) -> Option<String> {
    let mut line = toast_time(remind_at, hour12)?;
    if let Some(d) = duration_text(duration) {
        line = format!("{line} · {d}");
    }
    let title = xml_escape(title);
    let open = xml_escape(&format!("{TOAST_LINK}open/{id}"));
    let snooze = xml_escape(&format!("{TOAST_LINK}snooze/{id}/{remind_at}"));
    let complete = xml_escape(&format!("{TOAST_LINK}complete/{id}/{remind_at}"));
    Some(format!(
        r#"<toast duration="short" launch="{open}" activationType="protocol">
  <visual><binding template="ToastGeneric"><text>{title}</text><text>{line}</text></binding></visual>
  <actions>
    <action content="Snooze" arguments="{snooze}" activationType="protocol"/>
    <action content="Complete" arguments="{complete}" activationType="protocol"/>
  </actions>
</toast>"#
    ))
}

#[cfg(windows)]
fn show_toast(app: &AppHandle, task: &tasks_core::Task, hour12: bool) -> Result<(), Box<dyn std::error::Error>> {
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

    let title = tasks_core::plain_title(&task.title);
    let xml = toast_xml(&task.id, &title, task.remind_at.as_deref().unwrap_or_default(), task.duration_minutes, hour12).ok_or("bad reminder time")?;
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app.config().identifier.as_str()))?;
    notifier.Show(&toast)?;
    Ok(())
}

/// Progress toasts for timed tasks (a due time and a duration), like a delivery's
/// ETA: at the start a toast shows a progress bar and the time left, and each pass
/// of the reminder loop (30 s at most) moves it on. Updates go through the toast's
/// tag, so it doesn't pop up again. It ends at "Time's up", and it goes away when
/// the task is completed or rescheduled, on any device. One whose start was missed
/// while the app was closed shows if the task is still running.
#[cfg(windows)]
mod progress {
    use std::sync::{Arc, Mutex};

    use tauri::AppHandle;
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{
        NotificationData, NotificationUpdateResult, ToastNotification, ToastNotificationManager, ToastNotifier,
    };

    use super::{duration_text, timed_span, xml_escape, TOAST_LINK};
    use crate::state::AppState;

    const GROUP: &str = "progress";

    struct Running {
        id: String,
        title: String,
        start: i64,
        end: i64,
        /// The user closed its toast; it isn't shown again for this run.
        gone: bool,
    }

    /// The toasts being moved on. Lost when the app closes; the next pass picks
    /// still-running ones up again from `fired`.
    static RUNNING: Mutex<Vec<Running>> = Mutex::new(Vec::new());

    /// Starts, moves on and ends the progress toasts. True when `fired` changed.
    /// With `on` false (Settings → General) the ones showing go away and none start.
    pub(super) fn tick(app: &AppHandle, st: &Arc<AppState>, fired: &mut Vec<String>, hour12: bool, on: bool) -> bool {
        use chrono::{Duration, Local, Utc};

        if !on {
            for r in crate::state::lock(&RUNNING).drain(..) {
                if !r.gone {
                    remove(app, &r.id);
                }
            }
            return false;
        }
        let now = Utc::now().timestamp_millis();
        // From yesterday, for a task that runs past midnight.
        let from = (Local::now().date_naive() - Duration::days(1)).to_string();
        let timed = {
            let conn = crate::state::lock(&st.db);
            tasks_core::ops::upcoming_timed(&conn, &from).unwrap_or_default()
        };
        let mut running = crate::state::lock(&RUNNING);
        let mut changed = false;
        for task in &timed {
            let Some((start, end)) = timed_span(task) else { continue };
            if start > now || end <= now || running.iter().any(|r| r.id == task.id && r.start == start) {
                continue;
            }
            let mut r = Running { id: task.id.clone(), title: tasks_core::plain_title(&task.title), start, end, gone: false };
            let key = format!("start:{}:{start}", task.id);
            if !fired.contains(&key) {
                if let Err(e) = show(app, &r, now, hour12) {
                    eprintln!("Can't show the progress toast: {e}");
                    r.gone = true;
                }
                fired.push(key);
                changed = true;
            }
            running.push(r);
        }
        running.retain_mut(|r| {
            let current = timed.iter().find(|t| t.id == r.id).and_then(timed_span);
            if current != Some((r.start, r.end)) {
                // Completed, deleted or rescheduled.
                if !r.gone {
                    remove(app, &r.id);
                }
                return false;
            }
            if r.gone {
                return now < r.end;
            }
            match update(app, r, now) {
                Ok(true) => now < r.end,
                // Closed by the user: keep it, so it isn't shown again.
                Ok(false) => {
                    r.gone = true;
                    now < r.end
                }
                Err(e) => {
                    eprintln!("Can't update the progress toast: {e}");
                    false
                }
            }
        });
        changed
    }

    fn notifier(app: &AppHandle) -> windows::core::Result<ToastNotifier> {
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app.config().identifier.as_str()))
    }

    fn tag(id: &str) -> HSTRING {
        // Tags are at most 64 characters.
        HSTRING::from(id.chars().take(64).collect::<String>())
    }

    /// The bar's values: how far along, "35m left" (or "Time's up"), and the percent.
    fn data(r: &Running, now: i64) -> windows::core::Result<NotificationData> {
        let total = (r.end - r.start).max(1);
        let elapsed = (now - r.start).clamp(0, total);
        let (status, value_text) = if now >= r.end {
            ("Time's up".to_string(), "Done".to_string())
        } else {
            let left = duration_text(Some((r.end - now + 59_999) / 60_000)).unwrap_or_default();
            (format!("{left} left"), format!("{}%", elapsed * 100 / total))
        };
        let data = NotificationData::new()?;
        let values = data.Values()?;
        values.Insert(&HSTRING::from("progressValue"), &HSTRING::from(format!("{:.3}", elapsed as f64 / total as f64)))?;
        values.Insert(&HSTRING::from("progressStatus"), &HSTRING::from(status))?;
        values.Insert(&HSTRING::from("progressValueString"), &HSTRING::from(value_text))?;
        // Later updates must have a higher number; seconds will do.
        data.SetSequenceNumber((now / 1000) as u32)?;
        Ok(data)
    }

    /// "16:00–17:30 · 1h 30m", or "4:00 PM–5:30 PM · 1h 30m" with `hour12`.
    fn span_text(r: &Running, hour12: bool) -> String {
        use chrono::{Local, TimeZone};
        let fmt = if hour12 { "%-I:%M %p" } else { "%H:%M" };
        let at = |ms: i64| Local.timestamp_millis_opt(ms).single().map(|t| t.format(fmt).to_string()).unwrap_or_default();
        let minutes = duration_text(Some((r.end - r.start) / 60_000)).unwrap_or_default();
        format!("{}–{} · {minutes}", at(r.start), at(r.end))
    }

    fn show(app: &AppHandle, r: &Running, now: i64, hour12: bool) -> Result<(), Box<dyn std::error::Error>> {
        let title = xml_escape(&r.title);
        let line = xml_escape(&span_text(r, hour12));
        let open = xml_escape(&format!("{TOAST_LINK}open/{}", r.id));
        let done = xml_escape(&format!("{TOAST_LINK}done/{}", r.id));
        // {progress…} are bound to the toast's data, which update() replaces.
        let xml = format!(
            r#"<toast launch="{open}" activationType="protocol">
  <visual><binding template="ToastGeneric">
    <text>{title}</text><text>{line}</text>
    <progress value="{{progressValue}}" valueStringOverride="{{progressValueString}}" status="{{progressStatus}}"/>
  </binding></visual>
  <actions>
    <action content="Complete" arguments="{done}" activationType="protocol"/>
    <action content="Dismiss" arguments="dismiss" activationType="system"/>
  </actions>
</toast>"#
        );
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        toast.SetTag(&tag(&r.id))?;
        toast.SetGroup(&HSTRING::from(GROUP))?;
        toast.SetData(&data(r, now)?)?;
        notifier(app)?.Show(&toast)?;
        Ok(())
    }

    /// False when the toast is gone (closed by the user).
    fn update(app: &AppHandle, r: &Running, now: i64) -> windows::core::Result<bool> {
        let result = notifier(app)?.UpdateWithTagAndGroup(&data(r, now)?, &tag(&r.id), &HSTRING::from(GROUP))?;
        Ok(result != NotificationUpdateResult::NotificationNotFound)
    }

    fn remove(app: &AppHandle, id: &str) {
        let removed = ToastNotificationManager::History().and_then(|h| {
            h.RemoveGroupedTagWithId(&tag(id), &HSTRING::from(GROUP), &HSTRING::from(app.config().identifier.as_str()))
        });
        if let Err(e) = removed {
            eprintln!("Can't remove the progress toast: {e}");
        }
    }
}

/// Runs a toast's button if `args` holds its link. False when there is no link.
#[cfg(desktop)]
pub fn handle_toast_action(app: &AppHandle, args: &[String]) -> bool {
    use tauri::{Emitter, Manager};

    let Some(link) = args.iter().find_map(|a| a.strip_prefix(TOAST_LINK)) else { return false };
    let Some(st) = app.try_state::<Arc<AppState>>() else { return true };
    let open = |id: &str| {
        crate::show_main(app);
        *crate::state::lock(&st.open_task) = Some(id.to_string());
        let _ = app.emit(crate::EVENT_OPEN_TASK, id);
    };
    let mut parts = link.splitn(3, '/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("open"), Some(id), _) => open(id),
        (Some(action @ ("snooze" | "complete")), Some(id), Some(at)) => match run_button(&st, action, id, at) {
            Ok(true) => {
                let _ = app.emit(crate::syncer::EVENT_CHANGED, 1);
            }
            // The task moved on since this toast showed, so show it as it is now.
            Ok(false) => open(id),
            Err(e) => eprintln!("Can't {action} the task: {e}"),
        },
        // A progress toast's Complete. The loop then drops the toast.
        (Some("done"), Some(id), _) => {
            let done = crate::commands::db(&st, true, |conn, ctx| {
                if tasks_core::ops::get_task(conn, id)?.completed_at.is_some() {
                    return Ok(false);
                }
                tasks_core::ops::complete_task(conn, ctx, id, chrono::Local::now().date_naive())?;
                Ok(true)
            });
            match done {
                Ok(_) => {
                    let _ = app.emit(crate::syncer::EVENT_CHANGED, 1);
                    st.reminders_wake.notify_one();
                }
                Err(e) => eprintln!("Can't complete the task: {e}"),
            }
        }
        _ => crate::show_main(app),
    }
    true
}

/// Applies Snooze or Complete. False when the toast is out of date: the task was
/// completed, or its reminder changed, on this device or another. Ticking a
/// repeating task again would skip a date. Android's notification buttons use it
/// too (android.rs).
pub(crate) fn run_button(st: &AppState, action: &str, id: &str, remind_at: &str) -> Result<bool, String> {
    crate::commands::db(st, true, |conn, ctx| {
        let task = tasks_core::ops::get_task(conn, id)?;
        if task.completed_at.is_some() || task.remind_at.as_deref() != Some(remind_at) {
            return Ok(false);
        }
        if action == "snooze" {
            tasks_core::ops::update_task(conn, ctx, id, snooze_patch())?;
        } else {
            tasks_core::ops::complete_task(conn, ctx, id, chrono::Local::now().date_naive())?;
        }
        Ok(true)
    })
}

fn snooze_patch() -> tasks_core::TaskPatch {
    let at = chrono::Utc::now() + chrono::Duration::minutes(SNOOZE_MINUTES);
    tasks_core::TaskPatch { remind_at: Some(Some(tasks_core::time::iso(at))), ..Default::default() }
}

/// Android keeps a limited number of alarms per app; the soonest are scheduled.
#[cfg(mobile)]
const MAX_SCHEDULED: usize = 200;

/// The open tasks' upcoming reminders, soonest first, as Android's scheduler
/// takes them (android/java/Reminders.kt): `[{id, title, at, remindAt, duration}]`, at in ms.
/// `remindAt` is the stored value, which the notification's buttons hand back.
/// `duration` is the text shown ("1h 30m"), or "" without one.
///
/// It also holds a `kind: "start"` entry for each task with a due time and a
/// duration: `at` is when it starts (local time) and `minutes` how long it runs.
/// Android then shows its progress, like a delivery's ETA. Reminders have
/// `kind: "reminder"`.
#[cfg(mobile)]
pub fn upcoming_json(st: &AppState) -> String {
    use chrono::Local;
    let now = chrono::Utc::now();
    let (reminders, timed) = {
        let conn = crate::state::lock(&st.db);
        let from = tasks_core::time::iso(now + chrono::Duration::seconds(5));
        let today = Local::now().date_naive().to_string();
        (
            tasks_core::ops::upcoming_reminders(&conn, &from).unwrap_or_default(),
            // Turned off in Settings → General: no start alarms, so no progress notification.
            if progress_on(&conn) { tasks_core::ops::upcoming_timed(&conn, &today).unwrap_or_default() } else { Vec::new() },
        )
    };
    let from_ms = now.timestamp_millis() + 5_000;
    let mut list: Vec<(i64, serde_json::Value)> = reminders
        .into_iter()
        .filter_map(|t| {
            let at = tasks_core::time::instant_ms(t.remind_at.as_deref()?)?;
            Some((at, serde_json::json!({ "kind": "reminder", "id": t.id, "title": tasks_core::plain_title(&t.title), "at": at, "remindAt": t.remind_at, "duration": duration_text(t.duration_minutes).unwrap_or_default() })))
        })
        .collect();
    list.extend(timed.into_iter().filter_map(|t| {
        let (at, end) = timed_span(&t)?;
        let minutes = (end - at) / 60_000;
        (at >= from_ms).then(|| {
            (at, serde_json::json!({ "kind": "start", "id": t.id, "title": tasks_core::plain_title(&t.title), "at": at, "remindAt": "", "duration": duration_text(Some(minutes)).unwrap_or_default(), "minutes": minutes }))
        })
    }));
    list.sort_by_key(|(at, _)| *at);
    let list: Vec<serde_json::Value> = list.into_iter().map(|(_, v)| v).take(MAX_SCHEDULED).collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())
}

/// The schedule last handed to Android, so an unchanged one isn't set again.
#[cfg(mobile)]
static LAST_SCHEDULE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

#[cfg(mobile)]
pub fn refresh(app: &AppHandle, st: &Arc<AppState>) {
    forget_plugin_alarms(app, st);
    let json = upcoming_json(st);
    {
        let mut last = crate::state::lock(&LAST_SCHEDULE);
        if *last == json {
            return;
        }
        *last = json.clone();
    }
    #[cfg(target_os = "android")]
    crate::android::schedule(app, &st.dir, json);
}

/// The notification ids the notification plugin scheduled, before the app
/// scheduled its own (android.rs). Cancelled once, so nothing fires twice.
#[cfg(mobile)]
const SCHEDULED_KEY: &str = "reminders_scheduled";

#[cfg(mobile)]
fn forget_plugin_alarms(app: &AppHandle, st: &AppState) {
    use tauri_plugin_notification::NotificationExt;

    let previous: Vec<i32> = tasks_core::db::get_state(&crate::state::lock(&st.db), SCHEDULED_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !previous.is_empty() {
        let _ = app.notification().cancel(previous);
        let _ = tasks_core::db::set_state(&crate::state::lock(&st.db), SCHEDULED_KEY, "[]");
    }
}

/// Mobile has no loop; scheduling is done by refresh().
#[cfg(mobile)]
pub async fn run(_app: AppHandle, _st: Arc<AppState>) {}
