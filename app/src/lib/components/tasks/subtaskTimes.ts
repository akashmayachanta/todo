// When a task's subtasks fall, worked out from its start time: shown in the task modal and
// the focus timer. Nothing here is saved. Kept free of value imports so Node can run its tests.
import type { Task } from '$lib/api';

/** A subtask's place in its task's time: date "2026-12-03", time "10:30", start and end in ms. */
export type SubtaskTime = { task: Task; due_date: string; due_time: string; start: number; end: number };

const pad = (n: number) => String(n).padStart(2, '0');

/** A date and time shown for a task that hasn't one of its own, faded; never saved. */
export type PassiveDue = { due_date: string; due_time: string; duration_minutes: number | null; from: 'parent' | 'subtask' };

/**
 * The date and time a task shows when it hasn't its own, or null:
 * - a subtask without a date takes its place in its task's run of times (subtaskTimes);
 * - a task without a start time takes its earliest open subtask's own date and time.
 *   That's shown on the task only; it doesn't lend times to its other subtasks.
 * `parent` is a subtask's task, `subtasks` a task's subtasks or a subtask's siblings (done ones may be in).
 */
export function passiveDue(task: Task, parent: Task | null, subtasks: Task[]): PassiveDue | null {
	if (task.completed_at) return null;
	if (task.parent_id !== null) {
		if (task.due_date || !parent) return null;
		const lent = subtaskTimes(parent, subtasks).find((t) => t.task.id === task.id);
		return lent ? { due_date: lent.due_date, due_time: lent.due_time, duration_minutes: task.duration_minutes ?? null, from: 'parent' } : null;
	}
	if (task.due_time) return null;
	const first = subtasks
		.filter((s) => !s.completed_at && s.due_date && s.due_time)
		.sort((a, b) => `${a.due_date} ${a.due_time}`.localeCompare(`${b.due_date} ${b.due_time}`))[0];
	return first ? { due_date: first.due_date!, due_time: first.due_time!, duration_minutes: first.duration_minutes ?? null, from: 'subtask' } : null;
}

/**
 * A task with a date and a start time lends times to its open subtasks that have no date
 * of their own: back to back from its start, in list order, each taking its duration (one
 * without a duration starts where the last ended and takes none). A subtask with its own
 * date keeps it and takes no share. Empty when the task has no start time.
 */
export function subtaskTimes(parent: Pick<Task, 'due_date' | 'due_time'>, subtasks: Task[]): SubtaskTime[] {
	if (!parent.due_date || !parent.due_time) return [];
	const [y, mo, d] = parent.due_date.split('-').map(Number);
	const [h, mi] = parent.due_time.split(':').map(Number);
	let at = new Date(y, mo - 1, d, h, mi).getTime();
	if (Number.isNaN(at)) return [];
	return subtasks
		.filter((s) => !s.completed_at && !s.due_date)
		.sort((a, b) => a.position - b.position || a.id.localeCompare(b.id))
		.map((task) => {
			const start = at;
			at += (task.duration_minutes && task.duration_minutes > 0 ? task.duration_minutes : 0) * 60_000;
			const s = new Date(start);
			return {
				task,
				due_date: `${s.getFullYear()}-${pad(s.getMonth() + 1)}-${pad(s.getDate())}`,
				due_time: `${pad(s.getHours())}:${pad(s.getMinutes())}`,
				start,
				end: at,
			};
		});
}
