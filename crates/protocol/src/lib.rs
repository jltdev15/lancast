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
    // Read the bounded envelope before interpreting a future version's schema.
    // Deserialize the original bytes again so duplicate payload keys are retained
    // for the typed deserializer to reject rather than flattened into a Value.
    let header: Envelope<serde::de::IgnoredAny> =
        serde_json::from_slice(data).map_err(|_| ProtocolError::Malformed)?;
    if header.version != PROTOCOL_VERSION {
        return Err(ProtocolError::Version);
    }
    serde_json::from_slice(data).map_err(|_| ProtocolError::Malformed)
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

#[cfg(test)]
mod strict_stress_tests {
    use super::*;
    #[test]
    fn nested_credential_fields_are_strict() {
        let raw = br#"{"version":2,"session":null,"payload":{"type":"Reconnect","credential":{"participant":"00000000-0000-0000-0000-000000000001","token":"invalid","admin":true}}}"#;
        assert!(matches!(
            decode::<ClientMessage>(raw),
            Err(ProtocolError::Malformed)
        ));
    }
    #[test]
    fn future_version_is_reported_before_its_unknown_payload() {
        let raw = br#"{"version":999,"session":null,"payload":{"type":"FutureMessage","new_field":true}}"#;
        assert!(matches!(
            decode::<ClientMessage>(raw),
            Err(ProtocolError::Version)
        ));
    }
}

#[cfg(test)]
mod mutation_stress_tests {
    use super::*;
    #[test]
    fn fifty_thousand_deterministic_mutations_are_bounded_and_never_panic() {
        let seeds: &[&[u8]] = &[
            br#"{"version":2,"session":null,"payload":{"type":"Summary"}}"#,
            br#"{"version":2,"session":null,"payload":{"type":"Heartbeat"}}"#,
            br#"{"version":2,"session":null,"payload":{"type":"Join","name":"Viewer","computer":"fixture","os":"Linux","code":null}}"#,
            br#"{"version":2,"session":null,"payload":{"type":"Reconnect","credential":{"participant":"00000000-0000-0000-0000-000000000001","token":"fixture"}}}"#,
            br#"{"version":2,"session":null,"payload":{"type":"WebRtcAnswer","generation":1,"sdp":"fixture"}}"#,
        ];
        let mut state = 0x4c41_4e43_4153_5432u64;
        let mut accepted = 0;
        for i in 0..50_000 {
            let mut bytes = seeds[i % seeds.len()].to_vec();
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let index = state as usize % bytes.len();
            match i % 6 {
                0 => bytes[index] = state as u8,
                1 => {
                    bytes.remove(index);
                }
                2 => bytes.insert(index, state as u8),
                3 => bytes.truncate(index),
                4 => bytes.extend_from_slice(b" trailing garbage"),
                _ => {
                    bytes = vec![state as u8; MAX_CONTROL + 1 + i % 257];
                }
            }
            let result = std::panic::catch_unwind(|| decode::<ClientMessage>(&bytes));
            assert!(result.is_ok(), "Parser panic at deterministic mutation {i}");
            if let Ok(message) = result.unwrap() {
                assert_eq!(message.version, PROTOCOL_VERSION);
                let encoded = encode(&message).unwrap();
                assert!(encoded.len() <= MAX_CONTROL);
                decode::<ClientMessage>(&encoded).unwrap();
                accepted += 1;
            }
        }
        assert!(accepted > 0);
        println!(
            "PASS 50000 deterministic control mutations; {accepted} valid mutations round-tripped"
        );
    }
    #[test]
    fn duplicate_keys_and_deep_unknown_fields_are_rejected() {
        for raw in [
            r#"{"version":2,"version":2,"session":null,"payload":{"type":"Summary"}}"#,
            r#"{"version":2,"session":null,"payload":{"type":"Join","name":"A","name":"B","computer":"","os":"","code":null}}"#,
            r#"{"version":2,"session":null,"payload":{"type":"Heartbeat","participant":"spoof"}}"#,
            r#"{"version":2,"session":null,"payload":{"type":"StartCapture"}}"#,
        ] {
            assert!(decode::<ClientMessage>(raw.as_bytes()).is_err());
        }
        let nesting = format!("{}0{}", "[".repeat(150), "]".repeat(150));
        assert!(decode::<ClientMessage>(nesting.as_bytes()).is_err());
    }
}
