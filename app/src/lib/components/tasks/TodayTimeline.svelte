<script lang="ts">
	import { onMount, type Snippet } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import type { Task } from '$lib/api';
	import { plainText } from '$lib/links';
	import { formatTime, timeRange } from '$lib/taskParse';
	import { byDue } from './shared';
	import type { PassiveDue } from './subtaskTimes';
	import { clashLabel } from './clashes';

	/**
	 * Today as an hourly timeline, one block per task: a task's subtasks fold into it (a
	 * count, opened with its chevron), and the block runs from the earliest of their times
	 * to the latest end. A line marks the current time. Overdue and untimed tasks sit in a
	 * strip above the hours.
	 */
	let { tasks, overdue, passiveOf, parentOf, clashOf = null, today, now, onopen, ontoggle, onschedule, overdueAction }: {
		/** Today's open tasks, subtasks too. */
		tasks: Task[];
		/** The overdue rows, shown in the strip. */
		overdue: Task[];
		/** The date and time a task shows, faded, when it hasn't its own. */
		passiveOf: (task: Task) => PassiveDue | null;
		parentOf: (task: Task) => Task | null;
		/** The tasks whose times overlap a task's (clashes.ts). */
		clashOf?: ((id: string) => Task[]) | null;
		today: string;
		now: Date;
		onopen: (task: Task) => void;
		ontoggle: (task: Task) => void;
		/** New times today ("HH:MM"), from a drop on the hours. */
		onschedule: (changes: { task: Task; time: string }[]) => void;
		/** Put at the end of the Overdue row (Reschedule), given the overdue rows. */
		overdueAction?: Snippet<[Task[]]>;
	} = $props();

	/** Height of one hour, in rem. */
	const HOUR = 4;
	/** A block without a duration takes this many minutes of space. */
	const MIN_SPAN = 30;

	const minutesOf = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5));
	const clock = (m: number) => `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`;

	type Sub = { task: Task; time: string | null; lent: boolean };
	type Block = { task: Task; subs: Sub[]; start: number; end: number; lane: number; lanes: number };

	/** A task's own time today, or the one its task's start lends it. */
	function timeOf(t: Task): { time: string; duration: number | null; lent: boolean } | null {
		if (t.due_time && t.due_date === today) return { time: t.due_time, duration: t.duration_minutes, lent: false };
		const p = t.due_time ? null : passiveOf(t);
		if (p && p.from === 'parent' && p.due_date === today) return { time: p.due_time, duration: p.duration_minutes, lent: true };
		return null;
	}

	/** What a block's task, or a subtask in it with its own time today, clashes with; '' when nothing. */
	function blockClash(b: Block): string {
		if (!clashOf) return '';
		const others = new Map<string, Task>();
		const own = [b.task, ...b.subs.filter((s) => !s.lent && s.task.due_time && s.task.due_date === today).map((s) => s.task)];
		for (const t of own) for (const o of clashOf(t.id)) others.set(o.id, o);
		return others.size ? clashLabel([...others.values()], plainText) : '';
	}

	let placed = $derived.by(() => {
		// Each task with the subtasks listed under it.
		const groups = new Map<string, { task: Task; subs: Task[] }>();
		for (const t of tasks) {
			const root = parentOf(t) ?? t;
			const g = groups.get(root.id) ?? { task: root, subs: [] };
			if (root !== t) g.subs.push(t);
			groups.set(root.id, g);
		}
		const timed: Block[] = [];
		const untimed: { task: Task; subs: Sub[] }[] = [];
		const range = (at: { time: string; duration: number | null }) => {
			const s = minutesOf(at.time);
			return [s, Math.min(s + Math.max(at.duration ?? 0, MIN_SPAN), 24 * 60)] as const;
		};
		for (const { task, subs } of groups.values()) {
			// A task with its own time keeps its slot: its subtasks timed outside it get blocks
			// of their own. Without one, it runs from its subtasks' first time to their last end.
			const own = timeOf(task);
			let [start, end] = own ? range(own) : [Infinity, -Infinity];
			const list: Sub[] = [];
			for (const s of subs) {
				const at = timeOf(s);
				if (at) {
					const [s0, s1] = range(at);
					if (own && (s0 < start || s0 >= end)) {
						timed.push({ task: s, subs: [], start: s0, end: s1, lane: 0, lanes: 1 });
						continue;
					}
					start = Math.min(start, s0);
					end = Math.max(end, s1);
				}
				list.push({ task: s, time: at?.time ?? null, lent: at?.lent ?? false });
			}
			list.sort((a, b) => (a.time ?? '99').localeCompare(b.time ?? '99') || byDue(a.task, b.task));
			if (start === Infinity) untimed.push({ task, subs: list });
			else timed.push({ task, subs: list, start, end, lane: 0, lanes: 1 });
		}
		timed.sort((a, b) => a.start - b.start || b.end - a.end || byDue(a.task, b.task));
		// Overlapping blocks share the width: each takes the first free lane of its cluster.
		let cluster: Block[] = [];
		let clusterEnd = -1;
		const close = () => {
			const lanes = Math.max(1, ...cluster.map((b) => b.lane + 1));
			for (const b of cluster) b.lanes = lanes;
			cluster = [];
		};
		for (const b of timed) {
			if (b.start >= clusterEnd) close();
			const laneEnds: number[] = [];
			for (const c of cluster) laneEnds[c.lane] = Math.max(laneEnds[c.lane] ?? 0, c.end);
			let lane = 0;
			while (laneEnds[lane] !== undefined && laneEnds[lane] > b.start) lane++;
			b.lane = lane;
			cluster.push(b);
			clusterEnd = Math.max(clusterEnd, b.end);
		}
		close();
		return { timed, untimed: untimed.sort((a, b) => byDue(a.task, b.task)) };
	});

	let nowMinutes = $derived(now.getHours() * 60 + now.getMinutes());
	/**
	 * The hours shown: from the earlier of now and the first task to the later of the last
	 * task's end and now, with an hour's room either side to drop a task in.
	 */
	let firstHour = $derived(Math.max(0, Math.min(Math.floor(nowMinutes / 60), ...placed.timed.map((b) => Math.floor(b.start / 60))) - 1));
	let lastHour = $derived(Math.min(24, Math.max(Math.floor(nowMinutes / 60) + 1, ...placed.timed.map((b) => Math.ceil(b.end / 60))) + 1));
	let hours = $derived(Array.from({ length: lastHour - firstHour }, (_, i) => firstHour + i));
	const top = (minutes: number) => ((minutes - firstHour * 60) / 60) * HOUR;
	/** "9 am", "12 pm": the hour alone, in the locale's clock. */
	const hourLabel = (h: number) => new Date(2000, 0, 1, h).toLocaleTimeString(undefined, { hour: 'numeric' });

	/** The blocks with their subtasks open. */
	const opened = new SvelteSet<string>();
	const toggleOpen = (id: string) => (opened.has(id) ? opened.delete(id) : opened.add(id));

	/** "4 subtasks · all 1:00 pm", or "4 subtasks · 4:00 – 5:30 pm". */
	function subSummary(subs: Sub[]): string {
		const times = [...new Set(subs.map((s) => s.time).filter((t): t is string => !!t))].sort();
		const n = `${subs.length} subtask${subs.length === 1 ? '' : 's'}`;
		if (!times.length) return n;
		if (times.length === 1) return `${n} · ${subs.length > 1 ? 'all ' : ''}${formatTime(times[0])}`;
		return `${n} · ${formatTime(times[0])} – ${formatTime(times[times.length - 1])}`;
	}

	// ── Dragging onto a half-hour slot ─────────────────────────────────────────

	const SLOT = 30;
	const LAST_SLOT = 24 * 60 - SLOT;
	let grid = $state<HTMLElement | null>(null);
	/**
	 * What is being dragged: a block (its task and the subtasks with their own times move
	 * together) or one task. `start` is where it sits now (null when untimed), `span` its
	 * height in minutes and `grab` how far below its top it was picked up, in minutes.
	 */
	let drag = $state<{ tasks: Task[]; start: number | null; span: number; grab: number } | null>(null);
	/** The slot it would land on. */
	let slot = $state<number | null>(null);

	const ownTimeToday = (t: Task) => !!t.due_time && t.due_date === today;

	function startDrag(e: DragEvent, tasks: Task[], start: number | null, span: number) {
		e.stopPropagation();
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const pxPerMinute = grid ? grid.getBoundingClientRect().height / (hours.length * 60) : 1;
		drag = { tasks, start, span, grab: start === null ? 0 : (e.clientY - box.top) / pxPerMinute };
		e.dataTransfer?.setData('text/plain', tasks[0].id);
		if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
	}

	/** The block being dragged, faded meanwhile. */
	let draggedBlock = $state<string | null>(null);

	function endDrag() {
		drag = null;
		slot = null;
		draggedBlock = null;
	}

	function overGrid(e: DragEvent) {
		if (!drag || !grid) return;
		e.preventDefault();
		if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
		const box = grid.getBoundingClientRect();
		const minutes = firstHour * 60 + ((e.clientY - box.top) / box.height) * hours.length * 60 - drag.grab;
		slot = Math.min(LAST_SLOT, Math.max(0, Math.round(minutes / SLOT) * SLOT));
	}

	function leaveGrid(e: DragEvent) {
		if (!grid?.contains(e.relatedTarget as Node | null)) slot = null;
	}

	function dropOnGrid(e: DragEvent) {
		e.preventDefault();
		const d = drag, to = slot;
		endDrag();
		if (!d || to === null || to === d.start) return;
		// A block moves by the same amount throughout; a single task goes to the slot.
		const moved = d.start === null || d.tasks.length === 1
			? [{ task: d.tasks[0], time: clock(to) }]
			: d.tasks.map((t) => ({ task: t, time: clock(Math.min(LAST_SLOT, Math.max(0, minutesOf(t.due_time!) + to - d.start!))) }));
		onschedule(moved.filter((m) => m.task.due_time !== m.time || m.task.due_date !== today));
	}

	/** A block's drag: its task (when it has its own time) and its subtasks with their own times. */
	function dragBlock(e: DragEvent, b: Block) {
		const own = [b.task, ...b.subs.map((s) => s.task)].filter(ownTimeToday);
		startDrag(e, own.length ? own : [b.task], own.length ? b.start : null, b.end - b.start);
		draggedBlock = b.task.id;
	}

	let nowLine = $state<HTMLElement | null>(null);
	onMount(() => nowLine?.scrollIntoView({ block: 'center' }));
</script>

{#snippet check(task: Task)}
	<button
		type="button"
		class="task-check task-check-sm"
		data-priority={task.priority}
		aria-pressed="false"
		aria-label={`Complete "${plainText(task.title)}"`}
		onclick={() => ontoggle(task)}
	>
		<svg aria-hidden="true" class="task-check-tick" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="3" d="M5 13l4 4L19 7" /></svg>
	</button>
{/snippet}

{#snippet chip(task: Task, past: boolean, count: number)}
	<div
		class="tcal-chip"
		class:tcal-chip-overdue={past}
		class:tcal-chip-dragging={drag?.tasks[0].id === task.id}
		role="listitem"
		draggable="true"
		ondragstart={(e) => startDrag(e, [task], null, SLOT)}
		ondragend={endDrag}
		title="Drag onto the hours to give it a time today"
	>
		{@render check(task)}
		<button type="button" class="tcal-chip-title" onclick={() => onopen(task)} title={plainText(task.title)}>
			{plainText(task.title)}{#if count}<span class="tcal-chip-icon"> · {count} sub</span>{/if}
		</button>
	</div>
{/snippet}

<div class="ttl">
	{#if overdue.length || placed.untimed.length}
		<div class="ttl-strip">
			{#if overdue.length}
				<div class="ttl-strip-row">
					<span class="ttl-strip-label ttl-strip-label-overdue">Overdue</span>
					<div class="tcal-tray-list" role="list">
						{#each overdue as task (task.id)}{@render chip(task, true, 0)}{/each}
					</div>
					{@render overdueAction?.(overdue)}
				</div>
			{/if}
			{#if placed.untimed.length}
				<div class="ttl-strip-row">
					<span class="ttl-strip-label">Any time</span>
					<div class="tcal-tray-list" role="list">
						{#each placed.untimed as g (g.task.id)}{@render chip(g.task, false, g.subs.length)}{/each}
					</div>
				</div>
			{/if}
		</div>
	{/if}

	<div
		class="ttl-grid"
		style:height="{hours.length * HOUR}rem"
		role="group"
		aria-label="Today's timed tasks"
		bind:this={grid}
		ondragover={overGrid}
		ondragleave={leaveGrid}
		ondrop={dropOnGrid}
	>
		{#each hours as h (h)}
			<div class="ttl-hour" style:top="{top(h * 60)}rem">
				<span class="ttl-hour-label">{hourLabel(h)}</span>
			</div>
		{/each}

		<div class="ttl-lane-area">
			{#each placed.timed as b (b.task.id)}
				{@const open = opened.has(b.task.id)}
				{@const short = b.end - b.start < 50 && !open}
				{@const clash = blockClash(b)}
				<div
					class="ttl-block"
					class:ttl-block-clash={!!clash}
					class:ttl-block-past={b.end <= nowMinutes}
					class:ttl-block-short={short}
					class:ttl-block-open={open}
					class:tcal-chip-dragging={draggedBlock === b.task.id}
					data-priority={b.task.priority}
					role="listitem"
					draggable="true"
					ondragstart={(e) => dragBlock(e, b)}
					ondragend={endDrag}
					style:top="{top(b.start)}rem"
					style:min-height="calc({((b.end - b.start) / 60) * HOUR}rem - 3px)"
					style:height={open ? 'auto' : `calc(${((b.end - b.start) / 60) * HOUR}rem - 3px)`}
					style:left="{(b.lane / b.lanes) * 100}%"
					style:width="calc({100 / b.lanes}% - 6px)"
				>
					<div class="ttl-block-head">
						{@render check(b.task)}
						<button type="button" class="ttl-block-title" onclick={() => onopen(b.task)} title={b.task.parent_id ? `${plainText(b.task.title)}, a subtask of "${plainText(parentOf(b.task)?.title ?? '')}"` : plainText(b.task.title)}>{#if b.task.parent_id}<span class="tcal-chip-icon" aria-label="Sub-task">↳ </span>{/if}{plainText(b.task.title)}</button>
						<span class="ttl-block-time" title={clash || undefined} aria-label={clash ? `${timeRange(clock(b.start), b.end - b.start > MIN_SPAN || b.task.duration_minutes ? b.end - b.start : null)}. ${clash}` : undefined}>{timeRange(clock(b.start), b.end - b.start > MIN_SPAN || b.task.duration_minutes ? b.end - b.start : null)}</span>
					</div>
					{#if b.subs.length}
						<button type="button" class="ttl-subs-toggle" aria-expanded={open} onclick={() => toggleOpen(b.task.id)}>
							<svg aria-hidden="true" class="ttl-chevron" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M9 5l7 7-7 7" /></svg>
							{subSummary(b.subs)}
						</button>
						{#if open}
							<ul class="ttl-subs">
								{#each b.subs as s (s.task.id)}
									<li
										class="ttl-sub"
										draggable="true"
										ondragstart={(e) => startDrag(e, [s.task], s.time && !s.lent ? minutesOf(s.time) : null, SLOT)}
										ondragend={endDrag}
									>
										{@render check(s.task)}
										<span class="ttl-sub-time" class:tcal-chip-time-lent={s.lent}>{s.time ? formatTime(s.time) : ''}</span>
										<button type="button" class="ttl-sub-title" onclick={() => onopen(s.task)} title={plainText(s.task.title)}>{plainText(s.task.title)}</button>
									</li>
								{/each}
							</ul>
						{/if}
					{/if}
				</div>
			{/each}

			{#if drag && slot !== null}
				<div class="ttl-drop" style:top="{top(slot)}rem" style:height="{(Math.max(drag.span, SLOT) / 60) * HOUR}rem">
					<span class="ttl-drop-time">{formatTime(clock(slot))}</span>
				</div>
			{/if}

			<div class="ttl-now" style:top="{top(nowMinutes)}rem" bind:this={nowLine}>
				<span class="ttl-now-label">{formatTime(clock(nowMinutes))}</span>
			</div>
		</div>
	</div>
</div>
