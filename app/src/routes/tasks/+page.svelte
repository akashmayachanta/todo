<script lang="ts">
	import PlaceMark from '$lib/components/tasks/PlaceMark.svelte';
	import DescriptionEdit from '$lib/components/tasks/DescriptionEdit.svelte';
	import LinkedText from '$lib/components/tasks/LinkedText.svelte';
	import { onMount, tick, untrack } from 'svelte';
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, errorDetail } from '$lib/api';
	import type { Task, TaskSection, TaskFilter, TaskFilterIn, TaskGroupBy, TaskIn, TaskPatch, TaskPriority, TaskProject } from '$lib/api';
	import { toast } from '$lib/stores/toast';
	import { confirmDialog } from '$lib/stores/confirm';
	import { askReminderPermission } from '$lib/stores/taskReminders';
	import { onTaskAdded, setQuickAddContext } from '$lib/stores/taskQuickAdd';
	import { taskSettings } from '$lib/stores/taskSettings';
	import { onTasksChanged } from '$lib/tasks/client';
	import { plainText } from '$lib/links';
	import { slotAmong, sortSection, sorting, type SortApi, type SortDrop, type SortKind } from '$lib/sortable';
	import { withFlip } from '$lib/flip';
	import { heldPositions, placeBeside, rankPositions, sameOrder, stepTarget } from '$lib/ordering';
	import { addDays, dayLabel, daysBetween, formatDuration, fromYmd, todayHeading, ymd } from '$lib/taskParse';
	import DropdownMenu from '$lib/components/DropdownMenu.svelte';
	import DatePicker from '$lib/components/DatePicker.svelte';
	import TasksPane from '$lib/components/tasks/TasksPane.svelte';
	import QuickAdd from '$lib/components/tasks/QuickAdd.svelte';
	import TaskRow from '$lib/components/tasks/TaskRow.svelte';
	import TaskSearchBox from '$lib/components/tasks/TaskSearchBox.svelte';
	import TodayIcon from '$lib/components/tasks/TodayIcon.svelte';
	import TaskDetail from '$lib/components/tasks/TaskDetail.svelte';
	import TaskInlineEdit from '$lib/components/tasks/TaskInlineEdit.svelte';
	import TaskCalendar from '$lib/components/tasks/TaskCalendar.svelte';
	import TodayTimeline from '$lib/components/tasks/TodayTimeline.svelte';
	import TaskKarma from '$lib/components/tasks/TaskKarma.svelte';
	import TaskReporting from '$lib/components/tasks/TaskReporting.svelte';
	import DisplayMenu from '$lib/components/tasks/DisplayMenu.svelte';
	import TaskTable, { type TableGroup } from '$lib/components/tasks/TaskTable.svelte';
	import SmartTips from '$lib/components/tasks/SmartTips.svelte';
	import GroupMenu from '$lib/components/tasks/GroupMenu.svelte';
	import TaskProjects from '$lib/components/tasks/TaskProjects.svelte';
	import FilterDialog from '$lib/components/tasks/FilterDialog.svelte';
	import PaneToggle from '$lib/components/tasks/PaneToggle.svelte';
	import { paneCollapsed, togglePane } from '$lib/stores/paneCollapsed';
	import {
		DATE_VIEW_GROUPS, FILTER_GROUPS, compileFilter, filterDefaults, groupTasks, loadGrouping, saveGrouping,
		type AddDefaults, type Bucket, type DateViewGroup, type GroupCtx,
	} from '$lib/components/tasks/taskFilters';
	import {
		DURATION_MINUTES, PROJECT_COLORS, byDue, byPosition, durationTotals, loadLayouts, parentFinder, placeName, projectColor, saveLayouts, shownWhenDue, subtaskMinutes, taskRoots,
		type TaskLayout, type TaskSettings, type TaskView,
	} from '$lib/components/tasks/shared';
	import { passiveDue } from '$lib/components/tasks/subtaskTimes';
	import { clashesOf } from '$lib/components/tasks/clashes';
	import type { PinTarget } from '$lib/components/tasks/pins';
	import { setTaskbarCount } from '$shell/taskbar';
	import { isDesktop, pinToDesktop } from '$shell/widgets';
	import './tasks.css';

	/** Days after today that Upcoming lists by day and counts (Settings). */
	let UPCOMING_DAYS = $derived($taskSettings.upcomingDays);

	/** The phone tab bar. */
	const TABS = [
		{ key: 'inbox',    label: 'Inbox',    icon: 'M20 13V6a2 2 0 00-2-2H6a2 2 0 00-2 2v7m16 0v5a2 2 0 01-2 2H6a2 2 0 01-2-2v-5m16 0h-2.586a1 1 0 00-.707.293l-2.414 2.414a1 1 0 01-.707.293h-3.172a1 1 0 01-.707-.293l-2.414-2.414A1 1 0 006.586 13H4' },
		{ key: 'today',    label: 'Today' }, // TodayIcon: a calendar tile with the day number
		{ key: 'upcoming', label: 'Upcoming', icon: 'M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z' },
		{ key: 'karma',    label: 'Karma',    icon: 'M4 20h16M7 16v-4m5 4V8m5 8v-7' },
		{ key: 'browse',   label: 'Browse',   icon: 'M4 6h16M4 12h16M4 18h10' },
	] as const;

	let projects = $state<TaskProject[]>([]);
	let sections = $state<TaskSection[]>([]);
	let filters = $state<TaskFilter[]>([]);
	/** Open tasks, each open one with all its subtasks (done ones too). */
	let tasks = $state<Task[]>([]);
	let loading = $state(true);
	let error = $state('');
	let now = $state(new Date());

	/** Which "+ Add task" has its quick add open: 'main', `cat:<id>` or `date:<YYYY-MM-DD>`. */
	let addingAt = $state<string | null>(null);

	let completed = $state<Task[]>([]);
	/** The task in the drawer when it isn't among the open ones (done, or opened from search). */
	let extraTask = $state<Task | null>(null);

	/** The layout picked for each view, remembered in this browser. */
	let layouts = $state<Record<string, TaskLayout>>({});
	/** How Today and Upcoming are grouped, remembered in this browser (a filter keeps its own). */
	let grouping = $state<Record<string, DateViewGroup>>({});
	/** Display settings (Settings → General), remembered in this browser. */
	let settings = $derived($taskSettings);

	function changeSettings(next: TaskSettings) {
		taskSettings.set(next);
	}
	/** The task being edited where it stands (Alt+click or the pencil). */
	let inlineEditId = $state<string | null>(null);

	/** The task being dragged across the board, and the column it is over. */
	let dragging = $state<Task | null>(null);
	/** Where a dragged card would land in a board column: by this card, before or after it. */
	let cardDropAt = $state<{ id: string; after: boolean } | null>(null);
	let dropOver = $state<string | null>(null);

	let projectDialog = $state<{ id: string | null; name: string; color: string } | null>(null);
	/** The filter being edited, 'new' for a new one. */
	let filterDialog = $state<TaskFilter | 'new' | null>(null);
	/** Where the new-section form is open: an index into projectSections (its length = the end), or null. */
	let addingSection = $state<number | null>(null);
	let newSectionDesc = $state('');
	let newSection = $state('');
	/** The section open in its edit form (name and description). */
	let renamingSection = $state<string | null>(null);
	let sectionName = $state('');
	let sectionDesc = $state('');
	/** Which box of the edit form takes the focus when it opens. */
	let sectionFocus = $state<'name' | 'desc'>('name');
	/** The section being moved to another project. */
	let movingSection = $state<TaskSection | null>(null);
	/** The tasks being moved to another project or section (a task's "⋯" menu, or the selection's Move to…). */
	let movingTasks = $state<Task[] | null>(null);
	/** What "Move to…" is narrowed to. */
	let moveQuery = $state('');
	/** The tasks picked with Ctrl/Shift+click, in the order picked, and the last one clicked (Shift+click runs from it). */
	let selectedIds = $state<string[]>([]);
	let selectAnchor: string | null = null;
	/** The tasks a drag carries: the picked ones when it started on one of them, else the dragged one. */
	let dragSet = $state<Task[]>([]);
	/** The hidden date box behind the selection's "Pick a date…". */
	let bulkDateInput = $state<HTMLInputElement | null>(null);
	let pane = $state<TasksPane | null>(null);

	// ── Where we are (kept in the URL) ─────────────────────────────────────────

	let params = $derived(page.url.searchParams);
	let projectId = $derived(params.get('project') || null);
	let filterId = $derived(projectId ? null : params.get('filter') || null);
	let searchQuery = $derived(projectId || filterId ? '' : params.get('q') ?? '');
	let view = $derived.by((): TaskView => {
		if (projectId) return 'project';
		if (filterId) return 'filter';
		if (searchQuery) return 'search';
		const v = params.get('view');
		// With no view in the URL, the one picked in Settings ("Open on").
		return v === 'inbox' || v === 'upcoming' || v === 'today' || v === 'karma' || v === 'reporting' || v === 'projects' ? v : settings.startView;
	});
	let taskId = $derived(params.get('task') || null);
	/** Done tasks are listed in the Inbox and projects when Settings → General says so. */
	let completedShown = $derived(settings.showCompleted && (view === 'project' || view === 'inbox'));
	/** The done tasks shown, each after the open ones of its own section (or the Inbox board's priority column). */
	let doneTop = $derived(completedShown ? completed.filter((t) => t.parent_id === null) : []);
	const doneIn = (sectionId: string | null) => doneTop.filter((t) => t.project_id === projectId && t.section_id === sectionId);
	/** Phones: the Browse tab (account, filters, projects) in place of the list. */
	let browsing = $derived(!projectId && !filterId && params.get('view') === 'browse');
	let project = $derived(projects.find((p) => p.id === projectId) ?? null);
	let filter = $derived(filters.find((f) => f.id === filterId) ?? null);
	let today = $derived(ymd(now));
	let tomorrow = $derived(addDays(today, 1));
	let groupCtx = $derived<GroupCtx>({ projects, sections, today });

	function go(query: Record<string, string | number | null>, replaceState = false) {
		const q = new URLSearchParams();
		for (const [k, v] of Object.entries(query)) if (v !== null) q.set(k, String(v));
		const s = q.toString();
		goto(`${resolve('/tasks' as any)}${s ? `?${s}` : ''}`, { noScroll: true, keepFocus: true, replaceState });
	}

	function here(): Record<string, string | number | null> {
		if (view === 'search') return { q: searchQuery };
		return projectId ? { project: projectId } : filterId ? { filter: filterId } : { view };
	}

	function openTask(task: Task) {
		go({ ...here(), task: task.id });
	}

	function closeTask() {
		go(here());
	}

	/** The task's project or section, from its breadcrumb. */
	function goPlace(to: { project_id: string | null; section_id: string | null }) {
		const base = resolve('/tasks' as any);
		const url = to.project_id ? `${base}?project=${to.project_id}${to.section_id ? `#task-cat-${to.section_id}` : ''}` : `${base}?view=inbox`;
		goto(url, { noScroll: !to.section_id, keepFocus: true });
	}

	// ── What is shown ──────────────────────────────────────────────────────────

	let subtaskMap = $derived.by(() => {
		const map = new Map<string, Task[]>();
		const seen = new Set<string>();
		// The open tasks' subtasks, then the done subtasks of done tasks (shown in their sections).
		for (const t of [...tasks, ...completed]) {
			if (t.parent_id === null || seen.has(t.id)) continue;
			seen.add(t.id);
			const list = map.get(t.parent_id) ?? [];
			list.push(t);
			map.set(t.parent_id, list);
		}
		for (const list of map.values()) list.sort(byPosition);
		return map;
	});
	const subtasksOf = (id: string) => subtaskMap.get(id) ?? [];
	let parentOf = $derived(parentFinder(tasks));
	/** The faded date and time a task shows when it hasn't its own (subtaskTimes.ts). */
	function passiveOf(task: Task) {
		const parent = parentOf(task);
		return passiveDue(task, parent, subtasksOf(parent?.id ?? task.id));
	}

	/** Open timed tasks whose times overlap, on any date (clashes.ts). */
	let clashMap = $derived(clashesOf(tasks));
	const clashOf = (id: string) => clashMap.get(id) ?? [];

	let open = $derived(tasks.filter((t) => !t.completed_at));
	let topLevel = $derived(open.filter((t) => t.parent_id === null));
	let dated = $derived(open.filter((t) => t.due_date));
	let lastUpcoming = $derived(addDays(today, UPCOMING_DAYS));

	/** The pane's counts: open tasks with their subtasks (a subtask shares its parent's project and section). */
	let counts = $derived.by(() => {
		const byProject: Record<string, number> = {};
		const bySection: Record<string, number> = {};
		for (const t of open) {
			if (t.project_id !== null) byProject[t.project_id] = (byProject[t.project_id] ?? 0) + 1;
			if (t.section_id !== null) bySection[t.section_id] = (bySection[t.section_id] ?? 0) + 1;
		}
		const byFilter: Record<string, number> = {};
		for (const f of filters) byFilter[f.id] = open.filter(compileFilter(f.criteria, groupCtx)).length;
		return {
			filters: byFilter,
			inbox: open.filter((t) => t.project_id === null).length,
			today: dated.filter((t) => t.due_date! <= today).length,
			upcoming: dated.filter((t) => t.due_date! > today && t.due_date! <= lastUpcoming).length,
			projects: byProject,
			sections: bySection,
		};
	});
	/** The project's open tasks with no section, subtasks included, for the board's "No section" head. */
	let unsectionedCount = $derived(open.filter((t) => t.project_id === projectId && t.section_id === null).length);
	/** Minutes of open work rolled up to each project and section (subtasks included). */
	/**
	 * Minutes of the work Today counts (due today or overdue). A parent whose duration is its
	 * subtasks' total is left out when some of those subtasks are in the count themselves.
	 */
	let dueMinutes = $derived.by(() => {
		const due = dated.filter((t) => t.due_date! <= today);
		const ids = new Set(due.map((t) => t.id));
		let total = 0;
		for (const t of due) {
			const m = t.duration_minutes ?? 0;
			if (!m) continue;
			if (t.parent_id === null && subtaskMinutes(subtasksOf(t.id)) !== null && subtasksOf(t.id).some((s) => ids.has(s.id))) continue;
			total += m;
		}
		return total;
	});
	let minutes = $derived({ ...durationTotals(open, subtasksOf), today: dueMinutes });

	/**
	 * Minutes of open work in a group's tasks. A parent whose duration is its subtasks' total is
	 * left out when some of those subtasks are in the group themselves, so nothing counts twice.
	 */
	function groupMinutes(list: Task[]): number {
		const ids = new Set(list.map((t) => t.id));
		let total = 0;
		for (const t of list) {
			const m = t.duration_minutes ?? 0;
			if (!m || t.completed_at) continue;
			if (subtaskMinutes(subtasksOf(t.id)) !== null && subtasksOf(t.id).some((s) => ids.has(s.id))) continue;
			total += m;
		}
		return total;
	}

	let inboxTasks = $derived(topLevel.filter((t) => t.project_id === null).sort(byPosition));
	let overdue = $derived(dated.filter((t) => t.due_date! < today).sort(byDue));
	let todayTasks = $derived(dated.filter((t) => t.due_date === today).sort(byDue));
	/**
	 * What Today lists: due subtasks under their parents, once each, so a parent with
	 * anything overdue sits in Overdue. With subtasks turned off, every due task on its own.
	 */
	let overdueRows = $derived(settings.showSubtasks ? taskRoots(overdue, parentOf) : overdue);
	/**
	 * How Today ranks a row: its priority and time, or those of its most urgent subtask due
	 * today when it's listed with them (a parent due later still shows at its subtask's time).
	 */
	let todayRank = $derived.by(() => {
		const rank = new Map<string, Task>();
		const inOverdue = new Set(overdueRows.map((t) => t.id));
		for (const t of todayTasks) {
			const root = settings.showSubtasks ? parentOf(t) ?? t : t;
			if (inOverdue.has(root.id)) continue;
			const r = rank.get(root.id) ?? { ...root, due_date: today, due_time: null };
			const time = t.due_time && (!r.due_time || t.due_time < r.due_time) ? t.due_time : r.due_time;
			rank.set(root.id, { ...r, priority: Math.min(r.priority, t.priority) as Task['priority'], due_time: time });
		}
		return rank;
	});
	/**
	 * Today's order: earliest time first, then priority among the same time; untimed rows
	 * last, by priority. Overdue rows stay ahead, oldest first.
	 */
	let byToday = $derived((a: Task, b: Task) => {
		const ra = todayRank.get(a.id), rb = todayRank.get(b.id);
		if (!ra || !rb) return ra ? 1 : rb ? -1 : byDue(a, b);
		return byDue(ra, rb);
	});
	let todayRows = $derived.by(() => {
		if (!settings.showSubtasks) return [...todayTasks].sort(byToday);
		const inOverdue = new Set(overdueRows.map((t) => t.id));
		return taskRoots(todayTasks, parentOf).filter((t) => !inOverdue.has(t.id)).sort(byToday);
	});
	let dueSubtasks = $derived(shownWhenDue(today));
	/**
	 * What Upcoming lists: each task once, on the first day it or one of its subtasks is
	 * due, with those subtasks under it (as in Today). With subtasks turned off, every
	 * dated task on its own day.
	 */
	let upcomingRows = $derived.by(() => {
		const at = new Map<string, { task: Task; date: string }>();
		for (const t of dated.filter((t) => t.due_date! > today).sort(byDue)) {
			const root = settings.showSubtasks ? parentOf(t) ?? t : t;
			if (!at.has(root.id)) at.set(root.id, { task: root, date: t.due_date! });
		}
		return [...at.values()];
	});
	const upcomingWhere = (test: (date: string) => boolean) => upcomingRows.filter((r) => test(r.date)).map((r) => r.task);
	/** The subtasks Upcoming lists under a task: those due after today, and undated ones of a task due after today. */
	const upcomingSubtasks = (parent: Task, s: Task) => (s.due_date ? s.due_date > today : !!parent.due_date && parent.due_date > today);
	/** The subtask filter of the view's nested rows: Today's and Upcoming's. */
	let subtaskShown = $derived(view === 'today' ? dueSubtasks : view === 'upcoming' ? upcomingSubtasks : null);
	let upcomingDays = $derived.by(() => {
		const days: { date: string; tasks: Task[] }[] = [];
		// Upcoming starts tomorrow: today's tasks are in Today.
		for (let i = 1; i <= UPCOMING_DAYS; i++) {
			const date = addDays(today, i);
			const list = upcomingWhere((d) => d === date);
			if (list.length) days.push({ date, tasks: list });
		}
		return days;
	});
	let later = $derived(upcomingWhere((d) => d > lastUpcoming));

	/** A filter's open tasks (subtasks too, flat), the details its rows show, and what a task added there gets. */
	let filterTest = $derived(filter ? compileFilter(filter.criteria, groupCtx) : null);
	let filterTasks = $derived(filterTest ? open.filter(filterTest).sort(byDue) : []);
	let filterFields = $derived(filter ? new Set(filter.fields) : null);
	let filterBase = $derived<AddDefaults>(filter ? filterDefaults(filter.criteria, groupCtx) : {});

	let projectSections = $derived(sections.filter((c) => c.project_id === projectId).sort((a, b) => a.position - b.position || a.id.localeCompare(b.id)));
	let unsectioned = $derived(topLevel.filter((t) => t.project_id === projectId && t.section_id === null).sort(byPosition));
	const inSection = (id: string) => topLevel.filter((t) => t.section_id === id).sort(byPosition);

	let drawerTask = $derived(
		taskId === null ? null
			: tasks.find((t) => t.id === taskId) ?? completed.find((t) => t.id === taskId) ?? (extraTask?.id === taskId ? extraTask : null),
	);
	let drawerParent = $derived(drawerTask?.parent_id ? tasks.find((t) => t.id === drawerTask!.parent_id) ?? null : null);

	/** "6 Nov" over "Tomorrow · Friday" or "Saturday". */
	function dayHeading(date: string) {
		const d = fromYmd(date);
		const weekday = d.toLocaleDateString(undefined, { weekday: 'long' });
		return {
			title: d.toLocaleDateString(undefined, { day: 'numeric', month: 'short' }),
			sub: daysBetween(today, date) === 1 ? `Tomorrow · ${weekday}` : weekday,
		};
	}

	function placeOf(task: Task) {
		const p = projects.find((x) => x.id === task.project_id);
		return { name: placeName(task, projects, sections), color: p ? projectColor(p.color) : null };
	}

	/** A row's place, less what its group's header already says: the section under a project, nothing under a section. */
	function rowPlace(task: Task) {
		if (groupBy === 'section') return null;
		if (groupBy !== 'project') return placeOf(task);
		const c = task.project_id ? sections.find((x) => x.id === task.section_id) : null;
		if (!c) return null;
		const p = projects.find((x) => x.id === task.project_id);
		return { name: c.name, color: p ? projectColor(p.color) : null };
	}

	// ── Layout: list, board or calendar ────────────────────────────────────────

	let layoutKey = $derived(view === 'project' ? `project:${projectId}` : view === 'filter' ? `filter:${filterId}` : view);
	/** Today's calendar is its hourly timeline (TodayTimeline). */
	let layoutOptions = $derived<readonly TaskLayout[]>(
		view === 'search' ? ['list']
			: view === 'projects' ? ['list', 'board']
			: ['list', 'board', 'calendar', 'table'],
	);
	let layout = $derived.by((): TaskLayout => {
		const l = layouts[layoutKey];
		return l && layoutOptions.includes(l) ? l : 'list';
	});

	/** Board: some section here has a description, so every column leaves a line for one. */
	let boardDescribed = $derived(layout === 'board' && view === 'project' && projectSections.some((c) => c.description));

	function setLayout(l: TaskLayout) {
		layouts = { ...layouts, [layoutKey]: l };
		saveLayouts(layouts);
		addingAt = null;
		addingSection = null;
	}

	// ── Grouping: Today, Upcoming and filters ──────────────────────────────────

	/** 'date' is Today's and Upcoming's own day sections; 'none' a filter's flat list. */
	let groupBy = $derived.by((): TaskGroupBy | 'date' => {
		if (view === 'filter') return filter?.group_by ?? 'none';
		if (view === 'today' || view === 'upcoming') return grouping[view] ?? 'date';
		return 'date';
	});

	/** What a task added in this view starts with, before its bucket's own values. */
	let baseDefaults = $derived<AddDefaults>(view === 'filter' ? filterBase : { due_date: view === 'upcoming' ? tomorrow : today });

	/** The view's tasks in buckets, or null when it isn't grouped (or is a calendar). */
	let buckets = $derived.by((): Bucket[] | null => {
		if (groupBy === 'date' || groupBy === 'none' || layout === 'calendar') return null;
		const source = view === 'filter' ? filterTasks
			: view === 'today' ? [...overdueRows, ...todayRows]
			: view === 'upcoming' ? upcomingRows.map((r) => r.task)
			: null;
		if (!source) return null;
		return groupTasks(source, groupBy, groupCtx, { allPriorities: layout === 'board', sort: view === 'today' ? byToday : undefined })
			.map((b) => ({ ...b, defaults: { ...baseDefaults, ...b.defaults } }));
	});

	let groupOptions = $derived(view === 'filter' ? FILTER_GROUPS : DATE_VIEW_GROUPS);
	let groupShown = $derived(layout !== 'calendar' && (view === 'today' || view === 'upcoming' || (view === 'filter' && !!filter)));

	async function setGroup(value: string) {
		addingAt = null;
		if (view === 'today' || view === 'upcoming') {
			grouping = { ...grouping, [view]: value as DateViewGroup };
			saveGrouping(grouping);
			return;
		}
		if (view !== 'filter' || !filter) return;
		const before = filter;
		// Shown at once; put back if the server says no.
		filters = filters.map((f) => (f.id === before.id ? { ...f, group_by: value as TaskGroupBy } : f));
		try {
			const saved = await api.tasks.filters.update(before.id, {
				name: before.name, color: before.color, criteria: before.criteria, fields: before.fields, group_by: value as TaskGroupBy,
			});
			filters = filters.map((f) => (f.id === saved.id ? saved : f));
		} catch (e) {
			filters = filters.map((f) => (f.id === before.id ? before : f));
			toast.error(errorDetail(e));
		}
	}

	type Column = {
		key: string;
		title: string;
		sub?: string;
		/** A dot before the title (a project's colour). */
		color?: string | null;
		tasks: Task[];
		/** Its done tasks, after the open ones, when completed tasks are shown. */
		done: Task[];
		overdue?: boolean;
		section?: TaskSection;
		/** What dropping a task here changes; null when nothing can be dropped here. */
		drop: TaskPatch | null;
		add: { key: string; defaults: AddDefaults } | null;
	};

	/** The board's columns: priorities in the Inbox, days in Today and Upcoming, sections in a project. */
	let columns = $derived.by((): Column[] => {
		if (buckets) {
			return buckets.map((b) => ({
				key: b.key, title: b.title, sub: b.sub, color: b.color, overdue: b.overdue, tasks: b.tasks, done: [],
				drop: b.drop, add: b.drop ? { key: b.key, defaults: b.defaults } : null,
			}));
		}
		if (view === 'filter') {
			return filter ? [{ key: 'filter', title: 'Tasks', tasks: filterTasks, done: [], drop: null, add: { key: 'main', defaults: filterBase } }] : [];
		}
		if (view === 'inbox') {
			return ([1, 2, 3, 4] as TaskPriority[]).map((p) => ({
				key: `pri:${p}`,
				title: `Priority ${p}`,
				tasks: inboxTasks.filter((t) => t.priority === p),
				done: doneTop.filter((t) => t.priority === p),
				drop: { priority: p },
				add: { key: p === 4 ? 'main' : `pri:${p}`, defaults: { priority: p } },
			}));
		}
		if (view === 'today') {
			const cols: Column[] = [];
			if (overdue.length) cols.push({ key: 'overdue', title: 'Overdue', tasks: overdueRows, done: [], overdue: true, drop: null, add: null });
			cols.push({ key: `date:${today}`, title: todayHeading(today), tasks: todayRows, done: [], drop: { due_date: today }, add: { key: 'main', defaults: { due_date: today } } });
			return cols;
		}
		if (view === 'upcoming') {
			const cols: Column[] = [];
			for (let i = 1; i <= UPCOMING_DAYS; i++) {
				const date = addDays(today, i);
				const head = dayHeading(date);
				cols.push({
					key: `date:${date}`,
					title: head.title,
					sub: head.sub,
					tasks: upcomingWhere((d) => d === date),
					done: [],
					drop: { due_date: date },
					add: { key: `date:${date}`, defaults: { due_date: date } },
				});
			}
			if (later.length) cols.push({ key: 'later', title: 'Later', tasks: later, done: [], drop: null, add: null });
			return cols;
		}
		if (!project) return [];
		// "No section" only when it has tasks, or is the project's only column, or its quick add is open (q).
		const showNone = unsectioned.length > 0 || doneIn(null).length > 0 || projectSections.length === 0 || addingAt === 'main';
		return [
			...(showNone
				? [{ key: 'cat:none', title: 'No section', tasks: unsectioned, done: doneIn(null), drop: { section_id: null }, add: { key: 'main', defaults: { project_id: project.id } } }]
				: []),
			...projectSections.map((c) => ({
				key: `cat:${c.id}`,
				title: c.name,
				section: c,
				tasks: inSection(c.id),
				done: doneIn(c.id),
				drop: { section_id: c.id },
				add: { key: `cat:${c.id}`, defaults: { project_id: project!.id, section_id: c.id } },
			})),
		];
	});

	/** The table's groups: the board's columns, but the Inbox as one list (its rows show their priority). */
	let tableGroups = $derived.by((): TableGroup[] => {
		if (view === 'inbox' && !buckets) return [{ key: 'inbox', title: null, tasks: inboxTasks, done: doneTop, add: { key: 'main', defaults: {} } }];
		return columns.map((c) => ({
			key: c.key, title: c.title, sub: c.sub, color: c.color, overdue: c.overdue, tasks: c.tasks, done: c.done, add: c.add,
		}));
	});

	/** The subtasks the table lists under a task, as the list would. */
	function tableSubrows(t: Task): Task[] {
		if (!settings.showSubtasks || t.parent_id !== null) return [];
		if (!(view === 'inbox' || view === 'project' || view === 'today' || view === 'upcoming')) return [];
		return subtasksOf(t.id).filter((s) => (settings.showCompleted || !s.completed_at) && (!subtaskShown || subtaskShown(t, s)));
	}

	/* Phones: the board shows one column a page, swiped sideways, with a dot for each page. */
	let boardEl = $state<HTMLElement | null>(null);
	let boardPage = $state(0);
	/** Every column the board draws, in order: the dots' labels. */
	let boardPages = $derived([
		...columns.map((c) => c.title),
		...(buckets && !columns.some((c) => c.add) ? ['New task'] : []),
		...(view === 'project' ? ['Add section'] : []),
	]);

	/** The board's pages, one a dot. Not the "Add section" gaps between a project's columns. */
	const boardPageEls = () => [...(boardEl?.querySelectorAll<HTMLElement>(':scope > [data-board-page]') ?? [])];

	function boardScrolled() {
		if (!boardEl || !boardEl.clientWidth) return;
		const left = boardEl.getBoundingClientRect().left;
		const away = boardPageEls().map((c) => Math.abs(c.getBoundingClientRect().left - left));
		if (away.length) boardPage = away.indexOf(Math.min(...away));
	}

	function showBoardPage(i: number) {
		const col = boardPageEls()[i];
		if (!boardEl || !col) return;
		const left = boardEl.scrollLeft + col.getBoundingClientRect().left - boardEl.getBoundingClientRect().left;
		boardEl.scrollTo({ left, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
	}

	// A new view starts on its first page; a page that went away moves to the last one.
	$effect(() => {
		void view;
		void projectId;
		boardPage = 0;
		boardEl?.scrollTo({ left: 0 });
	});
	$effect(() => {
		if (boardPage >= boardPages.length) boardPage = Math.max(0, boardPages.length - 1);
	});

	/** What the calendar shows: every dated task in Upcoming, the view's own tasks elsewhere. */
	/** On the calendar: its own date, or a faded one (a task's from its first timed subtask, a subtask's from its task's start). */
	const onCalendar = (t: Task) => !!t.due_date || (!t.completed_at && !!passiveOf(t));
	/** The list's tasks, and the subtasks their start times lend times to, each once. */
	function withLentSubtasks(list: Task[]): Task[] {
		const ids = new Set(list.map((t) => t.id));
		const out = [...list];
		for (const t of list) {
			if (t.parent_id !== null) continue;
			for (const s of subtasksOf(t.id)) {
				if (!ids.has(s.id) && !s.due_date && passiveOf(s)) {
					ids.add(s.id);
					out.push(s);
				}
			}
		}
		return out;
	}
	let calendarTasks = $derived(withLentSubtasks(
		view === 'upcoming' ? [...dated, ...topLevel.filter((t) => !t.due_date && onCalendar(t))]
			: view === 'filter' ? filterTasks.filter(onCalendar)
			: topLevel.filter((t) => onCalendar(t) && (view === 'inbox' ? t.project_id === null : t.project_id === projectId)),
	));
	/** What Today's timeline places: today's tasks and subtasks, those overdue left to the Overdue strip. */
	let todayTimeline = $derived.by(() => {
		const inOverdue = new Set(overdueRows.map((t) => t.id));
		return withLentSubtasks(todayTasks).filter((t) => !inOverdue.has(t.id) && !(t.parent_id && inOverdue.has(t.parent_id)));
	});
	let calendarUndated = $derived(
		view === 'upcoming' ? null
			: view === 'filter' ? filterTasks.filter((t) => !onCalendar(t))
			: topLevel.filter((t) => !onCalendar(t) && (view === 'inbox' ? t.project_id === null : t.project_id === projectId)),
	);
	/** Where a task added from the calendar goes. */
	let calendarDefaults = $derived<AddDefaults>(view === 'project' && projectId ? { project_id: projectId } : view === 'filter' ? filterBase : {});

	function moveToDate(task: Task, date: string | null) {
		patchTask(task, date ? { due_date: date } : { due_date: null, due_time: null });
	}

	/**
	 * Moves an Overdue group's tasks to `date`, keeping their times; reminders move with them.
	 * In Today that is every overdue task, subtasks included; elsewhere (a filter grouped by
	 * due date) only the group's own tasks.
	 */
	async function rescheduleOverdue(shown: Task[], date: string) {
		if (!date) return;
		const list = view === 'today' ? [...overdue] : [...shown];
		for (const t of list) await patchTask(t, { due_date: date });
		if (list.length) toast.success(`Rescheduled ${list.length} ${list.length === 1 ? 'task' : 'tasks'} to ${dayLabel(date, now)}`);
	}

	// ── Board drag and drop ────────────────────────────────────────────────────

	function cardDragStart(e: DragEvent, task: Task) {
		// Its grip is being dragged, to reorder within the column.
		if (sorting()) {
			e.preventDefault();
			return;
		}
		dragging = task;
		const list = selection.has(task.id) && selectedTasks.length > 1 ? selectedTasks : [task];
		dragSet = list;
		e.dataTransfer?.setData('text/plain', list.map((t) => plainText(t.title)).join('\n'));
		if (e.dataTransfer) {
			e.dataTransfer.effectAllowed = 'move';
			if (list.length > 1) {
				// One badge for the lot, in place of a picture of the one card.
				const badge = document.createElement('div');
				badge.className = 'task-drag-badge';
				badge.textContent = `${list.length} tasks`;
				document.body.append(badge);
				e.dataTransfer.setDragImage(badge, 16, 16);
				setTimeout(() => badge.remove());
			}
		}
	}

	function cardDragEnd() {
		dragging = null;
		dragSet = [];
		dropOver = null;
		cardDropAt = null;
	}

	/** The card a drop lands by, leaving out the cards being dragged. */
	function cardSpot(colEl: HTMLElement, y: number, ids: ReadonlySet<string>): { id: string; after: boolean } | null {
		const cards = [...colEl.querySelectorAll<HTMLElement>('[data-card-id]')].filter((c) => !ids.has(c.dataset.cardId!));
		const slot = slotAmong(cards, y);
		return slot ? { id: slot.el.dataset.cardId!, after: slot.after } : null;
	}

	/** A subtask follows its parent, so it can't be dropped on a project or section. */
	function canDrop(task: Task, col: Column): boolean {
		if (!col.drop) return false;
		return task.parent_id === null || !('project_id' in col.drop || 'section_id' in col.drop);
	}

	function colDragOver(e: DragEvent, col: Column) {
		if (!dragging || !canDrop(dragging, col)) return;
		e.preventDefault();
		if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
		dropOver = col.key;
		// Where the lists keep an order, the card goes where it's dropped, not just in the column.
		if (sortable && dragging.parent_id === null) {
			const next = cardSpot(e.currentTarget as HTMLElement, e.clientY, new Set(dragSet.map((t) => t.id)));
			if (next?.id !== cardDropAt?.id || next?.after !== cardDropAt?.after) cardDropAt = next;
		}
	}

	function colDragLeave(e: DragEvent, col: Column) {
		const el = e.currentTarget as HTMLElement;
		if (dropOver === col.key && !el.contains(e.relatedTarget as Node | null)) {
			dropOver = null;
			cardDropAt = null;
		}
	}

	function colDrop(e: DragEvent, col: Column) {
		e.preventDefault();
		const task = dragging;
		const list = dragSet;
		const at = cardDropAt;
		cardDragEnd();
		if (!task) return;
		if (list.length <= 1) {
			withFlip(() => dropOnColumn(task, col, at));
			return;
		}
		// The picked tasks land together, in the order they're shown, each after the one before.
		withFlip(async () => {
			let by = at;
			let moved = 0;
			for (const t of list) {
				const fresh = findTask(t.id);
				if (!fresh || !canDrop(fresh, col)) continue;
				await dropOnColumn(fresh, col, by);
				moved++;
				if (sortable && fresh.parent_id === null) by = { id: fresh.id, after: true };
			}
			if (moved) toast.success(`Moved ${countOf(moved)} to ${col.title}`);
		});
	}

	/** A card held by touch and let go (sortHold): in a column, by the card it landed next to. */
	function boardDrop(d: SortDrop) {
		if (d.kind === 'sub') return dropTask(d);
		const task = tasks.find((t) => t.id === d.id);
		const col = columns.find((c) => c.key === d.scope);
		if (task && col) dropOnColumn(task, col, d.targetId && !d.into ? { id: d.targetId, after: d.after } : null);
	}

	/** Puts a card in a column, by the card `at` where the column keeps an order. */
	async function dropOnColumn(task: Task, col: Column, at: { id: string; after: boolean } | null) {
		if (!col.drop || !canDrop(task, col)) return;
		// Only send what actually changes; dropping back on its own column does nothing.
		const patch = Object.fromEntries(
			Object.entries(col.drop).filter(([k, v]) => task[k as keyof Task] !== v),
		) as TaskPatch;
		if (!sortable || task.parent_id !== null) {
			if (Object.keys(patch).length) patchTask(task, patch);
			return;
		}
		// The column's other change (a priority, say) first; then dropTask sets the section and the place.
		const { section_id: _, ...rest } = patch;
		if (Object.keys(rest).length) await patchTask(task, rest);
		const sectionId = col.drop && 'section_id' in col.drop ? col.drop.section_id ?? null : task.section_id;
		await dropTask({
			id: task.id, kind: 'top', targetId: at?.id ?? null, after: at?.after ?? true, into: false,
			zone: at ? null : sectionId ?? 'none', scope: col.key,
		});
	}

	// ── Rearranging by the grip ────────────────────────────────────────────────

	const topSiblings = (projectId: string | null, sectionId: string | null) =>
		topLevel.filter((t) => t.project_id === projectId && t.section_id === sectionId).sort(byPosition);

	/**
	 * Puts a task where it was dropped. A task dropped in another section joins it, and
	 * a subtask dropped under another task moves to it. Shown at once, put back on failure.
	 */
	async function dropTask(d: SortDrop) {
		const task = tasks.find((t) => t.id === d.id);
		const target = d.targetId ? tasks.find((t) => t.id === d.targetId) ?? null : null;
		if (!task) return;

		let moved: Task;
		let list: Task[];
		let patch: TaskPatch | null = null;
		if (d.kind === 'sub') {
			const parentId = d.into ? d.targetId : target?.parent_id;
			const parent = tasks.find((t) => t.id === parentId);
			if (!parent) return;
			if (parent.id !== task.parent_id) patch = { parent_id: parent.id };
			moved = { ...task, parent_id: parent.id, project_id: parent.project_id, section_id: parent.section_id };
			list = subtasksOf(parent.id);
		} else {
			const sectionId = d.zone !== null ? (d.zone === 'none' ? null : d.zone) : target?.section_id ?? null;
			if (sectionId !== task.section_id) patch = { section_id: sectionId };
			moved = { ...task, section_id: sectionId };
			list = topSiblings(task.project_id, sectionId);
		}

		const listIds = list.map((t) => t.id);
		const ids = placeBeside(listIds, task.id, target && !d.into ? target.id : null, d.after);
		if (!ids || (!patch && sameOrder(ids, listIds))) return;

		const before = tasks;
		const byId = new Map(list.map((t) => [t.id, t]));
		byId.set(task.id, moved);
		const positions = heldPositions(ids.map((id) => byId.get(id)!));
		tasks = tasks.map((t) => {
			const position = positions.get(t.id);
			return position === undefined ? t : { ...byId.get(t.id)!, position };
		});

		try {
			if (patch) await api.tasks.update(task.id, patch);
			const saved = new Map((await api.tasks.reorder(ids)).map((t) => [t.id, t]));
			tasks = tasks.map((t) => saved.get(t.id) ?? t);
			// A task's subtasks follow it to another section; a subtask's time, to its new task's total.
			if (patch) await reloadTasks();
		} catch (e) {
			tasks = before;
			toast.error(errorDetail(e));
			await reloadTasks();
		}
	}

	/** The arrow keys on a grip: a place up or down among the tasks shown with it. */
	function stepTask(id: string, kind: SortKind, by: -1 | 1) {
		const task = tasks.find((t) => t.id === id);
		if (!task) return;
		const list = kind === 'sub'
			? subtasksOf(task.parent_id!).filter((s) => !!s.completed_at === !!task.completed_at)
			: topSiblings(task.project_id, task.section_id);
		const to = stepTarget(list.map((t) => t.id), id, by);
		if (to) withFlip(() => dropTask({ id, kind, targetId: to.targetId, after: to.after, into: false, zone: null, scope: null }));
	}

	const sortApi: SortApi = { ondrop: dropTask, onstep: stepTask };
	/** A board's cards, which can also go to another column when held by touch. */
	const boardSortApi: SortApi = { ondrop: boardDrop, onstep: stepTask };
	/** A mouse: board cards drag by HTML5 drag. Touch holds them instead (sortHold). */
	const canHover = typeof window !== 'undefined' && !!window.matchMedia?.('(hover: hover)').matches;
	/** Lists in manual order have grips; Today, Upcoming, filters and search sort themselves. */
	let sortable = $derived(view === 'inbox' || view === 'project');

	// ── Stepping through tasks in the modal ────────────────────────────────────

	/** A task and the subtasks listed under it, in the views that nest them. */
	function withSubtasks(list: Task[]): Task[] {
		if (!((view === 'inbox' || view === 'project' || view === 'today' || view === 'upcoming') && settings.showSubtasks)) return list;
		return list.flatMap((t) => [
			t,
			...subtasksOf(t.id).filter((s) => (settings.showCompleted || !s.completed_at) && (!subtaskShown || subtaskShown(t, s))),
		]);
	}

	/** The tasks of the view in the order they are shown, for the modal's up / down. */
	let navOrder = $derived.by((): Task[] => {
		if (view === 'search') return [...searchOpen, ...searchDone];
		let list: Task[];
		if (layout === 'calendar' && view === 'today') list = [...overdueRows, ...todayTimeline].sort(byDue);
		else if (layout === 'calendar') list = [...calendarTasks].sort(byDue).concat(calendarUndated ?? []);
		else if (layout === 'table') list = tableGroups.flatMap((g) => withSubtasks([...g.tasks, ...g.done]));
		else if (layout === 'board' || buckets) list = columns.flatMap((c) => withSubtasks([...c.tasks, ...c.done]));
		else if (view === 'filter') list = filterTasks;
		else if (view === 'inbox') list = withSubtasks([...inboxTasks, ...doneTop]);
		else if (view === 'today') list = withSubtasks([...overdueRows, ...todayRows]);
		else if (view === 'upcoming') list = withSubtasks([...upcomingDays.flatMap((d) => d.tasks), ...later]);
		else list = withSubtasks([
			...unsectioned, ...doneIn(null),
			...projectSections.flatMap((c) => [...inSection(c.id), ...doneIn(c.id)]),
		]);
		return list;
	});

	/** The tasks either side of the open one: in the view, else among its sibling subtasks. */
	let neighbours = $derived.by((): { prev: Task | null; next: Task | null } => {
		const t = drawerTask;
		if (!t) return { prev: null, next: null };
		let list = navOrder;
		let i = list.findIndex((x) => x.id === t.id);
		if (i < 0 && t.parent_id !== null) {
			list = subtasksOf(t.parent_id);
			i = list.findIndex((x) => x.id === t.id);
		}
		if (i < 0) return { prev: null, next: null };
		return { prev: list[i - 1] ?? null, next: list[i + 1] ?? null };
	});

	/** Over the title while the pane is hidden: where the list lives ("Projects /"). */
	let crumb = $derived(view === 'project' ? 'Projects' : view === 'filter' ? 'Filters' : null);

	// Back and forward while the pane is hidden. WebView2 and Android's WebView have the
	// Navigation API, which knows whether there is anywhere to go; without it both stay on.
	type Nav = { canGoBack: boolean; canGoForward: boolean };
	const nav = (): Nav | undefined => (globalThis as unknown as { navigation?: Nav }).navigation;
	// Read again after each move (page.url changes).
	let canGoBack = $derived.by(() => {
		void page.url;
		return nav()?.canGoBack ?? true;
	});
	let canGoForward = $derived.by(() => {
		void page.url;
		return nav()?.canGoForward ?? true;
	});

	let heading = $derived(
		view === 'project' ? project?.name ?? 'Project'
			: view === 'filter' ? filter?.name ?? 'Filter'
			: view === 'inbox' ? 'Inbox' : view === 'today' ? 'Today' : view === 'karma' ? 'Karma' : view === 'reporting' ? 'Reporting: My completed tasks' : view === 'projects' ? 'Projects' : view === 'search' ? 'Search' : 'Upcoming',
	);

	// ── Search ─────────────────────────────────────────────────────────────────

	const SEARCH_OPEN_LIMIT = 200;
	const SEARCH_DONE_LIMIT = 100;

	let searchOpen = $state<Task[]>([]);
	let searchDone = $state<Task[]>([]);
	/** Where to go back to when the search is cleared. */
	let beforeSearch: Record<string, string | number | null> = {};
	/** Bumped on each search, so a slow one already typed past is dropped. */
	let searchLoad = 0;

	async function loadSearch() {
		const q = searchQuery;
		const n = ++searchLoad;
		if (!q) {
			searchOpen = [];
			searchDone = [];
			return;
		}
		const [found, done] = await Promise.all([
			api.tasks.list({ q, limit: SEARCH_OPEN_LIMIT }),
			api.tasks.list({ q, completed: true, limit: SEARCH_DONE_LIMIT }),
		]);
		if (n !== searchLoad) return;
		searchOpen = found;
		searchDone = done;
	}

	$effect(() => {
		void searchQuery;
		loadSearch().catch((e) => toast.error(errorDetail(e)));
	});

	// ?focus=search (Android's Search shortcut and widget, as "view=browse&focus=search"):
	// the cursor goes into the pane's search box, then the parameter is dropped.
	$effect(() => {
		if (params.get('focus') !== 'search' || !pane) return;
		const keep = browsing ? { view: 'browse' } : here();
		tick().then(() => {
			pane?.focusSearch();
			go(keep, true);
		});
	});

	function runSearch(text: string) {
		const q = text.trim();
		if (q) {
			if (view !== 'search') beforeSearch = browsing ? { view: 'browse' } : here();
			go({ q }, true);
		} else if (view === 'search') {
			go(beforeSearch, true);
		}
	}

	// ── Pins ───────────────────────────────────────────────────────────────────

	/** What the header's pin button pins, on the desktop. */
	let pinTarget = $derived.by((): PinTarget | null => {
		if (!isDesktop) return null;
		if (view === 'inbox' || view === 'today' || view === 'upcoming') return { kind: view, id: null };
		if (view === 'project' && project) return { kind: 'project', id: project.id };
		if (view === 'filter' && filter) return { kind: 'filter', id: filter.id };
		return null;
	});

	function pin(target: PinTarget) {
		pinToDesktop(target).catch((e) => toast.error(errorDetail(e)));
	}

	// Today's count on the Windows taskbar, the same number as the pane.
	$effect(() => {
		if (!loading && !error) setTaskbarCount(counts.today);
	});

	// ── Loading ────────────────────────────────────────────────────────────────

	async function loadAll() {
		try {
			[projects, sections, tasks, filters] = await Promise.all([
				api.tasks.projects.list(), api.tasks.sections.list(), api.tasks.list(), api.tasks.filters.list(),
			]);
			error = '';
		} catch (e) {
			error = errorDetail(e);
		} finally {
			loading = false;
		}
	}

	/**
	 * The done tasks of the project or Inbox on screen, shown or not (subtasks too):
	 * whether its menus offer "Archive completed tasks".
	 */
	let doneHere = $state<Task[]>([]);
	let doneHereLoad = 0;
	async function loadDoneHere() {
		const n = ++doneHereLoad;
		if (view !== 'project' && view !== 'inbox') {
			doneHere = [];
			return;
		}
		try {
			const list = view === 'project' && projectId
				? await api.tasks.list({ completed: true, project_id: projectId, limit: 1000 })
				: await api.tasks.list({ completed: true, inbox: true, limit: 1000 });
			if (n === doneHereLoad) doneHere = list;
		} catch {
			// The menus just leave Archive out.
		}
	}
	$effect(() => {
		void view; void projectId; void tasks;
		untrack(() => loadDoneHere());
	});

	async function reloadTasks() {
		try {
			tasks = await api.tasks.list();
			if (completedShown) await loadCompleted();
			if (view === 'search') await loadSearch();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/** Bumped on each load, so a slow load for a view already left is dropped. */
	let completedLoad = 0;

	async function loadCompleted() {
		const n = ++completedLoad;
		const list = view === 'project' && projectId
			? await api.tasks.list({ completed: true, project_id: projectId })
			: await api.tasks.list({ completed: true, inbox: true });
		if (n === completedLoad) completed = list;
	}

	// The done tasks of the view on screen, loaded when it opens or the setting is turned on.
	$effect(() => {
		void view; void projectId;
		completed = [];
		completedLoad++;
		if (!completedShown) return;
		loadCompleted().catch((e) => toast.error(errorDetail(e)));
	});

	// A new view starts with no quick add open.
	$effect(() => {
		void view; void projectId; void filterId;
		addingAt = null;
		addingSection = null;
		renamingSection = null;
		inlineEditId = null;
	});

	// A section picked in the pane (#task-cat-<id>) is scrolled into view once it is on screen.
	$effect(() => {
		const hash = page.url.hash;
		void layout; void projectId;
		if (loading || !hash.startsWith('#task-cat-')) return;
		tick().then(() => document.getElementById(hash.slice(1))?.scrollIntoView({ behavior: 'smooth', block: 'start' }));
	});

	// ?task= for a task not in the open list (e.g. a done one, from search) is fetched.
	$effect(() => {
		const id = taskId;
		if (id === null || loading || tasks.some((t) => t.id === id) || completed.some((t) => t.id === id) || extraTask?.id === id) return;
		api.tasks.get(id)
			.then((t) => (extraTask = t))
			.catch(() => {
				toast.error('That task no longer exists');
				closeTask();
			});
	});

	// ── Changes ────────────────────────────────────────────────────────────────

	function replace(updated: Task) {
		tasks = tasks.map((t) => (t.id === updated.id ? updated : t));
		completed = completed.map((t) => (t.id === updated.id ? updated : t));
		searchOpen = searchOpen.map((t) => (t.id === updated.id ? updated : t));
		searchDone = searchDone.map((t) => (t.id === updated.id ? updated : t));
		if (extraTask?.id === updated.id) extraTask = updated;
	}

	function shownHere(task: Task): boolean {
		if (view === 'project') return task.project_id === projectId;
		if (view === 'inbox') return task.project_id === null;
		if (view === 'filter') return filterTest?.(task) ?? false;
		if (view === 'today') return !!task.due_date && task.due_date <= today;
		if (view === 'search') return false;
		return !!task.due_date && task.due_date > today;
	}

	async function addTask(data: TaskIn) {
		try {
			const created = await api.tasks.create(data);
			tasks = [...tasks, created];
			if (created.remind_at) askReminderPermission();
			if (!shownHere(created)) toast.success(`Added to ${placeName(created, projects, sections)}${created.due_date ? `, ${dayLabel(created.due_date, now)}` : ''}`);
		} catch (e) {
			toast.error(errorDetail(e));
			throw e;
		}
	}

	async function addSubtask(parent: Task, data: Omit<TaskIn, 'parent_id' | 'project_id' | 'section_id'>) {
		try {
			const created = await api.tasks.create({ ...data, parent_id: parent.id });
			tasks = [...tasks, created];
			if (created.remind_at) askReminderPermission();
			// tasks-core added its time to the task's total.
			if (created.duration_minutes) await reloadTasks();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	async function patchTask(task: Task, patch: TaskPatch) {
		// tasks-core moves the reminder with a new date or time, or gives a dated task its default one.
		try {
			const updated = await api.tasks.update(task.id, patch);
			replace(updated);
			if (updated.remind_at && updated.remind_at !== task.remind_at) askReminderPermission();
			// A move carries the subtasks along on the server.
			if (('project_id' in patch || 'section_id' in patch) && task.parent_id === null) await reloadTasks();
			// tasks-core moved a subtask's time in or out of its task's total.
			else if (task.parent_id !== null && ('duration_minutes' in patch || 'parent_id' in patch)) await reloadTasks();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	async function toggleTask(task: Task) {
		try {
			const updated = await (task.completed_at ? api.tasks.reopen(task.id) : api.tasks.complete(task.id));
			replace(updated);
			// A repeating task is still open: it moved to its next date.
			if (!task.completed_at && !updated.completed_at && updated.due_date) {
				toast.success(`Next: ${dayLabel(updated.due_date, now)}`);
				return;
			}
			if (task.completed_at) completed = completed.filter((t) => t.id !== task.id);
			else if (task.parent_id === null || !settings.showCompleted) {
				// It leaves the list, so a slip of the mouse can be put right from here.
				toast.withAction(`Completed "${plainText(task.title)}"`, 'Undo', () => void reopenTask(updated));
			}
			await reloadTasks();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/** Undo from the "Completed" toast. */
	async function reopenTask(task: Task) {
		try {
			replace(await api.tasks.reopen(task.id));
			completed = completed.filter((t) => t.id !== task.id);
			await reloadTasks();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	async function deleteTask(task: Task) {
		const subs = subtasksOf(task.id);
		const ticked = !!task.completed_at || !!task.recurrence || subs.some((s) => s.completed_at);
		const what = `"${plainText(task.title)}"${subs.length ? ` and its ${subs.length} subtask${subs.length > 1 ? 's' : ''}` : ''}`;
		if (!(await confirmDialog(`Delete ${what}?${ticked ? ' Its completions leave Reporting and Karma too.' : ''}`))) return;
		await removeTask(task, 'delete');
	}

	/** Only for a done task: it leaves the lists, its ticks stay in Reporting and Karma. */
	async function archiveTask(task: Task) {
		await removeTask(task, 'archive');
	}

	async function removeTask(task: Task, how: 'delete' | 'archive') {
		try {
			await (how === 'delete' ? api.tasks.delete(task.id) : api.tasks.archive(task.id));
			tasks = tasks.filter((t) => t.id !== task.id && t.parent_id !== task.id);
			completed = completed.filter((t) => t.id !== task.id);
			searchOpen = searchOpen.filter((t) => t.id !== task.id);
			searchDone = searchDone.filter((t) => t.id !== task.id);
			if (taskId === task.id) closeTask();
			toast.success(how === 'delete' ? 'Task deleted' : 'Task archived');
			if (task.parent_id !== null && task.duration_minutes) await reloadTasks();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	function openMove(list: Task[]) {
		moveQuery = '';
		movingTasks = list;
	}

	/**
	 * Moves tasks to a project or section; their subtasks go with them. A subtask follows
	 * its task, so a picked subtask stays where it is.
	 */
	async function moveTasks(list: Task[], projectId: string | null, sectionId: string | null) {
		movingTasks = null;
		const top = list.filter((t) => t.parent_id === null);
		const skipped = list.length - top.length;
		const changing = top.filter((t) => t.project_id !== projectId || t.section_id !== sectionId);
		const to = placeName({ project_id: projectId, section_id: sectionId }, projects, sections);
		if (list.length === 1) {
			if (!changing.length) return;
			await patchTask(changing[0], { project_id: projectId, section_id: sectionId });
			toast.success(`Moved to ${to}`);
			return;
		}
		let moved = 0;
		try {
			for (const t of changing) {
				replace(await api.tasks.update(t.id, { project_id: projectId, section_id: sectionId }));
				moved++;
			}
		} catch (e) {
			toast.error(errorDetail(e));
		}
		if (moved) await reloadTasks();
		clearSelection();
		const note = skipped ? ` (${skipped} subtask${skipped > 1 ? 's stay' : ' stays'} with ${skipped > 1 ? 'their tasks' : 'its task'})` : '';
		if (moved) toast.success(`Moved ${countOf(moved)} to ${to}${note}`);
		else if (skipped && !top.length) toast.error('Subtasks move with their task');
	}

	// ── Picking several tasks (Ctrl/Shift+click) ───────────────────────────────

	/** A task on screen, wherever it's listed. */
	function findTask(id: string): Task | null {
		return tasks.find((t) => t.id === id) ?? completed.find((t) => t.id === id)
			?? searchOpen.find((t) => t.id === id) ?? searchDone.find((t) => t.id === id) ?? null;
	}

	/** The task rows on screen, top to bottom (a board, column by column). */
	function shownIds(): string[] {
		if (typeof document === 'undefined') return [];
		// With a task open, the rows to pick are its sub-tasks.
		const rows = document.querySelectorAll<HTMLElement>(`${taskId ? '.task-modal' : '.tasks-main'} [data-select-id]`);
		return [...new Set([...rows].map((el) => el.dataset.selectId!))];
	}

	let selection = $derived(new Set(selectedIds));
	/** The picked tasks still there, in the order they're shown. */
	let selectedTasks = $derived.by(() => {
		const list = selectedIds.map(findTask).filter((t): t is Task => !!t);
		const order = new Map(shownIds().map((id, i) => [id, i]));
		return list.sort((a, b) => (order.get(a.id) ?? Infinity) - (order.get(b.id) ?? Infinity));
	});

	function selectTask(task: Task, how: 'toggle' | 'range') {
		if (how === 'range' && selectAnchor) {
			const ids = shownIds();
			const a = ids.indexOf(selectAnchor);
			const b = ids.indexOf(task.id);
			if (a >= 0 && b >= 0) {
				selectedIds = [...new Set([...selectedIds, ...ids.slice(Math.min(a, b), Math.max(a, b) + 1)])];
				return;
			}
		}
		selectedIds = selection.has(task.id) ? selectedIds.filter((id) => id !== task.id) : [...selectedIds, task.id];
		selectAnchor = task.id;
	}

	function clearSelection() {
		selectedIds = [];
		selectAnchor = null;
	}

	function selectAll() {
		const ids = shownIds();
		selectedIds = ids;
		selectAnchor = ids.at(-1) ?? null;
	}

	/** The right-click menu over the task list: where it opened, or null. */
	let listMenu = $state<{ x: number; y: number } | null>(null);
	let listMenuEl = $state<HTMLDivElement | null>(null);

	function openListMenu(e: MouseEvent) {
		if (e.defaultPrevented || (typeof matchMedia !== 'undefined' && matchMedia('(hover: none)').matches)) return;
		const el = e.target as HTMLElement | null;
		// Text boxes and links keep the browser's own menu.
		if (el?.closest('input, textarea, select, a, [contenteditable="true"]')) return;
		if (!shownIds().length) return;
		e.preventDefault();
		listMenu = { x: Math.min(e.clientX, innerWidth - 200), y: Math.min(e.clientY, innerHeight - 96) };
	}

	function chooseListMenu(id: 'all' | 'none') {
		listMenu = null;
		if (id === 'all') selectAll();
		else clearSelection();
	}

	$effect(() => {
		if (!listMenu) return;
		listMenuEl?.querySelector<HTMLButtonElement>('button')?.focus();
		const close = (e: Event) => {
			if (e instanceof KeyboardEvent ? e.key === 'Escape' : !listMenuEl?.contains(e.target as Node)) listMenu = null;
		};
		const shut = () => (listMenu = null);
		addEventListener('pointerdown', close, true);
		addEventListener('keydown', close, true);
		addEventListener('blur', shut);
		addEventListener('resize', shut);
		addEventListener('scroll', shut, true);
		return () => {
			removeEventListener('pointerdown', close, true);
			removeEventListener('keydown', close, true);
			removeEventListener('blur', shut);
			removeEventListener('resize', shut);
			removeEventListener('scroll', shut, true);
		};
	});

	// Another view, or opening or closing a task, starts with nothing picked.
	$effect(() => {
		void view;
		void projectId;
		void filterId;
		void searchQuery;
		void taskId;
		clearSelection();
	});

	const countOf = (n: number) => `${n} ${n === 1 ? 'task' : 'tasks'}`;

	async function bulkDate(date: string | null) {
		const list = [...selectedTasks];
		for (const t of list) {
			if (t.due_date === date) continue;
			await patchTask(t, date ? { due_date: date } : { due_date: null, due_time: null });
		}
		toast.success(date ? `${countOf(list.length)} due ${dayLabel(date, now)}` : `Took the date off ${countOf(list.length)}`);
	}

	/** Monday of next week. */
	function nextMonday(): string {
		const dow = fromYmd(today).getDay();
		return addDays(today, (8 - dow) % 7 || 7);
	}

	function onBulkDate(id: string) {
		if (id === 'today') bulkDate(today);
		else if (id === 'tomorrow') bulkDate(tomorrow);
		else if (id === 'nextweek') bulkDate(nextMonday());
		else if (id === 'none') bulkDate(null);
		else if (id === 'pick' && bulkDateInput) {
			bulkDateInput.value = today;
			try {
				bulkDateInput.showPicker();
			} catch {
				bulkDateInput.focus();
			}
		}
	}

	async function bulkPriority(id: string) {
		const priority = Number(id.slice(1)) as Task['priority'];
		const list = [...selectedTasks];
		for (const t of list) if (t.priority !== priority) await patchTask(t, { priority });
		toast.success(`${countOf(list.length)} set to priority ${priority}`);
	}

	async function bulkDuration(id: string) {
		const minutes = id === 'none' ? null : Number(id.slice(1));
		// Subtasks first: they change what their parent's duration is.
		const list = [...selectedTasks].sort((a, b) => Number(!a.parent_id) - Number(!b.parent_id));
		let kept = 0;
		for (const t of list) {
			// tasks-core keeps such a task's duration at its subtasks' total.
			if (!t.parent_id && subtaskMinutes(subtasksOf(t.id)) !== null) kept++;
			else if (t.duration_minutes !== minutes) await patchTask(t, { duration_minutes: minutes });
		}
		const set = list.length - kept;
		if (set) toast.success(minutes ? `${countOf(set)} set to ${formatDuration(minutes)}` : `Took the duration off ${countOf(set)}`);
		if (kept) toast.success(`${countOf(kept)} kept the total of ${kept === 1 ? 'its' : 'their'} subtasks`);
	}

	async function bulkComplete() {
		const list = selectedTasks.filter((t) => !t.completed_at);
		clearSelection();
		for (const t of list) await toggleTask(t);
	}

	async function bulkDelete() {
		const list = [...selectedTasks];
		// A picked subtask of a picked task goes with it.
		const ids = new Set(list.map((t) => t.id));
		const roots = list.filter((t) => !t.parent_id || !ids.has(t.parent_id));
		if (!roots.length) return;
		if (!(await confirmDialog(`Delete ${countOf(roots.length)}? Their subtasks go too.`))) return;
		let gone = 0;
		try {
			for (const t of roots) {
				await api.tasks.delete(t.id);
				gone++;
			}
		} catch (e) {
			toast.error(errorDetail(e));
		}
		const dead = (t: Task) => ids.has(t.id) || (t.parent_id !== null && ids.has(t.parent_id));
		completed = completed.filter((t) => !dead(t));
		searchOpen = searchOpen.filter((t) => !dead(t));
		searchDone = searchDone.filter((t) => !dead(t));
		if (taskId && ids.has(taskId)) closeTask();
		clearSelection();
		await reloadTasks();
		if (gone) toast.success(`Deleted ${countOf(gone)}`);
	}

	/** Tasks dropped on the side pane: on a project, a section or the Inbox moves them; on Today dates them. */
	function dropOnPane(to: { project_id: string | null; section_id: string | null } | { due_date: string }) {
		const list = dragSet.length ? dragSet : dragging ? [dragging] : [];
		cardDragEnd();
		if (!list.length) return;
		if ('due_date' in to) {
			const date = to.due_date;
			(async () => {
				for (const t of list) if (t.due_date !== date) await patchTask(t, { due_date: date });
				toast.success(`${countOf(list.length)} due ${dayLabel(date, now)}`);
			})();
		} else {
			moveTasks(list, to.project_id, to.section_id);
		}
	}

	/** An open copy just under it, with copies of its subtasks. */
	async function duplicateTask(task: Task) {
		const copy = (t: Task, parentId: string | null): TaskIn => ({
			title: t.title, description: t.description, project_id: t.project_id, section_id: t.section_id, parent_id: parentId,
			priority: t.priority, due_date: t.due_date, due_time: t.due_time, duration_minutes: t.duration_minutes,
			location: t.location, remind_at: t.remind_at, recurrence: t.recurrence,
		});
		try {
			const siblings = task.parent_id ? [...subtasksOf(task.parent_id)].sort(byPosition) : topSiblings(task.project_id, task.section_id);
			const created = await api.tasks.create(copy(task, task.parent_id));
			if (task.parent_id === null) {
				for (const sub of [...subtasksOf(task.id)].sort(byPosition)) await api.tasks.create(copy(sub, created.id));
			}
			const ids = siblings.map((t) => t.id);
			ids.splice(ids.indexOf(task.id) + 1, 0, created.id);
			await api.tasks.reorder(ids);
			await reloadTasks();
			if (created.remind_at) askReminderPermission();
			toast.success(`Duplicated "${plainText(task.title)}"`);
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/** Works whether or not the Completed section is shown, so it asks the DB for this page's done tasks. */
	async function clearCompleted(how: 'delete' | 'archive', section?: TaskSection) {
		let ids: string[];
		try {
			// Done subtasks of open tasks too, so a task's count drops to its open subtasks.
			const done = section
				? (await api.tasks.list({ completed: true, project_id: section.project_id, limit: 1000 })).filter((t) => t.section_id === section.id)
				: projectId
					? await api.tasks.list({ completed: true, project_id: projectId, limit: 1000 })
					: await api.tasks.list({ completed: true, inbox: true, limit: 1000 });
			ids = done.map((t) => t.id);
		} catch (e) {
			toast.error(errorDetail(e));
			return;
		}
		if (!ids.length) {
			toast.success('No completed tasks here');
			return;
		}
		const n = `${ids.length} completed task${ids.length > 1 ? 's' : ''} ${section ? `in "${section.name}"` : 'here'}`;
		const ask = how === 'delete'
			? `Delete all ${n}? They leave Reporting and Karma too. This can't be undone.`
			: `Archive all ${n}? They leave the lists; Reporting and Karma keep them.`;
		const opts = how === 'archive' ? { title: 'Archive', confirmLabel: 'Archive', archive: true } : undefined;
		if (!(await confirmDialog(ask, opts))) return;
		try {
			await (how === 'delete' ? api.tasks.deleteCompleted(ids) : api.tasks.archiveCompleted(ids));
			const gone = new Set(ids);
			tasks = tasks.filter((t) => !gone.has(t.id) && !(t.parent_id && gone.has(t.parent_id)));
			completed = completed.filter((t) => !gone.has(t.id));
			if (taskId && gone.has(taskId)) closeTask();
			toast.success(how === 'delete' ? 'Completed tasks deleted' : 'Completed tasks archived');
			await reloadTasks();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	// ── Projects and sections ────────────────────────────────────────────────

	function newProject() {
		projectDialog = { id: null, name: '', color: PROJECT_COLORS[(projects.length + 6) % PROJECT_COLORS.length].key };
	}

	function editProject(p: TaskProject) {
		projectDialog = { id: p.id, name: p.name, color: p.color ?? 'grey' };
	}

	async function saveProject() {
		if (!projectDialog || !projectDialog.name.trim()) return;
		const data = { name: projectDialog.name.trim(), color: projectDialog.color };
		try {
			if (projectDialog.id === null) {
				const created = await api.tasks.projects.create(data);
				projects = [...projects, created];
				go({ project: created.id });
			} else {
				const updated = await api.tasks.projects.update(projectDialog.id, data);
				projects = projects.map((p) => (p.id === updated.id ? updated : p));
			}
			projectDialog = null;
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	async function toggleFavorite(p: TaskProject) {
		try {
			const updated = await api.tasks.projects.update(p.id, { name: p.name, favorite: !p.favorite });
			projects = projects.map((x) => (x.id === updated.id ? updated : x));
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	async function deleteProject(p: TaskProject) {
		const n = counts.projects[p.id] ?? 0;
		if (!(await confirmDialog(`Delete project "${p.name}"${n ? ` and its ${n} open task${n > 1 ? 's' : ''}` : ''}? Its done tasks go too.`))) return;
		try {
			await api.tasks.projects.delete(p.id);
			projects = projects.filter((x) => x.id !== p.id);
			sections = sections.filter((c) => c.project_id !== p.id);
			if (projectId === p.id) go({ view: 'inbox' });
			await reloadTasks();
			toast.success(`Deleted "${p.name}"`);
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/** Shows the new order at once, and puts the old one back if saving fails. */
	async function reorderProjects(ids: string[]) {
		const before = projects;
		const byId = new Map(projects.map((p) => [p.id, p]));
		projects = ids.map((id) => byId.get(id)).filter((p): p is TaskProject => !!p);
		try {
			projects = await api.tasks.projects.reorder(ids);
		} catch (e) {
			projects = before;
			toast.error(errorDetail(e));
		}
	}

	function startSection(at: number) {
		addingSection = at;
		newSection = '';
		newSectionDesc = '';
	}

	/** Adds the form's section where it was opened: at the end, or between two sections. */
	async function addSection() {
		const name = newSection.trim();
		const at = addingSection ?? projectSections.length;
		const pid = projectId;
		if (!name || !pid) return;
		const order = projectSections.map((c) => c.id);
		try {
			const created = await api.tasks.sections.create({ project_id: pid, name, description: newSectionDesc.trim() || null });
			sections = [...sections, created];
			newSection = '';
			newSectionDesc = '';
			addingSection = null;
			const ids = at < order.length ? placeBeside(order, created.id, order[at], false) : null;
			if (ids) {
				const saved = new Map((await api.tasks.sections.reorder(pid, ids)).map((c) => [c.id, c]));
				sections = sections.map((c) => saved.get(c.id) ?? c);
			}
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	function newSectionDescKey(e: KeyboardEvent) {
		if (e.key !== 'Enter') return;
		e.preventDefault();
		if (e.shiftKey || e.altKey) {
			const box = e.currentTarget as HTMLTextAreaElement;
			box.setRangeText('\n', box.selectionStart, box.selectionEnd, 'end');
			newSectionDesc = box.value;
		} else {
			addSection();
		}
	}

	/** Opens a section's edit form: its name and description in one box, as in Todoist. */
	function editSection(c: TaskSection, focus: 'name' | 'desc' = 'name') {
		renamingSection = c.id;
		sectionName = c.name;
		sectionDesc = c.description ?? '';
		sectionFocus = focus;
	}

	async function saveSection(c: TaskSection) {
		const name = sectionName.trim();
		if (!name) return;
		const description = sectionDesc.trim() || null;
		renamingSection = null;
		if (name === c.name && description === (c.description ?? null)) return;
		try {
			const updated = await api.tasks.sections.update(c.id, { project_id: c.project_id, name, description });
			sections = sections.map((x) => (x.id === updated.id ? updated : x));
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/** In the description box: Enter saves; Shift+Enter or Alt+Enter starts a new line. */
	function sectionDescKey(e: KeyboardEvent, c: TaskSection) {
		if (e.key !== 'Enter') return;
		e.preventDefault();
		if (e.shiftKey || e.altKey) {
			const box = e.currentTarget as HTMLTextAreaElement;
			box.setRangeText('\n', box.selectionStart, box.selectionEnd, 'end');
			sectionDesc = box.value;
		} else {
			saveSection(c);
		}
	}

	function focusWhen(node: HTMLElement, on: boolean) {
		if (on) node.focus();
	}

	async function describeProject(p: TaskProject, description: string | null) {
		try {
			const updated = await api.tasks.projects.update(p.id, { name: p.name, description });
			projects = projects.map((x) => (x.id === updated.id ? updated : x));
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	async function deleteSection(c: TaskSection) {
		if (!(await confirmDialog(`Delete section "${c.name}"? Its tasks stay in the project.`))) return;
		try {
			await api.tasks.sections.delete(c.id);
			sections = sections.filter((x) => x.id !== c.id);
			await reloadTasks();
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/** Its tasks and their subtasks go with it. */
	async function moveSection(c: TaskSection, target: TaskProject) {
		movingSection = null;
		try {
			await api.tasks.sections.update(c.id, { project_id: target.id, name: c.name });
			sections = await api.tasks.sections.list();
			await reloadTasks();
			toast.success(`Moved "${c.name}" to ${target.name}`);
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/** A new name from the pane or the Projects screen; the description stays. */
	async function renameSection(c: TaskSection, text: string) {
		const name = text.trim();
		if (!name || name === c.name) return;
		try {
			const updated = await api.tasks.sections.update(c.id, { project_id: c.project_id, name });
			sections = sections.map((x) => (x.id === updated.id ? updated : x));
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	/**
	 * Puts a section before or after another (`targetId`), or last, in a project: its own,
	 * or another, where its tasks and their subtasks go with it. Shown at once; on failure
	 * the sections are read again.
	 */
	async function placeSection(id: string, toProject: string, targetId: string | null, after: boolean) {
		const moving = sections.find((c) => c.id === id);
		const target = projects.find((p) => p.id === toProject);
		if (!moving || !target || targetId === id) return;
		const current = sections
			.filter((c) => c.project_id === toProject)
			.sort((a, b) => a.position - b.position || a.id.localeCompare(b.id))
			.map((c) => c.id);
		// A target no longer in the project: it goes last.
		const ids = placeBeside(current, id, targetId, after) ?? placeBeside(current, id, null, after)!;
		const moved = moving.project_id !== toProject;
		if (!moved && sameOrder(ids, current)) return;

		const before = sections;
		const place = rankPositions(ids);
		sections = sections.map((c) => (place.has(c.id) ? { ...c, project_id: toProject, position: place.get(c.id)! } : c));
		try {
			if (moved) await api.tasks.sections.update(id, { project_id: toProject, name: moving.name });
			const saved = new Map((await api.tasks.sections.reorder(toProject, ids)).map((c) => [c.id, c]));
			sections = sections.map((c) => saved.get(c.id) ?? c);
			if (moved) {
				await reloadTasks();
				toast.success(`Moved "${moving.name}" to ${target.name}`);
			}
		} catch (e) {
			toast.error(errorDetail(e));
			// The move may have been saved before the order failed.
			sections = await api.tasks.sections.list().catch(() => before);
			if (moved) await reloadTasks().catch(() => {});
		}
	}

	/** Puts a section before or after another of the project's, and saves the order. Shown at once, put back on failure. */
	async function dropSection(id: string, targetId: string, after: boolean) {
		const current = projectSections.map((c) => c.id);
		const ids = current.includes(id) ? placeBeside(current, id, targetId, after) : null;
		if (!ids || !projectId || sameOrder(ids, current)) return;

		const before = sections;
		const place = rankPositions(ids);
		sections = sections.map((c) => (place.has(c.id) ? { ...c, position: place.get(c.id)! } : c));
		try {
			const saved = new Map((await api.tasks.sections.reorder(projectId, ids)).map((c) => [c.id, c]));
			sections = sections.map((c) => saved.get(c.id) ?? c);
		} catch (e) {
			sections = before;
			toast.error(errorDetail(e));
		}
	}

	/** The menu's Move up / Move down (left / right on the board). */
	function stepSection(c: TaskSection, by: -1 | 1) {
		const to = stepTarget(projectSections.map((x) => x.id), c.id, by);
		if (to) withFlip(() => dropSection(c.id, to.targetId, to.after));
	}

	function onSectionMenu(c: TaskSection, id: string) {
		if (id === 'up' || id === 'down') {
			stepSection(c, id === 'up' ? -1 : 1);
		} else if (id === 'rename') {
			editSection(c, 'name');
		} else if (id === 'describe') {
			editSection(c, 'desc');
		} else if (id === 'move') {
			movingSection = c;
		} else if (id === 'pin') {
			pin({ kind: 'section', id: c.id });
		} else if (id === 'clear' || id === 'archive') {
			clearCompleted(id === 'clear' ? 'delete' : 'archive', c);
		} else {
			deleteSection(c);
		}
	}

	// ── Filters ────────────────────────────────────────────────────────────────

	async function saveFilter(data: TaskFilterIn) {
		const editing = filterDialog;
		try {
			if (editing === 'new') {
				const created = await api.tasks.filters.create(data);
				filters = [...filters, created];
				filterDialog = null;
				go({ filter: created.id });
			} else if (editing) {
				const updated = await api.tasks.filters.update(editing.id, data);
				filters = filters.map((f) => (f.id === updated.id ? updated : f));
				filterDialog = null;
			}
		} catch (e) {
			toast.error(errorDetail(e));
			throw e;
		}
	}

	async function deleteFilter(f: TaskFilter) {
		if (!(await confirmDialog(`Delete filter "${f.name}"? Its tasks stay where they are.`))) return;
		try {
			await api.tasks.filters.delete(f.id);
			filters = filters.filter((x) => x.id !== f.id);
			if (filterId === f.id) go({});
			toast.success(`Deleted "${f.name}"`);
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	function focusOnMount(node: HTMLElement) {
		node.focus();
	}

	function focusFirstButton(node: HTMLElement) {
		node.querySelector('button')?.focus();
	}

	interface MoveOption {
		key: string;
		kind: 'inbox' | 'project' | 'section';
		name: string;
		/** A section's project, shown beside it while searching. */
		parent?: string;
		color: string | null;
		projectId: string | null;
		sectionId: string | null;
	}

	/**
	 * Where "Move to…" can send tasks, narrowed by `query`: a project that matches keeps
	 * all its sections; a section that matches brings its project along.
	 */
	function moveOptions(query: string): MoveOption[] {
		const q = query.trim().toLowerCase();
		const hit = (name: string) => !q || name.toLowerCase().includes(q);
		const out: MoveOption[] = [];
		if (hit('Inbox')) out.push({ key: 'inbox', kind: 'inbox', name: 'Inbox', color: null, projectId: null, sectionId: null });
		for (const p of projects) {
			const color = projectColor(p.color);
			const cats = sections.filter((c) => c.project_id === p.id).sort((a, b) => a.position - b.position);
			const shown = hit(p.name) ? cats : cats.filter((c) => hit(c.name));
			if (!hit(p.name) && !shown.length) continue;
			out.push({ key: `p:${p.id}`, kind: 'project', name: p.name, color, projectId: p.id, sectionId: null });
			for (const c of shown) {
				out.push({ key: `c:${c.id}`, kind: 'section', name: c.name, parent: p.name, color, projectId: p.id, sectionId: c.id });
			}
		}
		// While searching, the best match leads: one whose name starts with what's typed.
		if (q) {
			const starts = out.findIndex((o) => o.name.toLowerCase().startsWith(q));
			if (starts > 0) out.unshift(...out.splice(starts, 1));
		}
		return out;
	}

	/** Up and down arrows step through "Move to…"; up from the first goes back to the search box. */
	function moveListKeys(e: KeyboardEvent) {
		if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
		const panel = (e.currentTarget as HTMLElement).closest('.modal-panel');
		const buttons = [...(panel?.querySelectorAll<HTMLElement>('.section-move-option') ?? [])];
		const i = buttons.indexOf(document.activeElement as HTMLElement);
		if (i < 0) return;
		e.preventDefault();
		const next = buttons[i + (e.key === 'ArrowDown' ? 1 : -1)];
		if (next) next.focus();
		else if (e.key === 'ArrowUp') panel?.querySelector<HTMLElement>('.move-search-input')?.focus();
	}

	// ── Keys ───────────────────────────────────────────────────────────────────

	function mainAddKey() {
		if (buckets) return buckets.find((b) => b.drop)?.key ?? 'main';
		return view === 'upcoming' ? `date:${tomorrow}` : 'main';
	}

	/** G then I, T, U, K or R: go to the Inbox, Today, Upcoming, Karma or Reporting, as in Todoist. */
	const GO_VIEWS: Record<string, TaskView> = {
		i: 'inbox',
		t: 'today',
		u: 'upcoming',
		k: 'karma',
		r: 'reporting'
	};
	let goPending = 0;

	function goKey(e: KeyboardEvent): boolean {
		const key = e.key.toLowerCase();
		if (goPending && Date.now() - goPending < 1500) {
			goPending = 0;
			const to = GO_VIEWS[key];
			if (!to) return false;
			if (projectDialog || filterDialog || movingSection || movingTasks) return true;
			e.preventDefault();
			go({ view: to });
			return true;
		}
		goPending = 0;
		if (key !== 'g' || e.shiftKey || e.repeat) return false;
		if (projectDialog || filterDialog || movingSection || movingTasks) return false;
		goPending = Date.now();
		e.preventDefault();
		return true;
	}

	function onKeydown(e: KeyboardEvent) {
		if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'k') {
			if (projectDialog || filterDialog || movingSection || movingTasks) return;
			e.preventDefault();
			if (taskId) closeTask();
			// The search box is in the pane, so a hidden pane comes back first.
			if ($paneCollapsed) {
				paneCollapsed.set(false);
				tick().then(() => pane?.focusSearch());
			} else {
				pane?.focusSearch();
			}
			return;
		}
		if (e.key === 'Escape' && projectDialog) {
			projectDialog = null;
			return;
		}
		if (e.key === 'Escape' && movingSection) {
			movingSection = null;
			return;
		}
		if (e.key === 'Escape' && movingTasks) {
			movingTasks = null;
			return;
		}
		if (e.key === 'Escape' && selectedIds.length && !taskId && !filterDialog && !e.defaultPrevented) {
			clearSelection();
			return;
		}
		if (e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented) return;
		const el = e.target as HTMLElement | null;
		if (el && (el.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName))) return;
		if (goKey(e)) return;
		// M hides the sidebar, or brings it back. Phones show the pane as the Browse tab instead.
		if (e.key.toLowerCase() === 'm' && !e.shiftKey && !e.repeat && !browsing) {
			if (projectDialog || filterDialog || movingSection || movingTasks || taskId) return;
			e.preventDefault();
			togglePane();
			return;
		}
		if (e.key !== 'q') return;
		if (projectDialog || filterDialog || movingSection || movingTasks || taskId || view === 'karma' || view === 'reporting' || view === 'projects' || view === 'search') return;
		e.preventDefault();
		addingAt = mainAddKey();
	}

	/** Where the app-wide quick add puts a task by default while this page is open. */
	function quickAddDefaults() {
		// Phones' Browse tab isn't a list: a task added there goes to the Inbox, undated.
		if (browsing) return {};
		if (view === 'project' && projectId) {
			const m = /^#task-cat-([\w-]+)$/.exec(page.url.hash);
			const cat = m ? sections.find((c) => c.id === m[1] && c.project_id === projectId) : null;
			return { project_id: projectId, section_id: cat?.id ?? null };
		}
		if (view === 'filter') return filterBase;
		return view === 'today' ? { due_date: today } : view === 'upcoming' ? { due_date: tomorrow } : {};
	}

	onMount(() => {
		layouts = loadLayouts();
		grouping = loadGrouping();
		loadAll();
		const dropContext = setQuickAddContext(quickAddDefaults);
		// A task added from the app-wide quick add joins the list here.
		const stopListening = onTaskAdded((t) => {
			if (!tasks.some((x) => x.id === t.id)) tasks = [...tasks, t];
		});
		// The Tauri app's sync pulled changes made on another device.
		const stopChanged = onTasksChanged(async () => {
			await loadAll();
			if (completedShown) loadCompleted().catch(() => {});
			if (view === 'search') loadSearch().catch(() => {});
		});
		// Keeps "Today" and the overdue marks right past midnight and as times go by.
		const clock = setInterval(() => (now = new Date()), 60_000);
		return () => {
			clearInterval(clock);
			dropContext();
			stopListening();
			stopChanged();
			setTaskbarCount(0);
		};
	});
</script>

<svelte:window onkeydown={onKeydown} />

{#snippet row(task: Task, nested: boolean, withPlace: boolean, sorted: boolean | SortApi = false)}
	<TaskRow
		{task}
		parent={parentOf(task)}
		sort={sorted === true ? sortApi : sorted || null}
		{subtasksOf}
		nested={(nested || ((view === 'today' || view === 'upcoming') && !task.completed_at)) && settings.showSubtasks}
		subtaskFilter={subtaskShown}
		showDoneSubtasks={settings.showCompleted}
		showNote={settings.showNotes}
		{now}
		place={view === 'filter' ? (filterFields?.has('place') ? rowPlace(task) : null) : withPlace && settings.showPlace ? rowPlace(task) : null}
		fields={view === 'filter' ? filterFields : null}
		editingId={inlineEditId}
		{editor}
		ontoggle={toggleTask}
		onopen={openTask}
		onedit={(t) => { addingAt = null; inlineEditId = t.id; }}
		onmove={(t) => openMove([t])}
		onduplicate={duplicateTask}
		onpin={isDesktop ? (t) => pin({ kind: 'task', id: t.id }) : null}
		onarchive={archiveTask}
		ondelete={deleteTask}
		selectedIds={selection}
		onselect={selectTask}
		ondragstart={canHover && layout !== 'board' ? cardDragStart : null}
		ondragend={cardDragEnd}
		{clashOf}
	/>
{/snippet}

{#snippet editor(task: Task)}
	<TaskInlineEdit {task} {projects} {sections} onpatch={patchTask} ondone={() => (inlineEditId = null)} />
{/snippet}

{#snippet adder(key: string, defaults: AddDefaults)}
	{#if addingAt === key}
		<QuickAdd {projects} {sections} {defaults} onadd={addTask} oncancel={() => (addingAt = null)} />
	{:else}
		<button type="button" class="task-add" onclick={() => (addingAt = key)}>
			<svg aria-hidden="true" class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 5v14m7-7H5" /></svg>
			Add task
		</button>
	{/if}
{/snippet}

{#snippet group(title: string, list: Task[], opts: { overdue?: boolean; sub?: string } = {})}
	<section class="task-group">
		<h2 class="task-group-head" class:task-group-head-overdue={opts.overdue}>
			{title}
			{#if opts.sub}<span class="task-group-sub">{opts.sub}</span>{/if}
			<span class="task-group-count">{list.length}</span>
			{#if opts.overdue}{@render reschedule(list)}{/if}
		</h2>
		{#each list as task (task.id)}
			{@render row(task, false, true)}
		{/each}
	</section>
{/snippet}

{#snippet bucketHead(b: { key?: string; title: string; sub?: string; color?: string | null; overdue?: boolean; tasks?: Task[] }, count: number)}
	<h2 class="task-group-head" class:task-group-head-overdue={b.overdue}>
		{#if b.color && (b.key?.startsWith('proj:') || b.key?.startsWith('cat:'))}<PlaceMark kind={b.key.startsWith('cat:') && !b.key.endsWith(':none') ? 'section' : 'project'} color={b.color} />
		{:else if b.color}<span class="tasks-dot task-group-dot" style="background-color: {b.color}"></span>{/if}
		{b.title}
		{#if b.sub}<span class="task-group-sub">{b.sub}</span>{/if}
		<span class="task-group-count">{count}</span>
		{#if b.tasks?.length}
			{@const mins = groupMinutes(b.tasks)}
			{#if mins}<span class="task-group-count task-group-time" title="Open work in {b.title}">{formatDuration(mins)}</span>{/if}
		{/if}
		{#if b.overdue && b.tasks?.length}{@render reschedule(b.tasks)}{/if}
	</h2>
{/snippet}

<!-- On the Overdue heading in every layout: moves the overdue tasks to the picked date. -->
{#snippet reschedule(shown: Task[])}
	<span class="task-group-action">
		<!-- The board's Overdue column is its first: a right-aligned calendar would run past the board's left edge, which clips it. -->
		<DatePicker action="Reschedule" align={layout === 'board' ? 'left' : 'right'} value={today} onchange={(d) => rescheduleOverdue(shown, d)} />
	</span>
{/snippet}

{#snippet sectionHead(c: TaskSection, count: number)}
	{@const index = projectSections.findIndex((x) => x.id === c.id)}
	{#if renamingSection === c.id}
		<!-- The edit form: name and description, then Save and Cancel. Escape in either box cancels. -->
		<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
		<form
			class="task-section-edit"
			onsubmit={(e) => { e.preventDefault(); saveSection(c); }}
			onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); renamingSection = null; } }}
		>
			<input
				class="task-section-edit-name"
				bind:value={sectionName}
				aria-label="Section name"
				placeholder="Section name"
				use:focusWhen={sectionFocus === 'name'}
			/>
			<textarea
				class="task-section-edit-desc"
				bind:value={sectionDesc}
				aria-label="Description of {c.name}"
				placeholder="Description"
				rows="2"
				use:focusWhen={sectionFocus === 'desc'}
				onkeydown={(e) => sectionDescKey(e, c)}
			></textarea>
			<div class="task-section-edit-actions">
				<button type="submit" class="btn btn-primary" disabled={!sectionName.trim()}>Save</button>
				<button type="button" class="btn btn-ghost" onclick={() => (renamingSection = null)}>Cancel</button>
			</div>
		</form>
	{:else}
	<!-- Alt+click on the heading opens the edit form (the menu's Rename does the same from the keyboard). -->
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div
		class="task-group-head task-section-head"
		use:sortSection={{ id: c.id, ondrop: dropSection }}
		onclick={(e) => {
			if (e.altKey && !(e.target as Element).closest('button, a')) { e.preventDefault(); editSection(c); }
		}}
	>
			<h2 class="task-section-name">{c.name}</h2>
			<span class="task-group-count">{count}</span>
			{#if minutes.sections[c.id]}
				<span class="task-group-count task-group-time" title="Open work in {c.name}">{formatDuration(minutes.sections[c.id])}</span>
			{/if}
			<DropdownMenu
				class="task-section-menu"
				triggerClass="tasks-icon-btn"
				ariaLabel="Section actions for {c.name}"
				items={[
					{ id: 'rename', label: 'Rename' },
					{ id: 'describe', label: c.description ? 'Edit description' : 'Add description' },
					...(projectSections.length > 1
						? [
								{ id: 'up', label: layout === 'board' ? 'Move left' : 'Move up', icon: layout === 'board' ? 'left' : 'up', disabled: index <= 0 },
								{ id: 'down', label: layout === 'board' ? 'Move right' : 'Move down', icon: layout === 'board' ? 'right' : 'down', disabled: index === projectSections.length - 1 },
							]
						: []),
					...(projects.length > 1 ? [{ id: 'move', label: 'Move to project…' }] : []),
					...(isDesktop ? [{ id: 'pin', label: 'Pin to desktop' }] : []),
					...(doneHere.some((t) => t.section_id === c.id) ? [{ id: 'archive', label: 'Archive completed tasks', archive: true }] : []),
					{ id: 'clear', label: 'Delete completed tasks', danger: true },
					{ id: 'delete', label: 'Delete section', danger: true },
				]}
				onselect={(id) => onSectionMenu(c, id)}
			>
				{#snippet icon()}
					<svg aria-hidden="true" class="w-3.5 h-3.5" fill="currentColor" viewBox="0 0 20 20"><path d="M6 10a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0z" /></svg>
				{/snippet}
			</DropdownMenu>
	</div>
	{#if c.description}
		<!-- One line, its line breaks as spaces; a click away from a link opens the edit form. -->
		<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
		<div
			class="task-section-desc"
			title={plainText(c.description)}
			onclick={(e) => { if (!(e.target as Element).closest('a')) editSection(c, 'desc'); }}
		>
			<LinkedText text={c.description.replace(/\s*\n\s*/g, ' ')} />
		</div>
	{/if}
	{/if}
{/snippet}

{#snippet sectionForm()}
	<!-- Name and description, like the edit form. Enter adds; Shift+Enter is a new line in the description; Escape cancels. -->
	<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
	<form
		class="task-section-edit task-section-new"
		onsubmit={(e) => { e.preventDefault(); addSection(); }}
		onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); addingSection = null; } }}
	>
		<input
			class="task-section-edit-name"
			bind:value={newSection}
			placeholder="Name this section"
			aria-label="New section name"
			use:focusOnMount
		/>
		<textarea
			class="task-section-edit-desc"
			bind:value={newSectionDesc}
			placeholder="Add a description"
			aria-label="Description of the new section"
			rows="2"
			onkeydown={newSectionDescKey}
		></textarea>
		<div class="task-section-edit-actions">
			<button type="submit" class="btn btn-primary" disabled={!newSection.trim()}>Add section</button>
			<button type="button" class="btn btn-ghost" onclick={() => (addingSection = null)}>Cancel</button>
		</div>
	</form>
{/snippet}

<!-- Between two sections: a strip that shows "Add section" on hover (a gap between columns on the board). -->
{#snippet sectionInsert(at: number, board: boolean)}
	{#if addingSection === at}
		{#if board}<div class="task-col task-col-new">{@render sectionForm()}</div>{:else}{@render sectionForm()}{/if}
	{:else}
		<div class:task-section-insert-col={board} class:task-section-insert-row={!board}>
			<button type="button" class="task-section-insert" onclick={() => startSection(at)}>
				<span>Add section</span>
			</button>
		</div>
	{/if}
{/snippet}

{#snippet sectionAdder()}
	{#if addingSection === projectSections.length}
		{@render sectionForm()}
	{:else}
		<button type="button" class="task-section-add" onclick={() => startSection(projectSections.length)}>
			<svg aria-hidden="true" class="task-section-add-icon" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" viewBox="0 0 24 24"><path d="M4 3.5h16M4 20.5h16" /><rect x="4" y="7" width="16" height="10" rx="1.5" /><path d="M12 9.5v5M9.5 12h5" /></svg>
			<span>Add section</span>
		</button>
	{/if}
{/snippet}

<div class="tasks-page" class:tasks-page-browsing={browsing} class:tasks-page-collapsed={$paneCollapsed}>
	<TasksPane
		bind:this={pane}
		query={searchQuery}
		onsearch={runSearch}
		{projects}
		{sections}
		{filters}
		{counts}
		{minutes}
		{view}
		{projectId}
		{filterId}
		{settings}
		{today}
		{browsing}
		onaddproject={newProject}
		oneditproject={editProject}
		ondeleteproject={deleteProject}
		onreorderprojects={reorderProjects}
		onfavoriteproject={toggleFavorite}
		onaddfilter={() => (filterDialog = 'new')}
		oneditfilter={(f) => (filterDialog = f)}
		ondeletefilter={deleteFilter}
		onplacesection={placeSection}
		onmovesection={(c) => (movingSection = c)}
		onrenamesection={renameSection}
		ondeletesection={deleteSection}
		taskDrag={dragging !== null}
		ondroptasks={dropOnPane}
		onpin={isDesktop ? pin : null}
	/>

	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="tasks-main" class:tasks-main-board={layout === 'board'} oncontextmenu={openListMenu}>
		{#if $paneCollapsed}
			<div class="tasks-topbar">
				<PaneToggle />
				<button type="button" class="tasks-icon-btn tasks-topbar-nav" aria-label="Back" title="Back" disabled={!canGoBack} onclick={() => history.back()}>
					<svg aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d="M15 19l-7-7 7-7" /></svg>
				</button>
				<button type="button" class="tasks-icon-btn tasks-topbar-nav" aria-label="Forward" title="Forward" disabled={!canGoForward} onclick={() => history.forward()}>
					<svg aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d="M9 5l7 7-7 7" /></svg>
				</button>
				{#if crumb}<span class="tasks-topbar-crumb">{crumb} /</span>{/if}
			</div>
		{/if}
		<div class="tasks-content" class:tasks-content-wide={layout !== 'list'} data-sort-scope={layout === 'list' ? 'list' : undefined}>
			<header class="tasks-head">
				<div class="min-w-0">
					<h1 class="page-title tasks-title">
						{#if project}<PlaceMark large color={projectColor(project.color)} />{/if}
						{#if filter}<span class="tasks-dot tasks-dot-lg" style="background-color: {projectColor(filter.color)}"></span>{/if}
						{heading}
						{#if project && minutes.projects[project.id]}
							<span class="tasks-title-time" title="Open work in {project.name}">{formatDuration(minutes.projects[project.id])}</span>
						{/if}
					</h1>
					{#if project}
						<div class="tasks-project-desc">
							<DescriptionEdit value={project.description} label={project.name} onsave={(text) => describeProject(project, text)} />
						</div>
					{:else if view === 'today'}
						<p class="page-subtitle">{fromYmd(today).toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' })}</p>
					{:else if view === 'karma'}
						<p class="page-subtitle">Your progress: tasks completed against your daily and weekly goals</p>
					{:else if view === 'reporting'}
						<p class="page-subtitle">Every task you ticked, and when</p>
					{:else if view === 'projects'}
						<p class="page-subtitle">Drag a project to reorder it, or a section to move it within or between projects</p>
					{:else if view === 'search'}
						<p class="page-subtitle">{searchOpen.length} open, {searchDone.length} completed for "{searchQuery}"</p>
					{/if}
				</div>
				<div class="tasks-head-actions">
					{#if !loading && !error && groupShown}
						<GroupMenu value={groupBy} options={groupOptions} onchange={setGroup} />
					{/if}
					{#if !loading && !error && view !== 'karma' && view !== 'reporting' && view !== 'search'}
						<DisplayMenu
							{layout}
							options={layoutOptions}
							onchange={setLayout}
							showCompleted={view === 'projects' ? null : settings.showCompleted}
							oncompleted={(show) => taskSettings.update('showCompleted', show)}
						/>
							{#if view === 'projects'}<button type="button" class="btn btn-secondary" onclick={newProject}>Add project</button>{/if}
					{/if}
					{#if view !== 'karma' && view !== 'reporting' && view !== 'projects' && view !== 'search'}<SmartTips />{/if}
					{#if pinTarget}
						<button type="button" class="tasks-icon-btn" onclick={() => pin(pinTarget!)} title="Pin to desktop" aria-label="Pin to desktop">
							<svg aria-hidden="true" class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d="M12 17v5M7 17h10l-1.5-4.5V6a2 2 0 00-2-2h-3a2 2 0 00-2 2v6.5L7 17z" /></svg>
						</button>
					{/if}
					{#if filter}
						<DropdownMenu
							triggerClass="tasks-icon-btn"
							ariaLabel="Filter actions"
							items={[{ id: 'edit', label: 'Edit filter' }, { id: 'delete', label: 'Delete filter', danger: true }]}
							onselect={(id) => (id === 'edit' ? (filterDialog = filter) : deleteFilter(filter!))}
						>
							{#snippet icon()}
								<svg aria-hidden="true" class="w-4 h-4" fill="currentColor" viewBox="0 0 20 20"><path d="M6 10a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0z" /></svg>
							{/snippet}
						</DropdownMenu>
					{/if}
					{#if project}
						<DropdownMenu
							triggerClass="tasks-icon-btn"
							ariaLabel="Project actions"
							items={[
								{ id: 'edit', label: 'Edit' },
								...(doneHere.length ? [{ id: 'archive', label: 'Archive completed tasks', archive: true }] : []),
								{ id: 'clear', label: 'Delete completed tasks', danger: true },
								{ id: 'delete', label: 'Delete project', danger: true },
							]}
							onselect={(id) => (id === 'edit' ? editProject(project!) : id === 'clear' ? clearCompleted('delete') : id === 'archive' ? clearCompleted('archive') : deleteProject(project!))}
						>
							{#snippet icon()}
								<svg aria-hidden="true" class="w-4 h-4" fill="currentColor" viewBox="0 0 20 20"><path d="M6 10a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0zm6 0a2 2 0 11-4 0 2 2 0 014 0z" /></svg>
							{/snippet}
						</DropdownMenu>
					{/if}
				</div>
			</header>

			{#if view === 'search'}
				<!-- Phones: the pane with its box is gone once there are results, so this one takes over. -->
				<TaskSearchBox query={searchQuery} onsearch={runSearch} class="tasks-search-phone" autofocus />
			{/if}

			{#if loading}
				<div class="flex items-center gap-3 text-[var(--text-muted)]"><div class="spinner"></div>Loading…</div>
			{:else if error}
				<div class="error-box">Couldn't load tasks: {error}</div>
			{:else if view === 'karma'}
				<TaskKarma
					{today}
					dailyGoal={settings.dailyGoal}
					weeklyGoal={settings.weeklyGoal}
					ongoals={(dailyGoal, weeklyGoal) => changeSettings({ ...settings, dailyGoal, weeklyGoal })}
				/>
			{:else if view === 'reporting'}
				<TaskReporting {today} {projects} {tasks} onopen={openTask} />
			{:else if view === 'projects'}
				<TaskProjects
					{projects}
					{sections}
					{counts}
					{minutes}
					showCounts={settings.showCounts}
					board={layout === 'board'}
					oneditproject={editProject}
					ondeleteproject={deleteProject}
					onreorderprojects={reorderProjects}
					onplacesection={placeSection}
					onmovesection={(c) => (movingSection = c)}
					onrenamesection={renameSection}
					ondeletesection={deleteSection}
				/>
			{:else if view === 'search'}
				{#each searchOpen as task (task.id)}
					{@render row(task, false, true)}
				{/each}
				{#if searchDone.length}
					<section class="task-group">
						<h2 class="task-group-head">Completed <span class="task-group-count">{searchDone.length}</span></h2>
						{#each searchDone as task (task.id)}
							{@render row(task, false, true)}
						{/each}
					</section>
				{/if}
				{#if !searchOpen.length && !searchDone.length}
					<p class="tasks-empty">No tasks match "{searchQuery}".</p>
				{/if}
			{:else if view === 'project' && !project}
				<p class="tasks-empty">This project doesn't exist any more.</p>
			{:else if view === 'filter' && !filter}
				<p class="tasks-empty">This filter doesn't exist any more.</p>
			{:else if layout === 'board'}
				<div class="task-board" data-sort-board data-cat-list bind:this={boardEl} onscroll={boardScrolled}>
					{#each columns as col, i (col.key)}
						{#if view === 'project' && i > 0 && col.section}{@render sectionInsert(projectSections.findIndex((c) => c.id === col.section?.id), true)}{/if}
						<section
							id={col.section ? `task-cat-${col.section.id}` : undefined}
							data-cat-id={col.section?.id}
							data-flip="col:{col.key}"
							data-board-page
							class="task-col"
							class:task-col-over={dropOver === col.key}
							aria-label={col.title}
							data-sort-scope={col.key}
							data-sort-zone={view === 'project' ? col.section?.id ?? 'none' : undefined}
							ondragover={(e) => colDragOver(e, col)}
							ondragleave={(e) => colDragLeave(e, col)}
							ondrop={(e) => colDrop(e, col)}
						>
							{#if col.section}
								{@render sectionHead(col.section, counts.sections[col.section.id] ?? 0)}
							{:else}
								{@render bucketHead(col, col.key === 'cat:none' ? unsectionedCount : col.tasks.length)}
							{/if}
							<!-- Once any column has a description, the others keep its line free, so every column's tasks start level. -->
							{#if boardDescribed && !col.section?.description && !(col.section && renamingSection === col.section.id)}
								<div class="task-section-desc task-section-desc-blank" aria-hidden="true"></div>
							{/if}
							<div class="task-col-body">
								{#each col.tasks as task (task.id)}
									<div
										class="task-card"
										data-flip="card:{task.id}"
										data-sort-lift
										class:task-card-dragging={dragging?.id === task.id || dragSet.some((t) => t.id === task.id)}
										class:task-card-selected={selection.has(task.id)}
										class:card-drop-before={cardDropAt?.id === task.id && !cardDropAt.after}
										class:card-drop-after={cardDropAt?.id === task.id && cardDropAt.after}
										data-card-id={task.id}
										draggable={canHover && (inlineEditId === null || (inlineEditId !== task.id && !subtasksOf(task.id).some((s) => s.id === inlineEditId)))}
										role="listitem"
										ondragstart={(e) => cardDragStart(e, task)}
										ondragend={cardDragEnd}
									>
										{@render row(task, sortable, !sortable, boardSortApi)}
									</div>
								{/each}
								{#each col.done as task (task.id)}
									<div class="task-card task-card-done" class:task-card-selected={selection.has(task.id)} role="listitem">
										{@render row(task, true, false)}
									</div>
								{/each}
								{#if col.add}{@render adder(col.add.key, col.add.defaults)}{/if}
							</div>
						</section>
					{/each}
					{#if buckets && !columns.some((c) => c.add)}
						<!-- No column takes new tasks (an empty view, or only Overdue / Next 7 days / Later). -->
						<section class="task-col" data-board-page aria-label="New task">
							<h2 class="task-group-head">{buckets.length ? 'New task' : 'No tasks'}</h2>
							<div class="task-col-body">{@render adder('main', baseDefaults)}</div>
						</section>
					{/if}
					{#if view === 'project'}
						<div class="task-col task-col-new" data-board-page>{@render sectionAdder()}</div>
					{/if}
				</div>
				{#if boardPages.length > 1}
					<!-- Phones only (tasks.css): one dot a column, the current one wide. -->
					<nav class="task-board-dots" aria-label="Columns">
						{#each boardPages as title, i (i)}
							<button
								type="button"
								class="task-board-dot"
								aria-label={title}
								aria-current={boardPage === i ? 'true' : undefined}
								onclick={() => showBoardPage(i)}
							></button>
						{/each}
					</nav>
				{/if}
			{:else if layout === 'table'}
				<TaskTable
					groups={tableGroups}
					subrows={tableSubrows}
					{passiveOf}
					placeOf={view === 'project' || view === 'inbox' ? null : placeOf}
					{now}
					ontoggle={toggleTask}
					onopen={openTask}
					{adder}
					overdueAction={reschedule}
					empty={view === 'filter' ? 'No tasks match this filter.' : view === 'today' ? 'Nothing due today.' : view === 'upcoming' ? 'Nothing coming up.' : ''}
				/>
			{:else if layout === 'calendar' && view === 'today'}
				<TodayTimeline
					tasks={todayTimeline}
					overdue={overdueRows}
					{passiveOf}
					{parentOf}
					{clashOf}
					{today}
					{now}
					onopen={openTask}
					ontoggle={toggleTask}
					overdueAction={reschedule}
					onschedule={async (changes) => {
						for (const c of changes) await patchTask(c.task, { due_date: today, due_time: c.time });
					}}
				/>
			{:else if layout === 'calendar'}
				{#if addingAt === 'main' || addingAt?.startsWith('date:')}
					{@const date = addingAt.startsWith('date:') ? addingAt.slice(5) : null}
					<div class="tcal-adding">
						<p class="tcal-adding-label">{date ? `New task on ${dayLabel(date, now)}` : 'New task'}</p>
						{#key addingAt}
							<QuickAdd {projects} {sections} defaults={{ ...calendarDefaults, due_date: date }} onadd={addTask} oncancel={() => (addingAt = null)} />
						{/key}
					</div>
				{/if}
				<TaskCalendar
					tasks={calendarTasks}
					undated={calendarUndated}
					{passiveOf}
					{clashOf}
					{today}
					onopen={openTask}
					ontoggle={toggleTask}
					onmove={moveToDate}
					onaddat={(date) => (addingAt = `date:${date}`)}
				/>
			{:else if buckets}
				{#each buckets as b (b.key)}
					<section class="task-group">
						{@render bucketHead(b, b.tasks.length)}
						{#each b.tasks as task (task.id)}
							{@render row(task, false, true)}
						{/each}
						{#if b.drop}{@render adder(b.key, b.defaults)}{/if}
					</section>
				{/each}
				<!-- When no bucket takes new tasks (none, or only Overdue / Next 7 days / Later), one Add task for the view. -->
				{#if !buckets.some((b) => b.drop)}
					{@render adder('main', baseDefaults)}
				{/if}
				{#if !buckets.length && addingAt !== 'main'}
					<p class="tasks-empty">{view === 'filter' ? 'No tasks match this filter.' : view === 'today' ? 'Nothing due today.' : 'Nothing coming up.'}</p>
				{/if}
			{:else if view === 'filter'}
				{#each filterTasks as task (task.id)}
					{@render row(task, false, true)}
				{/each}
				{@render adder('main', filterBase)}
				{#if !filterTasks.length && addingAt !== 'main'}
					<p class="tasks-empty">No tasks match this filter.</p>
				{/if}
			{:else if view === 'inbox'}
				{#each inboxTasks as task (task.id)}
					{@render row(task, true, false, true)}
				{/each}
				{#each doneTop as task (task.id)}
					{@render row(task, true, false)}
				{/each}
				{@render adder('main', {})}
				{#if !inboxTasks.length && !doneTop.length && addingAt !== 'main'}
					<p class="tasks-empty">Nothing in the Inbox. Press <kbd>q</kbd> to add a task.</p>
				{/if}
			{:else if view === 'today'}
				{#if overdue.length}
					{@render group('Overdue', overdueRows, { overdue: true })}
				{/if}
				<section class="task-group">
					{#if overdue.length}
						<h2 class="task-group-head">{todayHeading(today)} <span class="task-group-count">{todayRows.length}</span></h2>
					{/if}
					{#each todayRows as task (task.id)}
						{@render row(task, false, true)}
					{/each}
					{@render adder('main', { due_date: today })}
				</section>
				{#if !overdue.length && !todayTasks.length && addingAt !== 'main'}
					<p class="tasks-empty">Nothing due today.</p>
				{/if}
			{:else if view === 'upcoming'}
				{#if !upcomingDays.some((d) => d.date === tomorrow)}
					{@const head = dayHeading(tomorrow)}
					<section class="task-group">
						<h2 class="task-group-head">
							{head.title}
							<span class="task-group-sub">{head.sub}</span>
						</h2>
						{@render adder(`date:${tomorrow}`, { due_date: tomorrow })}
					</section>
				{/if}
				{#each upcomingDays as day (day.date)}
					{@const head = dayHeading(day.date)}
					<section class="task-group">
						<h2 class="task-group-head">
							{head.title}
							<span class="task-group-sub">{head.sub}</span>
							<span class="task-group-count">{day.tasks.length}</span>
						</h2>
						{#each day.tasks as task (task.id)}
							{@render row(task, false, true)}
						{/each}
						{@render adder(`date:${day.date}`, { due_date: day.date })}
					</section>
				{/each}
				{#if later.length}
					{@render group('Later', later)}
				{/if}
			{:else if project}
				<div data-sort-zone="none">
					{#each unsectioned as task (task.id)}
						{@render row(task, true, false, true)}
					{/each}
					{#each doneIn(null) as task (task.id)}
						{@render row(task, true, false)}
					{/each}
					{@render adder('main', { project_id: project.id })}
				</div>

				<div data-cat-list>
					{#each projectSections as c, i (c.id)}
						{@const list = inSection(c.id)}
						{@render sectionInsert(i, false)}
						<section class="task-group" id="task-cat-{c.id}" data-sort-zone={c.id} data-cat-id={c.id} data-flip="cat:{c.id}">
							{@render sectionHead(c, counts.sections[c.id] ?? 0)}
							{#each list as task (task.id)}
								{@render row(task, true, false, true)}
							{/each}
							{#each doneIn(c.id) as task (task.id)}
								{@render row(task, true, false)}
							{/each}
							{@render adder(`cat:${c.id}`, { project_id: project.id, section_id: c.id })}
						</section>
					{/each}
				</div>

				{@render sectionAdder()}
			{/if}

			{#if completedShown && view === 'inbox' && layout !== 'calendar' && doneTop.length}
				<p class="tasks-done-foot">
					{doneTop.length} completed {doneTop.length === 1 ? 'task' : 'tasks'} shown
					<button type="button" class="tasks-done-foot-btn" onclick={() => clearCompleted('archive')}>Archive all</button>
					<button type="button" class="tasks-done-foot-btn" onclick={() => clearCompleted('delete')}>Delete all</button>
				</p>
			{/if}
		</div>
	</div>

	<!-- Phones: the views along the bottom, like the pane on wider screens. -->
	<nav class="tasks-tabbar" aria-label="Views">
		{#each TABS as t (t.key)}
			{@const here = t.key === 'browse' ? browsing || view === 'project' || view === 'projects' || view === 'filter' || view === 'search' : !browsing && view === t.key}
			<a href="?view={t.key}" class="tasks-tab" aria-current={here ? 'page' : undefined}>
				{#if t.key === 'today'}
					<TodayIcon date={today} strokeWidth={here ? 2.1 : 1.75} />
				{:else}
					<svg aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width={here ? 2.1 : 1.75} d={t.icon} /></svg>
				{/if}
				<span>{t.label}</span>
			</a>
		{/each}
	</nav>
</div>

{#if drawerTask}
	<TaskDetail
		task={drawerTask}
		parent={drawerParent}
		siblings={drawerParent ? subtasksOf(drawerParent.id) : []}
		subtasks={subtasksOf(drawerTask.id)}
		selectedIds={selection}
		onselect={selectTask}
		onclearselection={clearSelection}
		onselectall={selectAll}
		showDoneSubtasks={settings.showCompleted}
		{projects}
		{sections}
		onprev={neighbours.prev ? () => openTask(neighbours.prev!) : null}
		onnext={neighbours.next ? () => openTask(neighbours.next!) : null}
		sort={drawerTask.completed_at ? null : sortApi}
		onpin={isDesktop ? (t) => pin({ kind: 'task', id: t.id }) : null}
		onduplicate={duplicateTask}
		onpatch={patchTask}
		ontoggle={toggleTask}
		onaddsubtask={addSubtask}
		onopen={openTask}
		onarchive={archiveTask}
		ondelete={deleteTask}
		onclose={closeTask}
		onplace={goPlace}
	/>
{/if}

{#if filterDialog}
	<FilterDialog
		filter={filterDialog === 'new' ? null : filterDialog}
		{projects}
		{sections}
		{tasks}
		{today}
		onsave={saveFilter}
		onclose={() => (filterDialog = null)}
	/>
{/if}

{#if movingSection}
	{@const moving = movingSection}
	<div class="modal-backdrop" onclick={() => (movingSection = null)} aria-hidden="true"></div>
	<div class="modal-overlay">
		<div class="modal-panel max-w-sm" role="dialog" aria-modal="true" aria-labelledby="move-section-title">
			<div class="modal-header">
				<h2 id="move-section-title" class="modal-title">Move "{moving.name}" to</h2>
				<button onclick={() => (movingSection = null)} class="modal-close" aria-label="Close">
					<svg aria-hidden="true" class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" /></svg>
				</button>
			</div>
			<div class="modal-body">
				<ul class="section-move-list" use:focusFirstButton>
					{#each projects.filter((p) => p.id !== moving.project_id) as p (p.id)}
						<li>
							<button type="button" class="section-move-option" onclick={() => moveSection(moving, p)}>
								<PlaceMark color={projectColor(p.color)} />
								<span class="truncate">{p.name}</span>
							</button>
						</li>
					{/each}
				</ul>
			</div>
		</div>
	</div>
{/if}

{#if movingTasks}
	{@const moving = movingTasks}
	{@const one = moving.length === 1 ? moving[0] : null}
	{@const here = (projectId: string | null, sectionId: string | null) => !!one && one.project_id === projectId && one.section_id === sectionId}
	{@const options = moveOptions(moveQuery)}
	<div class="modal-backdrop" onclick={() => (movingTasks = null)} aria-hidden="true"></div>
	<div class="modal-overlay">
		<div class="modal-panel max-w-sm" role="dialog" aria-modal="true" aria-labelledby="move-task-title">
			<div class="modal-header">
				<h2 id="move-task-title" class="modal-title truncate">{one ? `Move "${plainText(one.title)}" to` : `Move ${moving.length} tasks to`}</h2>
				<button onclick={() => (movingTasks = null)} class="modal-close" aria-label="Close">
					<svg aria-hidden="true" class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" /></svg>
				</button>
			</div>
			<div class="move-search">
				<svg aria-hidden="true" class="move-search-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-4.35-4.35M11 18a7 7 0 100-14 7 7 0 000 14z" /></svg>
				<input
					class="move-search-input"
					type="search"
					placeholder="Type a project or section"
					aria-label="Filter projects and sections"
					aria-controls="move-task-list"
					autocomplete="off"
					spellcheck="false"
					bind:value={moveQuery}
					use:focusOnMount
					onkeydown={(e) => {
						if (e.key === 'Enter' && options[0]) {
							e.preventDefault();
							moveTasks(moving, options[0].projectId, options[0].sectionId);
						} else if (e.key === 'ArrowDown') {
							e.preventDefault();
							(e.currentTarget.closest('.modal-panel')?.querySelector('.section-move-option') as HTMLElement | null)?.focus();
						}
					}}
				/>
			</div>
			<div class="modal-body">
				<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
				<ul id="move-task-list" class="section-move-list" onkeydown={moveListKeys}>
					{#each options as o, i (o.key)}
						<li>
							<button
								type="button"
								class="section-move-option"
								class:section-move-sub={o.kind === 'section'}
								class:section-move-first={i === 0 && moveQuery.trim() !== ''}
								aria-current={here(o.projectId, o.sectionId) || undefined}
								onclick={() => moveTasks(moving, o.projectId, o.sectionId)}
							>
								<PlaceMark kind={o.kind === 'section' ? 'section' : undefined} color={o.color} />
								<span class="truncate">{o.name}</span>
								{#if o.kind === 'section' && moveQuery.trim() && o.parent}<span class="section-move-parent truncate">{o.parent}</span>{/if}
							</button>
						</li>
					{:else}
						<li class="section-move-empty">Nothing matches "{moveQuery.trim()}"</li>
					{/each}
				</ul>
			</div>
		</div>
	</div>
{/if}

{#if selectedTasks.length}
	{@const n = selectedTasks.length}
	<div class="task-bulkbar" class:task-bulkbar-over={!!taskId} role="toolbar" aria-label="{n} selected {n === 1 ? 'task' : 'tasks'}">
		<button type="button" class="task-bulk-btn" onclick={clearSelection} title="Clear the selection (Esc)">
			<svg aria-hidden="true" class="task-bulk-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" /></svg>
			<span class="task-bulk-count">{n} selected</span>
		</button>
		<span class="task-bulk-sep" aria-hidden="true"></span>
		<DropdownMenu
			class="task-bulk-menu"
			triggerClass="task-bulk-btn"
			label="Date"
			align="start"
			items={[
				{ id: 'today', label: 'Today' },
				{ id: 'tomorrow', label: 'Tomorrow' },
				{ id: 'nextweek', label: 'Next week' },
				{ id: 'pick', label: 'Pick a date…' },
				{ id: 'none', label: 'No date' },
			]}
			onselect={onBulkDate}
		>
			{#snippet icon()}
				<svg aria-hidden="true" class="task-bulk-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z" /></svg>
			{/snippet}
		</DropdownMenu>
		<input
			bind:this={bulkDateInput}
			class="task-bulk-date"
			type="date"
			tabindex="-1"
			aria-hidden="true"
			onchange={(e) => { const v = e.currentTarget.value; if (v) bulkDate(v); }}
		/>
		<DropdownMenu
			class="task-bulk-menu"
			triggerClass="task-bulk-btn"
			label="Priority"
			align="start"
			items={[
				{ id: 'p1', label: 'Priority 1' },
				{ id: 'p2', label: 'Priority 2' },
				{ id: 'p3', label: 'Priority 3' },
				{ id: 'p4', label: 'Priority 4' },
			]}
			onselect={bulkPriority}
		>
			{#snippet icon()}
				<svg aria-hidden="true" class="task-bulk-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d="M5 21V4m0 0h11l-2 4 2 4H5" /></svg>
			{/snippet}
		</DropdownMenu>
		<DropdownMenu
			class="task-bulk-menu"
			triggerClass="task-bulk-btn"
			label="Duration"
			align="start"
			items={[
				...DURATION_MINUTES.map((m) => ({ id: `m${m}`, label: formatDuration(m) })),
				{ id: 'none', label: 'No duration' },
			]}
			onselect={bulkDuration}
		>
			{#snippet icon()}
				<svg aria-hidden="true" class="task-bulk-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d="M12 7v5l3 2m6-2a9 9 0 1 1-18 0 9 9 0 0 1 18 0z" /></svg>
			{/snippet}
		</DropdownMenu>
		<!-- Not with a task open: what's picked then is sub-tasks, which move with their task. -->
		{#if !taskId}
			<button type="button" class="task-bulk-btn" onclick={() => openMove(selectedTasks)}>
				<svg aria-hidden="true" class="task-bulk-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d="M3 7.5A1.5 1.5 0 0 1 4.5 6h4.38l1.5 2h9.12A1.5 1.5 0 0 1 21 9.5v8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5v-10zM10 13.5h5m0 0l-2-2m2 2l-2 2" /></svg>
				Move to…
			</button>
		{/if}
		<button type="button" class="task-bulk-btn" onclick={bulkComplete}>
			<svg aria-hidden="true" class="task-bulk-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7" /></svg>
			Complete
		</button>
		<button type="button" class="task-bulk-btn task-bulk-danger" onclick={bulkDelete}>
			<svg aria-hidden="true" class="task-bulk-icon" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d="M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M10 11v6M14 11v6" /></svg>
			Delete
		</button>
	</div>
{/if}

{#if projectDialog}
	<div class="modal-backdrop" onclick={() => (projectDialog = null)} aria-hidden="true"></div>
	<div class="modal-overlay">
		<div class="modal-panel max-w-sm" role="dialog" aria-modal="true" aria-labelledby="project-dialog-title">
			<div class="modal-header">
				<h2 id="project-dialog-title" class="modal-title">{projectDialog.id === null ? 'New project' : 'Edit project'}</h2>
				<button onclick={() => (projectDialog = null)} class="modal-close" aria-label="Close">
					<svg aria-hidden="true" class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" /></svg>
				</button>
			</div>
			<form class="modal-body" onsubmit={(e) => { e.preventDefault(); saveProject(); }}>
				<div>
					<label for="project-name" class="label">Name</label>
					<input id="project-name" class="input" bind:value={projectDialog.name} required use:focusOnMount />
				</div>
				<fieldset>
					<legend class="label">Colour</legend>
					<div class="project-swatches">
						{#each PROJECT_COLORS as c (c.key)}
							<label class="project-swatch" title={c.label}>
								<input type="radio" name="project-color" value={c.key} bind:group={projectDialog.color} class="sr-only" />
								<span class="project-swatch-dot" style="background-color: {c.value}"></span>
								<span class="sr-only">{c.label}</span>
							</label>
						{/each}
					</div>
				</fieldset>
				<div class="flex justify-end gap-3 pt-2">
					<button type="button" class="btn btn-secondary" onclick={() => (projectDialog = null)}>Cancel</button>
					<button type="submit" class="btn btn-primary" disabled={!projectDialog.name.trim()}>{projectDialog.id === null ? 'Add project' : 'Save'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if listMenu}
	<div bind:this={listMenuEl} role="menu" tabindex="-1" class="dd-panel" style="left: {listMenu.x}px; top: {listMenu.y}px">
		<button type="button" role="menuitem" class="dd-item" onclick={() => chooseListMenu('all')}>Select all</button>
		{#if selectedIds.length}
			<button type="button" role="menuitem" class="dd-item" onclick={() => chooseListMenu('none')}>Clear selection</button>
		{/if}
	</div>
{/if}
