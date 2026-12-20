use prismic_bms::{Note, NoteKind};
use prismic_skin::{Destination, LANE_COUNT, LaneSprites, PlaySkin, SkinImage, Source};

use crate::skin_draw::DstOffset;

/// 사각형 하나를 그리는 데 필요한 값. GPU 정점 버퍼에 그대로 올라가므로 필드 순서와 `repr(C)`를 바꾸지 않는다.
///
/// `dst_px`는 스킨 해상도 기준 `[x, y, w, h]`(왼쪽 위 원점, y는 아래로)이고,
/// `uv`는 `[u0, v0, u1, v1]`(텍스처 왼쪽 위 원점, 0~1)이다.
/// `color`는 텍스처 색에 곱하는 `[r, g, b, a]`(0~1)다.
/// `rotation`은 `[각도(rad), 중심 x(px), 중심 y(px), 0]`이고 양수 각도는 화면에서 반시계 방향이다.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SpriteInstance {
    pub dst_px: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub rotation: [f32; 4],
}

impl SpriteInstance {
    pub const WHITE: [f32; 4] = [1.0; 4];

    /// 색을 바꾸지 않고 돌리지 않는 사각형.
    pub fn plain(dst_px: [f32; 4], uv: [f32; 4]) -> Self {
        Self {
            dst_px,
            uv,
            color: Self::WHITE,
            rotation: [0.0; 4],
        }
    }
}

/// 합성 방식. LR2 DST `blend` 2는 가산이고, 나머지는 일반 알파 합성으로 그린다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpriteBlend {
    #[default]
    Alpha,
    Additive,
}

/// 같은 이미지(`PlaySkin::images` 인덱스)와 합성 방식으로 그리는 연속된 인스턴스 범위.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawBatch {
    pub image: usize,
    pub blend: SpriteBlend,
    pub first_instance: u32,
    pub instance_count: u32,
}

/// 한 프레임에 그릴 스프라이트. 생성할 때 정한 용량을 넘으면 더 넣지 않고 버린 수만 센다.
#[derive(Debug)]
pub struct SpriteList {
    instances: Vec<SpriteInstance>,
    batches: Vec<DrawBatch>,
    dropped_count: u64,
}

impl SpriteList {
    /// `capacity`는 한 프레임의 최대 인스턴스 수다. 이 크기만큼 미리 할당하고 다시 할당하지 않는다.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            instances: Vec::with_capacity(capacity),
            batches: Vec::with_capacity(capacity),
            dropped_count: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.instances.capacity()
    }

    /// 인스턴스와 배치를 비운다. 버린 수는 누적값이라 남긴다.
    pub fn clear(&mut self) {
        self.instances.clear();
        self.batches.clear();
    }

    pub fn push(&mut self, image: usize, blend: SpriteBlend, instance: SpriteInstance) {
        if self.instances.len() == self.instances.capacity() {
            self.dropped_count += 1;
            return;
        }
        let index = self.instances.len() as u32;
        self.instances.push(instance);
        match self.batches.last_mut() {
            Some(batch) if batch.image == image && batch.blend == blend => {
                batch.instance_count += 1;
            }
            _ => self.batches.push(DrawBatch {
                image,
                blend,
                first_instance: index,
                instance_count: 1,
            }),
        }
    }

    pub fn instances(&self) -> &[SpriteInstance] {
        &self.instances
    }

    /// `start`번째부터 지금까지 넣은 인스턴스. 시스템 폰트가 직접 넣은 글자 스프라이트에 변형을 거는 데 쓴다.
    pub(crate) fn instances_since_mut(&mut self, start: usize) -> &mut [SpriteInstance] {
        self.instances.get_mut(start..).unwrap_or(&mut [])
    }

    pub fn batches(&self) -> &[DrawBatch] {
        &self.batches
    }

    /// 용량이 모자라 버린 인스턴스의 누적 수.
    pub fn dropped_count(&self) -> u64 {
        self.dropped_count
    }
}

/// 이미지 인덱스별 픽셀 크기 `[폭, 높이]`. 없으면 그 이미지를 쓰는 SRC는 그리지 않는다.
pub(crate) type ImageSize = Option<[u32; 2]>;

pub(crate) fn image_sizes(images: &[Option<SkinImage>]) -> Vec<ImageSize> {
    images
        .iter()
        .map(|image| image.as_ref().map(|image| [image.width, image.height]))
        .collect()
}

/// SRC 하나를 텍스처 좌표로 바꿀 수 있게 이미지 크기를 붙여 둔 것.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sprite {
    pub(crate) image: usize,
    pub(crate) source: Source,
    image_width_px: f32,
    image_height_px: f32,
}

impl Sprite {
    /// 폭·높이가 음수(LR2 `-1`)인 SRC는 이미지 전체를 쓴다. 로드 때 크기를 모르는 이미지
    /// (동영상, 곡마다 바뀌는 시스템 이미지)가 이 경우다.
    pub(crate) fn resolve(source: Option<Source>, sizes: &[ImageSize]) -> Option<Self> {
        let mut source = source?;
        let [width, height] = (*sizes.get(source.image)?)?;
        if source.w < 0 {
            source.x = 0;
            source.w = i32::try_from(width).unwrap_or(i32::MAX);
        }
        if source.h < 0 {
            source.y = 0;
            source.h = i32::try_from(height).unwrap_or(i32::MAX);
        }
        Some(Self {
            image: source.image,
            source,
            image_width_px: width as f32,
            image_height_px: height as f32,
        })
    }

    pub(crate) fn cell_count(&self) -> i64 {
        i64::from(self.source.div_x) * i64::from(self.source.div_y)
    }

    /// `animation_ms` 시점의 칸. SRC를 `div_x * div_y`칸으로 나눠 `cycle_ms` 동안 왼쪽 위부터 차례로 돈다.
    fn uv_at(&self, animation_ms: i64) -> [f32; 4] {
        let source = &self.source;
        let cell_count = self.cell_count();
        let cell = if source.cycle_ms > 0 && cell_count > 1 {
            let cycle_ms = i64::from(source.cycle_ms);
            animation_ms.rem_euclid(cycle_ms) * cell_count / cycle_ms
        } else {
            0
        };
        self.cell_uv(cell)
    }

    /// 왼쪽 위부터 행 우선으로 센 `cell`번 칸의 텍스처 좌표.
    pub(crate) fn cell_uv(&self, cell: i64) -> [f32; 4] {
        let source = &self.source;
        let cell_w = source.w as f32 / source.div_x as f32;
        let cell_h = source.h as f32 / source.div_y as f32;
        let x = source.x as f32 + (cell % i64::from(source.div_x)) as f32 * cell_w;
        let y = source.y as f32 + (cell / i64::from(source.div_x)) as f32 * cell_h;
        [
            x / self.image_width_px,
            y / self.image_height_px,
            (x + cell_w) / self.image_width_px,
            (y + cell_h) / self.image_height_px,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct LaneLayout {
    /// `#DST_NOTE` 자리. 오프셋과 LIFT를 바꿀 때 아래 값들을 여기서 다시 계산한다.
    area: Destination,
    x_px: f32,
    width_px: f32,
    note_height_px: f32,
    /// 판정선 y. 판정 시각의 노트는 바닥이 여기에 닿는다. LIFT만큼 올라간 자리다.
    judge_y_px: f32,
    /// 스킨이 정한(LIFT 전) 판정선 y.
    skin_judge_y_px: f32,
    /// 판정선에서 레인 위끝까지 길이. 녹색 숫자와 LIFT 높이가 이 길이를 기준으로 한다.
    lane_length_px: f32,
    note: Option<Sprite>,
    mine: Option<Sprite>,
    ln_start: Option<Sprite>,
    ln_end: Option<Sprite>,
    ln_body: Option<Sprite>,
    /// CN을 누르고 있는 동안의 몸통.
    ln_body_active: Option<Sprite>,
}

impl LaneLayout {
    /// LR2 `#DST_NOTE`는 판정선 쪽 노트 한 개의 자리만 준다. 레인은 그 바닥(`y + h`)부터 스킨 맨 위(y = 0)까지다.
    /// beatoraja `LR2PlaySkinLoader`의 DST_NOTE 처리와 같은 해석이다.
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2PlaySkinLoader.java
    fn new(sprites: &LaneSprites, sizes: &[ImageSize]) -> Option<Self> {
        let area = sprites.note_area?;
        // LN은 모두 CN이므로 HCN 그림은 쓰지 않는다.
        let mut lane = Self {
            area,
            x_px: 0.0,
            width_px: 0.0,
            note_height_px: 0.0,
            judge_y_px: 0.0,
            skin_judge_y_px: (area.y + area.h) as f32,
            lane_length_px: sprites.lane_length_px()? as f32,
            note: Sprite::resolve(sprites.note, sizes),
            mine: Sprite::resolve(sprites.mine, sizes),
            ln_start: Sprite::resolve(sprites.ln_start, sizes),
            ln_end: Sprite::resolve(sprites.ln_end, sizes),
            ln_body: Sprite::resolve(sprites.ln_body_inactive, sizes),
            ln_body_active: Sprite::resolve(sprites.ln_body_active, sizes),
        };
        lane.place(0.0, DstOffset::default());
        Some(lane)
    }

    /// beatoraja `LaneRenderer.drawLane`처럼 오프셋 x·y는 노트를 옮기고, w는 노트 폭에, h는 노트 높이에 더한다
    /// (가운데 기준으로 키우지 않는다). 판정선도 y만큼 옮겨 노트를 자르는 자리가 같이 움직인다.
    fn place(&mut self, lift_fraction: f32, offset: DstOffset) {
        self.x_px = self.area.x as f32 + offset.x_px;
        self.width_px = self.area.w as f32 + offset.w_px;
        self.note_height_px = self.area.h as f32 + offset.h_px;
        self.judge_y_px = self.skin_judge_y_px - self.lane_length_px * lift_fraction - offset.up_px;
    }

    fn lane_length_px(&self) -> f32 {
        self.lane_length_px
    }

    /// 노트 바닥 y. `beats_ahead`는 판정선까지 남은 beat 수다.
    fn bottom_y_px(&self, beats_ahead: f64, visible_beats: f64) -> f32 {
        self.judge_y_px - (beats_ahead / visible_beats) as f32 * self.lane_length_px()
    }

    fn push_note(
        &self,
        sprite: Option<Sprite>,
        bottom_y_px: f32,
        animation_ms: i64,
        out: &mut SpriteList,
    ) {
        if let Some(sprite) = sprite {
            self.push_rect(
                sprite,
                bottom_y_px - self.note_height_px,
                self.note_height_px,
                animation_ms,
                out,
            );
        }
    }

    /// 판정선 아래로 나간 부분은 잘라 낸다. LR2 스킨은 판정선 아래에 레인 공간이 없고
    /// 기어를 `#DST_NOTE`보다 먼저 그려서, 놓친 노트를 그대로 그리면 기어 위에 겹친다.
    fn push_rect(
        &self,
        sprite: Sprite,
        top_y_px: f32,
        height_px: f32,
        animation_ms: i64,
        out: &mut SpriteList,
    ) {
        let visible_height_px = (top_y_px + height_px).min(self.judge_y_px) - top_y_px;
        if visible_height_px <= 0.0 {
            return;
        }
        let mut uv = sprite.uv_at(animation_ms);
        if visible_height_px < height_px {
            uv[3] = uv[1] + (uv[3] - uv[1]) * (visible_height_px / height_px);
        }
        out.push(
            sprite.image,
            SpriteBlend::Alpha,
            SpriteInstance::plain([self.x_px, top_y_px, self.width_px, visible_height_px], uv),
        );
    }
}

/// 노트 하나의 판정 진행 상태. 지뢰는 판정하지 않으므로 상태와 상관없이 시각이 지나면 사라진다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoteProgress {
    /// 아직 판정하지 않았다. 판정 시각이 지나도 계속 내려가고, 판정선 아래로 나간 부분은 잘려 보이지 않는다.
    #[default]
    Pending,
    /// CN 시작을 쳤고 누르고 있다. 시작 노트를 판정선에 붙여 그린다.
    Holding,
    /// 판정이 끝나 화면에서 지운다.
    Done,
}

/// 차트의 노트를 스킨 레인에 배치한다. 지나간 노트의 위치를 기억하므로 시각은 앞으로만 가야 한다.
#[derive(Debug, Clone)]
pub struct NoteLayout {
    lanes: [Option<LaneLayout>; LANE_COUNT],
    visible_beats: f64,
    first_unfinished: usize,
    lift_fraction: f32,
    offset: DstOffset,
}

impl NoteLayout {
    /// `visible_beats`는 레인 전체 길이에 해당하는 beat 수다(`lane_beats` 함수). 양수여야 한다.
    pub fn new(skin: &PlaySkin, visible_beats: f64) -> Self {
        let sizes = image_sizes(&skin.images);
        Self {
            lanes: std::array::from_fn(|index| LaneLayout::new(&skin.lanes[index], &sizes)),
            visible_beats,
            first_unfinished: 0,
            lift_fraction: 0.0,
            offset: DstOffset::default(),
        }
    }

    /// 판정선에서 `beats_ahead`만큼 위에 있는 물체를 판정선 자리에서 옮길 거리(px, 위쪽이 음수).
    /// LIFT와 오프셋은 들어 있지 않다. 노트 레인이 하나도 없으면 `None`.
    /// 마디선처럼 레인과 상관없는 물체는 첫 레인의 길이를 쓴다.
    pub(crate) fn scroll_distance_px(&self, beats_ahead: f64) -> Option<f32> {
        let lane = self.lanes.iter().flatten().next()?;
        Some(-(beats_ahead / self.visible_beats) as f32 * lane.lane_length_px())
    }

    /// LIFT로 판정선을 올린 높이(px). 첫 레인 기준이고, 레인이 없으면 0이다.
    pub(crate) fn lift_px(&self) -> f32 {
        self.lanes
            .iter()
            .flatten()
            .next()
            .map_or(0.0, |lane| lane.lane_length_px * self.lift_fraction)
    }

    /// 판정선을 레인 전체 길이의 `lift_fraction`(0 이상 1 미만)만큼 올린다(beatoraja `LaneRenderer`의 lift).
    /// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/LaneRenderer.java
    pub fn set_lift(&mut self, lift_fraction: f64) {
        self.lift_fraction = lift_fraction as f32;
        self.place_lanes();
    }

    /// 노트 DST 오프셋(첫 `#DST_NOTE`의 오프셋 번호 값의 합). 바뀔 때만 레인 자리를 다시 계산한다.
    pub(crate) fn set_offset(&mut self, offset: DstOffset) {
        if offset != self.offset {
            self.offset = offset;
            self.place_lanes();
        }
    }

    fn place_lanes(&mut self) {
        for lane in self.lanes.iter_mut().flatten() {
            lane.place(self.lift_fraction, self.offset);
        }
    }

    pub(crate) fn visible_beats(&self) -> f64 {
        self.visible_beats
    }

    /// 플레이 중 하이스피드 변경. `visible_beats`는 양수여야 한다.
    pub fn set_visible_beats(&mut self, visible_beats: f64) {
        self.visible_beats = visible_beats;
    }

    /// `notes`는 `Chart::notes`(시각순)이고 매 프레임 같은 슬라이스여야 한다.
    /// `progress`는 `notes`와 길이가 같고, 한 번 `Done`이 된 노트는 다시 돌아가면 안 된다.
    /// `now_ns`는 디스플레이 오프셋을 더한 차트 시각, `current_beat`는 그 시각의 스크롤 위치다.
    pub fn layout(
        &mut self,
        notes: &[Note],
        progress: &[NoteProgress],
        now_ns: i64,
        current_beat: f64,
        animation_ms: i64,
        out: &mut SpriteList,
    ) {
        debug_assert_eq!(notes.len(), progress.len());
        while let Some(note) = notes.get(self.first_unfinished)
            && is_finished(note, progress[self.first_unfinished], now_ns)
        {
            self.first_unfinished += 1;
        }

        let start = self.first_unfinished.min(notes.len());
        for (note, &note_progress) in notes[start..].iter().zip(&progress[start..]) {
            let beats_ahead = note.beat - current_beat;
            if beats_ahead > self.visible_beats {
                // 노트는 시각순이고 시각이 늦을수록 beat도 크므로 이 뒤도 모두 레인 위쪽 밖이다.
                break;
            }
            if is_finished(note, note_progress, now_ns) {
                continue;
            }
            let Some(lane) = &self.lanes[note.lane.index()] else {
                continue;
            };
            let bottom_y_px = lane.bottom_y_px(beats_ahead, self.visible_beats);
            match note.kind {
                NoteKind::Normal => lane.push_note(lane.note, bottom_y_px, animation_ms, out),
                NoteKind::Mine { .. } => lane.push_note(lane.mine, bottom_y_px, animation_ms, out),
                NoteKind::Long { end_beat, .. } => {
                    let start_bottom_y_px = if note_progress == NoteProgress::Holding {
                        lane.judge_y_px
                    } else {
                        bottom_y_px
                    };
                    let end_bottom_y_px =
                        lane.bottom_y_px(end_beat - current_beat, self.visible_beats);
                    let body = if note_progress == NoteProgress::Holding {
                        lane.ln_body_active.or(lane.ln_body)
                    } else {
                        lane.ln_body
                    };
                    self.push_long_note(
                        lane,
                        body,
                        start_bottom_y_px,
                        end_bottom_y_px,
                        animation_ms,
                        out,
                    );
                }
            }
        }
    }

    /// 몸통은 끝 노트 바닥부터 시작 노트 윗변까지 늘려 그리고, 그 위에 시작·끝 노트를 그린다.
    fn push_long_note(
        &self,
        lane: &LaneLayout,
        body: Option<Sprite>,
        start_bottom_y_px: f32,
        end_bottom_y_px: f32,
        animation_ms: i64,
        out: &mut SpriteList,
    ) {
        let body_top_y_px = end_bottom_y_px.max(0.0);
        let body_bottom_y_px = start_bottom_y_px - lane.note_height_px;
        if let Some(body) = body
            && body_bottom_y_px > body_top_y_px
        {
            lane.push_rect(
                body,
                body_top_y_px,
                body_bottom_y_px - body_top_y_px,
                animation_ms,
                out,
            );
        }
        lane.push_note(lane.ln_start, start_bottom_y_px, animation_ms, out);
        if end_bottom_y_px > 0.0 {
            lane.push_note(lane.ln_end, end_bottom_y_px, animation_ms, out);
        }
    }
}

/// 판정한 노트는 지운다(IIDX: BAD 창 안에서 누르면 노트가 지워진다).
/// 근거: https://iidx.org/compendium/gauges_and_timing (Timing Windows)
fn is_finished(note: &Note, progress: NoteProgress, now_ns: i64) -> bool {
    match note.kind {
        NoteKind::Mine { .. } => note.time_ns <= now_ns,
        NoteKind::Normal | NoteKind::Long { .. } => progress == NoteProgress::Done,
    }
}
