use lancast_core::{
    auth::{AuthGate, hash_password},
    *,
};
use lancast_network::{
    adapters,
    client::{ClientHandle, JoinDetails},
    identity::{self, Identity},
    server::HostHandle,
};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    time::{sleep, timeout},
};

#[tokio::test]
#[ignore = "opens a real interface-bound LAN socket; run explicitly on an allowed private LAN"]
async fn tls_pairing_admission_revocation_and_stale_frame_clearing() {
    let scope = adapters()
        .unwrap()
        .into_iter()
        .next()
        .expect("Connect a physical Ethernet/Wi-Fi private LAN interface");
    let dir = std::env::temp_dir().join(format!("lancast-tls-{}", uuid::Uuid::new_v4()));
    let identity = Identity::load(&dir).unwrap();
    let h = hash_password("temporary integration password").unwrap();
    let mut gate = AuthGate::new(true);
    gate.login("test", "temporary integration password", "test", &h)
        .unwrap();
    let permit = gate.permit().unwrap();
    let mut s = Session::create(
        &permit,
        SessionConfig {
            title: "TLS integration test".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    s.transition(&permit, MediaState::Lobby).unwrap();
    let (frames, rx) = watch::channel(None);
    let host = HostHandle::start(&permit, s, &identity, scope.clone(), 0, rx)
        .await
        .unwrap();
    let address = std::net::SocketAddrV4::new(scope.address, host.port);
    assert_eq!(
        identity::inspect(&scope, address).await.unwrap(),
        identity.fingerprint
    );
    assert!(
        identity::connect(&scope, address, "UNAPPROVED FINGERPRINT".into())
            .await
            .is_err()
    );
    let mut client = ClientHandle::start(
        scope,
        address,
        identity.fingerprint.clone(),
        JoinDetails {
            name: "李 María".into(),
            computer: "test fixture".into(),
            os: "Linux test".into(),
            code: None,
        },
    );
    timeout(Duration::from_secs(5), async {
        loop {
            if client.status.borrow().message.contains("Approval pending") {
                break;
            }
            client.status.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(!client.status.borrow().admitted);
    assert!(client.frames.borrow().is_none());
    let id = {
        let mut inner = host.state.lock().unwrap();
        let id = inner.session.participants()[0].id;
        let c = inner.session.approve(&permit, id).unwrap();
        inner.approved.insert(id, c);
        id
    };
    host.changed();
    timeout(Duration::from_secs(5), async {
        loop {
            if client.status.borrow().admitted {
                break;
            }
            client.status.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    {
        host.state
            .lock()
            .unwrap()
            .session
            .transition(&permit, MediaState::Sharing)
            .unwrap();
    }
    host.changed();
    let generation = host.state.lock().unwrap().session.summary().generation;
    frames.send_replace(Some(Arc::new(EncodedFrame {
        sequence: 1,
        generation,
        width: 320,
        height: 240,
        fps: 12,
        keyframe: true,
        data: Arc::from([1u8, 2, 3].as_slice()),
    })));
    timeout(Duration::from_secs(5), async {
        loop {
            if client.frames.borrow().is_some() {
                break;
            }
            client.frames.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    {
        host.state
            .lock()
            .unwrap()
            .session
            .transition(&permit, MediaState::Paused)
            .unwrap();
    }
    host.changed();
    timeout(Duration::from_secs(5), async {
        loop {
            if client.status.borrow().state == MediaState::Paused {
                break;
            }
            client.status.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(client.frames.borrow().is_none());
    {
        host.state.lock().unwrap().session.remove(&permit, id);
    }
    host.changed();
    timeout(Duration::from_secs(5), async {
        loop {
            if client.status.borrow().finished {
                break;
            }
            client.status.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert!(!client.status.borrow().admitted);
    assert!(client.frames.borrow().is_none());
    client.leave().await;
    host.stop().await;
    sleep(Duration::from_millis(50)).await;
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
#[ignore = "requires multicast on an allowed physical private LAN interface"]
async fn scoped_mdns_advertisement_and_unregister() {
    use lancast_network::discovery::Discovery;
    let scope = adapters().unwrap().into_iter().next().expect("private LAN");
    let mut publisher = Discovery::new(scope.clone()).unwrap();
    let mut browser = Discovery::new(scope).unwrap();
    let s = SessionSummary {
        id: SessionId(uuid::Uuid::new_v4()),
        config: SessionConfig {
            title: format!("Discovery fixture {}", uuid::Uuid::new_v4()),
            ..Default::default()
        },
        state: MediaState::Lobby,
        locked: false,
        code_required: false,
        admitted: 0,
        generation: 1,
    };
    publisher.advertise(&s, 47100).unwrap();
    let key = timeout(Duration::from_secs(10), async {
        loop {
            browser.poll();
            if let Some(found) = browser.found.values().find(|f| f.title == s.config.title) {
                break found.key.clone();
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    publisher.remove_advertisement();
    timeout(Duration::from_secs(10), async {
        loop {
            browser.poll();
            if !browser.found.contains_key(&key) {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
}
