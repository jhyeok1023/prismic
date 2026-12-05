#![forbid(unsafe_code)]

mod bga;
mod layout;
mod scroll;
mod select_draw;
mod skin_draw;
mod skin_state;

pub use bga::{BgaSource, BgaState, BgaTexture};
pub use layout::{DrawBatch, NoteLayout, NoteProgress, SpriteBlend, SpriteInstance, SpriteList};
pub use scroll::{GreenNumber, ScrollMap, step_hi_speed, visible_beats};
pub use select_draw::{
    BarInfo, BarKind, SelectRenderer, SelectSource, SelectState, StreamedImage, SystemFont,
};
pub use skin_draw::{PlayObjects, SkinRenderer};
pub use skin_state::{GaugeScale, RecentJudge, SkinState, gauge_after_dot};

#[cfg(test)]
mod tests;
