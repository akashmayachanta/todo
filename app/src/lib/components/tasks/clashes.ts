// Timed tasks whose times overlap on the same day, so the UI can flag the plan as needing a look.
// Kept free of value imports so Node can run its tests (clashes.test.ts).
import type { Task } from '$lib/api';

/** A task without a duration is taken to last this long. A set duration counts as is, even if shorter. */
const DEFAULT_SPAN = 30;
const DAY_END = 24 * 60;

function minutes(hhmm: string): number | null {
	const m = /^(\d{1,2}):(\d{2})/.exec(hhmm);
	return m ? Number(m[1]) * 60 + Number(m[2]) : null;
}

/** Whether one is the other's parent: a subtask timed inside its task is planned, not a clash. */
function related(a: Task, b: Task): boolean {
	return a.parent_id === b.id || b.parent_id === a.id;
}

/**
 * Task id → the tasks it clashes with. Only open tasks with their own date and time count;
 * spans run from `due_time` for the task's duration (30 minutes if it has none), capped at midnight, and touching
 * ends don't clash.
 */
export function clashesOf(tasks: Task[]): Map<string, Task[]> {
	const spans: { task: Task; date: string; start: number; end: number }[] = [];
	for (const task of tasks) {
		if (task.completed_at || !task.due_date || !task.due_time) continue;
		const start = minutes(task.due_time);
		if (start == null) continue;
		const span = task.duration_minutes && task.duration_minutes > 0 ? task.duration_minutes : DEFAULT_SPAN;
		const end = Math.min(start + span, DAY_END);
		spans.push({ task, date: task.due_date, start, end });
	}
	spans.sort((a, b) => (a.date < b.date ? -1 : a.date > b.date ? 1 : a.start - b.start));

	const out = new Map<string, Task[]>();
	const add = (a: Task, b: Task) => {
		const list = out.get(a.id);
		if (list) list.push(b);
		else out.set(a.id, [b]);
	};
	// Sweep: `active` holds earlier spans on the same date that may still overlap.
	let active: typeof spans = [];
	for (const s of spans) {
		active = active.filter((a) => a.date === s.date && a.end > s.start);
		for (const a of active) {
			if (related(a.task, s.task)) continue;
			add(a.task, s.task);
			add(s.task, a.task);
		}
		active.push(s);
	}
	return out;
}

/** Tooltip for a clashing task: `Clashes with "B"`, or `… and 2 more`. */
export function clashLabel(others: Task[], plain: (text: string) => string): string {
	const first = `Clashes with "${plain(others[0].title)}"`;
	return others.length > 1 ? `${first} and ${others.length - 1} more` : first;
}
