#![forbid(unsafe_code)]

mod gauge;
mod judge;
mod score;
mod windows;

pub use gauge::{GrooveGauge, chart_total, judged_note_count};
pub use judge::{Judge, JudgeEvent, Judgment, NotePart};
pub use score::ScoreBoard;

#[cfg(test)]
mod tests;
