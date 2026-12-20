//! 컴파일된 스킨. 렌더러가 읽는 형태이고, 키프레임·식·트랙 등은 종류별 배열 하나에 모아 `Span`으로 가리킨다.
//! 배열 범위와 식 스택 깊이는 `CompiledSkin::validate`로 검사할 수 있다(캐시에서 읽은 모델용).

use std::path::PathBuf;

use crate::ease::Ease;
use crate::expr::{self, Op};
use crate::names::{PropId, TimerId};
use crate::spring::Spring;

/// 컴파일된 스킨 형식 버전. 모델이나 이름표(`names`)를 바꾸면 올린다.
pub const FORMAT_VERSION: u32 = 1;

/// 배열 안의 범위.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: u32,
    pub len: u32,
}

impl Span {
    pub fn range(self) -> std::ops::Range<usize> {
        let start = self.start as usize;
        start..start + self.len as usize
    }

    pub fn get<T>(self, items: &[T]) -> &[T] {
        items.get(self.range()).unwrap_or(&[])
    }

    pub(crate) fn fits<T>(self, items: &[T]) -> bool {
        items.get(self.range()).is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Play,
    Select,
    Decide,
    Result,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageDef {
    File(PathBuf),
    /// 곡마다 바뀌는 이미지.
    System(SystemImage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemImage {
    StageFile,
    BackBmp,
    Banner,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FontDef {
    /// BMFont(`.fnt`) 또는 LR2 비트맵 글꼴(`.lr2font`).
    Bitmap(PathBuf),
    Vector {
        path: PathBuf,
        size: f32,
    },
    System {
        size: f32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionDef {
    pub title: String,
    pub labels: Vec<String>,
    /// 컴파일에 쓴 라벨 인덱스.
    pub chosen: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileOptionDef {
    pub title: String,
    /// 확장자를 뺀 후보 이름(정렬 순서).
    pub candidates: Vec<String>,
    pub chosen: Option<String>,
}

/// 오프셋 축.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OffsetAxes {
    pub x: bool,
    pub y: bool,
    pub w: bool,
    pub h: bool,
    pub alpha: bool,
    pub angle: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffsetDef {
    pub title: String,
    pub axes: OffsetAxes,
}

/// 오프셋 번호. `names::SYSTEM_OFFSETS` 다음에 `CompiledSkin::offsets` 순서가 온다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OffsetId(pub u16);

/// 장면 시간(ms). 뜻은 docs/skin-format.md 5절.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SceneTimes {
    pub input_start_ms: i32,
    pub load_start_ms: i32,
    pub load_end_ms: i32,
    pub play_start_ms: i32,
    pub fade_out_ms: i32,
    pub close_ms: i32,
    pub finish_margin_ms: i32,
    pub scene_ms: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    Image(u16),
    Video(u16),
}

/// 그림 소스. `rect`가 `None`이면 이미지 전체이고, `cols`×`rows` 칸으로 나눈다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    pub media: Media,
    pub rect: Option<[f32; 4]>,
    pub cols: u16,
    pub rows: u16,
    /// `CompiledSkin::cells`의 범위. 비어 있으면 모든 칸이다.
    pub cells: Span,
    pub cycle_ms: i32,
    pub cycle_timer: TimerId,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe {
    pub at_ms: i32,
    /// x, y, w, h(px). 음수 크기는 이미 반대쪽 모서리 기준으로 바꿨다.
    pub rect: [f32; 4],
    /// RGBA(0~1). `alpha` 속성을 곱한 값이다.
    pub color: [f32; 4],
    pub angle_deg: f32,
    /// 이 키프레임에서 다음 키프레임까지의 이징.
    pub ease: Ease,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterEnd {
    Hold,
    Hide,
    Loop { from_ms: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    Alpha,
    Add,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Stretch,
    Inner,
    Outer,
    OuterTrim,
    Width,
    WidthTrim,
    Height,
    HeightTrim,
    NoExpand,
    NoResize,
    NoResizeTrim,
}

/// 트랙과 물리가 움직이는 속성.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    X,
    Y,
    W,
    H,
    Alpha,
    Angle,
    Color,
    Scale,
    ScaleX,
    ScaleY,
    MoveX,
    MoveY,
    Rotate,
}

/// 7.5절 변형의 고정값.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub scale: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub move_x: f32,
    pub move_y: f32,
    pub rotate_deg: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            scale: 1.0,
            scale_x: 1.0,
            scale_y: 1.0,
            move_x: 0.0,
            move_y: 0.0,
            rotate_deg: 0.0,
        }
    }
}

/// `CompiledSkin::code`의 식 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExprRef(pub Span);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackAxis {
    Timer(TimerId),
    Input(ExprRef),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub channel: Channel,
    pub axis: TrackAxis,
    /// `CompiledSkin::track_keys`의 범위.
    pub keys: Span,
    pub after_end: AfterEnd,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackKey {
    /// ms(타이머 축) 또는 입력값(값 축).
    pub at: f32,
    /// 색이면 RGBA, 나머지는 `[0]`만 쓴다.
    pub value: [f32; 4],
    pub ease: Ease,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PhysicsKind {
    Spring {
        spring: Spring,
        /// `CompiledSkin::impulses`의 범위.
        impulses: Span,
    },
    Follow {
        half_life_sec: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics {
    pub channel: Channel,
    pub kind: PhysicsKind,
    pub target: ExprRef,
    pub initial: Option<f32>,
    /// 렌더러 상태 배열(`CompiledSkin::physics_count`개) 안의 자리.
    pub slot: u16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Impulse {
    Kick { timer: TimerId, velocity: f32 },
    Snap { timer: TimerId },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CustomTrigger {
    Rising {
        condition: ExprRef,
        off_when_false: bool,
    },
    Change {
        value: ExprRef,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomTimer {
    pub id: TimerId,
    pub trigger: CustomTrigger,
}

/// 부품이 그려지는 방식(7절 공통 규칙).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub timer: TimerId,
    /// `CompiledSkin::keys`의 범위. 비어 있지 않다.
    pub keys: Span,
    pub after_end: AfterEnd,
    pub pivot: [f32; 2],
    pub blend: Blend,
    pub show_when: Option<ExprRef>,
    /// `CompiledSkin::offset_refs`의 범위.
    pub offsets: Span,
    pub fit: Fit,
    pub transform: Transform,
    pub tracks: Span,
    pub physics: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pad {
    Blank,
    Zero,
    Filler,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Right,
    Left,
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TextValue {
    Prop(PropId),
    Literal(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct NumberPart {
    pub motion: Motion,
    pub source: Source,
    pub value: ExprRef,
    pub digits: u16,
    pub align: Align,
    pub pad: Pad,
    pub spacing: f32,
    /// 프레임 하나의 칸 수(10, 11, 24).
    pub cells_per_frame: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextPart {
    pub motion: Motion,
    pub font: Option<u16>,
    pub value: TextValue,
    pub align: Align,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Sprite {
        motion: Motion,
        source: Source,
    },
    Number(NumberPart),
    Text(TextPart),
    Bar {
        motion: Motion,
        source: Source,
        value: ExprRef,
        direction: Direction,
    },
    Slider {
        motion: Motion,
        source: Source,
        value: ExprRef,
        direction: Direction,
        range: f32,
    },
    ImageIndex {
        motion: Motion,
        source: Source,
        value: ExprRef,
        cells_per_value: u16,
    },
    ImageSet {
        motion: Motion,
        /// `CompiledSkin::sources`의 범위.
        sources: Span,
        value: ExprRef,
    },
}

/// 컴파일된 스킨 하나(화면 하나).
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledSkin {
    pub screen: Screen,
    pub width: u32,
    pub height: u32,
    pub title: String,
    pub maker: String,
    pub scene: SceneTimes,
    pub images: Vec<ImageDef>,
    pub videos: Vec<PathBuf>,
    pub fonts: Vec<FontDef>,
    pub options: Vec<OptionDef>,
    pub file_options: Vec<FileOptionDef>,
    pub offsets: Vec<OffsetDef>,
    pub custom_timers: Vec<CustomTimer>,
    pub parts: Vec<Part>,

    pub code: Vec<Op>,
    pub keys: Vec<Keyframe>,
    pub tracks: Vec<Track>,
    pub track_keys: Vec<TrackKey>,
    pub physics: Vec<Physics>,
    pub impulses: Vec<Impulse>,
    pub sources: Vec<Source>,
    pub cells: Vec<u16>,
    pub offset_refs: Vec<OffsetId>,
    /// 렌더러가 잡아 둘 물리 상태 수.
    pub physics_count: u16,
}

impl CompiledSkin {
    pub fn expr(&self, expr: ExprRef) -> &[Op] {
        expr.0.get(&self.code)
    }

    pub fn timer_count(&self) -> usize {
        usize::from(crate::names::GAME_TIMER_COUNT) + self.custom_timers.len()
    }

    /// 모든 범위와 번호가 배열 안에 있고 식이 올바른지 본다. 캐시에서 읽은 모델을 쓰기 전에 부른다.
    pub fn validate(&self) -> bool {
        let timer_ok = |id: TimerId| usize::from(id.0) < self.timer_count();
        let expr_ok = |expr: ExprRef| expr.0.fits(&self.code) && expr::validate(self.expr(expr));
        let offset_count = crate::names::SYSTEM_OFFSETS.len() + self.offsets.len();
        let source_ok = |source: &Source| {
            let media_ok = match source.media {
                Media::Image(index) => usize::from(index) < self.images.len(),
                Media::Video(index) => usize::from(index) < self.videos.len(),
            };
            media_ok
                && source.cols > 0
                && source.rows > 0
                && source.cells.fits(&self.cells)
                && timer_ok(source.cycle_timer)
        };
        let motion_ok = |motion: &Motion| {
            timer_ok(motion.timer)
                && motion.keys.len > 0
                && motion.keys.fits(&self.keys)
                && motion.show_when.is_none_or(expr_ok)
                && motion.offsets.fits(&self.offset_refs)
                && motion.tracks.fits(&self.tracks)
                && motion.physics.fits(&self.physics)
        };
        let parts_ok = self.parts.iter().all(|part| match part {
            Part::Sprite { motion, source } => motion_ok(motion) && source_ok(source),
            Part::Number(number) => {
                motion_ok(&number.motion) && source_ok(&number.source) && expr_ok(number.value)
            }
            Part::Text(text) => {
                motion_ok(&text.motion)
                    && text
                        .font
                        .is_none_or(|font| usize::from(font) < self.fonts.len())
                    && match text.value {
                        TextValue::Prop(id) => crate::names::prop_def(id).is_some(),
                        TextValue::Literal(_) => true,
                    }
            }
            Part::Bar {
                motion,
                source,
                value,
                ..
            }
            | Part::Slider {
                motion,
                source,
                value,
                ..
            }
            | Part::ImageIndex {
                motion,
                source,
                value,
                ..
            } => motion_ok(motion) && source_ok(source) && expr_ok(*value),
            Part::ImageSet {
                motion,
                sources,
                value,
            } => {
                motion_ok(motion)
                    && sources.len > 0
                    && sources.fits(&self.sources)
                    && expr_ok(*value)
            }
        });
        let tracks_ok = self.tracks.iter().all(|track| {
            track.keys.len > 0
                && track.keys.fits(&self.track_keys)
                && match track.axis {
                    TrackAxis::Timer(id) => timer_ok(id),
                    TrackAxis::Input(expr) => expr_ok(expr),
                }
        });
        let physics_ok = self.physics.iter().all(|physics| {
            expr_ok(physics.target)
                && physics.slot < self.physics_count
                && match physics.kind {
                    PhysicsKind::Spring { impulses, .. } => impulses.fits(&self.impulses),
                    PhysicsKind::Follow { .. } => true,
                }
        });
        let impulses_ok = self.impulses.iter().all(|impulse| match *impulse {
            Impulse::Kick { timer, .. } | Impulse::Snap { timer } => timer_ok(timer),
        });
        let custom_ok = self.custom_timers.iter().all(|custom| {
            timer_ok(custom.id)
                && match custom.trigger {
                    CustomTrigger::Rising { condition, .. } => expr_ok(condition),
                    CustomTrigger::Change { value } => expr_ok(value),
                }
        });
        parts_ok
            && tracks_ok
            && physics_ok
            && impulses_ok
            && custom_ok
            && self.sources.iter().all(source_ok)
            && self
                .offset_refs
                .iter()
                .all(|id| usize::from(id.0) < offset_count)
    }
}
