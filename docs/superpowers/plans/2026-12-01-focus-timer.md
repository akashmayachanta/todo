# Focus Timer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An opt-in, always-on-top desktop window showing the task scheduled now, its countdown when it has a duration, and the next task.

**Architecture:** A pure TS module picks Now/Next from the open tasks and a clock. A new `widget/timer` route renders it and ticks every second. Rust adds a `focus_timer` flag to Settings → Desktop (`DesktopPrefs` in config.json) and opens/closes the `focus-timer` window from `widgets.rs`.

**Tech Stack:** Tauri 2 (Rust), SvelteKit with Svelte 5 runes, TypeScript; tests via Node's built-in runner (`node --experimental-strip-types --test`, Node 26 present).

**Spec:** `docs/superpowers/specs/2026-12-01-focus-timer-design.md`

## Global Constraints

- Desktop only (Windows). Nothing changes in `core/`, migrations, server, sync or Android.
- The setting lives in `DesktopPrefs` (config.json), per device, not synced. Default off.
- Window label `focus-timer`; route `widget/timer`. Closing the window turns the setting off; other removals use `destroy()`.
- Creating a window from a sync Tauri command deadlocks on Windows: any command that opens the window must be `async`.
- Titles render with `LinkedText.svelte`; `plainText()` where a link can't go (aria, `title=`).
- Don't build (`tauri build`, `npm run build`, `cargo build`). Allowed checks: `npm run check` in `app/`, `cargo check -p tasks-app` from PowerShell.
- Don't commit; the user commits. "Checkpoint" steps below mean: stop and list changed files.

## Review Focus

1. A task due today with a due time but **no duration** before a timed task: it stays Now until the timed task starts. (Test in Task 1.)
2. **Overrun**: a timed task whose end has passed and isn't completed drops off; Next moves into Now with `starts in`. (Test in Task 1.)
3. **Overlapping** timed tasks: Now is the one that started latest. (Test in Task 1.)
4. Tasks with a due **date but no time**, and **subtasks/completed** tasks, never show. (Test in Task 1.)
5. **Sign out / sign in**: the window is destroyed on sign-out without flipping the setting, and reopens on sign-in. (Manual check in Task 3.)

---

### Task 1: Now/Next selection (pure TS)

**Files:**
- Create: `app/src/lib/components/tasks/focusTimer.ts`
- Test: `app/src/lib/components/tasks/focusTimer.test.ts`

**Interfaces:**
- Consumes: `Task` type from `$lib/api` — use `import type` only, so Node can strip it. The test builds plain objects with `id, title, parent_id, due_date, due_time, duration_minutes, completed_at`.
- Produces:
  ```ts
  export type Slot = { task: Task; start: number; end: number | null }; // ms; end null = no duration
  export type FocusState = {
    now: Slot | null;
    phase: 'running' | 'waiting' | 'open' | 'none'; // running: start<=t<end; waiting: start>t; open: untimed current; none: nothing
    next: Slot | null;
  };
  export function slotsOf(tasks: Task[]): Slot[];            // open, top-level, due_date+due_time set; sorted by start
  export function focusState(tasks: Task[], at: Date): FocusState;
  export function clockText(ms: number): string;             // "4:05", "18:42", "1:02:03"; floors to seconds; negative -> "0:00"
  ```
  Start = local `due_date` + `due_time` (`YYYY-MM-DD`, `HH:MM`), matching `reminders::timed_span`.

**Rule for `focusState` (the algorithm):**
1. `slots = slotsOf(tasks)`; drop timed slots with `end <= at`.
2. Running = timed slots with `start <= at < end`; if any, Now is the one with the latest `start` (phase `running`).
3. Else an untimed slot with `start <= at` is Now (`open`) if no timed slot starts between its start and `at`; take the latest such.
4. Else Now = first slot with `start > at` (`waiting`) — this is the "switch to next straight away" after a task ends.
5. Else `none`.
6. Next = first slot after Now in start order (excluding Now); when phase is `none`, `next` is null.

- [ ] **Step 1: Write the failing tests** in `focusTimer.test.ts` using `node:test` and `node:assert/strict`, with tasks on a fixed local date `2026-12-01`:
  - `running timed task shows as now`: A 10:00 dur 60, at 10:20 → `phase 'running'`, `now.task.id 'A'`, `now.end - at === 40*60_000`.
  - `untimed task stays current until next timed starts`: U 10:00 no duration, T 11:00 dur 30; at 10:30 → `open`, now U, next T; at 11:05 → `running`, now T.
  - `overrun task drops off and next waits`: A 10:00 dur 30, B 11:00 dur 30; at 10:45 → `waiting`, now B, `next null`.
  - `overlap picks latest start`: A 10:00 dur 120, B 10:30 dur 30; at 10:40 → `now.task.id === 'B'`, `phase 'running'`.
  - `ignores date-only, completed and subtasks`: date-only D, completed C, subtask S with times → `slotsOf` returns `[]`.
  - `nothing scheduled`: empty list → `phase 'none'`, now null, next null.
  - `clockText`: `clockText(245_000) === '4:05'`, `clockText(3_723_000) === '1:02:03'`, `clockText(-5) === '0:00'`.

- [ ] **Step 2: Run to verify it fails**
  Run (in `app/`): `node --experimental-strip-types --test src/lib/components/tasks/focusTimer.test.ts`
  Expected: FAIL, cannot find module `./focusTimer.ts`. (Test imports `./focusTimer.ts` with the extension.)

- [ ] **Step 3: Implement `slotsOf`, `focusState`, `clockText`** in `focusTimer.ts` per the rule above. Only `import type` from `$lib/api`, so Node can run it. If `npm run check` rejects the test's `./focusTimer.ts` import, exclude `src/**/*.test.ts` in `app/tsconfig.json` rather than changing compiler options.

- [ ] **Step 4: Run tests to verify they pass** — same command, expected: all pass. Then `npm run check` in `app/`: 0 errors.

- [ ] **Step 5: Checkpoint** — list the two new files.

---

### Task 2: Setting and window in Rust

**Files:**
- Modify: `app/src-tauri/src/state.rs` (`DesktopPrefs`: add `pub focus_timer: bool`, default `false`)
- Modify: `app/src-tauri/src/desktop.rs` (`DesktopSettings.focus_timer: bool`; `get` reads it; `set` saves it and calls `widgets::set_focus_timer(app, on)` after saving config)
- Modify: `app/src-tauri/src/widgets.rs` (timer window functions; `close_windows` also destroys it)
- Modify: `app/src-tauri/src/commands.rs` (`app_desktop_set` becomes `pub async fn`; after sign-in `reopen_pins` also reopens the timer)
- Modify: `app/src-tauri/src/lib.rs` only if `widgets::setup` needs no change — `setup` already calls `reopen_pins`; reopen the timer there too.

**Interfaces:**
- Produces (in `widgets.rs`):
  ```rust
  pub const TIMER: &str = "focus-timer";
  /// Opens or destroys the timer window to match the setting. Doesn't save config.
  pub fn set_focus_timer(app: &AppHandle, on: bool) -> Result<(), String>;
  /// Opens the timer if the setting is on and the app is signed in (like reopen_pins).
  pub fn reopen_timer(app: &AppHandle);
  ```
- Produces (JSON for Settings): `DesktopSettings` gains `focus_timer: boolean`.

- [ ] **Step 1: Add the field** to `DesktopPrefs` (and its `Default`: `focus_timer: false`) and to `DesktopSettings`; wire `get`/`set`. `#[serde(default)]` on `DesktopPrefs` keeps old config.json files loading.

- [ ] **Step 2: Window builder** `open_timer_window(app, focus: bool)`: label `TIMER`, `WebviewUrl::App("widget/timer".into())`, title "Focus timer", `inner_size(320.0, 120.0)`, `min_inner_size(240.0, 90.0)`, no decorations, always on top, skip taskbar, not maximizable. If it exists, show it. On `CloseRequested`, set `config.desktop.focus_timer = false` and save (mirror `forget_pin`). Don't add `TIMER` to `UNTRACKED_WINDOWS`, so window-state remembers its position and size; `close_windows` saves `PIN_STATE` first, which covers it.

- [ ] **Step 3: `set_focus_timer`**: on → `open_timer_window(app, true)` if signed in (`config.server.is_some() && st.token().is_some()`); off → `destroy()` the window if present. `close_windows`: `destroy()` the `TIMER` window too. Call `reopen_timer` next to each `reopen_pins` call (`widgets::setup`, sign-in in `commands.rs:293`).

- [ ] **Step 4: Make `app_desktop_set` async** (signature `pub async fn app_desktop_set(app: AppHandle, st: St<'_>, data: serde_json::Value)`, following how `app_pin_open` is declared). It opens a window now.

- [ ] **Step 5: Verify** from PowerShell at the repo root: `cargo check -p tasks-app`. Expected: no errors. (Doesn't cover runtime window behavior.)

- [ ] **Step 6: Checkpoint** — list changed Rust files.

---

### Task 3: Timer page and the Settings switch

**Files:**
- Create: `app/src/routes/widget/timer/+page.svelte`
- Modify: `app/src/app/SettingsDialog.svelte` (`DesktopSettings` type at ~line 249 gains `focus_timer: boolean`; a new switch in the Desktop section)
- Modify: `app/src/routes/widget/widget.css` (timer styles, prefixed `.timer-`)

**Interfaces:**
- Consumes: `focusState`, `clockText`, `Slot`, `FocusState` from Task 1; Tauri `app_desktop_set` with `focus_timer` from Task 2; `api.tasks.list()` (open tasks only), `onTasksChanged`, `showTask` from `$shell/widgets`, `LinkedText.svelte`, `plainText()`.

- [ ] **Step 1: Settings switch.** Add a `set-group` labelled "Focus timer" after "Startup" with one `set-toggle`:
  - Label: `Show focus timer`
  - Hint: `A small window on top of other apps with the task scheduled now, its time left and what's next.`
  - `onchange={(e) => saveDesktop({ focus_timer: e.currentTarget.checked })}`
  - When the window is closed with its ✕, the next `app_desktop_get` shows it off. Reloading `desktop` when Settings opens is enough.

- [ ] **Step 2: Timer page.** Follow the pin page's structure (`widget/pin/+page.svelte`): load with `api.tasks.list()` in `onMount`, subscribe with `onTasksChanged(load)`, and import `../../tasks/tasks.css` and `../widget.css`. Use `$state now = new Date()` with `setInterval(..., 1000)`, and `$derived state = focusState(tasks, now)`. Layout:
  - Drag region on the whole window (`data-tauri-drag-region`), plus a close ✕ that calls `getCurrentWindow().close()`.
  - **NOW** row: a title through `LinkedText` (clicking it calls `showTask(id)`), then by phase: `running` → `{clockText(end-now)} left` and a progress bar `(now-start)/(end-start)`; `waiting` → `starts in {clockText(start-now)}`; `open` → `since {due_time}`.
  - **NEXT** row: the title and `due_time`, plus the day label when it isn't today (use `dayLabel` from `$lib/taskParse`).
  - `none` → `Nothing scheduled`.
  - Set the `aria-label` on the progress bar with `plainText(title)`.

- [ ] **Step 3: Verify** with `npm run check` in `app/` (expect 0 errors), then rerun the Task 1 tests.

- [ ] **Step 4: Manual check (the user runs the desktop build):**
  - Turning the switch on opens the window; turning it off closes it.
  - The ✕ turns the setting off.
  - A task due now with 2 min duration counts down, then the window moves on to the next task.
  - Moving the window and restarting the app keeps its position.
  - Signing out removes the window; signing in brings it back; the setting stays on.

- [ ] **Step 5: Checkpoint** — list the changed files and the build command the user runs (`build-windows.bat`).
