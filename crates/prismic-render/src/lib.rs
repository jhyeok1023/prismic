#![forbid(unsafe_code)]

mod bga;
mod layout;
mod native;
mod result_graph;
mod scroll;
mod select_draw;
mod skin_draw;
mod skin_parts;
mod skin_state;

pub use bga::{BgaSource, BgaState, BgaTexture};
pub use layout::{DrawBatch, NoteLayout, NoteProgress, SpriteBlend, SpriteInstance, SpriteList};
pub use native::{
    LegacyPlaySource, NativeBar, NativeBarList, NativePlayFrame, NativeRenderer, NativeSource,
    OffsetValue, RunningTimer,
};
pub use result_graph::{
    BpmGraph, GaugeHistory, NOTE_CHART_CATEGORY_COUNT, NoteColumn, TIMING_WINDOW_COUNT,
    TimingHistory, bpm_chart_sprite_budget, note_chart_sprite_budget, timing_chart_sprite_budget,
};
pub use scroll::{GreenNumber, LaneCover, ScrollMap, WHITE_NUMBER_FULL, lane_beats, step_hi_speed};
pub use select_draw::{
    BarInfo, BarKind, BarLabels, SelectRenderer, SelectSource, SelectState, StreamedImage,
};
pub use skin_draw::{PlayObjects, PlaySource, SkinRenderer};
pub use skin_parts::SystemFont;
pub use skin_state::{GaugeScale, RecentJudge, RecentOffsets, SkinState, gauge_after_dot};

#[cfg(test)]
mod tests;
