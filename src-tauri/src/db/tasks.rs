use rusqlite::params;

use crate::{
    error::Result,
    tasks::{Task, TaskKind, TaskState},
};

use super::Db;

const HISTORY_LIMIT: i64 = 200;

impl Db {
    pub fn insert_task(&self, task: &Task) -> Result<()> {
        let conn = self.0.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO task_history
                (id, kind, title, subtitle, icon_url, instance_id, server_id, project_id,
                 state, stage, completed, total, downloaded_bytes, total_bytes,
                 error, retries, retry_note, started_at, finished_at, payload)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                     ?16, ?17, ?18, ?19, ?20)",
            params![
                task.id,
                task.kind.as_str(),
                task.title,
                task.subtitle,
                task.icon_url,
                task.instance_id,
                task.server_id,
                task.project_id,
                task.state.as_str(),
                task.stage,
                task.completed as i64,
                task.total as i64,
                task.downloaded_bytes as i64,
                task.total_bytes as i64,
                task.error,
                task.retries as i64,
                task.retry_note,
                task.started_at,
                task.finished_at,
                task.payload,
            ],
        )?;
        conn.execute(
            "DELETE FROM task_history WHERE state != 'running' AND id NOT IN (
                SELECT id FROM task_history ORDER BY started_at DESC LIMIT ?1
             )",
            params![HISTORY_LIMIT],
        )?;
        Ok(())
    }

    pub fn update_task_record(&self, task: &Task) -> Result<()> {
        let conn = self.0.lock().unwrap();
        conn.execute(
            "UPDATE task_history SET
                state = ?2, stage = ?3, completed = ?4, total = ?5,
                downloaded_bytes = ?6, total_bytes = ?7, error = ?8,
                retries = ?9, retry_note = ?10, finished_at = ?11
             WHERE id = ?1",
            params![
                task.id,
                task.state.as_str(),
                task.stage,
                task.completed as i64,
                task.total as i64,
                task.downloaded_bytes as i64,
                task.total_bytes as i64,
                task.error,
                task.retries as i64,
                task.retry_note,
                task.finished_at,
            ],
        )?;
        Ok(())
    }

    pub fn load_task_history(&self, limit: i64) -> Result<Vec<Task>> {
        let conn = self.0.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, kind, title, subtitle, icon_url, instance_id, server_id, project_id,
                    state, stage, completed, total, downloaded_bytes, total_bytes,
                    error, retries, retry_note, started_at, finished_at, payload
             FROM task_history ORDER BY started_at DESC LIMIT ?1",
        )?;
        let mut rows = stmt.query(params![limit])?;
        let mut tasks = Vec::new();
        while let Some(row) = rows.next()? {
            let raw_kind: String = row.get(1)?;
            let raw_state: String = row.get(8)?;
            let (Some(kind), Some(state)) = (TaskKind::parse(&raw_kind), TaskState::parse(&raw_state))
            else {
                continue;
            };
            let payload: Option<String> = row.get(19)?;
            tasks.push(Task {
                retryable: payload.is_some() && kind == TaskKind::ModpackInstall,
                id: row.get(0)?,
                kind,
                title: row.get(2)?,
                subtitle: row.get(3)?,
                icon_url: row.get(4)?,
                instance_id: row.get(5)?,
                server_id: row.get(6)?,
                project_id: row.get(7)?,
                state,
                stage: row.get(9)?,
                completed: row.get::<_, i64>(10)?.max(0) as u64,
                total: row.get::<_, i64>(11)?.max(0) as u64,
                downloaded_bytes: row.get::<_, i64>(12)?.max(0) as u64,
                total_bytes: row.get::<_, i64>(13)?.max(0) as u64,
                error: row.get(14)?,
                retries: row.get::<_, i64>(15)?.max(0) as u64,
                retry_note: row.get(16)?,
                started_at: row.get(17)?,
                finished_at: row.get(18)?,
                payload,
            });
        }
        Ok(tasks)
    }

    pub fn mark_running_tasks_interrupted(&self) -> Result<usize> {
        let conn = self.0.lock().unwrap();
        let changed = conn.execute(
            "UPDATE task_history SET
                state = 'interrupted',
                error = COALESCE(error, '启动器上次退出时中断，可重试'),
                finished_at = COALESCE(finished_at, CAST(strftime('%s','now') AS INTEGER))
             WHERE state = 'running'",
            [],
        )?;
        Ok(changed)
    }

    pub fn delete_finished_tasks(&self) -> Result<()> {
        let conn = self.0.lock().unwrap();
        conn.execute("DELETE FROM task_history WHERE state != 'running'", [])?;
        Ok(())
    }

    pub fn task_record(&self, id: &str) -> Result<Option<(TaskKind, Option<String>)>> {
        let conn = self.0.lock().unwrap();
        let mut stmt = conn.prepare("SELECT kind, payload FROM task_history WHERE id = ?1")?;
        let mut rows = stmt.query(params![id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let raw_kind: String = row.get(0)?;
        let payload: Option<String> = row.get(1)?;
        Ok(TaskKind::parse(&raw_kind).map(|kind| (kind, payload)))
    }
}
