//! LR2 곡 선택 스킨(`#INFORMATION` 5). 커맨드 해석은 beatoraja `LR2SelectSkinLoader`와
//! `LR2SkinCSVLoader`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SelectSkinLoader.java
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinCSVLoader.java

use std::collections::BTreeSet;

use crate::assembler::{
    ImageTable, SYSTEM_IMAGE_BASE, SkinVideo, SystemImages, Unsupported, append_fonts,
    chart_destination, chart_element, finalize_draw_ops, load_font, parse_bar_graph,
    parse_bpm_chart, parse_image_index, parse_note_chart, parse_number, parse_slider, parse_text,
};
use crate::condition::OpTable;
use crate::csv::Line;
use crate::element::{
    Destination, Element, Source, StretchType, parse_destination, set_offset_ids,
};
use crate::header::{OffsetTable, SkinHeader};
use crate::image::SkinImage;
use crate::lr2font::Lr2Font;
use crate::path::PathResolver;
use crate::play::{NumberAlign, SceneTimes, Slider};

/// beatoraja `SkinBar`의 칸 수들.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/SkinBar.java
pub const BAR_SLOT_COUNT: usize = 60;
pub const BAR_BODY_KIND_COUNT: usize = 10;
pub const BAR_TITLE_KIND_COUNT: usize = 11;
pub const BAR_LEVEL_KIND_COUNT: usize = 7;
pub const BAR_LAMP_KIND_COUNT: usize = 11;
pub const BAR_LABEL_KIND_COUNT: usize = 5;

/// 바 본문 종류(`#SRC_BAR_BODY` 1번 열). beatoraja `BarRenderer`가 고르는 번호다.
pub const BAR_BODY_SONG: usize = 0;
pub const BAR_BODY_FOLDER: usize = 1;
/// 바 제목 종류(`#SRC_BAR_TITLE` 1번 열).
pub const BAR_TITLE_NORMAL: usize = 0;
pub const BAR_TITLE_SONG: usize = 2;
pub const BAR_TITLE_FOLDER: usize = 4;
/// LR2 클리어 램프 번호(`#SRC_BAR_LAMP` 1번 열)의 NO PLAY.
pub const BAR_LAMP_NO_PLAY: usize = 0;
/// `#SRC_BAR_GRAPH` 1번 열. 0은 램프 분포, 1은 DJ LEVEL(스코어 랭크) 분포다.
const BAR_GRAPH_KIND_LAMP: i32 = 0;
const BAR_GRAPH_KIND_RANK: i32 = 1;
/// `#SRC_IMAGESET`에서 `#IMAGESET` 인덱스가 시작하는 열.
const IMAGE_SET_FIRST_INDEX_COLUMN: usize = 5;
/// 스코어 랭크 분포 칸 수. beatoraja `DirectoryBar.ranks`처럼 점수율을 27등분한 0~27이다.
pub const BAR_RANK_KIND_COUNT: usize = 28;

/// 폴더 바 분포 막대가 보여 주는 값.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BarGraphKind {
    #[default]
    Lamp,
    Rank,
}

impl BarGraphKind {
    /// SRC 한 묶음(애니메이션 한 프레임)의 칸 수.
    pub fn cell_count(self) -> usize {
        match self {
            Self::Lamp => BAR_LAMP_KIND_COUNT,
            Self::Rank => BAR_RANK_KIND_COUNT,
        }
    }
}

/// 곡마다 바뀌는 LR2 시스템 이미지(`SkinProperty.IMAGE_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SystemImage {
    StageFile,
    BackBmp,
    Banner,
}

/// 곡마다 바뀌는 이미지가 들어갈 자리. 크기와 픽셀은 스킨 밖에서 정한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemImageSlot {
    /// `Source::image`가 가리키는 번호. 그 자리의 `images` 값은 `None`이다.
    pub image: usize,
    pub kind: SystemImage,
}

/// DST 키프레임과 그리기 조건만 있는 오브젝트(그림은 그릴 때 정해진다).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Track {
    pub keyframes: Vec<Destination>,
    /// `Element::draw_ops`와 같다.
    pub draw_ops: Vec<i32>,
    /// `Element::draw_table`과 같다.
    pub draw_table: Option<crate::element::DrawTable>,
    /// `Element::offset_ids`와 같다.
    pub offset_ids: Vec<i32>,
}

/// 앞자리 빈칸을 어떻게 채울지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberPadding {
    Blank,
    Zero,
    /// 10번 칸(숫자 다음 칸) 그림으로 채운다.
    FillerCell,
}

/// `#SRC_NUMBER`/`#SRC_BAR_LEVEL` 숫자. 해석은 beatoraja `SkinNumber`와 같다.
/// SRC 칸은 프레임마다 10칸(0~9), 11칸(0~9와 빈칸 그림), 24칸(양수 12칸 + 음수 12칸)이다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinNumber.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberElement {
    pub element: Element,
    /// 숫자 값 번호(beatoraja `SkinProperty.NUMBER_*`). 바 레벨은 0이다.
    pub value_id: i32,
    pub align: NumberAlign,
    /// 칸 수. 부호 있는 숫자는 부호 칸을 포함한다.
    pub digits: u32,
    pub padding: NumberPadding,
    /// 24칸 SRC면 참. 11번 칸이 부호(또는 앞 빈칸) 그림이고 12번 칸부터 음수 그림이다.
    pub signed: bool,
    pub cells_per_frame: u32,
    /// 칸 사이 간격(px).
    pub space_px: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    /// DST x가 글자 왼쪽 끝.
    Left,
    /// DST x가 글자 가운데.
    Center,
    /// DST x가 글자 오른쪽 끝.
    Right,
}

/// `#SRC_TEXT`/`#SRC_BAR_TITLE` 글자.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextElement {
    /// `SelectSkin::fonts` 인덱스. `None`이거나 그 폰트가 없으면 시스템 폰트로 그린다.
    pub font: Option<usize>,
    /// 문자열 번호(beatoraja `SkinProperty.STRING_*`). 바 제목은 0이다.
    pub text_id: i32,
    pub align: TextAlign,
    pub track: Track,
}

/// 막대가 자라는 방향(`#SRC_BARGRAPH` 12번 열 muki).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarGraphDirection {
    /// DST 왼쪽 끝에서 오른쪽으로.
    Right,
    /// DST 위쪽 끝에서 아래쪽으로.
    Down,
}

/// `#SRC_BARGRAPH` 막대. 값(0~1)만큼 SRC와 DST를 잘라 그린다. 해석은 beatoraja `SkinGraph`와 같다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinGraph.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarGraph {
    pub element: Element,
    /// 값 번호(beatoraja `SkinProperty.RATE_*`). LR2 종류 번호에 100을 더한 값이다.
    pub value_id: i32,
    pub direction: BarGraphDirection,
}

/// `#SRC_GAUGECHART_1P` 게이지 변화 그래프. SRC 이미지는 쓰지 않고 흰 1x1(`element.source`)을 칠해 그린다.
/// DST 키프레임의 크기는 그래프 크기로 바꿔 두었다. 해석은 beatoraja `LR2ResultSkinLoader`와 같다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2ResultSkinLoader.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GaugeChart {
    pub element: Element,
    pub line_width_px: i32,
    /// 그래프가 왼쪽부터 다 드러나기까지 걸리는 시간. 0 이하면 바로 다 보인다.
    pub delay_ms: i32,
}

/// 노트 분포 그래프가 무엇을 세는지(`#SRC_NOTECHART_1P` 1번 열).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteChartKind {
    /// 노트 종류(일반·CN·지뢰, 스크래치·건반).
    Notes,
    Judge,
    EarlyLate,
}

/// `#SRC_NOTECHART_1P` 노트 분포 그래프. 해석은 beatoraja `SkinNoteDistributionGraph`와 같다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinNoteDistributionGraph.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteChart {
    /// `GaugeChart::element`와 같다.
    pub element: Element,
    pub kind: NoteChartKind,
    /// `GaugeChart::delay_ms`와 같다.
    pub delay_ms: i32,
    /// 참이면 배경(어두운 바탕, 띠, 눈금)을 그리지 않는다.
    pub background_off: bool,
    /// 참이면 마지막 분류를 맨 아래에 쌓는다.
    pub order_reverse: bool,
    /// 참이면 칸 사이 세로 간격이 없다.
    pub no_gap: bool,
    /// 참이면 칸 사이 가로 간격이 없다.
    pub no_gap_x: bool,
}

/// `#SRC_BPMCHART` BPM 변화 그래프. 해석은 beatoraja `LR2SelectSkinLoader`·`SkinBPMGraph`와 같다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinBPMGraph.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BpmChart {
    /// `GaugeChart::element`와 같다.
    pub element: Element,
    /// `GaugeChart::delay_ms`와 같다.
    pub delay_ms: i32,
    pub line_width_px: i32,
    /// 선 색(RGB). 순서는 `BPM_CHART_COLOR_*`다.
    pub colors: [[u8; 3]; BPM_CHART_COLOR_COUNT],
}

/// `BpmChart::colors` 순서. `#SRC_BPMCHART` 5~10번 열 순서와 같다.
pub const BPM_CHART_COLOR_MAIN: usize = 0;
pub const BPM_CHART_COLOR_MIN: usize = 1;
pub const BPM_CHART_COLOR_MAX: usize = 2;
pub const BPM_CHART_COLOR_OTHER: usize = 3;
pub const BPM_CHART_COLOR_STOP: usize = 4;
pub const BPM_CHART_COLOR_TRANSITION: usize = 5;
pub const BPM_CHART_COLOR_COUNT: usize = 6;
/// `#SRC_BUTTON`. 마우스 입력이 없으므로 값(`value_id`)에 맞는 칸을 고르는 그림으로만 쓴다.
/// 해석은 beatoraja `LR2SkinCSVLoader`의 `#SRC_BUTTON`과 같다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageIndex {
    pub element: Element,
    /// 값 번호(beatoraja `SkinProperty`의 숫자 번호).
    pub value_id: i32,
    /// 값 하나가 차지하는 칸 수. 그 칸들을 `cycle_ms` 동안 돈다.
    pub cells_per_value: u32,
}

/// `#SRC_IMAGESET`. 값(`value_id`)으로 `#IMAGESET` 소스 하나를 고르는 그림이다. 값이 음수거나 없으면 그리지 않고,
/// `sources` 수 이상이면 첫 소스를 쓴다. 모든 소스의 `cycle_ms`·`timer`는 `#SRC_IMAGESET` 줄 값이다.
/// `element.source`는 `sources[0]`이고 DST 키프레임은 `element`에 붙는다.
/// 해석은 beatoraja `LR2SkinCSVLoader`의 `#SRC_IMAGESET`과 `SkinSourceImage.getImageIndex`를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinCSVLoader.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageSet {
    pub element: Element,
    /// 비어 있지 않다.
    pub sources: Vec<Source>,
    pub value_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectObject {
    Image(Element),
    Number(NumberElement),
    BarGraph(BarGraph),
    Text(TextElement),
    GaugeChart(GaugeChart),
    NoteChart(NoteChart),
    ImageIndex(ImageIndex),
    ImageSet(ImageSet),
    BpmChart(BpmChart),
    Slider(Slider),
    /// 곡 바 레이어 자리. 첫 `#DST_BAR_BODY_*` 자리에 하나만 생긴다.
    Bars,
}

/// 바 한 칸 자리. 선택한 곡이 있는 칸(`BarSkin::center_slot`)만 `on`을 쓴다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BarSlot {
    pub on: Option<Track>,
    pub off: Option<Track>,
}

/// 곡 바. 부품(제목, 레벨, 램프, 라벨)의 DST 좌표는 그 칸 본문의 왼쪽 위 기준이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarSkin {
    pub center_slot: usize,
    /// 본문 종류별 SRC. DST는 칸(`slots`)에서 온다.
    pub bodies: [Option<Source>; BAR_BODY_KIND_COUNT],
    /// 길이는 `BAR_SLOT_COUNT`다.
    pub slots: Vec<BarSlot>,
    pub titles: [Option<TextElement>; BAR_TITLE_KIND_COUNT],
    /// 난이도 번호별 레벨 숫자(0 = 난이도 없음, 1 = BEGINNER … 5 = INSANE).
    pub levels: [Option<NumberElement>; BAR_LEVEL_KIND_COUNT],
    /// LR2 램프 번호별 그림.
    pub lamps: [Option<Element>; BAR_LAMP_KIND_COUNT],
    /// `#SRC_BAR_MY_LAMP`. 라이벌이 없으므로 `lamps`가 없는 번호에만 쓴다.
    pub player_lamps: [Option<Element>; BAR_LAMP_KIND_COUNT],
    pub labels: [Option<Element>; BAR_LABEL_KIND_COUNT],
    /// 폴더 바의 분포 막대(`#SRC_BAR_GRAPH`). SRC 칸은 `graph_kind.cell_count()`개씩 한 묶음이고,
    /// 묶음 안 j번째 칸이 램프 번호(또는 랭크 칸) j의 그림, 묶음 순서가 애니메이션 프레임이다.
    pub graph: Option<Element>,
    pub graph_kind: BarGraphKind,
}

impl Default for BarSkin {
    fn default() -> Self {
        Self {
            center_slot: 0,
            bodies: Default::default(),
            slots: vec![BarSlot::default(); BAR_SLOT_COUNT],
            titles: Default::default(),
            levels: Default::default(),
            lamps: Default::default(),
            player_lamps: Default::default(),
            labels: Default::default(),
            graph: None,
            graph_kind: BarGraphKind::Lamp,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectSkin {
    pub header: SkinHeader,
    pub scene_times: SceneTimes,
    /// `Source::image`와 `Glyph::image`가 가리키는 이미지. `#IMAGE` 순서 뒤에 고정 시스템 이미지,
    /// 곡별 시스템 이미지 자리, 폰트 텍스처가 붙는다. 동영상과 곡별 이미지 자리는 `None`이다.
    pub images: Vec<Option<SkinImage>>,
    pub videos: Vec<SkinVideo>,
    pub system_images: Vec<SystemImageSlot>,
    /// `#LR2FONT` 순서. 읽지 못한 폰트는 `None`이다.
    pub fonts: Vec<Option<Lr2Font>>,
    pub objects: Vec<SelectObject>,
    pub bar: BarSkin,
    /// `#CUSTOMOFFSET` 사용자 값.
    pub offsets: OffsetTable,
}

/// 곡 선택 화면은 고른 곡에 따라 스테이지파일·배경·배너를 모두 바꿔 그린다.
const SELECT_SYSTEM_IMAGES: [SystemImage; 3] = [
    SystemImage::StageFile,
    SystemImage::BackBmp,
    SystemImage::Banner,
];

struct Assembler<'a> {
    resolver: &'a PathResolver<'a>,
    images: ImageTable,
    /// `#IMAGESET` 줄의 소스. `#SRC_IMAGESET`이 인덱스로 가리킨다.
    image_sets: Vec<Source>,
    system_images: SystemImages,
    fonts: Vec<Option<crate::lr2font::LoadedFont>>,
    objects: Vec<SelectObject>,
    /// DST_IMAGE·DST_NUMBER·DST_TEXT가 붙을 `objects` 인덱스.
    current: Option<usize>,
    bar: BarSkin,
    scene_times: SceneTimes,
    stretch: StretchType,
    unsupported: Unsupported,
}

pub(crate) fn assemble(
    header: SkinHeader,
    lines: &[Line],
    resolver: &PathResolver<'_>,
    ops: &mut OpTable,
    offsets: OffsetTable,
) -> SelectSkin {
    let mut assembler = Assembler {
        resolver,
        images: ImageTable::new(true),
        image_sets: Vec::new(),
        system_images: SystemImages::default(),
        fonts: Vec::new(),
        objects: Vec::new(),
        current: None,
        bar: BarSkin::default(),
        scene_times: SceneTimes::default(),
        stretch: StretchType::default(),
        unsupported: Unsupported::default(),
    };
    for line in lines {
        assembler.process(line);
    }
    assembler.unsupported.report();
    assembler.finish(header, ops, offsets)
}

/// 곡 선택 화면에서는 커스텀 옵션이 아닌 op가 모두 선택한 곡에 따라 바뀐다.
fn runtime_op_filter(ops: &OpTable) -> impl Fn(i32) -> bool + use<> {
    let custom: BTreeSet<i32> = ops.custom.keys().copied().collect();
    move |op| !custom.contains(&op.saturating_abs())
}

impl Assembler<'_> {
    fn process(&mut self, line: &Line) {
        match line.command.as_str() {
            "INFORMATION"
            | "RESOLUTION"
            | "CUSTOMOPTION"
            | "CUSTOMOPTION_ADDITION_SETTING"
            | "CUSTOMFILE"
            | "CUSTOMOFFSET"
            // beatoraja는 `#FONT`를 읽지 않는다. `#LR2FONT`가 없는 글자는 시스템 폰트로 그린다.
            | "FONT"
            // 마우스로 고를 수 있는 칸 범위. 마우스 입력이 없어 쓰지 않는다.
            | "BAR_AVAILABLE"
            // 라이벌 램프. 라이벌 기능이 없어 그릴 일이 없다.
            | "SRC_BAR_RIVAL_LAMP"
            | "DST_BAR_RIVAL_LAMP"
            // 단위 코스 바의 트로피. 코스 바가 없어 그릴 대상이 없다.
            | "SRC_BAR_TROPHY"
            | "DST_BAR_TROPHY" => {}
            "SRC_BAR_GRAPH" => self.set_bar_graph(line),
            "DST_BAR_GRAPH" => self.add_bar_graph_keyframe(line),
            "STARTINPUT" => self.scene_times.start_input_ms = line.int(1),
            "FADEOUT" => self.scene_times.fade_out_ms = line.int(1),
            "SCENETIME" => self.scene_times.scene_ms = line.int(1),
            "IMAGE" => self.images.push(line, self.resolver),
            "LR2FONT" => self.add_font(line),
            "SRC_IMAGE" => self.add_image(line),
            "SRC_NUMBER" => self.add_number(line),
            "SRC_TEXT" => self.add_text(line),
            "SRC_BARGRAPH" => self.add_bar_graph(line),
            "SRC_GAUGECHART_1P" => self.add_gauge_chart(line),
            // 곡 선택 스킨은 `_1P` 없는 이름을 쓴다. 열 배치는 같다(beatoraja `LR2SelectSkinLoader`).
            "SRC_NOTECHART_1P" | "SRC_NOTECHART" => self.add_note_chart(line),
            "SRC_BPMCHART" => self.add_bpm_chart(line),
            "SRC_SLIDER" => self.add_slider(line, false),
            "SRC_SLIDER_REFNUMBER" => self.add_slider(line, true),
            "SRC_BUTTON" => self.add_image_index(line),
            "IMAGESET" => self.add_image_set_source(line),
            "SRC_IMAGESET" => self.add_image_set(line),
            "STRETCH" => self.stretch = StretchType::from_lr2(line.int(1)),
            "DST_IMAGE" | "DST_NUMBER" | "DST_TEXT" | "DST_BARGRAPH" | "DST_GAUGECHART_1P"
            | "DST_NOTECHART_1P" | "DST_NOTECHART" | "DST_BPMCHART" | "DST_SLIDER"
            | "DST_BUTTON" => self.add_keyframe(line),
            "BAR_CENTER" => {
                self.bar.center_slot = usize::try_from(line.int(1))
                    .ok()
                    .filter(|slot| *slot < BAR_SLOT_COUNT)
                    .unwrap_or(0);
            }
            "SRC_BAR_BODY" => self.set_bar_body(line),
            "DST_BAR_BODY_ON" | "DST_BAR_BODY_OFF" => self.add_bar_slot_keyframe(line),
            "SRC_BAR_TITLE" => self.set_bar_title(line),
            "DST_BAR_TITLE" => {
                self.current = None;
                if let Some(title) = self.bar_index(line, BAR_TITLE_KIND_COUNT).and_then(|kind| {
                    self.bar.titles[kind].as_mut()
                }) {
                    title.track.keyframes.push(parse_destination(line));
                }
            }
            "SRC_BAR_LEVEL" => self.set_bar_level(line),
            "DST_BAR_LEVEL" => {
                self.current = None;
                if let Some(level) = self
                    .bar_index(line, BAR_LEVEL_KIND_COUNT)
                    .and_then(|kind| self.bar.levels[kind].as_mut())
                {
                    level.element.keyframes.push(parse_destination(line));
                }
            }
            "SRC_BAR_LAMP" => self.set_bar_part(line, BarPart::Lamp),
            "DST_BAR_LAMP" => self.add_bar_part_keyframe(line, BarPart::Lamp),
            "SRC_BAR_MY_LAMP" => self.set_bar_part(line, BarPart::PlayerLamp),
            "DST_BAR_MY_LAMP" => self.add_bar_part_keyframe(line, BarPart::PlayerLamp),
            "SRC_BAR_LABEL" => self.set_bar_part(line, BarPart::Label),
            "DST_BAR_LABEL" => self.add_bar_part_keyframe(line, BarPart::Label),
            other => {
                if other.starts_with("SRC_") {
                    self.current = None;
                }
                self.unsupported.mark(&format!("#{other}"));
            }
        }
    }

    fn add_font(&mut self, line: &Line) {
        self.fonts.push(load_font(
            line,
            self.resolver,
            None,
            &self.images.prefetched,
        ));
    }

    fn source(&mut self, line: &Line) -> Option<Source> {
        self.images.source(line, &mut self.unsupported)
    }

    fn push_object(&mut self, object: SelectObject) {
        self.objects.push(object);
        self.current = Some(self.objects.len() - 1);
    }

    fn add_image(&mut self, line: &Line) {
        let gr = line.int(2);
        let source = if gr >= SYSTEM_IMAGE_BASE {
            self.system_source(line)
        } else {
            self.source(line)
        };
        match source {
            Some(source) => self.push_object(SelectObject::Image(Element {
                source,
                ..Element::default()
            })),
            None => self.current = None,
        }
    }

    fn system_source(&mut self, line: &Line) -> Option<Source> {
        self.system_images
            .source(line, &mut self.unsupported, &SELECT_SYSTEM_IMAGES)
    }

    fn number(&mut self, line: &Line) -> Option<NumberElement> {
        let source = self.source(line)?;
        parse_number(line, source, &mut self.unsupported)
    }

    fn add_number(&mut self, line: &Line) {
        match self.number(line) {
            Some(number) => self.push_object(SelectObject::Number(number)),
            None => self.current = None,
        }
    }

    fn add_bar_graph(&mut self, line: &Line) {
        if line.int(2) >= SYSTEM_IMAGE_BASE {
            self.unsupported.mark("#SRC_BARGRAPH with a system image");
            self.current = None;
            return;
        }
        let Some(source) = self.source(line) else {
            self.current = None;
            return;
        };
        self.push_object(SelectObject::BarGraph(parse_bar_graph(line, source)));
    }

    fn add_text(&mut self, line: &Line) {
        let text = parse_text(line, line.int(3));
        self.push_object(SelectObject::Text(text));
    }

    fn add_gauge_chart(&mut self, line: &Line) {
        let element = chart_element(
            self.system_images.white_source(),
            line,
            line.int(11),
            line.int(12),
        );
        self.push_object(SelectObject::GaugeChart(GaugeChart {
            element,
            line_width_px: line.int(6),
            delay_ms: line.int(14) - line.int(13),
        }));
    }

    fn add_note_chart(&mut self, line: &Line) {
        let white = self.system_images.white_source();
        match parse_note_chart(line, white, &mut self.unsupported) {
            Some(chart) => self.push_object(SelectObject::NoteChart(chart)),
            None => self.current = None,
        }
    }

    fn add_bpm_chart(&mut self, line: &Line) {
        let chart = parse_bpm_chart(line, self.system_images.white_source());
        self.push_object(SelectObject::BpmChart(chart));
    }

    fn add_slider(&mut self, line: &Line, references_number: bool) {
        match self.source(line) {
            Some(source) => self.push_object(SelectObject::Slider(parse_slider(
                line,
                source,
                references_number,
            ))),
            None => self.current = None,
        }
    }

    fn add_image_index(&mut self, line: &Line) {
        match self.source(line) {
            Some(source) => {
                self.push_object(SelectObject::ImageIndex(parse_image_index(line, source)))
            }
            None => self.current = None,
        }
    }

    /// 읽지 못한 소스는 목록에 넣지 않는다. beatoraja와 같게 뒤 `#IMAGESET`의 인덱스가 하나씩 당겨진다.
    fn add_image_set_source(&mut self, line: &Line) {
        if let Some(source) = self.source(line) {
            self.image_sets.push(source);
        }
    }

    /// `#SRC_IMAGESET,cycle,timer,value_id,count,index…`.
    fn add_image_set(&mut self, line: &Line) {
        self.current = None;
        // 파일 값으로 사전 할당하면 수십 GB를 잡아 abort한다. 없는 열은 0(첫 `#IMAGESET`)으로 읽혀
        // 끝까지 돌던 옛 동작과 달리, 실제 있는 열까지만 읽는다.
        let present_columns = line
            .fields
            .len()
            .saturating_sub(IMAGE_SET_FIRST_INDEX_COLUMN);
        let count = usize::try_from(line.int(4))
            .unwrap_or(0)
            .min(present_columns);
        let mut sources = Vec::with_capacity(count);
        for column in IMAGE_SET_FIRST_INDEX_COLUMN..IMAGE_SET_FIRST_INDEX_COLUMN + count {
            let Some(&source) = usize::try_from(line.int(column))
                .ok()
                .and_then(|index| self.image_sets.get(index))
            else {
                log::warn!(
                    "{}:{}: #SRC_IMAGESET column {column} is not a defined #IMAGESET; dropping it",
                    line.file.display(),
                    line.line_number,
                );
                return;
            };
            sources.push(Source {
                cycle_ms: line.int(1),
                timer: line.int(2),
                ops: [0; 3],
                ..source
            });
        }
        let Some(&first) = sources.first() else {
            self.unsupported.mark("#SRC_IMAGESET without sources");
            return;
        };
        self.push_object(SelectObject::ImageSet(ImageSet {
            element: Element {
                source: first,
                ..Element::default()
            },
            sources,
            value_id: line.int(3),
        }));
    }

    fn add_keyframe(&mut self, line: &Line) {
        let Some(index) = self.current else {
            return;
        };
        let keyframe = parse_destination(line);
        let stretch = self.stretch;
        let (keyframes, offset_ids) = match (line.command.as_str(), &mut self.objects[index]) {
            ("DST_IMAGE", SelectObject::Image(element)) => {
                // beatoraja도 `#DST_IMAGE`에서만 `#STRETCH`를 붙인다.
                element.stretch = stretch;
                (&mut element.keyframes, &mut element.offset_ids)
            }
            ("DST_IMAGE", SelectObject::ImageSet(ImageSet { element, .. })) => {
                if stretch != StretchType::Stretch {
                    self.unsupported.mark("#STRETCH on #SRC_IMAGESET");
                }
                (&mut element.keyframes, &mut element.offset_ids)
            }
            ("DST_NUMBER", SelectObject::Number(NumberElement { element, .. }))
            | ("DST_BARGRAPH", SelectObject::BarGraph(BarGraph { element, .. }))
            | ("DST_BUTTON", SelectObject::ImageIndex(ImageIndex { element, .. }))
            | ("DST_SLIDER", SelectObject::Slider(Slider { element, .. })) => {
                (&mut element.keyframes, &mut element.offset_ids)
            }
            ("DST_GAUGECHART_1P", SelectObject::GaugeChart(GaugeChart { element, .. }))
            | (
                "DST_NOTECHART_1P" | "DST_NOTECHART",
                SelectObject::NoteChart(NoteChart { element, .. }),
            )
            | ("DST_BPMCHART", SelectObject::BpmChart(BpmChart { element, .. })) => {
                set_offset_ids(&mut element.offset_ids, line, &[]);
                element
                    .keyframes
                    .push(chart_destination(keyframe, &element.keyframes[0]));
                return;
            }
            ("DST_TEXT", SelectObject::Text(text)) => {
                (&mut text.track.keyframes, &mut text.track.offset_ids)
            }
            _ => {
                log::warn!(
                    "{}:{}: #{} does not follow a matching SRC",
                    line.file.display(),
                    line.line_number,
                    line.command
                );
                return;
            }
        };
        set_offset_ids(offset_ids, line, &[]);
        keyframes.push(keyframe);
    }

    fn bar_index(&mut self, line: &Line, count: usize) -> Option<usize> {
        let index = usize::try_from(line.int(1))
            .ok()
            .filter(|index| *index < count);
        if index.is_none() {
            self.unsupported
                .mark(&format!("#{} index outside 0..{count}", line.command));
        }
        index
    }

    fn set_bar_body(&mut self, line: &Line) {
        self.current = None;
        let Some(kind) = self.bar_index(line, BAR_BODY_KIND_COUNT) else {
            return;
        };
        if let Some(source) = self.source(line) {
            self.bar.bodies[kind] = Some(source);
        }
    }

    fn add_bar_slot_keyframe(&mut self, line: &Line) {
        self.current = None;
        let Some(slot) = self.bar_index(line, BAR_SLOT_COUNT) else {
            return;
        };
        if !self.objects.contains(&SelectObject::Bars) {
            self.objects.push(SelectObject::Bars);
        }
        let slot = &mut self.bar.slots[slot];
        let track = if line.command == "DST_BAR_BODY_ON" {
            &mut slot.on
        } else {
            &mut slot.off
        };
        track
            .get_or_insert_with(Track::default)
            .keyframes
            .push(parse_destination(line));
    }

    fn set_bar_title(&mut self, line: &Line) {
        self.current = None;
        if let Some(kind) = self.bar_index(line, BAR_TITLE_KIND_COUNT) {
            self.bar.titles[kind] = Some(parse_text(line, 0));
        }
    }

    fn set_bar_level(&mut self, line: &Line) {
        self.current = None;
        let Some(kind) = self.bar_index(line, BAR_LEVEL_KIND_COUNT) else {
            return;
        };
        if let Some(level) = self.number(line) {
            self.bar.levels[kind] = Some(level);
        }
    }

    fn bar_parts(&mut self, part: BarPart) -> &mut [Option<Element>] {
        match part {
            BarPart::Lamp => &mut self.bar.lamps,
            BarPart::PlayerLamp => &mut self.bar.player_lamps,
            BarPart::Label => &mut self.bar.labels,
        }
    }

    fn set_bar_part(&mut self, line: &Line, part: BarPart) {
        self.current = None;
        let Some(kind) = self.bar_index(line, part.count()) else {
            return;
        };
        if let Some(source) = self.source(line) {
            self.bar_parts(part)[kind] = Some(Element {
                source,
                ..Element::default()
            });
        }
    }

    fn set_bar_graph(&mut self, line: &Line) {
        self.current = None;
        // beatoraja `LR2SelectSkinLoader`처럼 막대는 하나이고 마지막 `#SRC_BAR_GRAPH`가 이긴다.
        let kind = match line.int(1) {
            BAR_GRAPH_KIND_LAMP => BarGraphKind::Lamp,
            BAR_GRAPH_KIND_RANK => BarGraphKind::Rank,
            other => {
                log::warn!(
                    "{}:{}: unknown #SRC_BAR_GRAPH kind {other}",
                    line.file.display(),
                    line.line_number
                );
                return;
            }
        };
        if let Some(source) = self.source(line) {
            self.bar.graph = Some(Element {
                source,
                ..Element::default()
            });
            self.bar.graph_kind = kind;
        }
    }

    /// beatoraja `LR2SelectSkinLoader`의 `DST_BAR_GRAPH`처럼 음수 폭·높이는 반대쪽 변을 기준으로 바꾼다.
    fn add_bar_graph_keyframe(&mut self, line: &Line) {
        self.current = None;
        let Some(graph) = self.bar.graph.as_mut() else {
            return;
        };
        let mut keyframe = parse_destination(line);
        if keyframe.w < 0 {
            keyframe.x += keyframe.w;
            keyframe.w = -keyframe.w;
        }
        if keyframe.h < 0 {
            keyframe.y += keyframe.h;
            keyframe.h = -keyframe.h;
        }
        set_offset_ids(&mut graph.offset_ids, line, &[]);
        graph.keyframes.push(keyframe);
    }

    fn add_bar_part_keyframe(&mut self, line: &Line, part: BarPart) {
        self.current = None;
        let Some(kind) = self.bar_index(line, part.count()) else {
            return;
        };
        if let Some(element) = self.bar_parts(part)[kind].as_mut() {
            element.keyframes.push(parse_destination(line));
        }
    }

    fn finish(mut self, header: SkinHeader, ops: &mut OpTable, offsets: OffsetTable) -> SelectSkin {
        let mut images = std::mem::take(&mut self.images.images);
        let system_map = self.system_images.finish(&mut images);
        let (fonts, _) = append_fonts(self.fonts, &mut images);

        let is_runtime = runtime_op_filter(ops);
        let finalize_element = |mut element: Element, ops: &mut OpTable| {
            element.draw_ops = finalize_draw_ops(&element.keyframes, ops, &is_runtime)?;
            system_map.resolve(element)
        };
        // 첫 키프레임은 SRC가 넣은 그래프 크기 자리다.
        let finalize_chart = |mut element: Element, ops: &mut OpTable| {
            element.keyframes.remove(0);
            finalize_element(element, ops)
        };
        let finalize_track = |mut track: Track, ops: &mut OpTable| {
            track.draw_ops = finalize_draw_ops(&track.keyframes, ops, &is_runtime)?;
            Some(track)
        };
        let finalize_number = |mut number: NumberElement, ops: &mut OpTable| {
            number.element = finalize_element(number.element, ops)?;
            Some(number)
        };
        let finalize_text = |mut text: TextElement, ops: &mut OpTable| {
            text.track = finalize_track(text.track, ops)?;
            Some(text)
        };

        let objects = self
            .objects
            .into_iter()
            .filter_map(|object| match object {
                SelectObject::Image(element) => {
                    finalize_element(element, ops).map(SelectObject::Image)
                }
                SelectObject::Number(number) => {
                    finalize_number(number, ops).map(SelectObject::Number)
                }
                SelectObject::BarGraph(mut graph) => {
                    graph.element = finalize_element(graph.element, ops)?;
                    Some(SelectObject::BarGraph(graph))
                }
                SelectObject::Text(text) => finalize_text(text, ops).map(SelectObject::Text),
                SelectObject::GaugeChart(mut chart) => {
                    chart.element = finalize_chart(chart.element, ops)?;
                    Some(SelectObject::GaugeChart(chart))
                }
                SelectObject::NoteChart(mut chart) => {
                    chart.element = finalize_chart(chart.element, ops)?;
                    Some(SelectObject::NoteChart(chart))
                }
                SelectObject::ImageIndex(mut index) => {
                    index.element = finalize_element(index.element, ops)?;
                    Some(SelectObject::ImageIndex(index))
                }
                SelectObject::ImageSet(mut set) => {
                    set.element = finalize_element(set.element, ops)?;
                    Some(SelectObject::ImageSet(set))
                }
                SelectObject::BpmChart(mut chart) => {
                    chart.element = finalize_chart(chart.element, ops)?;
                    Some(SelectObject::BpmChart(chart))
                }
                SelectObject::Slider(mut slider) => {
                    slider.element = finalize_element(slider.element, ops)?;
                    Some(SelectObject::Slider(slider))
                }
                SelectObject::Bars => Some(SelectObject::Bars),
            })
            .collect();
        let mut bar = self.bar;
        for slot in &mut bar.slots {
            slot.on = slot.on.take().and_then(|track| finalize_track(track, ops));
            slot.off = slot.off.take().and_then(|track| finalize_track(track, ops));
        }
        for title in &mut bar.titles {
            *title = title.take().and_then(|text| finalize_text(text, ops));
        }
        for level in &mut bar.levels {
            *level = level.take().and_then(|number| finalize_number(number, ops));
        }
        for part in bar
            .lamps
            .iter_mut()
            .chain(bar.player_lamps.iter_mut())
            .chain(bar.labels.iter_mut())
        {
            *part = part
                .take()
                .and_then(|element| finalize_element(element, ops));
        }
        bar.graph = bar
            .graph
            .take()
            .and_then(|element| finalize_element(element, ops));

        SelectSkin {
            header,
            scene_times: self.scene_times,
            images,
            videos: self.images.videos,
            system_images: system_map.slots,
            fonts,
            objects,
            bar,
            offsets,
        }
    }
}

#[derive(Clone, Copy)]
enum BarPart {
    Lamp,
    PlayerLamp,
    Label,
}

impl BarPart {
    fn count(self) -> usize {
        match self {
            Self::Lamp | Self::PlayerLamp => BAR_LAMP_KIND_COUNT,
            Self::Label => BAR_LABEL_KIND_COUNT,
        }
    }
}
