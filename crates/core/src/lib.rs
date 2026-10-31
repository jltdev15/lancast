pub mod auth;
pub mod scope;
pub mod session;
pub use session::*;
pub const APP_NAME: &str = match option_env!("LANCAST_APP_NAME") {
    Some(name) => name,
    None => "LANCast",
};
pub const PROTOCOL_VERSION: u16 = 2;
pub const SIGNALING_PORT: u16 = 47100;

#[derive(Clone)]
pub struct EncodedFrame {
    pub sequence: u64,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub keyframe: bool,
    pub data: std::sync::Arc<[u8]>,
}
impl std::fmt::Debug for EncodedFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncodedFrame")
            .field("sequence", &self.sequence)
            .field("bytes", &self.data.len())
            .finish()
    }
}
