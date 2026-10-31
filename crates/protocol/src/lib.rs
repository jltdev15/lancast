use lancast_core::{Credential, MediaState, PROTOCOL_VERSION, SessionId, SessionSummary};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const MAX_CONTROL: usize = 16 * 1024;
pub const MAX_FRAME: usize = 2 * 1024 * 1024;
pub const SERVICE_TYPE: &str = "_lancast._tcp.local.";
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope<T> {
    pub version: u16,
    pub session: Option<SessionId>,
    pub payload: T,
}
impl<T> Envelope<T> {
    pub fn new(session: Option<SessionId>, payload: T) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            session,
            payload,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum ClientMessage {
    Summary {},
    Join {
        name: String,
        computer: String,
        os: String,
        code: Option<String>,
    },
    Reconnect {
        credential: Credential,
    },
    WebRtcAnswer {
        generation: u64,
        sdp: String,
    },
    Heartbeat {},
    Leave {},
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum ServerMessage {
    Summary {
        summary: SessionSummary,
    },
    Pending {},
    Accepted {
        credential: Credential,
    },
    State {
        state: MediaState,
        generation: u64,
        locked: bool,
    },
    WebRtcOffer {
        generation: u64,
        width: u32,
        height: u32,
        fps: u32,
        sdp: String,
    },
    Removed {},
    Ended {},
    Error {
        code: String,
        message: String,
    },
}
#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("The message exceeds the protocol size limit.")]
    Oversized,
    #[error(
        "This LANCast protocol version is incompatible. Install matching versions on both computers."
    )]
    Version,
    #[error("The peer sent a malformed message.")]
    Malformed,
}
pub fn encode<T: Serialize>(message: &Envelope<T>) -> Result<Vec<u8>, ProtocolError> {
    let b = serde_json::to_vec(message).map_err(|_| ProtocolError::Malformed)?;
    if b.len() > MAX_CONTROL {
        Err(ProtocolError::Oversized)
    } else {
        Ok(b)
    }
}
pub fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<Envelope<T>, ProtocolError> {
    if data.len() > MAX_CONTROL {
        return Err(ProtocolError::Oversized);
    }
    let e: Envelope<T> = serde_json::from_slice(data).map_err(|_| ProtocolError::Malformed)?;
    if e.version != PROTOCOL_VERSION {
        return Err(ProtocolError::Version);
    }
    Ok(e)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_versioned_strict_protocol() {
        let a = Envelope::new(None, ClientMessage::Heartbeat {});
        let mut bytes = encode(&a).unwrap();
        assert!(decode::<ClientMessage>(&bytes).is_ok());
        bytes = br#"{"version":900,"session":null,"payload":{"type":"Heartbeat"}}"#.to_vec();
        assert!(matches!(
            decode::<ClientMessage>(&bytes),
            Err(ProtocolError::Version)
        ));
        assert!(
            decode::<ClientMessage>(
                br#"{"version":2,"session":null,"payload":{"type":"StartCapture"}}"#
            )
            .is_err()
        );
        assert!(decode::<ClientMessage>(&vec![b' '; MAX_CONTROL + 1]).is_err());
        assert!(
            decode::<ClientMessage>(
                br#"{"version":2,"session":null,"payload":{"type":"Heartbeat","admin":true}}"#
            )
            .is_err()
        );
    }
}
