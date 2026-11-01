//! Explicit physical compatibility probe. User grants each portal request.
//! Consent is acquired before starting the short LAN fixture; no pixels saved.
#[allow(dead_code)]
#[path = "wayland_observer.rs"]
mod observer;
use anyhow::{Context, Result, ensure};
use lancast_core::{
    auth::{AdminPermit, AuthGate, hash_password},
    *,
};
use lancast_media::{Capture, Decoder, RgbaFrame, Source};
use lancast_network::{
    adapters,
    client::{ClientHandle, JoinDetails},
    identity::Identity,
    server::HostHandle,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::watch;
fn record(out: &Path, name: &str, value: serde_json::Value) -> Result<()> {
    std::fs::write(
        out.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&value)?,
    )?;
    println!("PHYSICAL {name} {value}");
    Ok(())
}
fn command(out: &Path, action: &str, extra: serde_json::Value) -> Result<()> {
    let mut v = extra;
    v["action"] = action.into();
    let temp = out.join("source-command.tmp");
    std::fs::write(&temp, serde_json::to_vec(&v)?)?;
    std::fs::rename(temp, out.join("source-command.json"))?;
    Ok(())
}
struct Pipe {
    input: watch::Receiver<Option<Arc<EncodedFrame>>>,
    output: watch::Sender<Option<Arc<RgbaFrame>>>,
    decoder: Option<Decoder>,
    format: Option<(u64, u32, u32)>,
    sequence: Option<u64>,
}
impl Pipe {
    fn new(input: watch::Receiver<Option<Arc<EncodedFrame>>>) -> Self {
        let (output, _) = watch::channel(None);
        Self {
            input,
            output,
            decoder: None,
            format: None,
            sequence: None,
        }
    }
    async fn pump(&mut self) -> Result<()> {
        if self.input.has_changed()? {
            let f = self.input.borrow_and_update().clone();
            if let Some(f) = f {
                let format = (f.generation, f.width, f.height);
                if self.format != Some(format) {
                    if let Some(d) = &mut self.decoder {
                        d.clear()?;
                    }
                    self.decoder = Some(Decoder::new(self.output.clone())?);
                    self.format = Some(format);
                    self.sequence = None;
                }
                if self.sequence != Some(f.sequence) {
                    self.decoder.as_mut().unwrap().push(&f)?;
                    self.sequence = Some(f.sequence);
                }
            } else {
                if let Some(d) = &mut self.decoder {
                    d.clear()?;
                }
                self.output.send_replace(None);
            }
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
        Ok(())
    }
    fn frame(&self) -> Option<Arc<RgbaFrame>> {
        self.output
            .borrow()
            .clone()
            .filter(|f| f.received.elapsed() < Duration::from_secs(2))
    }
    async fn fresh(&mut self, label: &str, seconds: u64) -> Result<Arc<RgbaFrame>> {
        let end = Instant::now() + Duration::from_secs(seconds);
        loop {
            self.pump().await?;
            if let Some(f) = self.frame() {
                return Ok(f);
            }
            ensure!(Instant::now() < end, "{label}: no fresh decoded frame");
        }
    }
    async fn observe(
        &mut self,
        out: &Path,
        monitor: bool,
        seconds: u64,
    ) -> Result<Vec<serde_json::Value>> {
        let mut v = vec![];
        let end = Instant::now() + Duration::from_secs(seconds);
        let mut last = Instant::now() - Duration::from_secs(1);
        while Instant::now() < end {
            self.pump().await?;
            if last.elapsed() > Duration::from_millis(250) {
                let mut item = serde_json::json!({"image":false});
                if let Some(f) = self.frame() {
                    item = serde_json::json!({"image":true,"size":[f.width,f.height],"decoded":f.decoded_number,"age_ms":f.received.elapsed().as_millis()});
                    if !monitor {
                        let state =
                            serde_json::from_slice(&std::fs::read(out.join("source-state.json"))?)?;
                        item["generated"] = observer::analyze(&f, &state);
                        item["source_state"] = state;
                    }
                }
                v.push(item);
                last = Instant::now();
            }
        }
        Ok(v)
    }
}
#[tokio::main]
async fn main() -> Result<()> {
    ensure!(
        std::env::var("LANCAST_PHYSICAL_TEST").as_deref() == Ok("1"),
        "Explicit physical opt-in required"
    );
    ensure!(lancast_media::uses_portal(), "Wayland portal required");
    let out = PathBuf::from(std::env::args_os().nth(1).context("test output")?).canonicalize()?;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    ensure!(
        out.starts_with(root.join(".build/gui-walkthrough")),
        "Owned output only"
    );
    let windows_only = std::env::var("LANCAST_WINDOW_CHECKS_ONLY").as_deref() == Ok("1");
    let result = async {
        for (name, cursor, monitor) in [
            ("pointer-on", true, false),
            ("pointer-off", false, false),
            ("monitor", true, true),
        ] {
            if monitor && windows_only {
                continue;
            }
            if !monitor {
                command(&out, "restore", serde_json::json!({}))?;
            }
            run(&out, name, cursor, monitor).await?;
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;
    let pointer_verified = ["pointer-on-result.json", "pointer-off-result.json"]
        .iter()
        .all(|name| {
            std::fs::read(out.join(name))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .is_some_and(|v| v["pointer_verified"] == true)
        });
    let geometry_verified = std::fs::read(out.join("window-geometry.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|v| {
            v["cases"]
                .as_array()
                .is_some_and(|a| a.len() == 3 && a.iter().all(|case| case["adapted"] == true))
        });
    let restore_verified = std::fs::read(out.join("window-minimize-restore.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|v| v["restored_verified"] == true && v["minimized_state"]["wm_state"] == 3);
    let capture_verified = geometry_verified
        && restore_verified
        && (windows_only || out.join("monitor-result.json").exists());
    match &result {
        Ok(()) => record(
            &out,
            "physical-final",
            serde_json::json!({"passed":pointer_verified&&capture_verified,"capture_tests_passed":capture_verified,"pointer_verified":pointer_verified,"saved_images_or_video":false,"method":"real Wayland capture/VP8/private-LAN TLS-WebRTC/decoder component fixture; not installed GUI acceptance"}),
        )?,
        Err(e) => record(
            &out,
            "physical-final",
            serde_json::json!({"passed":false,"error":format!("{e:#}"),"saved_images_or_video":false}),
        )?,
    }
    result
}
async fn run(out: &Path, name: &str, cursor: bool, monitor: bool) -> Result<()> {
    let password = "private physical compatibility fixture password";
    let hash = hash_password(password)?;
    let mut gate = AuthGate::new(true);
    gate.login("fixture", password, "fixture", &hash)?;
    let permit = gate.permit()?;
    let mut session = Session::create(
        &permit,
        SessionConfig {
            title: format!("Physical {name}"),
            approval: false,
            max_participants: 1,
            quality: Quality::Balanced,
            ..Default::default()
        },
        None,
    )?;
    session.transition(&permit, MediaState::Lobby)?;
    session.transition(&permit, MediaState::Sharing)?;
    let generation = session.summary().generation;
    let (tx, rx) = watch::channel(None);
    record(
        out,
        "phase",
        serde_json::json!({"phase":name,"state":"waiting-for-user-selection","source":if monitor{"monitor"}else{"LANCast BLUE TEST WINDOW - select this"},"cursor":cursor}),
    )?;
    // No LAN listener/client exists during an arbitrarily long permission wait.
    let capture = Capture::start_with_cursor(
        if monitor {
            Source::Desktop
        } else {
            Source::Window(0)
        },
        Quality::Balanced,
        generation,
        tx,
        cursor,
    )
    .await?;
    let mut preview = Pipe::new(rx.clone());
    let first = preview.fresh("local physical preview", 15).await?;
    if !monitor {
        let state = serde_json::from_slice(&std::fs::read(out.join("source-state.json"))?)?;
        let colors = observer::analyze(&first, &state);
        if colors["blue"].as_u64().unwrap_or(0) < 500 {
            record(
                out,
                "wrong-source",
                serde_json::json!({"phase":name,"format":[first.width,first.height],"generated":colors,"expected":"small animated blue test window"}),
            )?;
            capture.stop().await;
            record(
                out,
                &format!("{name}-result"),
                serde_json::json!({"source_verified":false,"pointer_verified":false,"reason":"Selected image does not contain the generated window markers"}),
            )?;
            return Ok(());
        }
        record(
            out,
            &format!("{name}-source-check"),
            serde_json::json!({"format":[first.width,first.height],"generated":colors}),
        )?;
    }
    // Create the short-lived, strictly scoped encrypted transport only after consent.
    let scope = adapters()?
        .into_iter()
        .next()
        .context("No current private LAN adapter")?;
    let identity = Identity::load(&out.join("identity"))?;
    let host = HostHandle::start(&permit, session, &identity, scope.clone(), 0, rx).await?;
    let client = ClientHandle::start(
        scope.clone(),
        std::net::SocketAddrV4::new(scope.address, host.port),
        identity.fingerprint.clone(),
        JoinDetails {
            name: "Physical portal verifier".into(),
            computer: "same Ubuntu test machine".into(),
            os: "Linux".into(),
            code: None,
        },
    );
    let mut pipe = Pipe::new(client.frames.clone());
    let result = async {
        let f = pipe.fresh("encrypted physical capture", 20).await?;
        record(
            out,
            "phase",
            serde_json::json!({"phase":name,"state":"testing","format":[f.width,f.height]}),
        )?;
        if monitor {
            monitor_checks(out, &mut pipe, &capture, &host, &client, &permit).await?;
        } else {
            window_checks(out, name, cursor, &mut pipe, &capture).await?;
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;
    capture.stop().await;
    host.state
        .lock()
        .map_err(|_| anyhow::anyhow!("fixture lock"))?
        .session
        .fail_closed();
    host.changed();
    tokio::time::sleep(Duration::from_millis(300)).await;
    client.leave().await;
    host.stop().await;
    result?;
    record(
        out,
        &format!("{name}-cleanup"),
        serde_json::json!({"capture_stopped":true,"listener_and_client_closed":true}),
    )?;
    Ok(())
}

fn source_state(out: &Path) -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&std::fs::read(
        out.join("source-state.json"),
    )?)?)
}
fn extent(value: &serde_json::Value) -> Option<(f64, f64)> {
    let b = &value["dark_bbox"];
    let (w, h) = (
        b[2].as_f64()? - b[0].as_f64()? + 1.0,
        b[3].as_f64()? - b[1].as_f64()? + 1.0,
    );
    (w > 0.0 && h > 0.0).then_some((w, h))
}
async fn window_checks(
    out: &Path,
    name: &str,
    cursor: bool,
    pipe: &mut Pipe,
    capture: &Capture,
) -> Result<()> {
    command(out, "restore", serde_json::json!({}))?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        pipe.pump().await?;
        let state = source_state(out)?;
        let pointer = &state["pointer"];
        // The upper right is blank, away from white labels and blue animation.
        if state["inside"] == true
            && pointer[0].as_u64().is_some_and(|x| (500..600).contains(&x))
            && pointer[1].as_u64().is_some_and(|y| (90..120).contains(&y))
        {
            break;
        }
    }
    let values = pipe.observe(out, false, 3).await?;
    let mut strengths = values
        .iter()
        .filter_map(|v| {
            let p = &v["generated"]["cursor_patch"];
            let xy = &v["source_state"]["pointer"];
            if !xy[0].as_u64().is_some_and(|x| (500..600).contains(&x))
                || !xy[1].as_u64().is_some_and(|y| (90..120).contains(&y))
            {
                return None;
            }
            Some(p["white"].as_u64()? + p["black"].as_u64()?)
        })
        .collect::<Vec<_>>();
    strengths.sort_unstable();
    let strength = strengths.get(strengths.len() / 2).copied();
    let pointer_verified = strength.is_some_and(|n| if cursor { n >= 20 } else { n < 12 });
    let source_verified = values
        .iter()
        .all(|v| v["generated"]["blue"].as_u64().unwrap_or(0) >= 500);
    record(
        out,
        &format!("{name}-result"),
        serde_json::json!({"source_verified":source_verified,"pointer_verified":pointer_verified,"median_cursor_pixels":strength,"samples":values}),
    )?;
    if !cursor {
        return Ok(());
    }
    let mut geometry = vec![];
    for size in [[900, 500], [480, 760], [640, 360]] {
        let first = pipe.fresh("before resize", 5).await?;
        let previous = extent(&observer::analyze(&first, &source_state(out)?));
        command(out, "resize", serde_json::json!({"size":size}))?;
        let end = Instant::now() + Duration::from_secs(25);
        loop {
            pipe.pump().await?;
            let state = source_state(out)?;
            if state["size"] == serde_json::json!(size)
                && let Some(f) = pipe.frame()
            {
                let colors = observer::analyze(&f, &state);
                if let Some((w, h)) = extent(&colors) {
                    let changed = previous
                        .is_none_or(|(pw, ph)| (pw - w).abs() > 8.0 || (ph - h).abs() > 8.0);
                    let fills_frame = w / f.width as f64 > 0.8 && h / f.height as f64 > 0.7;
                    if changed
                        && fills_frame
                        && (w / h - size[0] as f64 / size[1] as f64).abs() < 0.03
                    {
                        geometry.push(serde_json::json!({"adapted":true,"source":size,"actual_source":state["size"],"decoded":[f.width,f.height],"content_bbox":colors["dark_bbox"]}));
                        break;
                    }
                }
            }
            if Instant::now() >= end {
                geometry.push(serde_json::json!({"source":size,"adapted":false}));
                break;
            }
        }
        pipe.observe(out, false, 1).await?;
    }
    record(
        out,
        "window-geometry",
        serde_json::json!({"cases":geometry}),
    )?;
    command(out, "minimize", serde_json::json!({}))?;
    let minimized = pipe.observe(out, false, 7).await?;
    let minimized_state = source_state(out)?;
    command(out, "restore", serde_json::json!({}))?;
    let restored = pipe.observe(out, false, 12).await?;
    let restored_state = source_state(out)?;
    let restored_verified = restored_state["wm_state"] == 1
        && restored
            .iter()
            .rev()
            .take(4)
            .all(|v| v["image"] == true && v["generated"]["blue"].as_u64().unwrap_or(0) >= 500);
    record(
        out,
        "window-minimize-restore",
        serde_json::json!({"minimized":minimized,"restored":restored,"minimized_state":minimized_state,"restored_state":restored_state,"restored_verified":restored_verified,"capture_error_after_action":capture.error()}),
    )?;
    Ok(())
}
async fn monitor_checks(
    out: &Path,
    pipe: &mut Pipe,
    capture: &Capture,
    host: &HostHandle,
    client: &ClientHandle,
    permit: &AdminPermit,
) -> Result<()> {
    let values = pipe.observe(out, true, 10).await?;
    ensure!(
        values.iter().all(|v| v["image"] == true),
        "Monitor frames stalled"
    );
    capture.pause()?;
    host.state
        .lock()
        .unwrap()
        .session
        .transition(permit, MediaState::Paused)?;
    host.changed();
    let paused = pipe.observe(out, true, 3).await?;
    ensure!(
        client.frames.borrow().is_none(),
        "Paused peer retained encoded imagery"
    );
    ensure!(
        paused.last().unwrap()["image"] == false,
        "Pause did not clear decoded frame"
    );
    let next = {
        let mut h = host.state.lock().unwrap();
        h.session.transition(permit, MediaState::Sharing)?;
        h.session.summary().generation
    };
    capture.resume(next)?;
    host.changed();
    pipe.fresh("physical monitor resume", 15).await?;
    let resumed = pipe.observe(out, true, 3).await?;
    record(
        out,
        "monitor-result",
        serde_json::json!({"samples":values,"paused":paused,"resumed":resumed,"saved_images_or_video":false}),
    )?;
    Ok(())
}
