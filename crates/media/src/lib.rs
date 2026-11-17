use anyhow::{Context, Result, bail};
#[cfg(target_os = "linux")]
use futures_util::StreamExt;
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app::{AppSink, AppSinkCallbacks, AppSrc};
use gstreamer_video::{VideoFrameExt, VideoFrameRef, VideoInfo};
use lancast_core::{EncodedFrame, Quality};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::watch;
mod capture_region;
#[cfg(target_os = "linux")]
mod x11;

#[derive(Debug, Clone)]
pub struct RgbaFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Arc<[u8]>,
    pub received: std::time::Instant,
    pub decoded_number: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Desktop,
    Window(u64),
}
/// Capture follows the desktop session even if the UI uses XWayland. An unset
/// WAYLAND_DISPLAY alone must not silently select partial X11 desktop capture.
pub fn uses_portal() -> bool {
    cfg!(target_os = "linux")
        && portal_session(
            std::env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty()),
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        )
}
fn portal_session(wayland_available: bool, session_type: Option<&str>) -> bool {
    wayland_available || session_type.is_some_and(|s| s.eq_ignore_ascii_case("wayland"))
}

// Version 1 has only the default Hidden behavior. Metadata cursors are not
// composited by this pipeline, so they cannot satisfy the Show pointer option.
#[cfg(target_os = "linux")]
fn portal_cursor_mode(
    version: u32,
    show: bool,
    hidden: bool,
    embedded: bool,
) -> Result<Option<ashpd::desktop::screencast::CursorMode>> {
    use ashpd::desktop::screencast::CursorMode;
    if version < 2 {
        if show {
            bail!(
                "This desktop portal cannot show the pointer. Turn off Show pointer or update the desktop portal."
            );
        }
        return Ok(None);
    }
    if show && embedded {
        Ok(Some(CursorMode::Embedded))
    } else if !show && hidden {
        Ok(Some(CursorMode::Hidden))
    } else if !show {
        bail!("This desktop portal cannot hide the pointer.")
    } else {
        bail!(
            "This desktop portal cannot show the pointer. Turn off Show pointer or update the desktop portal."
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct Diagnostics {
    pub backend: String,
    pub missing: Vec<String>,
}
pub fn diagnostics() -> Diagnostics {
    if let Err(e) = gst::init() {
        return Diagnostics {
            backend: e.to_string(),
            missing: vec!["GStreamer runtime".into()],
        };
    }
    let mut elements = vec![
        "vp8enc",
        "vp8dec",
        "videoconvert",
        "videoscale",
        "videorate",
        "appsink",
        "appsrc",
    ];
    let backend = if cfg!(target_os = "windows") {
        elements.push("d3d11screencapturesrc");
        "Windows Graphics Capture (GStreamer D3D11)"
    } else if uses_portal() {
        elements.push("pipewiresrc");
        "XDG ScreenCast portal + PipeWire"
    } else {
        elements.push("ximagesrc");
        "X11 ximagesrc"
    };
    Diagnostics {
        backend: format!("{} · {}", backend, gst::version_string()),
        missing: elements
            .into_iter()
            .filter(|e| gst::ElementFactory::find(e).is_none())
            .map(str::to_owned)
            .collect(),
    }
}
#[cfg(target_os = "linux")]
struct PortalLease {
    session: Option<Arc<ashpd::desktop::Session<ashpd::desktop::screencast::Screencast>>>,
    revoked: Arc<std::sync::atomic::AtomicBool>,
    monitor: tokio::task::JoinHandle<()>,
}
#[cfg(target_os = "linux")]
impl PortalLease {
    async fn new(
        session: ashpd::desktop::Session<ashpd::desktop::screencast::Screencast>,
    ) -> Result<Self> {
        let session = Arc::new(session);
        let monitored = session.clone();
        let revoked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = revoked.clone();
        let (ready, subscribed) = tokio::sync::oneshot::channel::<Result<()>>();
        let monitor = tokio::spawn(async move {
            match monitored.receive_closed().await {
                Ok(stream) => {
                    // Subscribe before selection/start so an immediate revocation
                    // cannot fall between acquiring permission and monitoring it.
                    let mut stream = Box::pin(stream);
                    let _ = ready.send(Ok(()));
                    let _ = stream.next().await;
                    // A closed signal or lost signal connection fails closed,
                    // independently of whether either pipeline is running.
                    flag.store(true, Ordering::Release);
                }
                Err(error) => {
                    flag.store(true, Ordering::Release);
                    let _ = ready.send(Err(error.into()));
                }
            }
        });
        let lease = Self {
            session: Some(session),
            revoked,
            monitor,
        };
        subscribed.await??;
        Ok(lease)
    }
    async fn close(mut self) {
        self.monitor.abort();
        if let Some(s) = self.session.take() {
            let _ = s.close().await;
        }
    }
}
#[cfg(target_os = "linux")]
impl Drop for PortalLease {
    fn drop(&mut self) {
        self.monitor.abort();
        if let Some(s) = self.session.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn(async move {
                let _ = s.close().await;
            });
        }
    }
}
pub struct Capture {
    pipeline: gst::Pipeline,
    raw_pipeline: gst::Pipeline,
    generation: Arc<AtomicU64>,
    #[cfg(target_os = "linux")]
    portal: Option<PortalLease>,
    #[cfg(target_os = "linux")]
    _fd: Option<std::os::fd::OwnedFd>,
}
impl Capture {
    pub async fn start(
        source: Source,
        quality: Quality,
        generation: u64,
        output: watch::Sender<Option<Arc<EncodedFrame>>>,
    ) -> Result<Self> {
        Self::start_with_cursor(source, quality, generation, output, true).await
    }
    pub async fn start_with_cursor(
        source: Source,
        quality: Quality,
        generation: u64,
        output: watch::Sender<Option<Arc<EncodedFrame>>>,
        cursor: bool,
    ) -> Result<Self> {
        gst::init()?;
        #[cfg(target_os = "linux")]
        let mut portal = None;
        #[cfg(target_os = "linux")]
        let mut fd = None;
        let capture;
        #[cfg(target_os = "linux")]
        {
            if uses_portal() {
                use ashpd::desktop::screencast::{
                    CursorMode, Screencast, SelectSourcesOptions, SourceType,
                };
                use std::os::fd::AsRawFd;
                let proxy = Screencast::new()
                    .await
                    .context("The ScreenCast desktop portal is unavailable.")?;
                let lease =
                    PortalLease::new(proxy.create_session(Default::default()).await?).await?;
                let s = lease
                    .session
                    .as_ref()
                    .context("The portal session closed.")?;
                let types = proxy.available_source_types().await?;
                let requested = match source {
                    Source::Desktop => SourceType::Monitor,
                    Source::Window(_) => SourceType::Window,
                };
                if !types.contains(requested) {
                    let _ = s.close().await;
                    bail!("The desktop portal does not support this source type.");
                }
                let mut options = SelectSourcesOptions::default()
                    .set_sources(Some(requested.into()))
                    .set_multiple(false);
                let version = proxy.version();
                let modes = if version >= 2 {
                    Some(proxy.available_cursor_modes().await?)
                } else {
                    None
                };
                if let Some(mode) = portal_cursor_mode(
                    version,
                    cursor,
                    modes.is_some_and(|m| m.contains(CursorMode::Hidden)),
                    modes.is_some_and(|m| m.contains(CursorMode::Embedded)),
                )? {
                    options = options.set_cursor_mode(mode);
                }
                proxy
                    .select_sources(s, options)
                    .await?
                    .response()
                    .context("Screen capture permission was denied.")?;
                let result = proxy
                    .start(s, None, Default::default())
                    .await?
                    .response()
                    .context("Screen capture was cancelled or denied.")?;
                let stream = result
                    .streams()
                    .first()
                    .context("No source was selected.")?;
                let remote = proxy.open_pipe_wire_remote(s, Default::default()).await?;
                capture = format!(
                    "pipewiresrc fd={} path={} do-timestamp=true keepalive-time=50 use-bufferpool=false resend-last=false on-disconnect=error",
                    remote.as_raw_fd(),
                    stream.pipe_wire_node_id()
                );
                portal = Some(lease);
                fd = Some(remote);
            } else {
                capture = match source {
                    Source::Desktop => format!("ximagesrc use-damage=false show-pointer={cursor}"),
                    Source::Window(id) if id > 0 => {
                        "appsrc name=x11_window is-live=true do-timestamp=true format=time block=false max-buffers=1 leaky-type=downstream".into()
                    }
                    _ => bail!("Enter a valid X11 window ID, or choose the desktop."),
                };
            }
        }
        #[cfg(target_os = "windows")]
        {
            capture = match source {
                Source::Desktop => {
                    format!(
                        "d3d11screencapturesrc capture-api=wgc show-cursor={cursor} ! d3d11download"
                    )
                }
                Source::Window(_) => bail!(
                    "Window capture on Windows is pending platform verification; choose monitor capture."
                ),
            };
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            let _ = source;
            bail!("This platform is unsupported.");
        }
        let (width, height, fps, bitrate) = quality.dimensions();
        // Negotiate the native source independently. Passing bounded width/height
        // ranges upstream through videoscale makes some PipeWire sources fixate
        // an unbounded pixel aspect ratio and fail before producing a frame.
        let raw_pipeline = gst::parse::launch(&format!(
            "{capture} ! videoconvert ! video/x-raw,format=I420 ! appsink name=raw max-buffers=1 drop=true sync=false"
        ))?.downcast::<gst::Pipeline>()
            .map_err(|_| anyhow::anyhow!("Source pipeline creation failed."))?;
        let spec = format!(
            "appsrc name=capture_input is-live=true format=time block=false max-buffers=1 leaky-type=downstream ! videoscale ! capsfilter name=limits caps=video/x-raw,format=I420,pixel-aspect-ratio=1/1 ! videorate drop-only=false skip-to-first=true max-rate={fps} ! video/x-raw,framerate={fps}/1 ! vp8enc deadline=1 cpu-used=8 threads=2 lag-in-frames=0 target-bitrate={bitrate} keyframe-max-dist={fps} ! appsink name=encoded sync=false max-buffers=1 drop=true"
        );
        let pipeline = gst::parse::launch(&spec)?
            .downcast::<gst::Pipeline>()
            .map_err(|_| anyhow::anyhow!("Capture pipeline creation failed."))?;
        #[cfg(target_os = "linux")]
        if !uses_portal()
            && let Source::Window(id) = source
        {
            x11::attach(&raw_pipeline, id, fps, cursor)?;
        }
        let input = pipeline
            .by_name("capture_input")
            .context("Capture input missing.")?
            .downcast::<AppSrc>()
            .map_err(|_| anyhow::anyhow!("Capture input invalid."))?;
        let limits = pipeline
            .by_name("limits")
            .context("Capture size limits missing.")?;
        let raw_sink = raw_pipeline
            .by_name("raw")
            .context("Source output missing.")?
            .downcast::<AppSink>()
            .map_err(|_| anyhow::anyhow!("Source output invalid."))?;
        let mut previous = None;
        let mut region = capture_region::CaptureRegion::default();
        raw_sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let sample = region
                        .normalize(sample)
                        .map_err(|_| gst::FlowError::Error)?;
                    let caps = sample.caps().ok_or(gst::FlowError::Error)?;
                    let info = VideoInfo::from_caps(caps).map_err(|_| gst::FlowError::Error)?;
                    let size = (info.width(), info.height());
                    if size.0 == 0 || size.1 == 0 || size.0 > 16384 || size.1 > 16384 {
                        return Err(gst::FlowError::Error);
                    }
                    if previous != Some(size) {
                        let (w, h) = fit_dimensions(size.0, size.1, width, height);
                        limits.set_property(
                            "caps",
                            gst::Caps::builder("video/x-raw")
                                .field("format", "I420")
                                .field("width", w as i32)
                                .field("height", h as i32)
                                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                                .build(),
                        );
                        let mut normalized = caps.to_owned();
                        normalized
                            .make_mut()
                            .structure_mut(0)
                            .ok_or(gst::FlowError::Error)?
                            .set("pixel-aspect-ratio", gst::Fraction::new(1, 1));
                        input.set_caps(Some(&normalized));
                        previous = Some(size);
                    }
                    input.push_buffer(sample.buffer().ok_or(gst::FlowError::Error)?.to_owned())
                })
                .build(),
        );
        let sink = pipeline
            .by_name("encoded")
            .context("Encoder output missing.")?
            .downcast::<AppSink>()
            .map_err(|_| anyhow::anyhow!("Encoder output is invalid."))?;
        let mut first_frame = output.subscribe();
        first_frame.borrow_and_update();
        let seq = AtomicU64::new(0);
        let gate = Arc::new(AtomicU64::new(generation));
        let cb_gate = gate.clone();
        sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                    let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                    if map.len() > 2 * 1024 * 1024 {
                        return Err(gst::FlowError::Error);
                    }
                    let caps = sample
                        .caps()
                        .and_then(|c| c.structure(0))
                        .ok_or(gst::FlowError::Error)?;
                    let w = caps
                        .get::<i32>("width")
                        .map_err(|_| gst::FlowError::Error)? as u32;
                    let h = caps
                        .get::<i32>("height")
                        .map_err(|_| gst::FlowError::Error)? as u32;
                    let gen_value = cb_gate.load(Ordering::Acquire);
                    if gen_value > 0 {
                        output.send_replace(Some(Arc::new(EncodedFrame {
                            sequence: seq.fetch_add(1, Ordering::Relaxed),
                            generation: gen_value,
                            width: w,
                            height: h,
                            fps,
                            keyframe: !buffer.flags().contains(gst::BufferFlags::DELTA_UNIT),
                            data: Arc::from(map.as_slice()),
                        })));
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        let capture = Self {
            pipeline,
            raw_pipeline,
            generation: gate,
            #[cfg(target_os = "linux")]
            portal,
            #[cfg(target_os = "linux")]
            _fd: fd,
        };
        capture
            .pipeline
            .set_state(gst::State::Playing)
            .context("The screen encoder could not start.")?;
        capture
            .raw_pipeline
            .set_state(gst::State::Playing)
            .context("The screen source could not start.")?;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Some(error) = capture.error() {
                anyhow::bail!("{error}");
            }
            if tokio::time::Instant::now() > deadline {
                anyhow::bail!(
                    "The selected source produced no video frames. Check capture permission and the PipeWire runtime."
                );
            }
            tokio::select! {value=first_frame.changed()=>{value?;if first_frame.borrow().is_some(){return Ok(capture);}},_=tokio::time::sleep(std::time::Duration::from_millis(50))=>{}}
        }
    }
    pub fn pause(&self) -> Result<()> {
        self.generation.store(0, Ordering::Release);
        self.raw_pipeline.set_state(gst::State::Null)?;
        self.pipeline.set_state(gst::State::Null)?;
        Ok(())
    }
    pub fn resume(&self, generation: u64) -> Result<()> {
        #[cfg(target_os = "linux")]
        if self
            .portal
            .as_ref()
            .is_some_and(|p| p.revoked.load(Ordering::Acquire))
        {
            bail!("Screen-sharing permission ended. Select a source explicitly to share again.");
        }
        self.raw_pipeline.set_state(gst::State::Null)?;
        self.pipeline.set_state(gst::State::Null)?;
        self.generation.store(generation, Ordering::Release);
        self.pipeline.set_state(gst::State::Playing)?;
        self.raw_pipeline.set_state(gst::State::Playing)?;
        Ok(())
    }
    pub fn error(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        if self
            .portal
            .as_ref()
            .is_some_and(|p| p.revoked.load(Ordering::Acquire))
        {
            return Some(
                "Screen-sharing permission ended. Select a source explicitly to share again."
                    .into(),
            );
        }
        [&self.raw_pipeline, &self.pipeline]
            .iter()
            .find_map(|p| {
                p.bus()
                    .and_then(|b| b.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos]))
            })
            .map(|m| match m.view() {
                gst::MessageView::Error(e) => format!(
                    "Screen source unavailable: {} ({})",
                    e.error(),
                    e.debug().as_deref().unwrap_or("no backend detail")
                ),
                _ => "The screen source closed. Select a source to share again.".into(),
            })
    }
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    pub async fn stop(mut self) {
        self.generation.store(0, Ordering::Release);
        let _ = self.raw_pipeline.set_state(gst::State::Null);
        let _ = self.pipeline.set_state(gst::State::Null);
        #[cfg(target_os = "linux")]
        if let Some(s) = self.portal.take() {
            let _ = s.close().await;
        }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.generation.store(0, Ordering::Release);
        let _ = self.raw_pipeline.set_state(gst::State::Null);
        let _ = self.pipeline.set_state(gst::State::Null);
        #[cfg(target_os = "linux")]
        if let Some(s) = self.portal.take()
            && let Ok(h) = tokio::runtime::Handle::try_current()
        {
            h.spawn(async move {
                let _ = s.close().await;
            });
        }
    }
}
fn fit_dimensions(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let scale = (max_w as f64 / w as f64)
        .min(max_h as f64 / h as f64)
        .min(1.0);
    (
        ((w as f64 * scale).floor() as u32).max(1),
        ((h as f64 * scale).floor() as u32).max(1),
    )
}
pub struct Decoder {
    pipeline: gst::Pipeline,
    src: AppSrc,
    generation: u64,
    last: Option<u64>,
    awaiting_key: bool,
}
impl Decoder {
    pub fn new(output: watch::Sender<Option<Arc<RgbaFrame>>>) -> Result<Self> {
        gst::init()?;
        let pipeline=gst::parse::launch("appsrc name=encoded is-live=true format=time block=false max-buffers=2 leaky-type=downstream ! vp8dec ! videoconvert ! video/x-raw,format=RGBA ! appsink name=frames max-buffers=1 drop=true sync=false")?.downcast::<gst::Pipeline>().map_err(|_|anyhow::anyhow!("Decoder pipeline creation failed."))?;
        let src = pipeline
            .by_name("encoded")
            .context("Decoder input missing.")?
            .downcast::<AppSrc>()
            .map_err(|_| anyhow::anyhow!("Decoder input invalid."))?;
        src.set_caps(Some(&gst::Caps::builder("video/x-vp8").build()));
        let sink = pipeline
            .by_name("frames")
            .context("Decoder output missing.")?
            .downcast::<AppSink>()
            .map_err(|_| anyhow::anyhow!("Decoder output invalid."))?;
        let decoded_number = AtomicU64::new(0);
        sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let info = VideoInfo::from_caps(sample.caps().ok_or(gst::FlowError::Error)?)
                        .map_err(|_| gst::FlowError::Error)?;
                    if info.width() > 1920 || info.height() > 1080 {
                        return Err(gst::FlowError::Error);
                    }
                    let frame = VideoFrameRef::from_buffer_ref_readable(
                        sample.buffer().ok_or(gst::FlowError::Error)?,
                        &info,
                    )
                    .map_err(|_| gst::FlowError::Error)?;
                    let data = frame.plane_data(0).map_err(|_| gst::FlowError::Error)?;
                    let stride = frame.plane_stride()[0] as usize;
                    let row = info.width() as usize * 4;
                    let mut pixels = Vec::with_capacity(row * info.height() as usize);
                    for y in 0..info.height() as usize {
                        let start = y * stride;
                        pixels.extend_from_slice(
                            data.get(start..start + row).ok_or(gst::FlowError::Error)?,
                        );
                    }
                    output.send_replace(Some(Arc::new(RgbaFrame {
                        width: info.width(),
                        height: info.height(),
                        pixels: Arc::from(pixels),
                        received: std::time::Instant::now(),
                        decoded_number: decoded_number.fetch_add(1, Ordering::Relaxed) + 1,
                    })));
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        pipeline.set_state(gst::State::Playing)?;
        Ok(Self {
            pipeline,
            src,
            generation: 0,
            last: None,
            awaiting_key: true,
        })
    }
    pub fn push(&mut self, frame: &EncodedFrame) -> Result<()> {
        if self.generation != frame.generation {
            self.pipeline.set_state(gst::State::Null)?;
            self.pipeline.set_state(gst::State::Playing)?;
            self.generation = frame.generation;
            self.last = None;
            self.awaiting_key = true;
        }
        if self.last.is_some_and(|n| frame.sequence != n + 1) {
            self.awaiting_key = true;
        }
        self.last = Some(frame.sequence);
        if self.awaiting_key && !frame.keyframe {
            return Ok(());
        }
        self.awaiting_key = false;
        let mut b = gst::Buffer::from_mut_slice(frame.data.to_vec());
        if let Some(b) = b.get_mut() {
            b.set_pts(gst::ClockTime::from_nseconds(
                frame.sequence.saturating_mul(1_000_000_000) / u64::from(frame.fps.max(1)),
            ));
        }
        self.src.push_buffer(b)?;
        Ok(())
    }
    /// True once the decode pipeline has posted an error or end-of-stream.
    /// Such a pipeline produces no further frames, so the caller replaces
    /// it; the replacement waits for the next keyframe.
    pub fn failed(&self) -> bool {
        self.pipeline.bus().is_some_and(|bus| {
            bus.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos])
                .is_some()
        })
    }
    pub fn clear(&mut self) -> Result<()> {
        self.pipeline.set_state(gst::State::Null)?;
        self.pipeline.set_state(gst::State::Playing)?;
        self.last = None;
        self.awaiting_key = true;
        Ok(())
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Local desktop lock detection. Portal/source-loss handling remains active too.
pub async fn screen_locked() -> Option<bool> {
    LockProbe::default().locked().await
}

/// Repeated lock checks. On Linux it keeps one session-bus connection and the
/// screensaver proxy that last answered, instead of a new connection (socket,
/// authentication and Hello round trip) for every check. Any failed call drops
/// the cache, so a restarted bus or service is reconnected on the next check.
#[derive(Default)]
pub struct LockProbe {
    #[cfg(target_os = "linux")]
    connection: Option<ashpd::zbus::Connection>,
    #[cfg(target_os = "linux")]
    proxy: Option<ashpd::zbus::Proxy<'static>>,
}
impl LockProbe {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    #[cfg(target_os = "linux")]
    pub async fn locked(&mut self) -> Option<bool> {
        if let Some(proxy) = &self.proxy {
            if let Ok(value) = proxy.call::<_, _, bool>("GetActive", &()).await {
                return Some(value);
            }
            self.reset();
        }
        let connection = match &self.connection {
            Some(connection) => connection.clone(),
            None => {
                let connection = ashpd::zbus::Connection::session().await.ok()?;
                self.connection = Some(connection.clone());
                connection
            }
        };
        for (name, path) in [
            (
                "org.freedesktop.ScreenSaver",
                "/org/freedesktop/ScreenSaver",
            ),
            ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
        ] {
            if let Ok(proxy) = ashpd::zbus::Proxy::new(&connection, name, path, name).await
                && let Ok(value) = proxy.call::<_, _, bool>("GetActive", &()).await
            {
                self.proxy = Some(proxy);
                return Some(value);
            }
        }
        // Neither service answered: the connection itself may be stale.
        self.reset();
        None
    }
    #[cfg(not(target_os = "linux"))]
    pub async fn locked(&mut self) -> Option<bool> {
        platform_screen_locked().await
    }
}
#[cfg(target_os = "windows")]
async fn platform_screen_locked() -> Option<bool> {
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
    };
    // A locked/secure desktop normally denies access. Fail closed and require
    // explicit source selection again, including when UAC opens a secure desktop.
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return Some(true);
        }
        let mut name = [0u16; 256];
        let mut needed = 0;
        let ok = GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            512,
            &mut needed,
        );
        CloseDesktop(desktop);
        if ok == 0 {
            return Some(true);
        }
        let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        Some(!String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("default"))
    }
}
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
async fn platform_screen_locked() -> Option<bool> {
    None
}

#[cfg(test)]
mod scaling_tests {
    use super::fit_dimensions;
    #[test]
    fn preserve_aspect_and_never_upscale() {
        assert_eq!(fit_dimensions(1920, 1080, 1280, 720), (1280, 720));
        assert_eq!(fit_dimensions(1280, 800, 1280, 720), (1152, 720));
        assert_eq!(fit_dimensions(1200, 2400, 1280, 720), (360, 720));
        assert_eq!(fit_dimensions(640, 480, 1280, 720), (640, 480));
    }
}

#[cfg(test)]
mod session_tests {
    #[test]
    fn xwayland_ui_does_not_force_x11_capture_in_a_wayland_session() {
        assert!(super::portal_session(false, Some("wayland")));
        assert!(super::portal_session(true, Some("x11")));
        assert!(!super::portal_session(false, Some("x11")));
        assert!(!super::portal_session(false, None));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod cursor_tests {
    use super::portal_cursor_mode;
    use ashpd::desktop::screencast::CursorMode;
    #[test]
    fn pointer_choice_is_honored_or_rejected() {
        assert_eq!(
            portal_cursor_mode(2, true, true, true).unwrap(),
            Some(CursorMode::Embedded)
        );
        assert_eq!(
            portal_cursor_mode(2, false, true, true).unwrap(),
            Some(CursorMode::Hidden)
        );
        assert!(
            portal_cursor_mode(2, true, true, false).is_err(),
            "must not silently hide a requested pointer"
        );
        assert!(portal_cursor_mode(2, false, false, true).is_err());
        assert!(portal_cursor_mode(1, true, false, false).is_err());
        assert_eq!(portal_cursor_mode(1, false, false, false).unwrap(), None);
        assert!(
            portal_cursor_mode(6, true, false, false).is_err(),
            "metadata alone is not embedded"
        );
    }
}
