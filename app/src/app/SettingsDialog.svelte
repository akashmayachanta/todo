<script module lang="ts">
	export type SettingsTab = 'account' | 'general' | 'desktop' | 'theme' | 'ai' | 'server';
</script>

<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { errorDetail } from '$lib/api';
	import { toast } from '$lib/stores/toast';
	import { confirmDialog } from '$lib/stores/confirm';
	import { taskSettings } from '$lib/stores/taskSettings';
	import type { UpcomingDays } from '$lib/components/tasks/shared';
	import { ACCENTS, ACCENT_SWATCH, FONTS, accentStore, fontStore, modePref, modeStore, setAccent, setFont, setModePref, type ModePref } from '$lib/stores/theme';
	import Select from '$lib/components/Select.svelte';
	import { NEXT_COUNT_MAX, loadNextCount, saveNextCount } from '$lib/components/tasks/focusTimer';
	import { quickAddKeys } from '$lib/stores/taskQuickAdd';
	import Avatar from './Avatar.svelte';
	import ShortcutInput from './ShortcutInput.svelte';
	import { displayNames, photos, removePhoto, setDisplayName, setPhoto } from './profile';
	import { SYNC_LABELS, ago, syncTrouble } from './syncText';
	import { call, type AppStatus, type ServerInfo } from './tauriClient';
	import {
		DEFAULT_EXPIRY,
		EXPIRY_CHOICES,
		claudeCodeCommand,
		copyText,
		expiryInstant,
		expiryText,
		firstExpiryDay,
		mcpApi,
		mcpJson,
		shortDate,
		unreachable,
		type ExpiryChoice,
		type McpScope,
		type McpToken,
		type NewMcpToken,
	} from './mcpTokens';

	/**
	 * Settings: Account (photo, who is signed in, sign out), General (how tasks and
	 * dates are shown and read), Desktop (shortcuts and startup; not on Android),
	 * Theme, AI (MCP tokens for AI clients; not on Android), and Server (the host
	 * and API path, kept apart from the account). Account, Desktop and Server live
	 * in the app, AI on the server; General and Theme in this browser.
	 */
	let {
		status,
		tab = 'account',
		onstatus,
		onsync,
		onswitch,
		onclose,
	}: {
		status: AppStatus;
		tab?: SettingsTab;
		onstatus: (s: AppStatus) => void;
		onsync: () => void;
		/** Sign in as someone else (the sign-in screen). */
		onswitch: () => void;
		onclose: () => void;
	} = $props();

	const TABS: { key: SettingsTab; label: string; icon: string }[] = [
		{ key: 'account', label: 'Account', icon: 'M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z' },
		{ key: 'general', label: 'General', icon: 'M4 6h16M4 12h10M4 18h7' },
		{ key: 'desktop', label: 'Desktop', icon: 'M9.75 17L9 20l-1 1h8l-1-1-.75-3M3 13h18M5 17h14a2 2 0 002-2V5a2 2 0 00-2-2H5a2 2 0 00-2 2v10a2 2 0 002 2z' },
		{ key: 'theme', label: 'Theme', icon: 'M12 3a9 9 0 100 18c.83 0 1.5-.67 1.5-1.5 0-.39-.15-.74-.39-1.01a1.5 1.5 0 011.12-2.49H16a5 5 0 005-5c0-4.42-4.03-8-9-8zM6.5 12a1.5 1.5 0 110-3 1.5 1.5 0 010 3zm3-4a1.5 1.5 0 110-3 1.5 1.5 0 010 3zm5 0a1.5 1.5 0 110-3 1.5 1.5 0 010 3zm3 4a1.5 1.5 0 110-3 1.5 1.5 0 010 3z' },
		{ key: 'ai', label: 'AI', icon: 'M9.8 15.9L9 18.75l-.8-2.85a4.5 4.5 0 00-3.1-3.1L2.25 12l2.85-.8a4.5 4.5 0 003.1-3.1L9 5.25l.8 2.85a4.5 4.5 0 003.1 3.1l2.85.8-2.85.8a4.5 4.5 0 00-3.1 3.1zM18.25 8.5L18 9.75l-.25-1.25a3 3 0 00-2.25-2.25L14.25 6l1.25-.25A3 3 0 0017.75 3.5L18 2.25l.25 1.25a3 3 0 002.25 2.25l1.25.25-1.25.25a3 3 0 00-2.25 2.25z' },
		{ key: 'server', label: 'Server', icon: 'M5 12h14M5 12a2 2 0 01-2-2V6a2 2 0 012-2h14a2 2 0 012 2v4a2 2 0 01-2 2M5 12a2 2 0 00-2 2v4a2 2 0 002 2h14a2 2 0 002-2v-4a2 2 0 00-2-2m-2-4h.01M17 16h.01' },
	];
	/** Desktop is only on Windows. A browser (platform 'web') has no server or desktop settings;
	 *  its Account tab is only the profile (it signs out from the account menu). AI is on
	 *  Windows and the web, not Android. */
	const web = untrack(() => status.platform === 'web');
	const android = untrack(() => status.platform === 'android');
	const tabs = untrack(() =>
		TABS.filter((t) => {
			if (web && (t.key === 'desktop' || t.key === 'server')) return false;
			if (android && (t.key === 'desktop' || t.key === 'ai')) return false;
			return true;
		}),
	);

	let current = $state<SettingsTab>(untrack(() => (tabs.some((t) => t.key === tab) ? tab : tabs[0].key)));
	/** Phones show the list of sections first and one section at a time; a section
	 *  asked for by name (not the default) opens straight away. Desktop ignores it. */
	let opened = $state(untrack(() => tab !== 'account'));

	function openSection(key: SettingsTab) {
		current = key;
		opened = true;
	}
	let now = $state(Date.now());
	onMount(() => {
		const clock = setInterval(() => (now = Date.now()), 30_000);
		return () => clearInterval(clock);
	});

	// ── Account ──────────────────────────────────────────────────────────────

	let fileInput = $state<HTMLInputElement>();
	let photoBusy = $state(false);
	let hasPhoto = $derived(!!status.username && !!$photos[status.username]);
	let displayName = $state(untrack(() => (status.username ? $displayNames[status.username] ?? '' : '')));

	async function saveName() {
		if (status.username) {
			try {
				await setDisplayName(status.username, displayName);
			} catch (err) {
				toast.error(errorDetail(err));
			}
		}
		displayName = status.username ? $displayNames[status.username] ?? '' : '';
	}

	async function pickPhoto(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		if (!file || !status.username) return;
		photoBusy = true;
		try {
			await setPhoto(status.username, file);
		} catch (err) {
			toast.error(errorDetail(err));
		} finally {
			photoBusy = false;
		}
	}

	async function signOut() {
		const pending = status.sync.pending;
		const ok = await confirmDialog(
			`Sign out of ${status.username ?? 'this account'} on this device? Your tasks stay here.` +
				(pending ? ` ${pending} change${pending === 1 ? '' : 's'} not synced yet will sync when you sign back in.` : ''),
		);
		if (!ok) return;
		onstatus(await call<AppStatus>('app_sign_out'));
		onclose();
	}

	// ── Server ───────────────────────────────────────────────────────────────

	const saved = untrack(() => status.server);
	let host = $state(saved?.url ?? '');
	let path = $state(saved?.tasks_base ?? '/tasks-api');
	let password = $state('');
	let connecting = $state(false);
	let serverError = $state('');
	const norm = (s: string) => s.trim().replace(/\/+$/, '');
	let serverChanged = $derived(norm(host) !== norm(status.server?.url ?? '') || path.trim() !== (status.server?.tasks_base ?? '').trim());

	// The server this device synced with before the last switch, kept in this
	// browser only, so switching back is a tap (plus the password) away.
	const PREV_KEY = 'tasks.previousServer';
	function readPrevious(): ServerInfo | null {
		try {
			const s = JSON.parse(localStorage.getItem(PREV_KEY) ?? 'null');
			return s && typeof s.url === 'string' && typeof s.tasks_base === 'string' ? s : null;
		} catch {
			return null;
		}
	}
	let previous = $state<ServerInfo | null>(readPrevious());
	const sameServer = (a: ServerInfo | null | undefined, b: ServerInfo | null | undefined) =>
		!!a && !!b && norm(a.url) === norm(b.url) && a.tasks_base.trim() === b.tasks_base.trim();
	/** Offered unless it is the server now in use or already typed in. */
	let showPrevious = $derived(
		!!previous && !sameServer(previous, status.server) && !sameServer(previous, { url: host, tasks_base: path }),
	);

	function usePrevious() {
		if (!previous) return;
		host = previous.url;
		path = previous.tasks_base;
		password = '';
		serverError = '';
	}

	function resetServer() {
		host = status.server?.url ?? '';
		path = status.server?.tasks_base ?? '/tasks-api';
		password = '';
		serverError = '';
	}

	async function connect(e: SubmitEvent) {
		e.preventDefault();
		serverError = '';
		connecting = true;
		try {
			const server: ServerInfo = { url: host.trim(), tasks_base: path.trim() };
			const before = status.server;
			const next = await call<AppStatus>('app_sign_in', { server, username: status.username ?? '', password, register: false });
			password = '';
			// The one just left worked, so it becomes the one to offer next time.
			if (before && !sameServer(before, server)) {
				previous = { url: before.url, tasks_base: before.tasks_base };
				try {
					localStorage.setItem(PREV_KEY, JSON.stringify(previous));
				} catch {
					// Storage blocked: offered for this session only.
				}
			}
			onstatus(next);
			toast.success(`Connected to ${server.url}`);
		} catch (err) {
			serverError = errorDetail(err);
		} finally {
			connecting = false;
		}
	}

	// ── General ──────────────────────────────────────────────────────────────

	// Show completed tasks lives in the Display menu over each list.
	type Toggle = 'showSubtasks' | 'showNotes' | 'showPlace' | 'showCounts';
	const TOGGLES: { key: Toggle; label: string; hint?: string; sub?: boolean }[] = [
		{ key: 'showSubtasks', label: 'Show subtasks', hint: 'Under their task in the Inbox and projects' },
		{ key: 'showNotes', label: 'Show descriptions', hint: 'The first line, under the title' },
		{ key: 'showPlace', label: 'Show project in Today and Upcoming' },
		{ key: 'showCounts', label: 'Show task counts', hint: 'Beside each list in the sidebar' },
	];
	const START_VIEWS = [
		{ value: 'today', label: 'Today' },
		{ value: 'inbox', label: 'Inbox' },
		{ value: 'upcoming', label: 'Upcoming' },
	] as const;
	const UPCOMING_RANGES = [
		{ value: '1', label: '1 day' },
		{ value: '7', label: '7 days' },
		{ value: '14', label: '14 days' },
	];

	// Date & time ($lib/datePrefs)
	const TIME_FORMATS = [
		{ value: '24h', label: '13:00' },
		{ value: '12h', label: '1:00 PM' },
	];
	const DATE_FORMATS = [
		{ value: 'dmy', label: 'DD-MM-YYYY' },
		{ value: 'mdy', label: 'MM-DD-YYYY' },
	];
	const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'].map((label, value) => ({ value, label }));
	const WEEKEND_DAYS = [DAYS[6], DAYS[0]];

	// ── Desktop ──────────────────────────────────────────────────────────────

	type DesktopSettings = { quick_add: string | null; show_hide: string | null; launch_at_startup: boolean; start_minimized: boolean; focus_timer: boolean };
	let desktop = $state<DesktopSettings | null>(null);
	let desktopBusy = $state(false);
	let timerNext = $state(loadNextCount());
	const TIMER_NEXT_CHOICES = Array.from({ length: NEXT_COUNT_MAX + 1 }, (_, n) => ({ value: n, label: String(n) }));

	onMount(() => {
		if (status.platform !== 'android' && status.platform !== 'web') {
			call<DesktopSettings | null>('app_desktop_get').then((d) => (desktop = d)).catch(() => {});
		}
	});

	async function saveDesktop(patch: Partial<DesktopSettings>) {
		if (!desktop || desktopBusy) return;
		desktopBusy = true;
		try {
			// Read them again first: closing the focus timer turns it off behind this dialog's back.
			const saved = (await call<DesktopSettings | null>('app_desktop_get')) ?? desktop;
			desktop = await call<DesktopSettings>('app_desktop_set', { data: { ...saved, ...patch } });
			quickAddKeys.set(desktop.quick_add);
		} catch (err) {
			toast.error(errorDetail(err));
			desktop = { ...desktop }; // a switch flipped by hand goes back
		} finally {
			desktopBusy = false;
		}
	}

	// ── AI: MCP tokens (mcpTokens.ts; not on Android) ────────────────────────

	const SCOPES: { value: McpScope; label: string; hint: string }[] = [
		{ value: 'read_write', label: 'Read & write', hint: 'Can read your tasks, add and change them, tick them off and delete them.' },
		{ value: 'read', label: 'Read only', hint: 'Can list and read your tasks, but not change anything.' },
	];
	type Expiry = { choice: ExpiryChoice; day: string };
	const freshExpiry = (): Expiry => ({ choice: DEFAULT_EXPIRY, day: '' });

	const mcp = mcpApi(untrack(() => status.platform));
	let mcpUrl = $state('');
	let mcpTokens = $state<McpToken[] | null>(null);
	let mcpLoadError = $state('');
	let mcpLoading = false;

	let newName = $state('');
	let newScope = $state<McpScope>('read_write');
	let newExpiry = $state<Expiry>(freshExpiry());
	let creating = $state(false);
	let createError = $state('');
	/** The token just made: shown until Done, never again. */
	let made = $state<NewMcpToken | null>(null);

	let editingId = $state<string | null>(null);
	let editExpiry = $state<Expiry>(freshExpiry());
	let editBusy = $state(false);
	let editError = $state('');

	async function loadMcp() {
		if (mcpLoading) return;
		mcpLoading = true;
		mcpLoadError = '';
		mcp.url().then((u) => (mcpUrl = u)).catch(() => {});
		try {
			mcpTokens = await mcp.list();
		} catch (err) {
			mcpLoadError = unreachable(err) ? 'Connect to the server to manage tokens.' : errorDetail(err);
		} finally {
			mcpLoading = false;
		}
	}

	// Loaded the first time the tab opens.
	$effect(() => {
		if (current === 'ai' && mcpTokens === null && !mcpLoadError) untrack(loadMcp);
	});

	async function createToken(e: SubmitEvent) {
		e.preventDefault();
		createError = '';
		let expiresAt: string | null;
		try {
			expiresAt = expiryInstant(newExpiry.choice, newExpiry.day);
		} catch (err) {
			createError = errorDetail(err);
			return;
		}
		creating = true;
		try {
			made = await mcp.create(newName.trim(), newScope, expiresAt);
			mcpTokens = [made.info, ...(mcpTokens ?? [])];
			newName = '';
			newScope = 'read_write';
			newExpiry = freshExpiry();
		} catch (err) {
			createError = errorDetail(err);
		} finally {
			creating = false;
		}
	}

	function startEdit(t: McpToken) {
		editingId = t.id;
		editExpiry = freshExpiry();
		editError = '';
	}

	async function saveExpiry(id: string) {
		editError = '';
		let expiresAt: string | null;
		try {
			expiresAt = expiryInstant(editExpiry.choice, editExpiry.day);
		} catch (err) {
			editError = errorDetail(err);
			return;
		}
		editBusy = true;
		try {
			const updated = await mcp.setExpiry(id, expiresAt);
			mcpTokens = (mcpTokens ?? []).map((t) => (t.id === id ? updated : t));
			editingId = null;
		} catch (err) {
			editError = errorDetail(err);
		} finally {
			editBusy = false;
		}
	}

	async function deleteToken(t: McpToken) {
		const ok = await confirmDialog(`Delete the token "${t.name}"? Any AI client using it stops working.`, {
			title: 'Delete token',
			confirmLabel: 'Delete',
		});
		if (!ok) return;
		try {
			await mcp.delete(t.id);
			mcpTokens = (mcpTokens ?? []).filter((x) => x.id !== t.id);
			if (made?.info.id === t.id) made = null;
			if (editingId === t.id) editingId = null;
		} catch (err) {
			toast.error(errorDetail(err));
		}
	}

	function copy(text: string, what: string) {
		copyText(text)
			.then(() => toast.success(`${what} copied`))
			.catch((err) => toast.error(errorDetail(err)));
	}

	// ── Notifications: a timed task's progress (Windows and Android, this device) ──

	let taskProgress = $state<boolean | null>(null);

	onMount(() => {
		if (web) return;
		call<boolean>('app_task_progress_get').then((on) => (taskProgress = on)).catch(() => {});
	});

	async function saveTaskProgress(input: HTMLInputElement) {
		const on = input.checked;
		try {
			await call('app_task_progress_set', { on });
			taskProgress = on;
		} catch (err) {
			toast.error(errorDetail(err));
			input.checked = !on; // the switch goes back
		}
	}

	// ── Reminders on this phone (Android) ────────────────────────────────────

	type BackgroundRun = { at: number; ok: boolean; error: string | null; source: string };
	type ReminderHealth = {
		notifications: boolean;
		exactAlarms: boolean;
		batteryUnrestricted: boolean;
		/** Older builds don't report these. */
		powerSave?: boolean;
		backgroundRestricted?: boolean;
		dataSaver?: boolean;
		lastBackgroundSync?: BackgroundRun | null;
	};
	type HealthKey = 'notifications' | 'exactAlarms' | 'batteryUnrestricted';
	const HEALTH: { key: HealthKey; label: string; ok: string; off: string }[] = [
		{ key: 'notifications', label: 'Notifications', ok: 'Allowed', off: 'Off: reminders are not shown' },
		{ key: 'exactAlarms', label: 'Alarms & reminders', ok: 'Allowed: reminders fire on the minute', off: 'Off: Android may hold reminders back by minutes' },
		{ key: 'batteryUnrestricted', label: 'Battery', ok: 'Unrestricted: background sync runs', off: 'Optimized: background sync may be held back' },
	];
	let health = $state<ReminderHealth | null>(null);

	async function loadHealth() {
		if (status.platform !== 'android') return;
		health = await call<ReminderHealth | null>('app_reminder_health').catch(() => null);
	}

	/** What Settings says about the last sync made with the app closed. */
	function backgroundLine(run: BackgroundRun | null | undefined): { ok: boolean; text: string } {
		if (!run) return { ok: false, text: "Hasn't run with the app closed yet. Close the app and check back in 20 minutes." };
		const by = run.source === 'alarm' ? ' (alarm)' : run.source === 'job' ? ' (job)' : '';
		const when = ago(new Date(run.at).toISOString()) + by;
		return run.ok ? { ok: true, text: `Last ran ${when}: up to date` } : { ok: false, text: `Last ran ${when}: ${run.error ?? 'failed'}` };
	}

	let bg = $derived(backgroundLine(health?.lastBackgroundSync));

	async function fixHealth(kind: HealthKey | 'background' | 'dataSaver') {
		try {
			await call('app_open_reminder_setting', { kind });
		} catch (e) {
			toast.error(errorDetail(e));
		}
	}

	// Coming back from Android's settings brings the page to the front again.
	onMount(() => {
		loadHealth();
		const recheck = () => document.visibilityState === 'visible' && loadHealth();
		document.addEventListener('visibilitychange', recheck);
		return () => document.removeEventListener('visibilitychange', recheck);
	});

	// ── Theme ────────────────────────────────────────────────────────────────

	const MODE_PREFS: { value: ModePref; label: string }[] = [
		{ value: 'system', label: 'System' },
		{ value: 'light', label: 'Light' },
		{ value: 'dark', label: 'Dark' },
	];

	const phone = () => window.matchMedia('(max-width: 720px)').matches;

	// On a phone, back leaves the section for the list first.
	function goBack() {
		if (opened && phone()) opened = false;
		else onclose();
	}

	function onKey(e: KeyboardEvent) {
		if (e.key === 'Escape' && !e.defaultPrevented) {
			e.preventDefault();
			goBack();
		}
	}

	// Android's back button or swipe. While this listener is set it replaces the
	// default (leaving the app); it goes when the dialog closes.
	onMount(() => {
		if (!android) return;
		let stop: (() => void) | null = null;
		let gone = false;
		import('@tauri-apps/api/app')
			.then(({ onBackButtonPress }) => onBackButtonPress(() => goBack()))
			.then((l) => {
				if (gone) l.unregister();
				else stop = () => void l.unregister();
			})
			.catch(() => {});
		return () => {
			gone = true;
			stop?.();
		};
	});

	function focusOnMount(node: HTMLElement) {
		node.focus();
	}
</script>

<svelte:window onkeydown={onKey} />

{#snippet expiryPicker(id: string, exp: Expiry)}
	<div class="set-group">
		<label class="set-label" for={id}>Expires</label>
		<div class="set-expiry">
			<div class="set-choice-select">
				<Select {id} value={exp.choice} options={EXPIRY_CHOICES} onchange={(v) => (exp.choice = v as ExpiryChoice)} />
			</div>
			{#if exp.choice === 'custom'}
				<input
					type="date"
					class="input set-expiry-day"
					aria-label="Expiry date"
					min={firstExpiryDay()}
					value={exp.day}
					oninput={(e) => (exp.day = e.currentTarget.value)}
				/>
			{/if}
		</div>
		<span class="set-hint">The token stops working at the end of that day. You can change this later.</span>
	</div>
{/snippet}

<div class="modal-backdrop" onclick={onclose} aria-hidden="true"></div>
<div class="modal-overlay">
	<div class="set-panel" class:set-open={opened} role="dialog" aria-modal="true" aria-labelledby="settings-title" tabindex="-1" use:focusOnMount>
		<nav class="set-nav" aria-label="Settings sections">
			<div class="set-nav-head">
				<h2 id="settings-title" class="set-nav-title">Settings</h2>
				<button type="button" class="modal-close set-phone-only" onclick={onclose} aria-label="Close settings">
					<svg aria-hidden="true" class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" /></svg>
				</button>
			</div>
			{#each tabs as t (t.key)}
				<button type="button" class="set-nav-item" aria-current={current === t.key ? 'page' : undefined} onclick={() => openSection(t.key)}>
					<svg aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75" d={t.icon} /></svg>
					<span class="set-nav-label">{t.label}</span>
					<svg aria-hidden="true" class="set-nav-chevron" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7" /></svg>
				</button>
			{/each}
		</nav>

		<section class="set-body">
			<header class="set-head">
				<button type="button" class="set-back set-phone-only" onclick={() => (opened = false)} aria-label="Back to settings">
					<svg aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 19l-7-7 7-7" /></svg>
				</button>
				<h3 class="set-title">{TABS.find((t) => t.key === current)?.label}</h3>
				<button type="button" class="modal-close" onclick={onclose} aria-label="Close settings">
					<svg aria-hidden="true" class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" /></svg>
				</button>
			</header>

			<div class="set-scroll" class:set-compact={current === 'general'}>
				{#if current === 'account'}
					<div class="set-group">
						<span class="set-label">Photo</span>
						<div class="set-photo">
							<Avatar name={status.username} size={64} />
							<div class="set-photo-actions">
								<div class="set-row-buttons">
									<button type="button" class="btn btn-secondary" disabled={photoBusy} onclick={() => fileInput?.click()}>
										{photoBusy ? 'Saving…' : hasPhoto ? 'Change photo' : 'Upload photo'}
									</button>
									{#if hasPhoto}
										<button type="button" class="btn btn-ghost set-text-btn" onclick={() => status.username && removePhoto(status.username).catch((err) => toast.error(errorDetail(err)))}>Remove</button>
									{/if}
								</div>
								<p class="set-hint">Shown on all your devices. A square crop of the middle of the picture.</p>
							</div>
							<input bind:this={fileInput} type="file" accept="image/*" class="sr-only" tabindex="-1" onchange={pickPhoto} />
						</div>
					</div>

					<div class="set-pair">
						<label class="set-group">
							<span class="set-label">Display name</span>
							<input
								class="input"
								bind:value={displayName}
								placeholder={status.username ?? ''}
								maxlength="60"
								autocomplete="name"
								onchange={saveName}
								onkeydown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
							/>
							<span class="set-hint">Shown in the sidebar and menus, on all your devices.</span>
						</label>
						<label class="set-group">
							<span class="set-label">Username</span>
							<input class="input set-readonly" value="@{status.username ?? ''}" readonly tabindex="-1" />
							<span class="set-hint">You sign in with it. It can't be changed.</span>
						</label>
					</div>

					{#if !web}
					<div class="set-group">
						<span class="set-label">Sync</span>
						<p class="set-value">
							<span class="set-dot" data-state={status.sync.state}></span>
							{SYNC_LABELS[status.sync.state]}
							<span class="set-muted">· last synced {ago(status.sync.last_synced_at, now)}</span>
						</p>
						{#if syncTrouble(status.sync) && status.sync.message}<p class="set-hint">{status.sync.message}</p>{/if}
					</div>

					<div class="set-actions">
						<button type="button" class="btn btn-secondary" onclick={onswitch}>Sign in as someone else</button>
						<button type="button" class="btn btn-secondary set-danger" onclick={signOut}>Sign out</button>
					</div>
					{/if}
				{:else if current === 'server'}
					<form class="set-form" onsubmit={connect}>
						<p class="set-hint set-lede">Where this device syncs. Your tasks stay on this device and work offline either way.</p>
						<label class="set-group">
							<span class="set-label">Host</span>
							<input class="input" type="url" required placeholder="https://your-domain.ngrok.app" bind:value={host} autocomplete="url" spellcheck="false" />
						</label>
						<label class="set-group">
							<span class="set-label">API path</span>
							<input class="input set-mono" bind:value={path} placeholder="/tasks-api" spellcheck="false" />
							<span class="set-hint">The server's TASKS_API_BASE_PATH. Leave it empty if the API is at the root.</span>
						</label>
						{#if showPrevious && previous}
							<div class="set-group">
								<span class="set-label">Previous server</span>
								<button type="button" class="set-previous" onclick={usePrevious}>
									<svg aria-hidden="true" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3 10h10a8 8 0 018 8v2M3 10l6 6m-6-6l6-6" /></svg>
									<span class="set-previous-text">
										<span class="set-previous-url">{previous.url}</span>
										<span class="set-hint set-mono">{previous.tasks_base || '/'}</span>
									</span>
								</button>
								<span class="set-hint">The last one this device synced with. Pick it to fill in the fields; you'll still need your password.</span>
							</div>
						{/if}

						{#if serverChanged}
							<div class="set-callout">
								<label class="set-group">
									<span class="set-label">Password for {status.username}</span>
									<input class="input" type="password" required bind:value={password} autocomplete="current-password" />
								</label>
								<p class="set-hint">
									Changing the server signs this device in again. If the account there is a different one, the tasks on
									this device are replaced by that account's.
								</p>
								{#if serverError}<p class="set-error" role="alert">{serverError}</p>{/if}
								<div class="set-row-buttons set-row-end">
									<button type="button" class="btn btn-secondary" onclick={resetServer}>Cancel</button>
									<button type="submit" class="btn btn-primary" disabled={connecting}>{connecting ? 'Connecting…' : 'Connect'}</button>
								</div>
							</div>
						{:else}
							<div class="set-group">
								<span class="set-label">Status</span>
								<p class="set-value">
									<span class="set-dot" data-state={status.sync.state}></span>
									{SYNC_LABELS[status.sync.state]}
									<span class="set-muted">· last synced {ago(status.sync.last_synced_at, now)}</span>
								</p>
								{#if status.sync.pending}<p class="set-hint">{status.sync.pending} change{status.sync.pending === 1 ? '' : 's'} waiting to sync</p>{/if}
							</div>
							<div class="set-actions">
								<button type="button" class="btn btn-secondary" disabled={status.sync.state === 'syncing'} onclick={onsync}>
									{status.sync.state === 'syncing' ? 'Syncing…' : 'Sync now'}
								</button>
							</div>
						{/if}
					</form>
				{:else if current === 'general'}
					<div class="set-toggles">
						<div class="set-toggle set-choice">
							<span class="set-toggle-text">
								<label class="set-toggle-label" for="settings-start-view">Home view</label>
								<span class="set-hint">The list Tasks opens on.</span>
							</span>
							<div class="set-choice-select">
								<Select
									id="settings-start-view"
									value={$taskSettings.startView}
									options={[...START_VIEWS]}
									onchange={(v) => taskSettings.update('startView', v as 'today' | 'inbox' | 'upcoming')}
								/>
							</div>
						</div>
						<div class="set-toggle set-choice">
							<span class="set-toggle-text">
								<label class="set-toggle-label" for="settings-upcoming-days">Upcoming</label>
								<span class="set-hint">The days after today that Upcoming lists and counts.</span>
							</span>
							<div class="set-choice-select">
								<Select
									id="settings-upcoming-days"
									value={String($taskSettings.upcomingDays)}
									options={UPCOMING_RANGES}
									onchange={(v) => taskSettings.update('upcomingDays', Number(v) as UpcomingDays)}
								/>
							</div>
						</div>
					</div>

					<div class="set-group">
						<span class="set-label">Date &amp; time</span>
						<div class="set-toggles">
							<div class="set-toggle set-choice">
								<span class="set-toggle-text">
									<label class="set-toggle-label" for="settings-time-format">Time format</label>
									<span class="set-hint">How times show across the app.</span>
								</span>
								<div class="set-choice-select">
									<Select id="settings-time-format" value={$taskSettings.timeFormat} options={TIME_FORMATS}
										onchange={(v) => taskSettings.update('timeFormat', v as '12h' | '24h')} />
								</div>
							</div>
							<div class="set-toggle set-choice">
								<span class="set-toggle-text">
									<label class="set-toggle-label" for="settings-date-format">Date format</label>
									<span class="set-hint">How a date typed with numbers, like 12/11, is read.</span>
								</span>
								<div class="set-choice-select">
									<Select id="settings-date-format" value={$taskSettings.dateFormat} options={DATE_FORMATS}
										onchange={(v) => taskSettings.update('dateFormat', v as 'dmy' | 'mdy')} />
								</div>
							</div>
							<div class="set-toggle set-choice">
								<span class="set-toggle-text">
									<label class="set-toggle-label" for="settings-week-start">Week start</label>
									<span class="set-hint">The first day in the calendar and date picker.</span>
								</span>
								<div class="set-choice-select">
									<Select id="settings-week-start" value={$taskSettings.weekStart} options={DAYS}
										onchange={(v) => taskSettings.update('weekStart', Number(v))} />
								</div>
							</div>
							<div class="set-toggle set-choice">
								<span class="set-toggle-text">
									<label class="set-toggle-label" for="settings-next-week">Next week</label>
									<span class="set-hint">The day "next week" means in a task.</span>
								</span>
								<div class="set-choice-select">
									<Select id="settings-next-week" value={$taskSettings.nextWeek} options={DAYS}
										onchange={(v) => taskSettings.update('nextWeek', Number(v))} />
								</div>
							</div>
							<div class="set-toggle set-choice">
								<span class="set-toggle-text">
									<label class="set-toggle-label" for="settings-weekend">Weekend</label>
									<span class="set-hint">The day "weekend" means in a task.</span>
								</span>
								<div class="set-choice-select">
									<Select id="settings-weekend" value={$taskSettings.weekend} options={WEEKEND_DAYS}
										onchange={(v) => taskSettings.update('weekend', Number(v))} />
								</div>
							</div>
							<label class="set-toggle">
								<span class="set-toggle-text">
									<span class="set-toggle-label">Smart date recognition</span>
									<span class="set-hint">Read dates, times and repeats typed in a task's name. Off, they stay in the name.</span>
								</span>
								<input
									type="checkbox"
									role="switch"
									class="set-switch"
									checked={$taskSettings.smartDates}
									onchange={(e) => taskSettings.update('smartDates', e.currentTarget.checked)}
								/>
							</label>
						</div>
					</div>
					<div class="set-group">
						<span class="set-label">Show</span>
						<div class="set-toggles">
							{#each TOGGLES as t (t.key)}
								{@const disabled = t.sub && !$taskSettings.showSubtasks}
								<label class="set-toggle" class:set-toggle-off={disabled}>
									<span class="set-toggle-text">
										<span class="set-toggle-label">
											{#if t.sub}<svg aria-hidden="true" class="set-toggle-sub" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 4v8a4 4 0 004 4h8m0 0l-3-3m3 3l-3 3" /></svg>{/if}
											{t.label}
										</span>
										{#if t.hint}<span class="set-hint">{t.hint}</span>{/if}
									</span>
									<input
										type="checkbox"
										role="switch"
										class="set-switch"
										checked={$taskSettings[t.key]}
										{disabled}
										onchange={(e) => taskSettings.update(t.key, e.currentTarget.checked)}
									/>
								</label>
							{/each}
						</div>
					</div>
					<div class="set-group">
						<span class="set-label">Quick add</span>
						<div class="set-toggles">
							<label class="set-toggle">
								<span class="set-toggle-text">
									<span class="set-toggle-label">File tasks by their words</span>
									<span class="set-hint">Picks the project and section your past tasks point to. Click the place chip to undo.</span>
								</span>
								<input
									type="checkbox"
									role="switch"
									class="set-switch"
									checked={$taskSettings.autoPlace}
									onchange={(e) => taskSettings.update('autoPlace', e.currentTarget.checked)}
								/>
							</label>
						</div>
					</div>
					{#if taskProgress !== null}
						<div class="set-group">
							<span class="set-label">Notifications</span>
							<div class="set-toggles">
								<label class="set-toggle">
									<span class="set-toggle-text">
										<span class="set-toggle-label">Show task progress</span>
										<span class="set-hint">While a task with a time and a duration runs, a notification shows its progress bar and the time left. On this device only.</span>
									</span>
									<input type="checkbox" role="switch" class="set-switch" checked={taskProgress}
										onchange={(e) => saveTaskProgress(e.currentTarget)} />
								</label>
							</div>
						</div>
					{/if}
					{#if health}
						<div class="set-group">
							<span class="set-label">Reminders on this phone</span>
							<div class="set-toggles">
								{#each HEALTH as h (h.key)}
									<div class="set-toggle">
										<span class="set-toggle-text">
											<span class="set-toggle-label">
												<span class="set-dot" data-state={health[h.key] ? 'synced' : 'error'}></span>
												{h.label}
											</span>
											<span class="set-hint">{health[h.key] ? h.ok : h.off}</span>
										</span>
										{#if !health[h.key]}
											<button type="button" class="btn btn-secondary" onclick={() => fixHealth(h.key)}>Allow</button>
										{/if}
									</div>
								{/each}
							</div>
							<div class="set-toggles">
								<div class="set-toggle">
									<span class="set-toggle-text">
										<span class="set-toggle-label">
											<span class="set-dot" data-state={bg.ok ? 'synced' : 'error'}></span>
											Background sync
										</span>
										<span class="set-hint">{bg.text}</span>
									</span>
								</div>
								{#if health.backgroundRestricted}
									<div class="set-toggle">
										<span class="set-toggle-text">
											<span class="set-toggle-label"><span class="set-dot" data-state="error"></span>Background use</span>
											<span class="set-hint">Restricted: Android stops this app once it's closed</span>
										</span>
										<button type="button" class="btn btn-secondary" onclick={() => fixHealth('background')}>Allow</button>
									</div>
								{/if}
								{#if health.dataSaver}
									<div class="set-toggle">
										<span class="set-toggle-text">
											<span class="set-toggle-label"><span class="set-dot" data-state="error"></span>Data Saver</span>
											<span class="set-hint">On: the app has no data in the background on mobile data</span>
										</span>
										<button type="button" class="btn btn-secondary" onclick={() => fixHealth('dataSaver')}>Allow</button>
									</div>
								{/if}
							</div>
							<span class="set-hint">
								{health.powerSave ? 'Battery Saver is on: Android may hold background sync back. ' : ''}Some phones also stop apps in the background on their own, or when they're swiped away from recent apps. If the app still doesn't sync while closed, look for it in the phone's autostart or background app settings.
							</span>
						</div>
					{/if}
				{:else if current === 'desktop'}
					{#if desktop}
						<div class="set-group">
							<label class="set-label" for="settings-quick-keys">Quick add</label>
							<ShortcutInput id="settings-quick-keys" value={desktop.quick_add} onchange={(k) => saveDesktop({ quick_add: k })} />
							<span class="set-hint">Add a task from anywhere on your computer without switching to Tasks.</span>
						</div>
						<div class="set-group">
							<label class="set-label" for="settings-show-keys">Show / hide Tasks</label>
							<ShortcutInput id="settings-show-keys" value={desktop.show_hide} onchange={(k) => saveDesktop({ show_hide: k })} />
							<span class="set-hint">Bring the window to the front, or back to the tray when it's already there.</span>
						</div>
						<div class="set-group">
							<span class="set-label">Startup</span>
							<div class="set-toggles">
								<label class="set-toggle">
									<span class="set-toggle-text">
										<span class="set-toggle-label">Launch at startup</span>
										<span class="set-hint">Opens in the tray when you sign in to Windows, so reminders and sync run.</span>
									</span>
									<input type="checkbox" role="switch" class="set-switch" checked={desktop.launch_at_startup} disabled={desktopBusy}
										onchange={(e) => saveDesktop({ launch_at_startup: e.currentTarget.checked })} />
								</label>
								<label class="set-toggle">
									<span class="set-toggle-text">
										<span class="set-toggle-label">Start minimized</span>
										<span class="set-hint">Opening the app leaves it in the tray. Click the tray icon to show it.</span>
									</span>
									<input type="checkbox" role="switch" class="set-switch" checked={desktop.start_minimized} disabled={desktopBusy}
										onchange={(e) => saveDesktop({ start_minimized: e.currentTarget.checked })} />
								</label>
							</div>
						</div>
						<div class="set-group">
							<span class="set-label">Focus timer</span>
							<div class="set-toggles">
								<label class="set-toggle">
									<span class="set-toggle-text">
										<span class="set-toggle-label">Show focus timer</span>
										<span class="set-hint">A small window on top of other apps with the task scheduled now, its time left and what's next.</span>
									</span>
									<input type="checkbox" role="switch" class="set-switch" checked={desktop.focus_timer} disabled={desktopBusy}
										onchange={(e) => saveDesktop({ focus_timer: e.currentTarget.checked })} />
								</label>
								<label class="set-toggle">
									<span class="set-toggle-text">
										<span class="set-toggle-label">Next tasks to show</span>
										<span class="set-hint">How many upcoming tasks the timer lists under Next.</span>
									</span>
									<Select id="settings-timer-next" value={timerNext} options={TIMER_NEXT_CHOICES}
										onchange={(v) => { timerNext = Number(v); saveNextCount(timerNext); }} />
								</label>
							</div>
						</div>
					{:else}
						<p class="set-hint">Loading…</p>
					{/if}
				{:else if current === 'ai'}
					<p class="set-hint set-lede">
						Let an AI assistant, like Claude, read your tasks and work through them over MCP. Give each AI app its own
						token; deleting one cuts that app off.
					</p>
					<div class="set-group">
						<span class="set-label">MCP server address</span>
						<div class="set-copy-row">
							<input class="input set-mono set-readonly" value={mcpUrl || '…'} readonly aria-label="MCP server address" />
							<button type="button" class="btn btn-secondary" disabled={!mcpUrl} onclick={() => copy(mcpUrl, 'Address')}>Copy</button>
						</div>
					</div>

					{#if made}
						{@const token = made.token}
						<div class="set-callout" role="status">
							<span class="set-label">New token for {made.info.name}</span>
							<p class="set-hint">Copy it now. It won't be shown again.</p>
							<div class="set-copy-row">
								<input class="input set-mono" value={token} readonly aria-label="New token" onfocus={(e) => e.currentTarget.select()} />
								<button type="button" class="btn btn-primary" onclick={() => copy(token, 'Token')}>Copy</button>
							</div>
							<div class="set-group">
								<span class="set-label">Claude Code</span>
								<pre class="set-code">{claudeCodeCommand(mcpUrl, token)}</pre>
								<div class="set-row-buttons">
									<button type="button" class="btn btn-secondary" onclick={() => copy(claudeCodeCommand(mcpUrl, token), 'Command')}>Copy command</button>
								</div>
							</div>
							<div class="set-group">
								<span class="set-label">Other MCP clients</span>
								<pre class="set-code">{mcpJson(mcpUrl, token)}</pre>
								<div class="set-row-buttons">
									<button type="button" class="btn btn-secondary" onclick={() => copy(mcpJson(mcpUrl, token), 'Settings')}>Copy JSON</button>
								</div>
							</div>
							<div class="set-row-buttons set-row-end">
								<button type="button" class="btn btn-primary" onclick={() => (made = null)}>Done</button>
							</div>
						</div>
					{/if}

					<form class="set-callout" onsubmit={createToken}>
						<span class="set-label">New token</span>
						<div class="set-pair">
							<label class="set-group">
								<span class="set-label">Name</span>
								<input class="input" bind:value={newName} maxlength="100" placeholder="Claude Desktop" />
								<span class="set-hint">Which app it's for.</span>
							</label>
							<div class="set-group">
								<span class="set-label" id="settings-ai-access">Access</span>
								<div class="set-segment" role="radiogroup" aria-labelledby="settings-ai-access">
									{#each SCOPES as s (s.value)}
										<button type="button" role="radio" aria-checked={newScope === s.value} onclick={() => (newScope = s.value)}>{s.label}</button>
									{/each}
								</div>
								<span class="set-hint">{SCOPES.find((s) => s.value === newScope)?.hint}</span>
							</div>
						</div>
						{@render expiryPicker('settings-ai-expiry', newExpiry)}
						{#if createError}<p class="set-error" role="alert">{createError}</p>{/if}
						<div class="set-row-buttons set-row-end">
							<button type="submit" class="btn btn-primary" disabled={creating || !mcpTokens}>{creating ? 'Generating…' : 'Generate token'}</button>
						</div>
					</form>

					<div class="set-group">
						<span class="set-label">Your tokens</span>
						{#if mcpLoadError}
							<p class="set-error" role="alert">{mcpLoadError}</p>
							<div class="set-row-buttons">
								<button type="button" class="btn btn-secondary" onclick={loadMcp}>Try again</button>
							</div>
						{:else if !mcpTokens}
							<p class="set-hint">Loading…</p>
						{:else if mcpTokens.length === 0}
							<p class="set-hint">None yet. Generate one above for each AI app you use.</p>
						{:else}
							<div class="set-toggles">
								{#each mcpTokens as t (t.id)}
									{@const exp = expiryText(t, now)}
									<div class="set-toggle set-token">
										<span class="set-toggle-text">
											<span class="set-toggle-label">
												{t.name}
												<span class="set-badge">{t.scope === 'read' ? 'Read only' : 'Read & write'}</span>
											</span>
											<span class="set-hint">
												<span class:set-expired={exp.expired}>{exp.text}</span>
												· made {shortDate(t.created_at)} · {t.last_used_at ? `last used ${ago(t.last_used_at, now)}` : 'never used'}
											</span>
										</span>
										<div class="set-row-buttons">
											<button type="button" class="btn btn-ghost set-text-btn" onclick={() => startEdit(t)}>Change expiry</button>
											<button type="button" class="btn btn-ghost set-text-btn set-danger" onclick={() => deleteToken(t)}>Delete</button>
										</div>
										{#if editingId === t.id}
											<div class="set-token-edit">
												{@render expiryPicker(`settings-ai-expiry-${t.id}`, editExpiry)}
												{#if editError}<p class="set-error" role="alert">{editError}</p>{/if}
												<div class="set-row-buttons set-row-end">
													<button type="button" class="btn btn-secondary" onclick={() => (editingId = null)}>Cancel</button>
													<button type="button" class="btn btn-primary" disabled={editBusy} onclick={() => saveExpiry(t.id)}>
														{editBusy ? 'Saving…' : 'Save'}
													</button>
												</div>
											</div>
										{/if}
									</div>
								{/each}
							</div>
						{/if}
					</div>
				{:else if current === 'theme'}
					<div class="set-group">
						<span class="set-label">Mode</span>
						<div class="set-segment" role="radiogroup" aria-label="Mode">
							{#each MODE_PREFS as m (m.value)}
								<button type="button" role="radio" aria-checked={$modePref === m.value} onclick={() => setModePref(m.value)}>{m.label}</button>
							{/each}
						</div>
					</div>
					<div class="set-group">
						<span class="set-label">Accent</span>
						<div class="set-accents" role="radiogroup" aria-label="Accent">
							{#each ACCENTS as a (a.value)}
								<button type="button" role="radio" class="set-accent" aria-checked={$accentStore === a.value} onclick={() => setAccent(a.value)}>
									<span class="set-accent-dot" style="background-color: {ACCENT_SWATCH[$modeStore][a.value]}"></span>
									{a.label}
								</button>
							{/each}
						</div>
					</div>
					<div class="set-group">
						<span class="set-label">Font</span>
						<div class="set-segment" role="radiogroup" aria-label="Font">
							{#each FONTS as f (f.value)}
								<button type="button" role="radio" aria-checked={$fontStore === f.value} style="font-family: {f.sample}" onclick={() => setFont(f.value)}>{f.label}</button>
							{/each}
						</div>
					</div>
				{/if}
			</div>
		</section>
	</div>
</div>

<style>
	.set-panel {
		pointer-events: auto;
		display: flex;
		width: min(60rem, 100%);
		height: min(56rem, calc(100dvh - 2rem));
		overflow: hidden;
		border-radius: 14px;
		background: var(--bg-card);
		border: 1px solid var(--clr-border-light);
		box-shadow: var(--shadow-xl);
		outline: none;
	}
	.set-nav {
		display: flex;
		flex-direction: column;
		gap: 2px;
		width: 13.5rem;
		flex-shrink: 0;
		padding: 1rem 0.5rem;
		background: var(--bg-surface);
		border-right: 1px solid var(--clr-border);
	}
	.set-nav-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.set-phone-only,
	.set-nav-chevron {
		display: none;
	}
	.set-nav-label {
		flex: 1;
	}
	.set-nav-title {
		margin: 0 0 0.6rem;
		padding: 0 0.6rem;
		font-family: var(--font-display);
		font-size: var(--text-lg);
		font-weight: 700;
		color: var(--text-primary);
	}
	.set-nav-item {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		padding: 0.45rem 0.6rem;
		border-radius: 8px;
		font-size: var(--text-sm);
		color: var(--text-secondary);
		text-align: left;
		transition: background-color var(--dur-micro) var(--ease-out), color var(--dur-micro) var(--ease-out);
	}
	.set-nav-item svg {
		width: 1.05rem;
		height: 1.05rem;
		flex-shrink: 0;
	}
	.set-nav-item:hover {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	.set-nav-item[aria-current='page'] {
		background: var(--color-brand-glow);
		color: var(--color-brand);
		font-weight: 500;
	}
	.set-body {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
		/* In the phone's column layout a flex child won't shrink below its content
		   without this, so the page grew past the panel and its scroll never started. */
		min-height: 0;
	}
	.set-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 1rem 1.5rem 0.75rem;
		border-bottom: 1px solid var(--clr-border);
	}
	.set-back {
		align-items: center;
		justify-content: center;
		width: 2rem;
		height: 2rem;
		margin-left: -0.4rem;
		border-radius: 8px;
		color: var(--text-secondary);
	}
	.set-back:hover {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	.set-back svg {
		width: 1.25rem;
		height: 1.25rem;
	}
	.set-title {
		flex: 1;
		margin: 0;
		font-family: var(--font-display);
		font-size: var(--text-md);
		font-weight: 600;
		color: var(--text-primary);
	}
	.set-scroll {
		flex: 1;
		overflow-y: auto;
		padding: 1.25rem 1.5rem 1.5rem;
		display: grid;
		align-content: start;
		gap: 1.35rem;
	}
	.set-form {
		display: grid;
		gap: 1.1rem;
	}
	.set-group {
		display: grid;
		gap: 0.35rem;
	}
	.set-label {
		font-family: var(--font-prose);
		font-size: var(--text-label);
		font-weight: 600;
		color: var(--text-primary);
	}
	.set-value {
		margin: 0;
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 0.4rem;
		font-size: var(--text-sm);
		color: var(--text-secondary);
	}
	.set-muted {
		color: var(--text-muted);
	}
	.set-hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.set-lede {
		font-size: var(--text-sm);
	}
	.set-mono {
		font-family: var(--font-outlier);
	}
	.set-error {
		margin: 0;
		font-size: var(--text-sm);
		color: var(--color-danger);
	}
	.set-pair {
		display: grid;
		grid-template-columns: 1fr 1fr;
		align-items: start;
		gap: 1rem;
	}
	.set-readonly {
		background: var(--bg-surface);
		border-style: dashed;
		color: var(--text-secondary);
		cursor: default;
	}
	.set-photo {
		display: flex;
		align-items: center;
		gap: 1rem;
	}
	.set-photo-actions {
		display: grid;
		gap: 0.4rem;
	}
	.set-row-buttons {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.set-row-end {
		justify-content: flex-end;
	}
	.set-text-btn {
		padding-inline: 0.75rem;
		font-size: var(--text-sm);
	}
	.set-actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		padding-top: 1rem;
		border-top: 1px solid var(--clr-border);
	}
	.set-danger {
		color: var(--color-danger);
	}
	.set-dot {
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 999px;
		corner-shape: round;
		background: var(--text-muted);
	}
	.set-dot[data-state='synced'] {
		background: var(--color-success);
	}
	.set-dot[data-state='syncing'] {
		background: var(--color-info);
	}
	.set-dot[data-state='offline'],
	.set-dot[data-state='server_down'] {
		background: var(--color-warning);
	}
	.set-dot[data-state='error'] {
		background: var(--color-danger);
	}
	.set-callout {
		display: grid;
		gap: 0.75rem;
		padding: 1rem;
		border-radius: 10px;
		background: var(--bg-surface);
		border: 1px solid var(--clr-border);
	}
	/* Server: the previous server, one tap to fill the fields */
	.set-previous {
		display: flex;
		align-items: center;
		gap: 0.65rem;
		justify-self: start;
		max-width: 100%;
		padding: 0.55rem 0.85rem 0.55rem 0.7rem;
		border-radius: 10px;
		border: 1px solid var(--clr-border);
		text-align: left;
		color: var(--text-secondary);
		transition: background-color var(--dur-micro) var(--ease-out), border-color var(--dur-micro) var(--ease-out);
	}
	.set-previous:hover {
		background: var(--bg-hover);
		border-color: var(--clr-border-light);
	}
	.set-previous svg {
		width: 1rem;
		height: 1rem;
		flex-shrink: 0;
	}
	.set-previous-text {
		display: grid;
		min-width: 0;
	}
	.set-previous-url {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-sm);
		color: var(--text-primary);
	}

	/* General: rows with a switch, or a dropdown (.set-choice), on the right */
	.set-toggles {
		display: grid;
		border: 1px solid var(--clr-border);
		border-radius: 10px;
	}
	.set-toggle {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
		min-height: 3.25rem;
		padding: 0.625rem 0.875rem;
		font-size: var(--text-sm);
		color: var(--text-primary);
		cursor: pointer;
	}
	.set-toggle + .set-toggle {
		border-top: 1px solid var(--clr-border);
	}
	.set-toggle-off {
		cursor: default;
	}
	.set-toggle-off .set-toggle-text {
		opacity: 0.5;
	}
	.set-choice {
		cursor: default;
	}
	.set-choice .set-toggle-label {
		cursor: default;
	}
	.set-choice-select {
		width: 11rem;
		flex-shrink: 0;
	}
	/* General has many settings: closer together than the other tabs. */
	.set-compact {
		gap: 1rem;
	}
	.set-compact .set-group {
		gap: 0.35rem;
	}
	.set-compact .set-toggle {
		min-height: 2.75rem;
		padding-block: 0.5rem;
	}
	.set-toggle-text {
		display: grid;
		gap: 0.125rem;
		min-width: 0;
	}
	.set-toggle-label {
		display: flex;
		align-items: center;
		gap: 0.375rem;
	}
	/* A sub-option: an elbow arrow, the text kept in line with the rest. */
	.set-toggle-sub {
		width: 0.875rem;
		height: 0.875rem;
		flex-shrink: 0;
		color: var(--text-faint);
	}
	.set-switch {
		appearance: none;
		position: relative;
		flex-shrink: 0;
		box-sizing: border-box;
		width: 36px;
		height: 20px;
		margin: 0;
		padding: 0;
		border: 0;
		border-radius: 999px;
		corner-shape: round;
		background: var(--clr-border-light);
		cursor: inherit;
		transition: background-color var(--dur-short) var(--ease-out);
	}
	.set-switch::after {
		content: '';
		position: absolute;
		top: 50%;
		left: 2px;
		width: 16px;
		height: 16px;
		border-radius: 999px;
		corner-shape: round;
		background: #fff;
		box-shadow: 0 1px 2px rgb(0 0 0 / 0.25);
		transform: translateY(-50%);
		transition:
			transform var(--dur-short) var(--ease-out),
			background-color var(--dur-short) var(--ease-out);
	}
	.set-switch:checked {
		background: var(--color-brand);
	}
	/* The knob takes the text colour that sits on the brand, so it stands out on
	   every theme: in dark mode the brand is near-white and a white knob vanished. */
	.set-switch:checked::after {
		background: var(--color-brand-text);
		transform: translate(16px, -50%);
	}
	.set-switch:disabled {
		opacity: 0.45;
	}
	/* No ring around a switch: its knob already shows where it is (layout.css). */
	.set-switch:focus-visible {
		outline: none;
	}

	/* Theme */
	.set-segment {
		display: inline-flex;
		justify-self: start;
		padding: 3px;
		border-radius: 10px;
		background: var(--bg-surface);
		border: 1px solid var(--clr-border);
	}
	.set-segment button {
		padding: 0.35rem 1rem;
		border-radius: 7px;
		font-size: var(--text-sm);
		color: var(--text-secondary);
	}
	.set-segment button[aria-checked='true'] {
		background: var(--bg-card);
		color: var(--text-primary);
		font-weight: 500;
		box-shadow: var(--shadow-sm);
	}
	.set-accents {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.set-accent {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0.45rem 0.85rem 0.45rem 0.55rem;
		border-radius: 10px;
		border: 1px solid var(--clr-border);
		font-size: var(--text-sm);
		color: var(--text-secondary);
	}
	.set-accent[aria-checked='true'] {
		border-color: var(--color-brand);
		color: var(--text-primary);
		box-shadow: 0 0 0 1px var(--color-brand);
	}
	.set-accent-dot {
		width: 1rem;
		height: 1rem;
		border-radius: 999px;
		corner-shape: round;
	}

	/* AI: the MCP address, a new token, and the list of tokens */
	.set-copy-row {
		display: flex;
		gap: 0.5rem;
	}
	.set-copy-row .input {
		flex: 1;
		min-width: 0;
	}
	.set-code {
		margin: 0;
		padding: 0.6rem 0.75rem;
		border-radius: 8px;
		background: var(--bg-card);
		border: 1px solid var(--clr-border);
		font-family: var(--font-outlier);
		font-size: var(--text-xs);
		color: var(--text-primary);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.set-expiry {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
	}
	.set-expiry-day {
		width: 11rem;
	}
	.set-token {
		flex-wrap: wrap;
		cursor: default;
	}
	.set-token-edit {
		flex-basis: 100%;
		display: grid;
		gap: 0.6rem;
		padding-top: 0.25rem;
	}
	.set-badge {
		padding: 0 0.45rem;
		border-radius: 999px;
		corner-shape: round;
		border: 1px solid var(--clr-border);
		font-size: var(--text-xs);
		font-weight: 400;
		color: var(--text-secondary);
	}
	.set-expired {
		color: var(--color-warning);
	}

	/* Phones: a full-screen page. It first lists the sections; tapping one opens
	   it as its own page with a back arrow, and only that page scrolls. */
	@media (max-width: 720px) {
		.set-panel {
			position: fixed;
			inset: 0;
			flex-direction: column;
			width: 100%;
			height: 100dvh;
			padding: env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left);
			border: 0;
			border-radius: 0;
			box-shadow: none;
		}
		.set-panel:not(.set-open) .set-body,
		.set-panel.set-open .set-nav {
			display: none;
		}
		.set-phone-only {
			display: inline-flex;
		}
		.set-nav {
			flex: 1;
			width: auto;
			overflow-y: auto;
			padding: 0.75rem 0.5rem;
			border-right: 0;
			background: var(--bg-card);
		}
		.set-nav-head {
			padding: 0 0.25rem 0.5rem 0.4rem;
		}
		.set-nav-title {
			margin: 0;
		}
		.set-nav-item {
			gap: 0.85rem;
			padding: 0.85rem 0.75rem;
			font-size: var(--text-md);
			color: var(--text-primary);
		}
		.set-nav-item + .set-nav-item {
			border-top: 1px solid var(--clr-border);
			border-radius: 0;
		}
		/* A list here, not a selection: no highlight on the last section opened. */
		.set-nav-item[aria-current='page'] {
			background: none;
			color: var(--text-primary);
			font-weight: 400;
		}
		.set-nav-item svg {
			width: 1.25rem;
			height: 1.25rem;
			color: var(--text-secondary);
		}
		.set-nav-chevron {
			display: block;
		}
		.set-nav-item .set-nav-chevron {
			width: 1rem;
			height: 1rem;
			color: var(--text-faint);
		}
		.set-pair {
			grid-template-columns: 1fr;
		}
		.set-head {
			gap: 0.25rem;
			padding-inline: 1rem;
		}
		.set-scroll {
			padding-inline: 1rem;
		}
		.set-choice-select {
			width: 9.5rem;
		}
	}
</style>
