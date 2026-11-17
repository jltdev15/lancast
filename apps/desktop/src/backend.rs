use anyhow::{Context, Result, bail};
use lancast_core::{
    auth::{self, AuthGate},
    scope::LanScope,
    *,
};
use lancast_media::{Capture, Decoder, Diagnostics, RgbaFrame, Source};
use lancast_network::{
    self as net,
    client::{ClientHandle, ClientStatus, JoinDetails},
    discovery::{Discovery, FoundSession},
    identity::Identity,
    server::HostHandle,
};
use lancast_storage::{History, Store};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};

#[derive(Clone, Debug)]
pub struct Pairing {
    pub endpoint: String,
    pub fingerprint: String,
    pub previous: Option<String>,
}
#[derive(Clone)]
pub struct Snapshot {
    pub has_admin: bool,
    pub authenticated: bool,
    pub scopes: Vec<LanScope>,
    pub selected: Option<LanScope>,
    pub discovery_status: String,
    pub sessions: Vec<FoundSession>,
    pub host: Option<SessionSummary>,
    pub participants: Vec<Participant>,
    pub fingerprint: String,
    pub code: Option<String>,
    pub viewer: Option<ClientStatus>,
    pub pairing: Option<Pairing>,
    pub preview: bool,
    pub notice: String,
    pub busy: bool,
    pub diagnostics: Diagnostics,
    pub history: Vec<History>,
    pub data_dir: String,
    pub quit: bool,
    pub retention_days: u32,
    pub encoded_fps: Option<f64>,
    pub encoded_mbps: Option<f64>,
    pub peer_error: Option<String>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            has_admin: false,
            authenticated: false,
            scopes: vec![],
            selected: None,
            discovery_status: "Select a LAN adapter to browse.".into(),
            sessions: vec![],
            host: None,
            participants: vec![],
            fingerprint: String::new(),
            code: None,
            viewer: None,
            pairing: None,
            preview: false,
            notice: "Loading local services…".into(),
            busy: true,
            diagnostics: Diagnostics::default(),
            history: vec![],
            data_dir: String::new(),
            quit: false,
            retention_days: 0,
            encoded_fps: None,
            encoded_mbps: None,
            peer_error: None,
        }
    }
}
pub enum Command {
    Setup {
        username: String,
        password: String,
    },
    Login {
        username: String,
        password: String,
    },
    Logout,
    ChangePassword {
        current: String,
        new: String,
    },
    Select(LanScope),
    Refresh,
    Create {
        config: SessionConfig,
        code: bool,
    },
    Preview(Source, bool),
    GoLive,
    Pause,
    Resume,
    StopSharing,
    End,
    Lock(bool),
    Approve(ParticipantId),
    Reject(ParticipantId),
    Remove(ParticipantId),
    Inspect {
        endpoint: String,
    },
    Trust,
    Join {
        endpoint: String,
        name: String,
        code: String,
    },
    Leave,
    Export(PathBuf),
    DeleteHistory,
    Retention(u32),
    Quit,
}
pub struct Backend {
    pub commands: mpsc::Sender<Command>,
    pub state: watch::Receiver<Snapshot>,
    pub frames: watch::Receiver<Option<Arc<RgbaFrame>>>,
}
impl Backend {
    pub fn launch(data_override: Option<PathBuf>) -> Self {
        let (commands, rx) = mpsc::channel(32);
        let (state_tx, state) = watch::channel(Snapshot::default());
        let (frame_tx, frames) = watch::channel(None);
        std::thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(3)
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    state_tx.send_modify(|s| {
                        s.notice = e.to_string();
                        s.busy = false;
                    });
                    return;
                }
            };
            runtime.block_on(async move {
                match Engine::new(state_tx.clone(), frame_tx, data_override) {
                    Ok(e) => e.run(rx).await,
                    Err(e) => {
                        state_tx.send_modify(|s| {
                            s.notice = format!("Cannot start LANCast: {e:#}");
                            s.busy = false;
                        });
                    }
                }
            });
        });
        Self {
            commands,
            state,
            frames,
        }
    }
}
struct Engine {
    store: Store,
    gate: AuthGate,
    identity: Identity,
    discovery: Option<Discovery>,
    host: Option<HostHandle>,
    client: Option<ClientHandle>,
    capture: Option<Capture>,
    capture_task: Option<tokio::task::JoinHandle<Result<Capture>>>,
    decoder: Option<Decoder>,
    encoded: watch::Sender<Option<Arc<EncodedFrame>>>,
    encoded_rx: watch::Receiver<Option<Arc<EncodedFrame>>>,
    output: watch::Sender<Option<Arc<RgbaFrame>>>,
    state: Snapshot,
    updates: watch::Sender<Snapshot>,
    last_decode: Option<(u64, u64)>,
    last_generation: u64,
    last_state: Option<MediaState>,
    save_at: Instant,
    metrics_at: Instant,
    metrics_frames: u64,
    metrics_bytes: u64,
    _lock: std::fs::File,
    last_poll_wall: chrono::DateTime<chrono::Utc>,
    lock_checked: Instant,
    lock_probe: lancast_media::LockProbe,
    adapter_checked: Instant,
}
impl Engine {
    fn new(
        updates: watch::Sender<Snapshot>,
        output: watch::Sender<Option<Arc<RgbaFrame>>>,
        data_override: Option<PathBuf>,
    ) -> Result<Self> {
        let dir = data_override
            .map(Ok)
            .unwrap_or_else(lancast_storage::data_dir)?;
        lancast_storage::protect_dir(&dir)?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("instance.lock"))?;
        lock.try_lock()
            .context("This data directory is already open in another LANCast process.")?;
        let mut store = Store::open(dir)?;
        store.apply_retention()?;
        store.event("application_started")?;
        let identity = Identity::load(&store.dir)?;
        let state = Snapshot {
            has_admin: store.admin()?.is_some(),
            scopes: net::adapters().unwrap_or_default(),
            fingerprint: identity.fingerprint.clone(),
            data_dir: store.dir.display().to_string(),
            history: store.history()?,
            retention_days: store.retention_days()?,
            diagnostics: lancast_media::diagnostics(),
            notice: String::new(),
            busy: false,
            ..Default::default()
        };
        let (encoded, encoded_rx) = watch::channel(None);
        Ok(Self {
            store,
            gate: AuthGate::new(!cfg!(feature = "viewer-only")),
            identity,
            discovery: None,
            host: None,
            client: None,
            capture: None,
            capture_task: None,
            decoder: None,
            encoded,
            encoded_rx,
            output,
            state,
            updates,
            last_decode: None,
            last_generation: 0,
            last_state: None,
            save_at: Instant::now(),
            metrics_at: Instant::now(),
            metrics_frames: 0,
            metrics_bytes: 0,
            _lock: lock,
            last_poll_wall: chrono::Utc::now(),
            lock_checked: Instant::now(),
            lock_probe: lancast_media::LockProbe::default(),
            adapter_checked: Instant::now(),
        })
    }
    async fn run(mut self, mut commands: mpsc::Receiver<Command>) {
        self.publish();
        let mut tick = tokio::time::interval(Duration::from_millis(40));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            // Wake on encoded media as well as housekeeping. Sampling only every
            // 40 ms loses frames at the 25 FPS profile when timers drift, forcing
            // VP8 to wait for another keyframe despite a healthy connection.
            let mut media = self
                .client
                .as_ref()
                .map_or_else(|| self.encoded_rx.clone(), |client| client.frames.clone());
            let receive_media = media.has_changed().is_ok()
                && (self.capture.is_some()
                    || self.client.as_ref().is_some_and(|client| {
                        let status = client.status.borrow();
                        status.admitted && status.state == MediaState::Sharing
                    }));
            tokio::select! {
                cmd = commands.recv() => {
                    let Some(cmd) = cmd else { break };
                    let quit = matches!(cmd, Command::Quit);
                    self.state.notice.clear();
                    if let Err(e) = self.command(cmd).await {
                        let _ = self.store.event("command_failed");
                        self.state.notice = e.to_string();
                        self.state.busy = false;
                    }
                    if quit { break; }
                    self.publish();
                },
                _ = tick.tick() => {
                    if let Err(e) = self.poll().await { self.state.notice = e.to_string(); }
                    self.publish();
                },
                _ = media.changed(), if receive_media => {
                    // Frames only feed the decoder here; the UI reads decoded
                    // images from its own channel and the 40 ms tick publishes
                    // state, so a per-frame Snapshot clone is unnecessary.
                    if let Err(e) = self.ingest() {
                        // Acknowledge a failed wake so an unread version cannot
                        // spin the actor; the latest value remains for retry.
                        if let Some(client) = &mut self.client {
                            let _ = client.frames.borrow_and_update();
                        } else {
                            let _ = self.encoded_rx.borrow_and_update();
                        }
                        self.state.notice = e.to_string();
                        self.publish();
                    }
                },
            }
        }
        let _ = self.end().await;
        if let Some(c) = self.client.take() {
            c.leave().await;
        }
        self.output.send_replace(None);
        self.state.quit = true;
        self.publish();
    }
    fn publish(&self) {
        self.updates.send_replace(self.state.clone());
    }
    fn scope(&self) -> Result<LanScope> {
        self.state
            .selected
            .clone()
            .context("Select a physical Ethernet or Wi-Fi adapter first.")
    }
    fn clear(&mut self) {
        self.decoder = None;
        self.output.send_replace(None);
        self.last_decode = None;
    }
    async fn command(&mut self, cmd: Command) -> Result<()> {
        self.store.event("local_command")?;
        match cmd {
            Command::Setup { username, password } => {
                if !self.gate.hosting_enabled() {
                    bail!("Hosting is disabled in this viewer-only build.");
                }
                let hash = auth::hash_password(&password)?;
                self.store.setup_admin(&username, &hash)?;
                self.state.has_admin = true;
                self.gate
                    .login(username.trim(), &password, username.trim(), &hash)?;
                self.state.authenticated = true;
            }
            Command::Login { username, password } => {
                let (name, hash) = self
                    .store
                    .admin()?
                    .context("Create a local administrator first.")?;
                self.gate.login(&username, &password, &name, &hash)?;
                self.state.authenticated = true;
            }
            Command::Logout => {
                if self.host.is_some() {
                    bail!("End the active session before logging out.");
                }
                self.gate.logout();
                self.state.authenticated = false;
            }
            Command::ChangePassword { current, new } => {
                self.gate.permit()?;
                let (_, hash) = self.store.admin()?.context("No administrator exists.")?;
                auth::verify(&current, &hash)?;
                self.store.change_password(&auth::hash_password(&new)?)?;
                self.state.notice = "Password changed locally.".into();
            }
            Command::Refresh => {
                self.state.scopes = net::adapters()?;
                self.state.history = self.store.history()?;
            }
            Command::Select(scope) => {
                if self.host.is_some() || self.client.is_some() {
                    bail!("Leave or end the session before changing adapters.");
                }
                if !net::still_present(&scope) {
                    bail!("The selected physical adapter is no longer available.");
                }
                self.state.selected = Some(scope.clone());
                self.state.pairing = None;
                match Discovery::new(scope) {
                    Ok(d) => {
                        self.discovery = Some(d);
                        self.state.discovery_status = "Browsing this LAN using mDNS.".into();
                    }
                    Err(e) => {
                        self.discovery = None;
                        self.state.discovery_status = format!(
                            "Discovery unavailable: {e}. Connect using IP address and port."
                        );
                    }
                }
            }
            Command::Create { config, code } => {
                let permit = self.gate.permit()?;
                if self.host.is_some() || self.client.is_some() {
                    bail!("Only one session can run in this application instance.");
                }
                let code = code.then(access_code);
                let mut session = Session::create(&permit, config, code.as_deref())?;
                session.transition(&permit, MediaState::Lobby)?;
                let summary = session.summary();
                let scope = self.scope()?;
                let host = HostHandle::start(
                    &permit,
                    session,
                    &self.identity,
                    scope,
                    SIGNALING_PORT,
                    self.encoded_rx.clone(),
                )
                .await?;
                if let Err(error) = self.store.sync_session(&summary, &[]) {
                    host.stop().await;
                    return Err(error.context("Cannot save attendance. The lobby was not opened. Free disk space or repair storage before retrying."));
                }
                if let Some(d) = &mut self.discovery
                    && let Err(e) = d.advertise(&summary, host.port)
                {
                    self.state.discovery_status =
                        format!("Advertisement failed: {e}. Use the LAN address.");
                }
                self.host = Some(host);
                self.state.host = Some(summary);
                self.state.code = code;
                self.state.notice =
                    "Lobby open. Capture begins only when you select a source.".into();
            }
            Command::Preview(source, cursor) => {
                self.gate.permit()?;
                let summary = self.state.host.clone().context("Create a session first.")?;
                if !matches!(summary.state, MediaState::Lobby) {
                    bail!("Stop sharing before selecting a different source.");
                }
                if self.capture_task.is_some() {
                    bail!("A source selection is already pending.");
                }
                if let Some(c) = self.capture.take() {
                    c.stop().await;
                }
                self.clear();
                self.state.preview = false;
                self.state.busy = true;
                let quality = summary.config.quality;
                let generation = summary.generation + 1;
                let output = self.encoded.clone();
                self.capture_task = Some(tokio::spawn(async move {
                    Capture::start_with_cursor(source, quality, generation, output, cursor).await
                }));
                self.state.notice="Select the screen or window in the operating system chooser. Preview stays local until you start broadcasting.".into();
            }
            Command::GoLive => {
                let permit = self.gate.permit()?;
                if self.capture.is_none() {
                    bail!("Select and preview a source first.");
                }
                let h = self.host.as_ref().context("No session exists.")?;
                {
                    let mut h = h
                        .state
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
                    h.session.transition(&permit, MediaState::Sharing)?;
                    h.record()?;
                }
                self.state.preview = false;
                h.changed();
            }
            Command::Pause => {
                let permit = self.gate.permit()?;
                if let Some(c) = &self.capture {
                    c.pause()?;
                }
                let h = self.host.as_ref().context("No active session.")?;
                h.state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Session lock failed"))?
                    .session
                    .transition(&permit, MediaState::Paused)?;
                h.changed();
                self.encoded.send_replace(None);
                self.clear();
            }
            Command::Resume => {
                let permit = self.gate.permit()?;
                let h = self.host.as_ref().context("No active session.")?;
                let generation = {
                    let mut h = h
                        .state
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
                    h.session.transition(&permit, MediaState::Sharing)?;
                    h.record()?;
                    h.session.summary().generation
                };
                let result = self
                    .capture
                    .as_ref()
                    .context("Select a source again.")?
                    .resume(generation);
                h.changed();
                result?;
            }
            Command::StopSharing => {
                self.gate.permit()?;
                self.stop_sharing().await?;
            }
            Command::End => {
                self.gate.permit()?;
                self.end().await?;
            }
            Command::Lock(locked) => {
                let permit = self.gate.permit()?;
                let h = self.host.as_ref().context("No session exists.")?;
                h.state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Session lock failed"))?
                    .session
                    .set_locked(&permit, locked);
                h.changed();
            }
            Command::Approve(id) => {
                let permit = self.gate.permit()?;
                let h = self.host.as_ref().context("No session exists.")?;
                {
                    let mut h = h
                        .state
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
                    let credential = h.session.approve(&permit, id)?;
                    h.approved.insert(id, credential);
                    h.record()?;
                }
                h.changed();
            }
            Command::Reject(id) | Command::Remove(id) => {
                let permit = self.gate.permit()?;
                let h = self.host.as_ref().context("No session exists.")?;
                {
                    let mut h = h
                        .state
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
                    if matches!(cmd, Command::Reject(_)) {
                        h.session.reject(&permit, id);
                    } else {
                        h.session.remove(&permit, id);
                    }
                    h.approved.remove(&id);
                    h.record()?;
                }
                h.changed();
            }
            Command::Inspect { endpoint } => {
                if self.host.is_some() || self.client.is_some() {
                    bail!("Leave or end the session before pairing.");
                }
                let scope = self.scope()?;
                let address = scope.parse_endpoint(&endpoint)?;
                let endpoint = address.to_string();
                let observed = net::identity::inspect(&scope, address).await?;
                let previous = self.store.trusted(&endpoint)?;
                if previous.as_ref() == Some(&observed) {
                    self.state.pairing = None;
                    self.state.notice =
                        "The host matches your previously approved fingerprint. You can join."
                            .into();
                } else {
                    self.state.pairing = Some(Pairing {
                        endpoint,
                        fingerprint: observed,
                        previous,
                    });
                }
            }
            Command::Trust => {
                let p = self
                    .state
                    .pairing
                    .as_ref()
                    .context("Inspect a host fingerprint first.")?;
                self.store.remember(&p.endpoint, &p.fingerprint)?;
                self.state.pairing = None;
                self.state.notice =
                    "Host identity approved. You can now submit a join request.".into();
            }
            Command::Join {
                endpoint,
                name,
                code,
            } => {
                if self.host.is_some() || self.client.is_some() {
                    bail!("Only one session can run in this instance.");
                }
                let name = full_name(&name)?;
                if code.len() > 128 {
                    bail!("The access code is too long.");
                }
                let scope = self.scope()?;
                let address = scope.parse_endpoint(&endpoint)?;
                let pin = self
                    .store
                    .trusted(&address.to_string())?
                    .context("Inspect this host and compare its fingerprint before joining.")?;
                let computer = std::env::var("COMPUTERNAME")
                    .or_else(|_| std::fs::read_to_string("/etc/hostname"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                self.clear();
                self.client = Some(ClientHandle::start(
                    scope,
                    address,
                    pin,
                    JoinDetails {
                        name,
                        computer,
                        os: std::env::consts::OS.into(),
                        code: (!code.is_empty()).then_some(code),
                    },
                ));
                self.state.viewer = Some(ClientStatus::default());
            }
            Command::Leave => {
                if let Some(c) = self.client.take() {
                    c.leave().await;
                }
                self.state.viewer = None;
                self.clear();
            }
            Command::Export(path) => {
                self.store.export_csv(&path)?;
                self.state.notice = format!("Attendance exported to {}", path.display());
            }
            Command::DeleteHistory => {
                if self.host.is_some() {
                    bail!("End the session before deleting history.");
                }
                self.store.delete_history()?;
                self.state.history = self.store.history()?;
                self.state.notice = "Local session and attendance history deleted.".into();
            }
            Command::Retention(days) => {
                self.store.set_retention(days)?;
                self.state.retention_days = days;
                self.state.history = self.store.history()?;
                self.state.notice = "Local attendance retention updated.".into();
            }
            Command::Quit => {}
        }
        Ok(())
    }
    async fn stop_sharing(&mut self) -> Result<()> {
        if let Some(task) = self.capture_task.take() {
            task.abort();
        }
        self.state.busy = false;
        if let Some(c) = self.capture.take() {
            c.stop().await;
        }
        self.encoded.send_replace(None);
        self.clear();
        self.state.preview = false;
        if let Some(h) = &self.host {
            let permit = self.gate.permit()?;
            let mut inner = h
                .state
                .lock()
                .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
            if matches!(
                inner.session.summary().state,
                MediaState::Sharing | MediaState::Paused
            ) {
                inner.session.transition(&permit, MediaState::Lobby)?;
            }
            drop(inner);
            h.changed();
        }
        Ok(())
    }
    async fn end(&mut self) -> Result<()> {
        // Storage and capture errors must never skip listener/media teardown.
        let mut result = self.stop_sharing().await;
        if let Some(h) = self.host.take() {
            let final_state = h
                .state
                .lock()
                .map(|mut inner| {
                    inner.session.fail_closed();
                    (
                        inner.session.summary(),
                        inner.session.participants(),
                        inner.events.drain(..).collect::<Vec<_>>(),
                    )
                })
                .map_err(|_| anyhow::anyhow!("Session lock failed"));
            h.changed();
            tokio::time::sleep(Duration::from_millis(300)).await;
            h.stop().await;
            let saved = final_state.and_then(|(summary, people, events)| {
                for e in events {
                    self.store
                        .sync_session_at(&e.summary, &e.people, e.at, e.utc)?;
                }
                self.store.sync_session(&summary, &people)
            });
            result = result.and(saved);
        }
        if let Some(d) = &mut self.discovery {
            d.remove_advertisement();
        }
        self.state.host = None;
        self.state.peer_error = None;
        self.state.participants.clear();
        self.state.code = None;
        match self.store.history() {
            Ok(history) => self.state.history = history,
            Err(error) => result = result.and(Err(error)),
        }
        result
    }
    async fn poll(&mut self) -> Result<()> {
        let now = chrono::Utc::now();
        let gap = (now - self.last_poll_wall).num_seconds().abs();
        self.last_poll_wall = now;
        if self.capture.is_some() && gap > 3 {
            self.stop_sharing().await?;
            self.state.notice="Sharing stopped after a clock jump or system suspension. Select a source explicitly to share again.".into();
        }
        if self.capture.is_some() && self.lock_checked.elapsed() > Duration::from_secs(1) {
            self.lock_checked = Instant::now();
            let locked =
                tokio::time::timeout(Duration::from_millis(300), self.lock_probe.locked()).await;
            if locked.is_err() {
                // A stalled call may mean a stale bus connection; reconnect next time.
                self.lock_probe.reset();
            }
            if locked.ok().flatten() == Some(true) {
                self.stop_sharing().await?;
                self.state.notice="Sharing stopped because the desktop was locked. Select a source explicitly to share again.".into();
            }
        }

        if self.capture_task.as_ref().is_some_and(|t| t.is_finished()) {
            let task = self
                .capture_task
                .take()
                .context("Capture task disappeared.")?;
            self.state.busy = false;
            match task.await? {
                Ok(c) => {
                    self.capture = Some(c);
                    self.state.preview = true;
                    self.state.notice="Source ready. Check the preview, then start broadcasting. Sharing this app can create a mirror effect.".into();
                }
                Err(e) => {
                    self.state.preview = false;
                    self.state.notice = format!("Capture unavailable: {e:#}");
                }
            }
        }
        if let Some(d) = &mut self.discovery {
            d.poll();
            self.state.sessions = d.found.values().cloned().collect();
            self.state.sessions.sort_by(|a, b| a.title.cmp(&b.title));
        }
        if let Some(c) = &self.capture
            && let Some(error) = c.error()
        {
            self.stop_sharing().await?;
            self.state.notice = error;
        }
        // Interface enumeration (getifaddrs plus per-adapter sysfs/IP Helper
        // checks) is checked once per second, matching the host listener's
        // own adapter check; sockets stay bound to the interface meanwhile.
        let check_adapter = self.adapter_checked.elapsed() >= Duration::from_secs(1);
        if check_adapter {
            self.adapter_checked = Instant::now();
        }
        if check_adapter
            && self
                .state
                .selected
                .as_ref()
                .is_some_and(|s| !net::still_present(s))
        {
            self.end().await?;
            if let Some(c) = self.client.take() {
                c.leave().await;
            }
            self.discovery = None;
            self.state.selected = None;
            self.state.viewer = None;
            self.clear();
            self.state.notice="The selected adapter was lost or its address changed. Select an adapter and create or join a new session.".into();
        }
        if let Some(h) = &self.host {
            self.state.peer_error = h
                .last_error
                .borrow()
                .as_ref()
                .map(|s| s.chars().take(300).collect());
            // Take one consistent snapshot under the session lock, then commit
            // to SQLite after releasing it. Every viewer fan-out task locks the
            // same mutex per frame and must not wait on a disk sync. Events
            // that were not committed are re-queued in order, so `end()` and
            // the backlog bound still see them.
            let saved = (|| -> Result<_> {
                let (mut events, summary, people) = {
                    let mut inner = h
                        .state
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
                    (
                        std::mem::take(&mut inner.events),
                        inner.session.summary(),
                        inner.session.participants(),
                    )
                };
                let written = (|| -> Result<()> {
                    while let Some(e) = events.front() {
                        self.store
                            .sync_session_at(&e.summary, &e.people, e.at, e.utc)?;
                        events.pop_front();
                    }
                    if self.save_at.elapsed() > Duration::from_secs(1) {
                        self.store.sync_session(&summary, &people)?;
                        self.save_at = Instant::now();
                    }
                    Ok(())
                })();
                if !events.is_empty()
                    && let Ok(mut inner) = h.state.lock()
                {
                    while let Some(e) = events.pop_back() {
                        inner.events.push_front(e);
                    }
                }
                written.map(|()| (summary, people))
            })();
            let (summary, people) = match saved {
                Ok(saved) => saved,
                Err(error) => {
                    let _ = self.end().await;
                    return Err(error.context("Attendance could not be saved. Sharing and the session were stopped. Free disk space or repair storage, then restart LANCast; history includes only successfully saved activity."));
                }
            };
            let h = self.host.as_ref().context("Session stopped")?;
            let advertise = self
                .state
                .host
                .as_ref()
                .is_none_or(|s| s.locked != summary.locked || s.state != summary.state);
            if advertise
                && summary.state != MediaState::Ended
                && let Some(d) = &mut self.discovery
            {
                d.advertise(&summary, h.port)?;
            }
            self.state.host = Some(summary);
            self.state.participants = people;
        }
        if self
            .state
            .host
            .as_ref()
            .is_some_and(|s| s.state == MediaState::Ended)
        {
            self.end().await?;
            self.state.notice =
                "The session stopped safely. Create a new lobby to continue.".into();
        }
        self.ingest()?;
        if self.client.is_some() && self.state.viewer.as_ref().is_some_and(|v| v.finished) {
            if let Some(c) = self.client.take() {
                c.leave().await;
            }
            self.state.notice = self
                .state
                .viewer
                .as_ref()
                .map_or_else(String::new, |v| v.message.clone());
            self.clear();
        }
        if self.metrics_at.elapsed() >= Duration::from_secs(2) {
            let secs = self.metrics_at.elapsed().as_secs_f64();
            self.state.encoded_fps =
                (self.metrics_frames > 0).then_some(self.metrics_frames as f64 / secs);
            self.state.encoded_mbps = (self.metrics_frames > 0)
                .then_some(self.metrics_bytes as f64 * 8.0 / secs / 1_000_000.0);
            self.metrics_at = Instant::now();
            self.metrics_frames = 0;
            self.metrics_bytes = 0;
        }
        Ok(())
    }
    /// Media-only step, run on every encoded-frame wake. Housekeeping (adapter,
    /// lock, storage, discovery, capture errors) stays on the 40 ms timer so a
    /// 25 FPS stream does not repeat it per frame. Generation/admission gating
    /// is still applied here before any frame reaches the decoder.
    fn ingest(&mut self) -> Result<()> {
        let mut next = None;
        if let Some(c) = &mut self.client {
            let status = c.status.borrow().clone();
            if self.last_generation != status.generation
                || self.last_state != Some(status.state)
                || !status.admitted
            {
                self.decoder = None;
                self.output.send_replace(None);
                self.last_decode = None;
            }
            self.last_generation = status.generation;
            self.last_state = Some(status.state);
            if status.admitted && status.state == MediaState::Sharing {
                next = c.frames.borrow_and_update().clone();
            }
            self.state.viewer = Some(status);
        } else if self.capture.is_some() {
            next = self.encoded_rx.borrow_and_update().clone();
        }
        if let Some(f) = next {
            let key = (f.generation, f.sequence);
            if self.last_decode != Some(key) {
                // A decoder that hit corrupt data stops producing frames; it
                // previously stayed blank until a reconnect. Replace it, and
                // the new one resumes at the next keyframe.
                if self.decoder.as_ref().is_some_and(Decoder::failed) {
                    self.decoder = None;
                }
                if self.decoder.is_none() {
                    self.decoder = Some(Decoder::new(self.output.clone())?);
                }
                if let Some(d) = &mut self.decoder
                    && d.push(&f).is_err()
                {
                    self.decoder = None;
                }
                self.last_decode = Some(key);
                self.metrics_frames += 1;
                self.metrics_bytes += f.data.len() as u64;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn service_enforces_admin_profile_and_password_change() {
        let dir = std::env::temp_dir().join(format!("lancast-engine-{}", uuid::Uuid::new_v4()));
        let (updates, _) = watch::channel(Snapshot::default());
        let (frames, _) = watch::channel(None);
        let mut e = Engine::new(updates, frames, Some(dir.clone())).unwrap();
        assert!(
            e.command(Command::Create {
                config: SessionConfig {
                    title: "Forbidden".into(),
                    ..Default::default()
                },
                code: false
            })
            .await
            .is_err()
        );
        let setup = e
            .command(Command::Setup {
                username: "teacher".into(),
                password: "initial offline password".into(),
            })
            .await;
        if cfg!(feature = "viewer-only") {
            assert!(setup.is_err());
            assert!(!e.state.authenticated);
        } else {
            setup.unwrap();
            assert!(e.state.authenticated);
            assert!(
                e.command(Command::ChangePassword {
                    current: "incorrect".into(),
                    new: "new offline password".into()
                })
                .await
                .is_err()
            );
            e.command(Command::ChangePassword {
                current: "initial offline password".into(),
                new: "new offline password".into(),
            })
            .await
            .unwrap();
            e.command(Command::Logout).await.unwrap();
            assert!(
                e.command(Command::Login {
                    username: "teacher".into(),
                    password: "initial offline password".into()
                })
                .await
                .is_err()
            );
            e.command(Command::Login {
                username: "teacher".into(),
                password: "new offline password".into(),
            })
            .await
            .unwrap();
        }
        drop(e);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    #[cfg(not(feature = "viewer-only"))]
    #[tokio::test]
    #[ignore = "real LAN/mDNS/X11 service workflow; run explicitly with an isolated DISPLAY"]
    async fn offline_service_pairing_discovery_join_share_and_export() {
        assert!(!lancast_media::uses_portal());
        let root = std::env::temp_dir().join(format!("lancast-workflow-{}", uuid::Uuid::new_v4()));
        let make_engine = |name| {
            let (updates, _) = watch::channel(Snapshot::default());
            let (frames, _) = watch::channel(None);
            Engine::new(updates, frames, Some(root.join(name))).unwrap()
        };
        let mut host = make_engine("host");
        let mut viewer = make_engine("viewer");
        host.command(Command::Setup {
            username: "fixture".into(),
            password: "offline workflow password".into(),
        })
        .await
        .unwrap();
        host.command(Command::Logout).await.unwrap();
        host.command(Command::Login {
            username: "fixture".into(),
            password: "offline workflow password".into(),
        })
        .await
        .unwrap();
        let scope = host
            .state
            .scopes
            .first()
            .expect("private physical LAN")
            .clone();
        host.command(Command::Select(scope.clone())).await.unwrap();
        viewer
            .command(Command::Select(scope.clone()))
            .await
            .unwrap();
        let title = format!("Workflow {}", uuid::Uuid::new_v4());
        host.command(Command::Create {
            config: SessionConfig {
                title: title.clone(),
                quality: Quality::Low,
                ..Default::default()
            },
            code: true,
        })
        .await
        .unwrap();
        settle(&mut viewer, |v| {
            v.state.sessions.iter().any(|s| s.title == title)
        })
        .await;
        let endpoint = format!("{}:{}", scope.address, SIGNALING_PORT);
        let code = host.state.code.clone().unwrap();
        assert!(
            viewer
                .command(Command::Join {
                    endpoint: endpoint.clone(),
                    name: "Workflow viewer".into(),
                    code: code.clone()
                })
                .await
                .is_err(),
            "Joining requires an approved pin"
        );
        viewer
            .command(Command::Inspect {
                endpoint: endpoint.clone(),
            })
            .await
            .unwrap();
        assert_eq!(
            viewer.state.pairing.as_ref().unwrap().fingerprint,
            host.identity.fingerprint
        );
        viewer.command(Command::Trust).await.unwrap();
        viewer
            .command(Command::Join {
                endpoint,
                name: "Workflow viewer".into(),
                code,
            })
            .await
            .unwrap();
        settle(&mut host, |h| {
            h.state.participants.iter().any(|p| {
                p.name == "Workflow viewer"
                    && p.ip == scope.address
                    && p.status == ParticipantStatus::Pending
            })
        })
        .await;
        let id = host
            .state
            .participants
            .iter()
            .find(|p| p.name == "Workflow viewer" && p.ip == scope.address)
            .unwrap()
            .id;
        host.command(Command::Approve(id)).await.unwrap();
        host.command(Command::Preview(Source::Desktop, true))
            .await
            .unwrap();
        settle(&mut host, |h| h.state.preview).await;
        viewer.poll().await.unwrap();
        assert!(viewer.output.borrow().is_none(), "Preview is local only");
        host.command(Command::GoLive).await.unwrap();
        settle(&mut viewer, |v| v.output.borrow().is_some()).await;
        let generation = viewer.state.viewer.as_ref().unwrap().generation;
        host.command(Command::Pause).await.unwrap();
        settle(&mut viewer, |v| {
            v.state
                .viewer
                .as_ref()
                .is_some_and(|s| s.state == MediaState::Paused)
        })
        .await;
        assert!(viewer.output.borrow().is_none());
        host.command(Command::Resume).await.unwrap();
        settle(&mut viewer, |v| {
            v.output.borrow().is_some()
                && v.state
                    .viewer
                    .as_ref()
                    .is_some_and(|s| s.generation > generation)
        })
        .await;
        host.command(Command::StopSharing).await.unwrap();
        settle(&mut viewer, |v| {
            v.state
                .viewer
                .as_ref()
                .is_some_and(|s| s.state == MediaState::Lobby)
        })
        .await;
        assert!(viewer.output.borrow().is_none());
        host.command(Command::End).await.unwrap();
        settle(&mut viewer, |v| v.client.is_none()).await;
        let csv = root.join("attendance.csv");
        host.command(Command::Export(csv.clone())).await.unwrap();
        assert!(
            std::fs::read_to_string(csv)
                .unwrap()
                .contains("Workflow viewer")
        );
        host.command(Command::DeleteHistory).await.unwrap();
        assert!(host.state.history.is_empty());
        // A new class must open immediately on the same configured port.
        host.command(Command::Create {
            config: SessionConfig {
                title: "Immediate restart fixture".into(),
                ..Default::default()
            },
            code: false,
        })
        .await
        .unwrap();
        host.command(Command::End).await.unwrap();
        host.command(Command::Logout).await.unwrap();
        viewer.command(Command::Leave).await.unwrap();
        drop(viewer);
        drop(host);
        std::fs::remove_dir_all(root).unwrap();
    }
    async fn settle(engine: &mut Engine, condition: impl Fn(&Engine) -> bool) {
        let permission_pending = lancast_media::uses_portal() && engine.capture_task.is_some();
        let deadline =
            Instant::now() + Duration::from_secs(if permission_pending { 120 } else { 10 });
        while !condition(engine) {
            assert!(
                Instant::now() < deadline,
                "Timed out waiting for a real service transition"
            );
            engine.poll().await.unwrap();
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }
    #[tokio::test]
    #[ignore = "requires a real private LAN and isolated X11 DISPLAY or interactive Wayland permission"]
    async fn real_capture_session_preview_pause_resume_stop_and_attendance() {
        if cfg!(feature = "viewer-only") {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("lancast-live-engine-{}", uuid::Uuid::new_v4()));
        let (updates, _) = watch::channel(Snapshot::default());
        let (frames, _) = watch::channel(None);
        let mut e = Engine::new(updates, frames, Some(dir.clone())).unwrap();
        e.command(Command::Setup {
            username: "fixture".into(),
            password: "temporary live fixture password".into(),
        })
        .await
        .unwrap();
        let scope = e
            .state
            .scopes
            .first()
            .expect("private physical LAN")
            .clone();
        e.command(Command::Select(scope.clone())).await.unwrap();
        e.command(Command::Create {
            config: SessionConfig {
                title: "Real lifecycle fixture".into(),
                quality: Quality::Low,
                ..Default::default()
            },
            code: false,
        })
        .await
        .unwrap();
        let mut viewer = ClientHandle::start(
            scope.clone(),
            std::net::SocketAddrV4::new(scope.address, SIGNALING_PORT),
            e.identity.fingerprint.clone(),
            JoinDetails {
                name: "Lifecycle fixture".into(),
                computer: "separate client task".into(),
                os: "Linux".into(),
                code: None,
            },
        );
        settle(&mut e, |e| {
            e.state.participants.iter().any(|p| {
                p.name == "Lifecycle fixture"
                    && p.ip == scope.address
                    && p.status == ParticipantStatus::Pending
            })
        })
        .await;
        let id = e
            .state
            .participants
            .iter()
            .find(|p| p.name == "Lifecycle fixture" && p.ip == scope.address)
            .unwrap()
            .id;
        e.command(Command::Approve(id)).await.unwrap();
        let source = if lancast_media::uses_portal() {
            Source::Window(0)
        } else {
            Source::Desktop
        };
        e.command(Command::Preview(source, true)).await.unwrap();
        settle(&mut e, |e| e.state.preview).await;
        assert!(
            viewer.frames.borrow().is_none(),
            "Local preview must not broadcast"
        );
        e.command(Command::GoLive).await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                e.poll().await.unwrap();
                if viewer.frames.borrow().is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .unwrap();
        let generation = viewer.frames.borrow().as_ref().unwrap().generation;
        e.command(Command::Pause).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if viewer.status.borrow().state == MediaState::Paused {
                    break;
                }
                viewer.status.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(viewer.frames.borrow().is_none());
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            viewer.frames.borrow().is_none(),
            "Late paused media must remain cleared"
        );
        e.command(Command::Resume).await.unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                e.poll().await.unwrap();
                if viewer
                    .frames
                    .borrow()
                    .as_ref()
                    .is_some_and(|f| f.generation > generation)
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .unwrap();
        e.command(Command::StopSharing).await.unwrap();
        e.poll().await.unwrap();
        assert_eq!(e.state.host.as_ref().unwrap().state, MediaState::Lobby);
        assert!(e.capture.is_none());
        e.command(Command::End).await.unwrap();
        assert!(e.host.is_none());
        assert_eq!(e.store.history().unwrap()[0].status, "Ended");
        let path = dir.join("attendance.csv");
        e.store.export_csv(&path).unwrap();
        assert!(
            std::fs::read_to_string(path)
                .unwrap()
                .contains("Lifecycle fixture")
        );
        viewer.leave().await;
        drop(e);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(all(test, target_os = "linux", not(feature = "viewer-only")))]
#[path = "ubuntu_tests.rs"]
mod ubuntu_tests;
