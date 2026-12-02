# Focus timer (desktop) — design

Status: approved 2026-12-01

## Intent

A small always-on-top window on Windows that, when switched on in Settings, shows
the task scheduled for right now, a countdown when that task has a duration, and
the next task. It is a glanceable "what am I on" display driven by the schedule,
not a manual start/stop timer. No time tracking.

## Goals

- One setting turns the window on or off.
- Shows the current task, its remaining time (if it has a duration), and the next task.
- Moves on automatically when the current task's time is up.

## Non-goals / anti-goals

- No time tracking, no new DB columns, no sync, server or Android changes.
- No manual start/pause/stop controls.
- No tray menu entry.
- No new notification (existing progress toasts in `reminders.rs` already cover start/end).

## Approaches considered

1. **Floating timer window** (picked): a widget window like the pins. Visible over other apps.
2. Strip in the main window: simplest, but hidden when the main window is minimized.
3. Tray tooltip only: almost no UI, but you must hover to see it.

The user picked 1, and asked for it to be opt-in through a setting.

## Design

**Setting**: Settings → General, "Show focus timer". Stored per device in
`config.json` (`AppConfig`), like pins; not synced. On opens the window, off
closes it. Closing the window turns the setting off. Anything else that removes
the window must use `destroy()` so it doesn't flip the setting.

**Window**: new `widget/timer` route, opened from `widgets.rs` (async command,
since creating a window from a sync command deadlocks on Windows). Always on top,
skip taskbar, position and size remembered by the window-state plugin like pins.
Reopened on startup when the setting is on.

**Now**: among open tasks with a due date and time today:
- A timed task (due time + duration, same rule as `reminders::timed_span`) is
  current while `start <= now < end`. Shows `mm:ss left` (or `h:mm:ss`) and a progress bar.
- A task with a due time but no duration is current from its time until it is
  completed or the next timed task starts. No clock.
- When the current task's time is up, it drops off whether or not it was completed.
  The next task moves into Now at once; if its start is still ahead, it shows
  `starts in 12m`, then switches to the countdown at its start.

**Next**: the open task after the one in Now, with its start time.

**Empty**: "Nothing scheduled" plus the next task if there is one (e.g. tomorrow's).

**Data**: the window loads tasks the way pin windows do, reloads on
`tasks://changed` and `tasks://local-changed`, and ticks every second locally.
Titles are rendered with `LinkedText.svelte`.

## Left to the builder

- Exact choice when two tasks overlap (suggest: the one that started latest).
- Visual details, matching `widget.css` and the pin window style.
- Default window size (suggest ~320×110).

## Changes after review (2026-12-01)

- Only today's tasks can be Now; tasks on other days can only be Next.
- Overlapping timed tasks all show under Now, by start, each with its own countdown and bar.
- Next lists several upcoming tasks: Settings → Desktop "Next tasks to show", 0–5, default 2.
  Kept in localStorage (`tasks.focusTimer.next`) like pin colours; the timer hears changes
  through the `storage` event.
