use crate::assembler::{
    ImageTable, SYSTEM_IMAGE_BASE, SystemImageMap, SystemImages, Unsupported, append_fonts,
    finalize_draw_ops, load_font, parse_bar_graph, parse_number, parse_text,
};
use crate::condition::OpTable;
use crate::csv::Line;
use crate::element::{Destination, Element, Source, parse_destination};
use crate::header::SkinHeader;
use crate::image::SkinImage;
use crate::lr2font::{LoadedFont, Lr2Font};
use crate::ops::is_runtime_op;
use crate::path::PathResolver;
use crate::select::{BarGraph, NumberElement, SystemImage, SystemImageSlot, TextElement};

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
    /// 값 번호(beatoraja `RateType`: 4 = 레인 커버, 6 = 곡 진행 등).
    pub value_id: i32,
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
    /// `#SCENETIME`. 결정 화면이 페이드아웃을 시작하는 씬 시각이다.
    pub scene_ms: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaySkin {
    pub header: SkinHeader,
    pub scene_times: SceneTimes,
    /// `#IMAGE` 순서대로. `Source::image`가 가리키는 이미지만 `Some`이고, 쓰이지 않거나 읽지 못한 이미지는 `None`이다.
    pub images: Vec<Option<SkinImage>>,
    pub objects: Vec<SkinObject>,
    /// 인덱스 0이 스크래치, 1~7이 1번~7번 건반이다.
    pub lanes: [LaneSprites; LANE_COUNT],
    /// `#SRC_LINE` 0번(1P 마디선). DST는 판정선 위치에 놓인 마디선 하나의 자리다.
    pub bar_line: Option<Element>,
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

/// `#SRC_LINE`/`#DST_LINE`에서 1P 마디선 번호.
const BAR_LINE_INDEX: i32 = 0;
/// 플레이 화면에서는 곡이 정해진 뒤 스킨을 읽으므로 곡마다 바뀌는 시스템 이미지를 모두 정적 이미지로 채울 수 있다.
const PLAY_SYSTEM_IMAGES: [SystemImage; 3] = [
    SystemImage::StageFile,
    SystemImage::BackBmp,
    SystemImage::Banner,
];

struct Assembler<'a> {
    resolver: &'a PathResolver<'a>,
    images: ImageTable,
    objects: Vec<SkinObject>,
    current_object: Option<usize>,
    now_judge_object: Option<usize>,
    lanes: [LaneSprites; LANE_COUNT],
    bar_line: Option<Element>,
    scene_times: SceneTimes,
    unsupported: Unsupported,
    system_images: SystemImages,
    fonts: Vec<Option<LoadedFont>>,
}

pub(crate) fn assemble(
    header: SkinHeader,
    lines: &[Line],
    resolver: &PathResolver<'_>,
    ops: &mut OpTable,
) -> PlaySkin {
    let mut assembler = Assembler {
        resolver,
        images: ImageTable::new(false),
        objects: Vec::new(),
        current_object: None,
        now_judge_object: None,
        lanes: Default::default(),
        bar_line: None,
        scene_times: SceneTimes::default(),
        unsupported: Unsupported::default(),
        system_images: SystemImages::default(),
        fonts: Vec::new(),
    };
    for line in lines {
        assembler.process(line);
    }
    assembler.unsupported.report();
    let mut images = assembler.images.images;
    let system_map = assembler.system_images.finish(&mut images);
    let fonts = append_fonts(assembler.fonts, &mut images);
    let mut finalize = Finalizer {
        ops,
        system_map: &system_map,
    };
    let objects = assembler
        .objects
        .into_iter()
        .filter_map(|object| finalize.object(object))
        .collect();
    let bar_line = assembler
        .bar_line
        .and_then(|element| finalize.element(element));
    PlaySkin {
        header,
        scene_times: assembler.scene_times,
        images,
        objects,
        lanes: assembler.lanes,
        bar_line,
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
        }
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
            | "CUSTOMFILE" => {}
            "STARTINPUT" => self.scene_times.start_input_ms = line.int(1),
            "LOADSTART" => self.scene_times.load_start_ms = line.int(1),
            "LOADEND" => self.scene_times.load_end_ms = line.int(1),
            "PLAYSTART" => self.scene_times.play_start_ms = line.int(1),
            "FADEOUT" => self.scene_times.fade_out_ms = line.int(1),
            "CLOSE" => self.scene_times.close_ms = line.int(1),
            "IMAGE" => self.images.push(line, self.resolver),
            "LR2FONT" => self.fonts.push(load_font(line, self.resolver)),
            // beatoraja는 `#FONT`를 읽지 않는다. `#LR2FONT`가 없는 글자는 시스템 폰트로 그린다.
            "FONT" => {}
            "SRC_IMAGE" => self.add_object(line, SkinObject::Image),
            "SRC_TEXT" => self.push_object(SkinObject::Text(parse_text(line, line.int(3)))),
            "SRC_BARGRAPH" => self.add_bar_graph(line),
            "SRC_SLIDER" => self.add_slider(line),
            "SRC_HIDDEN" => self.add_hidden(line, true),
            "SRC_LIFT" => self.add_hidden(line, false),
            "SRC_LINE" => self.set_bar_line(line),
            "DST_LINE" => {
                if line.int(1) == BAR_LINE_INDEX
                    && let Some(bar_line) = &mut self.bar_line
                {
                    bar_line.keyframes.push(parse_destination(line));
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
            | "DST_TEXT" | "DST_BARGRAPH" | "DST_SLIDER" | "DST_HIDDEN" | "DST_LIFT" => {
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

    /// 열 순서: `#SRC_SLIDER, (NULL), gr, x, y, w, h, div_x, div_y, cycle, timer, muki, range, type, disable`.
    /// 스킨 좌표로 그리므로 beatoraja가 range에 곱하는 해상도 비율은 1이다. 마우스 조작(disable)은 지원하지 않는다.
    fn add_slider(&mut self, line: &Line) {
        let Some(source) = self.source(line) else {
            self.current_object = None;
            return;
        };
        let direction = match line.int(11) {
            1 => SliderDirection::Right,
            2 => SliderDirection::Down,
            3 => SliderDirection::Left,
            _ => SliderDirection::Up,
        };
        self.push_object(SkinObject::Slider(Slider {
            element: Element {
                source,
                ..Element::default()
            },
            direction,
            range_px: line.int(12),
            value_id: line.int(13),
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

    /// 0번이 1P 레인 마디선이다. 나머지 번호(BPM·STOP 변화선 등)는 아직 쓰지 않는다.
    /// 같은 번호가 다시 나오면 이미지를 읽은 것만 앞의 것을 바꾼다(beatoraja `LR2PlaySkinLoader` SRC_LINE과 같음).
    fn set_bar_line(&mut self, line: &Line) {
        self.current_object = None;
        if line.int(1) != BAR_LINE_INDEX {
            self.mark_unsupported("#SRC_LINE with index other than 0");
            return;
        }
        if let Some(source) = self.source(line) {
            self.bar_line = Some(Element {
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
        let keyframes = match (line.command.as_str(), object) {
            ("DST_IMAGE", SkinObject::Image(element))
            | ("DST_JUDGELINE", SkinObject::JudgeLine(element))
            | ("DST_BARGRAPH", SkinObject::BarGraph(BarGraph { element, .. }))
            | ("DST_SLIDER", SkinObject::Slider(Slider { element, .. }))
            | ("DST_HIDDEN" | "DST_LIFT", SkinObject::Hidden(HiddenCover { element, .. })) => {
                &mut element.keyframes
            }
            ("DST_TEXT", SkinObject::Text(TextElement { track, .. })) => &mut track.keyframes,
            ("DST_GROOVEGAUGE", SkinObject::GrooveGauge(gauge)) => &mut gauge.element.keyframes,
            ("DST_NUMBER", SkinObject::Number(number)) => &mut number.element.keyframes,
            // beatoraja는 DST_BGA의 시각 열을 읽지 않고 0으로 둔다(LR2PlaySkinLoader DST_BGA).
            ("DST_BGA", SkinObject::Bga(area)) => {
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
        self.lanes[lane]
            .note_area
            .get_or_insert_with(|| parse_destination(line));
    }
}
