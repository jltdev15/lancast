use crate::{
    identity::Identity,
    wire::{self, Packet},
};
use anyhow::{Context, Result, bail};
use lancast_core::{auth::AdminPermit, scope::LanScope, *};
use lancast_protocol::{ClientMessage, Envelope, ServerMessage};
use std::{
    collections::{HashMap, VecDeque},
    net::{Ipv4Addr, SocketAddrV4},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    net::TcpSocket,
    sync::{Semaphore, watch},
    task::{JoinHandle, JoinSet},
    time::{interval, timeout},
};
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

/// Signaling carries occasional heartbeats/SDP, never high-rate media.
struct ControlBudget {
    tokens: f64,
    at: Instant,
}
impl ControlBudget {
    fn new(at: Instant) -> Self {
        Self { tokens: 32.0, at }
    }
    fn allow(&mut self, at: Instant) -> bool {
        self.tokens =
            (self.tokens + at.saturating_duration_since(self.at).as_secs_f64() * 8.0).min(32.0);
        self.at = at;
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

pub struct AttendanceEvent {
    pub summary: SessionSummary,
    pub people: Vec<Participant>,
    pub at: Instant,
    pub utc: chrono::DateTime<chrono::Utc>,
}
pub struct Hosted {
    pub session: Session,
    pub approved: HashMap<ParticipantId, Credential>,
    pub events: VecDeque<AttendanceEvent>,
}
impl Hosted {
    pub fn record(&mut self) -> Result<()> {
        if self.events.len() >= 256 {
            self.session.fail_closed();
            bail!("Attendance storage is backlogged; the session was stopped.");
        }
        self.events.push_back(AttendanceEvent {
            summary: self.session.summary(),
            people: self.session.participants(),
            at: Instant::now(),
            utc: chrono::Utc::now(),
        });
        Ok(())
    }
}
pub struct HostHandle {
    pub state: Arc<Mutex<Hosted>>,
    pub notify: watch::Sender<u64>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
    pub port: u16,
    pub last_error: watch::Receiver<Option<String>>,
}
impl HostHandle {
    pub async fn start(
        _permit: &AdminPermit,
        session: Session,
        identity: &Identity,
        scope: LanScope,
        port: u16,
        frames: watch::Receiver<Option<Arc<EncodedFrame>>>,
    ) -> Result<Self> {
        if !crate::still_present(&scope) {
            bail!("The selected LAN adapter is unavailable.");
        }
        let socket = TcpSocket::new_v4()?;
        // Unix listeners need address reuse for a fresh session while closed
        // connections finish TIME_WAIT. Windows has different sharing semantics.
        #[cfg(unix)]
        socket.set_reuseaddr(true)?;
        crate::bind_interface(&socket, &scope)?;
        socket
            .bind(SocketAddrV4::new(scope.address, port).into())
            .context("The session port is in use or cannot be opened.")?;
        let listener = socket.listen(64)?;
        let port = listener.local_addr()?.port();
        let state = Arc::new(Mutex::new(Hosted {
            session,
            approved: HashMap::new(),
            events: VecDeque::new(),
        }));
        let (notify, _) = watch::channel(0);
        let (stop, mut cancel) = watch::channel(false);
        let (errors, last_error) = watch::channel(None);
        let shared = state.clone();
        let notifications = notify.clone();
        let tls = TlsAcceptor::from(identity.server.clone());
        let task = tokio::spawn(async move {
            let mut children = JoinSet::new();
            let limit = Arc::new(Semaphore::new(64));
            let mut attempts: HashMap<Ipv4Addr, (Instant, u16)> = HashMap::new();
            let mut network_tick = interval(Duration::from_secs(1));
            loop {
                tokio::select! {biased;
                    _=cancel.changed()=>break,
                    _=network_tick.tick()=>{
                        if !crate::still_present(&scope) {if let Ok(mut h)=shared.lock() {h.session.fail_closed();let _=h.record();} notifications.send_modify(|n|*n+=1);break;}
                        if let Ok(mut h)=shared.lock(){h.session.expire();let _=h.record();}
                        attempts.retain(|_,(t,_)|t.elapsed()<Duration::from_secs(30));
                    },
                    Some(_)=children.join_next(),if !children.is_empty()=>{},
                    result=listener.accept()=>{
                        let Ok((socket,addr))=result else {break;};let std::net::IpAddr::V4(ip)=addr.ip() else {continue;};if !scope.contains(ip) {continue;}
                        let entry=attempts.entry(ip).or_insert((Instant::now(),0));if entry.1>=20 {continue;}entry.1+=1;
                        let Ok(slot)=limit.clone().try_acquire_owned() else {continue;};
                        let shared=shared.clone();let mut changed=notifications.subscribe();let mut frames=frames.clone();let tls=tls.clone();let peer_scope=scope.clone();let errors=errors.clone();
                        children.spawn(async move {let _slot=slot;let Ok(Ok(stream))=timeout(Duration::from_secs(5),tls.accept(socket)).await else {return;};if let Err(e)=serve(stream,ip,peer_scope,shared,&mut changed,&mut frames).await
                            && !e.downcast_ref::<std::io::Error>().is_some_and(|e|matches!(e.kind(),std::io::ErrorKind::UnexpectedEof|std::io::ErrorKind::ConnectionReset|std::io::ErrorKind::BrokenPipe)) {
                                errors.send_replace(Some(e.to_string()));
                        }});
                    }
                }
            }
            children.abort_all();
            while children.join_next().await.is_some() {}
        });
        Ok(Self {
            state,
            notify,
            stop,
            task,
            port,
            last_error,
        })
    }
    pub fn changed(&self) {
        self.notify.send_modify(|n| *n += 1);
    }
    pub async fn stop(mut self) {
        let _ = self.stop.send(true);
        let _ = (&mut self.task).await;
    }
}
async fn send<W: tokio::io::AsyncWrite + Unpin>(
    w: &mut W,
    id: SessionId,
    msg: ServerMessage,
) -> Result<()> {
    timeout(
        Duration::from_millis(500),
        wire::control(w, &Envelope::new(Some(id), msg)),
    )
    .await??;
    Ok(())
}
async fn receive(r: &mut wire::Reader) -> Result<Envelope<ClientMessage>> {
    match r.next().await? {
        Packet::Control(b) => Ok(lancast_protocol::decode(&b)?),
        _ => bail!("Viewer-originated media is forbidden."),
    }
}
async fn report_protocol_error<W: tokio::io::AsyncWrite + Unpin>(
    w: &mut W,
    session: Option<SessionId>,
    error: &anyhow::Error,
) {
    if matches!(
        error.downcast_ref::<lancast_protocol::ProtocolError>(),
        Some(lancast_protocol::ProtocolError::Version)
    ) {
        let response = Envelope::new(
            session,
            ServerMessage::Error {
                code: "Version".into(),
                message: lancast_protocol::ProtocolError::Version.to_string(),
            },
        );
        let _ = timeout(Duration::from_millis(500), wire::control(w, &response)).await;
    }
}
async fn handshake_message<W: tokio::io::AsyncWrite + Unpin>(
    r: &mut wire::Reader,
    w: &mut W,
    session: Option<SessionId>,
    deadline: Duration,
) -> Result<Envelope<ClientMessage>> {
    match timeout(deadline, receive(r)).await? {
        Ok(message) => Ok(message),
        Err(error) => {
            report_protocol_error(w, session, &error).await;
            Err(error)
        }
    }
}
async fn serve(
    stream: tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    ip: Ipv4Addr,
    scope: LanScope,
    shared: Arc<Mutex<Hosted>>,
    changed: &mut watch::Receiver<u64>,
    frames: &mut watch::Receiver<Option<Arc<EncodedFrame>>>,
) -> Result<()> {
    let conn = Uuid::new_v4();
    let (r, mut w) = tokio::io::split(stream);
    let mut r = wire::Reader::new(r, false);
    let first = handshake_message(&mut r, &mut w, None, Duration::from_secs(5)).await?;
    if !matches!(first.payload, ClientMessage::Summary {}) || first.session.is_some() {
        bail!("Request a summary first.");
    }
    let summary = shared
        .lock()
        .map_err(|_| anyhow::anyhow!("Session lock failed"))?
        .session
        .summary();
    let sid = summary.id;
    send(&mut w, sid, ServerMessage::Summary { summary }).await?;
    let join = handshake_message(&mut r, &mut w, Some(sid), Duration::from_secs(10)).await?;
    if join.session != Some(sid) {
        bail!("The intended session no longer exists.");
    }
    let mut credential = None;
    let outcome = {
        let mut h = shared
            .lock()
            .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
        match join.payload {
            ClientMessage::Join {
                name,
                computer,
                os,
                code,
            } => h
                .session
                .join(conn, &name, &computer, &os, ip, code.as_deref())
                .and_then(|id| {
                    if !h.session.summary().config.approval {
                        let c = h.session.auto_approve(id)?;
                        credential = Some(c);
                    }
                    Ok(id)
                }),
            ClientMessage::Reconnect { credential: c } => {
                h.session.reconnect(&c, conn, ip).map(|()| {
                    let id = c.participant;
                    credential = Some(c);
                    id
                })
            }
            _ => Err(SessionError::Denied),
        }
    };
    {
        let mut h = shared
            .lock()
            .map_err(|_| anyhow::anyhow!("Session lock failed"))?;
        h.record()?;
    }
    let id = match outcome {
        Ok(id) => id,
        Err(e) => {
            send(
                &mut w,
                sid,
                ServerMessage::Error {
                    code: format!("{e:?}"),
                    message: e.to_string(),
                },
            )
            .await?;
            return Ok(());
        }
    };
    let mut media: Option<crate::rtc::Peer> = None;
    let mut budget = ControlBudget::new(Instant::now());
    let result=async {
        if let Some(c)=&credential {send(&mut w,sid,ServerMessage::Accepted{credential:c.clone()}).await?;} else {send(&mut w,sid,ServerMessage::Pending {}).await?;}
        let mut tick=interval(Duration::from_millis(100));let mut last_state=None;let mut announced=Instant::now()-Duration::from_secs(3);let mut last_sequence=None;let mut await_key=true;let mut heartbeat=Instant::now();let pending_since=Instant::now();let mut answered=false;let mut failing_since:Option<Instant>=None;
        loop {
            tokio::select! {biased;
                value=receive(&mut r)=>{
                    let msg=match value {Ok(message)=>message,Err(error)=>{report_protocol_error(&mut w,Some(sid),&error).await;return Err(error);}};
                    if !budget.allow(Instant::now()) {
                        send(&mut w,sid,ServerMessage::Error{code:"RateLimited".into(),message:"Too many control messages. Submit a new join request to continue.".into()}).await?;
                        bail!("Control message rate limit exceeded.");
                    }
                    if msg.session!=Some(sid) {bail!("Wrong session.");}
                    match msg.payload {
                        ClientMessage::Heartbeat {}=>{if let Some(c)=&credential {shared.lock().map_err(|_|anyhow::anyhow!("Session lock failed"))?.session.heartbeat(c,conn)?;}heartbeat=Instant::now();},
                        ClientMessage::WebRtcAnswer{generation,sdp}=>{
                            let c=credential.as_ref().context("Media negotiation requires admission.")?;
                            {let h=shared.lock().map_err(|_|anyhow::anyhow!("Session lock failed"))?;h.session.check(c,conn)?;let current=h.session.summary();if current.state!=MediaState::Sharing||current.generation!=generation{bail!("Media negotiation is not authorized in this generation.");}}
                            let peer=media.as_ref().context("An admitted host offer is required before an answer.")?;
                            if answered||peer.format.generation!=generation {bail!("Unexpected or repeated WebRTC answer.");}
                            peer.answer(&scope,ip,sdp).await?;answered=true;
                        },
                        ClientMessage::Leave {}=>{if let Ok(mut h)=shared.lock(){h.session.disconnect(id,conn,true);let _=h.record();}return Ok(());},
                        _=>bail!("This message is not allowed after a join request.")
                    }
                },
                _=tick.tick()=>{},
                value=changed.changed()=>{value?;},
                value=frames.changed()=>{value?;},
            }
            if heartbeat.elapsed()>Duration::from_secs(12) {bail!("Heartbeat timed out.");}
            let (summary,status,accepted,authorized)={let mut h=shared.lock().map_err(|_|anyhow::anyhow!("Session lock failed"))?;
                let summary=h.session.summary();let status=h.session.participants().into_iter().find(|p|p.id==id).map(|p|p.status);
                let accepted=if credential.is_none(){h.approved.remove(&id)}else{None};
                let authorized=credential.as_ref().is_some_and(|c|h.session.check(c,conn).is_ok());(summary,status,accepted,authorized)};
            if summary.state==MediaState::Ended {media=None;send(&mut w,sid,ServerMessage::Ended {}).await?;return Ok(());}
            if matches!(status,Some(ParticipantStatus::Removed|ParticipantStatus::Rejected|ParticipantStatus::Left)|None) {media=None;send(&mut w,sid,ServerMessage::Removed {}).await?;return Ok(());}
            if let Some(c)=accepted {send(&mut w,sid,ServerMessage::Accepted{credential:c.clone()}).await?;credential=Some(c);continue;}
            if credential.is_none()&&pending_since.elapsed()>Duration::from_secs(120) {bail!("Approval request expired.");}
            if !authorized||summary.state!=MediaState::Sharing||media.as_ref().is_some_and(|p|p.format.generation!=summary.generation) {media=None;answered=false;last_sequence=None;await_key=true;failing_since=None;}
            let state=(summary.state,summary.generation,summary.locked);
            if last_state!=Some(state)||announced.elapsed()>Duration::from_secs(2) {send(&mut w,sid,ServerMessage::State{state:summary.state,generation:summary.generation,locked:summary.locked}).await?;last_state=Some(state);announced=Instant::now();}
            if authorized&&summary.state==MediaState::Sharing {
                if media.as_ref().is_some_and(|p|p.failed()){bail!("WebRTC failed. Check the selected LAN's UDP firewall path.");}
                let frame=frames.borrow_and_update().clone();
                if let Some(f)=frame.filter(|f|f.generation==summary.generation&&last_sequence!=Some(f.sequence)) {
                    if media.is_none(){
                        let format=crate::rtc::Format{generation:f.generation,width:f.width,height:f.height,fps:f.fps};
                        let(peer,sdp)=crate::rtc::Peer::sender(&scope,ip,format).await?;
                        send(&mut w,sid,ServerMessage::WebRtcOffer{generation:f.generation,width:f.width,height:f.height,fps:f.fps,sdp}).await?;
                        media=Some(peer);answered=false;
                    }
                    let peer=media.as_ref().context("Media peer disappeared.")?;
                    if peer.format.width!=f.width||peer.format.height!=f.height {bail!("The source dimensions changed. Reconnecting with a fresh media transport.");}
                    if last_sequence.is_some_and(|n|f.sequence!=n+1) {await_key=true;}
                    if await_key&&!f.keyframe {last_sequence=Some(f.sequence);continue;}
                    if answered {
                        match peer.send(&f).await? {
                            crate::rtc::Delivery::Sent=>{await_key=false;last_sequence=Some(f.sequence);failing_since=None;},
                            crate::rtc::Delivery::NotReady=>{},
                            crate::rtc::Delivery::Dropped=>{
                                // Skip to the next keyframe rather than reconnecting;
                                // only a sustained failure resets this viewer.
                                await_key=true;last_sequence=Some(f.sequence);
                                if failing_since.get_or_insert_with(Instant::now).elapsed()>crate::rtc::SEND_FAILURE_LIMIT {bail!("Media delivery to this viewer kept failing. Check the viewer's Wi-Fi or LAN path.");}
                            },
                        }
                    }
                }
            }
        }
    }.await;
    drop(media);
    if let Ok(mut h) = shared.lock() {
        h.session.disconnect(id, conn, false);
        h.approved.remove(&id);
        let _ = h.record();
    }
    result
}

impl Drop for HostHandle {
    fn drop(&mut self) {
        self.stop.send_replace(true);
        self.task.abort();
    }
}

#[cfg(test)]
mod rate_tests {
    use super::*;
    #[test]
    fn control_budget_is_bounded_and_refills_without_a_window_burst() {
        let at = Instant::now();
        let mut budget = ControlBudget::new(at);
        for _ in 0..32 {
            assert!(budget.allow(at));
        }
        assert!(!budget.allow(at));
        assert!(!budget.allow(at + Duration::from_millis(100)));
        assert!(budget.allow(at + Duration::from_millis(125)));
        assert!(!budget.allow(at + Duration::from_millis(125)));
        let later = at + Duration::from_secs(1000);
        for _ in 0..32 {
            assert!(budget.allow(later));
        }
        assert!(!budget.allow(later));
    }
}
