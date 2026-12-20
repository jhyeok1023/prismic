//! 스킨 종류(플레이, 곡 선택)와 상관없이 CSV 줄을 오브젝트로 모을 때 같이 쓰는 도구.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use crate::condition::OpTable;
use crate::csv::Line;
use crate::element::{Destination, Element, Source, parse_destination, parse_source};
use crate::image::{SkinImage, SkinImageCache, load_image, load_images_in_parallel};
use crate::lr2font::{LoadedFont, Lr2Font, load_lr2_font, texture_paths};
use crate::path::PathResolver;
use crate::play::{NumberAlign, Slider, SliderDirection};
use crate::select::{
    BPM_CHART_COLOR_COUNT, BarGraph, BarGraphDirection, BpmChart, ImageIndex, NoteChart,
    NoteChartKind, NumberElement, NumberPadding, SystemImage, SystemImageSlot, TextAlign,
    TextElement, Track,
};

/// LR2 시스템 이미지(`gr` 100 이상: STAGEFILE, BANNER 등)의 시작 번호.
pub(crate) const SYSTEM_IMAGE_BASE: i32 = 100;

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
const TRANSPARENT_PIXEL: [u8; 4] = [255, 0, 0, 0];
const WHITE_PIXEL: [u8; 4] = [255; 4];
const BAR_GRAPH_VALUE_ID_BASE: i32 = 100;

const SIGNED_NUMBER_CELLS: i32 = 24;
const DIGIT_CELLS: i32 = 10;
const DIGIT_WITH_FILLER_CELLS: i32 = 11;

/// beatoraja가 `#IMAGE`를 동영상으로 여는 확장자(`VideoFormat.getAllExtensions`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/video/VideoFormat.java
const VIDEO_EXTENSIONS: [&str; 9] = [
    "mp4", "m4v", "wmv", "webm", "mpg", "mpeg", "m1v", "m2v", "avi",
];

/// `#IMAGE`로 지정한 동영상. 디코딩은 스킨 크레이트 밖에서 한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinVideo {
    /// `Source::image`가 가리키는 번호. 그 자리의 `images` 값은 `None`이다.
    pub image: usize,
    pub path: PathBuf,
}

enum ImageSlot {
    Pending(Option<PathBuf>),
    Loaded,
    Failed,
    Video,
}

/// `#IMAGE` 목록. 이미지는 SRC가 처음 가리킬 때 읽는다(쓰이지 않는 이미지는 디코딩하지 않는다).
pub(crate) struct ImageTable {
    slots: Vec<ImageSlot>,
    pub(crate) images: Vec<Option<SkinImage>>,
    /// `images`와 같은 순서의 파일 경로. 파일을 찾지 못했거나 동영상이면 `None`이다.
    pub(crate) paths: Vec<Option<PathBuf>>,
    pub(crate) videos: Vec<SkinVideo>,
    accept_videos: bool,
    /// `prefetch`로 미리 디코딩한 이미지와 폰트 텍스처. 가리킬 때 여기 있으면 다시 디코딩하지 않는다.
    pub(crate) prefetched: SkinImageCache,
}

impl ImageTable {
    pub(crate) fn new(accept_videos: bool) -> Self {
        Self {
            slots: Vec::new(),
            images: Vec::new(),
            paths: Vec::new(),
            videos: Vec::new(),
            accept_videos,
            prefetched: SkinImageCache::default(),
        }
    }

    /// SRC가 가리키는 `#IMAGE`와 `#LR2FONT` 텍스처를 조립 전에 한꺼번에 준비한다. `cache`에 있으면 공유하고, 없으면 여러 스레드로 디코딩한다.
    /// 이미지를 SRC가 처음 가리킬 때 하나씩 디코딩하면 한 스레드로 수백 장을 디코딩하게 되어서다.
    pub(crate) fn prefetch(
        &mut self,
        lines: &[Line],
        resolver: &PathResolver<'_>,
        font_chars: Option<&BTreeSet<char>>,
        cache: Option<&SkinImageCache>,
    ) {
        let mut decode = Vec::new();
        for path in prefetch_image_paths(lines, resolver, font_chars, self.accept_videos) {
            match cache.and_then(|cache| cache.get(&path)) {
                Some(image) => self.prefetched.insert(path, image),
                None => decode.push(path),
            }
        }
        for (path, result) in decode.iter().zip(load_images_in_parallel(&decode)) {
            // 실패는 SRC가 가리킬 때 다시 읽으며 경고한다.
            if let Ok(image) = result {
                self.prefetched.insert(path.clone(), image);
            }
        }
    }

    pub(crate) fn push(&mut self, line: &Line, resolver: &PathResolver<'_>) {
        let path = resolver.resolve(line.text(1));
        let Some(path) = path else {
            log::warn!(
                "{}:{}: #IMAGE file not found: {}",
                line.file.display(),
                line.line_number,
                line.text(1)
            );
            self.slots.push(ImageSlot::Pending(None));
            self.images.push(None);
            self.paths.push(None);
            return;
        };
        let index = self.images.len();
        self.images.push(None);
        if self.accept_videos && is_video(&path) {
            self.videos.push(SkinVideo { image: index, path });
            self.slots.push(ImageSlot::Video);
            self.paths.push(None);
        } else {
            self.paths.push(Some(path.clone()));
            self.slots.push(ImageSlot::Pending(Some(path)));
        }
    }

    fn image(&mut self, index: usize) -> Option<&SkinImage> {
        let slot = self.slots.get_mut(index)?;
        if let ImageSlot::Pending(path) = slot {
            let prefetched = &self.prefetched;
            let load = |path: &std::path::Path| match prefetched.get(path) {
                Some(image) => Ok(image),
                None => load_image(path),
            };
            *slot = match path.as_deref().map(|path| (path, load(path))) {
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
            ImageSlot::Pending(_) | ImageSlot::Failed | ImageSlot::Video => None,
        }
    }

    /// 이미지를 읽지 못한 SRC는 오브젝트를 만들지 않는다(beatoraja와 같음). 뒤따르는 DST도 버려진다.
    /// 시스템 이미지(`gr >= 100`)는 여기서 다루지 않는다. 동영상 SRC의 `-1` 폭·높이는 그대로 둔다.
    pub(crate) fn source(&mut self, line: &Line, unsupported: &mut Unsupported) -> Option<Source> {
        let gr = line.int(2);
        if gr >= SYSTEM_IMAGE_BASE {
            unsupported.mark("SRC with system image (gr >= 100)");
            return None;
        }
        let index = usize::try_from(gr).ok()?;
        let mut source = parse_source(line, index);
        if matches!(self.slots.get(index), Some(ImageSlot::Video)) {
            return Some(source);
        }
        let image = self.image(index)?;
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
}

/// `lines`(`#IF`를 평가한 뒤)에서 SRC가 가리키는 `#IMAGE` 파일과 `#LR2FONT` 텍스처 경로. 동영상과 시스템 이미지는 뺀다.
/// SRC 종류마다 이미지 번호 열을 따로 보지 않고 3번째 열로 본다. 이미지를 쓰지 않는 SRC가 있으면 쓰이지 않을
/// 이미지를 몇 장 더 디코딩할 뿐이다.
pub(crate) fn prefetch_image_paths(
    lines: &[Line],
    resolver: &PathResolver<'_>,
    font_chars: Option<&BTreeSet<char>>,
    accept_videos: bool,
) -> Vec<PathBuf> {
    let mut image_lines = Vec::new();
    let mut referenced = BTreeSet::new();
    let mut font_textures = Vec::new();
    for line in lines {
        if line.command == "LR2FONT"
            && let Some(font) = resolver.resolve(line.text(1))
        {
            font_textures.extend(texture_paths(&font, font_chars));
        } else if line.command == "IMAGE" {
            image_lines.push(line);
        } else if line.command.starts_with("SRC")
            && let Ok(gr) = usize::try_from(line.int(2))
            && gr < SYSTEM_IMAGE_BASE as usize
        {
            referenced.insert(gr);
        }
    }
    let mut paths: Vec<PathBuf> = referenced
        .into_iter()
        .filter_map(|gr| resolver.resolve(image_lines.get(gr)?.text(1)))
        .filter(|path| !(accept_videos && is_video(path)))
        .chain(font_textures)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

pub(crate) fn is_video(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|extension| {
        let extension = extension.to_string_lossy();
        VIDEO_EXTENSIONS
            .iter()
            .any(|video| extension.eq_ignore_ascii_case(video))
    })
}

/// 지원하지 않는 커맨드를 종류별로 세어 로드 끝에 한 번씩 경고한다.
#[derive(Default)]
pub(crate) struct Unsupported {
    counts: BTreeMap<String, usize>,
}

impl Unsupported {
    pub(crate) fn mark(&mut self, feature: &str) {
        *self.counts.entry(feature.to_owned()).or_default() += 1;
    }

    pub(crate) fn report(&self) {
        for (feature, count) in &self.counts {
            log::warn!("unsupported skin feature {feature}: {count} lines ignored");
        }
    }
}

/// 그릴 수 없으면 `None`, 그릴 수 있으면 그리는 중에 평가할 op만 돌려준다.
/// 그리기 조건은 op가 하나라도 있는 첫 DST의 것만 쓴다(beatoraja `SkinObject.setDestination`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinObject.java
pub(crate) fn finalize_draw_ops(
    keyframes: &[Destination],
    ops: &mut OpTable,
    is_runtime_op: &dyn Fn(i32) -> bool,
) -> Option<Vec<i32>> {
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

/// `#SRC_NUMBER`류 줄을 숫자로 읽는다. `source`는 그 줄의 SRC다.
/// 열 순서: `#SRC_NUMBER, (NULL), gr, x, y, w, h, div_x, div_y, cycle, timer, num, align, keta, zeropadding, space`.
pub(crate) fn parse_number(
    line: &Line,
    source: Source,
    unsupported: &mut Unsupported,
) -> Option<NumberElement> {
    let total_cells = source.div_x * source.div_y;
    if total_cells < DIGIT_CELLS {
        unsupported.mark(&format!("#{} with fewer than 10 cells", line.command));
        return None;
    }
    let signed = total_cells % SIGNED_NUMBER_CELLS == 0;
    let (cells_per_frame, padding, extra_digit) = if signed {
        // beatoraja `LR2SkinCSVLoader`는 부호 있는 숫자의 zeropadding 열이 비면 2로 본다. 그러면 부호가 맨 왼쪽 칸에
        // 고정되고, LITONE5 스코어 그래프는 이것을 이용해 부호 칸에만 그린 `TARGET:` 라벨을 x 위치에 고정한다.
        // 0으로 읽으면 부호가 숫자 바로 왼쪽으로 따라와 라벨이 옆 숫자와 겹친다.
        let padding = match (line.text(14).is_empty(), line.int(14)) {
            (true, _) | (false, 2) => NumberPadding::FillerCell,
            (false, 1) => NumberPadding::Zero,
            _ => NumberPadding::Blank,
        };
        (SIGNED_NUMBER_CELLS, padding, 1)
    } else if total_cells % DIGIT_CELLS == 0 {
        (DIGIT_CELLS, NumberPadding::Blank, 0)
    } else {
        (DIGIT_WITH_FILLER_CELLS, NumberPadding::FillerCell, 0)
    };
    let align = match line.int(12) {
        1 => NumberAlign::Left,
        2 => NumberAlign::Center,
        _ => NumberAlign::Right,
    };
    Some(NumberElement {
        element: Element {
            source,
            ..Element::default()
        },
        value_id: line.int(11),
        align,
        digits: u32::try_from(line.int(13) + extra_digit).unwrap_or(0),
        padding,
        signed,
        cells_per_frame: cells_per_frame as u32,
        space_px: line.int(15),
    })
}

/// 스킨이 쓰는 시스템 이미지(`gr >= 100`). SRC에는 임시 번호를 주고, 이미지 목록이 다 모이면 `finish`로 자리를 만든다.
#[derive(Default)]
pub(crate) struct SystemImages {
    used: BTreeSet<i32>,
}

/// `SystemImages::finish` 결과. 임시 번호를 진짜 이미지 번호로 바꾼다.
pub(crate) struct SystemImageMap {
    real_index: BTreeMap<i32, usize>,
    pub(crate) slots: Vec<SystemImageSlot>,
}

impl SystemImages {
    /// 시스템 이미지는 이미지 전체를 DST 크기로 늘려 그린다(SRC 좌표를 쓰지 않는다).
    /// `allowed`에 없는 종류(곡마다 바뀌는 이미지 중 그 화면에 없는 것)는 지원하지 않는다.
    pub(crate) fn source(
        &mut self,
        line: &Line,
        unsupported: &mut Unsupported,
        allowed: &[SystemImage],
    ) -> Option<Source> {
        let gr = line.int(2);
        let supported = match gr {
            IMAGE_TRANSPARENT | IMAGE_WHITE => true,
            _ => system_image_kind(gr).is_some_and(|kind| allowed.contains(&kind)),
        };
        if !supported {
            unsupported.mark(&format!("SRC system image {gr}"));
            return None;
        }
        self.used.insert(gr);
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

    /// 흰 1x1(gr 111) 전체를 가리키는 SRC. 단색 사각형을 그리는 오브젝트가 쓴다.
    pub(crate) fn white_source(&mut self) -> Source {
        self.used.insert(IMAGE_WHITE);
        Source {
            image: SYSTEM_IMAGE_PLACEHOLDER_BASE + IMAGE_WHITE as usize,
            w: -1,
            h: -1,
            div_x: 1,
            div_y: 1,
            ..Source::default()
        }
    }

    /// 쓰인 시스템 이미지 자리를 `images` 뒤에 붙인다. 흑·백은 1x1 이미지이고, 곡마다 바뀌는 이미지는 `None`이다.
    pub(crate) fn finish(self, images: &mut Vec<Option<SkinImage>>) -> SystemImageMap {
        let mut real_index = BTreeMap::new();
        let mut slots = Vec::new();
        for gr in self.used {
            let index = images.len();
            real_index.insert(gr, index);
            let pixel = |rgba: [u8; 4]| SkinImage {
                width: 1,
                height: 1,
                rgba: Arc::new(rgba.to_vec()),
            };
            match system_image_kind(gr) {
                Some(kind) => {
                    images.push(None);
                    slots.push(SystemImageSlot { image: index, kind });
                }
                None if gr == IMAGE_TRANSPARENT => images.push(Some(pixel(TRANSPARENT_PIXEL))),
                None => images.push(Some(pixel(WHITE_PIXEL))),
            }
        }
        SystemImageMap { real_index, slots }
    }
}

fn system_image_kind(gr: i32) -> Option<SystemImage> {
    match gr {
        IMAGE_STAGEFILE => Some(SystemImage::StageFile),
        IMAGE_BACKBMP => Some(SystemImage::BackBmp),
        IMAGE_BANNER => Some(SystemImage::Banner),
        _ => None,
    }
}

impl SystemImageMap {
    /// 임시 번호를 가리키는 SRC를 진짜 번호로 바꾼다. 자리가 없으면 `None`.
    pub(crate) fn resolve(&self, mut element: Element) -> Option<Element> {
        if element.source.image >= SYSTEM_IMAGE_PLACEHOLDER_BASE {
            let gr = i32::try_from(element.source.image - SYSTEM_IMAGE_PLACEHOLDER_BASE).ok()?;
            element.source.image = *self.real_index.get(&gr)?;
        }
        Some(element)
    }
}

/// `#LR2FONT`를 읽는다. 읽지 못하면 경고하고 `None`(그 폰트를 쓰는 글자는 시스템 폰트로 그린다).
/// `font_chars`가 있으면 그 글자가 든 텍스처만 읽는다(`load_lr2_font`).
pub(crate) fn load_font(
    line: &Line,
    resolver: &PathResolver<'_>,
    font_chars: Option<&BTreeSet<char>>,
    prefetched: &SkinImageCache,
) -> Option<LoadedFont> {
    let Some(path) = resolver.resolve(line.text(1)) else {
        log::warn!(
            "{}:{}: #LR2FONT file not found: {}",
            line.file.display(),
            line.line_number,
            line.text(1)
        );
        return None;
    };
    match load_lr2_font(&path, font_chars, prefetched) {
        Ok(font) => Some(font),
        Err(error) => {
            log::warn!("LR2 font {}: {error}", path.display());
            None
        }
    }
}

/// 폰트 텍스처를 `images` 뒤에 붙이고 글리프가 그 번호를 가리키게 한다. 붙인 텍스처의 파일 경로도 같은 순서로 돌려준다.
pub(crate) fn append_fonts(
    fonts: Vec<Option<LoadedFont>>,
    images: &mut Vec<Option<SkinImage>>,
) -> (Vec<Option<Lr2Font>>, Vec<PathBuf>) {
    let mut paths = Vec::new();
    let fonts = fonts
        .into_iter()
        .map(|font| {
            let mut loaded = font?;
            let base = images.len();
            images.extend(loaded.textures.into_iter().map(Some));
            paths.extend(loaded.texture_paths);
            for glyph in loaded.font.glyphs.values_mut() {
                glyph.image += base;
            }
            Some(loaded.font)
        })
        .collect();
    (fonts, paths)
}

/// 열 순서: `#SRC_TEXT, (NULL), font, st, align, edit, panel`. 입력 칸(edit)은 지원하지 않는다.
pub(crate) fn parse_text(line: &Line, text_id: i32) -> TextElement {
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

/// 열 순서: `#SRC_SLIDER, (NULL), gr, x, y, w, h, div_x, div_y, cycle, timer, muki, range, type`.
/// `references_number`면 `#SRC_SLIDER_REFNUMBER`이고 type이 숫자 번호, 15·16번 열이 그 숫자의 min·max다
/// (beatoraja `LR2SkinCSVLoader` SRC_SLIDER_REFNUMBER).
pub(crate) fn parse_slider(line: &Line, source: Source, references_number: bool) -> Slider {
    let direction = match line.int(11) {
        1 => SliderDirection::Right,
        2 => SliderDirection::Down,
        3 => SliderDirection::Left,
        _ => SliderDirection::Up,
    };
    Slider {
        element: Element {
            source,
            ..Element::default()
        },
        direction,
        range_px: line.int(12),
        value_id: line.int(13),
        number_range: references_number.then(|| [line.int(15), line.int(16)]),
    }
}

/// 열 순서: `#SRC_BARGRAPH, (NULL), gr, x, y, w, h, div_x, div_y, cycle, timer, type, muki`.
/// 값 번호는 `type + 100`이다(beatoraja `LR2SkinCSVLoader` SRC_BARGRAPH).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinCSVLoader.java
pub(crate) fn parse_bar_graph(line: &Line, source: Source) -> BarGraph {
    BarGraph {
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
    }
}

/// 색 열이 비었거나 읽지 못할 때 쓰는 beatoraja `SkinBPMGraph`의 기본값.
const BPM_CHART_DEFAULT_COLORS: [[u8; 3]; BPM_CHART_COLOR_COUNT] = [
    [0x00, 0xff, 0x00],
    [0x00, 0x00, 0xff],
    [0xff, 0x00, 0x00],
    [0xff, 0xff, 0x00],
    [0xff, 0x00, 0xff],
    [0x7f, 0x7f, 0x7f],
];
const BPM_CHART_DEFAULT_DELAY_MS: i32 = 0;
const BPM_CHART_DEFAULT_LINE_WIDTH_PX: i32 = 2;
const BPM_CHART_FIRST_COLOR_COLUMN: usize = 5;

const HEX_COLOR_DIGITS: usize = 6;

/// 그래프 오브젝트(SRC 이미지 없이 흰 1x1을 칠해 그린다). 그래프 크기 `w`×`h`는 첫 DST 키프레임 자리에 넣어 두고,
/// DST가 오면 `chart_destination`으로 쓰고 다 모이면 그 자리를 뺀다.
pub(crate) fn chart_element(white: Source, line: &Line, w: i32, h: i32) -> Element {
    Element {
        source: white,
        keyframes: vec![Destination {
            w,
            h,
            ..parse_destination(line)
        }],
        ..Element::default()
    }
}

/// beatoraja는 그래프 DST의 y를 그래프 아래 변으로 읽고(`y = 높이 - values[4]`) DST 폭·높이 대신 SRC의 그래프 크기를 쓴다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2ResultSkinLoader.java
pub(crate) fn chart_destination(keyframe: Destination, size: &Destination) -> Destination {
    Destination {
        y: keyframe.y - size.h,
        w: size.w,
        h: size.h,
        ..keyframe
    }
}

/// 열 순서: `#SRC_NOTECHART_1P, type, gr, x, y, w, h, div_x, div_y, cycle, timer, field_w, field_h, start, end,
/// delay, backTexOff, orderReverse, noGap, noGapX`. 곡 선택·결과·플레이가 같다.
pub(crate) fn parse_note_chart(
    line: &Line,
    white: Source,
    unsupported: &mut Unsupported,
) -> Option<NoteChart> {
    let kind = match line.int(1) {
        0 => NoteChartKind::Notes,
        1 => NoteChartKind::Judge,
        2 => NoteChartKind::EarlyLate,
        _ => {
            unsupported.mark(&format!("#{} type outside 0..=2", line.command));
            return None;
        }
    };
    Some(NoteChart {
        element: chart_element(white, line, line.int(11), line.int(12)),
        kind,
        delay_ms: line.int(15),
        background_off: line.int(16) == 1,
        order_reverse: line.int(17) == 1,
        no_gap: line.int(18) == 1,
        no_gap_x: line.int(19) == 1,
    })
}

/// 열 순서: `#SRC_BPMCHART, field_w, field_h, delay, line_width, main, min, max, other, stop, transition`.
pub(crate) fn parse_bpm_chart(line: &Line, white: Source) -> BpmChart {
    let positive_or = |value: i32, default: i32| if value > 0 { value } else { default };
    let colors = std::array::from_fn(|index| {
        parse_hex_color(line.text(BPM_CHART_FIRST_COLOR_COLUMN + index))
            .unwrap_or(BPM_CHART_DEFAULT_COLORS[index])
    });
    BpmChart {
        element: chart_element(white, line, line.int(1), line.int(2)),
        delay_ms: positive_or(line.int(3), BPM_CHART_DEFAULT_DELAY_MS),
        line_width_px: positive_or(line.int(4), BPM_CHART_DEFAULT_LINE_WIDTH_PX),
        colors,
    }
}

/// `#SRC_BUTTON`. 15번 열(값 수)이 양수면 칸들을 값 수만큼 묶는다. 아니면 칸 하나가 값 하나다.
pub(crate) fn parse_image_index(line: &Line, mut source: Source) -> ImageIndex {
    // 11~13번 열은 그리기 조건이 아니라 버튼 번호와 클릭 설정이다.
    source.ops = [0; 3];
    let cells = (source.div_x * source.div_y).max(1);
    let value_count = line.int(15);
    let cells_per_value = if value_count > 0 {
        (cells / value_count).max(1)
    } else {
        1
    };
    ImageIndex {
        element: Element {
            source,
            ..Element::default()
        },
        value_id: line.int(11),
        cells_per_value: cells_per_value as u32,
    }
}

/// beatoraja `SkinBPMGraph.normalizeColorString`처럼 16진수가 아닌 글자를 버리고 앞 6자리를 RGB로 읽는다.
pub(crate) fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let digits: String = text
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(HEX_COLOR_DIGITS)
        .collect();
    if digits.len() < HEX_COLOR_DIGITS {
        return None;
    }
    let value = u32::from_str_radix(&digits, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b])
}
