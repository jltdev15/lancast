#![cfg(target_os = "linux")]
use lancast_core::{
    auth::{AdminPermit, AuthGate, hash_password},
    scope::LanScope,
    *,
};
use lancast_network::{
    self as net,
    identity::{self, Identity},
    server::HostHandle,
    wire::{self, Packet},
};
use lancast_protocol::{ClientMessage, Envelope, ServerMessage};
use std::{net::SocketAddrV4, path::PathBuf, sync::Arc, time::Duration};
use tokio::net::TcpStream;
use tokio::{
    io::{AsyncWriteExt, WriteHalf},
    sync::watch,
    time::{sleep, timeout},
};
use tokio_rustls::client::TlsStream;

type Tls = TlsStream<TcpStream>;
struct Raw {
    read: wire::Reader,
    write: WriteHalf<Tls>,
    sid: SessionId,
}
impl Raw {
    async fn message(&mut self) -> ServerMessage {
        let Packet::Control(bytes) = timeout(Duration::from_secs(4), self.read.next())
            .await
            .unwrap()
            .unwrap()
        else {
            panic!("Signaling media forbidden")
        };
        lancast_protocol::decode::<ServerMessage>(&bytes)
            .unwrap()
            .payload
    }
    async fn send(&mut self, payload: ClientMessage) {
        wire::control(&mut self.write, &Envelope::new(Some(self.sid), payload))
            .await
            .unwrap();
    }
}
struct Fixture {
    dir: PathBuf,
    host: Option<HostHandle>,
    permit: Arc<AdminPermit>,
    scope: LanScope,
    identity: Identity,
    _frames: watch::Sender<Option<Arc<EncodedFrame>>>,
}
impl Fixture {
    async fn new(approval: bool, cap: usize) -> Self {
        assert_eq!(std::env::var("LANCAST_PROTOCOL_STRESS").as_deref(), Ok("1"));
        assert_eq!(
            std::fs::read_link("/proc/self/ns/net").unwrap().to_str(),
            Some(std::env::var("LANCAST_PRIVATE_NET_NS").unwrap().as_str())
        );
        assert_ne!(
            std::env::var("LANCAST_PRIVATE_NET_NS").unwrap(),
            std::env::var("LANCAST_HOST_NET_NS").unwrap()
        );
        let scope = net::adapters()
            .unwrap()
            .into_iter()
            .find(|s| s.address.to_string() == "10.77.0.1")
            .expect("isolated veth topology");
        let dir = std::env::temp_dir().join(format!("lancast-protocol-{}", uuid::Uuid::new_v4()));
        let identity = Identity::load(&dir).unwrap();
        let hash = hash_password("protocol fixture password").unwrap();
        let mut gate = AuthGate::new(true);
        gate.login("fixture", "protocol fixture password", "fixture", &hash)
            .unwrap();
        let permit = gate.permit().unwrap();
        let mut session = Session::create(
            &permit,
            SessionConfig {
                title: "Protocol stress fixture".into(),
                approval,
                max_participants: cap,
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
        Self {
            dir,
            host: Some(host),
            permit: Arc::new(permit),
            scope,
            identity,
            _frames: frames,
        }
    }
    fn host(&self) -> &HostHandle {
        self.host.as_ref().unwrap()
    }
    fn address(&self) -> SocketAddrV4 {
        SocketAddrV4::new(self.scope.address, self.host().port)
    }
    fn source(&self, n: u8) -> LanScope {
        LanScope::new(
            self.scope.name.clone(),
            format!("10.77.0.{n}").parse().unwrap(),
            self.scope.netmask,
        )
        .unwrap()
    }
    async fn tls(&self, n: u8) -> Tls {
        identity::connect(
            &self.source(n),
            self.address(),
            self.identity.fingerprint.clone(),
        )
        .await
        .unwrap()
    }
    async fn raw(&self, n: u8) -> Raw {
        let tls = self.tls(n).await;
        let (r, mut w) = tokio::io::split(tls);
        let mut read = wire::Reader::new(r, false);
        wire::control(&mut w, &Envelope::new(None, ClientMessage::Summary {}))
            .await
            .unwrap();
        let Packet::Control(bytes) = timeout(Duration::from_secs(3), read.next())
            .await
            .unwrap()
            .unwrap()
        else {
            panic!("No summary")
        };
        let e = lancast_protocol::decode::<ServerMessage>(&bytes).unwrap();
        let ServerMessage::Summary { summary } = e.payload else {
            panic!("No summary")
        };
        assert_eq!(e.session, Some(summary.id));
        Raw {
            read,
            write: w,
            sid: summary.id,
        }
    }
    fn drain(&self) {
        let mut h = self.host().state.lock().unwrap();
        assert_ne!(h.session.summary().state, MediaState::Ended);
        assert!(h.events.len() <= 256);
        h.events.clear();
    }
    async fn close(mut self) {
        self.host.take().unwrap().stop().await;
        std::fs::remove_dir_all(&self.dir).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.host.take();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
#[ignore = "private protocol-stress.sh network namespace"]
async fn excessive_control_messages_close_only_the_offender() {
    let f = Fixture::new(false, 5).await;
    let mut existing = net::client::ClientHandle::start(
        f.source(3),
        f.address(),
        f.identity.fingerprint.clone(),
        net::client::JoinDetails {
            name: "Existing healthy viewer".into(),
            computer: "".into(),
            os: "".into(),
            code: None,
        },
    );
    timeout(Duration::from_secs(5), async {
        while !existing.status.borrow().admitted {
            existing.status.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let mut attacker = f.raw(2).await;
    attacker
        .send(ClientMessage::Join {
            name: "Flood fixture".into(),
            computer: "fixture".into(),
            os: "test".into(),
            code: None,
        })
        .await;
    assert!(matches!(
        attacker.message().await,
        ServerMessage::Accepted { .. }
    ));
    for _ in 0..128 {
        if wire::control(
            &mut attacker.write,
            &Envelope::new(Some(attacker.sid), ClientMessage::Heartbeat {}),
        )
        .await
        .is_err()
        {
            break;
        }
    }
    let result = timeout(Duration::from_secs(2), async {
        loop {
            match attacker.read.next().await {
                Err(_) => return true,
                Ok(Packet::Control(bytes)) => {
                    if let ServerMessage::Error { code, .. } =
                        lancast_protocol::decode::<ServerMessage>(&bytes)
                            .unwrap()
                            .payload
                    {
                        assert_eq!(code, "RateLimited");
                    }
                }
                Ok(_) => panic!("Media before sharing"),
            }
        }
    })
    .await;
    assert!(
        result.is_ok(),
        "A heartbeat flood must be disconnected instead of consuming control processing indefinitely"
    );
    f.drain();
    let mut healthy = f.raw(3).await;
    healthy
        .send(ClientMessage::Join {
            name: "Healthy after flood".into(),
            computer: "".into(),
            os: "".into(),
            code: None,
        })
        .await;
    assert!(matches!(
        healthy.message().await,
        ServerMessage::Accepted { .. }
    ));
    healthy.send(ClientMessage::Leave {}).await;
    drop(healthy);
    drop(attacker);
    let _ = existing.status.borrow_and_update();
    timeout(Duration::from_secs(3), existing.status.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(existing.status.borrow().admitted && !existing.status.borrow().finished);
    existing.leave().await;
    println!(
        "PASS signaling flood disconnected; existing healthy viewer and subsequent admission remain usable"
    );
    f.close().await;
}

#[tokio::test]
#[ignore = "private protocol-stress.sh network namespace"]
async fn incompatible_version_gets_an_explicit_reply() {
    let f = Fixture::new(true, 5).await;
    let mut tls = f.tls(2).await;
    let bytes = br#"{"version":999,"session":null,"payload":{"type":"FutureMessage"}}"#;
    tls.write_u8(0).await.unwrap();
    tls.write_u32(bytes.len() as u32).await.unwrap();
    tls.write_all(bytes).await.unwrap();
    let (r, _) = tokio::io::split(tls);
    let mut reader = wire::Reader::new(r, false);
    let result = timeout(Duration::from_secs(3), reader.next())
        .await
        .unwrap();
    let Packet::Control(bytes) =
        result.expect("An incompatible peer needs an explicit compatibility message")
    else {
        panic!("No control error")
    };
    assert!(
        matches!(lancast_protocol::decode::<ServerMessage>(&bytes).unwrap().payload,ServerMessage::Error{code,..} if code=="Version")
    );
    f.close().await;
}

#[tokio::test]
#[ignore = "private protocol-stress.sh network namespace"]
async fn malformed_packets_and_slow_readers_do_not_break_the_listener() {
    let f = Fixture::new(true, 5).await;
    let mut cases: Vec<(u8, u32, Vec<u8>)> = vec![
        (255, u32::MAX, vec![]),
        (1, 30, vec![]),
        (0, 16385, vec![]),
        (0, 0, vec![]),
    ];
    for bytes in [
        b"{".as_slice(),b"[]",b"\xff\xfe",
        br#"{"version":2,"session":null,"payload":{"type":"Heartbeat"}}"#,
        br#"{"version":2,"session":null,"payload":{"type":"Summary","extra":1}}"#,
        br#"{"version":2,"version":2,"session":null,"payload":{"type":"Summary"}}"#,
        br#"{"version":2,"session":null,"payload":{"type":"ChangePassword","new":"fixture"}}"#,
        br#"{"version":2,"session":null,"payload":{"type":"EndSession"}}"#,
        br#"{"version":2,"session":null,"payload":{"type":"Join","name":"Injected","computer":"","os":"","code":null}}"#,
    ] {cases.push((0,bytes.len() as u32,bytes.to_vec()));}
    let mut seed = 0x4c414e43u64;
    for i in 0..64 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let bytes = vec![128 + (seed as u8 % 128); 1 + i];
        cases.push((0, bytes.len() as u32, bytes));
    }
    let count = cases.len();
    for (i, (kind, len, bytes)) in cases.into_iter().enumerate() {
        let mut tls = f.tls(2 + (i % 8) as u8).await;
        tls.write_u8(kind).await.unwrap();
        tls.write_u32(len).await.unwrap();
        if !bytes.is_empty() {
            tls.write_all(&bytes).await.unwrap();
        }
        tls.flush().await.unwrap();
        let (r, _write) = tokio::io::split(tls);
        let mut reader = wire::Reader::new(r, false);
        timeout(Duration::from_secs(3), async {
            while let Ok(packet) = reader.next().await {
                let Packet::Control(b) = packet else {
                    panic!("Unauthorized media")
                };
                assert!(matches!(
                    lancast_protocol::decode::<ServerMessage>(&b)
                        .unwrap()
                        .payload,
                    ServerMessage::Error { .. }
                ));
            }
        })
        .await
        .expect("Malformed peer remained connected");
        f.drain();
    }
    // Two authenticated TLS peers deliberately stop halfway through a header/body.
    let mut header = f.tls(2).await;
    header.write_all(&[0, 0]).await.unwrap();
    header.flush().await.unwrap();
    let mut body = f.tls(3).await;
    body.write_all(&[0, 0, 0, 0, 50, b'{']).await.unwrap();
    body.flush().await.unwrap();
    let mut healthy = f.raw(1).await;
    healthy
        .send(ClientMessage::Join {
            name: "Unaffected pending viewer".into(),
            computer: "".into(),
            os: "".into(),
            code: None,
        })
        .await;
    assert!(matches!(healthy.message().await, ServerMessage::Pending {}));
    let read_closed = |stream| async move {
        let (r, _) = tokio::io::split(stream);
        let mut read = wire::Reader::new(r, false);
        timeout(Duration::from_secs(7), read.next())
            .await
            .unwrap()
            .is_err()
    };
    let (a, b) = tokio::join!(read_closed(header), read_closed(body));
    assert!(a && b);
    healthy.send(ClientMessage::Heartbeat {}).await;
    healthy.send(ClientMessage::Leave {}).await;
    drop(healthy);
    f.drain();
    println!(
        "PASS {count} malformed live TLS packets, partial-header/body deadlines, and a healthy concurrent join"
    );
    f.close().await;
}

#[tokio::test]
#[ignore = "private protocol-stress.sh network namespace"]
async fn concurrent_join_and_approval_caps_are_atomic() {
    let f = Fixture::new(true, 25).await;
    let mut attempts = tokio::task::JoinSet::new();
    for i in 0..48 {
        let scope = f.source(2 + (i % 8) as u8);
        let addr = f.address();
        let pin = f.identity.fingerprint.clone();
        attempts.spawn(async move {
            let tls = identity::connect(&scope, addr, pin).await.unwrap();
            let (r, mut write) = tokio::io::split(tls);
            let mut read = wire::Reader::new(r, false);
            wire::control(&mut write, &Envelope::new(None, ClientMessage::Summary {}))
                .await
                .unwrap();
            let Packet::Control(bytes) = read.next().await.unwrap() else {
                panic!("Unexpected media")
            };
            let e = lancast_protocol::decode::<ServerMessage>(&bytes).unwrap();
            let sid = e.session.unwrap();
            wire::control(
                &mut write,
                &Envelope::new(
                    Some(sid),
                    ClientMessage::Join {
                        name: format!("Concurrent fixture {i}"),
                        computer: "".into(),
                        os: "".into(),
                        code: None,
                    },
                ),
            )
            .await
            .unwrap();
            let Packet::Control(bytes) = read.next().await.unwrap() else {
                panic!("Unexpected media")
            };
            let outcome = lancast_protocol::decode::<ServerMessage>(&bytes)
                .unwrap()
                .payload;
            (Raw { read, write, sid }, outcome)
        });
    }
    let mut pending = Vec::new();
    let mut denied = 0;
    while let Some(result) = attempts.join_next().await {
        let (raw, outcome) = result.unwrap();
        match outcome {
            ServerMessage::Pending {} => pending.push(raw),
            ServerMessage::Error { code, .. } => {
                assert_eq!(code, "PendingLimit");
                denied += 1;
            }
            _ => panic!("Unexpected admission outcome"),
        }
    }
    assert_eq!(pending.len(), 32);
    assert_eq!(denied, 16);
    f.drain();
    let ids: Vec<_> = f
        .host()
        .state
        .lock()
        .unwrap()
        .session
        .participants()
        .iter()
        .map(|p| p.id)
        .collect();
    let mut approvals = tokio::task::JoinSet::new();
    let permit = f.permit.clone(); // The permit remains private to this local test, never sent on the wire.
    for id in ids {
        let state = f.host.as_ref().unwrap().state.clone();
        let p = permit.clone();
        approvals.spawn(async move {
            let mut h = state.lock().unwrap();
            match h.session.approve(&p, id) {
                Ok(c) => {
                    h.approved.insert(id, c);
                    true
                }
                Err(SessionError::Full) => false,
                Err(e) => panic!("Unexpected approval: {e}"),
            }
        });
    }
    let mut admitted = 0;
    while let Some(result) = approvals.join_next().await {
        if result.unwrap() {
            admitted += 1;
        }
    }
    assert_eq!(admitted, 25);
    f.host.as_ref().unwrap().changed();
    assert_eq!(
        f.host
            .as_ref()
            .unwrap()
            .state
            .lock()
            .unwrap()
            .session
            .summary()
            .admitted,
        25
    );
    drop(pending);
    sleep(Duration::from_millis(100)).await;
    f.drain();
    println!(
        "PASS 48 concurrent joins bounded at 32 pending and 32 concurrent approvals bounded at 25 admitted"
    );
    f.close().await;
}

#[tokio::test]
#[ignore = "private protocol-stress.sh network namespace"]
async fn connection_rate_and_handshake_slots_are_bounded_and_recover() {
    let f = Fixture::new(false, 5).await;
    // Per-IP attempts are independent of the process-wide concurrent TLS cap.
    for _ in 0..20 {
        drop(f.raw(2).await);
    }
    assert!(
        identity::connect(&f.source(2), f.address(), f.identity.fingerprint.clone())
            .await
            .is_err()
    );
    drop(f.raw(3).await);
    f.drain();
    f.close().await;
    let baseline = std::fs::read_dir("/proc/self/fd").unwrap().count();
    let f = Fixture::new(false, 5).await;
    let mut healthy = net::client::ClientHandle::start(
        f.source(2),
        f.address(),
        f.identity.fingerprint.clone(),
        net::client::JoinDetails {
            name: "Healthy during saturation".into(),
            computer: "".into(),
            os: "".into(),
            code: None,
        },
    );
    timeout(Duration::from_secs(5), async {
        while !healthy.status.borrow().admitted {
            healthy.status.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let mut stalled = Vec::new();
    for i in 0..63 {
        let scope = f.source(2 + (i % 8) as u8);
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        net::bind_interface(&socket, &scope).unwrap();
        socket
            .bind(SocketAddrV4::new(scope.address, 0).into())
            .unwrap();
        stalled.push(socket.connect(f.address().into()).await.unwrap());
    }
    let peak = std::fs::read_dir("/proc/self/fd").unwrap().count();
    assert!(
        identity::connect(&f.source(1), f.address(), f.identity.fingerprint.clone())
            .await
            .is_err(),
        "The 65th connection must not create a TLS task"
    );
    let _ = healthy.status.borrow_and_update();
    timeout(Duration::from_secs(3), healthy.status.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(healthy.status.borrow().admitted && !healthy.status.borrow().finished);
    drop(stalled);
    sleep(Duration::from_millis(150)).await;
    drop(f.raw(1).await);
    healthy.leave().await;
    f.drain();
    f.close().await;
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let final_count = loop {
        let n = std::fs::read_dir("/proc/self/fd").unwrap().count();
        if n <= baseline + 2 {
            break n;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "Connection saturation leaked descriptors: {baseline} -> {n}"
        );
        sleep(Duration::from_millis(20)).await;
    };
    println!(
        "PASS 20/IP connection budget, 64 concurrent slots, healthy control traffic and recovery; process FDs baseline={baseline} saturated={peak} final={final_count}"
    );
}

#[tokio::test]
#[ignore = "private protocol-stress.sh network namespace"]
async fn viewer_reports_initial_compatibility_errors_and_rejects_mismatched_summary() {
    let f = Fixture::new(false, 5).await;
    for wrong_session in [false, true] {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        net::bind_interface(&socket, &f.scope).unwrap();
        socket
            .bind(SocketAddrV4::new(f.scope.address, 0).into())
            .unwrap();
        let listener = socket.listen(1).unwrap();
        let address = match listener.local_addr().unwrap() {
            std::net::SocketAddr::V4(v) => v,
            _ => unreachable!(),
        };
        let tls = tokio_rustls::TlsAcceptor::from(f.identity.server.clone());
        let summary = f.host().state.lock().unwrap().session.summary();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let stream = tls.accept(stream).await.unwrap();
            let (r, mut w) = tokio::io::split(stream);
            let mut r = wire::Reader::new(r, false);
            assert!(r.next().await.is_ok());
            let response = if wrong_session {
                Envelope::new(
                    Some(SessionId(uuid::Uuid::new_v4())),
                    ServerMessage::Summary { summary },
                )
            } else {
                Envelope::new(
                    None,
                    ServerMessage::Error {
                        code: "Version".into(),
                        message: "Install matching versions of LANCast.".into(),
                    },
                )
            };
            wire::control(&mut w, &response).await.unwrap();
            sleep(Duration::from_millis(20)).await;
        });
        let mut client = net::client::ClientHandle::start(
            f.source(3),
            address,
            f.identity.fingerprint.clone(),
            net::client::JoinDetails {
                name: "Error-message fixture".into(),
                computer: "".into(),
                os: "".into(),
                code: None,
            },
        );
        timeout(Duration::from_secs(4), async {
            while !client.status.borrow().finished {
                client.status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(!client.status.borrow().admitted && client.frames.borrow().is_none());
        let message = client.status.borrow().message.clone();
        assert!(
            message.contains(if wrong_session {
                "Wrong session"
            } else {
                "matching versions"
            }),
            "Unexpected user-facing message: {message}"
        );
        client.leave().await;
        server.await.unwrap();
    }
    f.close().await;
}
