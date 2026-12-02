// The focus timer's choice of task (routes/widget/timer): what is on now, and what's next.
// Kept free of value imports so Node can run its tests (focusTimer.test.ts).
import type { Task } from '$lib/api';

/** A scheduled task: start and end in ms. `end` is null for a task without a duration. */
export type Slot = { task: Task; start: number; end: number | null };

/** running: inside its time; waiting: starts later; open: a task without a duration that has begun. */
export type Current = { slot: Slot; phase: 'running' | 'waiting' | 'open' };

/** `now` is every task running at once (overlaps), by start, or one waiting or open task, or none. */
export type FocusState = { now: Current[]; next: Slot[] };

/** How many upcoming tasks the timer lists: Settings → Desktop, kept on this device. */
export const NEXT_COUNT_KEY = 'tasks.focusTimer.next';
export const NEXT_COUNT_DEFAULT = 2;
export const NEXT_COUNT_MAX = 5;

export function loadNextCount(): number {
	try {
		const n = Number(localStorage.getItem(NEXT_COUNT_KEY));
		return localStorage.getItem(NEXT_COUNT_KEY) !== null && Number.isInteger(n) && n >= 0 && n <= NEXT_COUNT_MAX ? n : NEXT_COUNT_DEFAULT;
	} catch {
		return NEXT_COUNT_DEFAULT;
	}
}

export function saveNextCount(n: number) {
	try {
		localStorage.setItem(NEXT_COUNT_KEY, String(n));
	} catch {
		// Private storage off: the default stays.
	}
}

/** Open top-level tasks with a due date and time, by start. Same rule as reminders::timed_span. */
export function slotsOf(tasks: Task[]): Slot[] {
	const slots: Slot[] = [];
	for (const task of tasks) {
		if (task.completed_at || task.parent_id !== null || !task.due_date || !task.due_time) continue;
		const [y, mo, d] = task.due_date.split('-').map(Number);
		const [h, mi] = task.due_time.split(':').map(Number);
		const start = new Date(y, mo - 1, d, h, mi).getTime();
		if (Number.isNaN(start)) continue;
		const minutes = task.duration_minutes && task.duration_minutes > 0 ? task.duration_minutes : null;
		slots.push({ task, start, end: minutes === null ? null : start + minutes * 60_000 });
	}
	return slots.sort((a, b) => a.start - b.start);
}

/** What the timer shows at `at`. A timed task that has run out drops off, done or not. */
export function focusState(tasks: Task[], at: Date, nextCount = NEXT_COUNT_DEFAULT): FocusState {
	const t = at.getTime();
	const all = slotsOf(tasks);
	const live = all.filter((s) => s.end === null || s.end > t);
	// Only today's tasks are "now"; an older or later one can still be next.
	const pad = (n: number) => String(n).padStart(2, '0');
	const today = `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
	const todays = live.filter((s) => s.task.due_date === today);

	let now: Current[] = [];

	const running = todays.filter((s) => s.end !== null && s.start <= t);
	if (running.length) {
		now = running.map((slot) => ({ slot, phase: 'running' }));
	} else {
		// The latest untimed task that has begun, unless a timed task started after it.
		const begun = todays.filter((s) => s.end === null && s.start <= t);
		const last = begun[begun.length - 1];
		if (last && !all.some((s) => s.end !== null && s.start > last.start && s.start <= t)) {
			now = [{ slot: last, phase: 'open' }];
		} else {
			const upcoming = todays.find((s) => s.start > t);
			if (upcoming) now = [{ slot: upcoming, phase: 'waiting' }];
		}
	}

	const shown = new Set(now.map((c) => c.slot));
	const next = live.filter((s) => !shown.has(s) && s.start > t).slice(0, Math.max(0, nextCount));
	return { now, next };
}

/** "4:05", "18:42", "1:02:03". */
export function clockText(ms: number): string {
	const total = Math.max(0, Math.floor(ms / 1000));
	const h = Math.floor(total / 3600);
	const m = Math.floor((total % 3600) / 60);
	const s = total % 60;
	const pad = (n: number) => String(n).padStart(2, '0');
	return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}
