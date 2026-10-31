use anyhow::{Result, bail};
use lancast_core::EncodedFrame;
use lancast_protocol::{Envelope, MAX_CONTROL, MAX_FRAME};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub enum Packet {
    Control(Vec<u8>),
    Frame(Arc<EncodedFrame>),
}
pub async fn control<W: AsyncWrite + Unpin, T: serde::Serialize>(
    w: &mut W,
    e: &Envelope<T>,
) -> Result<()> {
    let b = lancast_protocol::encode(e)?;
    write(w, 0, &b).await
}
async fn write<W: AsyncWrite + Unpin>(w: &mut W, kind: u8, b: &[u8]) -> Result<()> {
    w.write_u8(kind).await?;
    w.write_u32(b.len() as u32).await?;
    w.write_all(b).await?;
    w.flush().await?;
    Ok(())
}
pub async fn frame<W: AsyncWrite + Unpin>(w: &mut W, f: &EncodedFrame) -> Result<()> {
    if f.data.len() > MAX_FRAME {
        bail!("Encoded frame exceeds the media limit.");
    }
    let mut b = Vec::with_capacity(29 + f.data.len());
    b.extend_from_slice(&f.generation.to_be_bytes());
    b.extend_from_slice(&f.sequence.to_be_bytes());
    b.extend_from_slice(&f.width.to_be_bytes());
    b.extend_from_slice(&f.height.to_be_bytes());
    b.extend_from_slice(&f.fps.to_be_bytes());
    b.push(u8::from(f.keyframe));
    b.extend_from_slice(&f.data);
    write(w, 1, &b).await
}
pub async fn read<R: AsyncRead + Unpin>(r: &mut R, allow_media: bool) -> Result<Packet> {
    let kind = r.read_u8().await?;
    let len = r.read_u32().await? as usize;
    if (kind == 0 && len > MAX_CONTROL)
        || (kind == 1 && (!allow_media || !(30..=MAX_FRAME + 29).contains(&len)))
        || kind > 1
    {
        bail!("The peer sent an invalid packet or exceeded a size limit.");
    }
    let mut b = vec![0; len];
    r.read_exact(&mut b).await?;
    if kind == 0 {
        return Ok(Packet::Control(b));
    }
    let u64_at = |n| u64::from_be_bytes(b[n..n + 8].try_into().unwrap_or_default());
    let u32_at = |n| u32::from_be_bytes(b[n..n + 4].try_into().unwrap_or_default());
    let width = u32_at(16);
    let height = u32_at(20);
    let fps = u32_at(24);
    if width == 0
        || height == 0
        || width > 1920
        || height > 1080
        || !(1..=30).contains(&fps)
        || b[28] > 1
    {
        bail!("Unsupported media format or dimensions.");
    }
    Ok(Packet::Frame(Arc::new(EncodedFrame {
        generation: u64_at(0),
        sequence: u64_at(8),
        width,
        height,
        fps,
        keyframe: b[28] == 1,
        data: Arc::from(&b[29..]),
    })))
}

/// The reader task owns an in-progress packet across tick/heartbeat cancellation.
/// Cancelling a select branch must never discard a partially consumed TLS record.
pub struct Reader {
    rx: tokio::sync::mpsc::Receiver<Result<Packet>>,
    task: tokio::task::JoinHandle<()>,
}
impl Reader {
    pub fn new<R: AsyncRead + Unpin + Send + 'static>(mut r: R, allow_media: bool) -> Self {
        let (tx, rx) = tokio::sync::mpsc::channel(2);
        let task = tokio::spawn(async move {
            loop {
                let result = read(&mut r, allow_media).await;
                let failed = result.is_err();
                if tx.send(result).await.is_err() || failed {
                    break;
                }
            }
        });
        Self { rx, task }
    }
    pub async fn next(&mut self) -> Result<Packet> {
        self.rx
            .recv()
            .await
            .ok_or_else(|| anyhow::anyhow!("The connection closed."))?
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn viewers_cannot_send_media_and_packets_are_bounded() {
        let (mut a, mut b) = tokio::io::duplex(10);
        let task = tokio::spawn(async move {
            a.write_all(&[1, 0, 0, 0, 30]).await.unwrap();
        });
        assert!(read(&mut b, false).await.is_err());
        task.await.unwrap();
    }
}
