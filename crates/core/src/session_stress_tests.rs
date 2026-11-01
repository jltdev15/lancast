use super::*;
use crate::auth::{AuthGate, hash_password};

fn fixture() -> (AdminPermit, Session) {
    let hash = hash_password("isolated stress fixture password").unwrap();
    let mut gate = AuthGate::new(true);
    gate.login(
        "fixture",
        "isolated stress fixture password",
        "fixture",
        &hash,
    )
    .unwrap();
    let permit = gate.permit().unwrap();
    let mut session = Session::create(
        &permit,
        SessionConfig {
            title: "Stress fixture".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    session.transition(&permit, MediaState::Lobby).unwrap();
    (permit, session)
}
#[test]
fn pending_deadline_is_enforced_even_before_housekeeping() {
    let (permit, mut session) = fixture();
    let id = session
        .join(
            Uuid::new_v4(),
            "Expired request",
            "",
            "",
            "10.77.0.2".parse().unwrap(),
            None,
        )
        .unwrap();
    session.people.get_mut(&id).unwrap().issued = Instant::now() - Duration::from_secs(121);
    assert!(
        session.approve(&permit, id).is_err(),
        "A stale pending request cannot be admitted between housekeeping ticks"
    );
    assert_eq!(session.summary().admitted, 0);
}

#[test]
fn credential_expiry_overrides_a_fresh_reconnect_grace() {
    let (permit, mut session) = fixture();
    let connection = Uuid::new_v4();
    let ip = "10.77.0.2".parse().unwrap();
    let id = session
        .join(connection, "Expiry fixture", "", "", ip, None)
        .unwrap();
    let credential = session.approve(&permit, id).unwrap();
    session.people.get_mut(&id).unwrap().issued = Instant::now() - Duration::from_secs(7201);
    assert!(session.check(&credential, connection).is_err());
    session.disconnect(id, connection, false);
    assert!(session.reconnect(&credential, Uuid::new_v4(), ip).is_err());
    session.expire();
    assert_eq!(
        session.summary().admitted,
        0,
        "Expired credentials must not reserve a reconnect slot"
    );
    assert!(session.people[&id].token_hash.is_none());
}

#[test]
fn repeated_reconnects_revoke_old_connections_and_end_rejects_every_token() {
    let (permit, mut session) = fixture();
    let ip = "10.77.0.2".parse().unwrap();
    let mut connection = Uuid::new_v4();
    let id = session
        .join(connection, "Reconnect fixture", "", "", ip, None)
        .unwrap();
    let credential = session.approve(&permit, id).unwrap();
    for _ in 0..1000 {
        let previous = connection;
        session.disconnect(id, previous, false);
        connection = Uuid::new_v4();
        session.reconnect(&credential, connection, ip).unwrap();
        assert!(session.check(&credential, previous).is_err());
        session.disconnect(id, previous, true);
        session.check(&credential, connection).unwrap();
        let mut forged = credential.clone();
        forged.token.replace_range(
            ..1,
            if forged.token.starts_with('0') {
                "1"
            } else {
                "0"
            },
        );
        assert!(session.check(&forged, connection).is_err());
        assert_eq!(session.summary().admitted, 1);
        assert_eq!(session.participants().len(), 1);
    }
    session.remove(&permit, id);
    assert!(session.reconnect(&credential, Uuid::new_v4(), ip).is_err());
    session.fail_closed();
    assert!(session.check(&credential, connection).is_err());
}
