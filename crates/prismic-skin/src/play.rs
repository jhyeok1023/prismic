use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::PlaySkinLoad;
use crate::assembler::{
    ImageTable, SYSTEM_IMAGE_BASE, SystemImageMap, SystemImages, Unsupported, append_fonts,
    chart_destination, chart_element, finalize_draw_ops, load_font, parse_bar_graph,
    parse_bpm_chart, parse_hex_color, parse_image_index, parse_note_chart, parse_number,
    parse_slider, parse_text,
};
use crate::condition::OpTable;
use crate::csv::Line;
use crate::element::{
    Destination, Element, Source, StretchType, parse_destination, set_offset_ids,
};
use crate::header::{
    OFFSET_HIDDEN_COVER, OFFSET_JUDGE_1P, OFFSET_LIFT, OFFSET_NOTES_1P, OffsetTable, SkinHeader,
};
use crate::image::SkinImage;
use crate::lr2font::{LoadedFont, Lr2Font};
use crate::ops::is_runtime_op;
use crate::path::PathResolver;
use crate::select::{
    BarGraph, BpmChart, ImageIndex, NoteChart, NumberElement, SystemImage, SystemImageSlot,
    TextElement,
};

/// 스크래치 1 + 건반 7.
pub const LANE_COUNT: usize = 8;
/// `NowJudge`가 그리는 판정 종류 수: PGREAT, GREAT, GOOD, BAD, POOR, 空POOR.
pub const JUDGMENT_KIND_COUNT: usize = 6;

/// 레인 하나의 노트 그림. 각 칸은 스킨에서 처음 정의된 것만 쓴다(beatoraja `LR2PlaySkinLoader`와 같음).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaneSprites {
    pub note: Option<Source>,
    pub mine: Option<Source>,
    pub ln_start: Option<Source>,
    pub ln_end: Option<Source>,
    pub ln_body_active: Option<Source>,
    pub ln_body_inactive: Option<Source>,
    pub hcn_start: Option<Source>,
    pub hcn_end: Option<Source>,
    pub hcn_body: Option<Source>,
    pub hcn_damage: Option<Source>,
    pub hcn_reactive: Option<Source>,
    /// `#DST_NOTE`의 첫 줄. `x`·`w`는 레인 가로 위치, `y + h`는 판정선 쪽 노트 바닥, `h`는 노트 높이다.
    pub note_area: Option<Destination>,
    /// 판정선에서 레인 위끝까지 길이(px, LIFT 전). `None`이면 LR2처럼 스킨 맨 위(y = 0)까지다.
    pub lane_length: Option<i32>,
}

impl LaneSprites {
    /// 판정선에서 레인 위끝까지 길이(px, LIFT 전). `note_area`가 없으면 `None`이다.
    pub fn lane_length_px(&self) -> Option<i32> {
        let area = self.note_area?;
        Some(self.lane_length.unwrap_or(area.y + area.h))
    }
}

/// `add_x`·`add_y`·`parts` 등은 `#SRC_GROOVEGAUGE` 원값이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrooveGauge {
    pub element: Element,
    /// `#SRC_GROOVEGAUGE_EX`면 참. 소스 이미지 칸 배치가 다르다.
    pub ex: bool,
    pub add_x: i32,
    pub add_y: i32,
    pub parts: i32,
    pub anim_type: i32,
    pub anim_range: i32,
    pub anim_cycle_ms: i32,
}

/// 숫자 정렬. 자릿수(`digits`)보다 짧은 수의 빈 자리를 어디에 둘지 정한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberAlign {
    /// 빈 자리를 오른쪽에 둔다.
    Left,
    /// 빈 자리를 왼쪽에 둔다.
    Right,
    /// 빈 자리를 양쪽에 반씩 둔다.
    Center,
}

/// `#SRC_NOWCOMBO_1P` 숫자. 소스 이미지 한 행이 숫자 0~9(11칸이면 + 빈칸)이고, 행은 애니메이션 프레임이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboNumber {
    /// DST 좌표는 판정 문자의 왼쪽 아래 모서리 기준 상대 좌표다. `x`는 숫자 한 칸 기준 왼쪽 끝,
    /// `y + h`가 판정 문자 바닥에서 아래쪽으로 떨어진 거리다.
    pub element: Element,
    pub digits: u32,
    pub align: NumberAlign,
    /// 숫자 칸 사이 간격(px).
    pub space_px: i32,
}

/// 판정 문자와 콤보 숫자. 인덱스는 `JUDGMENT_KIND_COUNT` 순서(0 = PGREAT … 5 = 空POOR)다.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NowJudge {
    pub judgments: [Option<Element>; JUDGMENT_KIND_COUNT],
    pub combos: [Option<ComboNumber>; JUDGMENT_KIND_COUNT],
    /// 콤보 숫자를 그릴 때 판정 문자를 숫자 길이의 절반만큼 왼쪽으로 민다.
    pub shift_by_combo: bool,
}

/// `#SRC_BGA` 자리에 BGA를 그리는 영역. `#SRC_BGA`에는 이미지가 없고 `#DST_BGA`만 영역을 정한다.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BgaArea {
    pub keyframes: Vec<Destination>,
    /// `Element::draw_ops`와 같다.
    pub draw_ops: Vec<i32>,
    /// `Element::draw_table`과 같다.
    pub draw_table: Option<crate::element::DrawTable>,
    /// `Element::offset_ids`와 같다.
    pub offset_ids: Vec<i32>,
}

/// 슬라이더가 움직이는 방향(`#SRC_SLIDER` 11번 열 muki). 화면 좌표(아래가 +y) 기준이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderDirection {
    Up,
    Right,
    Down,
    Left,
}

/// `#SRC_SLIDER`. 값(0~1) × `range_px`만큼 DST를 `direction`으로 옮겨 그린다.
/// 해석은 beatoraja `LR2SkinCSVLoader` SRC_SLIDER와 `SkinSlider`를 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinSlider.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slider {
    pub element: Element,
    pub direction: SliderDirection,
    pub range_px: i32,
    /// 값 번호(beatoraja `RateType`: 1 = 곡 선택 목록 위치, 4 = 레인 커버, 6 = 곡 진행 등).
    /// `number_range`가 있으면 숫자 번호(`SkinProperty.NUMBER_*`)다.
    pub value_id: i32,
    /// `#SRC_SLIDER_REFNUMBER`의 `[min, max]`. 숫자 값을 이 범위에서 0~1로 바꾼다.
    pub number_range: Option<[i32; 2]>,
}

/// `#SRC_HIDDEN`/`#SRC_LIFT` 덮개. LIFT 높이만큼 위로 올려 그린다.
/// 해석은 beatoraja `LR2PlaySkinLoader.setSrcHidden`과 `SkinHidden`을 따른다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/SkinHidden.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenCover {
    pub element: Element,
    /// 이 y(스킨 좌표, 위에서 잼)보다 아래 부분은 그리지 않는다.
    pub disappear_line_y: Option<i32>,
    /// 참이면 `disappear_line_y`도 LIFT 높이만큼 올린다.
    pub line_follows_lift: bool,
    /// `#SRC_HIDDEN`이면 참. HIDDEN+ 높이만큼 더 올린다(`#SRC_LIFT`는 LIFT만).
    pub follows_hidden_cover: bool,
}

/// `#SRC_TIMING_1P` 판정 타이밍 그래프. 최근 판정의 어긋남을 선으로 쌓는다. SRC 이미지는 쓰지 않고 흰 1x1을
/// 칠해 그린다. 해석은 beatoraja `LR2PlaySkinLoader`·`SkinTimingVisualizer`와 같다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinTimingVisualizer.java
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimingChart {
    /// `GaugeChart::element`와 같다.
    pub element: Element,
    /// 그래프 가로 전체가 ±이 시간이다.
    pub judge_width_ms: i32,
    /// 1~4.
    pub line_width_px: i32,
    /// RGBA. 순서는 `TIMING_COLOR_*`다. 최근 판정 선의 알파는 오래될수록 줄어든다.
    pub colors: [[u8; 4]; TIMING_COLOR_COUNT],
    /// 참이면 선 높이도 오래될수록 줄어든다.
    pub draw_decay: bool,
}

/// `TimingChart::colors` 순서. `#SRC_TIMING_1P` 8~14번 열 순서와 같다.
pub const TIMING_COLOR_LINE: usize = 0;
pub const TIMING_COLOR_CENTER: usize = 1;
/// 판정 창 띠 색의 첫 칸. PGREAT, GREAT, GOOD, BAD, POOR 순서다.
pub const TIMING_COLOR_PGREAT: usize = 2;
pub const TIMING_COLOR_COUNT: usize = 7;
const TIMING_FIRST_COLOR_COLUMN: usize = 8;
const TIMING_POOR_COLOR: usize = 6;
const TIMING_MAX_LINE_WIDTH_PX: i32 = 4;
/// beatoraja `SkinTimingVisualizer.colorStringValidation`이 잘못된 색을 바꾸는 값(불투명 빨강).
const TIMING_INVALID_COLOR: [u8; 4] = [0xff, 0x00, 0x00, 0xff];
const TRANSPARENT_COLOR: [u8; 4] = [0; 4];

/// 그리는 순서대로 나열한 스킨 오브젝트. LR2는 CSV에 나온 순서대로 그린다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinObject {
    Image(Element),
    /// 노트 레이어 자리. 마디선(`PlaySkin::bar_line`)을 먼저 그리고 노트(`PlaySkin::lanes`)를 그린다.
    Notes,
    JudgeLine(Element),
    GrooveGauge(GrooveGauge),
    Number(NumberElement),
    /// 첫 `#SRC_NOWJUDGE_1P` 자리에 하나만 생긴다.
    NowJudge(Box<NowJudge>),
    Bga(BgaArea),
    Text(TextElement),
    BarGraph(BarGraph),
    Slider(Slider),
    Hidden(HiddenCover),
    NoteChart(NoteChart),
    BpmChart(BpmChart),
    /// `#SRC_BUTTON`. 마우스 입력이 없으므로 값에 맞는 칸만 그린다.
    ImageIndex(ImageIndex),
    TimingChart(TimingChart),
}

/// 씬 타이머 값(ms). 커맨드가 없으면 0이다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SceneTimes {
    pub start_input_ms: i32,
    pub load_start_ms: i32,
    pub load_end_ms: i32,
    pub play_start_ms: i32,
    pub fade_out_ms: i32,
    pub close_ms: i32,
    /// `#FINISHMARGIN`. 곡이 끝난 뒤 페이드아웃을 시작하기까지 기다리는 시간이다.
    pub finish_margin_ms: i32,
    /// `#SCENETIME`. 결정 화면이 페이드아웃을 시작하는 씬 시각이다.
    pub scene_ms: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaySkin {
    pub header: SkinHeader,
    pub scene_times: SceneTimes,
    /// `#IMAGE` 순서대로. `Source::image`가 가리키는 이미지만 `Some`이고, 쓰이지 않거나 읽지 못한 이미지는 `None`이다.
    pub images: Vec<Option<SkinImage>>,
    /// `images`와 같은 순서의 원본 파일 경로. 시스템 이미지·읽지 못한 이미지·동영상 자리는 `None`이다.
    /// 같은 경로면 픽셀도 같으므로 곡이 바뀌어도 GPU 텍스처를 다시 쓸 수 있다.
    pub image_paths: Vec<Option<PathBuf>>,
    pub objects: Vec<SkinObject>,
    /// 인덱스 0이 스크래치, 1~7이 1번~7번 건반이다.
    pub lanes: [LaneSprites; LANE_COUNT],
    /// `#SRC_LINE` 0번(1P 마디선). DST는 판정선 위치에 놓인 마디선 하나의 자리다.
    pub bar_line: Option<Element>,
    /// `#SRC_LINE` 2번(1P BPM 변화선). DST는 `bar_line`과 같다.
    pub bpm_line: Option<Element>,
    /// `#SRC_LINE` 4번(1P STOP선). DST는 `bar_line`과 같다.
    pub stop_line: Option<Element>,
    /// 첫 `#DST_NOTE`의 오프셋 번호. 노트 위치·크기에 더한다.
    pub note_offset_ids: Vec<i32>,
    /// `#JUDGETIMER`. 봄(타이머 50~57)을 켜는 가장 낮은 판정(0 = PGREAT, 1 = GREAT …).
    pub judge_timer: i32,
    /// `#CUSTOMOFFSET` 사용자 값.
    pub offsets: OffsetTable,
    /// `#LR2FONT` 순서. 읽지 못한 폰트는 `None`이다. 글리프 이미지는 `images` 뒤쪽에 붙어 있다.
    pub fonts: Vec<Option<Lr2Font>>,
    /// 곡에 따라 채울 시스템 이미지 자리(스테이지파일, 배경, 배너). 그 자리의 `images` 값은 `None`이다.
    pub system_images: Vec<SystemImageSlot>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LaneSlot {
    Note,
    Mine,
    LnStart,
    LnEnd,
    LnBody,
    LnBodyActive,
    LnBodyInactive,
    HcnStart,
    HcnEnd,
    HcnBody,
    HcnDamage,
    HcnReactive,
}

/// `#SRC_LINE`/`#DST_LINE` 번호. 짝수가 1P다(beatoraja `LR2PlaySkinLoader`의 `lines`).
const BAR_LINE_INDEX: i32 = 0;
const BPM_LINE_INDEX: i32 = 2;
const STOP_LINE_INDEX: i32 = 4;
/// beatoraja `PlaySkin.judgetimer` 기본값(GREAT 이상에서 봄을 켠다).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/PlaySkin.java
const DEFAULT_JUDGE_TIMER: i32 = 1;
/// 플레이 화면에서는 곡이 정해진 뒤 스킨을 읽으므로 곡마다 바뀌는 시스템 이미지를 모두 정적 이미지로 채울 수 있다.
const PLAY_SYSTEM_IMAGES: [SystemImage; 3] = [
    SystemImage::StageFile,
    SystemImage::BackBmp,
    SystemImage::Banner,
];

struct Assembler<'a> {
    resolver: &'a PathResolver<'a>,
    font_chars: Option<&'a BTreeSet<char>>,
    images: ImageTable,
    objects: Vec<SkinObject>,
    current_object: Option<usize>,
    now_judge_object: Option<usize>,
    lanes: [LaneSprites; LANE_COUNT],
    bar_line: Option<Element>,
    bpm_line: Option<Element>,
    stop_line: Option<Element>,
    note_offset_ids: Vec<i32>,
    judge_timer: i32,
    scene_times: SceneTimes,
    stretch: StretchType,
    unsupported: Unsupported,
    system_images: SystemImages,
    fonts: Vec<Option<LoadedFont>>,
}

pub(crate) fn assemble(
    header: SkinHeader,
    lines: &[Line],
    resolver: &PathResolver<'_>,
    ops: &mut OpTable,
    offsets: OffsetTable,
    load: PlaySkinLoad<'_>,
) -> PlaySkin {
    let mut assembler = Assembler {
        resolver,
        font_chars: load.font_chars,
        images: ImageTable::new(false),
        objects: Vec::new(),
        current_object: None,
        now_judge_object: None,
        lanes: Default::default(),
        bar_line: None,
        bpm_line: None,
        stop_line: None,
        note_offset_ids: Vec::new(),
        judge_timer: DEFAULT_JUDGE_TIMER,
        stretch: StretchType::default(),
        scene_times: SceneTimes::default(),
        unsupported: Unsupported::default(),
        system_images: SystemImages::default(),
        fonts: Vec::new(),
    };
    assembler
        .images
        .prefetch(lines, resolver, load.font_chars, load.image_cache);
    for line in lines {
        assembler.process(line);
    }
    assembler.unsupported.report();
    let mut images = assembler.images.images;
    let mut image_paths = assembler.images.paths;
    let system_map = assembler.system_images.finish(&mut images);
    image_paths.resize(images.len(), None);
    let (fonts, font_texture_paths) = append_fonts(assembler.fonts, &mut images);
    image_paths.extend(font_texture_paths.into_iter().map(Some));
    let mut finalize = Finalizer {
        ops,
        system_map: &system_map,
    };
    let objects = assembler
        .objects
        .into_iter()
        .filter_map(|object| finalize.object(object))
        .collect();
    let mut finalize_line =
        |line: Option<Element>| line.and_then(|element| finalize.element(element));
    let bar_line = finalize_line(assembler.bar_line);
    let bpm_line = finalize_line(assembler.bpm_line);
    let stop_line = finalize_line(assembler.stop_line);
    PlaySkin {
        header,
        scene_times: assembler.scene_times,
        images,
        image_paths,
        objects,
        lanes: assembler.lanes,
        bar_line,
        bpm_line,
        stop_line,
        note_offset_ids: assembler.note_offset_ids,
        judge_timer: assembler.judge_timer,
        offsets,
        fonts,
        system_images: system_map.slots,
    }
}

/// 로드 때 op를 평가하고 시스템 이미지 임시 번호를 바꾼다.
struct Finalizer<'a, 'b> {
    ops: &'b mut OpTable,
    system_map: &'a SystemImageMap,
}

impl Finalizer<'_, '_> {
    /// 그려질 수 없는 오브젝트(DST 없음, 로드 때 거짓인 op)는 버린다(beatoraja `Skin.prepare`와 같음).
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/Skin.java
    fn object(&mut self, object: SkinObject) -> Option<SkinObject> {
        match object {
            SkinObject::Notes => Some(SkinObject::Notes),
            SkinObject::Image(element) => self.element(element).map(SkinObject::Image),
            SkinObject::JudgeLine(element) => self.element(element).map(SkinObject::JudgeLine),
            SkinObject::GrooveGauge(mut gauge) => {
                gauge.element = self.element(gauge.element)?;
                Some(SkinObject::GrooveGauge(gauge))
            }
            SkinObject::Number(mut number) => {
                number.element = self.element(number.element)?;
                Some(SkinObject::Number(number))
            }
            SkinObject::Bga(mut area) => {
                area.draw_ops = self.draw_ops(&area.keyframes)?;
                Some(SkinObject::Bga(area))
            }
            SkinObject::NowJudge(mut now_judge) => {
                for judgment in &mut now_judge.judgments {
                    *judgment = match judgment.take() {
                        Some(element) => self.element(element),
                        None => None,
                    };
                }
                for slot in &mut now_judge.combos {
                    *slot = match slot.take() {
                        Some(mut combo) => {
                            let element = std::mem::take(&mut combo.element);
                            self.element(element).map(|element| {
                                combo.element = element;
                                combo
                            })
                        }
                        None => None,
                    };
                }
                now_judge
                    .judgments
                    .iter()
                    .any(Option::is_some)
                    .then_some(SkinObject::NowJudge(now_judge))
            }
            SkinObject::Text(mut text) => {
                text.track.draw_ops = self.draw_ops(&text.track.keyframes)?;
                Some(SkinObject::Text(text))
            }
            SkinObject::BarGraph(mut graph) => {
                graph.element = self.element(graph.element)?;
                Some(SkinObject::BarGraph(graph))
            }
            SkinObject::Slider(mut slider) => {
                slider.element = self.element(slider.element)?;
                Some(SkinObject::Slider(slider))
            }
            SkinObject::Hidden(mut hidden) => {
                hidden.element = self.element(hidden.element)?;
                Some(SkinObject::Hidden(hidden))
            }
            SkinObject::NoteChart(mut chart) => {
                chart.element = self.chart(chart.element)?;
                Some(SkinObject::NoteChart(chart))
            }
            SkinObject::BpmChart(mut chart) => {
                chart.element = self.chart(chart.element)?;
                Some(SkinObject::BpmChart(chart))
            }
            SkinObject::TimingChart(mut chart) => {
                chart.element = self.chart(chart.element)?;
                Some(SkinObject::TimingChart(chart))
            }
            SkinObject::ImageIndex(mut index) => {
                index.element = self.element(index.element)?;
                Some(SkinObject::ImageIndex(index))
            }
        }
    }

    /// 첫 키프레임은 SRC가 넣은 그래프 크기 자리다(`chart_element`).
    fn chart(&mut self, mut element: Element) -> Option<Element> {
        element.keyframes.remove(0);
        self.element(element)
    }

    fn element(&mut self, mut element: Element) -> Option<Element> {
        element.draw_ops = self.draw_ops(&element.keyframes)?;
        self.system_map.resolve(element)
    }

    fn draw_ops(&mut self, keyframes: &[Destination]) -> Option<Vec<i32>> {
        finalize_draw_ops(keyframes, self.ops, &is_runtime_op)
    }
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
            // PMS 전용 연출이다(beatoraja `LR2PlaySkinLoader` 주석: 놓친 노트가 떨어지는 소실점, PMS 리듬에 맞춘 노트 확대).
            | "DST_NOTE2"
            | "DST_NOTE_EXPANSION_RATE" => {}
            "STARTINPUT" => self.scene_times.start_input_ms = line.int(1),
            "LOADSTART" => self.scene_times.load_start_ms = line.int(1),
            "LOADEND" => self.scene_times.load_end_ms = line.int(1),
            "PLAYSTART" => self.scene_times.play_start_ms = line.int(1),
            "FADEOUT" => self.scene_times.fade_out_ms = line.int(1),
            "CLOSE" => self.scene_times.close_ms = line.int(1),
            "FINISHMARGIN" => self.scene_times.finish_margin_ms = line.int(1),
            "STRETCH" => self.stretch = StretchType::from_lr2(line.int(1)),
            "JUDGETIMER" => self.judge_timer = line.int(1),
            "IMAGE" => self.images.push(line, self.resolver),
            "LR2FONT" => self.fonts.push(load_font(
                line,
                self.resolver,
                self.font_chars,
                &self.images.prefetched,
            )),
            // beatoraja는 `#FONT`를 읽지 않는다. `#LR2FONT`가 없는 글자는 시스템 폰트로 그린다.
            "FONT" => {}
            "SRC_IMAGE" => self.add_object(line, SkinObject::Image),
            "SRC_TEXT" => self.push_object(SkinObject::Text(parse_text(line, line.int(3)))),
            "SRC_BARGRAPH" => self.add_bar_graph(line),
            "SRC_SLIDER" => self.add_slider(line, false),
            "SRC_SLIDER_REFNUMBER" => self.add_slider(line, true),
            "SRC_NOTECHART_1P" => {
                let white = self.system_images.white_source();
                match parse_note_chart(line, white, &mut self.unsupported) {
                    Some(chart) => self.push_object(SkinObject::NoteChart(chart)),
                    None => self.current_object = None,
                }
            }
            "SRC_BPMCHART" => {
                let chart = parse_bpm_chart(line, self.system_images.white_source());
                self.push_object(SkinObject::BpmChart(chart));
            }
            "SRC_TIMING_1P" => self.add_timing_chart(line),
            "SRC_BUTTON" => match self.source(line) {
                Some(source) => self.push_object(SkinObject::ImageIndex(parse_image_index(line, source))),
                None => self.current_object = None,
            },
            "SRC_HIDDEN" => self.add_hidden(line, true),
            "SRC_LIFT" => self.add_hidden(line, false),
            "SRC_LINE" => self.set_bar_line(line),
            "DST_LINE" => {
                if let Some(element) = self.change_line(line.int(1)).and_then(Option::as_mut) {
                    set_offset_ids(&mut element.offset_ids, line, &[OFFSET_LIFT]);
                    element.keyframes.push(parse_destination(line));
                }
            }
            "SRC_JUDGELINE" => self.add_object(line, SkinObject::JudgeLine),
            "SRC_NUMBER" => self.add_number(line),
            "SRC_GROOVEGAUGE" => self.add_groove_gauge(line, false),
            "SRC_GROOVEGAUGE_EX" => self.add_groove_gauge(line, true),
            // beatoraja `LR2PlaySkinLoader`처럼 SRC_BGA마다 BGA 오브젝트를 새로 만든다.
            // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2PlaySkinLoader.java
            "SRC_BGA" => {
                self.objects.push(SkinObject::Bga(BgaArea::default()));
                self.current_object = Some(self.objects.len() - 1);
            }
            "DST_IMAGE" | "DST_NUMBER" | "DST_JUDGELINE" | "DST_GROOVEGAUGE" | "DST_BGA"
            | "DST_TEXT" | "DST_BARGRAPH" | "DST_SLIDER" | "DST_HIDDEN" | "DST_LIFT"
            | "DST_NOTECHART_1P" | "DST_BPMCHART" | "DST_TIMING_1P" | "DST_BUTTON" => {
                self.add_keyframe(line);
            }
            "SRC_NOWJUDGE_1P" => self.set_now_judge_source(line),
            "DST_NOWJUDGE_1P" => self.add_now_judge_keyframe(line),
            "SRC_NOWCOMBO_1P" => self.set_now_combo_source(line),
            "DST_NOWCOMBO_1P" => self.add_now_combo_keyframe(line),
            "SRC_NOTE" => self.set_lane_source(line, LaneSlot::Note),
            "SRC_MINE" => self.set_lane_source(line, LaneSlot::Mine),
            "SRC_LN_START" => self.set_lane_source(line, LaneSlot::LnStart),
            "SRC_LN_END" => self.set_lane_source(line, LaneSlot::LnEnd),
            "SRC_LN_BODY" => self.set_lane_source(line, LaneSlot::LnBody),
            "SRC_LN_BODY_ACTIVE" => self.set_lane_source(line, LaneSlot::LnBodyActive),
            "SRC_LN_BODY_INACTIVE" => self.set_lane_source(line, LaneSlot::LnBodyInactive),
            "SRC_HCN_START" => self.set_lane_source(line, LaneSlot::HcnStart),
            "SRC_HCN_END" => self.set_lane_source(line, LaneSlot::HcnEnd),
            "SRC_HCN_BODY" => self.set_lane_source(line, LaneSlot::HcnBody),
            "SRC_HCN_DAMAGE" => self.set_lane_source(line, LaneSlot::HcnDamage),
            "SRC_HCN_REACTIVE" => self.set_lane_source(line, LaneSlot::HcnReactive),
            "DST_NOTE" => self.set_note_area(line),
            other => {
                if other.starts_with("SRC_") {
                    self.current_object = None;
                }
                self.mark_unsupported(&format!("#{other}"));
            }
        }
    }

    fn mark_unsupported(&mut self, feature: &str) {
        self.unsupported.mark(feature);
    }

    /// 시스템 이미지(`gr >= 100`)도 받는다.
    fn source(&mut self, line: &Line) -> Option<Source> {
        if line.int(2) >= SYSTEM_IMAGE_BASE {
            self.system_images
                .source(line, &mut self.unsupported, &PLAY_SYSTEM_IMAGES)
        } else {
            self.images.source(line, &mut self.unsupported)
        }
    }

    fn push_object(&mut self, object: SkinObject) {
        self.objects.push(object);
        self.current_object = Some(self.objects.len() - 1);
    }

    fn add_bar_graph(&mut self, line: &Line) {
        match self.source(line) {
            Some(source) => self.push_object(SkinObject::BarGraph(parse_bar_graph(line, source))),
            None => self.current_object = None,
        }
    }

    /// 열 순서: `#SRC_SLIDER, (NULL), gr, x, y, w, h, div_x, div_y, cycle, timer, muki, range, type, disable`
    /// (`#SRC_SLIDER_REFNUMBER`는 뒤에 `min, max`).
    /// 스킨 좌표로 그리므로 beatoraja가 range에 곱하는 해상도 비율은 1이다. 마우스 조작(disable)은 지원하지 않는다.
    fn add_slider(&mut self, line: &Line, references_number: bool) {
        let Some(source) = self.source(line) else {
            self.current_object = None;
            return;
        };
        self.push_object(SkinObject::Slider(parse_slider(
            line,
            source,
            references_number,
        )));
    }

    /// 열 순서: `#SRC_TIMING_1P, index, gr, x, width, height, judge_width_ms, line_width, line, center, PG, GR, GD,
    /// BD, PR, transparent, draw_decay`(beatoraja `LR2PlaySkinLoader` SRC_TIMING_1P). 색은 RGBA 16진수 8자리이고,
    /// 16진수가 아닌 글자가 있거나 6자리보다 짧으면 불투명 빨강이다. transparent가 1이면 POOR 띠를 그리지 않는다.
    fn add_timing_chart(&mut self, line: &Line) {
        let white = self.system_images.white_source();
        let element = chart_element(white, line, line.int(4), line.int(5));
        let mut colors: [[u8; 4]; TIMING_COLOR_COUNT] =
            std::array::from_fn(|index| parse_rgba(line.text(TIMING_FIRST_COLOR_COLUMN + index)));
        if line.int(15) == 1 {
            colors[TIMING_POOR_COLOR] = TRANSPARENT_COLOR;
        }
        self.push_object(SkinObject::TimingChart(TimingChart {
            element,
            judge_width_ms: line.int(6).max(0),
            line_width_px: line.int(7).clamp(1, TIMING_MAX_LINE_WIDTH_PX),
            colors,
            draw_decay: line.int(16) == 1,
        }));
    }

    /// 열 순서: `#SRC_HIDDEN, (NULL), gr, x, y, w, h, div_x, div_y, cycle, timer, disapear_line, link_lift`.
    /// 빈 `link_lift`는 연동으로 본다(beatoraja `setSrcHidden`).
    fn add_hidden(&mut self, line: &Line, follows_hidden_cover: bool) {
        let Some(source) = self.source(line) else {
            self.current_object = None;
            return;
        };
        let disappear_line_y =
            (!line.text(11).is_empty() && line.int(11) > 0).then(|| line.int(11));
        self.push_object(SkinObject::Hidden(HiddenCover {
            element: Element {
                source,
                ..Element::default()
            },
            disappear_line_y,
            line_follows_lift: line.text(12).is_empty() || line.int(12) != 0,
            follows_hidden_cover,
        }));
    }

    fn add_number(&mut self, line: &Line) {
        self.current_object = self
            .source(line)
            .and_then(|source| parse_number(line, source, &mut self.unsupported))
            .map(|number| {
                self.objects.push(SkinObject::Number(number));
                self.objects.len() - 1
            });
    }

    fn add_object(&mut self, line: &Line, make: fn(Element) -> SkinObject) {
        self.current_object = self.source(line).map(|source| {
            self.objects.push(make(Element {
                source,
                ..Element::default()
            }));
            self.objects.len() - 1
        });
    }

    /// 1P 마디선·BPM 변화선·STOP선 자리. 2P(홀수)와 TIME선(6·7)은 `None`이다.
    fn change_line(&mut self, index: i32) -> Option<&mut Option<Element>> {
        match index {
            BAR_LINE_INDEX => Some(&mut self.bar_line),
            BPM_LINE_INDEX => Some(&mut self.bpm_line),
            STOP_LINE_INDEX => Some(&mut self.stop_line),
            _ => None,
        }
    }

    /// 같은 번호가 다시 나오면 이미지를 읽은 것만 앞의 것을 바꾼다(beatoraja `LR2PlaySkinLoader` SRC_LINE과 같음).
    /// beatoraja는 마디선만 있으면 BPM·STOP선을 기본 색으로 만들어 넣지만, IIDX에는 BPM·STOP선이 없어서
    /// 스킨이 정의한 것만 그린다.
    fn set_bar_line(&mut self, line: &Line) {
        self.current_object = None;
        let index = line.int(1);
        if self.change_line(index).is_none() {
            self.mark_unsupported("#SRC_LINE index other than 0, 2, 4 (2P or TIME line)");
            return;
        }
        if let Some(source) = self.source(line)
            && let Some(slot) = self.change_line(index)
        {
            *slot = Some(Element {
                source,
                ..Element::default()
            });
        }
    }

    /// LR2 판정 번호는 0 = 空POOR … 5 = PGREAT로 `NowJudge` 인덱스와 거꾸로다
    /// (beatoraja `LR2PlaySkinLoader`의 `5 - values[1]`).
    fn judgment_kind(&mut self, line: &Line) -> Option<usize> {
        let kind = usize::try_from(line.int(1))
            .ok()
            .filter(|index| *index < JUDGMENT_KIND_COUNT)
            .map(|index| JUDGMENT_KIND_COUNT - 1 - index);
        if kind.is_none() {
            self.mark_unsupported(&format!("#{} index outside 0..=5", line.command));
        }
        kind
    }

    fn now_judge_mut(&mut self) -> Option<&mut NowJudge> {
        match self.objects.get_mut(self.now_judge_object?)? {
            SkinObject::NowJudge(now_judge) => Some(now_judge),
            _ => None,
        }
    }

    /// 판정 오브젝트는 이미지를 읽은 첫 `#SRC_NOWJUDGE_1P` 자리에 생기고, 이 줄의 11번 열이 1이 아니면 콤보만큼 민다.
    fn set_now_judge_source(&mut self, line: &Line) {
        self.current_object = None;
        let Some(kind) = self.judgment_kind(line) else {
            return;
        };
        let Some(source) = self.source(line) else {
            return;
        };
        if self.now_judge_object.is_none() {
            self.objects.push(SkinObject::NowJudge(Box::new(NowJudge {
                shift_by_combo: line.int(11) != 1,
                ..NowJudge::default()
            })));
            self.now_judge_object = Some(self.objects.len() - 1);
        }
        if let Some(now_judge) = self.now_judge_mut() {
            now_judge.judgments[kind] = Some(Element {
                source,
                ..Element::default()
            });
        }
    }

    fn add_now_judge_keyframe(&mut self, line: &Line) {
        self.current_object = None;
        let Some(kind) = self.judgment_kind(line) else {
            return;
        };
        if let Some(element) = self
            .now_judge_mut()
            .and_then(|now_judge| now_judge.judgments[kind].as_mut())
        {
            set_offset_ids(
                &mut element.offset_ids,
                line,
                &[OFFSET_JUDGE_1P, OFFSET_LIFT],
            );
            element.keyframes.push(parse_destination(line));
        }
    }

    /// 열 순서: `#SRC_NOWCOMBO_1P, index, gr, x, y, w, h, div_x, div_y, cycle, timer, num, align, keta, (zero), space`.
    /// 정렬 1은 가운데로 본다(beatoraja `LR2PlaySkinLoader.setSrcNowCombo`의 `values[12] == 1 ? 2`).
    fn set_now_combo_source(&mut self, line: &Line) {
        self.current_object = None;
        let Some(kind) = self.judgment_kind(line) else {
            return;
        };
        if self.now_judge_object.is_none() {
            log::warn!(
                "{}:{}: #SRC_NOWCOMBO_1P before #SRC_NOWJUDGE_1P",
                line.file.display(),
                line.line_number
            );
            return;
        }
        let Some(source) = self.source(line) else {
            return;
        };
        let align = match line.int(12) {
            0 => NumberAlign::Left,
            _ => NumberAlign::Center,
        };
        let digits = u32::try_from(line.int(13)).unwrap_or(0);
        let space_px = line.int(15);
        if let Some(now_judge) = self.now_judge_mut() {
            now_judge.combos[kind] = Some(ComboNumber {
                element: Element {
                    source,
                    ..Element::default()
                },
                digits,
                align,
                space_px,
            });
        }
    }

    fn add_now_combo_keyframe(&mut self, line: &Line) {
        self.current_object = None;
        let Some(kind) = self.judgment_kind(line) else {
            return;
        };
        if let Some(combo) = self
            .now_judge_mut()
            .and_then(|now_judge| now_judge.combos[kind].as_mut())
        {
            set_offset_ids(
                &mut combo.element.offset_ids,
                line,
                &[OFFSET_JUDGE_1P, OFFSET_LIFT],
            );
            combo.element.keyframes.push(parse_destination(line));
        }
    }

    /// 추가 열은 beatoraja `LR2PlaySkinLoader`의 SRC_GROOVEGAUGE 처리와 같은 순서다:
    /// `add_x, add_y, parts, anim_type, anim_range, anim_cycle`(11~16번 열).
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2PlaySkinLoader.java
    fn add_groove_gauge(&mut self, line: &Line, ex: bool) {
        self.current_object = self.source(line).map(|source| {
            self.objects.push(SkinObject::GrooveGauge(GrooveGauge {
                element: Element {
                    source,
                    ..Element::default()
                },
                ex,
                add_x: line.int(11),
                add_y: line.int(12),
                parts: line.int(13),
                anim_type: line.int(14),
                anim_range: line.int(15),
                anim_cycle_ms: line.int(16),
            }));
            self.objects.len() - 1
        });
    }

    fn add_keyframe(&mut self, line: &Line) {
        let Some(object) = self
            .current_object
            .and_then(|index| self.objects.get_mut(index))
        else {
            return;
        };
        let command = line.command.as_str();
        let stretch = self.stretch;
        let (keyframes, offset_ids, default_offsets): (_, _, &[i32]) = match (command, object) {
            ("DST_IMAGE", SkinObject::Image(element)) => {
                // beatoraja도 `#DST_IMAGE`에서만 `#STRETCH`를 붙인다.
                element.stretch = stretch;
                (&mut element.keyframes, &mut element.offset_ids, &[])
            }
            ("DST_BARGRAPH", SkinObject::BarGraph(BarGraph { element, .. }))
            | ("DST_SLIDER", SkinObject::Slider(Slider { element, .. }))
            | ("DST_BUTTON", SkinObject::ImageIndex(ImageIndex { element, .. }))
            | ("DST_GROOVEGAUGE", SkinObject::GrooveGauge(GrooveGauge { element, .. }))
            | ("DST_NUMBER", SkinObject::Number(NumberElement { element, .. })) => {
                (&mut element.keyframes, &mut element.offset_ids, &[])
            }
            // 기본 오프셋은 beatoraja `LR2PlaySkinLoader`의 DST_JUDGELINE·DST_LIFT·DST_HIDDEN과 같다.
            ("DST_JUDGELINE", SkinObject::JudgeLine(element))
            | ("DST_LIFT", SkinObject::Hidden(HiddenCover { element, .. })) => (
                &mut element.keyframes,
                &mut element.offset_ids,
                &[OFFSET_LIFT],
            ),
            ("DST_HIDDEN", SkinObject::Hidden(HiddenCover { element, .. })) => (
                &mut element.keyframes,
                &mut element.offset_ids,
                &[OFFSET_LIFT, OFFSET_HIDDEN_COVER],
            ),
            ("DST_TEXT", SkinObject::Text(TextElement { track, .. })) => {
                (&mut track.keyframes, &mut track.offset_ids, &[])
            }
            ("DST_NOTECHART_1P", SkinObject::NoteChart(NoteChart { element, .. }))
            | ("DST_BPMCHART", SkinObject::BpmChart(BpmChart { element, .. }))
            | ("DST_TIMING_1P", SkinObject::TimingChart(TimingChart { element, .. })) => {
                set_offset_ids(&mut element.offset_ids, line, &[]);
                let keyframe = chart_destination(parse_destination(line), &element.keyframes[0]);
                element.keyframes.push(keyframe);
                return;
            }
            // beatoraja는 DST_BGA의 시각 열을 읽지 않고 0으로 둔다(LR2PlaySkinLoader DST_BGA).
            ("DST_BGA", SkinObject::Bga(area)) => {
                set_offset_ids(&mut area.offset_ids, line, &[]);
                area.keyframes.push(Destination {
                    time_ms: 0,
                    ..parse_destination(line)
                });
                return;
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
        set_offset_ids(offset_ids, line, default_offsets);
        keyframes.push(parse_destination(line));
    }

    /// 1P 레인 번호: 0 = 스크래치, 1~7 = 건반. 2P(10~17)와 8·9번 건반은 7K SP 범위 밖이다.
    fn lane_index(&mut self, line: &Line) -> Option<usize> {
        let lane = usize::try_from(line.int(1))
            .ok()
            .filter(|lane| *lane < LANE_COUNT);
        if lane.is_none() {
            self.mark_unsupported(&format!("#{} lane outside 7K SP 1P", line.command));
        }
        lane
    }

    fn set_lane_source(&mut self, line: &Line, slot: LaneSlot) {
        self.current_object = None;
        let Some(lane) = self.lane_index(line) else {
            return;
        };
        let Some(source) = self.source(line) else {
            return;
        };
        let sprites = &mut self.lanes[lane];
        // SRC_LN_BODY는 활성·비활성 몸통을 모두 채운다. 다른 칸처럼 먼저 채워진 칸은 덮지 않는다.
        let targets: &mut [&mut Option<Source>] = match slot {
            LaneSlot::Note => &mut [&mut sprites.note],
            LaneSlot::Mine => &mut [&mut sprites.mine],
            LaneSlot::LnStart => &mut [&mut sprites.ln_start],
            LaneSlot::LnEnd => &mut [&mut sprites.ln_end],
            LaneSlot::LnBody => &mut [&mut sprites.ln_body_active, &mut sprites.ln_body_inactive],
            LaneSlot::LnBodyActive => &mut [&mut sprites.ln_body_active],
            LaneSlot::LnBodyInactive => &mut [&mut sprites.ln_body_inactive],
            LaneSlot::HcnStart => &mut [&mut sprites.hcn_start],
            LaneSlot::HcnEnd => &mut [&mut sprites.hcn_end],
            LaneSlot::HcnBody => &mut [&mut sprites.hcn_body],
            LaneSlot::HcnDamage => &mut [&mut sprites.hcn_damage],
            LaneSlot::HcnReactive => &mut [&mut sprites.hcn_reactive],
        };
        for target in targets.iter_mut() {
            target.get_or_insert(source);
        }
    }

    fn set_note_area(&mut self, line: &Line) {
        self.current_object = None;
        let Some(lane) = self.lane_index(line) else {
            return;
        };
        if !self.objects.contains(&SkinObject::Notes) {
            self.objects.push(SkinObject::Notes);
        }
        set_offset_ids(&mut self.note_offset_ids, line, &[OFFSET_NOTES_1P]);
        self.lanes[lane]
            .note_area
            .get_or_insert_with(|| parse_destination(line));
    }
}

/// beatoraja `SkinTimingVisualizer.colorStringValidation`과 libGDX `Color.valueOf`처럼 RGB(A) 16진수를 읽는다.
/// 알파가 없으면 불투명이다.
fn parse_rgba(text: &str) -> [u8; 4] {
    const RGB_DIGITS: usize = 6;
    const RGBA_DIGITS: usize = 8;
    if text.len() < RGB_DIGITS || !text.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return TIMING_INVALID_COLOR;
    }
    let Some([r, g, b]) = parse_hex_color(text) else {
        return TIMING_INVALID_COLOR;
    };
    let a = if text.len() >= RGBA_DIGITS {
        u8::from_str_radix(&text[RGB_DIGITS..RGBA_DIGITS], 16).unwrap_or(u8::MAX)
    } else {
        u8::MAX
    };
    [r, g, b, a]
}
