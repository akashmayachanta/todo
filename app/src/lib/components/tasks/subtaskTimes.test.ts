// Run: node --experimental-strip-types --test src/lib/components/tasks/subtaskTimes.test.ts
import { test } from 'node:test';
import assert from 'node:assert/strict';
// @ts-ignore Node needs the extension; svelte-check would rather it weren't there.
import { passiveDue, subtaskTimes } from './subtaskTimes.ts';
import type { Task } from '$lib/api';

function sub(id: string, position: number, duration_minutes: number | null, extra: Partial<Task> = {}): Task {
	return {
		id, title: id, project_id: null, section_id: null, parent_id: 'P', description: null, priority: 4 as Task['priority'],
		due_date: null, due_time: null, duration_minutes, location: null, remind_at: null, recurrence: null,
		position, completed_at: null, created_at: '', updated_at: '', ...extra,
	};
}
const parent = { due_date: '2026-12-03', due_time: '10:00' };

test('open undated subtasks take times back to back, in order', () => {
	const subs = [
		sub('b', 2, 15),
		sub('a', 1, 30),
		sub('done', 0, 30, { completed_at: 'x' }),
		sub('own', 3, 30, { due_date: '2026-12-05', due_time: '09:00' }),
		sub('untimed', 4, null),
		sub('last', 5, 30),
	];
	const times = subtaskTimes(parent, subs).map((t) => [t.task.id, t.due_time]);
	assert.deepEqual(times, [['a', '10:00'], ['b', '10:30'], ['untimed', '10:45'], ['last', '10:45']]);
});

test('no start time, no times', () => {
	assert.deepEqual(subtaskTimes({ due_date: '2026-12-03', due_time: null }, [sub('a', 0, 30)]), []);
});

test('runs past midnight into the next day', () => {
	const [, b] = subtaskTimes({ due_date: '2026-12-03', due_time: '23:30' }, [sub('a', 0, 45), sub('b', 1, 15)]);
	assert.equal(b.due_date, '2026-12-04');
	assert.equal(b.due_time, '00:15');
});

test('passiveDue: an undated subtask takes its place in its task\'s run', () => {
	const p = sub('P', 0, null, { parent_id: null, due_date: '2026-12-03', due_time: '10:00' });
	const subs = [sub('a', 0, 30), sub('b', 1, 15), sub('own', 2, 30, { due_date: '2026-12-05', due_time: '09:00' })];
	assert.deepEqual(passiveDue(subs[1], p, subs), { due_date: '2026-12-03', due_time: '10:30', duration_minutes: 15, from: 'parent' });
	assert.equal(passiveDue(subs[2], p, subs), null);
	assert.equal(passiveDue(p, null, subs), null);
});

test('passiveDue: a task without a time takes its earliest timed subtask\'s, and lends it to no other', () => {
	const p = sub('P', 0, null, { parent_id: null, due_date: '2026-12-03' });
	const subs = [
		sub('late', 0, 30, { due_date: '2026-12-04', due_time: '09:00' }),
		sub('early', 1, 45, { due_date: '2026-12-03', due_time: '14:00' }),
		sub('none', 2, 15),
	];
	assert.deepEqual(passiveDue(p, null, subs), { due_date: '2026-12-03', due_time: '14:00', duration_minutes: 45, from: 'subtask' });
	assert.equal(passiveDue(subs[2], p, subs), null);
});
