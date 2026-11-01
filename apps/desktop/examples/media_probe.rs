//! Explicit developer integration probe, separate from the installed application.
//! Uses a real selected screen, VP8, pinned TLS signaling and WebRTC DTLS-SRTP.
#[allow(dead_code)]
#[path = "../src/backend.rs"]
mod backend;
#[path = "../src/timing.rs"]
mod timing;

use anyhow::{Context, Result, bail};
use iced::{
    Element, Length, Task,
    widget::{column, container, image, text},
};
use lancast_core::{
    auth::{AuthGate, hash_password},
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
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let file = args
        .get(2)
        .context("Usage: media_probe --host|--viewer INFO_FILE [SECONDS]")?
        .clone();
    let seconds = args
        .get(3)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(20);
    match args.get(1).map(String::as_str) {
        Some("--host") => tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()?
            .block_on(host(
                PathBuf::from(file),
                seconds,
                args.iter().any(|a| a == "--window"),
            )),
        Some("--viewer") => {
            let (frames, rx) = watch::channel(None);
            let (status, st) = watch::channel("Connecting".to_string());
            let terminal_status = st.clone();
            let ui_failed = Arc::new(AtomicBool::new(false));
            let terminal_failed = ui_failed.clone();
            let path = PathBuf::from(file);
            let service = args.iter().any(|a| a == "--service");
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("probe runtime");
                if let Err(e) = runtime.block_on(async {
                    if service {
                        service_viewer(path, seconds, frames, status.clone()).await
                    } else {
                        viewer(path, seconds, frames, status.clone()).await
                    }
                }) {
                    eprintln!("MEDIA PROBE FAILED: {e:#}");
                    status.send_replace(format!("FAILED: {e:#}"));
                }
            });
            iced::application(
                move || Probe {
                    frames: rx.clone(),
                    status: st.clone(),
                    handle: None,
                    last: None,
                    started: Instant::now(),
                    seconds,
                    decoded: 0,
                    report_at: Instant::now(),
                    exiting: false,
                    ui_failed: ui_failed.clone(),
                    delays: vec![],
                    last_update: None,
                    maximum_gap: Duration::ZERO,
                    first_frame_seconds: None,
                    ui_delay: Duration::from_millis(
                        std::env::var("LANCAST_PROBE_UI_DELAY_MS")
                            .ok()
                            .and_then(|value| value.parse::<u64>().ok())
                            .unwrap_or(0)
                            .min(1000),
                    ),
                },
                Probe::update,
                Probe::view,
            )
            .title("LANCast · live media verification")
            .window_size((1000.0, 700.0))
            .subscription(|_| iced::time::every(timing::UI_TICK).map(|_| Msg::Tick))
            .run()?;
            if terminal_failed.load(Ordering::Acquire) {
                bail!("The probe UI failed its fresh-frame or result-writing check");
            }
            if terminal_status.borrow().starts_with("FAILED:") {
                bail!("{}", terminal_status.borrow().as_str());
            }
            Ok(())
        }
        _ => bail!("Use --host or --viewer."),
    }
}
async fn host(path: PathBuf, seconds: u64, window: bool) -> Result<()> {
    let scope = adapters()?
        .into_iter()
        .next()
        .context("No supported private LAN adapter")?;
    let dir = probe_profile("lancast-probe");
    let identity = Identity::load(&dir)?;
    let mut store = lancast_storage::Store::open(dir.clone())?;
    let password = random_secret();
    let hash = hash_password(&password)?;
    let mut gate = AuthGate::new(true);
    gate.login("probe", &password, "probe", &hash)?;
    let permit = gate.permit()?;
    let quality = match std::env::var("LANCAST_PROBE_QUALITY").as_deref() {
        Ok("balanced") => Quality::Balanced,
        Ok("high") => Quality::High,
        _ => Quality::Low,
    };
    let mut s = Session::create(
        &permit,
        SessionConfig {
            title: "Live capture verification".into(),
            approval: true,
            quality,
            max_participants: 10,
            ..Default::default()
        },
        None,
    )?;
    s.transition(&permit, MediaState::Lobby)?;
    s.transition(&permit, MediaState::Sharing)?;
    let generation = s.summary().generation;
    store.sync_session(&s.summary(), &[])?;
    let (frames, mut rx) = watch::channel(None);
    let host = HostHandle::start(&permit, s, &identity, scope.clone(), 0, rx.clone()).await?;
    let capture = Capture::start(
        if window {
            Source::Window(0)
        } else {
            Source::Desktop
        },
        quality,
        generation,
        frames.clone(),
    )
    .await?;
    std::fs::write(
        &path,
        serde_json::to_vec(
            &serde_json::json!({"endpoint":format!("{}:{}",scope.address,host.port),"fingerprint":identity.fingerprint}),
        )?,
    )?;
    println!("HOST READY {} on {}", path.display(), scope);
    let start = Instant::now();
    let mut count = 0u64;
    let mut bytes = 0u64;
    let mut report_at = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        let events = {
            let mut h = host
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
            if h.session.summary().state == MediaState::Ended {
                bail!(
                    "The verification session ended unexpectedly; inspect its transport/attendance state."
                );
            }
            let pending = h
                .session
                .participants()
                .into_iter()
                .filter(|p| {
                    p.status == ParticipantStatus::Pending
                        && p.ip == scope.address
                        && p.name == "Media verification fixture"
                })
                .map(|p| p.id)
                .collect::<Vec<_>>();
            for id in pending {
                let c = h.session.approve(&permit, id)?;
                h.approved.insert(id, c);
            }
            h.events.drain(..).collect::<Vec<_>>()
        };
        // HostHandle deliberately fails closed if attendance cannot be saved.
        // A long-lived fixture must consume/persist events just like the app.
        for event in events {
            store.sync_session_at(&event.summary, &event.people, event.at, event.utc)?;
        }
        host.changed();
        if let Some(e) = capture.error() {
            bail!("{e}");
        }
        tokio::select! {_=tokio::time::sleep(Duration::from_millis(100))=>{},r=rx.changed()=>{r?;if let Some(f)=rx.borrow_and_update().clone(){if count==0 {println!("ENCODED FORMAT {}x{} at {} FPS",f.width,f.height,f.fps);}count+=1;bytes+=f.data.len() as u64;}}}
        if report_at.elapsed() >= Duration::from_secs(30) {
            println!(
                "HOST PROGRESS encoded={count} elapsed={:.1}s",
                start.elapsed().as_secs_f64()
            );
            report_at = Instant::now();
        }
    }
    capture.stop().await;
    host.state
        .lock()
        .map_err(|_| anyhow::anyhow!("lock"))?
        .session
        .fail_closed();
    host.changed();
    tokio::time::sleep(Duration::from_millis(300)).await;
    {
        let h = host
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
        store.sync_session(&h.session.summary(), &h.session.participants())?;
    }
    host.stop().await;
    let secs = start.elapsed().as_secs_f64();
    println!(
        "HOST RESULT encoded={count} elapsed={secs:.2}s fps={:.2} payload_mbps={:.3}",
        count as f64 / secs,
        bytes as f64 * 8.0 / secs / 1e6
    );
    write_metrics(
        &serde_json::json!({"role":"host", "encoded":count, "elapsed_seconds":secs,
        "fps":count as f64/secs,"payload_mbps":bytes as f64*8.0/secs/1e6,
        "quality":format!("{quality:?}")}),
    )?;
    drop(store);
    std::fs::remove_dir_all(dir)?;
    if count < 10 {
        bail!("Fewer than 10 real encoded screen frames.");
    }
    Ok(())
}
async fn viewer(
    path: PathBuf,
    seconds: u64,
    output: watch::Sender<Option<Arc<RgbaFrame>>>,
    status: watch::Sender<String>,
) -> Result<()> {
    let info: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let scope = adapters()?
        .into_iter()
        .next()
        .context("No private adapter")?;
    let endpoint = scope.parse_endpoint(info["endpoint"].as_str().context("endpoint")?)?;
    let client = ClientHandle::start(
        scope,
        endpoint,
        info["fingerprint"].as_str().context("fingerprint")?.into(),
        JoinDetails {
            name: "Media verification fixture".into(),
            computer: "Separate viewer process".into(),
            os: std::env::consts::OS.into(),
            code: None,
        },
    );
    let mut decoder = Decoder::new(output.clone())?;
    let mut frames = client.frames.clone();
    let mut states = client.status.clone();
    let start = Instant::now();
    let mut count = 0;
    let mut last = None;
    let mut report_at = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        tokio::select! {_=tokio::time::sleep(Duration::from_millis(100))=>{},r=states.changed()=>{r?;let s=states.borrow().clone();status.send_replace(s.message.clone());if s.finished {bail!("The connection finished: {}",s.message);}
        if s.state!=MediaState::Sharing {decoder.clear()?;output.send_replace(None);}},r=frames.changed()=>{r?;if let Some(f)=frames.borrow_and_update().clone()&& last!=Some((f.generation,f.sequence)){decoder.push(&f)?;last=Some((f.generation,f.sequence));count+=1;}}}
        if report_at.elapsed() >= Duration::from_secs(30) {
            println!(
                "VIEWER PROGRESS encoded_received={count} elapsed={:.1}s",
                start.elapsed().as_secs_f64()
            );
            report_at = Instant::now();
        }
    }
    client.leave().await;
    println!(
        "VIEWER RESULT encoded_received={count} elapsed={:.2}s",
        start.elapsed().as_secs_f64()
    );
    if count < 10 {
        bail!("Fewer than 10 received screen frames");
    }
    status.send_replace("DONE".into());
    Ok(())
}
#[derive(Clone, Debug)]
enum Msg {
    Tick,
}
struct Probe {
    frames: watch::Receiver<Option<Arc<RgbaFrame>>>,
    status: watch::Receiver<String>,
    handle: Option<image::Handle>,
    last: Option<Arc<RgbaFrame>>,
    started: Instant,
    seconds: u64,
    decoded: u64,
    report_at: Instant,
    exiting: bool,
    ui_failed: Arc<AtomicBool>,
    delays: Vec<u64>,
    last_update: Option<Instant>,
    maximum_gap: Duration,
    first_frame_seconds: Option<f64>,
    ui_delay: Duration,
}
impl Probe {
    fn update(&mut self, _: Msg) -> Task<Msg> {
        if self.status.borrow().starts_with("FAILED:") {
            return iced::exit();
        }
        // Release the watch read lock before rendering or injecting UI delay,
        // matching the normal application and preserving latest-frame delivery.
        let next = self.frames.borrow_and_update().clone();
        if let Some(f) = next
            && self.last.as_ref().is_none_or(|l| !Arc::ptr_eq(l, &f))
        {
            // Developer-only slow-consumer injection; the production UI is unchanged.
            std::thread::sleep(self.ui_delay);
            self.handle = Some(image::Handle::from_rgba(
                f.width,
                f.height,
                f.pixels.to_vec(),
            ));
            if let Some(previous) = self.last_update.replace(Instant::now()) {
                self.maximum_gap = self.maximum_gap.max(previous.elapsed());
            }
            self.first_frame_seconds
                .get_or_insert(self.started.elapsed().as_secs_f64());
            if let Some(delay) = visual_delay(&f) {
                self.delays.push(delay);
            }
            self.last = Some(f);
            self.decoded += 1;
        }
        if self.report_at.elapsed() >= Duration::from_secs(5) {
            println!(
                "ICED PROGRESS decoded_display_updates={} decoded_callbacks={} elapsed={:.1}s",
                self.decoded,
                self.last.as_ref().map_or(0, |f| f.decoded_number),
                self.started.elapsed().as_secs_f64()
            );
            self.report_at = Instant::now();
        }
        let done = self.status.borrow().as_str() == "DONE";
        if !done
            && (self
                .last_update
                .is_some_and(|last| last.elapsed() > Duration::from_secs(2))
                || self.started.elapsed() > Duration::from_secs(self.seconds + 20))
        {
            self.ui_failed.store(true, Ordering::Release);
            eprintln!(
                "MEDIA PROBE FAILED: fresh decoded imagery stalled or worker timed out; ui_updates={} decoded={} elapsed={:.1}s status={}",
                self.decoded,
                self.last.as_ref().map_or(0, |f| f.decoded_number),
                self.started.elapsed().as_secs_f64(),
                self.status.borrow().as_str()
            );
            self.status.borrow_and_update();
            // The runner also checks failure markers if the GUI exits first.
            return iced::exit();
        }
        if !self.exiting && done {
            self.exiting = true;
            println!(
                "ICED RESULT decoded_display_updates={} decoded_callbacks={}",
                self.decoded,
                self.last.as_ref().map_or(0, |f| f.decoded_number)
            );
            self.delays.sort_unstable();
            let percentile = |p: usize| {
                self.delays
                    .get((self.delays.len().saturating_sub(1) * p) / 100)
                    .copied()
            };
            let result = serde_json::json!({"role":"viewer", "ui_updates":self.decoded,
                "decoded_callbacks":self.last.as_ref().map_or(0,|f|f.decoded_number),
                "elapsed_seconds":self.started.elapsed().as_secs_f64(),
                "first_frame_seconds":self.first_frame_seconds,
                "maximum_ui_frame_gap_ms":self.maximum_gap.as_secs_f64()*1000.0,
                "visual_timestamp_samples":self.delays.len(),
                "source_to_ui_update_delay_ms":{"p50":percentile(50),"p95":percentile(95),"p99":percentile(99),"max":self.delays.last()}});
            if let Err(error) = write_metrics(&result) {
                self.ui_failed.store(true, Ordering::Release);
                eprintln!("MEDIA PROBE FAILED: {error:#}");
            }
            return iced::exit();
        }
        Task::none()
    }
    fn view(&self) -> Element<'_, Msg> {
        let mut c = column![
            text("LANCast · Real screen → VP8 → LAN WebRTC → VP8 decode → iced").size(20),
            text(self.status.borrow().clone()),
            text(format!("Decoded display updates: {}", self.decoded))
        ]
        .spacing(10)
        .padding(16);
        if let Some(h) = &self.handle {
            c = c.push(
                image(h.clone())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(iced::ContentFit::Contain),
            );
        }
        container(c).width(Length::Fill).height(Length::Fill).into()
    }
}

fn write_metrics(value: &serde_json::Value) -> Result<()> {
    if let Ok(path) = std::env::var("LANCAST_PROBE_METRICS") {
        std::fs::write(path, serde_json::to_vec_pretty(value)?)?;
    }
    Ok(())
}

fn probe_profile(prefix: &str) -> PathBuf {
    let root = std::env::var_os("LANCAST_PROBE_PROFILE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    root.join(format!("{prefix}-{}", uuid::Uuid::new_v4()))
}

fn visual_delay(frame: &RgbaFrame) -> Option<u64> {
    // Two inverse rows of 48 black/white cells supplied by performance-source.py.
    // This measures source paint -> decoded iced handle update, not display scanout.
    std::env::var_os("LANCAST_VISUAL_TIMESTAMP")?;
    let mut timestamp = 0u64;
    for bit in 0..48 {
        let x = 40 + 16 * bit;
        let read = |y: usize| -> Option<bool> {
            let start = (y * frame.width as usize + x) * 4;
            let rgb = frame.pixels.get(start..start + 3)?;
            let mean = rgb.iter().map(|v| u32::from(*v)).sum::<u32>() / 3;
            if mean < 64 {
                Some(false)
            } else if mean > 192 {
                Some(true)
            } else {
                None
            }
        };
        let value = read(42)?;
        if value == read(74)? {
            return None;
        }
        if value {
            timestamp |= 1 << bit;
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    now.checked_sub(timestamp).filter(|delay| *delay < 15_000)
}

async fn service_viewer(
    path: PathBuf,
    seconds: u64,
    output: watch::Sender<Option<Arc<RgbaFrame>>>,
    status: watch::Sender<String>,
) -> Result<()> {
    use backend::{Backend, Command};
    let info: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let endpoint = info["endpoint"].as_str().context("endpoint")?.to_string();
    let dir = probe_profile("lancast-service-probe");
    let mut backend = Backend::launch(Some(dir.clone()));
    let result = async {
        let scope = adapters()?.into_iter().next().context("No private LAN adapter")?;
        backend.commands.send(Command::Select(scope)).await?;
        backend.commands.send(Command::Inspect { endpoint: endpoint.clone() }).await?;
        let deadline = Instant::now()+Duration::from_secs(15);
        loop {
            if let Some(pairing) = backend.state.borrow().pairing.clone() {
                if pairing.fingerprint != info["fingerprint"].as_str().context("fingerprint")? {
                    bail!("Fixture host fingerprint changed");
                }
                break;
            }
            if Instant::now()>deadline { bail!("Service pairing timed out: {}",backend.state.borrow().notice); }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        backend.commands.send(Command::Trust).await?;
        backend.commands.send(Command::Join { endpoint, name:"Media verification fixture".into(),code:String::new() }).await?;
        let start = Instant::now();
        let mut received = 0u64;
        while start.elapsed()<Duration::from_secs(seconds) {
            tokio::select! {
                changed=backend.frames.changed()=>{ changed?; let frame=backend.frames.borrow_and_update().clone(); if frame.is_some(){received+=1;} output.send_replace(frame); },
                changed=backend.state.changed()=>{changed?;let snapshot=backend.state.borrow_and_update().clone();if let Some(state)=snapshot.viewer { if state.finished {bail!("Service viewer ended: {}",state.message);} status.send_replace(state.message); }},
                _=tokio::time::sleep(Duration::from_millis(100))=>{},
            }
        }
        println!("VIEWER RESULT service_decoded_updates={received} elapsed={:.2}s",start.elapsed().as_secs_f64());
        if received<10 {bail!("Fewer than 10 decoded service frames");}
        Ok(())
    }.await;
    let _ = backend.commands.send(Command::Quit).await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !backend.state.borrow().quit && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    drop(backend);
    std::fs::remove_dir_all(dir)?;
    result?;
    status.send_replace("DONE".into());
    Ok(())
}
