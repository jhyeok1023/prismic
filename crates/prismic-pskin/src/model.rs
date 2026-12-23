//! 컴파일된 스킨. 렌더러가 읽는 형태이고, 키프레임·식·트랙 등은 종류별 배열 하나에 모아 `Span`으로 가리킨다.
//! 배열 범위와 식 스택 깊이는 `CompiledSkin::validate`로 검사할 수 있다(캐시에서 읽은 모델용).

use std::path::PathBuf;

use crate::ease::Ease;
use crate::expr::{self, Op};
use crate::names::{PropId, TimerId};
use crate::spring::Spring;
use crate::tween::Tween;

/// 컴파일된 스킨 형식 버전. 모델이나 이름표(`names`)를 바꾸면 올린다.
pub const FORMAT_VERSION: u32 = 5;

/// 겹친 `clip`의 최대 깊이. `prismic-gpu`의 `sprite.frag`가 이만큼만 거슬러 올라간다.
pub const MAX_CLIP_DEPTH: usize = 4;
pub const MAX_GROUP_DEPTH: usize = 16;
/// 스킨 하나의 `clip` 수와 `rect` 수. 렌더러가 GPU 버퍼를 이 크기로 미리 잡는다.
pub const MAX_CLIP_GROUPS: usize = 256;
pub const MAX_RECT_PARTS: usize = 1024;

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
    ShearX,
    ShearY,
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
    pub shear_x: f32,
    pub shear_y: f32,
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
            shear_x: 0.0,
            shear_y: 0.0,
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
    Tween(Tween),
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
    /// `timer`가 켜지거나 다시 켜질 때 `condition`이 참이면 켠다.
    Event {
        /// 게임 타이머이거나 이 타이머보다 먼저 선언한 사용자 타이머다.
        timer: TimerId,
        condition: Option<ExprRef>,
        /// 사건이 났는데 `condition`이 거짓이면 끈다.
        off_when_false: bool,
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

/// 숫자 그림 하나(값은 부품마다 다르다).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Digits {
    pub source: Source,
    pub digits: u16,
    pub align: Align,
    pub pad: Pad,
    pub spacing: f32,
    /// 프레임 하나의 칸 수(10, 11, 24).
    pub cells_per_frame: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NumberPart {
    pub motion: Motion,
    pub value: ExprRef,
    pub digits: Digits,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextPart {
    pub motion: Motion,
    pub font: Option<u16>,
    pub value: TextValue,
    pub align: Align,
}

/// 그림 없이 그리는 사각형. 색은 알파를 곱하지 않은 RGBA(0~1)다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectPart {
    pub motion: Motion,
    pub fill: [f32; 4],
    /// 그라데이션 끝 색. 단색이면 `fill`과 같다.
    pub fill_to: [f32; 4],
    /// 0도가 오른쪽, 90도가 아래쪽이다.
    pub fill_angle_deg: f32,
    pub radius: f32,
    pub border_width: f32,
    pub border_color: [f32; 4],
    pub shadow: Option<RectShadow>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectShadow {
    pub color: [f32; 4],
    pub size: f32,
    pub offset: [f32; 2],
}

/// 자식에 변형·색·알파·표시 조건을 물려주는 묶음. 자식 좌표는 `motion` 사각형의 왼쪽 위 기준이다.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupPart {
    pub motion: Motion,
    /// 있으면 `motion` 사각형 밖을 자른다. 값은 모서리 반지름(px)이다.
    pub clip_radius: Option<f32>,
    pub children: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Group(GroupPart),
    Rect(RectPart),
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
    /// 노트 레이어 자리. 스킨에 하나뿐이다.
    Notes(Box<NotesPart>),
    JudgeLine(SpritePart),
    /// 스킨에 하나뿐이다.
    NowJudge(Box<NowJudgePart>),
    Gauge(GaugePart),
    /// BGA 영역. 그림은 앱이 준다.
    Bga(Motion),
    HiddenCover(HiddenCoverPart),
    TimingChart(TimingChartPart),
    GaugeChart(GaugeChartPart),
    NoteChart(NoteChartPart),
    BpmChart(BpmChartPart),
    /// 곡 바 레이어 자리. 스킨에 하나뿐이다.
    BarList(Box<BarListPart>),
}

/// 스크래치 1 + 건반 7. 인덱스는 `names::LANES` 순서다.
pub const LANE_COUNT: usize = 8;
/// 판정 종류 수. 인덱스는 `EnumKind::Judgment` 순서다.
pub const JUDGMENT_COUNT: usize = 6;

/// 그림 하나와 그 움직임.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpritePart {
    pub motion: Motion,
    pub source: Source,
}

/// `notes` 레인 하나. 좌표는 px다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lane {
    pub x: f32,
    pub w: f32,
    /// 노트 아래 변이 닿는 y.
    pub judge_y: f32,
    pub note_h: f32,
    /// 판정선에서 레인 위끝까지. `None`이면 스킨 맨 위(y = 0)까지다.
    pub length: Option<f32>,
    pub note: Option<Source>,
    pub ln_start: Option<Source>,
    pub ln_end: Option<Source>,
    pub ln_body: Option<Source>,
    pub ln_body_active: Option<Source>,
    pub mine: Option<Source>,
}

impl Lane {
    pub fn length_px(&self) -> f32 {
        self.length.unwrap_or(self.judge_y)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NotesPart {
    pub lanes: [Option<Lane>; LANE_COUNT],
    /// `CompiledSkin::offset_refs`의 범위. 모든 레인의 노트 위치·크기에 더한다.
    pub offsets: Span,
    /// 판정선 위치에 놓인 선 하나. 선마다 판정선까지 남은 거리만큼 위로 옮겨 그린다.
    pub bar_line: Option<SpritePart>,
    pub bpm_line: Option<SpritePart>,
    pub stop_line: Option<SpritePart>,
}

/// 콤보 숫자. `motion`의 좌표는 판정 문자 기준이다(docs/skin-format.md 10.2절).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComboPart {
    pub motion: Motion,
    pub digits: Digits,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NowJudgePart {
    pub judges: [Option<SpritePart>; JUDGMENT_COUNT],
    pub combos: [Option<ComboPart>; JUDGMENT_COUNT],
    pub shift_by_combo: bool,
    /// 판정 문자에 더한다. 콤보는 판정 문자 위치를 따라가므로 다시 더하지 않는다.
    pub offsets: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugeAnimation {
    Random,
    Increase,
    Decrease,
    Flicker,
}

/// 그루브 게이지. `motion`의 크기는 칸 하나다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugePart {
    pub motion: Motion,
    pub source: Source,
    pub cells: u16,
    /// 칸 사이 간격(px).
    pub step: [f32; 2],
    /// 칸 배치가 `#SRC_GROOVEGAUGE_EX`와 같다.
    pub ex: bool,
    pub animation: GaugeAnimation,
    pub anim_range: u16,
    pub anim_cycle_ms: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HiddenCoverPart {
    pub motion: Motion,
    pub source: Source,
    /// 이 y보다 아래는 그리지 않는다.
    pub disappear_line_y: Option<f32>,
    pub line_follows_lift: bool,
    /// HIDDEN+ 높이만큼 더 올린다(`false`면 LIFT만).
    pub follows_hidden_cover: bool,
}

/// `TimingChartPart::colors` 순서.
pub const TIMING_COLOR_CENTER: usize = 0;
pub const TIMING_COLOR_LINE: usize = 1;
/// PGREAT, GREAT, GOOD, BAD, POOR 띠 색의 첫 칸.
pub const TIMING_COLOR_PGREAT: usize = 2;
pub const TIMING_COLOR_COUNT: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingChartPart {
    pub motion: Motion,
    pub judge_width_ms: i32,
    pub line_width: f32,
    pub colors: [[f32; 4]; TIMING_COLOR_COUNT],
    pub decay: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeChartPart {
    pub motion: Motion,
    pub delay_ms: i32,
    pub line_width: f32,
    pub background: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteChartKind {
    Notes,
    Judge,
    EarlyLate,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteChartPart {
    pub motion: Motion,
    pub kind: NoteChartKind,
    pub delay_ms: i32,
    pub background: bool,
    pub order_reverse: bool,
    pub no_gap: bool,
    pub no_gap_x: bool,
}

/// `BpmChartPart::colors` 순서.
pub const BPM_CHART_COLOR_MAIN: usize = 0;
pub const BPM_CHART_COLOR_MIN: usize = 1;
pub const BPM_CHART_COLOR_MAX: usize = 2;
pub const BPM_CHART_COLOR_OTHER: usize = 3;
pub const BPM_CHART_COLOR_STOP: usize = 4;
pub const BPM_CHART_COLOR_TRANSITION: usize = 5;
pub const BPM_CHART_COLOR_COUNT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BpmChartPart {
    pub motion: Motion,
    pub delay_ms: i32,
    pub line_width: f32,
    pub colors: [[f32; 4]; BPM_CHART_COLOR_COUNT],
}

/// 곡 바 칸 수(beatoraja `SkinBar`).
pub const BAR_SLOT_COUNT: usize = 60;
/// `BarListPart::bodies` 순서.
pub const BAR_BODY_KINDS: [&str; 2] = ["song", "folder"];
/// `BarListPart::titles` 순서.
pub const BAR_TITLE_KINDS: [&str; 3] = ["song", "folder", "normal"];
/// `BarListPart::labels` 순서. CN 라벨이 없으면 LN 라벨을 쓴다.
pub const BAR_LABEL_KINDS: [&str; 4] = ["ln", "cn", "mine", "random"];
pub const BAR_LEVEL_KIND_COUNT: usize = 6;
pub const BAR_LAMP_KIND_COUNT: usize = 4;
/// 스코어 랭크 분포 칸 수(점수율 27등분, beatoraja `DirectoryBar.ranks`).
pub const BAR_RANK_KIND_COUNT: usize = 28;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BarScroll {
    Classic,
    Spring(Spring),
}

impl BarScroll {
    pub const DEFAULT_SPRING_DURATION_MS: f32 = 300.0;
    pub const DEFAULT_SPRING_BOUNCE: f32 = 0.0;

    /// 값을 적지 않은 `scroll="spring"`.
    pub fn default_spring() -> Self {
        Self::Spring(Spring::new(
            Self::DEFAULT_SPRING_DURATION_MS / 1000.0,
            Self::DEFAULT_SPRING_BOUNCE,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BarSlot {
    /// 선택한 칸(`BarListPart::center`)에서만 쓴다.
    pub on: Option<Motion>,
    pub off: Option<Motion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarGraphKind {
    /// 프레임 하나가 `BAR_LAMP_KIND_COUNT`칸.
    Lamp,
    /// 프레임 하나가 `BAR_RANK_KIND_COUNT`칸.
    Rank,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarGraphPart {
    pub motion: Motion,
    pub source: Source,
    pub kind: BarGraphKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarLevelPart {
    pub motion: Motion,
    pub digits: Digits,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarTitlePart {
    pub motion: Motion,
    pub font: Option<u16>,
    pub align: Align,
}

/// 곡 바 레이어. 바 부품의 좌표는 그 칸 본문의 왼쪽 위 기준이다.
#[derive(Debug, Clone, PartialEq)]
pub struct BarListPart {
    pub center: u16,
    pub scroll: BarScroll,
    pub bodies: [Option<Source>; BAR_BODY_KINDS.len()],
    pub slots: [BarSlot; BAR_SLOT_COUNT],
    pub titles: [Option<BarTitlePart>; BAR_TITLE_KINDS.len()],
    /// `EnumKind::Difficulty` 순서.
    pub levels: [Option<BarLevelPart>; BAR_LEVEL_KIND_COUNT],
    /// `EnumKind::BarLamp` 순서.
    pub lamps: [Option<SpritePart>; BAR_LAMP_KIND_COUNT],
    /// `lamps`가 없는 램프에 쓴다.
    pub player_lamps: [Option<SpritePart>; BAR_LAMP_KIND_COUNT],
    pub labels: [Option<SpritePart>; BAR_LABEL_KINDS.len()],
    pub graph: Option<BarGraphPart>,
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

    /// 그룹 안까지 모든 부품을 문서 순서로 훑는다. 그룹은 자식보다 먼저 나온다.
    /// 할당하므로 매 프레임 부르지 않는다.
    pub fn walk_parts(&self) -> impl Iterator<Item = &Part> {
        let mut pending: Vec<&Part> = self.parts.iter().rev().collect();
        std::iter::from_fn(move || {
            let part = pending.pop()?;
            if let Part::Group(group) = part {
                pending.extend(group.children.iter().rev());
            }
            Some(part)
        })
    }

    /// LIFT·SUD+ 오프셋의 기준이 되는 레인 길이. 레인이 없는 스킨이면 `None`이다.
    pub fn lane_length_px(&self) -> Option<f32> {
        self.walk_parts().find_map(|part| match part {
            Part::Notes(notes) => notes.lanes.iter().flatten().next().map(Lane::length_px),
            _ => None,
        })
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
        let sprite_ok =
            |sprite: &SpritePart| motion_ok(&sprite.motion) && source_ok(&sprite.source);
        let parts_ok =
            self.walk_parts().all(|part| match part {
                Part::Group(group) => motion_ok(&group.motion),
                Part::Rect(rect) => motion_ok(&rect.motion),
                Part::Sprite { motion, source } => motion_ok(motion) && source_ok(source),
                Part::Number(number) => {
                    motion_ok(&number.motion)
                        && source_ok(&number.digits.source)
                        && expr_ok(number.value)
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
                Part::Notes(notes) => {
                    notes.offsets.fits(&self.offset_refs)
                        && notes.lanes.iter().flatten().all(|lane| {
                            [
                                lane.note,
                                lane.ln_start,
                                lane.ln_end,
                                lane.ln_body,
                                lane.ln_body_active,
                                lane.mine,
                            ]
                            .iter()
                            .flatten()
                            .all(source_ok)
                        })
                        && [notes.bar_line, notes.bpm_line, notes.stop_line]
                            .iter()
                            .flatten()
                            .all(sprite_ok)
                }
                Part::JudgeLine(sprite) => sprite_ok(sprite),
                Part::NowJudge(now) => {
                    now.offsets.fits(&self.offset_refs)
                        && now.judges.iter().flatten().all(sprite_ok)
                        && now.combos.iter().flatten().all(|combo| {
                            motion_ok(&combo.motion) && source_ok(&combo.digits.source)
                        })
                }
                Part::Gauge(gauge) => {
                    motion_ok(&gauge.motion) && source_ok(&gauge.source) && gauge.cells > 0
                }
                Part::Bga(motion) => motion_ok(motion),
                Part::HiddenCover(cover) => motion_ok(&cover.motion) && source_ok(&cover.source),
                Part::TimingChart(TimingChartPart { motion, .. })
                | Part::GaugeChart(GaugeChartPart { motion, .. })
                | Part::NoteChart(NoteChartPart { motion, .. })
                | Part::BpmChart(BpmChartPart { motion, .. }) => motion_ok(motion),
                Part::BarList(bars) => {
                    usize::from(bars.center) < BAR_SLOT_COUNT
                        && bars.bodies.iter().flatten().all(source_ok)
                        && bars
                            .slots
                            .iter()
                            .flat_map(|slot| [slot.on, slot.off])
                            .flatten()
                            .all(|motion| motion_ok(&motion))
                        && bars.titles.iter().flatten().all(|title| {
                            motion_ok(&title.motion)
                                && title
                                    .font
                                    .is_none_or(|font| usize::from(font) < self.fonts.len())
                        })
                        && bars.levels.iter().flatten().all(|level| {
                            motion_ok(&level.motion) && source_ok(&level.digits.source)
                        })
                        && bars
                            .lamps
                            .iter()
                            .chain(&bars.player_lamps)
                            .chain(&bars.labels)
                            .flatten()
                            .all(sprite_ok)
                        && bars.graph.is_none_or(|graph| {
                            motion_ok(&graph.motion) && source_ok(&graph.source)
                        })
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
                    PhysicsKind::Tween(tween) => tween.duration_sec > 0.0,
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
                    CustomTrigger::Event {
                        timer, condition, ..
                    } => timer < custom.id && condition.is_none_or(expr_ok),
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
