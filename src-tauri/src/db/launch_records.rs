use rusqlite::{params, OptionalExtension};

use crate::error::Result;

use super::{Db, LaunchRecord};

const KEEP_PER_INSTANCE: i64 = 30;

impl Db {
    pub fn save_launch_record(&self, record: &LaunchRecord) -> Result<()> {
        let conn = self.0.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO launch_records
                (id, instance_id, started_at, ended_at, state, exit_code,
                 reached_menu, reached_world, log_excerpt, crash_report)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                record.id,
                record.instance_id,
                record.started_at,
                record.ended_at,
                record.state,
                record.exit_code,
                record.reached_menu,
                record.reached_world,
                record.log_excerpt,
                record.crash_report,
            ],
        )?;
        Ok(())
    }

    pub fn launch_record(&self, id: &str) -> Result<Option<LaunchRecord>> {
        let conn = self.0.lock().unwrap();
        let record = conn
            .query_row(
                "SELECT id, instance_id, started_at, ended_at, state, exit_code,
                        reached_menu, reached_world, log_excerpt, crash_report
                 FROM launch_records WHERE id = ?1",
                [id],
                |row| {
                    Ok(LaunchRecord {
                        id: row.get(0)?,
                        instance_id: row.get(1)?,
                        started_at: row.get(2)?,
                        ended_at: row.get(3)?,
                        state: row.get(4)?,
                        exit_code: row.get(5)?,
                        reached_menu: row.get(6)?,
                        reached_world: row.get(7)?,
                        log_excerpt: row.get(8)?,
                        crash_report: row.get(9)?,
                    })
                },
            )
            .optional()?;
        Ok(record)
    }

    pub fn prune_launch_records(&self, instance_id: &str) -> Result<()> {
        let conn = self.0.lock().unwrap();
        conn.execute(
            "DELETE FROM launch_records WHERE instance_id = ?1 AND id NOT IN (
                SELECT id FROM launch_records WHERE instance_id = ?1
                ORDER BY started_at DESC LIMIT ?2
             )",
            params![instance_id, KEEP_PER_INSTANCE],
        )?;
        Ok(())
    }

    pub fn mark_running_launch_records_interrupted(&self) -> Result<usize> {
        let conn = self.0.lock().unwrap();
        let changed = conn.execute(
            "UPDATE launch_records SET state = 'interrupted' WHERE state = 'running'",
            [],
        )?;
        Ok(changed)
    }
}
