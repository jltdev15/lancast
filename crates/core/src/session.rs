use crate::auth::AdminPermit;
use chrono::{DateTime, Utc};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::Ipv4Addr,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use thiserror::Error;
use uuid::Uuid;

pub const MAX_PARTICIPANTS: usize = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub Uuid);
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ParticipantId(pub Uuid);
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaState {
    Created,
    Lobby,
    Sharing,
    Paused,
    Ended,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Low,
    Balanced,
    High,
}
impl Quality {
    pub const ALL: [Self; 3] = [Self::Low, Self::Balanced, Self::High];
    pub fn dimensions(self) -> (u32, u32, u32, u32) {
        match self {
            Self::Low => (1280, 720, 12, 1_000_000),
            Self::Balanced => (1280, 720, 18, 2_000_000),
            Self::High => (1920, 1080, 25, 4_000_000),
        }
    }
}
impl std::fmt::Display for Quality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::Low => "Low bandwidth",
                Self::Balanced => "Balanced",
                Self::High => "High clarity",
            }
        )
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionConfig {
    pub title: String,
    pub description: String,
    pub approval: bool,
    pub max_participants: usize,
    pub quality: Quality,
}
impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            approval: true,
            max_participants: 5,
            quality: Quality::Balanced,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParticipantStatus {
    Pending,
    Connected,
    Reconnecting,
    Rejected,
    Removed,
    Left,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Participant {
    pub id: ParticipantId,
    pub name: String,
    pub computer: String,
    pub os: String,
    pub ip: Ipv4Addr,
    pub joined: DateTime<Utc>,
    pub status: ParticipantStatus,
}
struct Admission {
    public: Participant,
    token_hash: Option<[u8; 32]>,
    issued: Instant,
    seen: Instant,
    disconnected: Option<Instant>,
    connection: Uuid,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSummary {
    pub id: SessionId,
    pub config: SessionConfig,
    pub state: MediaState,
    pub locked: bool,
    pub code_required: bool,
    pub admitted: usize,
    pub generation: u64,
}
/// Debug deliberately redacts the bearer secret.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credential {
    pub participant: ParticipantId,
    pub token: String,
}
impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential")
            .field("participant", &self.participant)
            .finish_non_exhaustive()
    }
}
#[derive(Debug, Error, Clone, Serialize, Deserialize)]
pub enum SessionError {
    #[error("Open a session lobby before accepting viewers.")]
    NoSession,
    #[error(
        "Enter a name containing visible characters, up to 120 characters, without control characters."
    )]
    InvalidName,
    #[error("The session is locked.")]
    Locked,
    #[error("The session is full.")]
    Full,
    #[error("The access code is incorrect.")]
    WrongCode,
    #[error("Access is denied or the admission credential has expired.")]
    Denied,
    #[error("This action is unavailable in the current session state.")]
    Transition,
    #[error(
        "Use a title up to 100 characters, a description up to 500, and a participant limit from 1 to {max}.",
        max = MAX_PARTICIPANTS
    )]
    InvalidConfig,
    #[error("Too many pending requests. Try again later.")]
    PendingLimit,
    #[error("That participant is no longer waiting.")]
    NotPending,
}
pub fn full_name(input: &str) -> Result<String, SessionError> {
    if input.chars().any(char::is_control) || input.chars().count() > 120 {
        return Err(SessionError::InvalidName);
    }
    let name = input.split_whitespace().collect::<Vec<_>>().join(" ");
    if !name.chars().any(|c| c.is_alphanumeric()) {
        return Err(SessionError::InvalidName);
    }
    Ok(name)
}
pub fn random_secret() -> String {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    hex::encode(b)
}
pub fn access_code() -> String {
    let mut b = [0u8; 8];
    OsRng.fill_bytes(&mut b);
    hex::encode(b)
}
fn digest(s: &str) -> [u8; 32] {
    Sha256::digest(s.as_bytes()).into()
}
pub struct Session {
    summary: SessionSummary,
    code_hash: Option<[u8; 32]>,
    people: HashMap<ParticipantId, Admission>,
}
impl Session {
    pub fn create(
        _: &AdminPermit,
        mut config: SessionConfig,
        code: Option<&str>,
    ) -> Result<Self, SessionError> {
        config.title = config.title.trim().into();
        config.description = config.description.trim().into();
        if config.title.is_empty()
            || config.title.chars().count() > 100
            || config.title.chars().any(char::is_control)
            || config.description.chars().count() > 500
            || !(1..=MAX_PARTICIPANTS).contains(&config.max_participants)
        {
            return Err(SessionError::InvalidConfig);
        }
        Ok(Self {
            summary: SessionSummary {
                id: SessionId(Uuid::new_v4()),
                config,
                state: MediaState::Created,
                locked: false,
                code_required: code.is_some(),
                admitted: 0,
                generation: 0,
            },
            code_hash: code.map(digest),
            people: HashMap::new(),
        })
    }
    pub fn summary(&self) -> SessionSummary {
        let mut s = self.summary.clone();
        s.admitted = self
            .people
            .values()
            .filter(|a| {
                matches!(
                    a.public.status,
                    ParticipantStatus::Connected | ParticipantStatus::Reconnecting
                )
            })
            .count();
        s
    }
    pub fn participants(&self) -> Vec<Participant> {
        let mut v: Vec<_> = self.people.values().map(|a| a.public.clone()).collect();
        v.sort_by_key(|p| p.joined);
        v
    }
    pub fn transition(&mut self, _: &AdminPermit, next: MediaState) -> Result<(), SessionError> {
        use MediaState::*;
        if !matches!(
            (self.summary.state, next),
            (Created, Lobby)
                | (Lobby, Sharing)
                | (Sharing, Paused)
                | (Paused, Sharing)
                | (Sharing, Lobby)
                | (Paused, Lobby)
                | (Created, Ended)
                | (Lobby, Ended)
                | (Sharing, Ended)
                | (Paused, Ended)
        ) {
            return Err(SessionError::Transition);
        }
        self.summary.state = next;
        self.summary.generation += 1;
        if next == Ended {
            for a in self.people.values_mut() {
                a.token_hash = None;
                if matches!(
                    a.public.status,
                    ParticipantStatus::Connected
                        | ParticipantStatus::Reconnecting
                        | ParticipantStatus::Pending
                ) {
                    a.public.status = ParticipantStatus::Left;
                }
            }
        }
        Ok(())
    }
    pub fn fail_closed(&mut self) {
        self.summary.state = MediaState::Ended;
        self.summary.generation += 1;
        for a in self.people.values_mut() {
            a.token_hash = None;
            if matches!(
                a.public.status,
                ParticipantStatus::Connected
                    | ParticipantStatus::Reconnecting
                    | ParticipantStatus::Pending
            ) {
                a.public.status = ParticipantStatus::Left;
            }
        }
    }
    pub fn set_locked(&mut self, _: &AdminPermit, value: bool) {
        self.summary.locked = value;
    }
    pub fn join(
        &mut self,
        connection: Uuid,
        name: &str,
        computer: &str,
        os: &str,
        ip: Ipv4Addr,
        code: Option<&str>,
    ) -> Result<ParticipantId, SessionError> {
        if !matches!(
            self.summary.state,
            MediaState::Lobby | MediaState::Sharing | MediaState::Paused
        ) {
            return Err(SessionError::NoSession);
        }
        if self.summary.locked {
            return Err(SessionError::Locked);
        }
        let name = full_name(name)?;
        if self
            .code_hash
            .is_some_and(|h| !bool::from(h.ct_eq(&digest(code.unwrap_or_default()))))
        {
            return Err(SessionError::WrongCode);
        }
        if self.summary().admitted >= self.summary.config.max_participants {
            return Err(SessionError::Full);
        }
        if self
            .people
            .values()
            .filter(|a| a.public.status == ParticipantStatus::Pending)
            .count()
            >= 32
            || self.people.len() >= 1024
        {
            return Err(SessionError::PendingLimit);
        }
        let id = ParticipantId(Uuid::new_v4());
        let now = Instant::now();
        self.people.insert(
            id,
            Admission {
                public: Participant {
                    id,
                    name,
                    computer: clean_metadata(computer),
                    os: clean_metadata(os),
                    ip,
                    joined: Utc::now(),
                    status: ParticipantStatus::Pending,
                },
                token_hash: None,
                issued: now,
                seen: now,
                disconnected: None,
                connection,
            },
        );
        Ok(id)
    }
    pub fn approve(
        &mut self,
        _: &AdminPermit,
        id: ParticipantId,
    ) -> Result<Credential, SessionError> {
        self.admit(id)
    }
    pub fn auto_approve(&mut self, id: ParticipantId) -> Result<Credential, SessionError> {
        if self.summary.config.approval {
            return Err(SessionError::Denied);
        }
        self.admit(id)
    }
    fn admit(&mut self, id: ParticipantId) -> Result<Credential, SessionError> {
        if self.summary.locked {
            return Err(SessionError::Locked);
        }
        if !matches!(
            self.summary.state,
            MediaState::Lobby | MediaState::Sharing | MediaState::Paused
        ) {
            return Err(SessionError::NoSession);
        }
        if self.summary().admitted >= self.summary.config.max_participants {
            return Err(SessionError::Full);
        }
        let a = self.people.get_mut(&id).ok_or(SessionError::Denied)?;
        if a.public.status != ParticipantStatus::Pending {
            return Err(SessionError::NotPending);
        }
        if a.issued.elapsed() > Duration::from_secs(120) {
            return Err(SessionError::NotPending);
        }
        let token = random_secret();
        a.token_hash = Some(digest(&token));
        a.public.status = ParticipantStatus::Connected;
        a.public.joined = Utc::now();
        a.issued = Instant::now();
        a.seen = Instant::now();
        Ok(Credential {
            participant: id,
            token,
        })
    }
    pub fn reject(&mut self, _: &AdminPermit, id: ParticipantId) {
        if let Some(a) = self.people.get_mut(&id) {
            a.public.status = ParticipantStatus::Rejected;
            a.token_hash = None;
        }
    }
    pub fn remove(&mut self, _: &AdminPermit, id: ParticipantId) {
        if let Some(a) = self.people.get_mut(&id) {
            a.public.status = ParticipantStatus::Removed;
            a.token_hash = None;
        }
    }
    pub fn check(&self, c: &Credential, connection: Uuid) -> Result<(), SessionError> {
        if self.summary.state == MediaState::Ended {
            return Err(SessionError::Denied);
        }
        let a = self
            .people
            .get(&c.participant)
            .ok_or(SessionError::Denied)?;
        if a.connection != connection
            || a.public.status != ParticipantStatus::Connected
            || a.issued.elapsed() > Duration::from_secs(7200)
            || !a
                .token_hash
                .is_some_and(|h| bool::from(h.ct_eq(&digest(&c.token))))
        {
            return Err(SessionError::Denied);
        }
        Ok(())
    }
    pub fn reconnect(
        &mut self,
        c: &Credential,
        connection: Uuid,
        ip: Ipv4Addr,
    ) -> Result<(), SessionError> {
        if self.summary.state == MediaState::Ended {
            return Err(SessionError::Denied);
        }
        let a = self
            .people
            .get_mut(&c.participant)
            .ok_or(SessionError::Denied)?;
        if a.public.status != ParticipantStatus::Reconnecting
            || a.disconnected
                .is_none_or(|d| d.elapsed() > Duration::from_secs(30))
            || a.issued.elapsed() > Duration::from_secs(7200)
            || !a
                .token_hash
                .is_some_and(|h| bool::from(h.ct_eq(&digest(&c.token))))
        {
            return Err(SessionError::Denied);
        }
        a.connection = connection;
        a.public.ip = ip;
        a.public.status = ParticipantStatus::Connected;
        a.disconnected = None;
        a.seen = Instant::now();
        Ok(())
    }
    pub fn heartbeat(&mut self, c: &Credential, connection: Uuid) -> Result<(), SessionError> {
        self.check(c, connection)?;
        if let Some(a) = self.people.get_mut(&c.participant) {
            a.seen = Instant::now();
        }
        Ok(())
    }
    pub fn disconnect(&mut self, id: ParticipantId, connection: Uuid, leave: bool) {
        if let Some(a) = self.people.get_mut(&id) {
            if a.connection != connection {
                return;
            }
            if matches!(
                a.public.status,
                ParticipantStatus::Connected | ParticipantStatus::Pending
            ) {
                a.public.status = if leave || a.public.status == ParticipantStatus::Pending {
                    ParticipantStatus::Left
                } else {
                    ParticipantStatus::Reconnecting
                };
                a.disconnected = Some(Instant::now());
                if leave {
                    a.token_hash = None;
                }
            }
        }
    }
    pub fn expire(&mut self) {
        for a in self.people.values_mut() {
            let expired = match a.public.status {
                ParticipantStatus::Connected => {
                    a.seen.elapsed() > Duration::from_secs(12)
                        || a.issued.elapsed() > Duration::from_secs(7200)
                }
                ParticipantStatus::Reconnecting => {
                    a.disconnected
                        .is_none_or(|t| t.elapsed() > Duration::from_secs(30))
                        || a.issued.elapsed() > Duration::from_secs(7200)
                }
                ParticipantStatus::Pending => a.issued.elapsed() > Duration::from_secs(120),
                _ => false,
            };
            if expired {
                a.token_hash = None;
                if matches!(
                    a.public.status,
                    ParticipantStatus::Connected
                        | ParticipantStatus::Reconnecting
                        | ParticipantStatus::Pending
                ) {
                    a.public.status = ParticipantStatus::Left;
                }
            }
        }
    }
}
fn clean_metadata(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(80).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{AuthGate, hash_password};
    fn permit() -> AdminPermit {
        let h = hash_password("password for tests").unwrap();
        let mut g = AuthGate::new(true);
        g.login("a", "password for tests", "a", &h).unwrap();
        g.permit().unwrap()
    }
    #[test]
    fn admission_revocation_lifecycle_and_locked_reconnect() {
        let p = permit();
        let mut c = SessionConfig {
            title: "Class".into(),
            max_participants: 1,
            ..Default::default()
        };
        let mut s = Session::create(&p, c.clone(), Some("secret")).unwrap();
        let conn = Uuid::new_v4();
        let ip = "192.168.1.4".parse().unwrap();
        assert!(matches!(
            s.join(conn, "李", "pc", "Ubuntu", ip, Some("secret")),
            Err(SessionError::NoSession)
        ));
        s.transition(&p, MediaState::Lobby).unwrap();
        assert!(
            s.join(conn, "", "pc", "Ubuntu", ip, Some("secret"))
                .is_err()
        );
        assert!(matches!(
            s.join(conn, "李", "pc", "Ubuntu", ip, None),
            Err(SessionError::WrongCode)
        ));
        let id = s
            .join(conn, "李", "pc", "Ubuntu", ip, Some("secret"))
            .unwrap();
        assert!(s.auto_approve(id).is_err());
        let cred = s.approve(&p, id).unwrap();
        assert!(s.check(&cred, Uuid::new_v4()).is_err());
        assert!(matches!(
            s.join(conn, "Another", "pc", "Ubuntu", ip, Some("secret")),
            Err(SessionError::Full)
        ));
        s.disconnect(id, conn, false);
        s.set_locked(&p, true);
        let new = Uuid::new_v4();
        s.reconnect(&cred, new, ip).unwrap();
        s.check(&cred, new).unwrap();
        s.transition(&p, MediaState::Sharing).unwrap();
        s.transition(&p, MediaState::Paused).unwrap();
        s.transition(&p, MediaState::Lobby).unwrap();
        s.remove(&p, id);
        assert!(s.check(&cred, new).is_err());
        assert!(s.reconnect(&cred, new, ip).is_err());
        s.transition(&p, MediaState::Ended).unwrap();
        assert!(s.transition(&p, MediaState::Sharing).is_err());
        c.approval = false;
    }
    #[test]
    fn names_are_unicode_and_not_word_count_rules() {
        assert_eq!(full_name("  María   José  ").unwrap(), "María José");
        assert!(full_name("单名").is_ok());
        assert!(full_name("\u{200b}").is_err());
        assert!(full_name("A\nB").is_err());
    }
    #[test]
    fn atomic_approval_cap_with_pending_requests() {
        let p = permit();
        let mut s = Session::create(
            &p,
            SessionConfig {
                title: "Cap".into(),
                max_participants: 1,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        s.transition(&p, MediaState::Lobby).unwrap();
        let ip = "10.0.0.2".parse().unwrap();
        let a = s.join(Uuid::new_v4(), "A", "", "", ip, None).unwrap();
        let b = s.join(Uuid::new_v4(), "B", "", "", ip, None).unwrap();
        s.approve(&p, a).unwrap();
        assert!(matches!(s.approve(&p, b), Err(SessionError::Full)));
    }

    #[test]
    fn participant_limit_accepts_25_and_rejects_out_of_range_values() {
        let p = permit();
        for cap in [1, 10, 25] {
            assert!(
                Session::create(
                    &p,
                    SessionConfig {
                        title: "Capacity".into(),
                        max_participants: cap,
                        ..Default::default()
                    },
                    None,
                )
                .is_ok()
            );
        }
        for cap in [0, 26, usize::MAX] {
            assert!(matches!(
                Session::create(
                    &p,
                    SessionConfig {
                        title: "Capacity".into(),
                        max_participants: cap,
                        ..Default::default()
                    },
                    None,
                ),
                Err(SessionError::InvalidConfig)
            ));
        }
    }

    #[test]
    fn twenty_five_viewers_fill_the_session_and_reconnect_keeps_its_slot() {
        let p = permit();
        for approval in [true, false] {
            let mut s = Session::create(
                &p,
                SessionConfig {
                    title: "Class of 25".into(),
                    max_participants: 25,
                    approval,
                    ..Default::default()
                },
                None,
            )
            .unwrap();
            s.transition(&p, MediaState::Lobby).unwrap();
            let ip = "10.0.0.2".parse().unwrap();
            // Queue an extra request before approvals to exercise the admission-time cap.
            let waiting: Vec<_> = (0..26)
                .map(|i| {
                    let connection = Uuid::new_v4();
                    let id = s
                        .join(connection, &format!("Viewer {i}"), "", "", ip, None)
                        .unwrap();
                    (id, connection)
                })
                .collect();
            let mut credentials = Vec::new();
            for &(id, _) in &waiting[..25] {
                credentials.push(if approval {
                    s.approve(&p, id).unwrap()
                } else {
                    s.auto_approve(id).unwrap()
                });
            }
            let admit_extra = if approval {
                s.approve(&p, waiting[25].0)
            } else {
                s.auto_approve(waiting[25].0)
            };
            assert!(matches!(admit_extra, Err(SessionError::Full)));
            assert_eq!(s.summary().admitted, 25);
            assert!(matches!(
                s.join(Uuid::new_v4(), "Extra viewer", "", "", ip, None),
                Err(SessionError::Full)
            ));

            s.disconnect(waiting[0].0, waiting[0].1, false);
            assert_eq!(s.summary().admitted, 25);
            let replacement = Uuid::new_v4();
            s.reconnect(&credentials[0], replacement, ip).unwrap();
            s.check(&credentials[0], replacement).unwrap();
            assert_eq!(s.summary().admitted, 25);
            s.remove(&p, waiting[0].0);
            assert_eq!(s.summary().admitted, 24);
            if approval {
                s.approve(&p, waiting[25].0).unwrap();
            } else {
                s.auto_approve(waiting[25].0).unwrap();
            }
            assert_eq!(s.summary().admitted, 25);
        }
    }
}

#[cfg(test)]
mod expiry_tests {
    use super::*;
    use crate::auth::{AuthGate, hash_password};
    #[test]
    fn expired_reconnect_and_ended_credentials_are_rejected() {
        let hash = hash_password("test password longer").unwrap();
        let mut gate = AuthGate::new(true);
        gate.login("a", "test password longer", "a", &hash).unwrap();
        let p = gate.permit().unwrap();
        let mut s = Session::create(
            &p,
            SessionConfig {
                title: "Expiry".into(),
                approval: false,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        s.transition(&p, MediaState::Lobby).unwrap();
        let connection = Uuid::new_v4();
        let ip = "192.168.1.5".parse().unwrap();
        let id = s.join(connection, "Solo", "", "", ip, None).unwrap();
        let c = s.auto_approve(id).unwrap();
        s.disconnect(id, connection, false);
        s.people.get_mut(&id).unwrap().disconnected =
            Some(Instant::now() - Duration::from_secs(31));
        assert!(s.reconnect(&c, Uuid::new_v4(), ip).is_err());
        s.expire();
        assert!(s.people[&id].token_hash.is_none());
        s.fail_closed();
        assert!(s.check(&c, connection).is_err());
    }
}

#[cfg(test)]
#[path = "session_stress_tests.rs"]
mod stress_tests;
