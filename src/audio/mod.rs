//! Audio: decoding (`wav`/`ogg`/`flac`/`mp3`) and the low-latency cpal mixer.

pub mod decode;
pub mod engine;

pub use engine::{AudioCmd, AudioEngine};
