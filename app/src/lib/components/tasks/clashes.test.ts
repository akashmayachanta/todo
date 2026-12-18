// Run: node --experimental-strip-types --test src/lib/components/tasks/clashes.test.ts
import { test } from 'node:test';
import assert from 'node:assert/strict';
// @ts-ignore Node needs the extension; svelte-check would rather it weren't there.
import { clashesOf, clashLabel } from './clashes.ts';
import type { Task } from '$lib/api';

const DAY = '2026-12-01';

function task(id: string, due_time: string | null, duration_minutes: number | null = null, extra: Partial<Task> = {}): Task {
	return {
		id, title: id, project_id: null, section_id: null, parent_id: null, description: null, priority: 4 as Task['priority'],
		due_date: DAY, due_time, duration_minutes, location: null, remind_at: null, recurrence: null,
		position: 0, completed_at: null, created_at: '', updated_at: '', ...extra,
	};
}
const ids = (m: Map<string, Task[]>, id: string) => (m.get(id) ?? []).map((t) => t.id).sort();

test('overlapping tasks clash with each other', () => {
	const m = clashesOf([task('A', '10:00', 60), task('B', '10:30')]);
	assert.deepEqual(ids(m, 'A'), ['B']);
	assert.deepEqual(ids(m, 'B'), ['A']);
});

test('touching ends do not clash', () => {
	const m = clashesOf([task('A', '10:00', 30), task('B', '10:30', 30)]);
	assert.equal(m.size, 0);
});

test('a task without a duration takes 30 minutes', () => {
	assert.deepEqual(ids(clashesOf([task('A', '10:00'), task('B', '10:20')]), 'A'), ['B']);
	assert.equal(clashesOf([task('A', '10:00'), task('B', '10:30')]).size, 0);
});

test('a short duration counts as is, not rounded up to 30 minutes', () => {
	assert.equal(clashesOf([task('A', '23:30', 24), task('B', '23:55', 66)]).size, 0);
	assert.deepEqual(ids(clashesOf([task('A', '23:30', 24), task('B', '23:50')]), 'A'), ['B']);
});

test('different dates do not clash', () => {
	const m = clashesOf([task('A', '10:00', 60), task('B', '10:00', 60, { due_date: '2026-12-02' })]);
	assert.equal(m.size, 0);
});

test('a parent and its subtask do not clash', () => {
	const m = clashesOf([task('P', '10:00', 120), task('S', '10:30', 30, { parent_id: 'P' })]);
	assert.equal(m.size, 0);
});

test('a done task does not clash', () => {
	const m = clashesOf([task('A', '10:00', 60, { completed_at: '2026-12-01T09:00:00Z' }), task('B', '10:30')]);
	assert.equal(m.size, 0);
});

test('a long task clashes with every task inside it', () => {
	const m = clashesOf([task('A', '09:00', 180), task('B', '09:30'), task('C', '11:00')]);
	assert.deepEqual(ids(m, 'A'), ['B', 'C']);
	assert.deepEqual(ids(m, 'C'), ['A']);
});

test('label names the first and counts the rest', () => {
	assert.equal(clashLabel([task('B', null)], (s) => s), 'Clashes with "B"');
	assert.equal(clashLabel([task('B', null), task('C', null), task('D', null)], (s) => s), 'Clashes with "B" and 2 more');
});
