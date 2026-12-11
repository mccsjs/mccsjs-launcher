use rusqlite::params;

use crate::error::Result;

use super::Db;

#[derive(Debug, Clone)]
pub struct InstanceLink {
    pub root: String,
    pub version_id: String,
    pub version_json: String,
}

impl Db {
    pub fn set_instance_link(&self, instance_id: &str, link: &InstanceLink) -> Result<()> {
        let conn = self.0.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO instance_links
                (instance_id, root, version_id, version_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![instance_id, link.root, link.version_id, link.version_json],
        )?;
        Ok(())
    }

    pub fn instance_link(&self, instance_id: &str) -> Result<Option<InstanceLink>> {
        let conn = self.0.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT root, version_id, version_json FROM instance_links WHERE instance_id = ?1",
        )?;
        let mut rows = stmt.query(params![instance_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        Ok(Some(InstanceLink {
            root: row.get(0)?,
            version_id: row.get(1)?,
            version_json: row.get(2)?,
        }))
    }

    pub fn list_instance_links(&self) -> Result<Vec<(String, InstanceLink)>> {
        let conn = self.0.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT instance_id, root, version_id, version_json FROM instance_links",
        )?;
        let mut rows = stmt.query([])?;
        let mut links = Vec::new();
        while let Some(row) = rows.next()? {
            links.push((
                row.get(0)?,
                InstanceLink {
                    root: row.get(1)?,
                    version_id: row.get(2)?,
                    version_json: row.get(3)?,
                },
            ));
        }
        Ok(links)
    }

    pub fn delete_instance_link(&self, instance_id: &str) -> Result<()> {
        let conn = self.0.lock().unwrap();
        conn.execute(
            "DELETE FROM instance_links WHERE instance_id = ?1",
            params![instance_id],
        )?;
        Ok(())
    }
}
