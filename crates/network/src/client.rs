use crate::{
    identity,
    wire::{self, Packet},
};
use anyhow::{Result, bail};
use lancast_core::{scope::LanScope, *};
use lancast_protocol::{ClientMessage, Envelope, ServerMessage};
use std::{
    net::SocketAddrV4,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{interval_at, sleep, timeout},
};

#[derive(Debug, Clone)]
pub struct ClientStatus {
    pub message: String,
    pub state: MediaState,
    pub generation: u64,
    pub admitted: bool,
    pub media_received: bool,
    pub finished: bool,
    pub summary: Option<SessionSummary>,
    pub last_error: Option<String>,
}
impl Default for ClientStatus {
    fn default() -> Self {
        Self {
            message: "Connecting securely…".into(),
            state: MediaState::Lobby,
            generation: 0,
            admitted: false,
            media_received: false,
            finished: false,
            summary: None,
            last_error: None,
        }
    }
}
#[derive(Clone)]
pub struct JoinDetails {
    pub name: String,
    pub computer: String,
    pub os: String,
    pub code: Option<String>,
}
pub struct ClientHandle {
    pub status: watch::Receiver<ClientStatus>,
    pub frames: watch::Receiver<Option<Arc<EncodedFrame>>>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}
// Waiting rooms and paused sessions can be healthy without video. A blocked
// Sharing connection must receive real media before it resets the retry budget.
fn healthy_connection(status: &ClientStatus, elapsed: Duration) -> bool {
    status.media_received
        || (status.admitted
            && matches!(status.state, MediaState::Lobby | MediaState::Paused)
            && elapsed >= Duration::from_secs(8))
}
impl ClientHandle {
    pub fn start(
        scope: LanScope,
        address: SocketAddrV4,
        pin: String,
        details: JoinDetails,
    ) -> Self {
        let (status_tx, status) = watch::channel(ClientStatus::default());
        let (frame_tx, frames) = watch::channel(None);
        let (stop, mut cancel) = watch::channel(false);
        let task = tokio::spawn(async move {
            let mut credential = None;
            let mut session = None;
            let mut backoff = 1;
            let mut lost_at = None;
            loop {
                if *cancel.borrow() {
                    break;
                }
                status_tx.send_modify(|s| {
                    s.media_received = false;
                    s.admitted = false;
                });
                let connection_started = Instant::now();
                let result = run(
                    &scope,
                    address,
                    &pin,
                    &details,
                    &mut credential,
                    &mut session,
                    &status_tx,
                    &frame_tx,
                    &mut cancel,
                )
                .await;
                frame_tx.send_replace(None);
                match result {
                    Ok(()) => break,
                    Err(e) => {
                        status_tx.send_modify(|s| {
                            s.last_error = Some(e.to_string().chars().take(300).collect());
                        });
                        if healthy_connection(&status_tx.borrow(), connection_started.elapsed()) {
                            lost_at = Some(Instant::now());
                            backoff = 1;
                        }
                        let elapsed = lost_at.get_or_insert_with(Instant::now).elapsed();
                        if credential.is_none() || elapsed > Duration::from_secs(25) {
                            status_tx.send_modify(|s| {
                                s.message = format!("Connection ended: {e}");
                                s.admitted = false;
                                s.finished = true;
                                s.state = MediaState::Ended;
                            });
                            break;
                        }
                        status_tx.send_modify(|s| {
                            s.message =
                                "Connection lost. Reconnecting to the same trusted host…".into();
                            s.admitted = false;
                            s.state = MediaState::Lobby;
                        });
                        tokio::select! {_=cancel.changed()=>break,_=sleep(Duration::from_secs(backoff))=>{}}
                        backoff = (backoff * 2).min(8);
                    }
                }
            }
            frame_tx.send_replace(None);
        });
        Self {
            status,
            frames,
            stop,
            task,
        }
    }
    pub async fn leave(mut self) {
        let _ = self.stop.send(true);
        let _ = (&mut self.task).await;
    }
}
async fn send<W: tokio::io::AsyncWrite + Unpin>(
    w: &mut W,
    id: Option<SessionId>,
    m: ClientMessage,
) -> Result<()> {
    timeout(
        Duration::from_secs(3),
        wire::control(w, &Envelope::new(id, m)),
    )
    .await??;
    Ok(())
}
#[allow(clippy::too_many_arguments)]
async fn run(
    scope: &LanScope,
    address: SocketAddrV4,
    pin: &str,
    details: &JoinDetails,
    credential: &mut Option<Credential>,
    session: &mut Option<SessionId>,
    status: &watch::Sender<ClientStatus>,
    frames: &watch::Sender<Option<Arc<EncodedFrame>>>,
    cancel: &mut watch::Receiver<bool>,
) -> Result<()> {
    let stream = identity::connect(scope, address, pin.into()).await?;
    let (r, mut w) = tokio::io::split(stream);
    let mut reader = wire::Reader::new(r, false);
    send(&mut w, None, ClientMessage::Summary {}).await?;
    let packet = timeout(Duration::from_secs(5), reader.next()).await??;
    let Packet::Control(bytes) = packet else {
        bail!("Media was sent before admission.");
    };
    let e = lancast_protocol::decode::<ServerMessage>(&bytes)?;
    let summary = match e.payload {
        ServerMessage::Summary { summary } => summary,
        ServerMessage::Error { message, .. } => bail!("{message}"),
        _ => bail!("Invalid session summary."),
    };
    if e.session != Some(summary.id) {
        bail!("Wrong session in the host summary.");
    }
    if session.is_some_and(|id| id != summary.id) {
        bail!("The previous session ended. Join the new session explicitly.");
    }
    *session = Some(summary.id);
    let sid = summary.id;
    status.send_modify(|s| {
        s.summary = Some(summary);
        s.message = "Waiting for admission…".into();
        s.state = MediaState::Lobby;
        s.admitted = false;
    });
    if let Some(c) = credential.clone() {
        send(
            &mut w,
            Some(sid),
            ClientMessage::Reconnect { credential: c },
        )
        .await?;
    } else {
        send(
            &mut w,
            Some(sid),
            ClientMessage::Join {
                name: details.name.clone(),
                computer: details.computer.clone(),
                os: details.os.clone(),
                code: details.code.clone(),
            },
        )
        .await?;
    }
    // Allow the join outcome to arrive before sending the first heartbeat. An
    // immediate tick can turn a useful denial into BrokenPipe as the host closes.
    let mut tick = interval_at(
        tokio::time::Instant::now() + Duration::from_secs(2),
        Duration::from_secs(2),
    );
    let mut seen = Instant::now();
    let mut admitted = false;
    let mut state = MediaState::Lobby;
    let mut generation = 0;
    let mut media: Option<crate::rtc::Peer> = None;
    let mut media_updates = frames.subscribe();
    let mut observed_media = false;
    loop {
        tokio::select! {biased;
                    _=cancel.changed()=>{let _=send(&mut w,Some(sid),ClientMessage::Leave {}).await;return Ok(());},
                    value=media_updates.changed(),if !observed_media=>{
                        value?;
                        if media_updates.borrow_and_update().as_ref().is_some_and(|f|f.generation==generation) {
                            // A short successful stream can end before the two-second
                            // heartbeat. Count real media immediately so successive
                            // source resizes do not consume one stale retry deadline.
                            observed_media=true;
                            status.send_modify(|s|s.media_received=true);
                        }
                    },
                    _=tick.tick()=>{
        if media.as_ref().is_some_and(|p|p.failed()){bail!("WebRTC failed. Check the selected LAN’s UDP firewall path.");}
        if seen.elapsed()>Duration::from_secs(8)||!crate::still_present(scope){bail!("Host heartbeat or selected LAN adapter was lost.");}send(&mut w,Some(sid),ClientMessage::Heartbeat {}).await?;},
                    value=reader.next()=>{
                        let packet=value?;seen=Instant::now();match packet {
                            Packet::Control(b)=>{
                                let e=lancast_protocol::decode::<ServerMessage>(&b)?;if e.session!=Some(sid){bail!("Wrong session.");}
                                match e.payload {
                                    ServerMessage::Pending {}=>{status.send_modify(|s|s.message="Approval pending. The host will admit or reject your request.".into());},
                                    ServerMessage::Accepted{credential:c}=>{*credential=Some(c);admitted=true;status.send_modify(|s|{s.admitted=true;s.message="Admitted. Waiting for the host to share…".into();});},
                                    ServerMessage::State{state:next,generation:gen_value,locked:_}=>{
                                        if next!=MediaState::Sharing||gen_value!=generation {media=None;frames.send_replace(None);}state=next;generation=gen_value;
                                        status.send_modify(|s|{s.state=next;s.generation=gen_value;s.admitted=admitted;s.message=if !admitted {"Approval pending. Waiting for the host to admit you."} else {match next {MediaState::Sharing=>"Live screen · view only",MediaState::Paused=>"Sharing paused",MediaState::Lobby|MediaState::Created=>"Waiting for the host to share",MediaState::Ended=>"Session ended"}}.into();});
                                    },
                                    ServerMessage::WebRtcOffer{generation:offer_generation,width,height,fps,sdp}=>{
                                        if !admitted||state!=MediaState::Sharing||generation!=offer_generation||media.is_some(){bail!("Unapproved or unexpected WebRTC offer.");}
                                        let format=crate::rtc::Format{generation:offer_generation,width,height,fps};
                                        let(peer,answer)=crate::rtc::Peer::receiver(scope,*address.ip(),format,sdp,frames.clone()).await?;
                                        send(&mut w,Some(sid),ClientMessage::WebRtcAnswer{generation:offer_generation,sdp:answer}).await?;media=Some(peer);
                                    },
                                    ServerMessage::Removed {}=>{*credential=None;frames.send_replace(None);status.send_modify(|s|{s.message="The host denied admission or removed you.".into();s.finished=true;s.admitted=false;s.state=MediaState::Ended;});return Ok(());},
                                    ServerMessage::Ended {}=>{*credential=None;frames.send_replace(None);status.send_modify(|s|{s.message="The host ended this session.".into();s.finished=true;s.admitted=false;s.state=MediaState::Ended;});return Ok(());},
                                    ServerMessage::Error{message,..}=>{*credential=None;frames.send_replace(None);status.send_modify(|s|{s.message=message;s.finished=true;s.admitted=false;s.state=MediaState::Ended;});return Ok(());},
                                    _=>bail!("Unexpected host message.")
                                }
                            },
                            Packet::Frame(_)=>bail!("Media over the signaling channel is forbidden; use WebRTC."),
                        }
                    }
                }
    }
}

impl Drop for ClientHandle {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waiting_room_health_and_blocked_media_have_distinct_retry_rules() {
        let mut status = ClientStatus {
            admitted: true,
            state: MediaState::Lobby,
            ..Default::default()
        };
        assert!(healthy_connection(&status, Duration::from_secs(60)));
        status.state = MediaState::Sharing;
        assert!(!healthy_connection(&status, Duration::from_secs(3600)));
        status.media_received = true;
        assert!(healthy_connection(&status, Duration::from_secs(60)));
    }
}
