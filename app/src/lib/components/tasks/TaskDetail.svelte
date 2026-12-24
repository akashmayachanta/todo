<script lang="ts">
	import PlaceMark from '$lib/components/tasks/PlaceMark.svelte';
	import { formatInstant } from '$lib/datePrefs.svelte';
	import { onMount, tick } from 'svelte';
	import type { Task, TaskSection, TaskIn, TaskPatch, TaskPriority, TaskProject } from '$lib/api';
	import DueDatePicker from './DueDatePicker.svelte';
	import DropdownMenu from '$lib/components/DropdownMenu.svelte';
	import Select from '$lib/components/Select.svelte';
	import { askReminderPermission } from '$lib/stores/taskReminders';
	import { toast } from '$lib/stores/toast';
	import { linkParts, plainText } from '$lib/links';
	import type { SortApi } from '$lib/sortable';
	import { describeDue, firstOccurrence, formatDuration, nextDayFor, normalizeRecurrence, parseQuickAdd, pastedLines, type QuickAdd } from '$lib/taskParse';
	import LinkedText from './LinkedText.svelte';
	import SmartTaskInput from './SmartTaskInput.svelte';
	import SmartTips from './SmartTips.svelte';
	import TaskGrip from './TaskGrip.svelte';
	import TaskInlineEdit from './TaskInlineEdit.svelte';
	import { defaultReminder, dueAtOf, patchChips, settlePatch, smartEdit } from './smartEdit';
	import { subtaskTimes } from './subtaskTimes';
	import { DURATION_MINUTES, PRIORITY_OPTIONS, SUBTASK_MAX, projectColor, subtaskLimit, subtaskMinutes } from './shared';

	/**
	 * One task in a modal: the title, description and subtasks on the left, its fields in a
	 * side column on the right; every change is saved as it is made. The title and the
	 * subtask line are smart, like the quick add: "tomorrow 5pm", "p1", "#Project",
	 * "/Section", "every monday", "!30m" typed into them set those fields. The arrows in
	 * the head (or k / j) step to the previous and next task of the view.
	 */
	let { task, parent = null, siblings = [], subtasks, showDoneSubtasks = true, projects, sections, onprev = null, onnext = null, sort = null, onpin = null, onduplicate = null, onpatch, ontoggle, onaddsubtask, onopen, onarchive = null, ondelete, onclose, onplace = null, selectedIds = null, onselect = null, onclearselection = null, onselectall = null }: {
		task: Task;
		/** The task this is a subtask of. */
		parent?: Task | null;
		/** The parent's subtasks, this one among them; listed from the count in the head. */
		siblings?: Task[];
		subtasks: Task[];
		/** Lists the completed subtasks too (the "Show completed tasks" setting), as the lists do. */
		showDoneSubtasks?: boolean;
		projects: TaskProject[];
		sections: TaskSection[];
		/** Step to the previous / next task of the view; null at either end. */
		onprev?: (() => void) | null;
		onnext?: (() => void) | null;
		/** Rearranging its subtasks by their grips. */
		sort?: SortApi | null;
		/** Pins it to the desktop; null where there are no pins. */
		onpin?: ((task: Task) => void) | null;
		onduplicate?: ((task: Task) => void) | null;
		onpatch: (task: Task, patch: TaskPatch) => Promise<void>;
		ontoggle: (task: Task) => void;
		onaddsubtask: (parent: Task, data: Omit<TaskIn, 'parent_id' | 'project_id' | 'section_id'>) => Promise<void>;
		onopen: (task: Task) => void;
		/** Archives a done task: it leaves the lists, its ticks stay in Reporting and Karma. */
		onarchive?: ((task: Task) => void) | null;
		ondelete: (task: Task) => void;
		onclose: () => void;
		/** Sub-tasks picked with Ctrl/Shift+click, for the page's selection bar. */
		selectedIds?: ReadonlySet<string> | null;
		onselect?: ((task: Task, how: 'toggle' | 'range') => void) | null;
		onclearselection?: (() => void) | null;
		onselectall?: (() => void) | null;
		/** A breadcrumb was clicked: go to the task's project (or the Inbox), or its section. */
		onplace?: ((to: { project_id: string | null; section_id: string | null }) => void) | null;
	} = $props();

	let title = $state('');
	let description = $state('');
	let recurrenceText = $state('');
	let recurrenceError = $state('');
	let locationText = $state('');
	let newSubtask = $state('');
	let addingSubtask = $state(false);
	let panel = $state<HTMLDivElement | null>(null);
	let subField = $state<SmartTaskInput | null>(null);
	/** The list of the parent's subtasks, opened from the count in a subtask's head. */
	let familyOpen = $state(false);
	/** A subtask's title is being edited (otherwise it shows two lines, then "…"). */
	let titleEditing = $state(false);
	let titleField = $state<SmartTaskInput | null>(null);
	/** The subtask being edited in its row (Alt+click, or Edit in its "⋯" menu). */
	let editingSubId = $state<string | null>(null);
	// Declared above the effects below, which run during setup and write to them.

	// Each saved version of the task resets the fields to it.
	$effect.pre(() => {
		title = task.title;
		description = task.description ?? '';
		recurrenceText = task.recurrence ?? '';
		recurrenceError = '';
		locationText = task.location ?? '';
	});

	// Stepping to another task closes its subtask line and the parent's list.
	// By its id, so a reload of the same task (as adding a subtask makes) leaves the line open.
	let taskId = $derived(task.id);
	$effect.pre(() => {
		void taskId;
		addingSubtask = false;
		newSubtask = '';
		familyOpen = false;
		titleEditing = false;
		editingSubId = null;
	});

	// ── Parent bar (a subtask's head) ────────────────────────────────────────
	let familyBox = $state<HTMLDivElement | null>(null);
	let listedSiblings = $derived(showDoneSubtasks ? siblings : siblings.filter((s) => !s.completed_at || s.id === task.id));

	function closeFamilyOutside(e: PointerEvent) {
		if (familyOpen && familyBox && !familyBox.contains(e.target as Node)) familyOpen = false;
	}

	function openFromFamily(t: Task) {
		familyOpen = false;
		onopen(t);
	}

	let project = $derived(projects.find((p) => p.id === task.project_id) ?? null);
	let section = $derived(sections.find((c) => c.id === task.section_id) ?? null);

	let placeOptions = $derived([
		{ value: 'inbox', label: 'Inbox' },
		...projects.flatMap((p) => [
			{ value: `p${p.id}`, label: p.name },
			...sections.filter((c) => c.project_id === p.id).map((c) => ({ value: `c${c.id}`, label: `${p.name} / ${c.name}` })),
		]),
	]);
	let placeValue = $derived(task.section_id ? `c${task.section_id}` : task.project_id ? `p${task.project_id}` : 'inbox');

	function save(patch: TaskPatch) {
		return onpatch(task, settlePatch(task, patch));
	}

	/** Times its subtasks take from its start time, by id; shown faded, not saved. A subtask's own date wins. */
	let lentTimes = $derived(new Map(subtaskTimes(task, subtasks).map((t) => [t.task.id, t])));
	/** A subtask's date and time: its own, else the one lent from this task's start. */
	function subDue(sub: Task): { label: string; overdue: boolean; lent: boolean } | null {
		const lent = lentTimes.get(sub.id);
		const due = describeDue(lent ? { due_date: lent.due_date, due_time: lent.due_time, duration_minutes: sub.duration_minutes } : sub);
		return due ? { label: due.label, overdue: due.overdue && !sub.completed_at, lent: !!lent } : null;
	}

	// ── Duration ─────────────────────────────────────────────────────────────
	let durationValue = $derived(task.duration_minutes ? String(task.duration_minutes) : 'none');
	/** Its subtasks have durations, so its own is what's left of theirs, kept up to date for it. */
	let durationFromSubtasks = $derived(subtaskMinutes(subtasks) !== null);
	let durationOptions = $derived([
		{ value: 'none', label: 'No duration' },
		...[...new Set([...DURATION_MINUTES, ...(task.duration_minutes ? [task.duration_minutes] : [])])]
			.sort((a, b) => a - b)
			.map((m) => ({ value: String(m), label: formatDuration(m) })),
	]);

	function saveDuration(value: string) {
		const minutes = value === 'none' ? null : Number(value);
		if (minutes !== task.duration_minutes) save({ duration_minutes: minutes });
	}

	// ── Reminder: a set time before the due time ──────────────────────────────
	// A task with a date but no time counts from 10:00 (as `localInstant` does).
	const REMINDER_MINUTES = [0, 5, 10, 15, 30, 60, 120, 1440];
	const reminderLabel = (m: number) =>
		m === 0 ? 'At the due time'
			: m < 60 ? `${m} minutes before`
			: m < 1440 ? `${m / 60} hour${m === 60 ? '' : 's'} before`
			: '1 day before';

	let dueAt = $derived(dueAtOf(task));
	let reminderValue = $derived.by(() => {
		if (!task.remind_at) return undefined;
		if (dueAt === null) return 'other';
		const before = (dueAt - new Date(task.remind_at).getTime()) / 60_000;
		return REMINDER_MINUTES.includes(before) ? String(before) : 'other';
	});
	let reminderOptions = $derived([
		...(dueAt === null ? [] : REMINDER_MINUTES.map((m) => ({ value: String(m), label: reminderLabel(m) }))),
		// A reminder set another way (e.g. "!5pm" in the quick add) shows as its time.
		...(reminderValue === 'other'
			? [{ value: 'other', label: formatInstant(task.remind_at!) }]
			: []),
	]);

	function saveReminder(value: string) {
		if (value === 'other' || value === reminderValue) return;
		if (dueAt === null) return;
		askReminderPermission();
		save({ remind_at: new Date(dueAt - Number(value) * 60_000).toISOString() });
	}

	// ── Smart title ──────────────────────────────────────────────────────────
	let st = $derived(smartEdit(title, task, projects, sections));
	let titleChips = $derived(patchChips(st.shown, projects, sections));
	let titleLimit = $derived(task.parent_id ? subtaskLimit(st.smart.title, task.title) : null);
	/**
	 * A subtask's title shows at most two lines, ending in "…", until it is clicked;
	 * then the smart line takes its place and wraps to show it all while typing.
	 */
	let titleClamped = $derived(!!task.parent_id && !titleEditing);

	async function editTitle() {
		titleEditing = true;
		await tick();
		titleField?.focus();
	}

	/** Enter saved the title, so the blur that follows keeps it. */
	let titleCommitted = false;

	/** Enter: save the title. An over-long one stays open, with its counter, to be shortened. */
	function commitTitle() {
		if (titleLimit?.over) return;
		saveTitle();
		titleCommitted = true;
		blurActive(); // runs leaveTitle now, which takes the flag back
		titleCommitted = false;
		titleEditing = false;
	}

	/** Leaving the title without Enter discards what was typed, as the inline editor does. */
	function leaveTitle() {
		if (titleCommitted) {
			titleCommitted = false;
			return;
		}
		title = task.title;
		titleEditing = false;
	}

	function saveTitle() {
		// Too long for a subtask: it stays in the box, with the counter, to be shortened.
		if (titleLimit?.over) return;
		const patch = st.patch;
		if (!patch) {
			title = task.title;
			return;
		}
		if (patch.remind_at) askReminderPermission();
		title = patch.title ?? task.title;
		save(patch);
	}

	function blurActive() {
		(document.activeElement as HTMLElement | null)?.blur();
	}

	// ── Other fields ─────────────────────────────────────────────────────────
	function saveDescription() {
		const d = description.trim() || null;
		if (d !== (task.description ?? null)) save({ description: d });
	}

	function savePlace(value: string) {
		if (value === 'inbox') save({ project_id: null, section_id: null });
		else if (value.startsWith('p')) save({ project_id: value.slice(1), section_id: null });
		else {
			const c = sections.find((x) => x.id === value.slice(1));
			if (c) save({ project_id: c.project_id, section_id: c.id });
		}
	}

	function saveDate(value: string) {
		save(value ? { due_date: value } : { due_date: null, due_time: null });
	}

	/** A time on a task with no date puts it on the next day that time comes: today, or tomorrow once it has gone by. */
	function saveTime(value: string) {
		if (!value) {
			if (task.due_time) save({ due_time: null });
			return;
		}
		if (task.due_date) {
			if (value !== task.due_time) save({ due_time: value });
			return;
		}
		save({ due_date: nextDayFor(value), due_time: value });
	}

	function saveRecurrence() {
		const text = recurrenceText.trim();
		if (!text) {
			recurrenceError = '';
			if (task.recurrence) save({ recurrence: null });
			return;
		}
		const recurrence = normalizeRecurrence(text);
		if (!recurrence) {
			recurrenceError = 'Try "every day", "every weekday", "every mon, thu" or "every 2 weeks".';
			return;
		}
		recurrenceError = '';
		recurrenceText = recurrence;
		if (recurrence === task.recurrence) return;
		// A repeating task needs a date to repeat from.
		save({ recurrence, ...(task.due_date ? {} : { due_date: firstOccurrence(recurrence) }) });
	}

	function saveLocation() {
		const loc = locationText.trim().slice(0, 500) || null;
		locationText = loc ?? '';
		if (loc !== (task.location ?? null)) save({ location: loc });
	}

	// ── Subtasks ─────────────────────────────────────────────────────────────
	const parseSubtask = (line: string) => parseQuickAdd(line, [], [], new Date(), null, task.due_date);
	let subParsed = $derived(parseSubtask(newSubtask));
	let subLimit = $derived(subtaskLimit(subParsed.title));
	/** The reminder the new subtask will have: the one named, or tasks-core's default for a dated one. */
	/** The new subtask's date, as editing one shows it: "Tomorrow 5:00 pm – 5:30 pm". */
	let newSubDue = $derived(describeDue({ due_date: subParsed.due_date, due_time: subParsed.due_date ? subParsed.due_time : null, duration_minutes: subParsed.duration_minutes }));
	let subReminder = $derived(subParsed.remind_at ?? defaultReminder(subParsed.due_date, subParsed.due_date ? subParsed.due_time : null));
	let subtasksDone = $derived(subtasks.filter((s) => s.completed_at).length);
	let listedSubtasks = $derived(showDoneSubtasks ? subtasks : subtasks.filter((s) => !s.completed_at));

	async function openSubtaskLine() {
		addingSubtask = true;
		await tick();
		subField?.focus();
	}

	async function createSubtask(p: QuickAdd, minutes: number | null = null) {
		if (p.remind_at) askReminderPermission();
		await onaddsubtask(task, {
			title: p.title,
			priority: p.priority ?? 4,
			due_date: p.due_date,
			due_time: p.due_date ? p.due_time : null,
			// Left out, tasks-core gives a dated subtask its default reminder.
			...(p.remind_at ? { remind_at: p.remind_at } : {}),
			recurrence: p.recurrence,
			duration_minutes: minutes ?? p.duration_minutes,
		});
	}

	async function addSubtask() {
		if (!subParsed.title || subLimit.over) return;
		await createSubtask(subParsed);
		newSubtask = '';
		// The line stays open for the next one.
		addingSubtask = true;
		await tick();
		subField?.focus();
	}

	/** Several lines pasted into the sub-task line become one sub-task each, in order; a line too long is left out. */
	async function pasteSubtasks(e: ClipboardEvent) {
		const lines = pastedLines(e.clipboardData?.getData('text') ?? '');
		if (lines.length < 2) return;
		e.preventDefault();
		let tooLong = 0;
		for (const line of lines) {
			const p = parseSubtask(line.text);
			if (subtaskLimit(p.title).over) tooLong++;
			else if (p.title) await createSubtask(p, line.minutes);
		}
		if (tooLong) {
			toast.error(`${tooLong === 1 ? '1 line was' : `${tooLong} lines were`} over ${SUBTASK_MAX} characters and not added`);
		}
	}

	function closeSubtaskLine() {
		addingSubtask = false;
		newSubtask = '';
	}

	// ── Keys ─────────────────────────────────────────────────────────────────
	function typing(el: EventTarget | null): boolean {
		const node = el as HTMLElement | null;
		if (!node) return false;
		return node.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(node.tagName) || !!node.closest('[role="listbox"], [role="menu"], [aria-haspopup]');
	}

	function onKeydown(e: KeyboardEvent) {
		if (e.defaultPrevented) return;
		if (e.key === 'Escape') {
			if (familyOpen) {
				familyOpen = false;
				return;
			}
			if (selectedIds?.size) {
				onclearselection?.();
				return;
			}
			onclose();
			return;
		}
		if (e.ctrlKey || e.metaKey || e.altKey || typing(e.target)) return;
		if (e.key === 'k' && onprev) {
			e.preventDefault();
			onprev();
		} else if (e.key === 'j' && onnext) {
			e.preventDefault();
			onnext();
		}
	}

	function blurOnEnter(e: KeyboardEvent) {
		if (e.key === 'Enter') {
			e.preventDefault();
			(e.currentTarget as HTMLElement).blur();
		}
	}

	function onMenu(id: string) {
		if (id === 'delete') ondelete(task);
		else if (id === 'archive') onarchive?.(task);
		else if (id === 'pin') onpin?.(task);
		else if (id === 'selectall') onselectall?.();
		else if (id === 'duplicate') onduplicate?.(task);
		else if (id === 'copy') {
			navigator.clipboard?.writeText(location.href).catch(() => { /* nothing to copy to */ });
		}
	}

	/** A subtask's "⋯" menu: the actions its row has in the lists. Edit edits it in its row. */
	function subMenuItems(sub: Task) {
		return [
			{ id: 'edit', label: 'Edit' },
			...(onduplicate ? [{ id: 'duplicate', label: 'Duplicate' }] : []),
			...(onpin ? [{ id: 'pin', label: 'Pin to desktop' }] : []),
			...(onarchive && sub.completed_at ? [{ id: 'archive', label: 'Archive', archive: true }] : []),
			{ id: 'delete', label: 'Delete', danger: true },
		];
	}

	function onSubMenu(sub: Task, id: string) {
		if (id === 'edit') editingSubId = sub.id;
		else if (id === 'duplicate') onduplicate?.(sub);
		else if (id === 'pin') onpin?.(sub);
		else if (id === 'archive') onarchive?.(sub);
		else if (id === 'delete') ondelete(sub);
	}

	onMount(() => panel?.focus());

	// The title and description are edited as typed; their links open from a line under the title.
	let linkText = $derived(`${task.title}\n${task.description ?? ''}`);
	let hasLinks = $derived(linkParts(linkText).some((p) => p.url));
</script>

<svelte:window onkeydown={onKeydown} onpointerdown={closeFamilyOutside} />

<div class="task-modal-scrim" onclick={onclose} aria-hidden="true"></div>
<div class="task-modal-overlay">
	<div bind:this={panel} class="task-modal" role="dialog" aria-modal="true" aria-label="Task: {plainText(task.title)}" tabindex="-1">
		<header class="task-modal-head">
			<nav class="task-modal-crumbs" aria-label="Where this task is">
					<button type="button" class="task-modal-crumb" title={project ? 'Go to project' : 'Go to Inbox'} onclick={() => onplace?.({ project_id: project?.id ?? null, section_id: null })}>
						{#if project}
							<span class="task-modal-hash" style="color: {projectColor(project.color)}">#</span>
							<span class="truncate">{project.name}</span>
						{:else}
							<svg aria-hidden="true" class="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M20 13V7a2 2 0 00-2-2H6a2 2 0 00-2 2v6m16 0v4a2 2 0 01-2 2H6a2 2 0 01-2-2v-4m16 0h-4l-1 2h-6l-1-2H4" /></svg>
							<span>Inbox</span>
						{/if}
					</button>
					{#if section}
						<span class="task-modal-crumb-sep" aria-hidden="true">/</span>
						<button type="button" class="task-modal-crumb" title="Go to section" onclick={() => onplace?.({ project_id: project?.id ?? null, section_id: section.id })}>
							<svg aria-hidden="true" class="w-3.5 h-3.5 shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><rect x="5" y="4" width="14" height="16" rx="2" stroke-width="2" /><path stroke-linecap="round" stroke-width="2" d="M5 9h14" /></svg>
							<span class="truncate">{section.name}</span>
						</button>
					{/if}
			</nav>
			<div class="task-modal-head-actions">
				<button type="button" class="tasks-icon-btn" onclick={() => onprev?.()} disabled={!onprev} aria-label="Previous task" title="Previous task (k)">
					<svg aria-hidden="true" class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 15l7-7 7 7" /></svg>
				</button>
				<button type="button" class="tasks-icon-btn" onclick={() => onnext?.()} disabled={!onnext} aria-label="Next task" title="Next task (j)">
					<svg aria-hidden="true" class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 9l-7 7-7-7" /></svg>
				</button>
				<SmartTips />
				<DropdownMenu
					triggerClass="tasks-icon-btn"
					ariaLabel="Task actions"
					items={[
						{ id: 'copy', label: 'Copy link to task' },
						...(onselectall && listedSubtasks.length ? [{ id: 'selectall', label: 'Select all sub-tasks' }] : []),
						...(onduplicate ? [{ id: 'duplicate', label: 'Duplicate' }] : []),
						...(onpin ? [{ id: 'pin', label: 'Pin to desktop' }] : []),
						...(onarchive && task.completed_at ? [{ id: 'archive', label: 'Archive task', archive: true }] : []),
						{ id: 'delete', label: 'Delete task', danger: true },
					]}
					onselect={onMenu}
				>
					{#snippet icon()}
						<svg aria-hidden="true" class="w-4 h-4" fill="currentColor" viewBox="0 0 20 20"><path d="M6 10a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0z" /></svg>
					{/snippet}
				</DropdownMenu>
				<button type="button" class="tasks-icon-btn" onclick={onclose} aria-label="Close" title="Close (Esc)">
					<svg aria-hidden="true" class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" /></svg>
				</button>
			</div>
		</header>

		<div class="task-modal-body">
			<section class="task-modal-main" aria-label="Task">
				{#if parent}
					{@const parentName = plainText(parent.title)}
					{@const siblingsDone = siblings.filter((s) => s.completed_at).length}
					<div class="task-modal-parent" bind:this={familyBox}>
						<div class="task-modal-parent-bar">
							<button type="button" class="task-modal-parent-open" onclick={() => onopen(parent)} title="Open {parentName}">
								<span class="task-modal-parent-ring" class:task-modal-parent-ring-done={!!parent.completed_at} aria-hidden="true"></span>
								<span class="task-modal-parent-name">{parentName}</span>
							</button>
							<button
								type="button"
								class="task-modal-parent-count"
								aria-expanded={familyOpen}
								aria-label="Sub-tasks of {parentName}, {siblingsDone} of {siblings.length} completed"
								onclick={() => (familyOpen = !familyOpen)}
							>
								<svg aria-hidden="true" class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 3v12a3 3 0 003 3h9m0 0l-3-3m3 3l-3 3" /></svg>
								{siblings.length}
								<svg aria-hidden="true" class="task-modal-parent-chev" class:task-modal-parent-chev-open={familyOpen} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M9 5l7 7-7 7" /></svg>
							</button>
						</div>
						{#if familyOpen}
							<div class="task-modal-family" role="group" aria-label="Sub-tasks of {parentName}">
								<button type="button" class="task-modal-family-item task-modal-family-head" onclick={() => openFromFamily(parent)}>
									<span class="task-modal-parent-ring" class:task-modal-parent-ring-done={!!parent.completed_at} aria-hidden="true"></span>
									<span class="task-modal-family-name">{parentName}</span>
									<span class="task-modal-family-count">{siblingsDone}/{siblings.length}</span>
								</button>
								{#each listedSiblings as sib (sib.id)}
									<button
										type="button"
										class="task-modal-family-item"
										class:task-modal-family-current={sib.id === task.id}
										class:task-row-done={!!sib.completed_at}
										aria-current={sib.id === task.id ? 'true' : undefined}
										onclick={() => openFromFamily(sib)}
									>
										<span class="task-modal-parent-ring" class:task-modal-parent-ring-done={!!sib.completed_at} aria-hidden="true"></span>
										<span class="task-modal-family-name">{plainText(sib.title)}</span>
									</button>
								{/each}
							</div>
						{/if}
					</div>
				{/if}
				<div class="task-modal-title-row">
					<button
						type="button"
						class="task-check task-check-lg"
						data-priority={task.priority}
						aria-pressed={!!task.completed_at}
						aria-label={task.completed_at ? 'Mark not done' : 'Complete'}
						onclick={() => ontoggle(task)}
					>
						<svg aria-hidden="true" class="task-check-tick" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="3" d="M5 13l4 4L19 7" /></svg>
					</button>
					<div class="task-modal-title-col">
						{#if titleClamped}
							<button
								type="button"
								class="quick-add-field task-modal-title task-modal-title-clamp"
								class:task-modal-title-done={!!task.completed_at}
								aria-label="Edit title: {plainText(title)}"
								onclick={editTitle}
							><span class="task-modal-title-text">{plainText(title)}</span></button>
						{:else}
							<SmartTaskInput
								bind:this={titleField}
								bind:value={title}
								tokens={st.smart.tokens}
								projects={st.projects}
								sections={st.sections}
								scopeProjectId={st.scope}
								ariaLabel="Title"
								class="task-modal-title {task.completed_at ? 'task-modal-title-done' : ''}"
								onenter={commitTitle}
								onblur={leaveTitle}
							/>
						{/if}
						{#if titleLimit?.shown}
							<p class="task-char-count task-modal-char-count" class:task-char-count-over={titleLimit.over}>
								{titleLimit.count}/{SUBTASK_MAX}{#if titleLimit.over} · Too long to save{/if}
							</p>
						{/if}
						{#if titleChips.length}
							<div class="task-modal-smart" aria-live="polite">
								{#each titleChips as chip}
									<span class="task-chip" data-kind={chip.kind} data-priority={chip.priority}>
										{#if chip.color && chip.kind === 'project'}<PlaceMark color={chip.color} />{:else if chip.color}<span class="tasks-dot" style="background-color: {chip.color}"></span>{/if}
										{chip.label}
									</span>
								{/each}
								<span class="task-modal-smart-hint">Enter to apply</span>
							</div>
						{/if}
						{#if hasLinks}
							<div class="task-modal-links"><LinkedText text={linkText} linksOnly /></div>
						{/if}
						<div class="task-modal-desc-wrap">
							<svg aria-hidden="true" class="task-modal-desc-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-width="2" d="M4 6h16M4 12h16M4 18h10" /></svg>
							<textarea
								class="task-modal-desc"
								bind:value={description}
								rows="2"
								placeholder="Description"
								aria-label="Description"
								onblur={saveDescription}
							></textarea>
						</div>
					</div>
				</div>

				{#if !task.parent_id}
					<section class="task-modal-subtasks" aria-label="Sub-tasks">
						{#if subtasks.length}
							<h3 class="task-modal-section">
								Sub-tasks
								<span class="task-group-count">{subtasksDone}/{subtasks.length}</span>							</h3>
						{/if}
						{#each listedSubtasks as sub (sub.id)}
							{@const subName = plainText(sub.title)}
							{#if editingSubId === sub.id}
								<TaskInlineEdit task={sub} {projects} {sections} {onpatch} ondone={() => (editingSubId = null)} />
							{:else}
							{@const due = subDue(sub)}
							<div class="task-modal-sub" class:task-row-done={!!sub.completed_at} class:task-row-selected={selectedIds?.has(sub.id)} data-select-id={onselect ? sub.id : undefined} data-sort-id={sort ? sub.id : undefined} data-sort-kind={sort ? 'sub' : undefined}>
								{#if sort}<TaskGrip id={sub.id} kind="sub" name={subName} {sort} />{/if}
								<button
									type="button"
									class="task-check task-check-sm"
									data-priority={sub.priority}
									aria-pressed={!!sub.completed_at}
									aria-label={sub.completed_at ? `Mark "${subName}" not done` : `Complete "${subName}"`}
									onclick={() => ontoggle(sub)}
								>
									<svg aria-hidden="true" class="task-check-tick" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="3" d="M5 13l4 4L19 7" /></svg>
								</button>
								<!-- Links sit inside, as in TaskRow: the pointer clicks this, the keyboard the button over it. -->
								<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
								<div
									class="task-modal-sub-title"
									title="{subName} · Click to open · Ctrl+click to select · Alt+click to edit here"
									onclick={(e) => {
										if (onselect && (e.ctrlKey || e.metaKey || e.shiftKey)) {
											e.preventDefault();
											onselect(sub, e.shiftKey ? 'range' : 'toggle');
										} else if (e.altKey) {
											e.preventDefault();
											editingSubId = sub.id;
										} else onopen(sub);
									}}
								>
									<button type="button" class="task-open" aria-label="Open {subName}"></button>
									<LinkedText text={sub.title} />
								</div>
								{#if due}<span class="task-modal-sub-due" class:task-modal-sub-due-lent={due.lent} class:task-modal-sub-due-overdue={due.overdue}
									title={due.lent ? "From the task's start time and the sub-tasks before it. Give the sub-task a date to set its own." : undefined}>{due.label}</span>{/if}
								{#if sub.duration_minutes}<span class="task-modal-sub-time">{formatDuration(sub.duration_minutes)}</span>{/if}
								<DropdownMenu
									class="task-actions"
									triggerClass="tasks-icon-btn"
									ariaLabel="Actions for {subName}"
									items={subMenuItems(sub)}
									onselect={(id) => onSubMenu(sub, id)}
								>
									{#snippet icon()}
										<svg aria-hidden="true" class="w-3.5 h-3.5" fill="currentColor" viewBox="0 0 20 20"><path d="M6 10a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0z" /></svg>
									{/snippet}
								</DropdownMenu>
							</div>
							{/if}
						{/each}
						{#if addingSubtask}
							<div class="task-modal-sub-line">
								<SmartTaskInput
									bind:this={subField}
									bind:value={newSubtask}
									tokens={subParsed.tokens}
									projects={[]}
									sections={[]}
									placeholder="Sub-task name"
									ariaLabel="New sub-task"
									class="task-modal-sub-add"
									onenter={addSubtask}
									onescape={closeSubtaskLine}
									onpaste={pasteSubtasks}
								/>
								<div class="task-modal-sub-actions">
									<!-- What Enter will add, with the same chips as editing a sub-task (TaskInlineEdit). -->
									<div class="task-inline-chips task-modal-sub-chips">
										{#if newSubDue}
											<span class="task-chip" data-kind="date">
												<svg aria-hidden="true" class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z" /></svg>
												{newSubDue.label}
											</span>
										{/if}
										{#if subReminder}
											<span class="task-chip" data-kind="reminder" title="Reminder {new Date(subReminder).toLocaleString()}">
												<svg aria-hidden="true" class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l2.5 2.5M5 3L2 6m20 0l-3-3M12 21a8 8 0 100-16 8 8 0 000 16z" /></svg>
												{formatInstant(subReminder)}
											</span>
										{/if}
										{#if subParsed.duration_minutes}
											<span class="task-chip" data-kind="duration">for {formatDuration(subParsed.duration_minutes)}</span>
										{/if}
										{#if subParsed.recurrence}
											<span class="task-chip" data-kind="recurrence">↻ {subParsed.recurrence}</span>
										{/if}
										{#if subParsed.priority && subParsed.priority < 4}
											<span class="task-chip" data-kind="priority" data-priority={subParsed.priority}>
												<svg aria-hidden="true" class="w-3 h-3" fill="currentColor" viewBox="0 0 24 24"><path d="M5 3a1 1 0 011 1v.5h12.38a1 1 0 01.8 1.6L16.5 9.5l2.68 3.4a1 1 0 01-.8 1.6H6V21a1 1 0 11-2 0V4a1 1 0 011-1z" /></svg>
												P{subParsed.priority}
											</span>
										{/if}
									</div>
									{#if subLimit.shown}
										<span class="task-char-count task-modal-sub-count" class:task-char-count-over={subLimit.over}>{subLimit.count}/{SUBTASK_MAX}</span>
									{/if}
									<button type="button" class="btn btn-ghost" onclick={closeSubtaskLine}>Cancel</button>
									<button type="button" class="btn btn-primary" onclick={addSubtask} disabled={!subParsed.title || subLimit.over}>Add sub-task</button>
								</div>
							</div>
						{:else}
							<button type="button" class="task-add task-modal-sub-open" onclick={openSubtaskLine}>
								<svg aria-hidden="true" class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 5v14m7-7H5" /></svg>
								Add sub-task
							</button>
						{/if}
					</section>
				{/if}

				<p class="task-modal-added">
					Added {new Date(task.created_at).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' })}
					{#if task.completed_at}· Completed {new Date(task.completed_at).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' })}{/if}
				</p>
			</section>

			<aside class="task-modal-side" aria-label="Task details">
				<div class="task-side-item">
					<label class="task-side-label" for="task-place">Project</label>
					{#if task.parent_id}
						<span class="task-side-static">Same as its parent task</span>
					{:else}
						<Select id="task-place" class="task-side-control" value={placeValue} options={placeOptions} onchange={savePlace} />
					{/if}
				</div>

				<div class="task-side-item">
					<DueDatePicker
						date={task.due_date}
						time={task.due_time}
						recurrence={task.recurrence}
						bind:recurrenceText
						{recurrenceError}
						ondate={saveDate}
						ontime={saveTime}
						onrecurrence={saveRecurrence}
					/>
				</div>

				<div class="task-side-item">
					<label class="task-side-label" for="task-priority">Priority</label>
					<div class="task-side-priority" data-priority={task.priority}>
						<svg aria-hidden="true" class="task-side-flag" fill="currentColor" viewBox="0 0 24 24"><path d="M5 3a1 1 0 011 1v.5h12.38a1 1 0 01.8 1.6L16.5 9.5l2.68 3.4a1 1 0 01-.8 1.6H6V21a1 1 0 11-2 0V4a1 1 0 011-1z" /></svg>
						<Select id="task-priority" class="task-side-control" value={task.priority} options={PRIORITY_OPTIONS} onchange={(v: TaskPriority) => save({ priority: v })} />
					</div>
				</div>

				<div class="task-side-item">
					<label class="task-side-label" for="task-duration" title={durationFromSubtasks ? 'What is left of its open subtasks' : undefined}>Duration{durationFromSubtasks ? ' (subtasks)' : ''}</label>
					<Select id="task-duration" class="task-side-control" value={durationValue} options={durationOptions} onchange={saveDuration} disabled={durationFromSubtasks} />
				</div>

				<div class="task-side-item">
					<label class="task-side-label" for="task-remind">Reminders</label>
					<Select
						id="task-remind"
						class="task-side-control"
						value={reminderValue}
						options={reminderOptions}
						disabled={dueAt === null && !task.remind_at}
						placeholder="Not set"
						onchange={saveReminder}
					/>
					{#if dueAt === null}
						<p class="task-side-hint">Set a date to add a reminder.</p>
					{:else if !task.due_time}
						<p class="task-side-hint">No time set, so it counts from 10:00 am.</p>
					{/if}
				</div>

				<div class="task-side-item">
					<label class="task-side-label" for="task-location">
						Location
						<span class="task-side-soon" title="Reminders when you arrive at this location are coming later">Arrival reminders soon</span>
					</label>
					<div class="task-side-location">
						<svg aria-hidden="true" class="task-side-pin" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 21s-7-6.1-7-11.5a7 7 0 1114 0C19 14.9 12 21 12 21z" /><circle cx="12" cy="9.5" r="2.5" stroke-width="2" /></svg>
						<input
							id="task-location"
							class="input task-side-input"
							bind:value={locationText}
							maxlength="500"
							placeholder="Add a location"
							onblur={saveLocation}
							onkeydown={blurOnEnter}
						/>
					</div>
				</div>
			</aside>
		</div>
	</div>
</div>
