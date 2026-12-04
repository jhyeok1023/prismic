//! BGA 레이어 상태와 그리기. 레이어 규칙은 beatoraja `BGAProcessor.drawBGA`를 따른다(IIDX에는 레이어가 없다).
//! POOR BGA(채널 06)는 그리지 않는다. IIDX는 판정과 상관없이 BGA를 계속 재생하므로 IIDX를 따른다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/bga/BGAProcessor.java

use prismic_bms::{BgaEvent, BgaImageId, BgaLayer};

use crate::layout::{SpriteBlend, SpriteInstance, SpriteList};

const FULL_UV: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const BLACK: [f32; 3] = [0.0, 0.0, 0.0];

/// GPU에 올린 텍스처 하나. `image`는 `SpriteList`의 이미지 인덱스다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgaTexture {
    pub image: usize,
    pub width_px: u32,
    pub height_px: u32,
}

/// `Chart::bga_paths` 하나를 그릴 때 쓰는 텍스처.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BgaSource {
    /// 읽지 못했거나 쓰지 않는다. 베이스 자리면 검은색이다.
    #[default]
    Missing,
    /// `opaque`는 베이스 채널용, `black_transparent`는 레이어 채널용이다.
    Image {
        opaque: Option<BgaTexture>,
        black_transparent: Option<BgaTexture>,
    },
    /// 매 프레임 갱신하는 텍스처. 프레임은 `BgaState::on_video_frame`으로 알린다.
    Video { slot: usize, texture: BgaTexture },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Playing {
    image: BgaImageId,
    started_ns: i64,
}

/// 차트 시각에 따라 각 레이어에 보일 BGA를 정한다. 플레이 중에 할당하지 않는다.
#[derive(Debug, Clone)]
pub struct BgaState {
    events: Vec<BgaEvent>,
    next_event: usize,
    sources: Vec<BgaSource>,
    blank: BgaTexture,
    base: Option<Playing>,
    overlay: Option<Playing>,
    /// 슬롯마다 텍스처에 든 프레임의 재생 구간 시작 시각.
    video_segments: Vec<Option<i64>>,
    now_ns: i64,
}

impl BgaState {
    /// `events`는 시각순(`Chart::bga_events`)이고, `sources`는 `Chart::bga_paths`와 같은 인덱스다.
    /// `blank`는 1×1 흰색 텍스처로 검은 칸을 채우는 데 쓴다. `video_slot_count`는 동영상 슬롯 수다.
    pub fn new(
        events: Vec<BgaEvent>,
        sources: Vec<BgaSource>,
        blank: BgaTexture,
        video_slot_count: usize,
    ) -> Self {
        Self {
            events,
            next_event: 0,
            sources,
            blank,
            base: None,
            overlay: None,
            video_segments: vec![None; video_slot_count],
            now_ns: i64::MIN,
        }
    }

    /// `now_ns`는 디스플레이 오프셋을 더한 차트 시각이고 호출마다 줄어들면 안 된다.
    pub fn update(&mut self, now_ns: i64) {
        self.now_ns = now_ns;
        while let Some(event) = self.events.get(self.next_event)
            && event.time_ns <= now_ns
        {
            let playing = Some(Playing {
                image: event.image,
                started_ns: event.time_ns,
            });
            match event.layer {
                BgaLayer::Base => self.base = playing,
                BgaLayer::Overlay => self.overlay = playing,
                BgaLayer::Poor => {}
            }
            self.next_event += 1;
        }
    }

    /// 동영상 `slot` 텍스처에 `segment_start_ns` 구간의 프레임을 올렸다.
    pub fn on_video_frame(&mut self, slot: usize, segment_start_ns: i64) {
        if let Some(segment) = self.video_segments.get_mut(slot) {
            *segment = Some(segment_start_ns);
        }
    }

    /// 동영상 `slot`의 `segment_start_ns` 구간이 끝났다.
    pub fn on_video_ended(&mut self, slot: usize, segment_start_ns: i64) {
        if let Some(segment) = self.video_segments.get_mut(slot)
            && *segment == Some(segment_start_ns)
        {
            *segment = None;
        }
    }

    /// 동영상 슬롯이 지금 화면에 쓰이는지. 쓰이지 않는 슬롯의 프레임은 업로드하지 않아도 된다.
    pub fn shows_video(&self, slot: usize) -> bool {
        [self.base, self.overlay].into_iter().flatten().any(|playing| {
            matches!(self.source(playing.image), BgaSource::Video { slot: shown, .. } if shown == slot)
        })
    }

    fn source(&self, image: BgaImageId) -> BgaSource {
        self.sources
            .get(usize::from(image.0))
            .copied()
            .unwrap_or_default()
    }

    fn layer_texture(&self, playing: Option<Playing>, layer: BgaLayer) -> Option<BgaTexture> {
        let playing = playing?;
        match self.source(playing.image) {
            BgaSource::Missing => None,
            BgaSource::Image {
                opaque,
                black_transparent,
            } => match layer {
                BgaLayer::Overlay => black_transparent,
                BgaLayer::Base | BgaLayer::Poor => opaque,
            },
            BgaSource::Video { slot, texture } => {
                (self.video_segments.get(slot).copied().flatten() == Some(playing.started_ns))
                    .then_some(texture)
            }
        }
    }

    /// `area_px`(`[x, y, w, h]`)에 BGA를 그린다. 차트 시작 전과 베이스가 없을 때는 검은색으로 채운다.
    pub(crate) fn draw(&self, area_px: [f32; 4], color: [f32; 4], out: &mut SpriteList) {
        if self.now_ns < 0 {
            self.fill_black(area_px, color, out);
            return;
        }
        match self.layer_texture(self.base, BgaLayer::Base) {
            Some(base) => push_fit(base, area_px, color, out),
            None => self.fill_black(area_px, color, out),
        }
        if let Some(overlay) = self.layer_texture(self.overlay, BgaLayer::Overlay) {
            push_fit(overlay, area_px, color, out);
        }
    }

    fn fill_black(&self, area_px: [f32; 4], color: [f32; 4], out: &mut SpriteList) {
        let [r, g, b] = BLACK;
        out.push(
            self.blank.image,
            SpriteBlend::Alpha,
            SpriteInstance {
                color: [r, g, b, color[3]],
                ..SpriteInstance::plain(area_px, FULL_UV)
            },
        );
    }
}

/// 비율을 유지해 영역 안에 가장 크게 맞추고 가운데에 둔다(beatoraja 기본 `KEEP_ASPECT_RATIO_FIT_INNER`).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/StretchType.java
pub(crate) fn fit_inner(texture: BgaTexture, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
    let (texture_w, texture_h) = (texture.width_px as f32, texture.height_px as f32);
    if texture_w <= 0.0 || texture_h <= 0.0 {
        return [x, y, w, h];
    }
    let scale = (w / texture_w).min(h / texture_h);
    let (fit_w, fit_h) = (texture_w * scale, texture_h * scale);
    [x + (w - fit_w) / 2.0, y + (h - fit_h) / 2.0, fit_w, fit_h]
}

fn push_fit(texture: BgaTexture, area_px: [f32; 4], color: [f32; 4], out: &mut SpriteList) {
    out.push(
        texture.image,
        SpriteBlend::Alpha,
        SpriteInstance {
            color,
            ..SpriteInstance::plain(fit_inner(texture, area_px), FULL_UV)
        },
    );
}
