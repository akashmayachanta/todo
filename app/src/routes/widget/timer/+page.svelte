<script lang="ts">
	import { onMount } from 'svelte';
	import { api, errorDetail } from '$lib/api';
	import type { Task } from '$lib/api';
	import LinkedText from '$lib/components/tasks/LinkedText.svelte';
	import { NEXT_COUNT_KEY, clockText, focusState, loadNextCount, type Current, type Slot } from '$lib/components/tasks/focusTimer';
	import { subtaskTimes, type SubtaskTime } from '$lib/components/tasks/subtaskTimes';
	import { plainText } from '$lib/links';
	import { toast } from '$lib/stores/toast';
	import { dayLabel, ymd } from '$lib/taskParse';
	import { onTasksChanged } from '$lib/tasks/client';
	import { closePin } from '$shell/widgets';
	import '../../tasks/tasks.css';
	import '../widget.css';

	/**
	 * The focus timer: a small always-on-top window (src-tauri/src/widgets.rs) with the task
	 * scheduled now, its time left, and the next one. Settings → Desktop turns it on; closing
	 * it turns it off. When a task's time is up it moves on, done or not.
	 */
	let tasks = $state<Task[]>([]);
	let now = $state(new Date());

	let nextCount = $state(loadNextCount());

	let focus = $derived(focusState(tasks, now, nextCount));

	/** How much of a running task's time has gone, 0 to 1. */
	function progress(c: Current): number {
		if (c.phase !== 'running' || c.slot.end === null) return 0;
		return Math.min(1, Math.max(0, (now.getTime() - c.slot.start) / (c.slot.end - c.slot.start)));
	}

	/** "12:05 left" for the one on now, its start ("11:30") for later ones, "over" for one past its time. */
	function subClock(s: SubtaskTime): string {
		const t = now.getTime();
		if (s.end <= t) return 'over';
		if (s.start <= t) return `${clockText(s.end - t)} left`;
		const d = new Date(s.start);
		return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
	}

	async function load() {
		try {
			tasks = await api.tasks.list();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/** "11:30", or "Tomorrow 11:30" when it isn't today. */
	function when(slot: Slot): string {
		const date = slot.task.due_date!;
		const time = slot.task.due_time!;
		return date === ymd(now) ? time : `${dayLabel(date, now)} ${time}`;
	}

	onMount(() => {
		load();
		const stopChanged = onTasksChanged(load);
		const clock = setInterval(() => (now = new Date()), 1000);
		// Settings → Desktop changes how many are listed; it's another window, so this hears it.
		const onStorage = (e: StorageEvent) => {
			if (e.key === NEXT_COUNT_KEY) nextCount = loadNextCount();
		};
		window.addEventListener('storage', onStorage);
		return () => {
			stopChanged();
			clearInterval(clock);
			window.removeEventListener('storage', onStorage);
		};
	});
</script>

<div class="widget-timer">
	<!-- The whole card moves the window; only links take clicks (widget.css). -->
	<div class="widget-timer-body" data-tauri-drag-region>
		{#each focus.now as c (c.slot.task.id)}
			<div class="widget-timer-row widget-timer-now">
				<span class="widget-timer-tag">{c.phase === 'waiting' ? 'Up' : 'Now'}</span>
				<span class="widget-timer-title" title={plainText(c.slot.task.title)}><LinkedText text={c.slot.task.title} /></span>
				<span class="widget-timer-clock">
					{#if c.phase === 'running' && c.slot.end !== null}
						{clockText(c.slot.end - now.getTime())} left
					{:else if c.phase === 'waiting'}
						starts in {clockText(c.slot.start - now.getTime())}
					{:else}
						since {c.slot.task.due_time}
					{/if}
				</span>
			</div>
			{#if c.phase === 'running'}
				<div class="widget-timer-bar" role="progressbar" aria-label="Time used on {plainText(c.slot.task.title)}"
					aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(progress(c) * 100)}>
					<span style:width="{progress(c) * 100}%"></span>
				</div>
				{#each subtaskTimes(c.slot.task, tasks.filter((t) => t.parent_id === c.slot.task.id)).filter((s) => s.end > s.start) as s (s.task.id)}
					{@const state = s.end <= now.getTime() ? 'over' : s.start <= now.getTime() ? 'on' : 'later'}
					<div class="widget-timer-row widget-timer-sub" data-state={state}>
						<span class="widget-timer-tag"></span>
						<span class="widget-timer-title" title={plainText(s.task.title)}><LinkedText text={s.task.title} /></span>
						<span class="widget-timer-clock">{subClock(s)}</span>
					</div>
				{/each}
			{/if}
		{:else}
			<div class="widget-timer-row">
				<span class="widget-timer-tag">Now</span>
				<span class="widget-timer-empty">Nothing scheduled</span>
			</div>
		{/each}
		{#each focus.next as slot, i (slot.task.id)}
			<div class="widget-timer-row widget-timer-next">
				<span class="widget-timer-tag">{i === 0 ? 'Next' : ''}</span>
				<span class="widget-timer-title" title={plainText(slot.task.title)}><LinkedText text={slot.task.title} /></span>
				<span class="widget-timer-clock">{when(slot)}</span>
			</div>
		{/each}
	</div>
	<button type="button" class="tasks-icon-btn widget-timer-close" onclick={() => closePin()}
		title="Close and turn off the focus timer" aria-label="Close and turn off the focus timer">
		<svg aria-hidden="true" class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" /></svg>
	</button>
</div>
