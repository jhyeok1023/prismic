//! LR2 곡 선택 스킨(`#INFORMATION` 5). 커맨드 해석은 beatoraja `LR2SelectSkinLoader`와
//! `LR2SkinCSVLoader`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SelectSkinLoader.java
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinCSVLoader.java

use std::collections::{BTreeMap, BTreeSet};

use crate::assembler::{
    ImageTable, SYSTEM_IMAGE_BASE, SkinVideo, Unsupported, finalize_draw_ops, parse_number,
};
use crate::condition::OpTable;
use crate::csv::Line;
use crate::element::{Destination, Element, Source, parse_destination, parse_source};
use crate::header::SkinHeader;
use crate::image::SkinImage;
use crate::lr2font::{Lr2Font, load_lr2_font};
use crate::path::PathResolver;
use crate::play::{NumberAlign, SceneTimes};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectObject {
    Image(Element),
    Number(NumberElement),
    BarGraph(BarGraph),
    Text(TextElement),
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
    pub labels: [Option<Element>; BAR_LABEL_KIND_COUNT],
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
            labels: Default::default(),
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
}

/// 시스템 이미지 SRC는 이미지 목록이 다 모인 뒤 진짜 번호로 바꾼다. 그때까지 쓰는 임시 번호의 시작이다.
const SYSTEM_IMAGE_PLACEHOLDER_BASE: usize = usize::MAX / 2;
/// beatoraja `SkinSourceReference`: 100 스테이지파일, 101 배경, 102 배너, 110 투명(이름은 BLACK이지만
/// 알파 0), 111 흰색 1x1.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinSourceReference.java
const IMAGE_STAGEFILE: i32 = 100;
const IMAGE_BACKBMP: i32 = 101;
const IMAGE_BANNER: i32 = 102;
const IMAGE_TRANSPARENT: i32 = 110;
const IMAGE_WHITE: i32 = 111;
const BAR_GRAPH_VALUE_ID_BASE: i32 = 100;
const TRANSPARENT_PIXEL: [u8; 4] = [255, 0, 0, 0];
const WHITE_PIXEL: [u8; 4] = [255; 4];

struct Assembler<'a> {
    resolver: &'a PathResolver<'a>,
    images: ImageTable,
    used_system_images: BTreeSet<i32>,
    fonts: Vec<Option<crate::lr2font::LoadedFont>>,
    objects: Vec<SelectObject>,
    /// DST_IMAGE·DST_NUMBER·DST_TEXT가 붙을 `objects` 인덱스.
    current: Option<usize>,
    bar: BarSkin,
    scene_times: SceneTimes,
    unsupported: Unsupported,
}

pub(crate) fn assemble(
    header: SkinHeader,
    lines: &[Line],
    resolver: &PathResolver<'_>,
    ops: &mut OpTable,
) -> SelectSkin {
    let mut assembler = Assembler {
        resolver,
        images: ImageTable::new(true),
        used_system_images: BTreeSet::new(),
        fonts: Vec::new(),
        objects: Vec::new(),
        current: None,
        bar: BarSkin::default(),
        scene_times: SceneTimes::default(),
        unsupported: Unsupported::default(),
    };
    for line in lines {
        assembler.process(line);
    }
    assembler.unsupported.report();
    assembler.finish(header, ops)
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
            | "BAR_AVAILABLE" => {}
            "STARTINPUT" => self.scene_times.start_input_ms = line.int(1),
            "FADEOUT" => self.scene_times.fade_out_ms = line.int(1),
            "SCENETIME" => self.scene_times.scene_ms = line.int(1),
            "IMAGE" => self.images.push(line, self.resolver),
            "LR2FONT" => self.add_font(line),
            "SRC_IMAGE" => self.add_image(line),
            "SRC_NUMBER" => self.add_number(line),
            "SRC_TEXT" => self.add_text(line),
            "SRC_BARGRAPH" => self.add_bar_graph(line),
            "DST_IMAGE" | "DST_NUMBER" | "DST_TEXT" | "DST_BARGRAPH" => self.add_keyframe(line),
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
        let font = match self.resolver.resolve(line.text(1)) {
            None => {
                log::warn!(
                    "{}:{}: #LR2FONT file not found: {}",
                    line.file.display(),
                    line.line_number,
                    line.text(1)
                );
                None
            }
            Some(path) => match load_lr2_font(&path) {
                Ok(font) => Some(font),
                Err(error) => {
                    log::warn!("LR2 font {}: {error}", path.display());
                    None
                }
            },
        };
        self.fonts.push(font);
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
            self.system_source(line, gr)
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

    /// 시스템 이미지는 이미지 전체를 DST 크기로 늘려 그린다(SRC 좌표를 쓰지 않는다).
    fn system_source(&mut self, line: &Line, gr: i32) -> Option<Source> {
        if !matches!(
            gr,
            IMAGE_STAGEFILE | IMAGE_BACKBMP | IMAGE_BANNER | IMAGE_TRANSPARENT | IMAGE_WHITE
        ) {
            self.unsupported.mark(&format!("SRC system image {gr}"));
            return None;
        }
        self.used_system_images.insert(gr);
        let placeholder = SYSTEM_IMAGE_PLACEHOLDER_BASE + usize::try_from(gr).ok()?;
        Some(Source {
            x: 0,
            y: 0,
            w: -1,
            h: -1,
            div_x: 1,
            div_y: 1,
            ..parse_source(line, placeholder)
        })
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

    /// 열 순서: `#SRC_BARGRAPH, (NULL), gr, x, y, w, h, div_x, div_y, cycle, timer, type, muki`.
    /// 값 번호는 `type + 100`이다(beatoraja `LR2SkinCSVLoader` SRC_BARGRAPH).
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinCSVLoader.java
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
        self.push_object(SelectObject::BarGraph(BarGraph {
            element: Element {
                source,
                ..Element::default()
            },
            value_id: line.int(11) + BAR_GRAPH_VALUE_ID_BASE,
            direction: if line.int(12) == 1 {
                BarGraphDirection::Down
            } else {
                BarGraphDirection::Right
            },
        }));
    }

    /// 열 순서: `#SRC_TEXT, (NULL), font, st, align, edit, panel`. 입력 칸(edit)은 지원하지 않는다.
    fn text(line: &Line, text_id: i32) -> TextElement {
        TextElement {
            font: usize::try_from(line.int(2)).ok(),
            text_id,
            align: match line.int(4) {
                1 => TextAlign::Center,
                2 => TextAlign::Right,
                _ => TextAlign::Left,
            },
            track: Track::default(),
        }
    }

    fn add_text(&mut self, line: &Line) {
        let text = Self::text(line, line.int(3));
        self.push_object(SelectObject::Text(text));
    }

    fn add_keyframe(&mut self, line: &Line) {
        let Some(index) = self.current else {
            return;
        };
        let keyframe = parse_destination(line);
        let keyframes = match (line.command.as_str(), &mut self.objects[index]) {
            ("DST_IMAGE", SelectObject::Image(element))
            | ("DST_NUMBER", SelectObject::Number(NumberElement { element, .. }))
            | ("DST_BARGRAPH", SelectObject::BarGraph(BarGraph { element, .. })) => {
                &mut element.keyframes
            }
            ("DST_TEXT", SelectObject::Text(text)) => &mut text.track.keyframes,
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
            self.bar.titles[kind] = Some(Self::text(line, 0));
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

    fn add_bar_part_keyframe(&mut self, line: &Line, part: BarPart) {
        self.current = None;
        let Some(kind) = self.bar_index(line, part.count()) else {
            return;
        };
        if let Some(element) = self.bar_parts(part)[kind].as_mut() {
            element.keyframes.push(parse_destination(line));
        }
    }

    fn finish(mut self, header: SkinHeader, ops: &mut OpTable) -> SelectSkin {
        let mut images = std::mem::take(&mut self.images.images);
        let mut system_images = Vec::new();
        let mut real_index = BTreeMap::new();
        for &gr in &self.used_system_images {
            let index = images.len();
            real_index.insert(gr, index);
            let pixel = |rgba: [u8; 4]| {
                Some(SkinImage {
                    width: 1,
                    height: 1,
                    rgba: rgba.to_vec(),
                })
            };
            let (image, kind) = match gr {
                IMAGE_STAGEFILE => (None, Some(SystemImage::StageFile)),
                IMAGE_BACKBMP => (None, Some(SystemImage::BackBmp)),
                IMAGE_BANNER => (None, Some(SystemImage::Banner)),
                IMAGE_TRANSPARENT => (pixel(TRANSPARENT_PIXEL), None),
                _ => (pixel(WHITE_PIXEL), None),
            };
            images.push(image);
            if let Some(kind) = kind {
                system_images.push(SystemImageSlot { image: index, kind });
            }
        }
        let fonts = self
            .fonts
            .into_iter()
            .map(|font| {
                let mut loaded = font?;
                let base = images.len();
                images.extend(loaded.textures.into_iter().map(Some));
                for glyph in loaded.font.glyphs.values_mut() {
                    glyph.image += base;
                }
                Some(loaded.font)
            })
            .collect();

        let is_runtime = runtime_op_filter(ops);
        let finalize_element = |mut element: Element, ops: &mut OpTable| {
            element.draw_ops = finalize_draw_ops(&element.keyframes, ops, &is_runtime)?;
            if element.source.image >= SYSTEM_IMAGE_PLACEHOLDER_BASE {
                let gr =
                    i32::try_from(element.source.image - SYSTEM_IMAGE_PLACEHOLDER_BASE).ok()?;
                element.source.image = *real_index.get(&gr)?;
            }
            Some(element)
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
        for part in bar.lamps.iter_mut().chain(bar.labels.iter_mut()) {
            *part = part
                .take()
                .and_then(|element| finalize_element(element, ops));
        }

        SelectSkin {
            header,
            scene_times: self.scene_times,
            images,
            videos: self.images.videos,
            system_images,
            fonts,
            objects,
            bar,
        }
    }
}

#[derive(Clone, Copy)]
enum BarPart {
    Lamp,
    Label,
}

impl BarPart {
    fn count(self) -> usize {
        match self {
            Self::Lamp => BAR_LAMP_KIND_COUNT,
            Self::Label => BAR_LABEL_KIND_COUNT,
        }
    }
}
