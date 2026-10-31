//! Explicit developer integration probe, separate from the installed application.
//! Uses a real selected screen, VP8, pinned TLS signaling and WebRTC DTLS-SRTP.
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
    sync::Arc,
    time::{Duration, Instant},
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
        Some("--host") => tokio::runtime::Runtime::new()?.block_on(host(
            PathBuf::from(file),
            seconds,
            args.iter().any(|a| a == "--window"),
        )),
        Some("--viewer") => {
            let (frames, rx) = watch::channel(None);
            let (status, st) = watch::channel("Connecting".to_string());
            let terminal_status = st.clone();
            let path = PathBuf::from(file);
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Runtime::new().expect("probe runtime");
                if let Err(e) = runtime.block_on(viewer(path, seconds, frames, status.clone())) {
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
                },
                Probe::update,
                Probe::view,
            )
            .title("LANCast · live media verification")
            .window_size((1000.0, 700.0))
            .subscription(|_| iced::time::every(Duration::from_millis(30)).map(|_| Msg::Tick))
            .run()?;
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
    let dir = std::env::temp_dir().join(format!("lancast-probe-{}", uuid::Uuid::new_v4()));
    let identity = Identity::load(&dir)?;
    let mut store = lancast_storage::Store::open(dir.clone())?;
    let password = random_secret();
    let hash = hash_password(&password)?;
    let mut gate = AuthGate::new(true);
    gate.login("probe", &password, "probe", &hash)?;
    let permit = gate.permit()?;
    let mut s = Session::create(
        &permit,
        SessionConfig {
            title: "Live capture verification".into(),
            approval: true,
            quality: Quality::Low,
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
        Quality::Low,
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
}
impl Probe {
    fn update(&mut self, _: Msg) -> Task<Msg> {
        if self.status.borrow().starts_with("FAILED:") {
            return iced::exit();
        }
        if let Some(f) = self.frames.borrow_and_update().clone()
            && self.last.as_ref().is_none_or(|l| !Arc::ptr_eq(l, &f))
        {
            self.handle = Some(image::Handle::from_rgba(
                f.width,
                f.height,
                f.pixels.to_vec(),
            ));
            self.last = Some(f);
            self.decoded += 1;
        }
        if self.report_at.elapsed() >= Duration::from_secs(30) {
            println!(
                "ICED PROGRESS decoded_display_updates={} decoded_callbacks={} elapsed={:.1}s",
                self.decoded,
                self.last.as_ref().map_or(0, |f| f.decoded_number),
                self.started.elapsed().as_secs_f64()
            );
            self.report_at = Instant::now();
        }
        if !self.exiting && self.started.elapsed() > Duration::from_secs(self.seconds + 1) {
            self.exiting = true;
            println!(
                "ICED RESULT decoded_display_updates={} decoded_callbacks={}",
                self.decoded,
                self.last.as_ref().map_or(0, |f| f.decoded_number)
            );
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
