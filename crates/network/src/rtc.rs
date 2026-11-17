//! View-only WebRTC. All SDP travels over the admitted, pinned TLS connection.
//! The ICE stack receives one explicitly bound, filtered UDP socket, never a
//! wildcard socket, DNS name, public ICE server, or alternate-interface fallback.
use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use bytes::Bytes;
use lancast_core::{EncodedFrame, scope::LanScope};
use lancast_protocol::MAX_FRAME;
use std::{
    any::Any,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{net::UdpSocket, sync::watch, task::JoinHandle};
use webrtc::{
    api::{
        APIBuilder,
        media_engine::{MIME_TYPE_VP8, MediaEngine},
        setting_engine::SettingEngine,
    },
    ice::{
        mdns::MulticastDnsMode,
        network_type::NetworkType,
        udp_mux::{UDPMux, UDPMuxDefault, UDPMuxParams},
        udp_network::UDPNetwork,
    },
    interceptor::registry::Registry,
    peer_connection::{
        RTCPeerConnection, configuration::RTCConfiguration,
        peer_connection_state::RTCPeerConnectionState,
        sdp::session_description::RTCSessionDescription,
    },
    rtp::{codecs::vp8::Vp8Packet, packetizer::Depacketizer},
    rtp_transceiver::{
        RTCRtpTransceiverInit,
        rtp_codec::{RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType},
        rtp_transceiver_direction::RTCRtpTransceiverDirection,
    },
    track::track_local::{TrackLocal, track_local_static_sample::TrackLocalStaticSample},
    util::{Conn, Error as ConnError},
};
pub const MEDIA_PORT_MIN: u16 = 49152;
pub const MEDIA_PORT_MAX: u16 = 49215;
/// Longest wait for one frame's RTP writes before that frame is dropped.
pub const SEND_DEADLINE: Duration = Duration::from_millis(250);
/// How long consecutive dropped frames are tolerated before the viewer's
/// connection is treated as broken and reset.
pub const SEND_FAILURE_LIMIT: Duration = Duration::from_secs(3);

/// Outcome of one frame write to a viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    /// Transport not connected yet, paused, or a stale generation.
    NotReady,
    /// Late or rejected write; the viewer must resynchronize on a keyframe.
    Dropped,
}

fn ice_interface_filter(
    selected_name: String,
    allow_unnamed: bool,
) -> webrtc::ice::agent::agent_config::InterfaceFilterFn {
    Box::new(move |reported| reported == selected_name || (allow_unnamed && reported.is_empty()))
}
#[derive(Clone, Copy)]
pub struct Format {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}
impl Format {
    pub fn validate(self) -> Result<Self> {
        if self.generation == 0
            || self.width == 0
            || self.height == 0
            || self.width > 1920
            || self.height > 1080
            || !(1..=30).contains(&self.fps)
        {
            bail!("Unsupported media format.");
        }
        Ok(self)
    }
}

struct ScopedUdp {
    socket: UdpSocket,
    scope: LanScope,
    peer: Ipv4Addr,
    stop: watch::Sender<bool>,
}
impl ScopedUdp {
    fn allowed(&self, a: SocketAddr) -> bool {
        matches!(a,SocketAddr::V4(v) if *v.ip()==self.peer&&self.scope.contains(*v.ip())&&(MEDIA_PORT_MIN..=MEDIA_PORT_MAX).contains(&v.port()))
    }
    fn check(&self, a: SocketAddr) -> std::result::Result<(), ConnError> {
        if self.allowed(a) {
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "WebRTC destination is outside the admitted peer's LAN policy",
            )
            .into())
        }
    }
}
#[async_trait]
impl Conn for ScopedUdp {
    async fn connect(&self, a: SocketAddr) -> webrtc::util::Result<()> {
        self.check(a)?;
        Ok(self.socket.connect(a).await?)
    }
    async fn recv(&self, b: &mut [u8]) -> webrtc::util::Result<usize> {
        Ok(self.recv_from(b).await?.0)
    }
    async fn recv_from(&self, b: &mut [u8]) -> webrtc::util::Result<(usize, SocketAddr)> {
        let mut stop = self.stop.subscribe();
        loop {
            if *stop.borrow() {
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
            }
            tokio::select! {biased;_=stop.changed()=>return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into()),v=self.socket.recv_from(b)=>{let(n,a)=v?;if self.allowed(a){return Ok((n,a));}}}
        }
    }
    async fn send(&self, b: &[u8]) -> webrtc::util::Result<usize> {
        let a = self.socket.peer_addr()?;
        self.send_to(b, a).await
    }
    async fn send_to(&self, b: &[u8], a: SocketAddr) -> webrtc::util::Result<usize> {
        self.check(a)?;
        if *self.stop.borrow() {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
        }
        Ok(self.socket.send_to(b, a).await?)
    }
    fn local_addr(&self) -> webrtc::util::Result<SocketAddr> {
        Ok(self.socket.local_addr()?)
    }
    fn remote_addr(&self) -> Option<SocketAddr> {
        self.socket.peer_addr().ok()
    }
    async fn close(&self) -> webrtc::util::Result<()> {
        self.stop.send_replace(true);
        Ok(())
    }
    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}
fn udp(scope: &LanScope, peer: Ipv4Addr) -> Result<ScopedUdp> {
    if !scope.contains(peer) || !crate::still_present(scope) {
        bail!("The WebRTC peer or selected interface is outside LAN policy.");
    }
    for port in MEDIA_PORT_MIN..=MEDIA_PORT_MAX {
        let s = socket2::Socket::new(
            socket2::Domain::IPV4,
            socket2::Type::DGRAM,
            Some(socket2::Protocol::UDP),
        )?;
        #[cfg(target_os = "linux")]
        s.bind_device(Some(scope.name.as_bytes()))
            .context("Cannot bind WebRTC to the selected physical interface.")?;
        #[cfg(target_os = "windows")]
        crate::windows::bind_socket(&s, scope)?;
        s.set_nonblocking(true)?;
        match s.bind(&SocketAddr::from((scope.address, port)).into()) {
            Ok(()) => {
                let (stop, _) = watch::channel(false);
                return Ok(ScopedUdp {
                    socket: UdpSocket::from_std(s.into())?,
                    scope: scope.clone(),
                    peer,
                    stop,
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => continue,
            Err(e) => return Err(e.into()),
        }
    }
    bail!(
        "The WebRTC UDP range 49152–49215 is in use. Close stale sessions or check the firewall configuration."
    )
}
/// Reject SDP before passing it to the ICE implementation. No hostname is ever
/// resolved and every candidate must identify the TLS peer's numeric LAN address.
pub fn validate_sdp(sdp: &str, scope: &LanScope, peer: Ipv4Addr, sending: bool) -> Result<()> {
    if sdp.len() > 12 * 1024 || sdp.contains('\0') || !scope.contains(peer) {
        bail!("Invalid or oversized WebRTC description.");
    }
    let parsed = webrtc::sdp::description::session::SessionDescription::unmarshal(
        &mut std::io::Cursor::new(sdp.as_bytes()),
    )?;
    if parsed.media_descriptions.len() != 1 {
        bail!("Only a single view-only video track is allowed.");
    }
    let m = &parsed.media_descriptions[0];
    if m.media_name.media != "video" || m.media_name.protos != ["UDP", "TLS", "RTP", "SAVPF"] {
        bail!("Audio, data channels, and unencrypted media are forbidden.");
    }
    let wanted = if sending { "sendonly" } else { "recvonly" };
    // RFC 8866 permits one direction per level; a media value overrides
    // the session default. Conflicting/duplicate property attributes are invalid.
    let mut effective = None;
    for attributes in [&parsed.attributes, &m.attributes] {
        let mut direction = None;
        for attribute in attributes {
            if matches!(
                attribute.key.as_str(),
                "sendonly" | "recvonly" | "sendrecv" | "inactive"
            ) {
                if direction.is_some() || attribute.value.is_some() {
                    bail!("Ambiguous WebRTC video direction.");
                }
                direction = Some(attribute.key.as_str());
            }
        }
        effective = direction.or(effective);
    }
    if effective != Some(wanted) || m.attributes.iter().any(|a| a.key == "ice-lite") {
        bail!("The peer requested an invalid video direction.");
    }
    let attrs = parsed.attributes.iter().chain(m.attributes.iter());
    let mut candidates = 0;
    let mut fingerprint = false;
    let mut vp8 = false;
    for a in attrs {
        if a.key == "candidate" {
            let v = a.value.as_deref().context("Empty ICE candidate.")?;
            let p: Vec<_> = v.split_whitespace().collect();
            if p.len() < 8 {
                bail!("Malformed ICE candidate.");
            }
            if p.len() < 8
                || !matches!(p[1], "1" | "2")
                || !p[2].eq_ignore_ascii_case("udp")
                || p[4].parse::<Ipv4Addr>().ok() != Some(peer)
                || p[5]
                    .parse::<u16>()
                    .ok()
                    .is_none_or(|n| !(MEDIA_PORT_MIN..=MEDIA_PORT_MAX).contains(&n))
                || p[6] != "typ"
                || p[7] != "host"
                || p.iter()
                    .any(|v| matches!(*v, "raddr" | "rport" | "tcptype"))
            {
                bail!(
                    "ICE candidate violates LAN policy (component={}, transport={}, address={}, port={}, type={}, expected={peer}).",
                    p[1],
                    p[2],
                    p[4],
                    p[5],
                    p[7]
                );
            }
            candidates += 1;
        }
        if a.key == "fingerprint" {
            let v = a.value.as_deref().unwrap_or_default();
            let Some(hex) = v.strip_prefix("sha-256 ") else {
                bail!("A SHA-256 DTLS identity is required.");
            };
            if hex.split(':').count() != 32
                || !hex
                    .split(':')
                    .all(|x| x.len() == 2 && u8::from_str_radix(x, 16).is_ok())
            {
                bail!("Invalid DTLS fingerprint.");
            }
            fingerprint = true;
        }
        if a.key == "rtpmap" && a.value.as_ref().is_some_and(|v| v.ends_with(" VP8/90000")) {
            vp8 = true;
        }
    }
    if candidates == 0 || candidates > 4 || !fingerprint || !vp8 {
        bail!("WebRTC requires a local host candidate, DTLS fingerprint and negotiated VP8 codec.");
    }
    Ok(())
}
pub struct Peer {
    pc: Arc<RTCPeerConnection>,
    mux: Arc<UDPMuxDefault>,
    track: Option<Arc<TrackLocalStaticSample>>,
    enabled: Arc<Mutex<bool>>,
    connected: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    tasks: Arc<Mutex<Vec<JoinHandle<()>>>>,
    pub format: Format,
}
impl Peer {
    async fn new(scope: &LanScope, remote: Ipv4Addr, format: Format) -> Result<Self> {
        let format = format.validate()?;
        let mux = UDPMuxDefault::new(UDPMuxParams::new(udp(scope, remote)?));
        let mut settings = SettingEngine::default();
        settings.set_network_types(vec![NetworkType::Udp4]);
        settings.set_udp_network(UDPNetwork::Muxed(mux.clone()));
        settings.set_ice_multicast_dns_mode(MulticastDnsMode::Disabled);
        settings.set_include_loopback_candidate(false);
        let addr = scope.address;
        settings.set_ip_filter(Box::new(move |ip| ip == IpAddr::V4(addr)));
        // webrtc-util 0.17.2 reports an empty interface name on Windows,
        // unlike if-addrs' friendly name (e.g. Wi-Fi). Keep exact IP filtering
        // and the OS interface-bound UDP socket; permit that unnamed metadata.
        settings.set_interface_filter(ice_interface_filter(
            scope.name.clone(),
            cfg!(target_os = "windows"),
        ));
        settings.set_ice_timeouts(
            Some(Duration::from_secs(3)),
            Some(Duration::from_secs(6)),
            Some(Duration::from_secs(1)),
        );
        let mut engine = MediaEngine::default();
        engine.register_codec(
            RTCRtpCodecParameters {
                capability: RTCRtpCodecCapability {
                    mime_type: MIME_TYPE_VP8.into(),
                    clock_rate: 90000,
                    ..Default::default()
                },
                payload_type: 96,
                ..Default::default()
            },
            RTPCodecType::Video,
        )?;
        // No default interceptors with unbounded retransmission queues. RTCP is
        // consumed, and complete fresh VP8 keyframes recover packet loss.
        let api = APIBuilder::new()
            .with_media_engine(engine)
            .with_setting_engine(settings)
            .with_interceptor_registry(Registry::new())
            .build();
        let pc = match api
            .new_peer_connection(RTCConfiguration {
                ice_servers: vec![],
                ..Default::default()
            })
            .await
        {
            Ok(p) => Arc::new(p),
            Err(e) => {
                let _ = mux.close().await;
                return Err(e.into());
            }
        };
        let enabled = Arc::new(Mutex::new(true));
        let connected = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(AtomicBool::new(false));
        let c = connected.clone();
        let f = failed.clone();
        pc.on_peer_connection_state_change(Box::new(move |s| {
            c.store(s == RTCPeerConnectionState::Connected, Ordering::Release);
            if matches!(
                s,
                RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed
            ) {
                f.store(true, Ordering::Release);
            }
            Box::pin(async {})
        }));
        let f = failed.clone();
        pc.on_data_channel(Box::new(move |channel| {
            f.store(true, Ordering::Release);
            Box::pin(async move {
                let _ = channel.close().await;
            })
        }));
        Ok(Self {
            pc,
            mux,
            track: None,
            enabled,
            connected,
            failed,
            tasks: Arc::new(Mutex::new(vec![])),
            format,
        })
    }
    pub async fn sender(
        scope: &LanScope,
        remote: Ipv4Addr,
        format: Format,
    ) -> Result<(Self, String)> {
        let mut p = Self::new(scope, remote, format).await?;
        let track = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_VP8.into(),
                clock_rate: 90000,
                ..Default::default()
            },
            "screen".into(),
            format!("generation-{}", format.generation),
        ));
        let t =
            p.pc.add_transceiver_from_track(
                track.clone() as Arc<dyn TrackLocal + Send + Sync>,
                Some(RTCRtpTransceiverInit {
                    direction: RTCRtpTransceiverDirection::Sendonly,
                    send_encodings: vec![],
                }),
            )
            .await?;
        let sender = t.sender().await;
        let task = tokio::spawn(async move { while sender.read_rtcp().await.is_ok() {} });
        p.tasks
            .lock()
            .map_err(|_| anyhow::anyhow!("RTC task lock failed"))?
            .push(task);
        let failed = p.failed.clone();
        p.pc.on_track(Box::new(move |_, _, _| {
            failed.store(true, Ordering::Release);
            Box::pin(async {})
        }));
        p.track = Some(track);
        let mut done = p.pc.gathering_complete_promise().await;
        let offer = p.pc.create_offer(None).await?;
        p.pc.set_local_description(offer).await?;
        tokio::time::timeout(Duration::from_secs(4), done.recv()).await?;
        let sdp =
            p.pc.local_description()
                .await
                .context("WebRTC offer missing.")?
                .sdp;
        validate_sdp(&sdp, scope, scope.address, true)?;
        Ok((p, sdp))
    }
    pub async fn receiver(
        scope: &LanScope,
        remote: Ipv4Addr,
        format: Format,
        sdp: String,
        output: watch::Sender<Option<Arc<EncodedFrame>>>,
    ) -> Result<(Self, String)> {
        validate_sdp(&sdp, scope, remote, true)?;
        let p = Self::new(scope, remote, format).await?;
        let enabled = p.enabled.clone();
        let tasks = p.tasks.clone();
        let failed = p.failed.clone();
        p.pc.on_track(Box::new(move |track, _, _| {
            let enabled = enabled.clone();
            let output = output.clone();
            let failed = failed.clone();
            let task = tokio::spawn(async move {
                if !track
                    .codec()
                    .capability
                    .mime_type
                    .eq_ignore_ascii_case(MIME_TYPE_VP8)
                {
                    failed.store(true, Ordering::Release);
                    return;
                }
                let mut assembly = Assembly::new(format);
                while let Ok((packet, _)) = track.read_rtp().await {
                    if !enabled.lock().is_ok_and(|v| *v) {
                        break;
                    }
                    match assembly.push(packet) {
                        Ok(Some(frame)) => {
                            if let Ok(active) = enabled.lock()
                                && *active
                            {
                                output.send_replace(Some(Arc::new(frame)));
                            }
                        }
                        Ok(None) => {}
                        Err(_) => {
                            failed.store(true, Ordering::Release);
                            break;
                        }
                    }
                }
            });
            if let Ok(mut t) = tasks.lock() {
                t.push(task);
            }
            Box::pin(async {})
        }));
        p.pc.set_remote_description(RTCSessionDescription::offer(sdp)?)
            .await?;
        let mut done = p.pc.gathering_complete_promise().await;
        let answer = p.pc.create_answer(None).await?;
        p.pc.set_local_description(answer).await?;
        tokio::time::timeout(Duration::from_secs(4), done.recv()).await?;
        let sdp =
            p.pc.local_description()
                .await
                .context("WebRTC answer missing.")?
                .sdp;
        validate_sdp(&sdp, scope, scope.address, false)?;
        Ok((p, sdp))
    }
    pub async fn answer(&self, scope: &LanScope, remote: Ipv4Addr, sdp: String) -> Result<()> {
        validate_sdp(&sdp, scope, remote, false)?;
        self.pc
            .set_remote_description(RTCSessionDescription::answer(sdp)?)
            .await?;
        Ok(())
    }
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
    /// Errors are fatal for this peer (failed ICE/DTLS, no track). A single
    /// late or rejected write is reported as `Dropped` instead: on Wi-Fi a
    /// brief stall or full send buffer is routine and must not cost a full
    /// TLS/WebRTC reconnect. The caller resumes at the next keyframe.
    pub async fn send(&self, f: &EncodedFrame) -> Result<Delivery> {
        if self.failed() {
            bail!("The WebRTC connection failed. Check the selected LAN's UDP firewall path.");
        }
        if !self.connected.load(Ordering::Acquire) {
            return Ok(Delivery::NotReady);
        }
        if !self.enabled.lock().is_ok_and(|v| *v) || f.generation != self.format.generation {
            return Ok(Delivery::NotReady);
        }
        let track = self
            .track
            .as_ref()
            .context("This peer cannot send media.")?;
        let written = tokio::time::timeout(
            SEND_DEADLINE,
            track.write_sample(&webrtc::media::Sample {
                data: Bytes::copy_from_slice(&f.data),
                duration: Duration::from_nanos(1_000_000_000 / u64::from(f.fps)),
                ..Default::default()
            }),
        )
        .await;
        Ok(match written {
            Ok(Ok(())) => Delivery::Sent,
            Ok(Err(_)) | Err(_) => Delivery::Dropped,
        })
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        if let Ok(mut active) = self.enabled.lock() {
            *active = false;
        }
        if let Ok(mut t) = self.tasks.lock() {
            for task in t.drain(..) {
                task.abort();
            }
        }
        let pc = self.pc.clone();
        let mux = self.mux.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = pc.close().await;
                let _ = mux.close().await;
            });
        }
    }
}
/// Bounded VP8 depacketization: loss/reordering drops the incomplete frame and
/// waits for a complete fresh keyframe, never feeds corrupt deltas to GStreamer.
struct Assembly {
    format: Format,
    data: Vec<u8>,
    timestamp: Option<u32>,
    next: u16,
    await_key: bool,
    frame_seq: u64,
    current_seq: u64,
    last_seq: Option<u16>,
}
impl Assembly {
    fn new(format: Format) -> Self {
        Self {
            format,
            data: vec![],
            timestamp: None,
            next: 0,
            await_key: true,
            frame_seq: 0,
            current_seq: 0,
            last_seq: None,
        }
    }
    fn push(&mut self, p: webrtc::rtp::packet::Packet) -> Result<Option<EncodedFrame>> {
        // RTP sequence continuity across frames. The in-frame check below
        // cannot see a frame lost entirely (often one packet for a small
        // delta); decoding the next delta against a missing reference
        // corrupts the picture until a keyframe. Stale or duplicate packets
        // are ignored rather than treated as a new gap.
        let seq = p.header.sequence_number;
        if let Some(last) = self.last_seq {
            let ahead = seq.wrapping_sub(last);
            if ahead == 0 || ahead >= 0x8000 {
                return Ok(None);
            }
            if ahead != 1 {
                self.timestamp = None;
                self.data.clear();
                self.await_key = true;
            }
        }
        self.last_seq = Some(seq);
        let mut vp8 = Vp8Packet::default();
        let payload = match vp8.depacketize(&p.payload) {
            Ok(payload) => payload,
            // rtp 0.17 requires at least four bytes even for RFC 7741's
            // one-byte fixed descriptor plus a short final fragment.
            Err(_) if (2..4).contains(&p.payload.len()) && p.payload[0] & 0x80 == 0 => {
                vp8.s = (p.payload[0] >> 4) & 1;
                vp8.pid = p.payload[0] & 7;
                p.payload.slice(1..)
            }
            Err(e) => return Err(e.into()),
        };
        let start = vp8.s == 1 && vp8.pid == 0;
        if start {
            if self.timestamp.is_some() {
                self.await_key = true;
            }
            self.timestamp = Some(p.header.timestamp);
            self.data.clear();
            self.current_seq = self.frame_seq;
            self.frame_seq += 1;
            self.next = p.header.sequence_number;
        }
        if self.timestamp != Some(p.header.timestamp) || self.next != p.header.sequence_number {
            self.timestamp = None;
            self.data.clear();
            self.await_key = true;
            return Ok(None);
        }
        self.next = self.next.wrapping_add(1);
        if self.data.len() + payload.len() > MAX_FRAME {
            bail!("WebRTC frame exceeds its size limit.");
        }
        self.data.extend_from_slice(&payload);
        if !p.header.marker {
            return Ok(None);
        }
        self.timestamp = None;
        let data = std::mem::take(&mut self.data);
        let key = data.first().is_some_and(|b| b & 1 == 0);
        if self.await_key && !key {
            return Ok(None);
        }
        if key {
            if data.len() < 10 || data[3..6] != [0x9d, 0x01, 0x2a] {
                bail!("Malformed VP8 keyframe.");
            }
            let w = u16::from_le_bytes([data[6], data[7]]) & 0x3fff;
            let h = u16::from_le_bytes([data[8], data[9]]) & 0x3fff;
            if u32::from(w) != self.format.width || u32::from(h) != self.format.height {
                bail!("The source format changed; a fresh admitted media generation is required.");
            }
            self.await_key = false;
        }
        Ok(Some(EncodedFrame {
            sequence: self.current_seq,
            generation: self.format.generation,
            width: self.format.width,
            height: self.format.height,
            fps: self.format.fps,
            keyframe: key,
            data: Arc::from(data),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scope() -> LanScope {
        LanScope::new(
            "eth-test".into(),
            "192.168.1.10".parse().unwrap(),
            "255.255.255.0".parse().unwrap(),
        )
        .unwrap()
    }
    #[tokio::test]
    async fn windows_unnamed_interfaces_keep_only_the_selected_ipv4_candidate() {
        use webrtc::util::vnet::{interface::Interface, net::Net};
        let scope = scope();
        // This is the real WebRTC enumerator with the Windows adapter metadata
        // shape: all addresses have an empty name. Include unrelated NIC/IPs.
        let net = Arc::new(Net::Ifs(vec![
            Interface::new(
                String::new(),
                vec![
                    "192.168.1.10/24".parse().unwrap(),
                    "192.168.1.11/24".parse().unwrap(),
                    "10.5.0.2/24".parse().unwrap(),
                    "8.8.8.8/32".parse().unwrap(),
                    "127.0.0.1/8".parse().unwrap(),
                    "fe80::1/64".parse().unwrap(),
                ],
            ),
            Interface::new(
                "another-adapter".into(),
                vec!["192.168.1.10/24".parse().unwrap()],
            ),
        ]));
        let selected = scope.address;
        let ip_filter: Option<webrtc::ice::agent::agent_config::IpFilterFn> =
            Some(Box::new(move |ip| ip == IpAddr::V4(selected)));
        let old = webrtc::ice::util::local_interfaces(
            &net,
            &Some(ice_interface_filter(scope.name.clone(), false)),
            &ip_filter,
            &[NetworkType::Udp4],
            false,
        )
        .await;
        assert!(
            old.is_empty(),
            "The previous name check loses every Windows candidate"
        );
        let fixed = webrtc::ice::util::local_interfaces(
            &net,
            &Some(ice_interface_filter(scope.name.clone(), true)),
            &ip_filter,
            &[NetworkType::Udp4],
            false,
        )
        .await;
        assert_eq!(
            fixed,
            [IpAddr::V4(scope.address)]
                .into_iter()
                .collect::<std::collections::HashSet<_>>()
        );
    }
    fn sdp() -> String {
        format!(
            "v=0\r\no=- 1 1 IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\nm=video 9 UDP/TLS/RTP/SAVPF 96\r\nc=IN IP4 0.0.0.0\r\na=sendonly\r\na=rtcp-mux\r\na=rtpmap:96 VP8/90000\r\na=fingerprint:sha-256 {}\r\na=candidate:1 1 udp 2130706431 192.168.1.20 49152 typ host\r\n",
            vec!["00"; 32].join(":")
        )
    }
    #[test]
    fn ice_policy_rejects_other_addresses_ports_directions_and_channels() {
        let scope = scope();
        let peer = "192.168.1.20".parse().unwrap();
        let good = sdp();
        validate_sdp(&good, &scope, peer, true).unwrap();
        for bad in [
            good.replace("192.168.1.20", "8.8.8.8"),
            good.replace("192.168.1.20", "192.168.1.21"),
            good.replace("192.168.1.20", "host.local"),
            good.replace("49152", "53"),
            good.replace("typ host", "typ srflx"),
            good.replace(" udp ", " tcp "),
            good.replace("sendonly", "sendrecv"),
            good.replace("m=video", "m=application"),
            good.replace("VP8/90000", "H264/90000"),
            good.replace("UDP/TLS/RTP/SAVPF", "RTP/AVP"),
        ] {
            assert!(
                validate_sdp(&bad, &scope, peer, true).is_err(),
                "invalid SDP policy accepted"
            );
        }
    }
    fn packet(
        sequence: u16,
        timestamp: u32,
        marker: bool,
        start: bool,
        data: &[u8],
    ) -> webrtc::rtp::packet::Packet {
        let mut payload = vec![if start { 0x10 } else { 0 }];
        payload.extend_from_slice(data);
        webrtc::rtp::packet::Packet {
            header: webrtc::rtp::header::Header {
                version: 2,
                sequence_number: sequence,
                timestamp,
                marker,
                ..Default::default()
            },
            payload: Bytes::from(payload),
        }
    }
    #[test]
    fn bounded_depacketization_drops_gaps_and_requires_fresh_keyframes() {
        let mut a = Assembly::new(Format {
            generation: 7,
            width: 320,
            height: 240,
            fps: 12,
        });
        let key = [0, 0, 0, 0x9d, 1, 0x2a, 0x40, 1, 0xf0, 0];
        assert!(
            a.push(packet(1, 1, true, true, &[1, 2, 3]))
                .unwrap()
                .is_none()
        );
        let frame = a.push(packet(2, 2, true, true, &key)).unwrap().unwrap();
        assert!(frame.keyframe);
        assert_eq!(frame.generation, 7);
        assert!(
            a.push(packet(3, 3, false, true, &[1, 2]))
                .unwrap()
                .is_none()
        );
        assert!(
            a.push(packet(5, 3, true, false, &[3, 4]))
                .unwrap()
                .is_none()
        );
        assert!(a.push(packet(6, 4, true, true, &[1, 2])).unwrap().is_none());
        assert!(a.push(packet(7, 5, true, true, &key)).unwrap().is_some());
        assert!(
            a.push(packet(8, 6, true, true, &vec![0; MAX_FRAME + 1]))
                .is_err()
        );
    }
    #[test]
    fn a_wholly_lost_frame_waits_for_a_keyframe_and_stale_packets_are_ignored() {
        let mut a = Assembly::new(Format {
            generation: 3,
            width: 320,
            height: 240,
            fps: 12,
        });
        let key = [0, 0, 0, 0x9d, 1, 0x2a, 0x40, 1, 0xf0, 0];
        // VP8 delta frames have bit 0 of the first payload byte set.
        let delta = [1, 2, 3];
        assert!(a.push(packet(10, 1, true, true, &key)).unwrap().is_some());
        assert!(a.push(packet(11, 2, true, true, &delta)).unwrap().is_some());
        // A late duplicate neither yields a frame nor counts as a gap.
        assert!(a.push(packet(11, 2, true, true, &delta)).unwrap().is_none());
        assert!(a.push(packet(12, 3, true, true, &delta)).unwrap().is_some());
        // Sequence 13 (one complete delta frame) never arrives. The next delta
        // references it, so it must not reach the decoder.
        assert!(a.push(packet(14, 5, true, true, &delta)).unwrap().is_none());
        assert!(a.push(packet(15, 6, true, true, &delta)).unwrap().is_none());
        let resumed = a.push(packet(16, 7, true, true, &key)).unwrap().unwrap();
        assert!(resumed.keyframe);
        assert!(a.push(packet(17, 8, true, true, &delta)).unwrap().is_some());
        // Sequence numbers wrap without being mistaken for a gap.
        let mut w = Assembly::new(a.format);
        assert!(
            w.push(packet(u16::MAX, 9, true, true, &key))
                .unwrap()
                .is_some()
        );
        assert!(w.push(packet(0, 10, true, true, &delta)).unwrap().is_some());
    }
}

#[cfg(test)]
mod direction_stress_tests {
    use super::*;
    #[test]
    fn contradictory_directions_are_rejected_before_webrtc() {
        let scope = LanScope {
            name: "fixture".into(),
            address: "192.168.1.10".parse().unwrap(),
            netmask: "255.255.255.0".parse().unwrap(),
        };
        let base = format!(
            "v=0\r\no=- 1 1 IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\nm=video 9 UDP/TLS/RTP/SAVPF 96\r\nc=IN IP4 0.0.0.0\r\na=recvonly\r\na=rtcp-mux\r\na=rtpmap:96 VP8/90000\r\na=fingerprint:sha-256 {}\r\na=candidate:1 1 udp 2130706431 192.168.1.20 49152 typ host\r\n",
            ["AA"; 32].join(":")
        );
        let peer = "192.168.1.20".parse().unwrap();
        validate_sdp(&base, &scope, peer, false).unwrap();
        assert!(validate_sdp(&(base.clone() + "a=sendonly\r\n"), &scope, peer, false).is_err());
        assert!(
            validate_sdp(
                &base.replace("t=0 0\r\n", "t=0 0\r\na=sendonly\r\na=recvonly\r\n"),
                &scope,
                peer,
                false
            )
            .is_err()
        );
        // A single media direction legitimately overrides a single session default.
        validate_sdp(
            &base.replace("t=0 0\r\n", "t=0 0\r\na=sendonly\r\n"),
            &scope,
            peer,
            false,
        )
        .unwrap();
    }
}
