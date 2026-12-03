// Run: node --experimental-strip-types --test src/lib/components/tasks/focusTimer.test.ts
import { test } from 'node:test';
import assert from 'node:assert/strict';
// @ts-ignore Node needs the extension; svelte-check would rather it weren't there.
import { clockText, focusState, slotsOf } from './focusTimer.ts';
import type { Task } from '$lib/api';

const DAY = '2026-12-01';
const MIN = 60_000;

function task(id: string, due_time: string | null, duration_minutes: number | null = null, extra: Partial<Task> = {}): Task {
	return {
		id, title: id, project_id: null, section_id: null, parent_id: null, description: null, priority: 4 as Task['priority'],
		due_date: DAY, due_time, duration_minutes, location: null, remind_at: null, recurrence: null,
		position: 0, completed_at: null, created_at: '', updated_at: '', ...extra,
	};
}
const at = (hhmm: string) => {
	const [h, m] = hhmm.split(':').map(Number);
	return new Date(2026, 11, 1, h, m);
};
const ids = (list: { task: Task }[]) => list.map((s) => s.task.id);
const nowIds = (s: ReturnType<typeof focusState>) => s.now.map((c) => c.slot.task.id);

test('running timed task shows as now', () => {
	const s = focusState([task('A', '10:00', 60)], at('10:20'));
	assert.deepEqual(nowIds(s), ['A']);
	assert.equal(s.now[0].phase, 'running');
	assert.equal(s.now[0].slot.end! - at('10:20').getTime(), 40 * MIN);
});

test('untimed task stays current until next timed starts', () => {
	const tasks = [task('U', '10:00'), task('T', '11:00', 30)];
	const a = focusState(tasks, at('10:30'));
	assert.deepEqual(nowIds(a), ['U']);
	assert.equal(a.now[0].phase, 'open');
	assert.deepEqual(ids(a.next), ['T']);
	const b = focusState(tasks, at('11:05'));
	assert.deepEqual(nowIds(b), ['T']);
	assert.equal(b.now[0].phase, 'running');
});

test('overrun task drops off and next waits', () => {
	const s = focusState([task('A', '10:00', 30), task('B', '11:00', 30)], at('10:45'));
	assert.deepEqual(nowIds(s), ['B']);
	assert.equal(s.now[0].phase, 'waiting');
	assert.deepEqual(s.next, []);
});

test('overlapping tasks both show, by start', () => {
	const s = focusState([task('A', '10:00', 120), task('B', '10:30', 30), task('C', '13:00', 30)], at('10:40'));
	assert.deepEqual(nowIds(s), ['A', 'B']);
	assert.ok(s.now.every((c) => c.phase === 'running'));
	assert.deepEqual(ids(s.next), ['C']);
});

test('next lists as many as asked', () => {
	const tasks = [task('A', '10:00', 30), task('B', '11:00', 30), task('C', '12:00', 30), task('D', '13:00', 30)];
	assert.deepEqual(ids(focusState(tasks, at('10:10')).next), ['B', 'C']);
	assert.deepEqual(ids(focusState(tasks, at('10:10'), 3).next), ['B', 'C', 'D']);
	assert.deepEqual(focusState(tasks, at('10:10'), 0).next, []);
});

test('ignores date-only, completed and subtasks', () => {
	const tasks = [
		task('D', null),
		task('C', '10:00', 30, { completed_at: '2026-12-01T09:00:00Z' }),
		task('S', '10:00', 30, { parent_id: 'P' }),
	];
	assert.deepEqual(slotsOf(tasks), []);
});

test('nothing scheduled', () => {
	const s = focusState([], at('10:00'));
	assert.deepEqual(s.now, []);
	assert.deepEqual(s.next, []);
});

test("yesterday's untimed task isn't current", () => {
	const s = focusState([task('Y', '09:00', null, { due_date: '2026-11-30' }), task('T', '11:00', 30)], at('10:00'));
	assert.deepEqual(nowIds(s), ['T']);
	assert.equal(s.now[0].phase, 'waiting');
});

test("tomorrow's task is next, not now", () => {
	const s = focusState([task('M', '09:00', 30, { due_date: '2026-12-02' })], at('10:00'));
	assert.deepEqual(s.now, []);
	assert.deepEqual(ids(s.next), ['M']);
});

test('clockText', () => {
	assert.equal(clockText(245_000), '4:05');
	assert.equal(clockText(18 * MIN + 42_000), '18:42');
	assert.equal(clockText(3_723_000), '1:02:03');
	assert.equal(clockText(-5), '0:00');
});

