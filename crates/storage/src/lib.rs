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
        let mut db = Connection::open(dir.join("lancast.sqlite3"))?;
        // SQLite derives the WAL/SHM modes from the main file when creating them.
        protect_file(&dir.join("lancast.sqlite3"))?;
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
        let recovery = db.transaction()?;
        recovery.execute(
            "UPDATE participants SET status='Interrupted' WHERE status IN ('Pending','Connected','Reconnecting') AND session IN (SELECT id FROM sessions WHERE ended IS NULL OR status='Interrupted')",
            [],
        )?;
        recovery.execute(
            "UPDATE sessions SET status='Interrupted',ended=?1 WHERE ended IS NULL",
            [&now],
        )?;
        recovery.execute(
            "UPDATE intervals SET ended=?1,reason='Interrupted' WHERE ended IS NULL",
            [&now],
        )?;
        recovery.commit()?;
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
        // A rolled-back write must also roll back the monotonic timing state.
        let mut intervals = self.intervals.clone();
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
                if !intervals.contains_key(&id) {
                    tx.execute(
                        "INSERT INTO intervals (participant,started) VALUES (?1,?2)",
                        params![id, now],
                    )?;
                    intervals.insert(id.clone(), at);
                }
            } else if let Some(start) = intervals.remove(&id) {
                tx.execute("UPDATE intervals SET ended=?1,seconds=?2,reason=?3 WHERE participant=?4 AND ended IS NULL",params![now,at.saturating_duration_since(start).as_secs_f64(),status,id])?;
            }
            if let Some(start) = intervals.get(&id) {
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
        self.intervals = intervals;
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
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let temporary = parent.join(format!(".lancast-export-{}.tmp", uuid::Uuid::new_v4()));
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&temporary)?;
        let cleanup = TemporaryExport(temporary);
        protect_file(&cleanup.0)?;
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
        w.get_ref().sync_all()?;
        drop(w);
        // Same-directory rename preserves the old report until every write succeeds.
        fs::rename(&cleanup.0, path)?;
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
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE settings SET value=?1 WHERE key='retention_days'",
            [days],
        )?;
        if days > 0 {
            let cutoff = (Utc::now() - chrono::Duration::days(i64::from(days))).to_rfc3339();
            tx.execute(
                "DELETE FROM sessions WHERE ended IS NOT NULL AND ended<?1",
                [cutoff],
            )?;
        }
        tx.commit()?;
        Ok(())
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
        for name in ["diagnostics.log", "diagnostics.log.1", "diagnostics.log.2"] {
            let existing = self.dir.join(name);
            if existing.exists() {
                protect_file(&existing)?;
            }
        }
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
        let mut file = options.open(&path)?;
        protect_file(&path)?;
        writeln!(
            file,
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
struct TemporaryExport(PathBuf);
impl Drop for TemporaryExport {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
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

#[cfg(test)]
mod failure_tests {
    use super::*;
    use lancast_core::*;
    fn fixture() -> (Store, SessionSummary, Participant) {
        let dir =
            std::env::temp_dir().join(format!("lancast-storage-failure-{}", uuid::Uuid::new_v4()));
        let store = Store::open(dir).unwrap();
        let summary = SessionSummary {
            id: SessionId(uuid::Uuid::new_v4()),
            config: SessionConfig {
                title: "Failure fixture".into(),
                ..Default::default()
            },
            state: MediaState::Lobby,
            locked: false,
            code_required: false,
            admitted: 1,
            generation: 1,
        };
        let person = Participant {
            id: ParticipantId(uuid::Uuid::new_v4()),
            name: "Private fixture participant".into(),
            computer: "Fixture computer".into(),
            os: "Linux".into(),
            ip: "192.168.1.2".parse().unwrap(),
            joined: Utc::now(),
            status: ParticipantStatus::Connected,
        };
        (store, summary, person)
    }
    fn fail_updates(store: &Store) {
        store.db.execute_batch("CREATE TRIGGER failed_write BEFORE UPDATE ON intervals BEGIN SELECT RAISE(ABORT, 'injected storage write failure'); END;").unwrap();
    }
    fn cleanup(store: Store) {
        let dir = store.dir.clone();
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn rolled_back_admission_can_retry_without_losing_attendance() {
        let (mut store, summary, person) = fixture();
        let at = Instant::now();
        let utc = Utc::now();
        fail_updates(&store);
        assert!(
            store
                .sync_session_at(&summary, std::slice::from_ref(&person), at, utc)
                .is_err()
        );
        store
            .db
            .execute_batch("DROP TRIGGER failed_write;")
            .unwrap();
        store
            .sync_session_at(&summary, std::slice::from_ref(&person), at, utc)
            .unwrap();
        let mut left = person;
        left.status = ParticipantStatus::Left;
        store
            .sync_session_at(
                &summary,
                &[left],
                at + std::time::Duration::from_secs(5),
                utc + chrono::Duration::seconds(5),
            )
            .unwrap();
        let result: (i64, f64) = store
            .db
            .query_row(
                "SELECT COUNT(*),COALESCE(SUM(seconds),0) FROM intervals",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            result,
            (1, 5.0),
            "Retry must persist the person and one complete interval after rollback"
        );
        cleanup(store);
    }
    #[test]
    fn rolled_back_disconnect_preserves_the_active_interval() {
        let (mut store, summary, mut person) = fixture();
        let at = Instant::now();
        let utc = Utc::now();
        store
            .sync_session_at(&summary, std::slice::from_ref(&person), at, utc)
            .unwrap();
        fail_updates(&store);
        person.status = ParticipantStatus::Left;
        assert!(
            store
                .sync_session_at(
                    &summary,
                    std::slice::from_ref(&person),
                    at + std::time::Duration::from_secs(5),
                    utc + chrono::Duration::seconds(5)
                )
                .is_err()
        );
        store
            .db
            .execute_batch("DROP TRIGGER failed_write;")
            .unwrap();
        store
            .sync_session_at(
                &summary,
                &[person],
                at + std::time::Duration::from_secs(5),
                utc + chrono::Duration::seconds(5),
            )
            .unwrap();
        let result: (i64, f64) = store
            .db
            .query_row(
                "SELECT COUNT(*) FILTER(WHERE ended IS NULL),SUM(seconds) FROM intervals",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            result,
            (0, 5.0),
            "Retry must close the original interval, retaining its duration"
        );
        cleanup(store);
    }
    #[test]
    fn failed_export_preserves_the_previous_csv() {
        let (store, _, _) = fixture();
        let path = store.dir.join("attendance.csv");
        fs::write(&path, b"previous valid export\n").unwrap();
        store
            .db
            .execute_batch("ALTER TABLE participants RENAME TO unavailable_participants;")
            .unwrap();
        assert!(store.export_csv(&path).is_err());
        assert_eq!(
            fs::read(&path).unwrap(),
            b"previous valid export\n",
            "An export failure must not destroy the previous report"
        );
        cleanup(store);
    }
    #[test]
    fn failed_retention_change_does_not_save_an_unapplied_policy() {
        let (mut store, summary, _) = fixture();
        store.sync_session(&summary, &[]).unwrap();
        store
            .db
            .execute("UPDATE sessions SET ended='2000-01-01T00:00:00+00:00'", [])
            .unwrap();
        store.db.execute_batch("CREATE TRIGGER failed_retention BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT, 'injected deletion failure'); END;").unwrap();
        assert!(store.set_retention(30).is_err());
        assert_eq!(
            store.retention_days().unwrap(),
            0,
            "The saved policy must match the failed operation's visible result"
        );
        cleanup(store);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod kernel_failure_tests {
    use super::*;
    use std::io::Write;
    #[test]
    #[ignore = "requires a bounded tmpfs in a private mount namespace"]
    fn read_only_startup_preserves_existing_data() {
        let root = PathBuf::from(std::env::var("LANCAST_STORAGE_TMPFS").unwrap());
        let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap();
        assert!(
            mounts
                .lines()
                .any(|l| l.contains(&format!(" {} ", root.display())) && l.contains(" - tmpfs "))
        );
        let dir = root.join("read-only-profile");
        let store = Store::open(dir.clone()).unwrap();
        store
            .setup_admin("existing fixture account", "existing protected hash")
            .unwrap();
        store
            .remember("10.77.0.1:47100", "existing protected pin")
            .unwrap();
        drop(store);
        let before = fs::read(dir.join("lancast.sqlite3")).unwrap();
        assert!(
            std::process::Command::new("mount")
                .arg("--bind")
                .arg(&dir)
                .arg(&dir)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            std::process::Command::new("mount")
                .args(["-o", "remount,bind,ro"])
                .arg(&dir)
                .status()
                .unwrap()
                .success()
        );
        let error = Store::open(dir.clone()).err().unwrap();
        assert!(error.to_string().contains("Read-only"), "{error:#}");
        assert_eq!(fs::read(dir.join("lancast.sqlite3")).unwrap(), before);
        assert!(
            std::process::Command::new("umount")
                .arg(&dir)
                .status()
                .unwrap()
                .success()
        );
        let reopened = Store::open(dir).unwrap();
        assert_eq!(
            reopened.admin().unwrap().unwrap().0,
            "existing fixture account"
        );
        assert_eq!(
            reopened.trusted("10.77.0.1:47100").unwrap().unwrap(),
            "existing protected pin"
        );
        println!(
            "PASS actual EROFS startup refuses writes and preserves the existing account and trust"
        );
    }
    #[test]
    #[ignore = "requires a bounded tmpfs in a private mount namespace"]
    fn disk_full_rolls_back_and_preserves_export() {
        let root = PathBuf::from(std::env::var("LANCAST_STORAGE_TMPFS").unwrap());
        let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap();
        assert!(
            mounts
                .lines()
                .any(|l| l.contains(&format!(" {} ", root.display())) && l.contains(" - tmpfs "))
        );
        let store = Store::open(root.join("profile")).unwrap();
        store.setup_admin("fixture", "fixture hash").unwrap();
        let report = root.join("attendance.csv");
        fs::write(&report, b"previous report\n").unwrap();
        let mut filler = fs::File::create(root.join("filler")).unwrap();
        let bytes = [0u8; 4096];
        loop {
            if let Err(error) = filler.write_all(&bytes) {
                assert_eq!(error.raw_os_error(), Some(28));
                break;
            }
        }
        let error = store
            .remember("10.77.0.1:47100", &"A".repeat(400_000))
            .unwrap_err();
        assert!(
            error.to_string().contains("full"),
            "Expected SQLite FULL, got {error:#}"
        );
        assert!(store.export_csv(&report).is_err());
        assert_eq!(fs::read(&report).unwrap(), b"previous report\n");
        fs::remove_file(root.join("filler")).unwrap();
        drop(filler);
        store
            .remember("10.77.0.1:47100", &"A".repeat(400_000))
            .unwrap();
        assert_eq!(store.admin().unwrap().unwrap().0, "fixture");
        store.export_csv(&report).unwrap();
        assert!(
            fs::read_to_string(&report)
                .unwrap()
                .starts_with("Session ID")
        );
        assert!(!fs::read_dir(&root).unwrap().any(|p| {
            p.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".lancast-export-")
        }));
        println!(
            "PASS actual ENOSPC preserves prior CSV and account; writes resume after freeing the bounded test volume"
        );
    }
}

#[cfg(all(test, unix))]
mod privacy_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn logs_rotate_privately_and_history_deletion_preserves_account_and_trust() {
        let dir = std::env::temp_dir().join(format!("lancast-privacy-{}", uuid::Uuid::new_v4()));
        let mut store = Store::open(dir.clone()).unwrap();
        for name in [
            "lancast.sqlite3",
            "lancast.sqlite3-wal",
            "lancast.sqlite3-shm",
        ] {
            assert_eq!(
                fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o777,
                0o600,
                "{name}"
            );
        }

        store
            .setup_admin("private account", "private password hash")
            .unwrap();
        store
            .remember("192.168.1.2:47100", "private fingerprint")
            .unwrap();
        store.db.execute("INSERT INTO sessions VALUES ('fixture','private session title','2026-01-01','2026-01-02','Ended')", []).unwrap();
        store.event("application_started").unwrap();
        for _ in 0..3 {
            let log = dir.join("diagnostics.log");
            fs::OpenOptions::new()
                .write(true)
                .open(&log)
                .unwrap()
                .set_len(1_048_577)
                .unwrap();
            fs::set_permissions(&log, fs::Permissions::from_mode(0o644)).unwrap();
            store.event("command_failed").unwrap();
        }
        for name in ["diagnostics.log", "diagnostics.log.1", "diagnostics.log.2"] {
            let path = dir.join(name);
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
            let bytes = fs::read(path).unwrap();
            assert!(bytes.len() < 1_049_000);
            for secret in [
                "private account",
                "private password hash",
                "private fingerprint",
                "private session title",
                "192.168.1.2",
            ] {
                assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
            }
        }
        store.delete_history().unwrap();
        assert!(store.history().unwrap().is_empty());
        assert_eq!(store.admin().unwrap().unwrap().0, "private account");
        assert_eq!(
            store.trusted("192.168.1.2:47100").unwrap().unwrap(),
            "private fingerprint"
        );
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod startup_failure_tests {
    use super::*;
    #[test]
    fn corrupt_or_newer_database_is_not_reset() {
        let root = std::env::temp_dir().join(format!("lancast-bad-db-{}", uuid::Uuid::new_v4()));
        protect_dir(&root).unwrap();
        let path = root.join("lancast.sqlite3");
        fs::write(&path, b"unreadable existing database fixture").unwrap();
        assert!(Store::open(root.clone()).is_err());
        assert_eq!(
            fs::read(&path).unwrap(),
            b"unreadable existing database fixture"
        );
        fs::remove_file(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA user_version=999; CREATE TABLE preserved(value TEXT); INSERT INTO preserved VALUES ('fixture');").unwrap();
        drop(db);
        let before = fs::read(&path).unwrap();
        assert!(
            Store::open(root.clone())
                .err()
                .unwrap()
                .to_string()
                .contains("newer LANCast")
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod interrupted_status_tests {
    use super::*;
    #[test]
    fn recovery_marks_only_unfinished_participants_interrupted() {
        let dir = std::env::temp_dir().join(format!(
            "lancast-interrupted-status-{}",
            uuid::Uuid::new_v4()
        ));
        let store = Store::open(dir.clone()).unwrap();
        store.db.execute_batch("INSERT INTO sessions VALUES ('crash','Fixture','2026-01-01',NULL,'Open');
INSERT INTO participants VALUES ('active','crash','Active','Fixture','192.168.1.2','2026-01-01','Connected');
INSERT INTO participants VALUES ('left','crash','Left','Fixture','192.168.1.2','2026-01-01','Left');
INSERT INTO intervals(participant,started,seconds) VALUES ('active','2026-01-01',12.5);
INSERT INTO intervals(participant,started,ended,seconds,reason) VALUES ('left','2026-01-01','2026-01-02',7.0,'Left');").unwrap();
        drop(store);
        let store = Store::open(dir.clone()).unwrap();
        let statuses = store
            .db
            .prepare("SELECT id,status FROM participants ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(
            statuses,
            vec![
                ("active".into(), "Interrupted".into()),
                ("left".into(), "Left".into())
            ]
        );
        store.export_csv(&dir.join("recovered.csv")).unwrap();
        let rows = csv::Reader::from_path(dir.join("recovered.csv"))
            .unwrap()
            .records()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            rows.iter()
                .any(|r| &r[2] == "Active" && &r[7] == "12.500" && &r[8] == "Interrupted")
        );
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
}
