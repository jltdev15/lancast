//! UI cadence leaves headroom for the 25 FPS profile; media ingestion is event driven.
pub const UI_TICK: std::time::Duration = std::time::Duration::from_millis(30);
