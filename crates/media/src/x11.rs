//! Window-only X11 capture with typed protocol errors. Xlib's default handler
//! exits the whole process on BadWindow; ximagesrc can also fall back to root for
//! a missing XID. Neither behavior is acceptable for an explicitly chosen window.
use anyhow::{Context, Result, bail};
use gst::prelude::*;
use gstreamer as gst;
use gstreamer_app::{AppSrc, AppSrcCallbacks};
use std::time::{Duration, Instant};
use x11rb::{
    connection::Connection,
    protocol::{
        xfixes::{ConnectionExt as _, GetCursorImageReply},
        xproto::{ConnectionExt as _, ImageFormat, ImageOrder, MapState, VisualClass},
    },
    rust_connection::RustConnection,
};

struct WindowReader {
    connection: RustConnection,
    window: u32,
    root: u32,
    cursor: bool,
    little_endian: bool,
}
impl WindowReader {
    fn new(id: u64, cursor: bool) -> Result<Self> {
        let display = std::env::var("DISPLAY").context("No local X11 display is available.")?;
        if !display.starts_with(':') && !display.starts_with("unix:") {
            bail!("Window capture requires a local Unix X11 display.");
        }
        let window = u32::try_from(id).context("The X11 window ID is invalid.")?;
        if window == 0 {
            bail!("Choose an existing X11 window.");
        }
        let (connection, screen) = x11rb::connect(Some(&display))?;
        let setup = connection.setup();
        let root = setup.roots[screen].root;
        if window == root {
            bail!("Choose Desktop explicitly to capture the full screen.");
        }
        let attributes = connection
            .get_window_attributes(window)?
            .reply()
            .context("The selected X11 window no longer exists.")?;
        if attributes.map_state != MapState::VIEWABLE {
            bail!("The selected X11 window is hidden or minimized.");
        }
        let geometry = connection.get_geometry(window)?.reply()?;
        let format = setup
            .pixmap_formats
            .iter()
            .find(|f| f.depth == geometry.depth)
            .context("Unsupported X11 pixel format.")?;
        let visual = setup
            .roots
            .iter()
            .flat_map(|r| &r.allowed_depths)
            .flat_map(|d| &d.visuals)
            .find(|v| v.visual_id == attributes.visual)
            .context("Unsupported X11 visual.")?;
        if format.bits_per_pixel != 32
            || format.scanline_pad != 32
            || visual.class != VisualClass::TRUE_COLOR
            || (visual.red_mask, visual.green_mask, visual.blue_mask) != (0xff0000, 0xff00, 0xff)
        {
            bail!(
                "X11 window capture requires a 24/32-bit TrueColor desktop with standard RGB masks."
            );
        }
        let little_endian = setup.image_byte_order == ImageOrder::LSB_FIRST;
        if cursor {
            connection.xfixes_query_version(2, 0)?.reply().context(
                "Pointer capture needs XFixes; hide the pointer or choose another source.",
            )?;
        }
        Ok(Self {
            connection,
            window,
            root,
            cursor,
            little_endian,
        })
    }
    fn read(&self) -> Result<(Vec<u8>, u16, u16)> {
        // Recheck on every frame, including after pause/resume. Never substitute
        // the root drawable when a window disappears or becomes unviewable.
        let attributes = self
            .connection
            .get_window_attributes(self.window)?
            .reply()?;
        if attributes.map_state != MapState::VIEWABLE {
            bail!("The selected window was hidden or minimized.");
        }
        let geometry = self.connection.get_geometry(self.window)?.reply()?;
        let (w, h) = (geometry.width, geometry.height);
        let bytes = usize::from(w) * usize::from(h) * 4;
        if w == 0 || h == 0 || w > 16384 || h > 16384 || bytes > 64 * 1024 * 1024 {
            bail!("The X11 window exceeds supported capture dimensions.");
        }
        let image = self
            .connection
            .get_image(ImageFormat::Z_PIXMAP, self.window, 0, 0, w, h, u32::MAX)?
            .reply()?;
        let mut pixels = image.data;
        if pixels.len() != bytes {
            bail!("The X11 server returned an unsupported image layout.");
        }
        if self.cursor {
            let origin = self
                .connection
                .translate_coordinates(self.window, self.root, 0, 0)?
                .reply()?;
            let cursor = self.connection.xfixes_get_cursor_image()?.reply()?;
            overlay_cursor(
                &mut pixels,
                w,
                h,
                &cursor,
                origin.dst_x,
                origin.dst_y,
                self.little_endian,
            );
        }
        Ok((pixels, w, h))
    }
}

fn overlay_cursor(
    pixels: &mut [u8],
    w: u16,
    h: u16,
    cursor: &GetCursorImageReply,
    origin_x: i16,
    origin_y: i16,
    little: bool,
) {
    let x = i32::from(cursor.x) - i32::from(cursor.xhot) - i32::from(origin_x);
    let y = i32::from(cursor.y) - i32::from(cursor.yhot) - i32::from(origin_y);
    for cy in 0..cursor.height {
        let py = y + i32::from(cy);
        if !(0..i32::from(h)).contains(&py) {
            continue;
        }
        for cx in 0..cursor.width {
            let px = x + i32::from(cx);
            if !(0..i32::from(w)).contains(&px) {
                continue;
            }
            let Some(&argb) = cursor
                .cursor_image
                .get(usize::from(cy) * usize::from(cursor.width) + usize::from(cx))
            else {
                continue;
            };
            let alpha = argb >> 24;
            let offset = (py as usize * usize::from(w) + px as usize) * 4;
            // XFixes pixels are premultiplied ARGB. X11 source bytes are BGRx
            // on little endian servers, xRGB on big endian servers.
            for (index, shift) in if little {
                [(2, 16), (1, 8), (0, 0)]
            } else {
                [(1, 16), (2, 8), (3, 0)]
            } {
                pixels[offset + index] = (((argb >> shift) & 255)
                    + u32::from(pixels[offset + index]) * (255 - alpha) / 255)
                    .min(255) as u8;
            }
        }
    }
}

pub(super) fn attach(pipeline: &gst::Pipeline, id: u64, fps: u32, cursor: bool) -> Result<()> {
    let reader = WindowReader::new(id, cursor)?;
    let source = pipeline
        .by_name("x11_window")
        .context("Window capture input missing.")?
        .downcast::<AppSrc>()
        .map_err(|_| anyhow::anyhow!("Window capture input invalid."))?;
    let mut previous = None;
    let mut next = Instant::now();
    let period = Duration::from_nanos(1_000_000_000 / u64::from(fps));
    source.set_callbacks(
        AppSrcCallbacks::builder()
            .need_data(move |src, _| {
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
                next = Instant::now() + period;
                match reader.read() {
                    Ok((data, w, h)) => {
                        if previous != Some((w, h)) {
                            src.set_caps(Some(
                                &gst::Caps::builder("video/x-raw")
                                    .field(
                                        "format",
                                        if reader.little_endian { "BGRx" } else { "xRGB" },
                                    )
                                    .field("width", i32::from(w))
                                    .field("height", i32::from(h))
                                    .field("framerate", gst::Fraction::new(fps as i32, 1))
                                    .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                                    .build(),
                            ));
                            previous = Some((w, h));
                        }
                        let _ = src.push_buffer(gst::Buffer::from_mut_slice(data));
                    }
                    Err(e) => {
                        gst::element_error!(
                            src,
                            gst::ResourceError::Read,
                            ("The selected X11 window closed or became unavailable."),
                            ["{e}"]
                        );
                        let _ = src.end_of_stream();
                    }
                }
            })
            .build(),
    );
    Ok(())
}
