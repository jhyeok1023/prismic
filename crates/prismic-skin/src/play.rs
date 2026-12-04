use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::condition::OpTable;
use crate::csv::Line;
use crate::element::{Destination, Element, Source, parse_destination, parse_source};
use crate::header::SkinHeader;
use crate::image::{SkinImage, load_image};
use crate::ops::is_runtime_op;
use crate::path::PathResolver;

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

/// 그리는 순서대로 나열한 스킨 오브젝트. LR2는 CSV에 나온 순서대로 그린다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinObject {
    Image(Element),
    /// 노트 레이어 자리. 마디선(`PlaySkin::bar_line`)을 먼저 그리고 노트(`PlaySkin::lanes`)를 그린다.
    Notes,
    JudgeLine(Element),
    GrooveGauge(GrooveGauge),
    /// 첫 `#SRC_NOWJUDGE_1P` 자리에 하나만 생긴다.
    NowJudge(Box<NowJudge>),
    Bga(BgaArea),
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
}

enum ImageSlot {
    Pending(Option<PathBuf>),
    Loaded,
    Failed,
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

/// LR2 시스템 이미지(`gr` 100 이상: STAGEFILE, BANNER 등)의 시작 번호.
const SYSTEM_IMAGE_BASE: i32 = 100;
/// `#SRC_LINE`/`#DST_LINE`에서 1P 마디선 번호.
const BAR_LINE_INDEX: i32 = 0;

struct Assembler<'a> {
    resolver: &'a PathResolver<'a>,
    slots: Vec<ImageSlot>,
    images: Vec<Option<SkinImage>>,
    objects: Vec<SkinObject>,
    current_object: Option<usize>,
    now_judge_object: Option<usize>,
    lanes: [LaneSprites; LANE_COUNT],
    bar_line: Option<Element>,
    scene_times: SceneTimes,
    unsupported: BTreeMap<String, usize>,
}

pub(crate) fn assemble(
    header: SkinHeader,
    lines: &[Line],
    resolver: &PathResolver<'_>,
    ops: &mut OpTable,
) -> PlaySkin {
    let mut assembler = Assembler {
        resolver,
        slots: Vec::new(),
        images: Vec::new(),
        objects: Vec::new(),
        current_object: None,
        now_judge_object: None,
        lanes: Default::default(),
        bar_line: None,
        scene_times: SceneTimes::default(),
        unsupported: BTreeMap::new(),
    };
    for line in lines {
        assembler.process(line);
    }
    for (feature, count) in &assembler.unsupported {
        log::warn!("unsupported skin feature {feature}: {count} lines ignored");
    }
    let objects = assembler
        .objects
        .into_iter()
        .filter_map(|object| finalize_object(object, ops))
        .collect();
    let bar_line = assembler
        .bar_line
        .and_then(|element| finalize_element(element, ops));
    PlaySkin {
        header,
        scene_times: assembler.scene_times,
        images: assembler.images,
        objects,
        lanes: assembler.lanes,
        bar_line,
    }
}

/// 그려질 수 없는 오브젝트(DST 없음, 로드 때 거짓인 op)는 버린다(beatoraja `Skin.prepare`와 같음).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/Skin.java
fn finalize_object(object: SkinObject, ops: &mut OpTable) -> Option<SkinObject> {
    match object {
        SkinObject::Notes => Some(SkinObject::Notes),
        SkinObject::Image(element) => finalize_element(element, ops).map(SkinObject::Image),
        SkinObject::JudgeLine(element) => finalize_element(element, ops).map(SkinObject::JudgeLine),
        SkinObject::GrooveGauge(mut gauge) => {
            gauge.element = finalize_element(gauge.element, ops)?;
            Some(SkinObject::GrooveGauge(gauge))
        }
        SkinObject::Bga(mut area) => {
            area.draw_ops = finalize_draw_ops(&area.keyframes, ops)?;
            Some(SkinObject::Bga(area))
        }
        SkinObject::NowJudge(mut now_judge) => {
            for judgment in &mut now_judge.judgments {
                *judgment = judgment
                    .take()
                    .and_then(|element| finalize_element(element, ops));
            }
            for combo in &mut now_judge.combos {
                *combo = combo.take().and_then(|mut combo| {
                    combo.element = finalize_element(combo.element, ops)?;
                    Some(combo)
                });
            }
            now_judge
                .judgments
                .iter()
                .any(Option::is_some)
                .then_some(SkinObject::NowJudge(now_judge))
        }
    }
}

/// 그리기 조건은 op가 하나라도 있는 첫 DST의 것만 쓴다(beatoraja `SkinObject.setDestination`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinObject.java
fn finalize_element(mut element: Element, ops: &mut OpTable) -> Option<Element> {
    element.draw_ops = finalize_draw_ops(&element.keyframes, ops)?;
    Some(element)
}

/// 그릴 수 없으면 `None`, 그릴 수 있으면 플레이 중에 평가할 op만 돌려준다.
fn finalize_draw_ops(keyframes: &[Destination], ops: &mut OpTable) -> Option<Vec<i32>> {
    let first_ops = keyframes
        .iter()
        .map(|keyframe| keyframe.ops)
        .find(|ops| ops.iter().any(|&op| op != 0))
        .unwrap_or_default();
    if keyframes.is_empty() {
        return None;
    }
    let mut draw_ops = Vec::new();
    for op in first_ops {
        if op == 0 || draw_ops.contains(&op) {
            continue;
        }
        if is_runtime_op(op) {
            draw_ops.push(op);
        } else if !ops.is_enabled(op) {
            return None;
        }
    }
    Some(draw_ops)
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
            "IMAGE" => {
                let path = self.resolver.resolve(line.text(1));
                if path.is_none() {
                    log::warn!(
                        "{}:{}: #IMAGE file not found: {}",
                        line.file.display(),
                        line.line_number,
                        line.text(1)
                    );
                }
                self.slots.push(ImageSlot::Pending(path));
                self.images.push(None);
            }
            "SRC_IMAGE" => self.add_object(line, SkinObject::Image),
            "SRC_LINE" => self.set_bar_line(line),
            "DST_LINE" => {
                if line.int(1) == BAR_LINE_INDEX
                    && let Some(bar_line) = &mut self.bar_line
                {
                    bar_line.keyframes.push(parse_destination(line));
                }
            }
            "SRC_JUDGELINE" => self.add_object(line, SkinObject::JudgeLine),
            "SRC_GROOVEGAUGE" => self.add_groove_gauge(line, false),
            "SRC_GROOVEGAUGE_EX" => self.add_groove_gauge(line, true),
            // beatoraja `LR2PlaySkinLoader`처럼 SRC_BGA마다 BGA 오브젝트를 새로 만든다.
            // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2PlaySkinLoader.java
            "SRC_BGA" => {
                self.objects.push(SkinObject::Bga(BgaArea::default()));
                self.current_object = Some(self.objects.len() - 1);
            }
            "DST_IMAGE" | "DST_JUDGELINE" | "DST_GROOVEGAUGE" | "DST_BGA" => {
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
        *self.unsupported.entry(feature.to_owned()).or_default() += 1;
    }

    /// 이미지를 읽지 못한 SRC는 오브젝트를 만들지 않는다(beatoraja와 같음). 뒤따르는 DST도 버려진다.
    fn source(&mut self, line: &Line) -> Option<Source> {
        let gr = line.int(2);
        if gr >= SYSTEM_IMAGE_BASE {
            self.mark_unsupported("SRC with system image (gr >= 100)");
            return None;
        }
        let index = usize::try_from(gr).ok()?;
        let image = self.image(index)?;
        let mut source = parse_source(line, index);
        if source.w < 0 {
            source.x = 0;
            source.w = i32::try_from(image.width).unwrap_or(i32::MAX);
        }
        if source.h < 0 {
            source.y = 0;
            source.h = i32::try_from(image.height).unwrap_or(i32::MAX);
        }
        Some(source)
    }

    fn image(&mut self, index: usize) -> Option<&SkinImage> {
        let slot = self.slots.get_mut(index)?;
        if let ImageSlot::Pending(path) = slot {
            *slot = match path.as_deref().map(|path| (path, load_image(path))) {
                Some((_, Ok(image))) => {
                    self.images[index] = Some(image);
                    ImageSlot::Loaded
                }
                Some((path, Err(error))) => {
                    log::warn!("skin image {}: {error}", path.display());
                    ImageSlot::Failed
                }
                None => ImageSlot::Failed,
            };
        }
        match slot {
            ImageSlot::Loaded => self.images[index].as_ref(),
            ImageSlot::Pending(_) | ImageSlot::Failed => None,
        }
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
            | ("DST_JUDGELINE", SkinObject::JudgeLine(element)) => &mut element.keyframes,
            ("DST_GROOVEGAUGE", SkinObject::GrooveGauge(gauge)) => &mut gauge.element.keyframes,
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
