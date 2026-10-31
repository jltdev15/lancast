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
                        let shared=shared.clone();let mut changed=notifications.subscribe();let mut frames=frames.clone();let tls=tls.clone();
                        children.spawn(async move {let _slot=slot;let Ok(Ok(stream))=timeout(Duration::from_secs(5),tls.accept(socket)).await else {return;};let _=serve(stream,ip,shared,&mut changed,&mut frames).await;});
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
async fn serve(
    stream: tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    ip: Ipv4Addr,
    shared: Arc<Mutex<Hosted>>,
    changed: &mut watch::Receiver<u64>,
    frames: &mut watch::Receiver<Option<Arc<EncodedFrame>>>,
) -> Result<()> {
    let conn = Uuid::new_v4();
    let (r, mut w) = tokio::io::split(stream);
    let mut r = wire::Reader::new(r, false);
    let first = timeout(Duration::from_secs(5), receive(&mut r)).await??;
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
    let join = timeout(Duration::from_secs(10), receive(&mut r)).await??;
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
    let result=async {
        if let Some(c)=&credential {send(&mut w,sid,ServerMessage::Accepted{credential:c.clone()}).await?;} else {send(&mut w,sid,ServerMessage::Pending {}).await?;}
        let mut tick=interval(Duration::from_millis(250));let mut last_state=None;let mut announced=Instant::now()-Duration::from_secs(3);let mut last_sequence=None;let mut await_key=true;let mut heartbeat=Instant::now();let pending_since=Instant::now();
        loop {
            tokio::select! {biased;
                value=receive(&mut r)=>{
                    let msg=value?;if msg.session!=Some(sid) {bail!("Wrong session.");}
                    match msg.payload {
                        ClientMessage::Heartbeat {}=>{if let Some(c)=&credential {shared.lock().map_err(|_|anyhow::anyhow!("Session lock failed"))?.session.heartbeat(c,conn)?;}heartbeat=Instant::now();},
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
            if summary.state==MediaState::Ended {send(&mut w,sid,ServerMessage::Ended {}).await?;return Ok(());}
            if matches!(status,Some(ParticipantStatus::Removed|ParticipantStatus::Rejected|ParticipantStatus::Left)|None) {send(&mut w,sid,ServerMessage::Removed {}).await?;return Ok(());}
            if let Some(c)=accepted {send(&mut w,sid,ServerMessage::Accepted{credential:c.clone()}).await?;credential=Some(c);continue;}
            if credential.is_none()&&pending_since.elapsed()>Duration::from_secs(120) {bail!("Approval request expired.");}
            let state=(summary.state,summary.generation,summary.locked);
            if last_state!=Some(state)||announced.elapsed()>Duration::from_secs(2) {send(&mut w,sid,ServerMessage::State{state:summary.state,generation:summary.generation,locked:summary.locked}).await?;if last_state!=Some(state) {await_key=true;last_sequence=None;} last_state=Some(state);announced=Instant::now();}
            if authorized&&summary.state==MediaState::Sharing {
                let frame=frames.borrow_and_update().clone();
                if let Some(f)=frame.filter(|f|f.generation==summary.generation&&last_sequence!=Some(f.sequence)) {
                    if last_sequence.is_some_and(|n|f.sequence!=n+1) {await_key=true;}
                    last_sequence=Some(f.sequence);
                    if await_key&&!f.keyframe {continue;}await_key=false;
                    timeout(Duration::from_millis(500),wire::frame(&mut w,&f)).await??;
                }
            }
        }
    }.await;
    if let Ok(mut h) = shared.lock() {
        h.session.disconnect(id, conn, false);
        h.approved.remove(&id);
        let _ = h.record();
    }
    result
}

impl Drop for HostHandle {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}
