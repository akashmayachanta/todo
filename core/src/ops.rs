//! The tasks rules, one function per API route. Each write runs on the
//! connection it is given; wrap a call in a transaction to make it atomic
//! (the server and the app both do).
//!
//! - A task with no project is in the Inbox.
//! - A subtask is one level deep and shares its parent's project and section.
//!   Its title shows at most 255 characters; a task's stored title at most 500.
//! - A time needs a date; clearing the date clears the time and the reminder
//!   (unless the same change sets a new reminder).
//! - Moving a section moves its tasks; moving a task moves its subtasks.
//! - A subtask can move to another task; it takes that task's project and section.
//! - Completing a task completes its open subtasks (they aren't logged).
//! - Ticking a task (complete_task) is decided here, not by the caller: a repeating
//!   task moves to its next date with its reminder, and a subtask's duration
//!   leaves its task's remaining total (reopen_task puts it back).
//! - Karma: a tick adds a completion, an untick deletes the task's latest one,
//!   and ticking one occurrence of a repeating task (completes_occurrence)
//!   adds one too.
//! - A delete is a tombstone, and cascades as tombstones: a project takes its
//!   sections and tasks, a task its subtasks; a deleted section's tasks stay
//!   in the project without a section.

use chrono::{Local, NaiveDate, Utc};
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row, ToSql};
use serde_json::Value;

use crate::model::*;
use crate::sync::{live_ids, tombstone, touch};
use crate::recurrence::next_occurrence;
use crate::reminder::{self, Due};
use crate::time::{ms_to_iso, now_iso};
use crate::{new_id, Ctx, Error, Result};

// ── Reading rows ─────────────────────────────────────────────────────────────

const PROJECT_COLS: &str = "id, name, color, position, created_at, updated_at, favorite, description";
const SECTION_COLS: &str = "id, project_id, name, position, created_at, updated_at, description";
const FILTER_COLS: &str = "id, name, color, criteria, fields, group_by, position, created_at, updated_at";
const TASK_COLS: &str = "t.id, t.project_id, t.section_id, t.parent_id, t.title, t.description, t.priority, \
    t.due_date, t.due_time, t.duration_minutes, t.location, t.remind_at, t.recurrence, t.position, \
    t.completed_at, t.created_at, t.updated_at";

fn project_row(r: &Row) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get(0)?,
        name: r.get(1)?,
        color: r.get(2)?,
        position: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: ms_to_iso(r.get(5)?),
        favorite: r.get::<_, Option<i64>>(6)?.unwrap_or(0) != 0,
        description: r.get(7)?,
    })
}

fn section_row(r: &Row) -> rusqlite::Result<Section> {
    Ok(Section {
        id: r.get(0)?,
        project_id: r.get(1)?,
        name: r.get(2)?,
        position: r.get(3)?,
        description: r.get(6)?,
        created_at: r.get(4)?,
        updated_at: ms_to_iso(r.get(5)?),
    })
}

/// A description as stored: trimmed, and NULL when blank.
fn description(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn json_col(text: String, fallback: Value) -> Value {
    serde_json::from_str(&text).unwrap_or(fallback)
}

fn filter_row(r: &Row) -> rusqlite::Result<Filter> {
    Ok(Filter {
        id: r.get(0)?,
        name: r.get(1)?,
        color: r.get(2)?,
        criteria: json_col(
            r.get(3)?,
            serde_json::json!({"projects": [], "sections": [], "priorities": [], "due": []}),
        ),
        fields: json_col(r.get(4)?, Value::Array(vec![])),
        group_by: r.get(5)?,
        position: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: ms_to_iso(r.get(8)?),
    })
}

fn task_row(r: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        project_id: r.get(1)?,
        section_id: r.get(2)?,
        parent_id: r.get(3)?,
        title: r.get(4)?,
        description: r.get(5)?,
        priority: r.get(6)?,
        due_date: r.get(7)?,
        due_time: r.get(8)?,
        duration_minutes: r.get(9)?,
        location: r.get(10)?,
        remind_at: r.get(11)?,
        recurrence: r.get(12)?,
        position: r.get(13)?,
        completed_at: r.get(14)?,
        created_at: r.get(15)?,
        updated_at: ms_to_iso(r.get(16)?),
    })
}

fn query<T>(
    conn: &Connection,
    sql: &str,
    args: &[&dyn ToSql],
    map: fn(&Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, map)?.collect::<rusqlite::Result<Vec<T>>>()?;
    Ok(rows)
}

/// One past the highest position among the live rows matching where, so a new row goes last.
fn next_position(conn: &Connection, table: &str, where_sql: &str, args: &[&dyn ToSql]) -> Result<i64> {
    Ok(conn.query_row(
        &format!("SELECT COALESCE(MAX(position), 0) + 1 FROM {table} WHERE deleted_at IS NULL AND ({where_sql})"),
        args,
        |r| r.get(0),
    )?)
}

/// Applies column changes to one row and stamps it.
fn set_columns(conn: &Connection, ctx: &Ctx, table: &str, id: &str, changes: Vec<(&str, SqlValue)>) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let sets: Vec<String> = changes.iter().enumerate().map(|(i, (c, _))| format!("{c} = ?{}", i + 1)).collect();
    let mut values: Vec<SqlValue> = changes.into_iter().map(|(_, v)| v).collect();
    values.push(SqlValue::Text(id.to_string()));
    conn.execute(
        &format!("UPDATE {table} SET {} WHERE id = ?{}", sets.join(", "), values.len()),
        params_from_iter(values),
    )?;
    touch(conn, ctx, table, id)
}

fn text(value: Option<String>) -> SqlValue {
    value.map(SqlValue::Text).unwrap_or(SqlValue::Null)
}

fn int(value: Option<i64>) -> SqlValue {
    value.map(SqlValue::Integer).unwrap_or(SqlValue::Null)
}

// ── Projects ─────────────────────────────────────────────────────────────────

pub fn list_projects(conn: &Connection) -> Result<Vec<Project>> {
    query(
        conn,
        &format!("SELECT {PROJECT_COLS} FROM task_projects WHERE deleted_at IS NULL ORDER BY position, id"),
        &[],
        project_row,
    )
}

pub fn get_project(conn: &Connection, id: &str) -> Result<Project> {
    conn.query_row(
        &format!("SELECT {PROJECT_COLS} FROM task_projects WHERE id = ?1 AND deleted_at IS NULL"),
        [id],
        project_row,
    )
    .optional()?
    .ok_or(Error::NotFound("Project not found"))
}

pub fn create_project(conn: &Connection, ctx: &Ctx, input: ProjectIn) -> Result<Project> {
    check_title("name", &input.name)?;
    let position = match input.position.flatten() {
        Some(p) if p != 0 => p,
        _ => next_position(conn, "task_projects", "1", &[])?,
    };
    let id = new_id();
    conn.execute(
        "INSERT INTO task_projects (id, name, color, position, created_at, favorite, description) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            input.name,
            input.color.flatten(),
            position,
            now_iso(),
            input.favorite.unwrap_or(false) as i64,
            description(input.description.flatten())
        ],
    )?;
    touch(conn, ctx, "task_projects", &id)?;
    get_project(conn, &id)
}

pub fn update_project(conn: &Connection, ctx: &Ctx, id: &str, input: ProjectIn) -> Result<Project> {
    get_project(conn, id)?;
    check_title("name", &input.name)?;
    let mut changes = vec![("name", SqlValue::Text(input.name))];
    if let Some(color) = input.color {
        changes.push(("color", text(color)));
    }
    if let Some(Some(position)) = input.position {
        changes.push(("position", SqlValue::Integer(position)));
    }
    if let Some(favorite) = input.favorite {
        changes.push(("favorite", SqlValue::Integer(favorite as i64)));
    }
    if let Some(desc) = input.description {
        changes.push(("description", text(description(desc))));
    }
    set_columns(conn, ctx, "task_projects", id, changes)?;
    get_project(conn, id)
}

/// Sets positions 1..n in the order given. Projects left out keep their
/// relative order after the listed ones; unknown ids are ignored.
pub fn reorder_projects(conn: &Connection, ctx: &Ctx, ids: &[String]) -> Result<Vec<Project>> {
    let mut rest = list_projects(conn)?;
    let mut ordered = Vec::with_capacity(rest.len());
    for id in ids {
        if let Some(i) = rest.iter().position(|p| &p.id == id) {
            ordered.push(rest.remove(i));
        }
    }
    ordered.append(&mut rest);
    for (i, project) in ordered.iter().enumerate() {
        let position = i as i64 + 1;
        if project.position != position {
            set_columns(conn, ctx, "task_projects", &project.id, vec![("position", SqlValue::Integer(position))])?;
        }
    }
    list_projects(conn)
}

/// Its sections and tasks go with it.
pub fn delete_project(conn: &Connection, ctx: &Ctx, id: &str) -> Result<()> {
    get_project(conn, id)?;
    tombstone(conn, ctx, "task_projects", id)?;
    for cat in live_ids(conn, "task_sections", "project_id = ?1", &[&id])? {
        tombstone(conn, ctx, "task_sections", &cat)?;
    }
    for task in live_ids(conn, "tasks", "project_id = ?1", &[&id])? {
        tombstone(conn, ctx, "tasks", &task)?;
    }
    Ok(())
}

// ── Sections ───────────────────────────────────────────────────────────────

pub fn list_sections(conn: &Connection, project_id: Option<&str>) -> Result<Vec<Section>> {
    match project_id {
        Some(p) => query(
            conn,
            &format!(
                "SELECT {SECTION_COLS} FROM task_sections WHERE deleted_at IS NULL AND project_id = ?1
                 ORDER BY project_id, position, id"
            ),
            &[&p],
            section_row,
        ),
        None => query(
            conn,
            &format!(
                "SELECT {SECTION_COLS} FROM task_sections WHERE deleted_at IS NULL ORDER BY project_id, position, id"
            ),
            &[],
            section_row,
        ),
    }
}

pub fn get_section(conn: &Connection, id: &str) -> Result<Section> {
    conn.query_row(
        &format!("SELECT {SECTION_COLS} FROM task_sections WHERE id = ?1 AND deleted_at IS NULL"),
        [id],
        section_row,
    )
    .optional()?
    .ok_or(Error::NotFound("Section not found"))
}

pub fn create_section(conn: &Connection, ctx: &Ctx, input: SectionIn) -> Result<Section> {
    check_title("name", &input.name)?;
    get_project(conn, &input.project_id)?;
    let position = match input.position.flatten() {
        Some(p) if p != 0 => p,
        _ => next_position(conn, "task_sections", "project_id = ?1", &[&input.project_id])?,
    };
    let id = new_id();
    conn.execute(
        "INSERT INTO task_sections (id, project_id, name, position, created_at, description) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, input.project_id, input.name, position, now_iso(), description(input.description.flatten())],
    )?;
    touch(conn, ctx, "task_sections", &id)?;
    get_section(conn, &id)
}

/// A section moves with its tasks and their subtasks, and goes last in the
/// new project unless a position is given.
pub fn update_section(conn: &Connection, ctx: &Ctx, id: &str, input: SectionIn) -> Result<Section> {
    let item = get_section(conn, id)?;
    check_title("name", &input.name)?;
    let mut position = input.position.flatten();
    if input.project_id != item.project_id {
        get_project(conn, &input.project_id)?;
        for task in live_ids(conn, "tasks", "section_id = ?1", &[&id])? {
            set_columns(conn, ctx, "tasks", &task, vec![("project_id", SqlValue::Text(input.project_id.clone()))])?;
        }
        if position.unwrap_or(0) == 0 {
            position = Some(next_position(conn, "task_sections", "project_id = ?1", &[&input.project_id])?);
        }
    }
    let mut changes = vec![("project_id", SqlValue::Text(input.project_id)), ("name", SqlValue::Text(input.name))];
    if let Some(position) = position {
        changes.push(("position", SqlValue::Integer(position)));
    }
    if let Some(desc) = input.description {
        changes.push(("description", text(description(desc))));
    }
    set_columns(conn, ctx, "task_sections", id, changes)?;
    get_section(conn, id)
}

/// Sets a project's sections to positions 1..n in the order given. Its
/// sections left out keep their relative order after the listed ones; ids
/// that aren't the project's are ignored. Only the rows that change are written.
pub fn reorder_sections(conn: &Connection, ctx: &Ctx, project_id: &str, ids: &[String]) -> Result<Vec<Section>> {
    get_project(conn, project_id)?;
    let mut rest = list_sections(conn, Some(project_id))?;
    let mut ordered = Vec::with_capacity(rest.len());
    for id in ids {
        if let Some(i) = rest.iter().position(|c| &c.id == id) {
            ordered.push(rest.remove(i));
        }
    }
    ordered.append(&mut rest);
    for (i, section) in ordered.iter().enumerate() {
        let position = i as i64 + 1;
        if section.position != position {
            set_columns(conn, ctx, "task_sections", &section.id, vec![("position", SqlValue::Integer(position))])?;
        }
    }
    list_sections(conn, Some(project_id))
}

/// Its tasks stay in the project, without a section.
pub fn delete_section(conn: &Connection, ctx: &Ctx, id: &str) -> Result<()> {
    get_section(conn, id)?;
    tombstone(conn, ctx, "task_sections", id)?;
    for task in live_ids(conn, "tasks", "section_id = ?1", &[&id])? {
        set_columns(conn, ctx, "tasks", &task, vec![("section_id", SqlValue::Null)])?;
    }
    Ok(())
}

fn check_placement(conn: &Connection, project_id: Option<&str>, section_id: Option<&str>) -> Result<()> {
    if let Some(p) = project_id {
        get_project(conn, p)?;
    }
    if let Some(c) = section_id {
        let section = get_section(conn, c)?;
        if Some(section.project_id.as_str()) != project_id {
            return Err(Error::BadRequest("The section belongs to another project".into()));
        }
    }
    Ok(())
}

// ── Filters ──────────────────────────────────────────────────────────────────
// Saved views of the open tasks. Only the definition is kept; the browser
// matches and groups the tasks. Ids of deleted projects or sections may stay
// in a filter's criteria until it is next saved; the browser ignores them.

pub fn list_filters(conn: &Connection) -> Result<Vec<Filter>> {
    query(
        conn,
        &format!("SELECT {FILTER_COLS} FROM task_filters WHERE deleted_at IS NULL ORDER BY position, id"),
        &[],
        filter_row,
    )
}

pub fn get_filter(conn: &Connection, id: &str) -> Result<Filter> {
    conn.query_row(
        &format!("SELECT {FILTER_COLS} FROM task_filters WHERE id = ?1 AND deleted_at IS NULL"),
        [id],
        filter_row,
    )
    .optional()?
    .ok_or(Error::NotFound("Filter not found"))
}

pub fn create_filter(conn: &Connection, ctx: &Ctx, input: FilterIn) -> Result<Filter> {
    let input = input.cleaned()?;
    let position = match input.position {
        Some(p) if p != 0 => p,
        _ => next_position(conn, "task_filters", "1", &[])?,
    };
    let id = new_id();
    conn.execute(
        "INSERT INTO task_filters (id, name, color, criteria, fields, group_by, position, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            id,
            input.name,
            input.color,
            input.criteria_json().to_string(),
            serde_json::to_string(&input.fields)?,
            input.group_by,
            position,
            now_iso()
        ],
    )?;
    touch(conn, ctx, "task_filters", &id)?;
    get_filter(conn, &id)
}

/// A full update; leaving out position (or sending 0) keeps its place.
pub fn update_filter(conn: &Connection, ctx: &Ctx, id: &str, input: FilterIn) -> Result<Filter> {
    get_filter(conn, id)?;
    let input = input.cleaned()?;
    let mut changes = vec![
        ("criteria", SqlValue::Text(input.criteria_json().to_string())),
        ("fields", SqlValue::Text(serde_json::to_string(&input.fields)?)),
        ("name", SqlValue::Text(input.name)),
        ("color", text(input.color)),
        ("group_by", SqlValue::Text(input.group_by)),
    ];
    if let Some(p) = input.position.filter(|p| *p != 0) {
        changes.push(("position", SqlValue::Integer(p)));
    }
    set_columns(conn, ctx, "task_filters", id, changes)?;
    get_filter(conn, id)
}

pub fn delete_filter(conn: &Connection, ctx: &Ctx, id: &str) -> Result<()> {
    get_filter(conn, id)?;
    tombstone(conn, ctx, "task_filters", id)
}

// ── Tasks ────────────────────────────────────────────────────────────────────

/// Open tasks by default, in every project unless project_id is given (or
/// inbox, the tasks with no project). An open task comes with all its
/// subtasks, done ones too, so the page can count them. `completed` returns
/// the completed tasks instead, newest first, up to limit (default 200).
/// `q` searches titles and descriptions instead (global search): the open
/// tasks soonest due first, then priority, or with `completed` the done ones
/// newest first, up to limit (default 5). The term is matched literally, so
/// "100%" finds "100%".
pub fn list_tasks(conn: &Connection, q: &TaskQuery) -> Result<Vec<Task>> {
    if let Some(limit) = q.limit {
        if !(1..=1000).contains(&limit) {
            return Err(Error::Invalid("limit: Input should be between 1 and 1000".into()));
        }
    }
    let mut sql = format!("SELECT {TASK_COLS} FROM tasks t LEFT JOIN tasks p ON p.id = t.parent_id WHERE t.deleted_at IS NULL");
    let mut args: Vec<SqlValue> = Vec::new();

    if let Some(term) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let escaped = term.to_lowercase().replace('\\', r"\\").replace('%', r"\%").replace('_', r"\_");
        let like = format!("%{escaped}%");
        sql.push_str(if q.completed {
            " AND t.completed_at IS NOT NULL"
        } else {
            " AND t.completed_at IS NULL"
        });
        sql.push_str(r" AND (lower(t.title) LIKE ?1 ESCAPE '\' OR lower(COALESCE(t.description, '')) LIKE ?1 ESCAPE '\')");
        sql.push_str(if q.completed {
            " ORDER BY t.completed_at DESC, t.id DESC LIMIT ?2"
        } else {
            " ORDER BY t.due_date IS NULL, t.due_date, t.priority, t.id LIMIT ?2"
        });
        args.push(SqlValue::Text(like));
        args.push(SqlValue::Integer(q.limit.unwrap_or(5)));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), task_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        return Ok(rows);
    }

    if let Some(project_id) = &q.project_id {
        args.push(SqlValue::Text(project_id.clone()));
        sql.push_str(&format!(" AND t.project_id = ?{}", args.len()));
    } else if q.inbox {
        sql.push_str(" AND t.project_id IS NULL");
    }
    if q.completed {
        args.push(SqlValue::Integer(q.limit.unwrap_or(200)));
        sql.push_str(&format!(
            " AND t.completed_at IS NOT NULL ORDER BY t.completed_at DESC, t.id DESC LIMIT ?{}",
            args.len()
        ));
    } else {
        sql.push_str(
            " AND (t.parent_id IS NULL OR p.completed_at IS NULL)
              AND (t.completed_at IS NULL OR t.parent_id IS NOT NULL)
              ORDER BY t.position, t.id",
        );
    }
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(args), task_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn get_task(conn: &Connection, id: &str) -> Result<Task> {
    conn.query_row(
        &format!("SELECT {TASK_COLS} FROM tasks t WHERE t.id = ?1 AND t.deleted_at IS NULL"),
        [id],
        task_row,
    )
    .optional()?
    .ok_or(Error::NotFound("Task not found"))
}

/// The open tasks with a reminder at or after `from` (an ISO instant), soonest first.
pub fn upcoming_reminders(conn: &Connection, from: &str) -> Result<Vec<Task>> {
    query(
        conn,
        &format!(
            "SELECT {TASK_COLS} FROM tasks t WHERE t.deleted_at IS NULL AND t.completed_at IS NULL
             AND t.remind_at IS NOT NULL AND t.remind_at >= ?1 ORDER BY t.remind_at"
        ),
        &[&from],
        task_row,
    )
}

/// The open tasks that start at a set time and have a duration, due on or after
/// `from_date` (YYYY-MM-DD), soonest first. Android shows these as a progress bar
/// while they run.
pub fn upcoming_timed(conn: &Connection, from_date: &str) -> Result<Vec<Task>> {
    query(
        conn,
        &format!(
            "SELECT {TASK_COLS} FROM tasks t WHERE t.deleted_at IS NULL AND t.completed_at IS NULL
             AND t.due_date >= ?1 AND t.due_time IS NOT NULL AND t.duration_minutes IS NOT NULL
             ORDER BY t.due_date, t.due_time"
        ),
        &[&from_date],
        task_row,
    )
}

/// The open tasks with a reminder in [from, to), soonest first.
pub fn reminders_between(conn: &Connection, from: &str, to: &str) -> Result<Vec<Task>> {
    query(
        conn,
        &format!(
            "SELECT {TASK_COLS} FROM tasks t WHERE t.deleted_at IS NULL AND t.completed_at IS NULL
             AND t.remind_at >= ?1 AND t.remind_at < ?2 ORDER BY t.remind_at"
        ),
        &[&from, &to],
        task_row,
    )
}

pub fn create_task(conn: &Connection, ctx: &Ctx, input: TaskIn) -> Result<Task> {
    check_title("title", &input.title)?;
    if input.parent_id.is_some() {
        check_subtask_title(&input.title)?;
    }
    let priority = input.priority.unwrap_or(4);
    check_priority(priority)?;
    if let Some(d) = &input.due_date {
        check_due_date(d)?;
    }
    if let Some(t) = &input.due_time {
        check_due_time(t)?;
    }
    if let Some(m) = input.duration_minutes {
        check_duration(m)?;
    }
    if let Some(l) = &input.location {
        check_location(l)?;
    }
    if input.due_time.is_some() && input.due_date.is_none() {
        return Err(Error::BadRequest("A time needs a date".into()));
    }
    // Left out: the default reminder for its due moment. Null: none.
    let remind_at = match &input.remind_at {
        Some(Some(v)) => Some(instant("remind_at", v)?),
        Some(None) => None,
        None => {
            let due = Due { date: input.due_date.as_deref(), time: input.due_time.as_deref() };
            reminder::default_reminder(&Local, due, Utc::now())
        }
    };

    let (project_id, section_id) = if let Some(parent_id) = &input.parent_id {
        let parent = get_task(conn, parent_id)?;
        if parent.parent_id.is_some() {
            return Err(Error::BadRequest("Subtasks can't have subtasks".into()));
        }
        (parent.project_id, parent.section_id)
    } else if let (Some(c), None) = (&input.section_id, &input.project_id) {
        // A section alone is enough to place a task.
        (Some(get_section(conn, c)?.project_id), Some(c.clone()))
    } else {
        (input.project_id.clone(), input.section_id.clone())
    };
    check_placement(conn, project_id.as_deref(), section_id.as_deref())?;

    let position = match input.position {
        Some(p) if p != 0 => p,
        _ => next_position(conn, "tasks", "project_id IS ?1 AND parent_id IS ?2", &[&project_id, &input.parent_id])?,
    };
    let id = new_id();
    conn.execute(
        "INSERT INTO tasks (id, project_id, section_id, parent_id, title, description, priority, due_date,
            due_time, duration_minutes, location, remind_at, recurrence, position, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            id,
            project_id,
            section_id,
            input.parent_id,
            input.title,
            input.description,
            priority,
            input.due_date,
            input.due_time,
            input.duration_minutes,
            input.location,
            remind_at,
            input.recurrence,
            position,
            now_iso()
        ],
    )?;
    touch(conn, ctx, "tasks", &id)?;
    if let (Some(parent_id), Some(_)) = (&input.parent_id, input.duration_minutes) {
        sync_parent_minutes(conn, ctx, parent_id, false)?;
    }
    get_task(conn, &id)
}

/// Puts sibling tasks (same parent, project and section) in the order given,
/// using the positions they already hold so tasks left out stay where they are.
/// Only the rows that change are written, which keeps sync traffic small.
pub fn reorder_tasks(conn: &Connection, ctx: &Ctx, ids: &[String]) -> Result<Vec<Task>> {
    let tasks = ids.iter().map(|id| get_task(conn, id)).collect::<Result<Vec<_>>>()?;
    let Some(first) = tasks.first() else {
        return Ok(Vec::new());
    };
    if ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id)) {
        return Err(Error::BadRequest("A task is listed twice".into()));
    }
    let siblings = |t: &Task| {
        t.parent_id == first.parent_id && t.project_id == first.project_id && t.section_id == first.section_id
    };
    if !tasks.iter().all(siblings) {
        return Err(Error::BadRequest("Only tasks in the same list can be reordered together".into()));
    }
    let mut slots: Vec<i64> = tasks.iter().map(|t| t.position).collect();
    slots.sort_unstable();
    let mut last = None;
    for (task, slot) in tasks.iter().zip(slots) {
        // Rows that shared a position get their own.
        let position = last.map_or(slot, |l: i64| slot.max(l + 1));
        last = Some(position);
        if task.position != position {
            set_columns(conn, ctx, "tasks", &task.id, vec![("position", SqlValue::Integer(position))])?;
        }
    }
    ids.iter().map(|id| get_task(conn, id)).collect()
}

/// Its subtasks go with it. A subtask's time leaves its task's total.
/// Deletes a task and its subtasks together with their ticks, so they leave
/// Reporting and Karma too.
pub fn delete_task(conn: &Connection, ctx: &Ctx, id: &str) -> Result<()> {
    get_task(conn, id)?;
    let ticks = live_ids(
        conn,
        "task_completions",
        "task_id = ?1 OR task_id IN (SELECT id FROM tasks WHERE parent_id = ?1)",
        &[&id],
    )?;
    archive_task(conn, ctx, id)?;
    for tick in ticks {
        tombstone(conn, ctx, "task_completions", &tick)?;
    }
    Ok(())
}

/// Archives a task: it and its subtasks leave every list, but their ticks stay,
/// so Reporting (under the task's title) and Karma keep them.
pub fn archive_task(conn: &Connection, ctx: &Ctx, id: &str) -> Result<()> {
    let task = get_task(conn, id)?;
    tombstone(conn, ctx, "tasks", id)?;
    for sub in live_ids(conn, "tasks", "parent_id = ?1", &[&id])? {
        tombstone(conn, ctx, "tasks", &sub)?;
    }
    if let (Some(parent_id), Some(_)) = (&task.parent_id, task.duration_minutes) {
        sync_parent_minutes(conn, ctx, parent_id, true)?;
    }
    Ok(())
}

/// Deletes the given tasks (with their ticks, as [`delete_task`]), but only ones
/// that are done; open ones are skipped. Returns how many were deleted.
pub fn delete_completed(conn: &Connection, ctx: &Ctx, ids: &[String]) -> Result<usize> {
    each_completed(conn, ctx, ids, delete_task)
}

/// Archives the given tasks (their ticks stay, as [`archive_task`]), but only
/// ones that are done; open ones are skipped. Returns how many were archived.
pub fn archive_completed(conn: &Connection, ctx: &Ctx, ids: &[String]) -> Result<usize> {
    each_completed(conn, ctx, ids, archive_task)
}

fn each_completed(
    conn: &Connection,
    ctx: &Ctx,
    ids: &[String],
    op: fn(&Connection, &Ctx, &str) -> Result<()>,
) -> Result<usize> {
    let mut n = 0;
    for id in ids {
        match get_task(conn, id) {
            Ok(t) if t.completed_at.is_some() => {
                op(conn, ctx, id)?;
                n += 1;
            }
            _ => {}
        }
    }
    Ok(n)
}

fn log_completion(conn: &Connection, ctx: &Ctx, task_id: &str, completed_at: &str) -> Result<()> {
    let id = new_id();
    conn.execute(
        "INSERT INTO task_completions (id, task_id, completed_at, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, task_id, completed_at, now_iso()],
    )?;
    touch(conn, ctx, "task_completions", &id)
}

pub fn update_task(conn: &Connection, ctx: &Ctx, id: &str, patch: TaskPatch) -> Result<Task> {
    let item = get_task(conn, id)?;
    let mut p = patch;

    if matches!(p.title, Some(None)) {
        return Err(Error::BadRequest("A task needs a title".into()));
    }
    if let Some(Some(t)) = &p.title {
        check_title("title", t)?;
        // Only a changed title: an older, longer subtask can still be saved as it is.
        if item.parent_id.is_some() && *t != item.title {
            check_subtask_title(t)?;
        }
    }
    if matches!(p.priority, Some(None)) {
        p.priority = Some(Some(4));
    }
    if let Some(Some(v)) = p.priority {
        check_priority(v)?;
    }
    if matches!(p.position, Some(None)) {
        p.position = None;
    }
    if let Some(Some(d)) = &p.due_date {
        check_due_date(d)?;
    }
    if let Some(Some(t)) = &p.due_time {
        check_due_time(t)?;
    }
    if let Some(Some(m)) = p.duration_minutes {
        check_duration(m)?;
    }
    // A task with timed subtasks takes their total; its own can't be set apart from them.
    if p.duration_minutes.is_some() && item.parent_id.is_none() && subtask_minutes(&live_subtasks(conn, id)?).is_some() {
        p.duration_minutes = None;
    }
    if let Some(Some(l)) = &p.location {
        check_location(l)?;
    }
    if let Some(Some(v)) = &p.remind_at {
        p.remind_at = Some(Some(instant("remind_at", v)?));
    }
    if let Some(Some(v)) = &p.completed_at {
        p.completed_at = Some(Some(instant("completed_at", v)?));
    }
    let completes_occurrence = p.completes_occurrence.unwrap_or(false);

    // A time belongs to a date: clearing the date clears the time, and a time
    // can't be set on a task that has no date. Clearing the date clears the
    // reminder too, unless the same change sets a new one.
    if matches!(p.due_date, Some(None)) {
        p.due_time = Some(None);
        if !matches!(p.remind_at, Some(Some(_))) {
            p.remind_at = Some(None);
        }
    } else if matches!(p.due_time, Some(Some(_))) {
        let date = match &p.due_date {
            Some(d) => d.clone(),
            None => item.due_date.clone(),
        };
        if date.is_none() {
            return Err(Error::BadRequest("A time needs a date".into()));
        }
    }

    // A new date or time, with no reminder asked for, moves the reminder with the
    // due moment, or brings the default one (reminder.rs).
    if p.remind_at.is_none() && (p.due_date.is_some() || p.due_time.is_some()) {
        let date = p.due_date.clone().unwrap_or_else(|| item.due_date.clone());
        let time = p.due_time.clone().unwrap_or_else(|| item.due_time.clone());
        let sets = matches!(p.due_date, Some(Some(_))) || matches!(p.due_time, Some(Some(_)));
        let next = reminder::after_due_change(
            &Local,
            Utc::now(),
            item.remind_at.as_deref(),
            Due { date: item.due_date.as_deref(), time: item.due_time.as_deref() },
            Due { date: date.as_deref(), time: time.as_deref() },
            sets,
        );
        if next != item.remind_at {
            p.remind_at = Some(next);
        }
    }

    // What moves a subtask's time in or out of its task's total.
    let rolls_up = item.parent_id.is_some() && (p.duration_minutes.is_some() || p.completed_at.is_some() || p.parent_id.is_some());

    let mut changes: Vec<(&str, SqlValue)> = Vec::new();
    match p.parent_id.take() {
        None => {}
        Some(_) if item.parent_id.is_none() => {
            return Err(Error::BadRequest("Only a subtask can move to another task".into()));
        }
        Some(None) => return Err(Error::BadRequest("A subtask needs a parent task".into())),
        Some(Some(new_parent)) if Some(&new_parent) == item.parent_id.as_ref() => {}
        Some(Some(new_parent)) => {
            let parent = get_task(conn, &new_parent)?;
            if parent.parent_id.is_some() {
                return Err(Error::BadRequest("Subtasks can't have subtasks".into()));
            }
            // It goes last under its new parent and takes that task's place.
            if p.position.is_none() {
                p.position = Some(Some(next_position(conn, "tasks", "parent_id = ?1", &[&new_parent])?));
            }
            changes.push(("parent_id", SqlValue::Text(new_parent)));
            changes.push(("project_id", text(parent.project_id)));
            changes.push(("section_id", text(parent.section_id)));
        }
    }
    if item.parent_id.is_some() {
        // A subtask stays where its parent is.
        p.project_id = None;
        p.section_id = None;
    } else if p.project_id.is_some() || p.section_id.is_some() {
        let mut project_id = p.project_id.clone().unwrap_or_else(|| item.project_id.clone());
        let mut section_id = p.section_id.clone().unwrap_or_else(|| item.section_id.clone());
        if p.section_id.is_some() && p.project_id.is_none() {
            if let Some(c) = &section_id {
                project_id = Some(get_section(conn, c)?.project_id);
            }
        } else if p.project_id.is_some() && p.section_id.is_none() && project_id != item.project_id {
            section_id = None; // the old section was in the old project
        }
        check_placement(conn, project_id.as_deref(), section_id.as_deref())?;
        for sub in live_ids(conn, "tasks", "parent_id = ?1", &[&id])? {
            set_columns(
                conn,
                ctx,
                "tasks",
                &sub,
                vec![("project_id", text(project_id.clone())), ("section_id", text(section_id.clone()))],
            )?;
        }
        changes.push(("project_id", text(project_id)));
        changes.push(("section_id", text(section_id)));
    }

    if let Some(Some(done)) = &p.completed_at {
        if item.parent_id.is_none() && item.completed_at.is_none() {
            // Completing a task completes its open subtasks too (they aren't logged on their own).
            for sub in live_ids(conn, "tasks", "parent_id = ?1 AND completed_at IS NULL", &[&id])? {
                set_columns(conn, ctx, "tasks", &sub, vec![("completed_at", SqlValue::Text(done.clone()))])?;
            }
        }
    }

    // The Karma log: a tick adds a row, an untick takes the task's latest one back.
    match &p.completed_at {
        Some(Some(done)) if item.completed_at.is_none() => log_completion(conn, ctx, id, done)?,
        Some(None) if item.completed_at.is_some() => {
            let latest: Option<String> = conn
                .query_row(
                    "SELECT id FROM task_completions WHERE task_id = ?1 AND deleted_at IS NULL
                     ORDER BY completed_at DESC, id DESC LIMIT 1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(latest) = latest {
                tombstone(conn, ctx, "task_completions", &latest)?;
            }
        }
        Some(_) => {}
        None if completes_occurrence => log_completion(conn, ctx, id, &now_iso())?,
        None => {}
    }

    let opt_text = |name: &'static str, v: Option<Option<String>>, out: &mut Vec<(&str, SqlValue)>| {
        if let Some(v) = v {
            out.push((name, text(v)));
        }
    };
    let opt_int = |name: &'static str, v: Option<Option<i64>>, out: &mut Vec<(&str, SqlValue)>| {
        if let Some(v) = v {
            out.push((name, int(v)));
        }
    };
    opt_text("title", p.title, &mut changes);
    opt_text("description", p.description, &mut changes);
    opt_int("priority", p.priority, &mut changes);
    opt_text("due_date", p.due_date, &mut changes);
    opt_text("due_time", p.due_time, &mut changes);
    opt_int("duration_minutes", p.duration_minutes, &mut changes);
    opt_text("location", p.location, &mut changes);
    opt_text("remind_at", p.remind_at, &mut changes);
    opt_text("recurrence", p.recurrence, &mut changes);
    opt_int("position", p.position, &mut changes);
    opt_text("completed_at", p.completed_at, &mut changes);
    if changes.is_empty() {
        // Still a new version (e.g. only completes_occurrence was sent).
        touch(conn, ctx, "tasks", id)?;
    } else {
        set_columns(conn, ctx, "tasks", id, changes)?;
    }
    let task = get_task(conn, id)?;
    if rolls_up {
        let had = item.duration_minutes.is_some();
        let moved = task.parent_id != item.parent_id;
        if let Some(parent_id) = &task.parent_id {
            sync_parent_minutes(conn, ctx, parent_id, had && !moved)?;
        }
        if let (true, Some(old)) = (moved, &item.parent_id) {
            sync_parent_minutes(conn, ctx, old, had)?;
        }
    }
    Ok(task)
}

// ── Completing ───────────────────────────────────────────────────────────────

/// What ticking a task changes. A repeating task with a date moves to its next
/// date, its reminder keeping its lead, and the tick is logged for Karma; any
/// other task is done. One with no reminder gets no default one from a tick.
fn completion_patch(task: &Task, today: NaiveDate) -> TaskPatch {
    let due = task.due_date.as_deref().and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let next = match (task.recurrence.as_deref(), due) {
        (Some(rule), Some(due)) => next_occurrence(rule, due, today),
        _ => None,
    };
    match next {
        Some(next) => {
            let next = next.to_string();
            let time = task.due_time.as_deref();
            let was = Due { date: task.due_date.as_deref(), time };
            let is = Due { date: Some(&next), time };
            let remind_at = task.remind_at.as_deref().and_then(|at| reminder::follow(&Local, at, was, is));
            TaskPatch {
                due_date: Some(Some(next.clone())),
                remind_at: Some(remind_at),
                completes_occurrence: Some(true),
                ..Default::default()
            }
        }
        None => TaskPatch { completed_at: Some(Some(now_iso())), ..Default::default() },
    }
}

/// The longest a task's duration can be, in minutes (7 days).
const MAX_MINUTES: i64 = 10080;

/// What is left of the subtasks' durations: the open ones' total, capped at the
/// limit, 0 when they are all done. None when no subtask has a duration, and the
/// task keeps its own.
fn subtask_minutes(subtasks: &[Task]) -> Option<i64> {
    if !subtasks.iter().any(|s| s.duration_minutes.is_some_and(|m| m != 0)) {
        return None;
    }
    let total: i64 = subtasks.iter().filter(|s| s.completed_at.is_none()).filter_map(|s| s.duration_minutes).sum();
    Some(total.min(MAX_MINUTES))
}

fn live_subtasks(conn: &Connection, parent_id: &str) -> Result<Vec<Task>> {
    query(
        conn,
        &format!("SELECT {TASK_COLS} FROM tasks t WHERE t.parent_id = ?1 AND t.deleted_at IS NULL"),
        &[&parent_id],
        task_row,
    )
}

/// A task whose subtasks have durations takes their remaining total as its own,
/// None once they are all done. `had`: a subtask with a duration just lost it or
/// left, so a task with no timed subtask left drops the old total rather than keep it.
fn sync_parent_minutes(conn: &Connection, ctx: &Ctx, parent_id: &str, had: bool) -> Result<()> {
    let parent = get_task(conn, parent_id)?;
    let next = match subtask_minutes(&live_subtasks(conn, parent_id)?) {
        Some(left) => (left != 0).then_some(left),
        None if had => None,
        None => return Ok(()),
    };
    if next != parent.duration_minutes {
        // Not through update_task, which keeps a rolled-up duration from being set.
        set_columns(conn, ctx, "tasks", parent_id, vec![("duration_minutes", int(next))])?;
    }
    Ok(())
}

/// Ticks a task, whichever device does it. A repeating task stays open and moves
/// to its next date (with its reminder), an overdue one no earlier than `today`, and a subtask's time leaves
/// its task's remaining total. Returns the task as it is now; one already done
/// is returned as it is.
pub fn complete_task(conn: &Connection, ctx: &Ctx, id: &str, today: NaiveDate) -> Result<Task> {
    let task = get_task(conn, id)?;
    if task.completed_at.is_some() {
        return Ok(task);
    }
    update_task(conn, ctx, id, completion_patch(&task, today))
}

/// Unticks a done task: it is open again, its Karma tick is taken back, and a
/// subtask's time returns to its task's remaining total. An open task is returned as it is.
pub fn reopen_task(conn: &Connection, ctx: &Ctx, id: &str) -> Result<Task> {
    let task = get_task(conn, id)?;
    if task.completed_at.is_none() {
        return Ok(task);
    }
    update_task(conn, ctx, id, TaskPatch { completed_at: Some(None), ..Default::default() })
}

/// The Karma log since an instant, oldest first. task_id is null once the task is deleted.
pub fn list_completions(conn: &Connection, since: &str) -> Result<Completions> {
    let since = instant("since", since)?;
    let items = query(
        conn,
        "SELECT CASE WHEN t.id IS NOT NULL AND t.deleted_at IS NULL THEN c.task_id END, c.completed_at
         FROM task_completions c LEFT JOIN tasks t ON t.id = c.task_id
         WHERE c.deleted_at IS NULL AND c.completed_at >= ?1 ORDER BY c.completed_at, c.id",
        &[&since],
        |r| Ok(Completion { task_id: r.get(0)?, completed_at: r.get(1)? }),
    )?;
    let total = conn.query_row("SELECT count(*) FROM task_completions WHERE deleted_at IS NULL", [], |r| r.get(0))?;
    Ok(Completions { total, items })
}

/// One page of Reporting: the ticks since an instant, newest first, each with its
/// (live) task, filtered by project, plus how many ticks each of their days has in all.
pub fn report(conn: &Connection, q: &ReportQuery) -> Result<Report> {
    let since = instant("since", &q.since)?;
    let limit = q.limit.unwrap_or(200);
    if !(1..=1000).contains(&limit) {
        return Err(Error::Invalid("limit: Input should be between 1 and 1000".into()));
    }
    if q.utc_offset.abs() > 14 * 60 {
        return Err(Error::Invalid("utc_offset: Input should be between -840 and 840".into()));
    }
    let shift = format!("{:+} minutes", q.utc_offset);

    // The filters both queries share: ?1 since, ?2 the project.
    let mut filter = String::from("c.deleted_at IS NULL AND c.completed_at >= ?1");
    let mut args: Vec<SqlValue> = vec![SqlValue::Text(since), SqlValue::Null];
    match q.project.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        None => {}
        Some("inbox") => filter.push_str(" AND t.id IS NOT NULL AND t.project_id IS NULL"),
        Some(id) => {
            filter.push_str(" AND t.project_id = ?2");
            args[1] = SqlValue::Text(id.to_string());
        }
    }
    let from = "FROM task_completions c LEFT JOIN tasks t ON t.id = c.task_id AND t.deleted_at IS NULL";

    // The page: ?3 the day shift, then the cursor (?4 instant, ?5 id) and the limit.
    let mut page_args = args.clone();
    page_args.push(SqlValue::Text(shift.clone()));
    let mut page_filter = filter.clone();
    if let Some(before) = q.before.as_deref() {
        let (at, id) = before.split_once(' ').ok_or_else(|| Error::Invalid("before: not a page cursor".into()))?;
        page_filter.push_str(" AND (c.completed_at < ?4 OR (c.completed_at = ?4 AND c.id < ?5))");
        page_args.push(SqlValue::Text(at.to_string()));
        page_args.push(SqlValue::Text(id.to_string()));
    }
    page_args.push(SqlValue::Integer(limit + 1));
    let sql = format!(
        "SELECT {TASK_COLS}, c.id, c.completed_at, date(c.completed_at, ?3),
                CASE WHEN t.id IS NULL THEN (SELECT d.title FROM tasks d WHERE d.id = c.task_id) END {from}
         WHERE {page_filter} ORDER BY c.completed_at DESC, c.id DESC LIMIT ?{}",
        page_args.len()
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut items = stmt
        .query_map(params_from_iter(page_args), |r| {
            let task = match r.get::<_, Option<String>>(0)? {
                Some(_) => Some(task_row(r)?),
                None => None,
            };
            Ok(ReportItem { id: r.get(17)?, completed_at: r.get(18)?, day: r.get(19)?, task, deleted_title: r.get(20)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let next = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|i| format!("{} {}", i.completed_at, i.id))
    } else {
        None
    };

    // The counts for the page's days, over every matching tick: ?3 the day shift,
    // ?4 and ?5 the first and last day.
    let days = match (items.last(), items.first()) {
        (Some(oldest), Some(newest)) => {
            let mut count_args = args;
            count_args.push(SqlValue::Text(shift));
            count_args.push(SqlValue::Text(oldest.day.clone()));
            count_args.push(SqlValue::Text(newest.day.clone()));
            let sql = format!(
                "SELECT date(c.completed_at, ?3) AS day, count(*) {from}
                 WHERE {filter} AND day BETWEEN ?4 AND ?5 GROUP BY day ORDER BY day DESC"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt
                .query_map(params_from_iter(count_args), |r| Ok(ReportDay { day: r.get(0)?, count: r.get(1)? }))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        }
        _ => Vec::new(),
    };
    Ok(Report { items, days, next })
}

// ── Profile ──────────────────────────────────────────────────────────────────

const PROFILE_ID: &str = "me";
const PROFILE_NAME_MAX: usize = 60;
const PROFILE_PHOTO_PREFIX: &str = "data:image/jpeg;base64,";
/// The most a photo's data URL may take (a 128 px JPEG is around 10 KB).
pub const PROFILE_PHOTO_MAX: usize = 32_000;

pub fn get_profile(conn: &Connection) -> Result<Profile> {
    Ok(conn
        .query_row(
            "SELECT display_name, photo FROM profile WHERE id = ?1 AND deleted_at IS NULL",
            [PROFILE_ID],
            |r| Ok(Profile { display_name: r.get(0)?, photo: r.get(1)? }),
        )
        .optional()?
        .unwrap_or_default())
}

/// Changes the name and/or photo. An empty name goes back to the username;
/// the photo must be a small JPEG data URL. Nothing is written (so nothing
/// syncs) when the result is the same as what is stored.
pub fn update_profile(conn: &Connection, ctx: &Ctx, patch: ProfilePatch) -> Result<Profile> {
    let mut next = get_profile(conn)?;
    if let Some(name) = patch.display_name {
        let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        if name.as_ref().is_some_and(|n| n.chars().count() > PROFILE_NAME_MAX) {
            return Err(Error::Invalid(format!("A display name is at most {PROFILE_NAME_MAX} characters")));
        }
        next.display_name = name;
    }
    if let Some(photo) = patch.photo {
        if let Some(p) = &photo {
            if !p.starts_with(PROFILE_PHOTO_PREFIX) {
                return Err(Error::Invalid("The photo must be a JPEG".into()));
            }
            if p.len() > PROFILE_PHOTO_MAX {
                return Err(Error::Invalid("The photo is too big".into()));
            }
        }
        next.photo = photo;
    }
    let current = get_profile(conn)?;
    if next.display_name == current.display_name && next.photo == current.photo {
        return Ok(current);
    }
    conn.execute(
        "INSERT INTO profile (id, display_name, photo, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET display_name = excluded.display_name, photo = excluded.photo,
                                        deleted_at = NULL",
        params![PROFILE_ID, next.display_name, next.photo, now_iso()],
    )?;
    touch(conn, ctx, "profile", PROFILE_ID)?;
    Ok(next)
}
