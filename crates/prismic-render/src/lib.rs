#![forbid(unsafe_code)]

mod affine;
mod bga;
mod layout;
mod native;
mod result_graph;
mod scroll;
mod select_draw;
mod skin_draw;
mod skin_parts;
mod skin_state;
mod sprites;

pub use affine::Affine;
pub use bga::{BgaSource, BgaState, BgaTexture};
pub use layout::{NoteLayout, NoteProgress};
pub use native::{
    LegacyPlaySource, LegacyScreenSource, NativeBar, NativeBarList, NativePlayFrame,
    NativeRenderer, NativeSource, OffsetValue, RunningTimer,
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
pub use sprites::{
    BoxShadow, BoxShape, BoxStyle, ClipShape, DrawBatch, GroupState, SpriteBlend, SpriteInstance,
    SpriteList, SpriteQuad,
};

#[cfg(test)]
mod tests;
