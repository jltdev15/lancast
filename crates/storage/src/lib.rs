use anyhow::{Context, Result, bail};
use chrono::Utc;
use directories::ProjectDirs;
use lancast_core::{Participant, ParticipantStatus, SessionSummary};
use rusqlite::{Connection, params};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
#[cfg(target_os = "windows")]
mod windows;

pub struct Store {
    db: Connection,
    pub dir: PathBuf,
    intervals: HashMap<String, Instant>,
}
#[derive(Debug, Clone)]
pub struct History {
    pub id: String,
    pub title: String,
    pub started: String,
    pub status: String,
}
pub fn data_dir() -> Result<PathBuf> {
    ProjectDirs::from("org", "LANCast", "LANCast")
        .map(|p| p.data_local_dir().to_path_buf())
        .context("Cannot find the per-user application data directory.")
}
pub fn protect_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(target_os = "windows")]
    windows::protect(path, true)?;
    Ok(())
}
pub fn protect_file(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(target_os = "windows")]
    windows::protect(path, false)?;
    Ok(())
}
pub fn private_write(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    protect_file(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}
impl Store {
    pub fn open(dir: PathBuf) -> Result<Self> {
        protect_dir(&dir)?;
        for name in [
            "lancast.sqlite3",
            "lancast.sqlite3-wal",
            "lancast.sqlite3-shm",
        ] {
            let path = dir.join(name);
            if path.exists() {
                protect_file(&path)?;
            }
        }
        let db = Connection::open(dir.join("lancast.sqlite3"))?;
        let version: u32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > 2 {
            bail!(
                "This data directory was created by a newer LANCast version. Upgrade the application."
            );
        }
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.execute_batch("BEGIN;
CREATE TABLE IF NOT EXISTS admin (id INTEGER PRIMARY KEY CHECK(id=1), username TEXT NOT NULL, hash TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS trust (endpoint TEXT PRIMARY KEY, fingerprint TEXT NOT NULL, updated TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sessions (id TEXT PRIMARY KEY, title TEXT NOT NULL, started TEXT NOT NULL, ended TEXT, status TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS participants (id TEXT PRIMARY KEY, session TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, name TEXT NOT NULL, computer TEXT NOT NULL, ip TEXT NOT NULL, first_join TEXT NOT NULL, status TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS intervals (id INTEGER PRIMARY KEY, participant TEXT NOT NULL REFERENCES participants(id) ON DELETE CASCADE, started TEXT NOT NULL, ended TEXT, seconds REAL NOT NULL DEFAULT 0, reason TEXT);
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY,value INTEGER NOT NULL);
INSERT OR IGNORE INTO settings VALUES ('retention_days',0);
PRAGMA user_version=2;
COMMIT;")?;
        let now = Utc::now().to_rfc3339();
        db.execute(
            "UPDATE sessions SET status='Interrupted',ended=?1 WHERE ended IS NULL",
            [&now],
        )?;
        db.execute(
            "UPDATE intervals SET ended=?1,reason='Interrupted' WHERE ended IS NULL",
            [&now],
        )?;
        protect_file(&dir.join("lancast.sqlite3"))?;
        Ok(Self {
            db,
            dir,
            intervals: HashMap::new(),
        })
    }
    pub fn admin(&self) -> Result<Option<(String, String)>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .db
            .query_row("SELECT username,hash FROM admin WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?)
    }
    pub fn setup_admin(&self, name: &str, hash: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
            bail!("Enter a username up to 80 characters without control characters.");
        }
        self.db
            .execute(
                "INSERT INTO admin (id,username,hash) VALUES (1,?1,?2)",
                params![name, hash],
            )
            .context("An administrator already exists or storage is unavailable.")?;
        Ok(())
    }
    pub fn change_password(&self, hash: &str) -> Result<()> {
        self.db
            .execute("UPDATE admin SET hash=?1 WHERE id=1", [hash])?;
        Ok(())
    }
    pub fn trusted(&self, endpoint: &str) -> Result<Option<String>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .db
            .query_row(
                "SELECT fingerprint FROM trust WHERE endpoint=?1",
                [endpoint],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn remember(&self, endpoint: &str, fingerprint: &str) -> Result<()> {
        self.db.execute("INSERT INTO trust VALUES (?1,?2,?3) ON CONFLICT(endpoint) DO UPDATE SET fingerprint=excluded.fingerprint,updated=excluded.updated",params![endpoint,fingerprint,Utc::now().to_rfc3339()])?;
        Ok(())
    }
    pub fn sync_session(&mut self, s: &SessionSummary, people: &[Participant]) -> Result<()> {
        self.sync_session_at(s, people, Instant::now(), Utc::now())
    }
    pub fn sync_session_at(
        &mut self,
        s: &SessionSummary,
        people: &[Participant],
        at: Instant,
        time: chrono::DateTime<Utc>,
    ) -> Result<()> {
        let now = time.to_rfc3339();
        let sid = s.id.0.to_string();
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO sessions (id,title,started,status) VALUES (?1,?2,?3,'Open')",
            params![sid, s.config.title, now],
        )?;
        for p in people {
            let id = p.id.0.to_string();
            let status = format!("{:?}", p.status);
            tx.execute("INSERT INTO participants VALUES (?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET ip=excluded.ip,status=excluded.status",params![id,sid,p.name,p.computer,p.ip.to_string(),p.joined.to_rfc3339(),status])?;
            if p.status == ParticipantStatus::Connected {
                if !self.intervals.contains_key(&id) {
                    tx.execute(
                        "INSERT INTO intervals (participant,started) VALUES (?1,?2)",
                        params![id, now],
                    )?;
                    self.intervals.insert(id.clone(), at);
                }
            } else if let Some(start) = self.intervals.remove(&id) {
                tx.execute("UPDATE intervals SET ended=?1,seconds=?2,reason=?3 WHERE participant=?4 AND ended IS NULL",params![now,at.saturating_duration_since(start).as_secs_f64(),status,id])?;
            }
            if let Some(start) = self.intervals.get(&id) {
                tx.execute(
                    "UPDATE intervals SET seconds=?1 WHERE participant=?2 AND ended IS NULL",
                    params![at.saturating_duration_since(*start).as_secs_f64(), id],
                )?;
            }
        }
        if s.state == lancast_core::MediaState::Ended {
            tx.execute(
                "UPDATE sessions SET ended=?1,status='Ended' WHERE id=?2",
                params![now, sid],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn history(&self) -> Result<Vec<History>> {
        let mut q = self.db.prepare(
            "SELECT id,title,started,status FROM sessions ORDER BY started DESC LIMIT 100",
        )?;
        Ok(q.query_map([], |r| {
            Ok(History {
                id: r.get(0)?,
                title: r.get(1)?,
                started: r.get(2)?,
                status: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn export_csv(&self, path: &Path) -> Result<()> {
        let mut options = fs::OpenOptions::new();
        options.create(true).truncate(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        let mut w = csv::Writer::from_writer(file);
        w.write_record([
            "Session ID",
            "Session title",
            "Full name",
            "Computer (reported)",
            "LAN IP",
            "First admission",
            "Last leave",
            "Connected seconds",
            "Final status",
        ])?;
        let mut q=self.db.prepare("SELECT s.id,s.title,p.name,p.computer,p.ip,MIN(i.started),MAX(i.ended),COALESCE(SUM(i.seconds),0),p.status FROM participants p JOIN sessions s ON s.id=p.session JOIN intervals i ON i.participant=p.id GROUP BY p.id ORDER BY s.started,p.first_join")?;
        let rows = q.query_map([], |r| {
            Ok(vec![
                r.get::<_, String>(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                format!("{:.3}", r.get::<_, f64>(7)?),
                r.get(8)?,
            ])
        })?;
        for row in rows {
            w.write_record(row?.iter().map(|s| csv_safe(s)))?;
        }
        w.flush()?;
        Ok(())
    }
    pub fn retention_days(&self) -> Result<u32> {
        Ok(self.db.query_row(
            "SELECT value FROM settings WHERE key='retention_days'",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn set_retention(&mut self, days: u32) -> Result<()> {
        if ![0, 30, 90].contains(&days) {
            bail!("Choose manual retention, 30 days or 90 days.");
        }
        self.db.execute(
            "UPDATE settings SET value=?1 WHERE key='retention_days'",
            [days],
        )?;
        self.apply_retention()
    }
    pub fn apply_retention(&mut self) -> Result<()> {
        let days = self.retention_days()?;
        if days > 0 {
            let cutoff = (Utc::now() - chrono::Duration::days(i64::from(days))).to_rfc3339();
            self.db.execute(
                "DELETE FROM sessions WHERE ended IS NOT NULL AND ended<?1",
                [cutoff],
            )?;
        }
        Ok(())
    }
    /// Fixed event codes only: no names, passwords, access codes, tokens or SDP.
    pub fn event(&self, code: &'static str) -> Result<()> {
        use std::io::Write;
        let path = self.dir.join("diagnostics.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 1_048_576) {
            let _ = fs::remove_file(self.dir.join("diagnostics.log.2"));
            let old = self.dir.join("diagnostics.log.1");
            if old.exists() {
                fs::rename(&old, self.dir.join("diagnostics.log.2"))?;
            }
            fs::rename(&path, old)?;
        }
        let mut options = fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        writeln!(
            options.open(path)?,
            "{{\"utc\":\"{}\",\"event\":\"{}\"}}",
            Utc::now().to_rfc3339(),
            code
        )?;
        Ok(())
    }
    pub fn delete_history(&mut self) -> Result<()> {
        if !self.intervals.is_empty() {
            bail!("End the session before deleting history.");
        }
        self.db.execute("DELETE FROM sessions", [])?;
        self.db
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
        Ok(())
    }
}
pub fn csv_safe(s: &str) -> String {
    if s.trim_start()
        .starts_with(['=', '+', '-', '@', '\t', '\r', '\n'])
        || s.starts_with(['\t', '\r', '\n'])
    {
        format!("'{s}")
    } else {
        s.into()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formula_injection_is_neutralized() {
        for s in ["=1+1", "  @SUM(1)", "+x", "-x", "\tfoo", "\rfoo"] {
            assert!(csv_safe(s).starts_with('\''));
        }
        assert_eq!(csv_safe("李"), "李");
    }
    #[test]
    fn schema_and_crash_recovery_and_trust() {
        let dir = std::env::temp_dir().join(format!("lancast-store-{}", uuid::Uuid::new_v4()));
        {
            let s = Store::open(dir.clone()).unwrap();
            s.setup_admin("admin", "test hash").unwrap();
            assert!(s.setup_admin("other", "hash").is_err());
            s.remember("192.168.1.1:47100", "AA").unwrap();
            assert_eq!(s.trusted("192.168.1.1:47100").unwrap(), Some("AA".into()));
            s.db.execute(
                "INSERT INTO sessions VALUES ('test','Lesson','2026-01-01',NULL,'Open')",
                [],
            )
            .unwrap();
        }
        {
            let s = Store::open(dir.clone()).unwrap();
            assert_eq!(s.history().unwrap()[0].status, "Interrupted");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod attendance_tests {
    use super::*;
    use lancast_core::*;
    #[test]
    fn transition_timestamps_preserve_reconnect_gaps_and_one_person() {
        let dir = std::env::temp_dir().join(format!("lancast-attendance-{}", uuid::Uuid::new_v4()));
        let mut store = Store::open(dir.clone()).unwrap();
        let sid = SessionId(uuid::Uuid::new_v4());
        let summary = SessionSummary {
            id: sid,
            config: SessionConfig {
                title: "Test, quoted lesson".into(),
                ..Default::default()
            },
            state: MediaState::Lobby,
            locked: false,
            code_required: false,
            admitted: 1,
            generation: 1,
        };
        let utc = Utc::now();
        let at = Instant::now();
        let mut person = Participant {
            id: ParticipantId(uuid::Uuid::new_v4()),
            name: "=SUM(1,2)".into(),
            computer: "Lab, PC".into(),
            os: "Linux".into(),
            ip: "192.168.1.2".parse().unwrap(),
            joined: utc,
            status: ParticipantStatus::Connected,
        };
        for seconds in [0, 3, 5] {
            store
                .sync_session_at(
                    &summary,
                    &[person.clone()],
                    at + std::time::Duration::from_secs(seconds),
                    utc + chrono::Duration::seconds(seconds as i64),
                )
                .unwrap();
        }
        person.status = ParticipantStatus::Reconnecting;
        store
            .sync_session_at(
                &summary,
                &[person.clone()],
                at + std::time::Duration::from_secs(10),
                utc + chrono::Duration::seconds(10),
            )
            .unwrap();
        person.status = ParticipantStatus::Connected;
        store
            .sync_session_at(
                &summary,
                &[person.clone()],
                at + std::time::Duration::from_secs(20),
                utc + chrono::Duration::seconds(20),
            )
            .unwrap();
        person.status = ParticipantStatus::Left;
        store
            .sync_session_at(
                &summary,
                &[person],
                at + std::time::Duration::from_secs(25),
                utc + chrono::Duration::seconds(25),
            )
            .unwrap();
        let count: i64 = store
            .db
            .query_row("SELECT COUNT(*) FROM participants", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
        let total: f64 = store
            .db
            .query_row("SELECT SUM(seconds) FROM intervals", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total, 15.0);
        let csv = dir.join("attendance.csv");
        store.export_csv(&csv).unwrap();
        let content = fs::read_to_string(csv).unwrap();
        assert!(content.contains("'="));
        assert!(content.contains("15.000"));
        assert!(content.contains("\"Lab, PC\""));
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
}
