/**
 * Smart input for tasks. parseQuickAdd reads one line such as
 * "Pay rent every month p1 #Home !1h" into a task: the date, time, reminder,
 * priority, recurrence and place it names, and the title left once those are
 * taken out. Dates are the user's local calendar dates (`YYYY-MM-DD`), times
 * local `HH:MM`; only a reminder is an instant (ISO, UTC).
 */
import * as chrono from 'chrono-node';
import type { Task, TaskSection, TaskPriority, TaskProject } from '$lib/api';
import { blankLinks } from '$lib/links';
import { clockOptions, datePrefs, daysIntoWeek } from '$lib/datePrefs.svelte';

export type TokenKind = 'date' | 'priority' | 'project' | 'section' | 'recurrence' | 'reminder' | 'duration';

/** A piece of the input that was read as something other than the title; [start, end) in the text. */
export interface ParsedToken {
	kind: TokenKind;
	start: number;
	end: number;
	text: string;
	/** `#Name` or `/Name` that matches no project or section, or a `!` with no due date to remind at. */
	unknown?: boolean;
}

export interface QuickAdd {
	title: string;
	due_date: string | null;
	due_time: string | null;
	/** How long it takes, from "for 45m" / "for 1h30m"; null with a duration token is "no duration" / "for 0m". */
	duration_minutes: number | null;
	remind_at: string | null;
	priority: TaskPriority | null;
	recurrence: string | null;
	project_id: string | null;
	section_id: string | null;
	tokens: ParsedToken[];
}

// ── Local dates ─────────────────────────────────────────────────────────────

const pad = (n: number) => String(n).padStart(2, '0');

/** `YYYY-MM-DD` of a Date in local time. */
export function ymd(d: Date): string {
	return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Local midnight of a `YYYY-MM-DD`. */
export function fromYmd(s: string): Date {
	const [y, m, d] = s.split('-').map(Number);
	return new Date(y, m - 1, d);
}

export function addDays(s: string, days: number): string {
	const d = fromYmd(s);
	d.setDate(d.getDate() + days);
	return ymd(d);
}

/** Whole days from a to b (b - a); DST-safe. */
export function daysBetween(a: string, b: string): number {
	const [ya, ma, da] = a.split('-').map(Number);
	const [yb, mb, db] = b.split('-').map(Number);
	return Math.round((Date.UTC(yb, mb - 1, db) - Date.UTC(ya, ma - 1, da)) / 86_400_000);
}

/** The time a date with no time counts from: its reminder, and "30m before" it. */
export const DATE_ONLY_TIME = '10:00';

/** The instant a local date and time stand for, as ISO (UTC); a date alone is at 10:00. */
export function localInstant(date: string, time: string | null): string {
	const d = fromYmd(date);
	const [h, m] = (time ?? DATE_ONLY_TIME).split(':').map(Number);
	d.setHours(h, m, 0, 0);
	return d.toISOString();
}

// ── Recurrence ──────────────────────────────────────────────────────────────

const WEEKDAYS = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];
const DAY_WORD = '(?:mon|tue|tues|wed|thu|thur|thurs|fri|sat|sun)(?:day)?|tuesday|wednesday|thursday|saturday';
/** Between the two ends of a day range: "tue-thu", "tue – thu", "tue to thu". */
const RANGE_SEP = String.raw`\s*[-–]\s*|\s+to\s+`;
/** One day, or a range of them. */
const DAY_ITEM = `(?:${DAY_WORD})(?:(?:${RANGE_SEP})(?:${DAY_WORD}))?`;
const RECURRENCE_RE = new RegExp(
	String.raw`\bev(?:ery)?\s+(?:` +
		String.raw`(other\s+(?:day|week|month|year))` +
		String.raw`|(\d+)\s+(days?|weeks?|months?|years?)` +
		String.raw`|(weekday|workday|day|week|month|year)` +
		String.raw`|(${DAY_ITEM}(?:\s*(?:,|and|&)\s*${DAY_ITEM})*)` +
		String.raw`)\b`,
	'i',
);

function weekdayName(word: string): string {
	const w = word.toLowerCase().slice(0, 3);
	return WEEKDAYS.find((d) => d.startsWith(w))!;
}

/** The normalised phrase for a recurrence match, e.g. "every monday, thursday". */
function normaliseMatch(m: RegExpExecArray): string {
	const [, other, n, unit, simple, days] = m;
	if (other) {
		const u = other.split(/\s+/)[1].toLowerCase();
		return u === 'day' ? 'every 2 days' : `every 2 ${u}s`;
	}
	if (n) {
		const count = Number(n);
		const u = unit.toLowerCase().replace(/s$/, '');
		return count === 1 ? `every ${u}` : `every ${count} ${u}s`;
	}
	if (simple) return `every ${simple.toLowerCase() === 'workday' ? 'weekday' : simple.toLowerCase()}`;
	const names = days
		.split(/\s*(?:,|and|&)\s*/i)
		.filter(Boolean)
		.flatMap((item) => {
			const [from, to] = item.split(new RegExp(RANGE_SEP, 'i')).map(weekdayName);
			if (!to) return [from];
			// "fri-mon" wraps past the weekend: fri, sat, sun, mon.
			const start = WEEKDAYS.indexOf(from);
			const span = (WEEKDAYS.indexOf(to) - start + 7) % 7;
			return Array.from({ length: span + 1 }, (_, i) => WEEKDAYS[(start + i) % 7]);
		});
	const unique = WEEKDAYS.filter((d) => names.includes(d));
	if (unique.join() === WEEKDAYS.slice(1, 6).join()) return 'every weekday';
	return `every ${unique.join(', ')}`;
}

/** "every mon and thu" → "every monday, thursday"; null when it isn't a recurrence. */
export function normalizeRecurrence(text: string): string | null {
	const t = text.trim().replace(/\s+/g, ' ');
	if (!t) return null;
	const phrase = /^ev(?:ery)?\b/i.test(t) ? t : `every ${t}`;
	const m = RECURRENCE_RE.exec(phrase);
	return m && m.index === 0 && m[0].length === phrase.length ? normaliseMatch(m) : null;
}

interface Rule {
	unit: 'day' | 'weekday' | 'week' | 'month' | 'year' | 'days-of-week';
	every: number;
	days: number[];
}

function rule(recurrence: string): Rule | null {
	const r = recurrence.toLowerCase().replace(/^every\s+/, '').trim();
	if (r === 'weekday') return { unit: 'weekday', every: 1, days: [] };
	const n = /^(\d+)\s+(day|week|month|year)s$/.exec(r);
	if (n) return { unit: n[2] as Rule['unit'], every: Number(n[1]), days: [] };
	if (['day', 'week', 'month', 'year'].includes(r)) return { unit: r as Rule['unit'], every: 1, days: [] };
	const days = r.split(/\s*,\s*/).map((d) => WEEKDAYS.indexOf(d));
	if (days.length && days.every((d) => d >= 0)) return { unit: 'days-of-week', every: 1, days };
	return null;
}

/** The first date on or after `from` the rule falls on. */
function firstOn(r: Rule, from: string): string {
	if (r.unit === 'weekday') {
		let d = from;
		while ([0, 6].includes(fromYmd(d).getDay())) d = addDays(d, 1);
		return d;
	}
	if (r.unit === 'days-of-week') {
		let d = from;
		while (!r.days.includes(fromYmd(d).getDay())) d = addDays(d, 1);
		return d;
	}
	return from;
}

/** The first date on or after `from` (default today) a recurrence falls on; null when it isn't understood. */
export function firstOccurrence(recurrence: string, from = ymd(new Date())): string | null {
	const r = rule(recurrence);
	return r ? firstOn(r, from) : null;
}

// ── Quick add ───────────────────────────────────────────────────────────────

const PRIORITY_RE = /(^|\s)(p[1-4])(?=\s|$)/gi;
// "for 45m", "for 1h", "for 1h30m", "for 1.5 hours", "for 90 min"
const DURATION_RE = /(^|\s)(for\s+(?:\d+(?:\.\d+)?\s*(?:h|hrs?|hours?)(?:\s*\d+\s*(?:m|mins?|minutes?))?|\d+\s*(?:m|mins?|minutes?)))(?=\s|$|[.,;])/gi;
// "no duration", "for 0m": takes the duration off.
const NO_DURATION_RE = /(^|\s)(no\s+duration|for\s+0+\s*(?:m|mins?|minutes?|h|hrs?|hours?))(?=\s|$|[.,;])/i;
const RELATIVE_REMINDER_RE = /(^|\s)(!(\d+)\s*(m|min|mins|h|hr|hrs|d)\b)/gi;

/** Minutes in "for 1h30m", "1.5 hours", "90 min"; null when there are none. */
export function parseDuration(text: string): number | null {
	const h = /(\d+(?:\.\d+)?)\s*h/i.exec(text);
	const m = /(\d+)\s*m/i.exec(h ? text.slice(h.index + h[0].length) : text);
	const total = Math.round((h ? Number(h[1]) * 60 : 0) + (m ? Number(m[1]) : 0));
	return total > 0 && total <= 10080 ? total : null;
}

/** "45m", "1h", "1h 30m". */
export function formatDuration(minutes: number): string {
	const h = Math.floor(minutes / 60);
	const m = minutes % 60;
	return h ? (m ? `${h}h ${m}m` : `${h}h`) : `${m}m`;
}

/** "HH:MM" plus some minutes, wrapping past midnight. */
export function addMinutes(time: string, minutes: number): string {
	const [h, m] = time.split(':').map(Number);
	const t = (((h * 60 + m + minutes) % 1440) + 1440) % 1440;
	return `${pad(Math.floor(t / 60))}:${pad(t % 60)}`;
}

/** The longest name in `names` the text starts with, ended by a space or the end. */
function longestName<T extends { name: string }>(text: string, items: T[]): T | null {
	const lower = text.toLowerCase();
	let best: T | null = null;
	for (const item of items) {
		const name = item.name.toLowerCase();
		if (!lower.startsWith(name)) continue;
		const after = text[name.length];
		if (after !== undefined && !/\s/.test(after)) continue;
		if (!best || name.length > best.name.length) best = item;
	}
	return best;
}

function overlaps(tokens: ParsedToken[], start: number, end: number): boolean {
	return tokens.some((t) => start < t.end && end > t.start);
}

/** The text with the token ranges blanked out, so offsets stay the same. */
function mask(text: string, tokens: ParsedToken[]): string {
	const chars = text.split(''); // UTF-16 units, as the offsets are, so an emoji doesn't shift them.
	for (const t of tokens) for (let i = t.start; i < t.end; i++) chars[i] = ' ';
	return chars.join('');
}

// "12/11" is read the way Settings → General → Date format says: day first or month first.
function dateParser(base: chrono.Chrono): chrono.Chrono {
	const dates = base.clone();

	// Short forms: "tod" (today), "tom" / "tmr" / "tmrw" (tomorrow).
	dates.parsers.push({
		pattern: () => /\b(tod|tom|tmrw?)\b/i,
		extract: (ctx, m) => {
			const d = new Date(ctx.refDate);
			if (m[1].toLowerCase() !== 'tod') d.setDate(d.getDate() + 1);
			const c = ctx.createParsingComponents();
			c.assign('day', d.getDate());
			c.assign('month', d.getMonth() + 1);
			c.assign('year', d.getFullYear());
			return c;
		},
	});

	// "10p", "9:30a": a time with a one-letter meridiem.
	dates.parsers.push({
		pattern: () => /\b(1[0-2]|0?[1-9])(?::([0-5]\d))?\s?([ap])\b/i,
		extract: (ctx, m) => {
			const pm = m[3].toLowerCase() === 'p';
			const hour = (Number(m[1]) % 12) + (pm ? 12 : 0);
			const c = ctx.createParsingComponents();
			c.assign('hour', hour);
			c.assign('minute', Number(m[2] ?? 0));
			c.assign('meridiem', pm ? 1 : 0);
			return c;
		},
	});

	return dates;
}

const DAY_FIRST = dateParser(chrono.en.GB);
const MONTH_FIRST = dateParser(chrono.casual);
const datesNow = () => (datePrefs.dateFormat === 'dmy' ? DAY_FIRST : MONTH_FIRST);

/** "next week", "weekend", "this weekend", "next weekend": the days set in Settings → General. */
const WEEK_WORD_RE = /(^|\s)((?:next\s+week(?!end))|(?:(?:this|next)\s+)?weekend)(?=\s|$|[.,;])/i;

/** The date a "next week" / "weekend" phrase stands for, from `today`. */
function weekWordDate(phrase: string, today: string): string {
	const p = phrase.toLowerCase().replace(/\s+/g, ' ');
	const weekday = fromYmd(today).getDay();
	if (p === 'next week') {
		// The chosen day in the week after this one.
		const nextWeekStart = addDays(today, 7 - daysIntoWeek(weekday));
		return addDays(nextWeekStart, daysIntoWeek(datePrefs.nextWeek));
	}
	// The coming weekend day (today if it is that day); "next weekend" is the one after.
	const ahead = (datePrefs.weekend - weekday + 7) % 7;
	return addDays(today, ahead + (p.startsWith('next') ? 7 : 0));
}

/** A bare "a"/"an"/"the" and a time unit, with no "in", "ago" or number. */
const ARTICLE_UNIT_RE = /^(?:a|an|the)\s+[a-z]+\.?$/i;

/** "no date", "no due date": takes the date and time off. */
const NO_DATE_RE = /(^|\s)(no\s+(?:due\s+)?date)(?=\s|$|[.,;])/i;

const timeOf = (d: Date) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;

/**
 * The next day `time` ("HH:MM") comes round: today while it is still ahead (or
 * this minute), else tomorrow. For a time given to a task that is past or has no date.
 */
export function nextDayFor(time: string, now = new Date()): string {
	const today = ymd(now);
	return time >= timeOf(now) ? today : addDays(today, 1);
}

function hasDay(c: chrono.ParsedComponents): boolean {
	return c.isCertain('day') || c.isCertain('weekday');
}

/**
 * Reads a quick-add line. `#Name` picks a project or a section and `/Section` a
 * section, for where the task goes, and `#Project / Section` both (names may have
 * spaces; the longest match wins, and a project wins a tie), `p1`–`p4` the priority,
 * `every …` a recurrence, `!5pm` or `!tomorrow 9am` a reminder at that time,
 * `!30m` / `!1h` / `!1d` a reminder that long before the due time (or from now
 * when there is no due date), a lone `!` a reminder at the due time, and any
 * other date phrase chrono understands the due date and time. `contextProjectId`
 * is where a section is looked for first when no project is named. `contextDate`
 * is the day a time alone ("5pm") falls on, e.g. the Upcoming group or calendar
 * day being added to; without one a time alone is today (or tomorrow once it has
 * passed). With no date in the line, a lone `!` reminds at `contextDate` and
 * `contextTime` (10:00 without a time, as `localInstant` counts it).
 * When the line names more than one date, the last one typed is the due date;
 * the earlier ones stay in the title as words.
 */
export function parseQuickAdd(
	line: string,
	projects: TaskProject[],
	sections: TaskSection[],
	now = new Date(),
	contextProjectId: string | null = null,
	contextDate: string | null = null,
	contextTime: string | null = null,
): QuickAdd {
	// A link is left as it is: its label and address aren't dates or places.
	const text = blankLinks(line);
	const tokens: ParsedToken[] = [];
	const out: QuickAdd = {
		title: '', due_date: null, due_time: null, duration_minutes: null, remind_at: null, priority: null,
		recurrence: null, project_id: null, section_id: null, tokens,
	};
	const add = (kind: TokenKind, start: number, end: number, unknown = false) =>
		tokens.push({ kind, start, end, text: text.slice(start, end), ...(unknown ? { unknown } : {}) });

	// Projects first, then sections, so the order of the tokens doesn't matter.
	const places: { at: number; gap: number; rest: string; hash: boolean; project: TaskProject | null }[] = [];
	for (const m of text.matchAll(/(^|\s)#(?=\S)/g)) {
		const at = m.index! + m[1].length;
		const rest = text.slice(at + 1);
		const project = longestName(rest, projects);
		const section = longestName(rest, sections);
		// #Name is whichever name is longer; a project wins a tie.
		if (!project || (section && section.name.length > project.name.length)) {
			places.push({ at, gap: 0, rest, hash: true, project });
		} else if (out.project_id === null) {
			out.project_id = project.id;
			add('project', at, at + 1 + project.name.length);
		}
	}
	// "#Work / Backend" is read like "#Work /Backend"; anywhere else a spaced slash is just a slash.
	for (const m of text.matchAll(/(^|\s)\/(\s?)(?=\p{L})/gu)) {
		const at = m.index! + m[1].length;
		if (m[2] && !tokens.some((t) => t.kind === 'project' && !t.unknown && t.end <= at && !text.slice(t.end, at).trim())) continue;
		places.push({ at, gap: m[2].length, rest: text.slice(at + 1 + m[2].length), hash: false, project: null });
	}
	places.sort((a, b) => a.at - b.at);

	let unknownSection: { start: number; end: number } | null = null;
	for (const { at, gap, rest, hash, project } of places) {
		// In the named or current project first; everywhere only when no project is named.
		const inProject = out.project_id ?? contextProjectId;
		const pool = inProject !== null ? sections.filter((c) => c.project_id === inProject) : sections;
		const section = longestName(rest, pool) ?? (out.project_id === null ? longestName(rest, sections) : null);
		const end = at + 1 + gap + rest.split(/\s/)[0].length;
		if (section) {
			if (out.section_id !== null) continue;
			out.section_id = section.id;
			out.project_id ??= section.project_id;
			add('section', at, at + 1 + gap + section.name.length);
		} else if (hash) {
			if (!project) add('project', at, end, true);
		} else if (!unknownSection) {
			unknownSection = { start: at, end };
		}
	}
	if (unknownSection) add('section', unknownSection.start, unknownSection.end, true);

	// p1–p4
	for (const m of text.matchAll(PRIORITY_RE)) {
		const start = m.index! + m[1].length;
		if (overlaps(tokens, start, start + 2)) continue;
		out.priority = Number(m[2][1]) as TaskPriority;
		add('priority', start, start + 2);
	}

	// Settings → General → Smart date recognition off: dates, times and repeats stay in the title.
	const smart = datePrefs.smartDates;

	// every …
	const rec = smart ? RECURRENCE_RE.exec(mask(text, tokens)) : null;
	if (rec) {
		out.recurrence = normaliseMatch(rec);
		add('recurrence', rec.index, rec.index + rec[0].length);
	}

	// for 45m, for 1h30m: how long it takes
	for (const m of text.matchAll(DURATION_RE)) {
		const start = m.index! + m[1].length;
		if (overlaps(tokens, start, start + m[2].length)) continue;
		const minutes = parseDuration(m[2]);
		if (!minutes) continue;
		out.duration_minutes = minutes;
		add('duration', start, start + m[2].length);
		break;
	}
	if (out.duration_minutes === null) {
		const none = NO_DURATION_RE.exec(mask(text, tokens));
		if (none) {
			const start = none.index + none[1].length;
			add('duration', start, start + none[2].length);
		}
	}

	// !30m, !1h: before the due time
	let reminderOffset: number | null = null;
	for (const m of text.matchAll(RELATIVE_REMINDER_RE)) {
		const start = m.index! + m[1].length;
		if (overlaps(tokens, start, start + m[2].length)) continue;
		const unit = m[4].toLowerCase()[0];
		reminderOffset = Number(m[3]) * (unit === 'm' ? 60_000 : unit === 'h' ? 3_600_000 : 86_400_000);
		add('reminder', start, start + m[2].length);
		break;
	}

	// !5pm, !tomorrow 9am: a reminder at that time
	let reminderAt: chrono.ParsedComponents | null = null;
	if (reminderOffset === null) {
		for (const m of text.matchAll(/(^|\s)!(?=\S)/g)) {
			const at = m.index! + m[1].length;
			if (overlaps(tokens, at, at + 1)) continue;
			const tail = mask(text, tokens).slice(at + 1);
			const [hit] = datesNow().parse(tail, now, { forwardDate: true });
			if (hit && hit.index === 0) {
				reminderAt = hit.start;
				add('reminder', at, at + 1 + hit.text.length);
				break;
			}
		}
	}

	// A lone !: a reminder at the due time, worked out once the date is read.
	let atDue: ParsedToken | null = null;
	if (reminderOffset === null && !reminderAt) {
		for (const m of text.matchAll(/(^|\s)!(?=\s|$)/g)) {
			const at = m.index! + m[1].length;
			if (overlaps(tokens, at, at + 1)) continue;
			add('reminder', at, at + 1);
			atDue = tokens[tokens.length - 1];
			break;
		}
	}

	// "no date" clears the date and its time; any other date or time in the line is then left alone.
	const noDate = smart ? NO_DATE_RE.exec(mask(text, tokens)) : null;
	if (noDate) {
		const start = noDate.index + noDate[1].length;
		add('date', start, start + noDate[2].length);
	}

	// "next week", "weekend": the days chosen in Settings; a time with them is read below.
	const weekWord = smart && !noDate ? WEEK_WORD_RE.exec(mask(text, tokens)) : null;
	if (weekWord) {
		const start = weekWord.index + weekWord[1].length;
		out.due_date = weekWordDate(weekWord[2], ymd(now));
		add('date', start, start + weekWord[2].length);
	}

	// Any other date phrase is the due date. With more than one, the last typed wins:
	// "issue from today 10am, now nov 16 6p" is due nov 16 at 18:00.
	const hits = noDate || !smart ? [] : datesNow().parse(mask(text, tokens), now, { forwardDate: true })
		// A lone month name ("may", "march") is far more often a word of the title.
		.filter((h) => hasDay(h.start) || h.start.isCertain('hour') || h.start.isCertain('year'))
		// chrono reads "the s", "a min", "the day" as that long from now; in a title they are words.
		.filter((h) => !ARTICLE_UNIT_RE.test(h.text));
	// A day, or a month and year ("nov 2027"); anything else is a time alone.
	const dated = (c: chrono.ParsedComponents) => hasDay(c) || c.isCertain('month') || c.isCertain('year');
	let dateAt = -1;
	hits.forEach((h, i) => { if (dated(h.start)) dateAt = i; });
	// A "next week" / "weekend" after the last date beats it.
	if (dateAt >= 0 && weekWord && weekWord.index > hits[dateAt].index) dateAt = -1;
	if (dateAt >= 0 && weekWord) tokens.splice(tokens.findIndex((t) => t.kind === 'date' && t.start === weekWord.index + weekWord[1].length), 1);
	let timeOnly = false;
	// "9:30am to 10:30am", "9-10am": the end of the range is the duration, unless "for …" gave one.
	const rangeDuration = (hit: chrono.ParsedResult) => {
		if (!hit.end?.isCertain('hour') || out.duration_minutes !== null) return;
		if (tokens.some((t) => t.kind === 'duration')) return; // "no duration"
		const minutes = Math.round((hit.end.date().getTime() - hit.start.date().getTime()) / 60_000);
		const span = ((minutes % 1440) + 1440) % 1440; // "11pm to 1am" runs past midnight
		if (span > 0) out.duration_minutes = span;
	};
	if (dateAt >= 0) {
		const hit = hits[dateAt];
		const date = hit.start.date();
		out.due_date = ymd(date);
		out.due_time = hit.start.isCertain('hour') ? timeOf(date) : null;
		if (out.due_time) rangeDuration(hit);
		add('date', hit.index, hit.index + hit.text.length);
	}
	if (out.due_time === null) {
		// The time for that date: the last time alone after it, else one between it and
		// the date before it ("5pm tomorrow"); with no date, the last time alone.
		let from = -1;
		for (let i = 0; i < dateAt; i++) if (dated(hits[i].start)) from = i;
		let pick = -1;
		for (let i = from + 1; i < hits.length; i++) {
			if (i === dateAt || dated(hits[i].start) || !hits[i].start.isCertain('hour')) continue;
			pick = i;
		}
		if (pick >= 0) {
			const hit = hits[pick];
			const date = hit.start.date();
			if (out.due_date === null) {
				// A time alone lands on the day being added to, when there is one.
				out.due_date = contextDate ?? ymd(date);
				timeOnly = true;
			}
			out.due_time = timeOf(date);
			rangeDuration(hit);
			add('date', hit.index, hit.index + hit.text.length);
		}
	}

	// A recurrence starts on its first day unless a date says otherwise.
	if (out.recurrence) {
		const r = rule(out.recurrence)!;
		if (out.due_date === null || timeOnly) out.due_date = firstOn(r, contextDate ?? ymd(now));
	}

	if (reminderOffset !== null) {
		// Before the line's due time, else the edited task's (contextTime); from now with neither.
		const due = out.due_date
			? localInstant(out.due_date, out.due_time)
			: !noDate && contextDate && contextTime ? localInstant(contextDate, contextTime) : null;
		out.remind_at = due
			? new Date(new Date(due).getTime() - reminderOffset).toISOString()
			: new Date(now.getTime() + reminderOffset).toISOString();
	} else if (reminderAt) {
		// "!9am" with a due date reminds on that day.
		const at = reminderAt.date();
		out.remind_at = !hasDay(reminderAt) && out.due_date
			? localInstant(out.due_date, timeOf(at))
			: at.toISOString();
	} else if (atDue) {
		// The line's date, else the task's or the day being added to; "no date" leaves none.
		const date = out.due_date ?? (noDate ? null : contextDate);
		if (date) out.remind_at = localInstant(date, out.due_date ? out.due_time : contextTime);
		else atDue.unknown = true;
	}

	tokens.sort((a, b) => a.start - b.start);
	out.title = mask(line, tokens.filter((t) => !t.unknown)).replace(/\s+/g, ' ').trim();
	return out;
}

/** One line of a pasted list. `minutes` comes from a trailing " · 17:52" or " · 1:39:43". */
export interface PastedLine {
	text: string;
	minutes: number | null;
}

const LIST_MARK_RE = /^\s*(?:[-*+•]\s+|\d+[.)]\s+)?(?:\[[ xX]\]\s+)?/;
const CLOCK_TAIL_RE = /\s+·\s+(?:(\d+):)?(\d{1,2}):(\d{2})\s*$/;

/** The items of pasted text, one per line, without list marks. Blank lines and "## headings" are skipped. */
export function pastedLines(text: string): PastedLine[] {
	const lines: PastedLine[] = [];
	for (const raw of text.split(/\r?\n/)) {
		if (!raw.trim() || /^\s*#{1,6}\s/.test(raw)) continue;
		const item = raw.replace(LIST_MARK_RE, '');
		const clock = CLOCK_TAIL_RE.exec(item);
		const seconds = clock ? Number(clock[1] ?? 0) * 3600 + Number(clock[2]) * 60 + Number(clock[3]) : 0;
		const minutes = Math.max(1, Math.round(seconds / 60));
		lines.push({
			text: (clock ? item.slice(0, clock.index) : item).trim(),
			minutes: clock && minutes <= 10080 ? minutes : null,
		});
	}
	return lines.filter((l) => l.text);
}

/**
 * Reads an edited title the way the quick add reads a new line, but only for what
 * was typed into it: a date, priority or place already in the saved `original` title
 * stays plain text, so fixing a typo in "Meeting on Friday" doesn't move its date.
 * The title is the edited text with only the newly read parts taken out.
 */
export function parseEdit(
	text: string,
	original: string,
	projects: TaskProject[],
	sections: TaskSection[],
	now = new Date(),
	contextProjectId: string | null = null,
	contextDate: string | null = null,
	contextTime: string | null = null,
): QuickAdd {
	const parse = (t: string) => parseQuickAdd(t, projects, sections, now, contextProjectId, contextDate, contextTime);
	const key = (t: ParsedToken) => `${t.kind}:${t.text.toLowerCase()}`;
	const before = new Set(parse(original).tokens.map(key));
	const all = parse(text);
	const old = all.tokens.filter((t) => before.has(key(t)));
	const out = old.length ? parse(mask(text, old)) : all;
	for (const t of out.tokens) t.text = text.slice(t.start, t.end);
	out.title = mask(text, out.tokens.filter((t) => !t.unknown)).replace(/\s+/g, ' ').trim();
	return out;
}

// ── Labels ──────────────────────────────────────────────────────────────────

export interface DueLabel {
	label: string;
	overdue: boolean;
	/** Started and its duration hasn't run out yet. Never also overdue. */
	inProgress: boolean;
	today: boolean;
	tomorrow: boolean;
	/** Two to six days away: the dates labelled with a weekday. */
	thisWeek: boolean;
}

/** "17:00" or "5:00 PM", as Settings → General → Time format says. */
export function formatTime(time: string): string {
	const [h, m] = time.split(':').map(Number);
	const d = new Date();
	d.setHours(h, m, 0, 0);
	return d.toLocaleTimeString(undefined, clockOptions());
}

/** "5:00 pm", or "5:00 pm – 5:45 pm" with a duration. */
export function timeRange(time: string, duration?: number | null): string {
	return duration ? `${formatTime(time)} – ${formatTime(addMinutes(time, duration))}` : formatTime(time);
}

/** "Today", "Tomorrow", "Yesterday", "Fri" (within a week), "3 Nov", "3 Nov 2027". */
export function dayLabel(date: string, now = new Date()): string {
	const diff = daysBetween(ymd(now), date);
	if (diff === 0) return 'Today';
	if (diff === 1) return 'Tomorrow';
	if (diff === -1) return 'Yesterday';
	const d = fromYmd(date);
	if (diff > 1 && diff < 7) return d.toLocaleDateString(undefined, { weekday: 'short' });
	const sameYear = d.getFullYear() === now.getFullYear();
	return d.toLocaleDateString(undefined, { day: 'numeric', month: 'short', ...(sameYear ? {} : { year: 'numeric' }) });
}

/**
 * A picked date with its day spelled out, for where a date was just chosen or typed:
 * "Tomorrow, 23 Nov", "Sat 28 Nov", "Mon 4 Jan 2027".
 */
export function pickedDayLabel(date: string, now = new Date()): string {
	const diff = daysBetween(ymd(now), date);
	const d = fromYmd(date);
	if (diff >= -1 && diff <= 1) {
		return `${dayLabel(date, now)}, ${d.toLocaleDateString(undefined, { day: 'numeric', month: 'short' })}`;
	}
	const sameYear = d.getFullYear() === now.getFullYear();
	return d
		.toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', ...(sameYear ? {} : { year: 'numeric' }) })
		.replace(/,/g, '');
}

/** "Thu 5 Nov", in the order the user's locale writes it. */
export function shortDate(date: string): string {
	return fromYmd(date).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short' }).replace(/,/g, '');
}

/** A section heading for today: "Today · Thu 5 Nov". */
export function todayHeading(today: string): string {
	return `Today · ${shortDate(today)}`;
}

/** Whether `now` falls between a task's start and the end of its duration, which may be past midnight. */
function isInProgress(date: string, time: string | null, duration: number | null | undefined, now: Date): boolean {
	if (!time || !duration) return false;
	const [h, m] = time.split(':').map(Number);
	const start = fromYmd(date);
	start.setHours(h, m, 0, 0);
	const end = fromYmd(date);
	end.setHours(h, m + duration, 0, 0);
	return start <= now && now < end;
}

/** The due label of a task, with its time, and whether it is overdue or in progress; null when it has no date. */
export function describeDue(task: Pick<Task, 'due_date' | 'due_time'> & { duration_minutes?: number | null }, now = new Date()): DueLabel | null {
	if (!task.due_date) return null;
	const today = ymd(now);
	const inProgress = isInProgress(task.due_date, task.due_time, task.duration_minutes, now);
	const overdue = !inProgress && (task.due_date < today || (task.due_date === today && !!task.due_time && task.due_time < timeOf(now)));
	const label = dayLabel(task.due_date, now) + (task.due_time ? ` ${timeRange(task.due_time, task.duration_minutes)}` : '');
	const days = daysBetween(today, task.due_date);
	return { label, overdue, inProgress, today: days === 0, tomorrow: days === 1, thisWeek: days > 1 && days < 7 };
}
