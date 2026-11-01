//! Explicit, metadata-only diagnostic for an authorized physical Window capture.
#[cfg(target_os = "linux")]
mod linux {
    use anyhow::{Context, Result, ensure};
    use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
    use gstreamer::{self as gst, prelude::*};
    use gstreamer_video::{VideoCropMeta, VideoMeta};
    use std::{os::fd::AsRawFd, time::Duration};

    #[tokio::main]
    pub async fn run() -> Result<()> {
        ensure!(
            std::env::var("LANCAST_PHYSICAL_TEST").as_deref() == Ok("1"),
            "Physical opt-in required"
        );
        gst::init()?;
        let proxy = Screencast::new().await?;
        let session = proxy.create_session(Default::default()).await?;
        let result = async {
            proxy.select_sources(&session, SelectSourcesOptions::default()
                .set_sources(Some(SourceType::Window.into())).set_multiple(false)
                .set_cursor_mode(CursorMode::Embedded)).await?.response()?;
            let selected = proxy.start(&session, None, Default::default()).await?.response()?;
            let stream = selected.streams().first().context("No stream")?;
            println!("PORTAL {stream:?}");
            let remote = proxy.open_pipe_wire_remote(&session, Default::default()).await?;
            let pipeline = gst::parse::launch(&format!(
                "pipewiresrc name=native fd={} path={} do-timestamp=true keepalive-time=50 use-bufferpool=false resend-last=false on-disconnect=error ! videoconvert name=convert ! video/x-raw,format=I420 ! fakesink sync=false",
                remote.as_raw_fd(), stream.pipe_wire_node_id()))?.downcast::<gst::Pipeline>().unwrap();
            for element in ["native", "convert"] {
                let pad = pipeline.by_name(element).unwrap().static_pad("src").unwrap();
                let previous = std::sync::Mutex::new(String::new());
                pad.add_probe(gst::PadProbeType::BUFFER, move |pad, info| {
                    if let Some(buffer) = info.buffer() {
                        let row = format!("{element} caps={:?} crop={:?} video={:?}",
                            pad.current_caps(), buffer.meta::<VideoCropMeta>().map(|m| m.rect()),
                            buffer.meta::<VideoMeta>().map(|m| (m.width(),m.height(),m.stride().to_vec())));
                        let mut previous = previous.lock().unwrap();
                        if row != *previous { println!("METADATA {row}"); *previous = row; }
                    }
                    gst::PadProbeReturn::Ok
                });
            }
            pipeline.set_state(gst::State::Playing)?;
            println!("METADATA_READY");
            tokio::time::sleep(Duration::from_secs(25)).await;
            let error = pipeline.bus().unwrap().pop_filtered(&[gst::MessageType::Error]);
            pipeline.set_state(gst::State::Null)?;
            ensure!(error.is_none(), "Pipeline error {error:?}");
            println!("METADATA_CLOSED");
            Ok::<_, anyhow::Error>(())
        }.await;
        session.close().await?;
        result
    }
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    linux::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This physical portal diagnostic requires Linux.");
}
