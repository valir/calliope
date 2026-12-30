//! Matching a tab with a recording: finds the time of every played bar.
//! No files and no Tauri; the caller gives the tab's events and the audio's samples.

mod align;
mod bars;
mod coarse;
pub mod events;
pub mod features;
mod fine;
mod judge;
mod points;
mod stft;
#[cfg(feature = "synth")]
pub mod synth;

pub use align::{align, Alignment, Fit, Progress, Refusal};
pub use events::{check, Group, Lane, Tab, TabEvents, TICKS_PER_QUARTER};
pub use features::{
    tab_features, AddError, AudioFeatures, Cancelled, Features, Pitched, COARSE_STEP, PITCHED,
};
pub use judge::{heard, Doubt, LaneHeard};
pub use points::{rematch, PointError};
pub use stft::FPS;
