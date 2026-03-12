use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use std::fs;

use crate::config;

#[derive(Debug, Clone)]
pub struct Event {
    pub id: i64,
    pub google_id: String,
    pub account: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start_time: DateTime<Utc>,
    pub end_time: DateTime<Utc>,
    pub all_day: bool,
    pub synced_at: DateTime<Utc>,
    pub calendar_id: String,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open() -> Result<Self> {
        let db_path = config::db_path()?;
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&db_path)
            .with_context(|| format!("Failed to open database at {:?}", db_path))?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    fn init(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS events (
                id INTEGER PRIMARY KEY,
                google_id TEXT NOT NULL,
                account TEXT NOT NULL,
                title TEXT NOT NULL,
                description TEXT,
                location TEXT,
                start_time TEXT NOT NULL,
                end_time TEXT NOT NULL,
                all_day INTEGER DEFAULT 0,
                synced_at TEXT NOT NULL,
                calendar_id TEXT NOT NULL,
                UNIQUE(google_id, account)
            );

            CREATE INDEX IF NOT EXISTS idx_events_start ON events(start_time);
            CREATE INDEX IF NOT EXISTS idx_events_account ON events(account);
            "#,
        )?;
        Ok(())
    }

    pub fn upsert_event(
        &self,
        google_id: &str,
        account: &str,
        title: &str,
        description: Option<&str>,
        location: Option<&str>,
        start_time: DateTime<Utc>,
        end_time: DateTime<Utc>,
        all_day: bool,
        calendar_id: &str,
    ) -> Result<()> {
        let synced_at = Utc::now();
        self.conn.execute(
            r#"
            INSERT INTO events (google_id, account, title, description, location, start_time, end_time, all_day, synced_at, calendar_id)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(google_id, account) DO UPDATE SET
                title = excluded.title,
                description = excluded.description,
                location = excluded.location,
                start_time = excluded.start_time,
                end_time = excluded.end_time,
                all_day = excluded.all_day,
                synced_at = excluded.synced_at,
                calendar_id = excluded.calendar_id
            "#,
            params![
                google_id,
                account,
                title,
                description,
                location,
                start_time.to_rfc3339(),
                end_time.to_rfc3339(),
                all_day as i32,
                synced_at.to_rfc3339(),
                calendar_id,
            ],
        )?;
        Ok(())
    }

    pub fn list_events(
        &self,
        from: Option<DateTime<Utc>>,
        to: Option<DateTime<Utc>>,
    ) -> Result<Vec<Event>> {
        let mut query = String::from(
            "SELECT id, google_id, account, title, description, location, start_time, end_time, all_day, synced_at, calendar_id FROM events WHERE 1=1",
        );

        let mut param_idx = 1;
        if from.is_some() {
            query.push_str(&format!(" AND start_time >= ?{}", param_idx));
            param_idx += 1;
        }
        if to.is_some() {
            query.push_str(&format!(" AND start_time <= ?{}", param_idx));
        }
        query.push_str(" ORDER BY start_time ASC");

        let mut stmt = self.conn.prepare(&query)?;

        let mut params_vec: Vec<String> = Vec::new();
        if let Some(f) = from {
            params_vec.push(f.to_rfc3339());
        }
        if let Some(t) = to {
            params_vec.push(t.to_rfc3339());
        }

        let params_refs: Vec<&dyn rusqlite::ToSql> = params_vec
            .iter()
            .map(|s| s as &dyn rusqlite::ToSql)
            .collect();

        let events = stmt.query_map(params_refs.as_slice(), |row| {
                Ok(Event {
                    id: row.get(0)?,
                    google_id: row.get(1)?,
                    account: row.get(2)?,
                    title: row.get(3)?,
                    description: row.get(4)?,
                    location: row.get(5)?,
                    start_time: DateTime::parse_from_rfc3339(&row.get::<_, String>(6)?)
                        .unwrap()
                        .with_timezone(&Utc),
                    end_time: DateTime::parse_from_rfc3339(&row.get::<_, String>(7)?)
                        .unwrap()
                        .with_timezone(&Utc),
                    all_day: row.get::<_, i32>(8)? != 0,
                    synced_at: DateTime::parse_from_rfc3339(&row.get::<_, String>(9)?)
                        .unwrap()
                        .with_timezone(&Utc),
                    calendar_id: row.get(10)?,
                })
            },
        )?;

        events.collect::<Result<Vec<_>, _>>().context("Failed to fetch events")
    }

    pub fn get_event(&self, id: i64) -> Result<Option<Event>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, google_id, account, title, description, location, start_time, end_time, all_day, synced_at, calendar_id FROM events WHERE id = ?1",
        )?;

        let mut rows = stmt.query(params![id])?;

        if let Some(row) = rows.next()? {
            Ok(Some(Event {
                id: row.get(0)?,
                google_id: row.get(1)?,
                account: row.get(2)?,
                title: row.get(3)?,
                description: row.get(4)?,
                location: row.get(5)?,
                start_time: DateTime::parse_from_rfc3339(&row.get::<_, String>(6)?)
                    .unwrap()
                    .with_timezone(&Utc),
                end_time: DateTime::parse_from_rfc3339(&row.get::<_, String>(7)?)
                    .unwrap()
                    .with_timezone(&Utc),
                all_day: row.get::<_, i32>(8)? != 0,
                synced_at: DateTime::parse_from_rfc3339(&row.get::<_, String>(9)?)
                    .unwrap()
                    .with_timezone(&Utc),
                calendar_id: row.get(10)?,
            }))
        } else {
            Ok(None)
        }
    }
}
