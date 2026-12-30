//! Matching a tab with a recording: finds the time of every played bar.
//! No files and no Tauri; the caller gives the tab's events and the audio's samples.

pub mod events;
#[cfg(feature = "synth")]
pub mod synth;

pub use events::{check, Group, Lane, Tab, TabEvents, TICKS_PER_QUARTER};
