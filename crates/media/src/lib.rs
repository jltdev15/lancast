use anyhow::{Context, Result, bail};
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
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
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
struct PortalLease(Option<ashpd::desktop::Session<ashpd::desktop::screencast::Screencast>>);
#[cfg(target_os = "linux")]
impl PortalLease {
    async fn close(mut self) {
        if let Some(s) = self.0.take() {
            let _ = s.close().await;
        }
    }
}
#[cfg(target_os = "linux")]
impl Drop for PortalLease {
    fn drop(&mut self) {
        if let Some(s) = self.0.take()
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
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                use ashpd::desktop::screencast::{
                    CursorMode, Screencast, SelectSourcesOptions, SourceType,
                };
                use std::os::fd::AsRawFd;
                let proxy = Screencast::new()
                    .await
                    .context("The ScreenCast desktop portal is unavailable.")?;
                let lease = PortalLease(Some(proxy.create_session(Default::default()).await?));
                let s = lease.0.as_ref().context("The portal session closed.")?;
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
                if proxy.version() >= 2 {
                    let modes = proxy.available_cursor_modes().await?;
                    let mode = if cursor {
                        CursorMode::Embedded
                    } else {
                        CursorMode::Hidden
                    };
                    if modes.contains(mode) {
                        options = options.set_cursor_mode(mode);
                    } else if !cursor {
                        bail!("This desktop portal cannot hide the pointer.");
                    }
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
                    "pipewiresrc fd={} path={} do-timestamp=true keepalive-time=0 resend-last=false on-disconnect=error",
                    remote.as_raw_fd(),
                    stream.pipe_wire_node_id()
                );
                portal = Some(lease);
                fd = Some(remote);
            } else {
                capture = match source {
                    Source::Desktop => format!("ximagesrc use-damage=false show-pointer={cursor}"),
                    Source::Window(id) if id > 0 => {
                        format!("ximagesrc xid={id} use-damage=false show-pointer={cursor}")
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
        let spec = format!(
            "{capture} ! queue max-size-buffers=1 max-size-bytes=0 max-size-time=0 leaky=downstream ! videoconvert ! videoscale ! videorate drop-only=true ! video/x-raw,format=I420,width=(int)[1,{width}],height=(int)[1,{height}],pixel-aspect-ratio=1/1,framerate={fps}/1 ! vp8enc deadline=1 cpu-used=8 threads=2 lag-in-frames=0 target-bitrate={bitrate} keyframe-max-dist={fps} ! appsink name=encoded sync=false max-buffers=1 drop=true"
        );
        let pipeline = gst::parse::launch(&spec)?
            .downcast::<gst::Pipeline>()
            .map_err(|_| anyhow::anyhow!("Capture pipeline creation failed."))?;
        let sink = pipeline
            .by_name("encoded")
            .context("Encoder output missing.")?
            .downcast::<AppSink>()
            .map_err(|_| anyhow::anyhow!("Encoder output is invalid."))?;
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
        pipeline
            .set_state(gst::State::Playing)
            .context("The screen capture pipeline could not start.")?;
        Ok(Self {
            pipeline,
            generation: gate,
            #[cfg(target_os = "linux")]
            portal,
            #[cfg(target_os = "linux")]
            _fd: fd,
        })
    }
    pub fn pause(&self) -> Result<()> {
        self.generation.store(0, Ordering::Release);
        self.pipeline.set_state(gst::State::Null)?;
        Ok(())
    }
    pub fn resume(&self, generation: u64) -> Result<()> {
        self.pipeline.set_state(gst::State::Null)?;
        self.generation.store(generation, Ordering::Release);
        self.pipeline.set_state(gst::State::Playing)?;
        Ok(())
    }
    pub fn error(&self) -> Option<String> {
        self.pipeline
            .bus()
            .and_then(|b| b.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos]))
            .map(|m| match m.view() {
                gst::MessageView::Error(e) => format!("Screen source unavailable: {}", e.error()),
                _ => "The screen source closed. Select a source to share again.".into(),
            })
    }
    pub async fn stop(mut self) {
        self.generation.store(0, Ordering::Release);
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
#[cfg(target_os = "linux")]
pub async fn screen_locked() -> Option<bool> {
    let connection = ashpd::zbus::Connection::session().await.ok()?;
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
            return Some(value);
        }
    }
    None
}
#[cfg(not(target_os = "linux"))]
pub async fn screen_locked() -> Option<bool> {
    None
}
