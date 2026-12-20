//! 화면 종류와 상관없이 쓰는 변환: 이미지 소스, destination 키프레임, 숫자·글자·슬라이더·막대 그래프.
//! destination → 오브젝트 해석은 beatoraja `JSONSkinLoader.loadJsonSkin`·`JsonSkinObjectLoader`를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/json/JsonSkinObjectLoader.java

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use prismic_skin::{
    BarGraph, BarGraphDirection, Destination, Element, ImageIndex, Lr2Font, NumberAlign,
    NumberElement, NumberPadding, OffsetTable, SkinHeader, SkinImage, SkinImageCache, SkinVideo,
    Slider, SliderDirection, Source, StretchType, SystemImage, SystemImageSlot, TextAlign,
    TextElement, Track,
};

use crate::Loaded;
use crate::bake::{Baker, NumberRef};
use crate::model::{
    AnimationDef, DestinationDef, GraphDef, ImageDef, ImageSetDef, SceneDoc, SkinDoc, SliderDef,
    SourceRect, TextDef, ValueDef,
};

/// beatoraja `SkinSourceReference` 번호. destination id가 음수 정수면 이 번호의 내장 이미지다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinSourceReference.java
pub(crate) const IMAGE_STAGEFILE: i32 = 100;
pub(crate) const IMAGE_BACKBMP: i32 = 101;
pub(crate) const IMAGE_BANNER: i32 = 102;
pub(crate) const IMAGE_TRANSPARENT: i32 = 110;
pub(crate) const IMAGE_WHITE: i32 = 111;
const TRANSPARENT_PIXEL: [u8; 4] = [255, 0, 0, 0];
const WHITE_PIXEL: [u8; 4] = [255; 4];

const SIGNED_NUMBER_CELLS: i32 = 24;
const DIGIT_CELLS: i32 = 10;
const DIGIT_WITH_FILLER_CELLS: i32 = 11;

/// destination `id`가 가리키는 정의. 찾는 순서는 beatoraja `JsonSkinObjectLoader.loadSkinObject`와
/// 화면별 로더(note, judge, hiddenCover, liftCover, bga, songlist)를 이은 것이다. 인덱스는 `SkinDoc`의 각 목록이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// 음수 정수 id(-100 = 스테이지파일 등). 값은 양수 번호다.
    Builtin(i32),
    Image(usize),
    ImageSet(usize),
    Value(usize),
    FloatValue(usize),
    Text(usize),
    Slider(usize),
    Graph(usize),
    GaugeGraph(usize),
    JudgeGraph(usize),
    BpmGraph(usize),
    HitErrorVisualizer(usize),
    TimingVisualizer(usize),
    TimingDistributionGraph(usize),
    Gauge,
    Note,
    Judge(usize),
    HiddenCover(usize),
    LiftCover(usize),
    Bga,
    SongList,
    Unknown,
}

/// 변환 중 상태. 화면별 변환(`play`, `select`, `decide`, `result`)이 하나씩 만든다.
pub(crate) struct Converter {
    pub(crate) skin_path: PathBuf,
    pub(crate) skin_dir: PathBuf,
    pub(crate) header: SkinHeader,
    pub(crate) offsets: OffsetTable,
    pub(crate) scene: SceneDoc,
    pub(crate) doc: SkinDoc,
    pub(crate) baker: Baker,
    /// 스킨 좌표계 높이. beatoraja 좌표(왼쪽 아래 원점)를 prismic 좌표(왼쪽 위 원점)로 뒤집을 때 쓴다.
    pub(crate) skin_height: i32,
    pub(crate) images: Vec<Option<SkinImage>>,
    pub(crate) image_paths: Vec<Option<PathBuf>>,
    pub(crate) videos: Vec<SkinVideo>,
    pub(crate) system_images: Vec<SystemImageSlot>,
    /// `font::load_fonts`가 채운다. `TextElement::font`가 가리킨다.
    pub(crate) fonts: Vec<Option<Lr2Font>>,
    /// font id → `fonts` 인덱스.
    pub(crate) font_index: BTreeMap<String, usize>,
    /// source id → `images` 인덱스. 읽지 못한 소스는 없다.
    source_index: BTreeMap<String, usize>,
    builtin_index: BTreeMap<i32, usize>,
    allowed_system_images: Vec<SystemImage>,
    unsupported: BTreeMap<String, usize>,
    // mlua 값 핸들은 상태를 약하게 가리키므로 `doc`의 함수를 부르는 동안 Lua 상태를 살려 둔다.
    _sandbox: crate::sandbox::Sandbox,
}

impl Converter {
    /// 스킨의 이미지 소스를 모두 여러 스레드로 읽는다. 동영상은 `accept_videos`일 때만 `videos`에 넣는다.
    /// `allowed_system_images`는 이 화면에서 곡마다 채우는 시스템 이미지 종류다.
    pub(crate) fn new(
        loaded: Loaded,
        accept_videos: bool,
        allowed_system_images: &[SystemImage],
    ) -> Self {
        let Loaded {
            skin_path,
            skin_dir,
            header,
            selection,
            doc,
            baker,
            sandbox,
            image_cache,
        } = loaded;
        // 소스 디코딩 뒤에 함수를 굽기 시작하므로 실행 시간 한도를 다시 잰다.
        sandbox.reset_deadline();
        let mut converter = Self {
            _sandbox: sandbox,
            skin_path,
            skin_height: doc.header.h,
            skin_dir,
            header,
            offsets: selection.offsets.clone(),
            scene: doc.scene,
            doc,
            baker,
            images: Vec::new(),
            image_paths: Vec::new(),
            videos: Vec::new(),
            system_images: Vec::new(),
            fonts: Vec::new(),
            font_index: BTreeMap::new(),
            source_index: BTreeMap::new(),
            builtin_index: BTreeMap::new(),
            allowed_system_images: allowed_system_images.to_vec(),
            unsupported: BTreeMap::new(),
        };
        converter.load_sources(accept_videos, &selection.file_choices, image_cache.as_ref());
        converter
    }

    fn load_sources(
        &mut self,
        accept_videos: bool,
        file_choices: &[(String, Option<String>)],
        cache: Option<&SkinImageCache>,
    ) {
        let mut cached = Vec::new();
        let mut decode = Vec::new();
        let mut decode_ids = Vec::new();
        let sources = std::mem::take(&mut self.doc.source);
        for source in &sources {
            let absolute = self.skin_dir.join(source.path.replace('\\', "/"));
            let key = absolute.to_string_lossy().to_lowercase();
            let choice = file_choices
                .iter()
                .find(|(pattern, _)| *pattern == key)
                .and_then(|(_, choice)| choice.clone());
            let Some(path) = prismic_skin::resolve_skin_file(&absolute, choice.as_deref()) else {
                log::warn!(
                    "{}: source {} not found: {}",
                    self.skin_path.display(),
                    source.id,
                    source.path
                );
                continue;
            };
            if prismic_skin::is_skin_video(&path) {
                if accept_videos {
                    let index = self.images.len();
                    self.images.push(None);
                    self.image_paths.push(None);
                    self.videos.push(SkinVideo { image: index, path });
                    self.source_index.insert(source.id.clone(), index);
                } else {
                    self.mark_unsupported("video source on this screen");
                }
                continue;
            }
            match cache.and_then(|cache| cache.get(&path)) {
                Some(image) => cached.push((source.id.clone(), path, image)),
                None => {
                    decode.push(path);
                    decode_ids.push(source.id.clone());
                }
            }
        }
        self.doc.source = sources;
        for (id, path, image) in cached {
            let index = self.images.len();
            self.images.push(Some(image));
            self.image_paths.push(Some(path));
            self.source_index.insert(id, index);
        }
        for ((path, id), image) in decode
            .iter()
            .zip(decode_ids)
            .zip(prismic_skin::load_skin_images(&decode))
        {
            if image.is_none() {
                continue;
            }
            let index = self.images.len();
            self.images.push(image);
            self.image_paths.push(Some(path.clone()));
            self.source_index.insert(id, index);
        }
    }

    /// 같은 종류는 한 번만 세고, 변환이 끝나면 `finish_warnings`로 모아 남긴다.
    pub(crate) fn mark_unsupported(&mut self, feature: &str) {
        *self.unsupported.entry(feature.to_owned()).or_default() += 1;
    }

    pub(crate) fn finish_warnings(&self) {
        if !self.unsupported.is_empty() {
            log::warn!(
                "{}: unsupported skin parts skipped: {:?}",
                self.skin_path.display(),
                self.unsupported
            );
        }
    }

    pub(crate) fn target(&self, id: &str) -> Target {
        if let Ok(number) = id.trim().parse::<i32>()
            && number < 0
        {
            return Target::Builtin(-number);
        }
        let doc = &self.doc;
        let position = |ids: &mut dyn Iterator<Item = &String>| {
            ids.enumerate()
                .find(|(_, other)| *other == id)
                .map(|(index, _)| index)
        };
        if let Some(index) = position(&mut doc.image.iter().map(|d| &d.id)) {
            return Target::Image(index);
        }
        if let Some(index) = position(&mut doc.imageset.iter().map(|d| &d.id)) {
            return Target::ImageSet(index);
        }
        if let Some(index) = position(&mut doc.value.iter().map(|d| &d.id)) {
            return Target::Value(index);
        }
        if let Some(index) = position(&mut doc.floatvalue.iter().map(|d| &d.value_def.id)) {
            return Target::FloatValue(index);
        }
        if let Some(index) = position(&mut doc.text.iter().map(|d| &d.id)) {
            return Target::Text(index);
        }
        if let Some(index) = position(&mut doc.slider.iter().map(|d| &d.id)) {
            return Target::Slider(index);
        }
        if let Some(index) = position(&mut doc.graph.iter().map(|d| &d.id)) {
            return Target::Graph(index);
        }
        if let Some(index) = position(&mut doc.gaugegraph.iter().map(|d| &d.id)) {
            return Target::GaugeGraph(index);
        }
        if let Some(index) = position(&mut doc.judgegraph.iter().map(|d| &d.id)) {
            return Target::JudgeGraph(index);
        }
        if let Some(index) = position(&mut doc.bpmgraph.iter().map(|d| &d.id)) {
            return Target::BpmGraph(index);
        }
        if let Some(index) = position(&mut doc.hiterrorvisualizer.iter().map(|d| &d.id)) {
            return Target::HitErrorVisualizer(index);
        }
        if let Some(index) = position(&mut doc.timingvisualizer.iter().map(|d| &d.id)) {
            return Target::TimingVisualizer(index);
        }
        if let Some(index) = position(&mut doc.timingdistributiongraph.iter().map(|d| &d.id)) {
            return Target::TimingDistributionGraph(index);
        }
        if doc.gauge.as_ref().is_some_and(|gauge| gauge.id == id) {
            return Target::Gauge;
        }
        if doc.note.as_ref().is_some_and(|note| note.id == id) {
            return Target::Note;
        }
        if let Some(index) = position(&mut doc.judge.iter().map(|d| &d.id)) {
            return Target::Judge(index);
        }
        if let Some(index) = position(&mut doc.hidden_cover.iter().map(|d| &d.id)) {
            return Target::HiddenCover(index);
        }
        if let Some(index) = position(&mut doc.lift_cover.iter().map(|d| &d.id)) {
            return Target::LiftCover(index);
        }
        if doc.bga.as_deref() == Some(id) {
            return Target::Bga;
        }
        if doc.songlist.as_ref().is_some_and(|list| list.id == id) {
            return Target::SongList;
        }
        Target::Unknown
    }

    pub(crate) fn image_def(&self, id: &str) -> Option<&ImageDef> {
        self.doc.image.iter().find(|image| image.id == id)
    }

    pub(crate) fn value_def(&self, id: &str) -> Option<&ValueDef> {
        self.doc.value.iter().find(|value| value.id == id)
    }

    /// 이미지 크기(px). 없는 번호는 `None`.
    pub(crate) fn image_size(&self, index: usize) -> Option<[i32; 2]> {
        let image = self.images.get(index)?.as_ref()?;
        Some([
            i32::try_from(image.width).ok()?,
            i32::try_from(image.height).ok()?,
        ])
    }

    /// SRC 필드를 `Source`로. `w`·`h`가 음수(-1)면 이미지 전체 크기다(beatoraja `getSourceImage`).
    /// 동영상 소스는 크기를 모르므로 `w`·`h`를 그대로 둔다.
    pub(crate) fn source(&mut self, rect: &SourceRect, what: &str) -> Option<Source> {
        let Some(&image) = self.source_index.get(&rect.src) else {
            self.mark_unsupported("image whose source is missing");
            return None;
        };
        let timer = self.baker.timer(&rect.timer, what);
        let (mut w, mut h) = (rect.w, rect.h);
        if let Some([width, height]) = self.image_size(image) {
            if w < 0 {
                w = width;
            }
            if h < 0 {
                h = height;
            }
        }
        Some(Source {
            image,
            x: rect.x,
            y: rect.y,
            w,
            h,
            div_x: rect.divx.max(1),
            div_y: rect.divy.max(1),
            cycle_ms: rect.cycle,
            timer,
            ops: [0; 3],
        })
    }

    /// 내장 이미지(흰색·투명 1x1, 곡별 시스템 이미지) 전체를 가리키는 SRC. 이 화면에 없는 종류면 `None`.
    pub(crate) fn builtin_source(&mut self, id: i32) -> Option<Source> {
        let kind = match id {
            IMAGE_STAGEFILE => Some(SystemImage::StageFile),
            IMAGE_BACKBMP => Some(SystemImage::BackBmp),
            IMAGE_BANNER => Some(SystemImage::Banner),
            IMAGE_TRANSPARENT | IMAGE_WHITE => None,
            _ => {
                self.mark_unsupported(&format!("builtin image {id}"));
                return None;
            }
        };
        if let Some(kind) = kind
            && !self.allowed_system_images.contains(&kind)
        {
            self.mark_unsupported(&format!("builtin image {id} on this screen"));
            return None;
        }
        let index = match self.builtin_index.get(&id) {
            Some(index) => *index,
            None => {
                let index = self.images.len();
                let pixel = |rgba: [u8; 4]| SkinImage {
                    width: 1,
                    height: 1,
                    rgba: Arc::new(rgba.to_vec()),
                };
                match kind {
                    Some(kind) => {
                        self.images.push(None);
                        self.system_images
                            .push(SystemImageSlot { image: index, kind });
                    }
                    None if id == IMAGE_TRANSPARENT => {
                        self.images.push(Some(pixel(TRANSPARENT_PIXEL)));
                    }
                    None => self.images.push(Some(pixel(WHITE_PIXEL))),
                }
                self.image_paths.push(None);
                self.builtin_index.insert(id, index);
                index
            }
        };
        Some(Source {
            image: index,
            x: 0,
            y: 0,
            w: -1,
            h: -1,
            div_x: 1,
            div_y: 1,
            ..Source::default()
        })
    }

    /// 흰 1x1 전체. 그래프처럼 단색 사각형을 칠하는 오브젝트가 쓴다.
    pub(crate) fn white_source(&mut self) -> Source {
        self.builtin_source(IMAGE_WHITE)
            .expect("white builtin image is always allowed")
    }

    /// 키프레임. 생략한 값은 첫 키프레임이면 기본값(위치 0, 색 255), 그 뒤는 앞 키프레임 값이다(beatoraja `setDestination`).
    /// y는 `skin_height - y - h`로 뒤집는다.
    pub(crate) fn keyframes(&mut self, dst: &DestinationDef, what: &str) -> Vec<Destination> {
        let timer = self.baker.timer_with_condition(&dst.timer, what).0;
        let mut previous: Option<Destination> = None;
        let mut beatoraja_y = 0;
        let mut keyframes = Vec::with_capacity(dst.dst.len());
        for animation in &dst.dst {
            let base = previous.unwrap_or(Destination {
                time_ms: 0,
                x: 0,
                y: 0,
                w: 0,
                h: 0,
                accel: 0,
                a: 255,
                r: 255,
                g: 255,
                b: 255,
                blend: dst.blend,
                filter: dst.filter,
                angle: 0,
                center: dst.center,
                loop_ms: dst.loop_ms,
                timer,
                ops: [0; 3],
            });
            beatoraja_y = animation.y.unwrap_or(beatoraja_y);
            let h = animation.h.unwrap_or(base.h);
            let keyframe = Destination {
                time_ms: animation.time.unwrap_or(base.time_ms),
                x: animation.x.unwrap_or(base.x),
                y: self.skin_height - beatoraja_y - h,
                w: animation.w.unwrap_or(base.w),
                h,
                accel: animation.acc.unwrap_or(base.accel),
                a: animation.a.unwrap_or(base.a),
                r: animation.r.unwrap_or(base.r),
                g: animation.g.unwrap_or(base.g),
                b: animation.b.unwrap_or(base.b),
                angle: animation.angle.unwrap_or(base.angle),
                ..base
            };
            keyframes.push(keyframe);
            previous = Some(keyframe);
        }
        keyframes
    }

    /// 키프레임 하나짜리 사각형(`NoteSet.dst` 레인 영역 등)을 prismic 좌표로. 생략한 값은 0이다.
    pub(crate) fn rect(&self, animation: &AnimationDef) -> Destination {
        let h = animation.h.unwrap_or(0);
        Destination {
            time_ms: 0,
            x: animation.x.unwrap_or(0),
            y: self.skin_height - animation.y.unwrap_or(0) - h,
            w: animation.w.unwrap_or(0),
            h,
            accel: 0,
            a: 255,
            r: 255,
            g: 255,
            b: 255,
            blend: 0,
            filter: 0,
            angle: 0,
            center: 0,
            loop_ms: 0,
            timer: 0,
            ops: [0; 3],
        }
    }

    /// 오프셋 번호(`offsets` + `offset`). 0은 뺀다.
    pub(crate) fn offset_ids(dst: &DestinationDef) -> Vec<i32> {
        let mut ids: Vec<i32> = dst.offsets.iter().copied().filter(|&id| id != 0).collect();
        if dst.offset != 0 && !ids.contains(&dst.offset) {
            ids.push(dst.offset);
        }
        ids
    }

    /// `source`를 `dst`로 그리는 `Element`. 그리기 조건이 로드 때 거짓이거나 키프레임이 없으면 `None`.
    pub(crate) fn element(&mut self, dst: &DestinationDef, source: Source) -> Option<Element> {
        let what = format!("destination {}", dst.id);
        let (_, timer_condition) = self.baker.timer_with_condition(&dst.timer, &what);
        let condition = self
            .baker
            .condition(&dst.op, &dst.draw, timer_condition, &what)?;
        let keyframes = self.keyframes(dst, &what);
        if keyframes.is_empty() {
            return None;
        }
        Some(Element {
            source,
            keyframes,
            draw_ops: condition.ops,
            draw_table: condition.table,
            stretch: if dst.stretch >= 0 {
                StretchType::from_lr2(dst.stretch)
            } else {
                StretchType::default()
            },
            offset_ids: Self::offset_ids(dst),
        })
    }

    /// 그림 없이 위치·조건만 있는 `Track`.
    pub(crate) fn track(&mut self, dst: &DestinationDef) -> Option<Track> {
        let element = self.element(dst, Source::default())?;
        Some(Track {
            keyframes: element.keyframes,
            draw_ops: element.draw_ops,
            draw_table: element.draw_table,
            offset_ids: element.offset_ids,
        })
    }

    /// `image` 정의를 그리는 오브젝트. `len > 1`이면 칸을 `len`묶음으로 나눠 `ref`로 고르는 `ImageIndex`다.
    pub(crate) fn image(&mut self, image: &ImageDef, dst: &DestinationDef) -> Option<ImageObject> {
        let what = format!("image {}", image.id);
        if image.has_act {
            self.mark_unsupported("image click action (act)");
        }
        let source = self.source(&image.rect, &what)?;
        let element = self.element(dst, source)?;
        if image.len <= 1 {
            return Some(ImageObject::Plain(element));
        }
        let cells = source.div_x * source.div_y;
        let value_id = match self.baker.number(&image.value, image.ref_id, &what) {
            NumberRef::Id(id) => id,
            NumberRef::Const(_) => {
                self.mark_unsupported("image len with constant value");
                return Some(ImageObject::Plain(element));
            }
        };
        Some(ImageObject::Indexed(ImageIndex {
            element,
            value_id,
            cells_per_value: u32::try_from((cells / image.len).max(1)).unwrap_or(1),
        }))
    }

    /// `imageset`의 각 image를 `Source`로. 찾지 못한 image는 뺀다.
    pub(crate) fn image_set_sources(&mut self, set: &ImageSetDef) -> Vec<Source> {
        let mut sources = Vec::with_capacity(set.images.len());
        for id in &set.images {
            let Some(image) = self.image_def(id).cloned() else {
                self.mark_unsupported("imageset entry that is not an image");
                continue;
            };
            if let Some(source) = self.source(&image.rect, &format!("imageset {}", set.id)) {
                sources.push(source);
            }
        }
        sources
    }

    /// `value` 정의를 숫자로. 칸 수 규칙은 beatoraja `JsonSkinObjectLoader`(24칸 = 양수·음수, 아니면 10칸 또는 11칸)와 같다.
    /// 값이 Lua 함수로 계산되면(번호로 못 바꾸면) 그리지 않는다.
    pub(crate) fn number(
        &mut self,
        value: &ValueDef,
        dst: &DestinationDef,
    ) -> Option<NumberElement> {
        let what = format!("value {}", value.id);
        let value_id = match self.baker.number(&value.value, value.ref_id, &what) {
            NumberRef::Id(id) => id,
            NumberRef::Const(_) => {
                self.mark_unsupported("number computed by lua function");
                return None;
            }
        };
        if value.offset_count > 0 {
            self.mark_unsupported("per-digit number offset");
        }
        let source = self.source(&value.rect, &what)?;
        let total_cells = source.div_x * source.div_y;
        if total_cells < DIGIT_CELLS {
            self.mark_unsupported("number with fewer than 10 cells");
            return None;
        }
        let zero_padding = value.zeropadding.max(value.padding);
        let signed = total_cells % SIGNED_NUMBER_CELLS == 0;
        let (cells_per_frame, padding) = if signed {
            let padding = match zero_padding {
                1 => NumberPadding::Zero,
                2 => NumberPadding::FillerCell,
                _ => NumberPadding::Blank,
            };
            (SIGNED_NUMBER_CELLS, padding)
        } else if total_cells % DIGIT_CELLS == 0 {
            let padding = if zero_padding == 1 {
                NumberPadding::Zero
            } else {
                NumberPadding::Blank
            };
            (DIGIT_CELLS, padding)
        } else {
            (DIGIT_WITH_FILLER_CELLS, NumberPadding::FillerCell)
        };
        let element = self.element(dst, source)?;
        Some(NumberElement {
            element,
            value_id,
            align: number_align(value.align),
            digits: u32::try_from(value.digit).unwrap_or(0),
            padding,
            signed,
            cells_per_frame: cells_per_frame as u32,
            space_px: value.space,
        })
    }

    /// `text` 정의를 글자로. 폰트는 `font::load_fonts`가 먼저 채워 둬야 한다.
    pub(crate) fn text(&mut self, text: &TextDef, dst: &DestinationDef) -> Option<TextElement> {
        let what = format!("text {}", text.id);
        if text.constant_text.is_some() {
            self.mark_unsupported("text constantText");
            return None;
        }
        let text_id = match self.baker.number(&text.value, text.ref_id, &what) {
            NumberRef::Id(id) => id,
            NumberRef::Const(_) => {
                self.mark_unsupported("text computed by lua function");
                return None;
            }
        };
        let track = self.track(dst)?;
        Some(TextElement {
            font: self.font_index.get(&text.font).copied(),
            text_id,
            align: match text.align {
                1 => TextAlign::Center,
                2 => TextAlign::Right,
                _ => TextAlign::Left,
            },
            track,
        })
    }

    /// `slider` 정의. 방향 번호는 LR2 `#SRC_SLIDER` muki와 같다(0 위, 1 오른쪽, 2 아래, 3 왼쪽).
    /// 값이 Lua 함수면 그리지 않는다.
    pub(crate) fn slider(&mut self, slider: &SliderDef, dst: &DestinationDef) -> Option<Slider> {
        let what = format!("slider {}", slider.id);
        let value_id = match &slider.value {
            crate::model::Prop::None => slider.slider_type,
            crate::model::Prop::Id(id) => *id,
            _ => {
                self.mark_unsupported("slider value computed by lua function");
                return None;
            }
        };
        let source = self.source(&slider.rect, &what)?;
        let element = self.element(dst, source)?;
        Some(Slider {
            element,
            // beatoraja 좌표는 위가 +y라 위·아래 방향 번호가 prismic(아래가 +y)과 같은 뜻으로 남는다.
            direction: match slider.angle {
                1 => SliderDirection::Right,
                2 => SliderDirection::Down,
                3 => SliderDirection::Left,
                _ => SliderDirection::Up,
            },
            range_px: slider.range,
            value_id,
            number_range: slider.is_ref_num.then_some([slider.min, slider.max]),
        })
    }

    /// `graph` 정의(type ≥ 0)를 막대 그래프로. beatoraja `SkinGraph`의 angle 1(가로)만 prismic `BarGraph`에 있고,
    /// angle 0(아래에서 위로 자람)은 지원하지 않는다.
    pub(crate) fn bar_graph(&mut self, graph: &GraphDef, dst: &DestinationDef) -> Option<BarGraph> {
        let what = format!("graph {}", graph.id);
        if graph.is_ref_num {
            self.mark_unsupported("graph isRefNum");
            return None;
        }
        let value_id = match &graph.value {
            crate::model::Prop::None => graph.graph_type,
            crate::model::Prop::Id(id) => *id,
            _ => {
                self.mark_unsupported("graph value computed by lua function");
                return None;
            }
        };
        let source = self.source(&graph.rect, &what)?;
        let mut element = self.element(dst, source)?;
        let direction = if graph.angle == GRAPH_ANGLE_VERTICAL {
            // beatoraja `SkinGraph`는 angle 1만 세로 막대이고 나머지는 오른쪽으로 자란다(JSON 기본값이 1).
            // 세로 막대는 영역 아래 변에서 위로 자라고 그림 아래쪽부터 보인다. prismic `Down`은
            // 높이가 음수면 DST y에서 위로 자라며 그림이 바로 서므로, 아래 변을 y로, 높이를 음수로 바꿔 넘긴다.
            // https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinGraph.java
            for keyframe in &mut element.keyframes {
                keyframe.y += keyframe.h;
                keyframe.h = -keyframe.h;
            }
            BarGraphDirection::Down
        } else {
            BarGraphDirection::Right
        };
        Some(BarGraph {
            element,
            value_id,
            direction,
        })
    }
}

const GRAPH_ANGLE_VERTICAL: i32 = 1;

/// `image` 정의를 그린 결과.
pub(crate) enum ImageObject {
    Plain(Element),
    Indexed(ImageIndex),
}

/// beatoraja `SkinNumber` 정렬 번호(0 오른쪽, 1 왼쪽, 2 가운데). LR2와 같다.
pub(crate) fn number_align(align: i32) -> NumberAlign {
    match align {
        1 => NumberAlign::Left,
        2 => NumberAlign::Center,
        _ => NumberAlign::Right,
    }
}
