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
    let mut collision = Session::create(
        &permit,
        SessionConfig {
            title: "Port collision fixture".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    collision.transition(&permit, MediaState::Lobby).unwrap();
    assert!(
        HostHandle::start(
            &permit,
            collision,
            &identity,
            scope.clone(),
            host.port,
            frames.subscribe()
        )
        .await
        .is_err(),
        "Address reuse must not allow a second active listener on the same endpoint"
    );
    assert_eq!(
        identity::inspect(&scope, address).await.unwrap(),
        identity.fingerprint
    );
    assert!(
        identity::connect(&scope, address, "UNAPPROVED FINGERPRINT".into())
            .await
            .is_err()
    );
    // A correctly pinned connection is still unapproved. It must not create a
    // WebRTC peer or receive an SDP offer by sending an answer in the lobby.
    {
        use lancast_network::wire::{self, Packet};
        use lancast_protocol::{ClientMessage, Envelope, ServerMessage};
        let tls = identity::connect(&scope, address, identity.fingerprint.clone())
            .await
            .unwrap();
        let (r, mut w) = tokio::io::split(tls);
        let mut reader = wire::Reader::new(r, false);
        wire::control(&mut w, &Envelope::new(None, ClientMessage::Summary {}))
            .await
            .unwrap();
        let Packet::Control(bytes) = reader.next().await.unwrap() else {
            panic!("Media before approval");
        };
        let summary = lancast_protocol::decode::<ServerMessage>(&bytes).unwrap();
        let sid = summary.session;
        wire::control(
            &mut w,
            &Envelope::new(
                sid,
                ClientMessage::Join {
                    name: "Unapproved negotiation fixture".into(),
                    computer: "fixture".into(),
                    os: "test".into(),
                    code: None,
                },
            ),
        )
        .await
        .unwrap();
        let Packet::Control(bytes) = reader.next().await.unwrap() else {
            panic!("Media before approval");
        };
        assert!(matches!(
            lancast_protocol::decode::<ServerMessage>(&bytes)
                .unwrap()
                .payload,
            ServerMessage::Pending {}
        ));
        wire::control(
            &mut w,
            &Envelope::new(
                sid,
                ClientMessage::WebRtcAnswer {
                    generation: 0,
                    sdp: "unapproved answer".into(),
                },
            ),
        )
        .await
        .unwrap();
        timeout(Duration::from_secs(3), async {
            while let Ok(packet) = reader.next().await {
                let Packet::Control(bytes) = packet else {
                    panic!("Media before approval");
                };
                // The periodic lobby state may already be queued after Pending.
                // Admission credentials and SDP must never be sent to this peer.
                assert!(matches!(
                    lancast_protocol::decode::<ServerMessage>(&bytes)
                        .unwrap()
                        .payload,
                    ServerMessage::State {
                        state: MediaState::Lobby,
                        ..
                    }
                ));
            }
        })
        .await
        .unwrap();
    }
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
        let id = inner
            .session
            .participants()
            .iter()
            .find(|p| p.name == "李 María")
            .expect("named fixture")
            .id;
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
        data: Arc::from([0u8, 0, 0, 0x9d, 0x01, 0x2a, 0x40, 0x01, 0xf0, 0x00].as_slice()),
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
    .unwrap_or_else(|e| {
        panic!(
            "No WebRTC frame: {e}; client {:?}; host {:?}",
            client.status.borrow().clone(),
            host.last_error.borrow().clone()
        )
    });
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

#[tokio::test]
#[ignore = "opens admitted WebRTC peers on the selected private LAN"]
async fn fresh_media_generations_release_udp_and_clear_late_frames() {
    let scope = adapters().unwrap().into_iter().next().expect("private LAN");
    let dir = std::env::temp_dir().join(format!("lancast-generation-{}", uuid::Uuid::new_v4()));
    let identity = Identity::load(&dir).unwrap();
    let password = random_secret();
    let hash = hash_password(&password).unwrap();
    let mut gate = AuthGate::new(true);
    gate.login("fixture", &password, "fixture", &hash).unwrap();
    let permit = gate.permit().unwrap();
    let mut session = Session::create(
        &permit,
        SessionConfig {
            title: "Generation regression fixture".into(),
            approval: false,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    session.transition(&permit, MediaState::Lobby).unwrap();
    let (frames, rx) = watch::channel(None);
    let host = HostHandle::start(&permit, session, &identity, scope.clone(), 0, rx)
        .await
        .unwrap();
    let client = ClientHandle::start(
        scope.clone(),
        std::net::SocketAddrV4::new(scope.address, host.port),
        identity.fingerprint.clone(),
        JoinDetails {
            name: "Generation fixture".into(),
            computer: "test".into(),
            os: "test".into(),
            code: None,
        },
    );
    for _ in 0..8 {
        let generation = {
            let mut h = host.state.lock().unwrap();
            h.session.transition(&permit, MediaState::Sharing).unwrap();
            h.session.summary().generation
        };
        host.changed();
        frames.send_replace(Some(Arc::new(EncodedFrame {
            sequence: 0,
            generation,
            width: 320,
            height: 240,
            fps: 12,
            keyframe: true,
            data: Arc::from([0u8, 0, 0, 0x9d, 1, 0x2a, 0x40, 1, 0xf0, 0].as_slice()),
        })));
        timeout(Duration::from_secs(8), async {
            loop {
                if client
                    .frames
                    .borrow()
                    .as_ref()
                    .is_some_and(|f| f.generation == generation)
                {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|e| {
            panic!(
                "media generation failed: {e}; {:?}",
                host.last_error.borrow().clone()
            )
        });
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
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        sleep(Duration::from_millis(100)).await;
        assert!(
            client.frames.borrow().is_none(),
            "Late RTP must not repopulate a paused viewer"
        );
    }
    {
        host.state.lock().unwrap().session.fail_closed();
    }
    host.changed();
    client.leave().await;
    host.stop().await;
    sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(dir).unwrap();
}
