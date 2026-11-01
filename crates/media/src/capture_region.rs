use anyhow::{Context, Result, ensure};
use gstreamer as gst;
use gstreamer_video::{VideoCropMeta, VideoFormat, VideoFrameExt, VideoFrameRef, VideoInfo};

#[derive(Default)]
pub(crate) struct CaptureRegion {
    cached: Option<CachedRegion>,
}
struct CachedRegion {
    input: VideoInfo,
    rect: (u32, u32, u32, u32),
    output: VideoInfo,
}

impl CaptureRegion {
    pub(crate) fn normalize(&mut self, sample: gst::Sample) -> Result<gst::Sample> {
        let buffer = sample.buffer().context("Missing source buffer")?;
        let Some(meta) = buffer.meta::<VideoCropMeta>() else {
            return Ok(sample);
        };
        let rect = meta.rect();
        let (x, y, width, height) = rect;
        let input = VideoInfo::from_caps(sample.caps().context("Missing source caps")?)?;
        ensure!(
            input.format() == VideoFormat::I420,
            "Capture must be normalized to I420"
        );
        ensure!(
            input.width() <= 16384
                && input.height() <= 16384
                && width > 0
                && height > 0
                && x.checked_add(width).is_some_and(|end| end <= input.width())
                && y.checked_add(height)
                    .is_some_and(|end| end <= input.height()),
            "Invalid capture crop rectangle"
        );
        if rect == (0, 0, input.width(), input.height()) {
            return Ok(sample);
        }

        // PipeWire can keep monitor-sized caps while changing only CropMeta as
        // a window resizes. Consume that region before choosing encoder limits.
        // No pixel heuristics: only the source's validated rectangle is used.
        if self
            .cached
            .as_ref()
            .is_none_or(|previous| previous.input != input || previous.rect != rect)
        {
            let output = VideoInfo::builder(input.format(), width, height)
                .fps(input.fps())
                .par(input.par())
                .interlace_mode(input.interlace_mode())
                .colorimetry(&input.colorimetry())
                .chroma_site(input.chroma_site())
                .build()?;
            self.cached = Some(CachedRegion {
                input: input.clone(),
                rect,
                output,
            });
        }
        let output = &self.cached.as_ref().unwrap().output;
        let mut cropped = gst::Buffer::with_size(output.size())?;
        {
            let cropped = cropped.get_mut().unwrap();
            // Preserve timing/flags, but not crop/stride metadata referring to
            // the original allocation. Mapping honors any native VideoMeta.
            buffer.copy_into(
                cropped,
                gst::BufferCopyFlags::TIMESTAMPS | gst::BufferCopyFlags::FLAGS,
                ..,
            )?;
            let source = VideoFrameRef::from_buffer_ref_readable(buffer, &input)?;
            let mut destination = VideoFrameRef::from_buffer_ref_writable(cropped, output)?;
            for plane in 0..3 {
                let divisor = if plane == 0 { 1 } else { 2 };
                let (left, top) = ((x / divisor) as usize, (y / divisor) as usize);
                // I420 shares chroma for each 2x2 block. Odd origins use that
                // block's sample; luma is copied at the exact pixel boundary.
                let (columns, rows) = (
                    width.div_ceil(divisor) as usize,
                    height.div_ceil(divisor) as usize,
                );
                let source_stride = usize::try_from(source.plane_stride()[plane as usize])?;
                let destination_stride =
                    usize::try_from(destination.plane_stride()[plane as usize])?;
                let source_data = source.plane_data(plane)?;
                let destination_data = destination.plane_data_mut(plane)?;
                destination_data.fill(0);
                for row in 0..rows {
                    let start = (top + row) * source_stride + left;
                    let pixels = source_data
                        .get(start..start + columns)
                        .context("Invalid crop plane")?;
                    destination_data[row * destination_stride..row * destination_stride + columns]
                        .copy_from_slice(pixels);
                }
            }
        }
        Ok(gst::Sample::builder()
            .buffer(&cropped)
            .caps(&output.to_caps()?)
            .segment_if_some(sample.segment())
            .build())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstreamer_video::{VideoCropMeta, VideoFormat, VideoInfo};

    #[test]
    fn crops_window_and_tracks_changed_region_with_unchanged_native_caps() {
        gst::init().unwrap();
        let info = VideoInfo::builder(VideoFormat::I420, 128, 96)
            .build()
            .unwrap();
        let mut region = CaptureRegion::default();
        for (x, y, width, height) in [(16, 12, 64, 48), (7, 9, 33, 51), (0, 0, 128, 96)] {
            let mut buffer = gst::Buffer::with_size(info.size()).unwrap();
            {
                let buffer = buffer.get_mut().unwrap();
                buffer.set_pts(gst::ClockTime::SECOND);
                let mut map = buffer.map_writable().unwrap();
                map.as_mut_slice().fill(128);
                let stride = info.stride()[0] as usize;
                // Distinct luma outside the selected region must not be sent.
                for yy in 0..96usize {
                    for xx in 0..128usize {
                        map[yy * stride + xx] = if xx >= x as usize
                            && xx < (x + width) as usize
                            && yy >= y as usize
                            && yy < (y + height) as usize
                        {
                            80
                        } else {
                            200
                        };
                    }
                }
                drop(map);
                VideoCropMeta::add(buffer, (x, y, width, height));
            }
            let sample = gst::Sample::builder()
                .buffer(&buffer)
                .caps(&info.to_caps().unwrap())
                .build();
            let cropped = region.normalize(sample).unwrap();
            let actual = VideoInfo::from_caps(cropped.caps().unwrap()).unwrap();
            assert_eq!((actual.width(), actual.height()), (width, height));
            let buffer = cropped.buffer().unwrap();
            if (width, height) != (128, 96) {
                assert!(buffer.meta::<VideoCropMeta>().is_none());
            }
            assert_eq!(buffer.pts(), Some(gst::ClockTime::SECOND));
            let map = buffer.map_readable().unwrap();
            for row in 0..height as usize {
                let start = actual.offset()[0] + row * actual.stride()[0] as usize;
                assert!(
                    map[start..start + width as usize]
                        .iter()
                        .all(|&luma| luma == 80),
                    "rect {x},{y},{width},{height} row {row}: {:?}",
                    &map[start..start + width as usize]
                );
            }
        }
    }

    #[test]
    fn rejects_invalid_crop_and_preserves_uncropped_frames() {
        gst::init().unwrap();
        let info = VideoInfo::builder(VideoFormat::I420, 64, 48)
            .build()
            .unwrap();
        let caps = info.to_caps().unwrap();
        let mut region = CaptureRegion::default();
        let buffer = gst::Buffer::with_size(info.size()).unwrap();
        let sample = gst::Sample::builder().buffer(&buffer).caps(&caps).build();
        assert_eq!(
            region.normalize(sample).unwrap().buffer().unwrap().as_ptr(),
            buffer.as_ptr()
        );
        for rect in [
            (0, 0, 0, 48),
            (0, 0, 64, 0),
            (1, 0, 64, 48),
            (0, 1, 64, 48),
            (u32::MAX, 0, 64, 48),
        ] {
            let mut buffer = gst::Buffer::with_size(info.size()).unwrap();
            VideoCropMeta::add(buffer.get_mut().unwrap(), rect);
            let sample = gst::Sample::builder().buffer(&buffer).caps(&caps).build();
            assert!(region.normalize(sample).is_err(), "invalid {rect:?}");
        }
    }

    #[test]
    fn honors_native_stride_instead_of_assuming_tightly_packed_planes() {
        gst::init().unwrap();
        use gstreamer_video::{VideoFrameFlags, VideoMeta};
        let info = VideoInfo::builder(VideoFormat::I420, 64, 48)
            .build()
            .unwrap();
        let mut buffer = gst::Buffer::with_size(80 * 48 + 40 * 24 * 2).unwrap();
        let b = buffer.get_mut().unwrap();
        VideoMeta::add_full(
            b,
            VideoFrameFlags::empty(),
            VideoFormat::I420,
            64,
            48,
            &[0, 80 * 48, 80 * 48 + 40 * 24],
            &[80, 40, 40],
        )
        .unwrap();
        {
            let mut map = b.map_writable().unwrap();
            map.as_mut_slice().fill(200);
            for row in 10..30 {
                map[row * 80 + 8..row * 80 + 40].fill(80);
            }
        }
        VideoCropMeta::add(b, (8, 10, 32, 20));
        let sample = gst::Sample::builder()
            .buffer(&buffer)
            .caps(&info.to_caps().unwrap())
            .build();
        let cropped = CaptureRegion::default().normalize(sample).unwrap();
        let map = cropped.buffer().unwrap().map_readable().unwrap();
        assert!(map[..32 * 20].iter().all(|&v| v == 80));
    }
}
