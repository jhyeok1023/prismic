use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::csv::Line;
use crate::element::{Destination, Element, Source, parse_destination, parse_source};
use crate::header::SkinHeader;
use crate::image::{SkinImage, load_image};
use crate::path::PathResolver;

/// 스크래치 1 + 건반 7.
pub const LANE_COUNT: usize = 8;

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

/// 그리는 순서대로 나열한 스킨 오브젝트. LR2는 CSV에 나온 순서대로 그린다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinObject {
    Image(Element),
    /// 노트 레이어 자리. 그림은 `PlaySkin::lanes`에 있다.
    Notes,
    BarLine(Element),
    JudgeLine(Element),
    GrooveGauge(GrooveGauge),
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

struct Assembler<'a> {
    resolver: &'a PathResolver<'a>,
    slots: Vec<ImageSlot>,
    images: Vec<Option<SkinImage>>,
    objects: Vec<SkinObject>,
    current_object: Option<usize>,
    lanes: [LaneSprites; LANE_COUNT],
    scene_times: SceneTimes,
    unsupported: BTreeMap<String, usize>,
}

pub(crate) fn assemble(
    header: SkinHeader,
    lines: &[Line],
    resolver: &PathResolver<'_>,
) -> PlaySkin {
    let mut assembler = Assembler {
        resolver,
        slots: Vec::new(),
        images: Vec::new(),
        objects: Vec::new(),
        current_object: None,
        lanes: Default::default(),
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
        .filter(|object| match object {
            SkinObject::Notes => true,
            SkinObject::Image(element)
            | SkinObject::BarLine(element)
            | SkinObject::JudgeLine(element) => !element.keyframes.is_empty(),
            SkinObject::GrooveGauge(gauge) => !gauge.element.keyframes.is_empty(),
        })
        .collect();
    PlaySkin {
        header,
        scene_times: assembler.scene_times,
        images: assembler.images,
        objects,
        lanes: assembler.lanes,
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
            "SRC_LINE" => {
                // 0번이 1P 레인 마디선이다. 나머지 번호(BPM·STOP 변화선 등)는 아직 쓰지 않는다.
                if line.int(1) == 0 {
                    self.add_object(line, SkinObject::BarLine);
                } else {
                    self.current_object = None;
                    self.mark_unsupported("#SRC_LINE with index other than 0");
                }
            }
            "SRC_JUDGELINE" => self.add_object(line, SkinObject::JudgeLine),
            "SRC_GROOVEGAUGE" => self.add_groove_gauge(line, false),
            "SRC_GROOVEGAUGE_EX" => self.add_groove_gauge(line, true),
            "DST_IMAGE" | "DST_LINE" | "DST_JUDGELINE" | "DST_GROOVEGAUGE" => {
                self.add_keyframe(line);
            }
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
                keyframes: Vec::new(),
            }));
            self.objects.len() - 1
        });
    }

    /// 추가 열은 beatoraja `LR2PlaySkinLoader`의 SRC_GROOVEGAUGE 처리와 같은 순서다:
    /// `add_x, add_y, parts, anim_type, anim_range, anim_cycle`(11~16번 열).
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2PlaySkinLoader.java
    fn add_groove_gauge(&mut self, line: &Line, ex: bool) {
        self.current_object = self.source(line).map(|source| {
            self.objects.push(SkinObject::GrooveGauge(GrooveGauge {
                element: Element {
                    source,
                    keyframes: Vec::new(),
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
        let element = match (line.command.as_str(), object) {
            ("DST_IMAGE", SkinObject::Image(element))
            | ("DST_LINE", SkinObject::BarLine(element))
            | ("DST_JUDGELINE", SkinObject::JudgeLine(element)) => element,
            ("DST_GROOVEGAUGE", SkinObject::GrooveGauge(gauge)) => &mut gauge.element,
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
        element.keyframes.push(parse_destination(line));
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
