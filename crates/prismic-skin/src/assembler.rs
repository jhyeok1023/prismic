//! 스킨 종류(플레이, 곡 선택)와 상관없이 CSV 줄을 오브젝트로 모을 때 같이 쓰는 도구.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::condition::OpTable;
use crate::csv::Line;
use crate::element::{Destination, Element, Source, parse_source};
use crate::image::{SkinImage, load_image};
use crate::path::PathResolver;
use crate::play::NumberAlign;
use crate::select::{NumberElement, NumberPadding};

/// LR2 시스템 이미지(`gr` 100 이상: STAGEFILE, BANNER 등)의 시작 번호.
pub(crate) const SYSTEM_IMAGE_BASE: i32 = 100;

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
    pub(crate) videos: Vec<SkinVideo>,
    accept_videos: bool,
}

impl ImageTable {
    pub(crate) fn new(accept_videos: bool) -> Self {
        Self {
            slots: Vec::new(),
            images: Vec::new(),
            videos: Vec::new(),
            accept_videos,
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
            return;
        };
        let index = self.images.len();
        self.images.push(None);
        if self.accept_videos && is_video(&path) {
            self.videos.push(SkinVideo { image: index, path });
            self.slots.push(ImageSlot::Video);
        } else {
            self.slots.push(ImageSlot::Pending(Some(path)));
        }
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

fn is_video(path: &std::path::Path) -> bool {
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
        let padding = match line.int(14) {
            1 => NumberPadding::Zero,
            2 => NumberPadding::FillerCell,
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
