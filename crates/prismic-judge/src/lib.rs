#![forbid(unsafe_code)]

mod judge;
mod score;
mod windows;

pub use judge::{Judge, JudgeEvent, Judgment, NotePart};
pub use score::ScoreBoard;

#[cfg(test)]
mod tests;
