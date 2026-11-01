//! Real service/media faults, restricted to the runner's private network/X server.
// Physical checks are separately opted in and excluded by the isolated runner.
#[path = "physical_ubuntu_tests.rs"]
mod physical;
use super::*;
use std::{
    io::Write,
    process::{Command as Process, Stdio},
};

fn isolated() {
    assert_eq!(std::env::var("LANCAST_ISOLATED_TEST").as_deref(), Ok("1"));
    let current = std::fs::read_link("/proc/self/ns/net").unwrap();
    assert_eq!(
        current.to_str(),
        Some(std::env::var("LANCAST_PRIVATE_NET_NS").unwrap().as_str())
    );
    assert_ne!(
        current.to_str(),
        Some(std::env::var("LANCAST_HOST_NET_NS").unwrap().as_str()),
        "Never change the host firewall/interfaces"
    );
    assert!(std::env::var_os("WAYLAND_DISPLAY").is_none());
}
fn nft(rules: &str) {
    isolated();
    let mut child = Process::new("nft")
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    write!(
        child.stdin.take().unwrap(),
        "flush chain inet lancast_test output\n{rules}"
    )
    .unwrap();
    assert!(child.wait().unwrap().success());
}
struct Firewall;
impl Drop for Firewall {
    fn drop(&mut self) {
        nft("");
    }
}
struct Fixture {
    root: PathBuf,
    host: Engine,
    viewer: Engine,
    endpoint: String,
}
impl Fixture {
    async fn new() -> Self {
        let root = std::env::temp_dir().join(format!("lancast-ubuntu-{}", uuid::Uuid::new_v4()));
        let engine = |name| {
            let (updates, _) = watch::channel(Snapshot::default());
            let (frames, _) = watch::channel(None);
            Engine::new(updates, frames, Some(root.join(name))).unwrap()
        };
        let mut host = engine("host");
        let mut viewer = engine("viewer");
        host.command(Command::Setup {
            username: "fixture".into(),
            password: "private Ubuntu test password".into(),
        })
        .await
        .unwrap();
        let scope = host
            .state
            .scopes
            .first()
            .expect("runner's isolated LAN")
            .clone();
        host.command(Command::Select(scope.clone())).await.unwrap();
        viewer
            .command(Command::Select(scope.clone()))
            .await
            .unwrap();
        host.command(Command::Create {
            config: SessionConfig {
                title: "Ubuntu fault fixture".into(),
                max_participants: 1,
                quality: Quality::Low,
                ..Default::default()
            },
            code: true,
        })
        .await
        .unwrap();
        let endpoint = format!("{}:{}", scope.address, SIGNALING_PORT);
        Self {
            root,
            host,
            viewer,
            endpoint,
        }
    }
    async fn until(&mut self, label: &str, seconds: u64, condition: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            self.host.poll().await.unwrap();
            self.viewer.poll().await.unwrap();
            if condition(self) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "{label}: host={:?} viewer={:?} participants={:?} transport={:?}",
                self.host.state.notice,
                self.viewer.state.viewer,
                self.host.state.participants,
                self.host.state.peer_error
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        println!("PASS {label}");
    }
    async fn pump(&mut self, seconds: u64) {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < deadline {
            self.host.poll().await.unwrap();
            self.viewer.poll().await.unwrap();
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }
    async fn pair(&mut self) {
        self.viewer
            .command(Command::Inspect {
                endpoint: self.endpoint.clone(),
            })
            .await
            .unwrap();
        assert_eq!(
            self.viewer.state.pairing.as_ref().unwrap().fingerprint,
            self.host.identity.fingerprint
        );
        self.viewer.command(Command::Trust).await.unwrap();
    }
    async fn request(&mut self, name: &str) {
        self.viewer
            .command(Command::Join {
                endpoint: self.endpoint.clone(),
                name: name.into(),
                code: self.host.state.code.clone().unwrap(),
            })
            .await
            .unwrap();
    }
    async fn admit(&mut self, name: &str) -> ParticipantId {
        let expected_ip = self.host.scope().unwrap().address;
        self.until("named pending request", 5, |s| {
            s.host.state.participants.iter().any(|p| {
                p.name == name && p.ip == expected_ip && p.status == ParticipantStatus::Pending
            })
        })
        .await;
        let id = self
            .host
            .state
            .participants
            .iter()
            .find(|p| {
                p.name == name && p.ip == expected_ip && p.status == ParticipantStatus::Pending
            })
            .unwrap()
            .id;
        self.host.command(Command::Approve(id)).await.unwrap();
        self.until("host approval received", 5, |s| {
            s.viewer.state.viewer.as_ref().is_some_and(|v| v.admitted)
        })
        .await;
        id
    }
    async fn deny(&mut self, code: String, expected: &str) {
        let mut client = ClientHandle::start(
            self.host.scope().unwrap(),
            self.endpoint.parse().unwrap(),
            self.host.identity.fingerprint.clone(),
            JoinDetails {
                name: "Denied fixture".into(),
                computer: "isolated test".into(),
                os: "Ubuntu".into(),
                code: Some(code),
            },
        );
        tokio::time::timeout(Duration::from_secs(5), async {
            while !client.status.borrow().finished {
                client.status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(
            client.status.borrow().message.contains(expected),
            "{:?}",
            client.status.borrow()
        );
        assert!(!client.status.borrow().admitted && client.frames.borrow().is_none());
        client.leave().await;
        println!("PASS rejected join: {expected}");
    }
    async fn share(&mut self, source: Source, cursor: bool) {
        self.host
            .command(Command::Preview(source, cursor))
            .await
            .unwrap();
        self.until("local source preview", 12, |s| s.host.state.preview)
            .await;
        assert!(self.viewer.output.borrow().is_none());
        self.host.command(Command::GoLive).await.unwrap();
        self.until("real decoded WebRTC image", 12, |s| {
            s.viewer.output.borrow().is_some()
        })
        .await;
    }
    async fn close(mut self) {
        self.host.command(Command::End).await.unwrap();
        self.viewer.command(Command::Leave).await.unwrap();
        self.host
            .command(Command::Export(self.root.join("attendance.csv")))
            .await
            .unwrap();
        let csv = std::fs::read_to_string(self.root.join("attendance.csv")).unwrap();
        assert!(csv.contains("Ubuntu viewer"));
        self.host.command(Command::DeleteHistory).await.unwrap();
        self.host.command(Command::Logout).await.unwrap();
        drop(self.host);
        drop(self.viewer);
        std::fs::remove_dir_all(self.root).unwrap();
    }
}

// A fixture-owned, interface-bound TCP forwarder cuts existing connections while
// leaving the actual host/service and identity intact. No firewall changes.
struct CuttableProxy {
    cut: watch::Sender<u64>,
    task: tokio::task::JoinHandle<()>,
    endpoint: String,
}
impl CuttableProxy {
    async fn new(scope: lancast_core::scope::LanScope) -> Self {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        net::bind_interface(&socket, &scope).unwrap();
        socket.bind((scope.address, 0).into()).unwrap();
        let listener = socket.listen(8).unwrap();
        let endpoint = listener.local_addr().unwrap().to_string();
        let (cut, mut cuts) = watch::channel(0);
        let task = tokio::spawn(async move {
            let mut children = tokio::task::JoinSet::new();
            loop {
                tokio::select! { biased;
                    change=cuts.changed()=>{if change.is_err(){break;} children.abort_all(); while children.join_next().await.is_some() {}},
                    Some(_)=children.join_next(),if !children.is_empty()=>{},
                    connection=listener.accept()=>{
                        let (mut incoming,_)=connection.unwrap();
                        let scope=scope.clone();
                        children.spawn(async move {
                            let socket=tokio::net::TcpSocket::new_v4().unwrap();
                            net::bind_interface(&socket,&scope).unwrap();
                            socket.bind((scope.address,0).into()).unwrap();
                            if let Ok(mut outgoing)=socket.connect((scope.address,SIGNALING_PORT).into()).await {
                                let _=tokio::io::copy_bidirectional(&mut incoming,&mut outgoing).await;
                            }
                        });
                    }
                }
            }
        });
        Self {
            cut,
            task,
            endpoint,
        }
    }
}
impl Drop for CuttableProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct TestScreenSaver(std::sync::Arc<std::sync::atomic::AtomicBool>);
#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl TestScreenSaver {
    fn get_active(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }
}
#[tokio::test]
#[ignore = "private D-Bus and Xvfb under scripts/verification/ubuntu-edge-cases.sh"]
async fn desktop_lock_signal_stops_capture_without_auto_resume() {
    isolated();
    let locked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let service = zbus::connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.ScreenSaver")
        .unwrap()
        .serve_at(
            "/org/freedesktop/ScreenSaver",
            TestScreenSaver(locked.clone()),
        )
        .unwrap()
        .build()
        .await
        .unwrap();
    let mut f = Fixture::new().await;
    f.pair().await;
    f.request("Ubuntu viewer").await;
    f.admit("Ubuntu viewer").await;
    f.share(Source::Desktop, true).await;
    locked.store(true, std::sync::atomic::Ordering::Release);
    f.host.lock_checked = Instant::now() - Duration::from_secs(2);
    f.until(
        "D-Bus lock state releases source and clears viewer",
        5,
        |s| s.host.capture.is_none() && s.viewer.output.borrow().is_none(),
    )
    .await;
    assert!(f.host.state.notice.contains("desktop was locked"));
    locked.store(false, std::sync::atomic::Ordering::Release);
    f.pump(2).await;
    assert!(f.host.capture.is_none() && f.viewer.output.borrow().is_none());
    assert_eq!(f.host.state.host.as_ref().unwrap().state, MediaState::Lobby);
    f.share(Source::Desktop, true).await;
    f.close().await;
    drop(service);
    println!("PASS controlled private D-Bus lock signal; no physical desktop lock was performed");
}

#[tokio::test]
#[ignore = "explicit X11 workflow with real LAN traffic; use the verification runners"]
async fn service_workflow_with_transport_reconnect_and_export() {
    assert!(
        std::env::var("LANCAST_ISOLATED_TEST").as_deref() == Ok("1")
            || std::env::var("LANCAST_WAN_TRACE").as_deref() == Ok("1")
    );
    let mut f = Fixture::new().await;
    // Authentication changes require ending the lobby opened by the fixture.
    f.host.command(Command::End).await.unwrap();
    f.host.command(Command::Logout).await.unwrap();
    f.host
        .command(Command::Login {
            username: "fixture".into(),
            password: "private Ubuntu test password".into(),
        })
        .await
        .unwrap();
    f.host
        .command(Command::Create {
            config: SessionConfig {
                title: "Ubuntu fault fixture".into(),
                max_participants: 1,
                quality: Quality::Low,
                ..Default::default()
            },
            code: true,
        })
        .await
        .unwrap();
    f.until("scoped session discovery", 10, |s| {
        s.viewer
            .state
            .sessions
            .iter()
            .any(|v| v.title == "Ubuntu fault fixture")
    })
    .await;
    let proxy = CuttableProxy::new(f.host.scope().unwrap()).await;
    f.endpoint = proxy.endpoint.clone();
    f.pair().await;
    f.request("Ubuntu viewer").await;
    let id = f.admit("Ubuntu viewer").await;
    f.share(Source::Desktop, true).await;
    f.host.command(Command::Lock(true)).await.unwrap();
    proxy.cut.send_modify(|n| *n += 1);
    f.until("broken transport clears stale image", 8, |s| {
        s.viewer.output.borrow().is_none()
            && s.viewer.state.viewer.as_ref().is_some_and(|v| !v.admitted)
    })
    .await;
    f.until(
        "locked-session reconnect retains participant and decodes",
        15,
        |s| {
            s.viewer.output.borrow().is_some()
                && s.host
                    .state
                    .participants
                    .iter()
                    .any(|p| p.id == id && p.status == ParticipantStatus::Connected)
        },
    )
    .await;
    assert_eq!(
        f.host.state.participants.len(),
        1,
        "reconnect must not duplicate attendance people"
    );
    f.host.command(Command::Pause).await.unwrap();
    f.until("pause clears image", 5, |s| {
        s.viewer.output.borrow().is_none()
    })
    .await;
    f.host.command(Command::Resume).await.unwrap();
    f.until("resume decodes fresh media", 10, |s| {
        s.viewer.output.borrow().is_some()
    })
    .await;
    f.host.command(Command::StopSharing).await.unwrap();
    f.until("stop clears image", 5, |s| {
        s.viewer.output.borrow().is_none()
    })
    .await;
    f.close().await;
    drop(proxy);
    println!(
        "PASS setup/login/discovery/pair/join/approval/share/reconnect/pause/resume/stop/end/export/delete/logout"
    );
}

#[tokio::test]
#[ignore = "interactive physical Wayland: Cancel first dialog, select temporary test window second"]
async fn physical_wayland_denial_and_source_close() {
    assert_eq!(
        std::env::var("LANCAST_WAYLAND_EDGE_TEST").as_deref(),
        Ok("1")
    );
    assert!(std::env::var_os("WAYLAND_DISPLAY").is_some());
    let mut f = Fixture::new().await;
    f.pair().await;
    f.request("Ubuntu viewer").await;
    f.admit("Ubuntu viewer").await;
    println!("WAYLAND ACTION: Cancel the first sharing dialog");
    f.host
        .command(Command::Preview(Source::Window(0), true))
        .await
        .unwrap();
    f.until(
        "denied/cancelled permission returns safely to lobby",
        120,
        |s| s.host.capture_task.is_none() && s.host.state.notice.contains("Capture unavailable"),
    )
    .await;
    assert!(!f.host.state.preview && f.host.capture.is_none());
    assert_eq!(f.host.state.host.as_ref().unwrap().state, MediaState::Lobby);
    assert!(f.host.encoded_rx.borrow().is_none() && f.viewer.output.borrow().is_none());
    let mut window = Process::new("xmessage").args(["-title", "LANCast Wayland close test", "-geometry", "640x360", "Select this temporary window in the screen-sharing chooser. LANCast will close it automatically after the test."]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    println!("WAYLAND ACTION: Select LANCast Wayland close test in the second dialog");
    f.host
        .command(Command::Preview(Source::Window(0), true))
        .await
        .unwrap();
    f.until(
        "physical Wayland source preview after cancellation",
        120,
        |s| s.host.state.preview,
    )
    .await;
    f.host.command(Command::GoLive).await.unwrap();
    f.until("physical Wayland WebRTC decoded image", 15, |s| {
        s.viewer.output.borrow().is_some()
    })
    .await;
    f.pump(1).await;
    window.kill().unwrap();
    window.wait().unwrap();
    f.until(
        "physical Wayland source closure clears image and releases capture",
        15,
        |s| {
            s.host.capture.is_none()
                && s.host
                    .state
                    .host
                    .as_ref()
                    .is_some_and(|h| h.state == MediaState::Lobby)
                && s.viewer.output.borrow().is_none()
        },
    )
    .await;
    f.close().await;
}

#[tokio::test]
#[ignore = "run scripts/verification/ubuntu-edge-cases.sh in its private network namespace"]
async fn offline_firewall_reconnect_and_adapter_loss() {
    isolated();
    let _firewall = Firewall;
    nft("add rule inet lancast_test output udp dport 5353 counter drop\n");
    let mut f = Fixture::new().await;
    f.pump(3).await;
    assert!(f.viewer.state.sessions.is_empty(), "multicast is blocked");
    f.pair().await;
    f.deny("wrong code".into(), "incorrect").await;
    f.request("Withdrawn request").await;
    f.until("pending viewer", 5, |s| {
        s.viewer
            .state
            .viewer
            .as_ref()
            .is_some_and(|v| v.message.contains("Approval pending"))
    })
    .await;
    f.viewer.command(Command::Leave).await.unwrap();
    f.until("disconnect while awaiting approval", 5, |s| {
        s.host
            .state
            .participants
            .iter()
            .any(|p| p.name == "Withdrawn request" && p.status == ParticipantStatus::Left)
    })
    .await;
    f.request("Ubuntu viewer").await;
    let id = f.admit("Ubuntu viewer").await;
    f.deny(f.host.state.code.clone().unwrap(), "full").await;
    println!("PASS manual numeric IP pairing/admission with multicast blocked");
    nft("");
    // A healthy lobby lasts longer than the initial reconnect budget origin.
    f.pump(10).await;
    f.host.command(Command::Lock(true)).await.unwrap();
    f.deny(f.host.state.code.clone().unwrap(), "locked").await;
    nft(
        "add rule inet lancast_test output tcp sport 47100 counter drop\nadd rule inet lancast_test output tcp dport 47100 counter drop\n",
    );
    f.until("signaling loss detected", 15, |s| {
        s.viewer
            .state
            .viewer
            .as_ref()
            .is_some_and(|v| !v.admitted && v.message.contains("Reconnecting"))
    })
    .await;
    f.until("host reserves reconnecting admission", 8, |s| {
        s.host
            .state
            .participants
            .iter()
            .any(|p| p.id == id && p.status == ParticipantStatus::Reconnecting)
    })
    .await;
    nft("");
    f.until("same participant reconnects to locked lobby", 18, |s| {
        s.viewer.state.viewer.as_ref().is_some_and(|v| v.admitted)
            && s.host
                .state
                .participants
                .iter()
                .any(|p| p.id == id && p.status == ParticipantStatus::Connected)
    })
    .await;
    f.host.command(Command::Lock(false)).await.unwrap();
    f.share(Source::Desktop, true).await;
    nft("add rule inet lancast_test output udp dport 49152-49215 counter drop\n");
    f.until("blocked media clears decoded image", 15, |s| {
        s.viewer.output.borrow().is_none()
    })
    .await;
    f.until("blocked UDP retries terminate", 65, |s| {
        s.viewer.client.is_none() && s.viewer.state.viewer.as_ref().is_some_and(|v| v.finished)
    })
    .await;
    assert!(f.viewer.output.borrow().is_none());
    println!("PASS no signaling-media fallback, bounded failure with UDP blocked");
    nft("");
    f.host.command(Command::Remove(id)).await.unwrap();
    f.request("Ubuntu viewer after UDP recovery").await;
    f.admit("Ubuntu viewer after UDP recovery").await;
    f.until("explicit rejoin restores real decoded video", 12, |s| {
        s.viewer.output.borrow().is_some()
    })
    .await;
    let scope = f.host.scope().unwrap();
    assert!(
        Process::new("ip")
            .args(["link", "set", "dev", &scope.name, "down"])
            .status()
            .unwrap()
            .success()
    );
    f.until(
        "adapter down ends session and clears both images",
        12,
        |s| {
            s.host.host.is_none()
                && s.host.capture.is_none()
                && s.host.state.selected.is_none()
                && s.viewer.output.borrow().is_none()
                && s.host.output.borrow().is_none()
        },
    )
    .await;
    assert!(
        Process::new("ip")
            .args(["link", "set", "dev", &scope.name, "up"])
            .status()
            .unwrap()
            .success()
    );
    f.close().await;
}

fn x11_resize(id: &str, width: u32, height: u32) {
    // Only the runner-owned window on its isolated Xvfb is touched.
    assert!(Process::new("python3").args(["-c", "import ctypes,sys; x=ctypes.CDLL('libX11.so.6'); x.XOpenDisplay.restype=ctypes.c_void_p; d=x.XOpenDisplay(None); assert d; x.XResizeWindow.argtypes=[ctypes.c_void_p,ctypes.c_ulong,ctypes.c_uint,ctypes.c_uint]; x.XSync.argtypes=[ctypes.c_void_p,ctypes.c_int]; x.XResizeWindow(d,int(sys.argv[1],16),int(sys.argv[2]),int(sys.argv[3])); x.XSync(d,0)", id, &width.to_string(), &height.to_string()]).status().unwrap().success());
}
fn x11_visible(id: &str, visible: bool) {
    assert!(Process::new("python3").args(["-c", "import ctypes,sys; x=ctypes.CDLL('libX11.so.6'); x.XOpenDisplay.restype=ctypes.c_void_p; d=x.XOpenDisplay(None); assert d; f=getattr(x,sys.argv[2]); f.argtypes=[ctypes.c_void_p,ctypes.c_ulong]; x.XSync.argtypes=[ctypes.c_void_p,ctypes.c_int]; f(d,int(sys.argv[1],16)); x.XSync(d,0)", id, if visible {"XMapWindow"} else {"XUnmapWindow"}]).status().unwrap().success());
}
#[tokio::test]
#[ignore = "run scripts/verification/ubuntu-edge-cases.sh with its isolated Xvfb"]
async fn x11_resize_source_close_suspend_gap_and_cleanup() {
    isolated();
    let mut f = Fixture::new().await;
    f.pair().await;
    f.request("Ubuntu viewer").await;
    f.admit("Ubuntu viewer").await;
    let mut window = Process::new("xmessage")
        .args([
            "-title",
            "LANCast-owned-source-fixture",
            "-geometry",
            "640x360",
            "Only this isolated window is captured.",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let tree = Process::new("xwininfo")
        .args(["-root", "-tree"])
        .output()
        .unwrap();
    let tree = String::from_utf8(tree.stdout).unwrap();
    let id = tree
        .lines()
        .find(|l| l.contains("\"LANCast-owned-source-fixture\""))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let xid = u64::from_str_radix(id.trim_start_matches("0x"), 16).unwrap();
    f.share(Source::Window(xid), false).await;
    x11_resize(id, 900, 500);
    f.until("window resize renegotiates and decodes", 20, |s| {
        s.viewer
            .output
            .borrow()
            .as_ref()
            .is_some_and(|i| i.width == 900 && i.height == 500)
    })
    .await;
    f.host.command(Command::StopSharing).await.unwrap();
    f.until("window stop clears image", 5, |s| {
        s.viewer.output.borrow().is_none()
    })
    .await;
    f.share(Source::Window(xid), true).await;
    x11_visible(id, false);
    f.until("unmapped/minimized window stops sharing", 12, |s| {
        s.host.capture.is_none() && s.viewer.output.borrow().is_none()
    })
    .await;
    x11_visible(id, true);
    f.share(Source::Window(xid), true).await;
    window.kill().unwrap();
    window.wait().unwrap();
    f.until(
        "source closure releases capture and returns to lobby",
        12,
        |s| {
            s.host.capture.is_none()
                && s.host
                    .state
                    .host
                    .as_ref()
                    .is_some_and(|h| h.state == MediaState::Lobby)
                && s.viewer.output.borrow().is_none()
        },
    )
    .await;
    f.share(Source::Desktop, true).await;
    // Exercise the production wall-clock-gap guard without suspending the user OS.
    f.host.last_poll_wall -= chrono::Duration::seconds(8);
    f.until("suspension/time-gap guard stops sharing", 5, |s| {
        s.host.capture.is_none() && s.viewer.output.borrow().is_none()
    })
    .await;
    f.host
        .command(Command::Preview(Source::Window(xid), false))
        .await
        .unwrap();
    f.until("closed XID rejected without desktop fallback", 5, |s| {
        s.host.capture_task.is_none() && s.host.state.notice.contains("Capture unavailable")
    })
    .await;
    assert!(f.host.encoded_rx.borrow().is_none() && f.viewer.output.borrow().is_none());
    println!("PASS injected wall-clock gap; actual OS suspend remains a physical test");
    // Warm plugins/threads once before recording resource counts.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let counts = || {
        (
            std::fs::read_dir("/proc/self/fd").unwrap().count(),
            std::fs::read_dir("/proc/self/task").unwrap().count(),
        )
    };
    let before = counts();
    for cycle in 0..8 {
        f.share(Source::Desktop, cycle % 2 == 0).await;
        f.host.command(Command::Pause).await.unwrap();
        f.until("paused image cleared", 5, |s| {
            s.viewer.output.borrow().is_none()
        })
        .await;
        f.host.command(Command::Resume).await.unwrap();
        f.until("resumed image decoded", 10, |s| {
            s.viewer.output.borrow().is_some()
        })
        .await;
        f.host.command(Command::StopSharing).await.unwrap();
        f.until("stopped image cleared", 5, |s| {
            s.viewer.output.borrow().is_none()
        })
        .await;
        println!("PASS capture cycle {}", cycle + 1);
    }
    tokio::time::sleep(Duration::from_millis(750)).await;
    let after = counts();
    println!("RESOURCE COUNTS fd/thread before={before:?} after={after:?}");
    assert!(
        after.0 <= before.0 + 4,
        "capture cycles leaked file descriptors"
    );
    assert!(
        after.1 <= before.1 + 4,
        "capture cycles leaked worker threads"
    );
    f.close().await;
}

#[tokio::test]
#[ignore = "storage faults on real capture/WebRTC in the runner's private namespace"]
async fn storage_failure_stops_media_and_releases_listener() {
    isolated();
    let mut f = Fixture::new().await;
    f.pair().await;
    f.request("Ubuntu viewer").await;
    f.admit("Ubuntu viewer").await;
    f.share(Source::Desktop, true).await;
    let db = rusqlite::Connection::open(f.root.join("host/lancast.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_storage BEFORE UPDATE ON intervals BEGIN SELECT RAISE(ABORT,'injected attendance failure'); END;").unwrap();
    f.host.save_at = Instant::now() - Duration::from_secs(2);
    let error = f.host.poll().await.unwrap_err();
    assert!(error.to_string().contains("Attendance could not be saved"));
    assert!(f.host.host.is_none() && f.host.capture.is_none() && f.host.capture_task.is_none());
    assert!(f.host.output.borrow().is_none() && f.host.encoded.borrow().is_none());
    assert!(f.host.state.host.is_none() && f.host.state.participants.is_empty());
    assert!(f.host.state.code.is_none() && !f.host.state.preview);
    let deadline = Instant::now() + Duration::from_secs(5);
    while f.viewer.output.borrow().is_some() {
        f.viewer.poll().await.unwrap();
        assert!(
            Instant::now() < deadline,
            "Viewer kept an old image after storage failure"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    // A storage failure during Create must also leave the port immediately reusable.
    db.execute_batch("CREATE TRIGGER fail_create BEFORE INSERT ON sessions BEGIN SELECT RAISE(ABORT,'injected startup failure'); END;").unwrap();
    assert!(
        f.host
            .command(Command::Create {
                config: SessionConfig {
                    title: "Storage recovery".into(),
                    ..Default::default()
                },
                code: false
            })
            .await
            .is_err()
    );
    assert!(f.host.host.is_none());
    db.execute_batch("DROP TRIGGER fail_create; DROP TRIGGER fail_storage;")
        .unwrap();
    f.viewer.command(Command::Leave).await.unwrap();
    f.host
        .command(Command::Create {
            config: SessionConfig {
                title: "Storage recovery".into(),
                ..Default::default()
            },
            code: false,
        })
        .await
        .unwrap();
    assert!(
        f.host.capture.is_none(),
        "Recovery must require explicit source selection"
    );
    f.host.command(Command::End).await.unwrap();
    drop(db);
    drop(f.host);
    drop(f.viewer);
    std::fs::remove_dir_all(f.root).unwrap();
    println!(
        "PASS attendance failure clears both images, stops capture, releases listener, and permits an explicit new lobby after repair"
    );
}

struct OwnedSource(std::process::Child);
impl Drop for OwnedSource {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
#[ignore = "run the isolated Ubuntu runner with LANCAST_TEST_SCREEN=2880x2160x24"]
async fn source_geometry_and_repeated_resize() {
    isolated();
    let mut f = Fixture::new().await;
    f.pair().await;
    f.request("Ubuntu viewer").await;
    f.admit("Ubuntu viewer").await;
    let mut window = OwnedSource(
        Process::new("xmessage")
            .args([
                "-title",
                "LANCast-owned-geometry-fixture",
                "-geometry",
                "641x359+0+0",
                "Generated source geometry test",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    let tree = Process::new("xwininfo")
        .args(["-root", "-tree"])
        .output()
        .unwrap();
    let tree = String::from_utf8(tree.stdout).unwrap();
    let id = tree
        .lines()
        .find(|l| l.contains("\"LANCast-owned-geometry-fixture\""))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let xid = u64::from_str_radix(id.trim_start_matches("0x"), 16).unwrap();
    f.share(Source::Window(xid), false).await;
    // This is real capture -> VP8 -> encrypted WebRTC -> RGBA decode, on Xvfb.
    // The portrait, odd stride and large-source cases exercise the same encoder
    // and decoder used by PipeWire without claiming a physical portal test.
    for (w, h, expected_w, expected_h) in [
        (641, 359, 641, 359),
        (480, 900, 384, 720),
        (1920, 480, 1280, 320),
        (2560, 1440, 1280, 720),
        (320, 240, 320, 240),
        (801, 603, 801, 603),
        (480, 900, 384, 720),
        (641, 359, 641, 359),
    ] {
        x11_resize(id, w, h);
        f.until(
            &format!("source {w}x{h} -> decoded {expected_w}x{expected_h}"),
            25,
            |s| {
                s.viewer.output.borrow().as_ref().is_some_and(|i| {
                    i.width == expected_w
                        && i.height == expected_h
                        && i.pixels.len() == (expected_w * expected_h * 4) as usize
                        && i.received.elapsed() < Duration::from_secs(2)
                })
            },
        )
        .await;
        f.until("real media marks the connection healthy", 1, |s| {
            s.viewer
                .state
                .viewer
                .as_ref()
                .is_some_and(|v| v.media_received)
        })
        .await;
        let count = f.viewer.output.borrow().as_ref().unwrap().decoded_number;
        f.until("fresh frames continue after geometry change", 8, |s| {
            s.viewer
                .output
                .borrow()
                .as_ref()
                .is_some_and(|i| i.decoded_number > count + 2)
        })
        .await;
    }
    f.host.command(Command::StopSharing).await.unwrap();
    f.until("geometry test stop clears viewer", 5, |s| {
        s.viewer.output.borrow().is_none()
    })
    .await;
    window.0.kill().unwrap();
    window.0.wait().unwrap();
    f.close().await;
}
